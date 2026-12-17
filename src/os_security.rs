//! OS-level security integration: Windows session lock (`Win+L`), system sleep/suspend
//! monitoring, minimize inspection, and screen-capture protection (`SetWindowDisplayAffinity`).
//!
//! All Win32 FFI calls are strictly isolated inside the private `#[cfg(windows)] mod win_ffi`
//! submodule; the rest of the application remains 100% safe Rust.

use std::sync::mpsc::Receiver;

/// Security-relevant OS lifecycle event emitted asynchronously by [`OsSessionMonitor`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum OsLockEvent {
    /// Windows desktop/session was locked (`Win+L` or lock screen).
    SessionLocked,
    /// Console or Remote Desktop session was disconnected (fast user switch / RDP disconnect).
    SessionDisconnected,
    /// System is entering sleep, hibernation, or Modern Standby (S0ix).
    SystemSleep,
}

impl OsLockEvent {
    /// User-facing reason string shown on the lock screen and toast when triggered.
    pub const fn lock_reason(self) -> &'static str {
        match self {
            Self::SessionLocked => "Auto-locked when Windows session locked",
            Self::SessionDisconnected => "Auto-locked on session disconnect",
            Self::SystemSleep => "Auto-locked before system sleep",
        }
    }
}

/// Active screen-capture protection state reported by the OS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum CaptureProtectionStatus {
    /// Window is completely excluded from screenshots & screen sharing (`WDA_EXCLUDEFROMCAPTURE`).
    ExcludedFromCapture,
    /// Fallback on older Windows 10 builds (< 2004): window renders black in captures (`WDA_MONITOR`).
    BlackedOutMonitorOnly,
    /// Screen-capture protection is disabled (`WDA_NONE`).
    Disabled,
    /// Platform does not support native window display affinity protection.
    Unsupported,
    /// OS call failed with the given Win32 error code.
    Failed(u32),
}

impl CaptureProtectionStatus {
    pub const fn is_active(self) -> bool {
        matches!(
            self,
            Self::ExcludedFromCapture | Self::BlackedOutMonitorOnly
        )
    }

    pub const fn is_supported_platform() -> bool {
        cfg!(windows)
    }
}

/// Extracts the native Win32 window handle (`HWND` as non-zero `isize`) from an `eframe`
/// creation context or frame. Returns `None` on non-Windows targets.
#[cfg(windows)]
pub fn extract_window_handle<W: raw_window_handle::HasWindowHandle>(window: &W) -> Option<isize> {
    let handle = window.window_handle().ok()?;
    match handle.as_raw() {
        raw_window_handle::RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
}

#[cfg(not(windows))]
pub fn extract_window_handle<W>(_window: &W) -> Option<isize> {
    None
}

/// Applies or removes OS screen-capture protection (`SetWindowDisplayAffinity` on Windows).
///
/// When `enabled` is `true`, prefers `WDA_EXCLUDEFROMCAPTURE` (Windows 10 2004+ / Windows 11,
/// completely hides the window from screenshots and screen shares) and falls back to
/// `WDA_MONITOR` (renders black in captures) on earlier Windows builds.
pub fn set_screen_capture_protection(hwnd_raw: isize, enabled: bool) -> CaptureProtectionStatus {
    #[cfg(windows)]
    {
        win_ffi::set_display_affinity(hwnd_raw, enabled)
    }
    #[cfg(not(windows))]
    {
        let _ = (hwnd_raw, enabled);
        CaptureProtectionStatus::Unsupported
    }
}

/// Checks directly with the OS whether the given native window handle is currently minimized.
pub fn is_window_minimized(hwnd_raw: isize) -> bool {
    #[cfg(windows)]
    {
        win_ffi::is_iconic(hwnd_raw)
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd_raw;
        false
    }
}

/// Copies a sensitive secret to the OS clipboard while excluding it from Windows Clipboard
/// History (`Win+V`), Cloud Clipboard sync, and clipboard monitoring tools.
///
/// Returns `Ok(true)` if the OS-private clipboard write succeeded, or `Ok(false)` on platforms
/// where callers should fall back to standard cross-platform clipboard writing (`arboard`).
pub fn copy_secret_excluding_history(text: &str) -> Result<bool, String> {
    #[cfg(windows)]
    {
        win_ffi::copy_secret_excluding_history(text).map(|()| true)
    }
    #[cfg(not(windows))]
    {
        let _ = text;
        Ok(false)
    }
}

/// Background OS session & power state monitor.
///
/// On Windows, runs a lightweight hidden top-level helper window on a dedicated thread
/// registered with `WTSRegisterSessionNotification` (`WM_WTSSESSION_CHANGE`) and
/// `RegisterSuspendResumeNotification` (`WM_POWERBROADCAST`), waking the `egui::Context`
/// immediately whenever the session locks or the system suspends.
pub struct OsSessionMonitor {
    rx: Receiver<OsLockEvent>,
    #[cfg(windows)]
    inner: Option<win_ffi::MonitorHandle>,
}

impl OsSessionMonitor {
    /// Starts monitoring OS session lock and sleep events, requesting a repaint on `egui_ctx`
    /// whenever an event arrives so the vault locks immediately.
    #[cfg_attr(not(windows), allow(clippy::needless_pass_by_value))]
    pub fn start(egui_ctx: egui::Context) -> Self {
        #[cfg(windows)]
        {
            let (rx, inner) = win_ffi::spawn_monitor(egui_ctx);
            Self {
                rx,
                inner: Some(inner),
            }
        }
        #[cfg(not(windows))]
        {
            let _ = egui_ctx;
            let (_tx, rx) = std::sync::mpsc::channel();
            Self { rx }
        }
    }

    /// Drains any pending OS lock event without blocking.
    pub fn try_recv(&self) -> Option<OsLockEvent> {
        self.rx.try_recv().ok()
    }

    /// Registers the native main window handle so OS lock/sleep events can wake a hidden-in-tray
    /// window immediately to zeroize session memory.
    pub fn set_main_hwnd(&self, hwnd_raw: isize) {
        #[cfg(windows)]
        if let Some(inner) = &self.inner {
            inner.set_main_hwnd(hwnd_raw);
        }
        #[cfg(not(windows))]
        {
            let _ = hwnd_raw;
        }
    }
}

#[cfg(windows)]
impl Drop for OsSessionMonitor {
    fn drop(&mut self) {
        if let Some(inner) = self.inner.take() {
            inner.shutdown();
        }
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod win_ffi {
    use std::cell::RefCell;
    use std::ptr;
    use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::sync::Arc;
    use std::thread::{self, JoinHandle};

    use windows_sys::Win32::Foundation::{
        GetLastError, GlobalFree, HANDLE, HWND, LPARAM, LRESULT, WPARAM,
    };
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Memory::{
        GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE,
    };
    use windows_sys::Win32::System::Power::{
        RegisterSuspendResumeNotification, UnregisterSuspendResumeNotification, HPOWERNOTIFY,
    };
    use windows_sys::Win32::System::RemoteDesktop::{
        WTSRegisterSessionNotification, WTSUnRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, IsIconic,
        PostMessageW, PostQuitMessage, RegisterClassW, SetWindowDisplayAffinity, TranslateMessage,
        UnregisterClassW, DEVICE_NOTIFY_WINDOW_HANDLE, MSG, PBT_APMSUSPEND, WDA_EXCLUDEFROMCAPTURE,
        WDA_MONITOR, WDA_NONE, WM_CLOSE, WM_DESTROY, WM_POWERBROADCAST, WM_WTSSESSION_CHANGE,
        WNDCLASSW, WS_OVERLAPPED, WTS_CONSOLE_DISCONNECT, WTS_REMOTE_DISCONNECT, WTS_SESSION_LOCK,
    };
    use zeroize::Zeroize;

    use super::{CaptureProtectionStatus, OsLockEvent};

    static CLASS_COUNTER: AtomicU64 = AtomicU64::new(1);

    struct ThreadWindowState {
        tx: Sender<OsLockEvent>,
        egui_ctx: egui::Context,
        main_hwnd: Arc<AtomicIsize>,
        wts_registered: bool,
        power_notify: HPOWERNOTIFY,
    }

    thread_local! {
        static WINDOW_STATE: RefCell<Option<ThreadWindowState>> = const { RefCell::new(None) };
    }

    pub(super) struct MonitorHandle {
        hwnd: Arc<AtomicIsize>,
        main_hwnd: Arc<AtomicIsize>,
        stop_requested: Arc<AtomicBool>,
        join_handle: Option<JoinHandle<()>>,
    }

    impl MonitorHandle {
        pub(super) fn set_main_hwnd(&self, hwnd_raw: isize) {
            self.main_hwnd.store(hwnd_raw, Ordering::SeqCst);
        }

        pub(super) fn shutdown(mut self) {
            self.stop_requested.store(true, Ordering::SeqCst);
            let raw = self.hwnd.load(Ordering::SeqCst);
            if raw != 0 {
                // SAFETY: `raw` is a live top-level HWND created by the monitor thread and
                // cleared to 0 before the window is destroyed; `PostMessageW` is thread-safe.
                unsafe {
                    PostMessageW(raw as HWND, WM_CLOSE, 0, 0);
                }
            }
            if let Some(handle) = self.join_handle.take() {
                let _ = handle.join();
            }
        }
    }

    pub(super) fn set_display_affinity(hwnd_raw: isize, enabled: bool) -> CaptureProtectionStatus {
        if hwnd_raw == 0 {
            return CaptureProtectionStatus::Failed(0);
        }
        let hwnd = hwnd_raw as HWND;
        if !enabled {
            // SAFETY: `hwnd` is the application's top-level native window handle.
            let ok = unsafe { SetWindowDisplayAffinity(hwnd, WDA_NONE) };
            return if ok != 0 {
                CaptureProtectionStatus::Disabled
            } else {
                // SAFETY: `GetLastError` reads the calling thread's Win32 error slot.
                CaptureProtectionStatus::Failed(unsafe { GetLastError() })
            };
        }

        // Prefer WDA_EXCLUDEFROMCAPTURE (Win10 2004+ / Win11) so the window vanishes
        // completely from screenshots & screen sharing instead of showing a black box.
        // SAFETY: `hwnd` is the application's top-level native window handle.
        if unsafe { SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) } != 0 {
            return CaptureProtectionStatus::ExcludedFromCapture;
        }

        // Fall back to WDA_MONITOR on pre-2004 Windows 10 builds.
        // SAFETY: `hwnd` is the application's top-level native window handle.
        if unsafe { SetWindowDisplayAffinity(hwnd, WDA_MONITOR) } != 0 {
            return CaptureProtectionStatus::BlackedOutMonitorOnly;
        }

        // SAFETY: `GetLastError` reads the calling thread's Win32 error slot.
        CaptureProtectionStatus::Failed(unsafe { GetLastError() })
    }

    pub(super) fn is_iconic(hwnd_raw: isize) -> bool {
        if hwnd_raw == 0 {
            return false;
        }
        // SAFETY: `IsIconic` safely queries the minimized state of a valid HWND.
        unsafe { IsIconic(hwnd_raw as HWND) != 0 }
    }

    const CF_UNICODETEXT: u32 = 13;

    fn set_clipboard_global_bytes(format_id: u32, bytes: &[u8]) -> Result<(), String> {
        if bytes.is_empty() {
            return Ok(());
        }
        // SAFETY: `GlobalAlloc(GMEM_MOVEABLE, len)` returns a valid movable HGLOBAL or null.
        let hmem = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.len()) };
        if hmem.is_null() {
            return Err("GlobalAlloc failed while writing to clipboard.".to_owned());
        }
        // SAFETY: `hmem` is a freshly allocated movable handle of size `bytes.len()`.
        let dst = unsafe { GlobalLock(hmem) };
        if dst.is_null() {
            // SAFETY: `hmem` has not been transferred to the clipboard; free it on error.
            unsafe {
                GlobalFree(hmem);
            }
            return Err("GlobalLock failed while writing to clipboard.".to_owned());
        }
        // SAFETY: `dst` points to `bytes.len()` writable bytes owned exclusively by this call.
        unsafe {
            ptr::copy_nonoverlapping(bytes.as_ptr(), dst.cast::<u8>(), bytes.len());
            GlobalUnlock(hmem);
        }
        // SAFETY: Clipboard is currently open by the calling thread; on success ownership of
        // `hmem` transfers to the OS clipboard, and on failure we free `hmem`.
        let set_ok = unsafe { SetClipboardData(format_id, hmem as HANDLE) };
        if set_ok.is_null() {
            // SAFETY: `SetClipboardData` failed, so we still own `hmem`.
            unsafe {
                let code = GetLastError();
                GlobalFree(hmem);
                return Err(format!("SetClipboardData failed (error {code})"));
            }
        }
        Ok(())
    }

    fn set_clipboard_privacy_dword(format_name: &str, value: u32) {
        let wide: Vec<u16> = format_name
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        // SAFETY: `wide` is a valid NUL-terminated UTF-16 string.
        let fmt = unsafe { RegisterClipboardFormatW(wide.as_ptr()) };
        if fmt != 0 {
            let _ = set_clipboard_global_bytes(fmt, &value.to_le_bytes());
        }
    }

    pub(super) fn copy_secret_excluding_history(text: &str) -> Result<(), String> {
        let mut wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();

        // Retry briefly in case another app momentarily holds the Windows clipboard lock.
        let mut opened = false;
        for _ in 0..6 {
            // SAFETY: Passing null associates the open clipboard with the current task.
            if unsafe { OpenClipboard(ptr::null_mut()) } != 0 {
                opened = true;
                break;
            }
            thread::sleep(std::time::Duration::from_millis(10));
        }
        if !opened {
            wide.zeroize();
            return Err("Could not open Windows clipboard (in use by another app).".to_owned());
        }

        let result = (|| {
            // SAFETY: Clipboard is open on the current thread.
            if unsafe { EmptyClipboard() } == 0 {
                // SAFETY: Reads the calling thread's Win32 error code.
                let code = unsafe { GetLastError() };
                return Err(format!("EmptyClipboard failed (error {code})"));
            }

            let byte_len = wide.len() * std::mem::size_of::<u16>();
            // SAFETY: `wide` is a live slice of `u16`; viewing it as `byte_len` bytes for copying
            // into `CF_UNICODETEXT` is valid on little-endian Windows.
            let raw_bytes =
                unsafe { std::slice::from_raw_parts(wide.as_ptr().cast::<u8>(), byte_len) };
            set_clipboard_global_bytes(CF_UNICODETEXT, raw_bytes)?;

            // Exclude secret from Windows 10/11 Clipboard History (Win+V), Cloud Sync, and monitors.
            set_clipboard_privacy_dword("ExcludeClipboardContentFromMonitorProcessing", 0);
            set_clipboard_privacy_dword("CanIncludeInClipboardHistory", 0);
            set_clipboard_privacy_dword("CanUploadToCloudClipboard", 0);
            Ok(())
        })();

        // SAFETY: Matches the successful `OpenClipboard` call above.
        unsafe {
            CloseClipboard();
        }
        wide.zeroize();
        result
    }

    pub(super) fn spawn_monitor(egui_ctx: egui::Context) -> (Receiver<OsLockEvent>, MonitorHandle) {
        let (tx, rx) = mpsc::channel();
        let hwnd_slot = Arc::new(AtomicIsize::new(0));
        let main_hwnd_slot = Arc::new(AtomicIsize::new(0));
        let stop_requested = Arc::new(AtomicBool::new(false));

        let hwnd_thread = Arc::clone(&hwnd_slot);
        let main_hwnd_thread = Arc::clone(&main_hwnd_slot);
        let stop_thread = Arc::clone(&stop_requested);

        let join_handle = thread::Builder::new()
            .name("mypasskey-os-session-monitor".to_owned())
            .spawn(move || {
                run_monitor_loop(tx, egui_ctx, main_hwnd_thread, &hwnd_thread, &stop_thread);
            })
            .ok();

        (
            rx,
            MonitorHandle {
                hwnd: hwnd_slot,
                main_hwnd: main_hwnd_slot,
                stop_requested,
                join_handle,
            },
        )
    }

    fn run_monitor_loop(
        tx: Sender<OsLockEvent>,
        egui_ctx: egui::Context,
        main_hwnd: Arc<AtomicIsize>,
        hwnd_slot: &AtomicIsize,
        stop_requested: &AtomicBool,
    ) {
        let class_id = CLASS_COUNTER.fetch_add(1, Ordering::Relaxed);
        let class_name: Vec<u16> = format!("MyPassKeySessionMonitor_{class_id}\0")
            .encode_utf16()
            .collect();

        // SAFETY: Passing null returns the HMODULE of the current executable.
        let hinstance = unsafe { GetModuleHandleW(ptr::null()) };

        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(monitor_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: ptr::null_mut(),
            hCursor: ptr::null_mut(),
            hbrBackground: ptr::null_mut(),
            lpszMenuName: ptr::null(),
            lpszClassName: class_name.as_ptr(),
        };

        // SAFETY: `wc` is fully initialized and `class_name` is NUL-terminated UTF-16.
        let atom = unsafe { RegisterClassW(&wc) };
        if atom == 0 {
            return;
        }

        WINDOW_STATE.with(|cell| {
            *cell.borrow_mut() = Some(ThreadWindowState {
                tx,
                egui_ctx,
                main_hwnd,
                wts_registered: false,
                power_notify: 0,
            });
        });

        // Create a hidden top-level window (NOT `HWND_MESSAGE`) so it receives both
        // `WM_WTSSESSION_CHANGE` and broadcast `WM_POWERBROADCAST` notifications.
        // SAFETY: All pointers are either null or valid NUL-terminated UTF-16 buffers.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class_name.as_ptr(),
                class_name.as_ptr(),
                WS_OVERLAPPED,
                0,
                0,
                0,
                0,
                ptr::null_mut(),
                ptr::null_mut(),
                hinstance,
                ptr::null(),
            )
        };

        if hwnd.is_null() {
            WINDOW_STATE.with(|cell| {
                *cell.borrow_mut() = None;
            });
            // SAFETY: Class was successfully registered above with the same name & hinstance.
            unsafe {
                UnregisterClassW(class_name.as_ptr(), hinstance);
            }
            return;
        }

        // SAFETY: `hwnd` is a valid top-level window owned by the current thread.
        let wts_ok = unsafe { WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION) != 0 };
        // Register for Modern Standby (S0ix) as well as legacy S3 sleep/hibernate.
        // SAFETY: `hwnd` is a valid window handle and `DEVICE_NOTIFY_WINDOW_HANDLE` specifies HWND.
        let power_notify =
            unsafe { RegisterSuspendResumeNotification(hwnd, DEVICE_NOTIFY_WINDOW_HANDLE) };

        WINDOW_STATE.with(|cell| {
            if let Some(state) = cell.borrow_mut().as_mut() {
                state.wts_registered = wts_ok;
                state.power_notify = power_notify;
            }
        });

        hwnd_slot.store(hwnd as isize, Ordering::SeqCst);
        if stop_requested.load(Ordering::SeqCst) {
            // SAFETY: `hwnd` is valid on this thread.
            unsafe {
                PostMessageW(hwnd, WM_CLOSE, 0, 0);
            }
        }

        // Standard Win32 message loop for the hidden monitor window.
        // SAFETY: `MSG` is a POD Win32 struct valid when zero-initialized.
        let mut msg: MSG = unsafe { std::mem::zeroed() };
        loop {
            // SAFETY: `msg` points to valid writable memory on this thread's stack.
            let status = unsafe { GetMessageW(&mut msg, ptr::null_mut(), 0, 0) };
            if status <= 0 {
                break;
            }
            // SAFETY: `msg` was populated by `GetMessageW`.
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        hwnd_slot.store(0, Ordering::Release);
        WINDOW_STATE.with(|cell| {
            *cell.borrow_mut() = None;
        });
        // SAFETY: All windows of this class are destroyed and `class_name` is valid UTF-16.
        unsafe {
            UnregisterClassW(class_name.as_ptr(), hinstance);
        }
    }

    unsafe extern "system" fn monitor_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let handled = std::panic::catch_unwind(|| match msg {
            WM_WTSSESSION_CHANGE => {
                let code = wparam as u32;
                let event = match code {
                    WTS_SESSION_LOCK => Some(OsLockEvent::SessionLocked),
                    WTS_CONSOLE_DISCONNECT | WTS_REMOTE_DISCONNECT => {
                        Some(OsLockEvent::SessionDisconnected)
                    }
                    _ => None,
                };
                if let Some(ev) = event {
                    emit_event(ev);
                }
                Some(0)
            }
            WM_POWERBROADCAST => {
                if (wparam as u32) == PBT_APMSUSPEND {
                    emit_event(OsLockEvent::SystemSleep);
                    Some(1)
                } else {
                    None
                }
            }
            WM_CLOSE => {
                cleanup_registrations(hwnd);
                // SAFETY: `hwnd` is the monitor window currently receiving `WM_CLOSE`.
                unsafe {
                    DestroyWindow(hwnd);
                }
                Some(0)
            }
            WM_DESTROY => {
                cleanup_registrations(hwnd);
                // SAFETY: Ends the monitor thread's `GetMessageW` loop cleanly.
                unsafe {
                    PostQuitMessage(0);
                }
                Some(0)
            }
            _ => None,
        });

        match handled {
            Ok(Some(res)) => res,
            _ => {
                // SAFETY: Forwards unhandled messages to Windows default window procedure.
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
        }
    }

    fn emit_event(event: OsLockEvent) {
        WINDOW_STATE.with(|cell| {
            if let Some(state) = cell.borrow().as_ref() {
                let _ = state.tx.send(event);
                let main_hwnd = state.main_hwnd.load(Ordering::SeqCst);
                if main_hwnd != 0 {
                    crate::system_tray::wake_hidden_window(main_hwnd);
                }
                state.egui_ctx.request_repaint();
            }
        });
    }

    fn cleanup_registrations(hwnd: HWND) {
        WINDOW_STATE.with(|cell| {
            if let Some(state) = cell.borrow_mut().as_mut() {
                if state.power_notify != 0 {
                    // SAFETY: `power_notify` was returned by `RegisterSuspendResumeNotification`.
                    unsafe {
                        UnregisterSuspendResumeNotification(state.power_notify);
                    }
                    state.power_notify = 0;
                }
                if state.wts_registered {
                    // SAFETY: `hwnd` was registered via `WTSRegisterSessionNotification`.
                    unsafe {
                        WTSUnRegisterSessionNotification(hwnd);
                    }
                    state.wts_registered = false;
                }
            }
        });
    }

    #[cfg(test)]
    pub(super) fn create_and_test_affinity_window(
    ) -> (CaptureProtectionStatus, CaptureProtectionStatus) {
        let class_id = CLASS_COUNTER.fetch_add(1, Ordering::Relaxed);
        let class_name: Vec<u16> = format!("MyPassKeyAffinityTest_{class_id}\0")
            .encode_utf16()
            .collect();
        // SAFETY: Null returns current module handle.
        let hinstance = unsafe { GetModuleHandleW(ptr::null()) };
        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(DefWindowProcW),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: ptr::null_mut(),
            hCursor: ptr::null_mut(),
            hbrBackground: ptr::null_mut(),
            lpszMenuName: ptr::null(),
            lpszClassName: class_name.as_ptr(),
        };
        // SAFETY: Valid WNDCLASSW for unit test.
        let _ = unsafe { RegisterClassW(&wc) };
        // SAFETY: Creates a hidden top-level window for affinity testing.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class_name.as_ptr(),
                class_name.as_ptr(),
                WS_OVERLAPPED,
                0,
                0,
                100,
                100,
                ptr::null_mut(),
                ptr::null_mut(),
                hinstance,
                ptr::null(),
            )
        };
        let on_status = set_display_affinity(hwnd as isize, true);
        let off_status = set_display_affinity(hwnd as isize, false);
        // SAFETY: Cleans up the test window and class.
        unsafe {
            if !hwnd.is_null() {
                DestroyWindow(hwnd);
            }
            UnregisterClassW(class_name.as_ptr(), hinstance);
        }
        (on_status, off_status)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn os_lock_event_reasons_are_descriptive() {
        assert!(OsLockEvent::SessionLocked
            .lock_reason()
            .contains("Windows session locked"));
        assert!(OsLockEvent::SystemSleep.lock_reason().contains("sleep"));
        assert!(OsLockEvent::SessionDisconnected
            .lock_reason()
            .contains("disconnect"));
    }

    #[test]
    fn session_monitor_starts_and_stops_cleanly() {
        let ctx = egui::Context::default();
        let monitor = OsSessionMonitor::start(ctx);
        assert!(monitor.try_recv().is_none());
        drop(monitor);
    }

    #[cfg(windows)]
    #[test]
    fn set_window_display_affinity_toggles_cleanly_on_windows() {
        let (on_status, off_status) = win_ffi::create_and_test_affinity_window();
        assert!(
            on_status.is_active(),
            "expected capture protection to activate on Windows, got {on_status:?}"
        );
        assert_eq!(off_status, CaptureProtectionStatus::Disabled);
    }
}
