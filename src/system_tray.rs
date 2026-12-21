//! Windows system tray integration, global Quick-Search hotkey (`RegisterHotKey`),
//! active-monitor overlay positioning, and hidden-window wake helpers.
//!
//! All Win32 FFI calls are strictly isolated inside the private `#[cfg(windows)] mod win_ffi`
//! submodule; the rest of the application remains 100% safe Rust.

use std::sync::mpsc::Receiver;

use egui::{Pos2, Vec2};
use mypasskey::model::QuickSearchHotkey;

/// Asynchronous user actions emitted by the system tray icon, tray context menu, or global hotkey.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum TrayEvent {
    /// Show and focus the main MyPassKey window.
    ShowMainWindow,
    /// Hide the main MyPassKey window into the system tray.
    HideToTray,
    /// Summon (or toggle) the lightweight Quick-Search & Copy overlay.
    SummonQuickSearch {
        /// Foreground window before the hotkey/menu fired, so focus can return after copy/dismiss.
        prev_foreground: Option<isize>,
    },
    /// Immediately lock the vault from the tray menu.
    LockVault,
    /// Immediately wipe copied secrets from the clipboard.
    ClearClipboard,
    /// Gracefully exit the application.
    Quit,
}

/// Live OS registration status for the global Quick-Search hotkey.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum HotkeyStatus {
    /// Global hotkey is registered and actively listening.
    Active(QuickSearchHotkey),
    /// Global hotkey is disabled in Settings.
    Disabled,
    /// Another application has already registered this shortcut (`ERROR_HOTKEY_ALREADY_REGISTERED`).
    Conflict(QuickSearchHotkey),
    /// Platform does not support native Win32 global hotkeys.
    #[allow(dead_code)]
    Unsupported,
    /// Registration failed with a Win32 error code.
    Failed(u32),
}

/// Snapshot of UI runtime state shared with the tray thread for dynamic menu labels,
/// tooltip text, and zero-CPU hidden-window background ticks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(not(windows), allow(dead_code))]
pub struct TrayRuntimeState {
    pub is_unlocked: bool,
    pub hidden_in_tray: bool,
    pub quick_search_active: bool,
    pub has_clipboard_secret: bool,
    /// True while hidden in tray and a security timer (inactivity auto-lock, clipboard clear,
    /// or background worker) requires periodic `App::update` wakes.
    pub needs_background_tick: bool,
}

/// Background Windows system tray & global hotkey host.
pub struct SystemTrayHost {
    rx: Receiver<TrayEvent>,
    #[cfg(windows)]
    inner: Option<win_ffi::TrayHandle>,
}

impl SystemTrayHost {
    pub const fn is_supported_platform() -> bool {
        cfg!(windows)
    }

    /// Starts the system tray icon and registers the global Quick-Search hotkey (if enabled).
    #[cfg_attr(not(windows), allow(clippy::needless_pass_by_value))]
    pub fn start(
        egui_ctx: egui::Context,
        main_hwnd: Option<isize>,
        hotkey_enabled: bool,
        hotkey: QuickSearchHotkey,
    ) -> Self {
        #[cfg(windows)]
        {
            let (rx, inner) = win_ffi::spawn_tray_host(egui_ctx, main_hwnd, hotkey_enabled, hotkey);
            Self {
                rx,
                inner: Some(inner),
            }
        }
        #[cfg(not(windows))]
        {
            let _ = (egui_ctx, main_hwnd, hotkey_enabled, hotkey);
            let (_tx, rx) = std::sync::mpsc::channel();
            Self { rx }
        }
    }

    /// Registers the native main window handle so tray/hotkey events can wake a hidden window.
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

    /// Updates global hotkey enabled state and shortcut combination dynamically.
    pub fn update_hotkey(&self, enabled: bool, hotkey: QuickSearchHotkey) {
        #[cfg(windows)]
        if let Some(inner) = &self.inner {
            inner.update_hotkey(enabled, hotkey);
        }
        #[cfg(not(windows))]
        {
            let _ = (enabled, hotkey);
        }
    }

    /// Synchronizes vault lock state, visibility, and background timer needs with the tray host.
    pub fn update_state(&self, state: TrayRuntimeState) {
        #[cfg(windows)]
        if let Some(inner) = &self.inner {
            inner.update_state(state);
        }
        #[cfg(not(windows))]
        {
            let _ = state;
        }
    }

    /// Returns the current OS registration status of the global Quick-Search hotkey.
    pub fn hotkey_status(&self) -> HotkeyStatus {
        #[cfg(windows)]
        {
            self.inner
                .as_ref()
                .map_or(HotkeyStatus::Disabled, win_ffi::TrayHandle::hotkey_status)
        }
        #[cfg(not(windows))]
        {
            HotkeyStatus::Unsupported
        }
    }

    /// Drains any pending tray or global hotkey event without blocking.
    pub fn try_recv(&self) -> Option<TrayEvent> {
        self.rx.try_recv().ok()
    }
}

#[cfg(windows)]
impl Drop for SystemTrayHost {
    fn drop(&mut self) {
        if let Some(inner) = self.inner.take() {
            inner.shutdown();
        }
    }
}

/// Posts a `WM_PAINT` message directly to a hidden main window so `winit`/`eframe` runs
/// `App::update` without making the window visible.
pub fn wake_hidden_window(hwnd_raw: isize) {
    #[cfg(windows)]
    {
        win_ffi::wake_hidden_window(hwnd_raw);
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd_raw;
    }
}

/// Reliably activates and focuses `hwnd_raw` on Windows (even when summoned from the tray or
/// global hotkey while another application owns foreground focus).
pub fn force_foreground_window(hwnd_raw: isize) {
    #[cfg(windows)]
    {
        win_ffi::force_foreground_window(hwnd_raw);
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd_raw;
    }
}

/// Restores focus back to a previously focused application window after dismissing Quick-Search.
pub fn restore_foreground_window(hwnd_raw: isize) {
    #[cfg(windows)]
    {
        win_ffi::restore_foreground_window(hwnd_raw);
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd_raw;
    }
}

/// Computes the ideal logical top-left origin for a floating Quick-Search overlay centered
/// horizontally and placed in the upper third of the monitor containing the mouse cursor.
pub fn active_monitor_overlay_origin(
    overlay_logical_size: Vec2,
    pixels_per_point: f32,
) -> Option<Pos2> {
    #[cfg(windows)]
    {
        win_ffi::active_monitor_overlay_origin(overlay_logical_size, pixels_per_point)
    }
    #[cfg(not(windows))]
    {
        let _ = (overlay_logical_size, pixels_per_point);
        None
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod win_ffi {
    use std::cell::RefCell;
    use std::ptr;
    use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::sync::{Arc, Mutex};
    use std::thread::{self, JoinHandle};

    use egui::{pos2, Pos2, Vec2};
    use mypasskey::model::QuickSearchHotkey;
    use windows_sys::Win32::Foundation::{
        GetLastError, ERROR_HOTKEY_ALREADY_REGISTERED, HWND, LPARAM, LRESULT, POINT, WPARAM,
    };
    use windows_sys::Win32::Graphics::Gdi::{
        CreateBitmap, CreateDIBSection, DeleteObject, GetDC, GetMonitorInfoW, MonitorFromPoint,
        ReleaseDC, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, MONITORINFO,
        MONITOR_DEFAULTTONEAREST,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        RegisterHotKey, SetFocus, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT,
        VK_SPACE,
    };
    use windows_sys::Win32::UI::Shell::{
        Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
        NOTIFYICONDATAW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, BringWindowToTop, CreateIconIndirect, CreatePopupMenu, CreateWindowExW,
        DefWindowProcW, DestroyIcon, DestroyMenu, DestroyWindow, DispatchMessageW, GetCursorPos,
        GetForegroundWindow, GetMessageW, GetSystemMetrics, GetWindowThreadProcessId, IsIconic,
        IsWindow, KillTimer, LoadIconW, PostMessageW, PostQuitMessage, RegisterClassW,
        RegisterWindowMessageW, SetForegroundWindow, SetTimer, ShowWindow, TrackPopupMenu,
        TranslateMessage, UnregisterClassW, HICON, ICONINFO, IDI_APPLICATION, MF_GRAYED,
        MF_SEPARATOR, MF_STRING, MSG, SM_CXSMICON, SM_CYSMICON, SW_RESTORE, SW_SHOW, TPM_NONOTIFY,
        TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_APP, WM_CLOSE, WM_CONTEXTMENU, WM_DESTROY, WM_HOTKEY,
        WM_LBUTTONUP, WM_NULL, WM_PAINT, WM_RBUTTONUP, WM_TIMER, WNDCLASSW, WS_OVERLAPPED,
    };

    use super::{HotkeyStatus, TrayEvent, TrayRuntimeState};
    use crate::icons::APP_LOGO_PNG;

    static CLASS_COUNTER: AtomicU64 = AtomicU64::new(1);

    const TRAY_ICON_ID: u32 = 1;
    const HOTKEY_ID: i32 = 1;
    const TIMER_HEARTBEAT_ID: usize = 1;
    const HEARTBEAT_INTERVAL_MS: u32 = 1000;

    const WM_TRAY_ICON: u32 = WM_APP + 1;
    const WM_CMD_UPDATE_HOTKEY: u32 = WM_APP + 2;
    const WM_CMD_UPDATE_STATE: u32 = WM_APP + 3;

    const IDM_QUICK_SEARCH: usize = 1001;
    const IDM_SHOW_HIDE: usize = 1002;
    const IDM_LOCK: usize = 1003;
    const IDM_CLEAR_CLIP: usize = 1004;
    const IDM_QUIT: usize = 1005;

    #[derive(Clone, Copy)]
    struct HotkeyConfig {
        enabled: bool,
        hotkey: QuickSearchHotkey,
    }

    struct SharedTrayData {
        main_hwnd: AtomicIsize,
        hotkey_cfg: Mutex<HotkeyConfig>,
        hotkey_status: Mutex<HotkeyStatus>,
        runtime_state: Mutex<TrayRuntimeState>,
    }

    struct ThreadTrayState {
        tx: Sender<TrayEvent>,
        egui_ctx: egui::Context,
        shared: Arc<SharedTrayData>,
        hicon: HICON,
        owns_hicon: bool,
        tray_added: bool,
        hotkey_registered: bool,
        taskbar_created_msg: u32,
    }

    thread_local! {
        static TRAY_STATE: RefCell<Option<ThreadTrayState>> = const { RefCell::new(None) };
    }

    pub(super) struct TrayHandle {
        tray_hwnd: Arc<AtomicIsize>,
        stop_requested: Arc<AtomicBool>,
        shared: Arc<SharedTrayData>,
        join_handle: Option<JoinHandle<()>>,
    }

    impl TrayHandle {
        pub(super) fn set_main_hwnd(&self, hwnd_raw: isize) {
            self.shared.main_hwnd.store(hwnd_raw, Ordering::SeqCst);
        }

        pub(super) fn update_hotkey(&self, enabled: bool, hotkey: QuickSearchHotkey) {
            if let Ok(mut cfg) = self.shared.hotkey_cfg.lock() {
                cfg.enabled = enabled;
                cfg.hotkey = hotkey;
            }
            self.post_cmd(WM_CMD_UPDATE_HOTKEY);
        }

        pub(super) fn update_state(&self, state: TrayRuntimeState) {
            let changed = match self.shared.runtime_state.lock() {
                Ok(mut guard) => {
                    if *guard == state {
                        false
                    } else {
                        *guard = state;
                        true
                    }
                }
                Err(_) => false,
            };
            if changed {
                self.post_cmd(WM_CMD_UPDATE_STATE);
            }
        }

        pub(super) fn hotkey_status(&self) -> HotkeyStatus {
            self.shared
                .hotkey_status
                .lock()
                .map(|g| *g)
                .unwrap_or(HotkeyStatus::Disabled)
        }

        fn post_cmd(&self, msg: u32) {
            let raw = self.tray_hwnd.load(Ordering::SeqCst);
            if raw != 0 {
                // SAFETY: `raw` is a live top-level HWND created by the tray thread and cleared
                // to 0 before destruction; `PostMessageW` is thread-safe.
                unsafe {
                    PostMessageW(raw as HWND, msg, 0, 0);
                }
            }
        }

        pub(super) fn shutdown(mut self) {
            self.stop_requested.store(true, Ordering::SeqCst);
            let raw = self.tray_hwnd.load(Ordering::SeqCst);
            if raw != 0 {
                // SAFETY: `raw` is a live top-level HWND owned by the tray thread.
                unsafe {
                    PostMessageW(raw as HWND, WM_CLOSE, 0, 0);
                }
            }
            if let Some(handle) = self.join_handle.take() {
                let _ = handle.join();
            }
        }
    }

    pub(super) fn spawn_tray_host(
        egui_ctx: egui::Context,
        main_hwnd: Option<isize>,
        hotkey_enabled: bool,
        hotkey: QuickSearchHotkey,
    ) -> (Receiver<TrayEvent>, TrayHandle) {
        let (tx, rx) = mpsc::channel();
        let tray_hwnd = Arc::new(AtomicIsize::new(0));
        let stop_requested = Arc::new(AtomicBool::new(false));
        let shared = Arc::new(SharedTrayData {
            main_hwnd: AtomicIsize::new(main_hwnd.unwrap_or(0)),
            hotkey_cfg: Mutex::new(HotkeyConfig {
                enabled: hotkey_enabled,
                hotkey,
            }),
            hotkey_status: Mutex::new(if hotkey_enabled {
                HotkeyStatus::Active(hotkey)
            } else {
                HotkeyStatus::Disabled
            }),
            runtime_state: Mutex::new(TrayRuntimeState::default()),
        });

        let hwnd_thread = Arc::clone(&tray_hwnd);
        let stop_thread = Arc::clone(&stop_requested);
        let shared_thread = Arc::clone(&shared);

        let join_handle = thread::Builder::new()
            .name("mypasskey-system-tray".to_owned())
            .spawn(move || {
                run_tray_loop(tx, egui_ctx, shared_thread, &hwnd_thread, &stop_thread);
            })
            .ok();

        (
            rx,
            TrayHandle {
                tray_hwnd,
                stop_requested,
                shared,
                join_handle,
            },
        )
    }

    pub(super) fn wake_hidden_window(hwnd_raw: isize) {
        if hwnd_raw == 0 {
            return;
        }
        let hwnd = hwnd_raw as HWND;
        // SAFETY: `IsWindow` validates `hwnd`, and `PostMessageW` is thread-safe.
        // Posting an explicit `WM_PAINT` delivers directly to `winit`'s `WndProc` even when
        // `WS_VISIBLE` is cleared, letting `App::update` process events without flashing visible.
        unsafe {
            if IsWindow(hwnd) != 0 {
                PostMessageW(hwnd, WM_PAINT, 0, 0);
            }
        }
    }

    pub(super) fn current_foreground_window() -> Option<isize> {
        // SAFETY: `GetForegroundWindow` takes no arguments and returns NULL or an HWND.
        let fg = unsafe { GetForegroundWindow() };
        if fg.is_null() {
            None
        } else {
            Some(fg as isize)
        }
    }

    pub(super) fn force_foreground_window(hwnd_raw: isize) {
        if hwnd_raw == 0 {
            return;
        }
        let hwnd = hwnd_raw as HWND;
        // SAFETY: All handles are validated via `IsWindow` / null checks before Win32 calls.
        unsafe {
            if IsWindow(hwnd) == 0 {
                return;
            }
            if IsIconic(hwnd) != 0 {
                ShowWindow(hwnd, SW_RESTORE);
            } else {
                ShowWindow(hwnd, SW_SHOW);
            }

            let fg = GetForegroundWindow();
            if fg == hwnd {
                SetFocus(hwnd);
                return;
            }

            let cur_tid = GetCurrentThreadId();
            let fg_tid = if fg.is_null() {
                0
            } else {
                GetWindowThreadProcessId(fg, ptr::null_mut())
            };
            let target_tid = GetWindowThreadProcessId(hwnd, ptr::null_mut());

            let attached_fg =
                fg_tid != 0 && fg_tid != cur_tid && AttachThreadInput(cur_tid, fg_tid, 1) != 0;
            let attached_target = target_tid != 0
                && target_tid != cur_tid
                && target_tid != fg_tid
                && AttachThreadInput(cur_tid, target_tid, 1) != 0;

            BringWindowToTop(hwnd);
            SetForegroundWindow(hwnd);
            SetFocus(hwnd);

            if attached_target {
                AttachThreadInput(cur_tid, target_tid, 0);
            }
            if attached_fg {
                AttachThreadInput(cur_tid, fg_tid, 0);
            }
        }
    }

    pub(super) fn restore_foreground_window(hwnd_raw: isize) {
        if hwnd_raw == 0 {
            return;
        }
        let hwnd = hwnd_raw as HWND;
        // SAFETY: `IsWindow` ensures the previous target window still exists before restoring focus.
        unsafe {
            if IsWindow(hwnd) != 0 {
                SetForegroundWindow(hwnd);
            }
        }
    }

    pub(super) fn active_monitor_overlay_origin(
        overlay_logical_size: Vec2,
        pixels_per_point: f32,
    ) -> Option<Pos2> {
        let ppp = if pixels_per_point.is_finite() && pixels_per_point > 0.1 {
            pixels_per_point
        } else {
            1.0
        };
        let mut pt = POINT { x: 0, y: 0 };
        // SAFETY: `pt` is a valid writable `POINT` on the stack.
        let cursor_ok = unsafe { GetCursorPos(&mut pt) != 0 };
        if !cursor_ok {
            return None;
        }
        // SAFETY: `MonitorFromPoint` returns a valid `HMONITOR` with `MONITOR_DEFAULTTONEAREST`.
        let hmon = unsafe { MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST) };
        if hmon.is_null() {
            return None;
        }
        // SAFETY: `MONITORINFO` is POD and `cbSize` is initialized before `GetMonitorInfoW`.
        let mut info: MONITORINFO = unsafe { std::mem::zeroed() };
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if unsafe { GetMonitorInfoW(hmon, &mut info) } == 0 {
            return None;
        }

        let work = info.rcWork;
        let work_left = work.left as f32 / ppp;
        let work_top = work.top as f32 / ppp;
        let work_w = (work.right - work.left) as f32 / ppp;
        let work_h = (work.bottom - work.top) as f32 / ppp;

        let x = work_left + ((work_w - overlay_logical_size.x) * 0.5).max(16.0);
        let y = work_top + ((work_h - overlay_logical_size.y) * 0.28).max(24.0);
        Some(pos2(x.round(), y.round()))
    }

    fn run_tray_loop(
        tx: Sender<TrayEvent>,
        egui_ctx: egui::Context,
        shared: Arc<SharedTrayData>,
        tray_hwnd_slot: &AtomicIsize,
        stop_requested: &AtomicBool,
    ) {
        let class_id = CLASS_COUNTER.fetch_add(1, Ordering::Relaxed);
        let class_name = to_wide_nul(&format!("MyPassKeyTrayHost_{class_id}"));
        let taskbar_msg_name = to_wide_nul("TaskbarCreated");

        // SAFETY: Passing null returns the HMODULE of the current executable.
        let hinstance = unsafe { GetModuleHandleW(ptr::null()) };
        // SAFETY: `taskbar_msg_name` is a valid NUL-terminated UTF-16 string.
        let taskbar_created_msg = unsafe { RegisterWindowMessageW(taskbar_msg_name.as_ptr()) };

        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(tray_wnd_proc),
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

        let (hicon, owns_hicon) = create_tray_icon();

        TRAY_STATE.with(|cell| {
            *cell.borrow_mut() = Some(ThreadTrayState {
                tx,
                egui_ctx,
                shared,
                hicon,
                owns_hicon,
                tray_added: false,
                hotkey_registered: false,
                taskbar_created_msg,
            });
        });

        // Create a hidden top-level window (NOT `HWND_MESSAGE`) so it receives both
        // `TaskbarCreated` broadcasts and `WM_HOTKEY` / tray callbacks cleanly.
        // SAFETY: All pointers are null or valid NUL-terminated UTF-16 buffers.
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
            TRAY_STATE.with(|cell| {
                if let Some(state) = cell.borrow_mut().take() {
                    if state.owns_hicon && !state.hicon.is_null() {
                        // SAFETY: `hicon` was created via `CreateIconIndirect`.
                        unsafe {
                            DestroyIcon(state.hicon);
                        }
                    }
                }
            });
            // SAFETY: Class was registered above with the same name & hinstance.
            unsafe {
                UnregisterClassW(class_name.as_ptr(), hinstance);
            }
            return;
        }

        add_or_refresh_tray_icon(hwnd, false);
        apply_hotkey_config(hwnd);
        // SAFETY: `hwnd` is a live window owned by this thread.
        unsafe {
            SetTimer(hwnd, TIMER_HEARTBEAT_ID, HEARTBEAT_INTERVAL_MS, None);
        }

        tray_hwnd_slot.store(hwnd as isize, Ordering::SeqCst);
        if stop_requested.load(Ordering::SeqCst) {
            // SAFETY: `hwnd` is valid on this thread.
            unsafe {
                PostMessageW(hwnd, WM_CLOSE, 0, 0);
            }
        }

        // SAFETY: `MSG` is a POD Win32 struct valid when zero-initialized.
        let mut msg: MSG = unsafe { std::mem::zeroed() };
        loop {
            // SAFETY: `msg` points to valid writable stack memory.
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

        tray_hwnd_slot.store(0, Ordering::Release);
        TRAY_STATE.with(|cell| {
            if let Some(state) = cell.borrow_mut().take() {
                if state.owns_hicon && !state.hicon.is_null() {
                    // SAFETY: `hicon` was created via `CreateIconIndirect`.
                    unsafe {
                        DestroyIcon(state.hicon);
                    }
                }
            }
        });
        // SAFETY: All windows of this class are destroyed and `class_name` is valid UTF-16.
        unsafe {
            UnregisterClassW(class_name.as_ptr(), hinstance);
        }
    }

    unsafe extern "system" fn tray_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let handled = std::panic::catch_unwind(|| {
            let is_taskbar_created = TRAY_STATE.with(|cell| {
                cell.borrow()
                    .as_ref()
                    .is_some_and(|s| s.taskbar_created_msg != 0 && msg == s.taskbar_created_msg)
            });
            if is_taskbar_created {
                add_or_refresh_tray_icon(hwnd, false);
                return Some(0);
            }

            match msg {
                WM_TRAY_ICON => {
                    let mouse_msg = (lparam as u32) & 0xFFFF;
                    match mouse_msg {
                        WM_LBUTTONUP => {
                            emit_event(TrayEvent::ShowMainWindow);
                        }
                        WM_RBUTTONUP | WM_CONTEXTMENU => {
                            show_tray_context_menu(hwnd);
                        }
                        _ => {}
                    }
                    Some(0)
                }
                WM_HOTKEY => {
                    if (wparam as i32) == HOTKEY_ID {
                        let prev_fg = current_foreground_window();
                        emit_event(TrayEvent::SummonQuickSearch {
                            prev_foreground: prev_fg,
                        });
                    }
                    Some(0)
                }
                WM_CMD_UPDATE_HOTKEY => {
                    apply_hotkey_config(hwnd);
                    add_or_refresh_tray_icon(hwnd, true);
                    Some(0)
                }
                WM_CMD_UPDATE_STATE => {
                    add_or_refresh_tray_icon(hwnd, true);
                    Some(0)
                }
                WM_TIMER => {
                    if wparam == TIMER_HEARTBEAT_ID {
                        maybe_wake_for_background_timers();
                    }
                    Some(0)
                }
                WM_CLOSE => {
                    cleanup_tray_and_hotkey(hwnd);
                    // SAFETY: `hwnd` is the tray host window currently receiving `WM_CLOSE`.
                    unsafe {
                        DestroyWindow(hwnd);
                    }
                    Some(0)
                }
                WM_DESTROY => {
                    cleanup_tray_and_hotkey(hwnd);
                    // SAFETY: Ends the tray thread's `GetMessageW` loop cleanly.
                    unsafe {
                        PostQuitMessage(0);
                    }
                    Some(0)
                }
                _ => None,
            }
        });

        match handled {
            Ok(Some(res)) => res,
            _ => {
                // SAFETY: Forwards unhandled messages to Windows default window procedure.
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
        }
    }

    fn emit_event(event: TrayEvent) {
        TRAY_STATE.with(|cell| {
            if let Some(state) = cell.borrow().as_ref() {
                let _ = state.tx.send(event);
                let main_hwnd = state.shared.main_hwnd.load(Ordering::SeqCst);
                if main_hwnd != 0 {
                    wake_hidden_window(main_hwnd);
                }
                state.egui_ctx.request_repaint();
            }
        });
    }

    fn maybe_wake_for_background_timers() {
        TRAY_STATE.with(|cell| {
            if let Some(state) = cell.borrow().as_ref() {
                let rt = state
                    .shared
                    .runtime_state
                    .lock()
                    .map(|g| *g)
                    .unwrap_or_default();
                if rt.hidden_in_tray && rt.needs_background_tick {
                    let main_hwnd = state.shared.main_hwnd.load(Ordering::SeqCst);
                    if main_hwnd != 0 {
                        wake_hidden_window(main_hwnd);
                    }
                    state.egui_ctx.request_repaint();
                }
            }
        });
    }

    fn show_tray_context_menu(hwnd: HWND) {
        let prev_fg = current_foreground_window();
        let (rt, hotkey_cfg) = TRAY_STATE.with(|cell| {
            let guard = cell.borrow();
            let Some(state) = guard.as_ref() else {
                return (
                    TrayRuntimeState::default(),
                    HotkeyConfig {
                        enabled: true,
                        hotkey: QuickSearchHotkey::default(),
                    },
                );
            };
            let rt = state
                .shared
                .runtime_state
                .lock()
                .map(|g| *g)
                .unwrap_or_default();
            let hk = state
                .shared
                .hotkey_cfg
                .lock()
                .map(|g| *g)
                .unwrap_or(HotkeyConfig {
                    enabled: true,
                    hotkey: QuickSearchHotkey::default(),
                });
            (rt, hk)
        });

        // SAFETY: `CreatePopupMenu`, `AppendMenuW`, `GetCursorPos`, `SetForegroundWindow`,
        // `TrackPopupMenu`, `PostMessageW`, and `DestroyMenu` are called on the window's thread
        // with valid NUL-terminated UTF-16 strings.
        let selected_cmd = unsafe {
            let menu = CreatePopupMenu();
            if menu.is_null() {
                return;
            }

            let qs_label = if hotkey_cfg.enabled {
                format!("Quick Search\t{}", hotkey_cfg.hotkey.label())
            } else {
                "Quick Search".to_owned()
            };
            let qs_w = to_wide_nul(&qs_label);
            AppendMenuW(menu, MF_STRING, IDM_QUICK_SEARCH, qs_w.as_ptr());

            let show_label = if rt.hidden_in_tray || rt.quick_search_active {
                "Show MyPassKey"
            } else {
                "Hide to Tray"
            };
            let show_w = to_wide_nul(show_label);
            AppendMenuW(menu, MF_STRING, IDM_SHOW_HIDE, show_w.as_ptr());

            AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());

            let (lock_flags, lock_label) = if rt.is_unlocked {
                (MF_STRING, "Lock Vault")
            } else {
                (MF_STRING | MF_GRAYED, "Vault Locked")
            };
            let lock_w = to_wide_nul(lock_label);
            AppendMenuW(menu, lock_flags, IDM_LOCK, lock_w.as_ptr());

            let clip_flags = if rt.has_clipboard_secret {
                MF_STRING
            } else {
                MF_STRING | MF_GRAYED
            };
            let clip_w = to_wide_nul("Clear Clipboard");
            AppendMenuW(menu, clip_flags, IDM_CLEAR_CLIP, clip_w.as_ptr());

            AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());

            let quit_w = to_wide_nul("Quit MyPassKey");
            AppendMenuW(menu, MF_STRING, IDM_QUIT, quit_w.as_ptr());

            let mut pt = POINT { x: 0, y: 0 };
            GetCursorPos(&mut pt);
            SetForegroundWindow(hwnd);
            let cmd = TrackPopupMenu(
                menu,
                TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
                pt.x,
                pt.y,
                0,
                hwnd,
                ptr::null(),
            );
            PostMessageW(hwnd, WM_NULL, 0, 0);
            DestroyMenu(menu);
            cmd as usize
        };

        match selected_cmd {
            IDM_QUICK_SEARCH => emit_event(TrayEvent::SummonQuickSearch {
                prev_foreground: prev_fg,
            }),
            IDM_SHOW_HIDE => {
                if rt.hidden_in_tray || rt.quick_search_active {
                    emit_event(TrayEvent::ShowMainWindow);
                } else {
                    emit_event(TrayEvent::HideToTray);
                }
            }
            IDM_LOCK => emit_event(TrayEvent::LockVault),
            IDM_CLEAR_CLIP => emit_event(TrayEvent::ClearClipboard),
            IDM_QUIT => emit_event(TrayEvent::Quit),
            _ => {}
        }
    }

    fn apply_hotkey_config(hwnd: HWND) {
        TRAY_STATE.with(|cell| {
            let mut guard = cell.borrow_mut();
            let Some(state) = guard.as_mut() else {
                return;
            };

            if state.hotkey_registered {
                // SAFETY: `HOTKEY_ID` was registered on `hwnd` by this thread.
                unsafe {
                    UnregisterHotKey(hwnd, HOTKEY_ID);
                }
                state.hotkey_registered = false;
            }

            let cfg = state
                .shared
                .hotkey_cfg
                .lock()
                .map(|g| *g)
                .unwrap_or(HotkeyConfig {
                    enabled: false,
                    hotkey: QuickSearchHotkey::default(),
                });

            let status = if !cfg.enabled {
                HotkeyStatus::Disabled
            } else {
                let (mods, vk) = hotkey_to_win32(cfg.hotkey);
                // SAFETY: `hwnd` is a live window owned by this thread.
                let ok = unsafe { RegisterHotKey(hwnd, HOTKEY_ID, mods | MOD_NOREPEAT, vk) != 0 };
                if ok {
                    state.hotkey_registered = true;
                    HotkeyStatus::Active(cfg.hotkey)
                } else {
                    // SAFETY: Reads the calling thread's last Win32 error code.
                    let err = unsafe { GetLastError() };
                    if err == ERROR_HOTKEY_ALREADY_REGISTERED {
                        HotkeyStatus::Conflict(cfg.hotkey)
                    } else {
                        HotkeyStatus::Failed(err)
                    }
                }
            };

            if let Ok(mut slot) = state.shared.hotkey_status.lock() {
                *slot = status;
            }
            state.egui_ctx.request_repaint();
        });
    }

    fn add_or_refresh_tray_icon(hwnd: HWND, modify_only: bool) {
        TRAY_STATE.with(|cell| {
            let mut guard = cell.borrow_mut();
            let Some(state) = guard.as_mut() else {
                return;
            };

            let rt = state
                .shared
                .runtime_state
                .lock()
                .map(|g| *g)
                .unwrap_or_default();
            let hk_status = state
                .shared
                .hotkey_status
                .lock()
                .map(|g| *g)
                .unwrap_or(HotkeyStatus::Disabled);

            let lock_str = if rt.is_unlocked { "Unlocked" } else { "Locked" };
            let tip = match hk_status {
                HotkeyStatus::Active(hk) => format!("MyPassKey — {lock_str} ({})", hk.label()),
                _ => format!("MyPassKey — {lock_str}"),
            };

            // SAFETY: `NOTIFYICONDATAW` is POD and valid when zero-initialized with `cbSize` set.
            let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
            nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = hwnd;
            nid.uID = TRAY_ICON_ID;
            nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
            nid.uCallbackMessage = WM_TRAY_ICON;
            nid.hIcon = state.hicon;
            write_utf16_fixed(&tip, &mut nid.szTip);

            let action = if state.tray_added && modify_only {
                NIM_MODIFY
            } else {
                NIM_ADD
            };
            // SAFETY: `nid` is properly initialized and `hwnd` is owned by this thread.
            let ok = unsafe { Shell_NotifyIconW(action, &nid) != 0 };
            if action == NIM_ADD {
                state.tray_added = ok;
            } else if !ok {
                // Retry `NIM_ADD` in case the shell restarted before `TaskbarCreated` arrived.
                state.tray_added = unsafe { Shell_NotifyIconW(NIM_ADD, &nid) != 0 };
            }
        });
    }

    fn cleanup_tray_and_hotkey(hwnd: HWND) {
        // SAFETY: `hwnd` is owned by this thread.
        unsafe {
            KillTimer(hwnd, TIMER_HEARTBEAT_ID);
        }
        TRAY_STATE.with(|cell| {
            if let Some(state) = cell.borrow_mut().as_mut() {
                if state.hotkey_registered {
                    // SAFETY: `HOTKEY_ID` was registered on `hwnd` by this thread.
                    unsafe {
                        UnregisterHotKey(hwnd, HOTKEY_ID);
                    }
                    state.hotkey_registered = false;
                }
                if state.tray_added {
                    // SAFETY: `NOTIFYICONDATAW` is POD; deleting only needs `cbSize`, `hWnd`, `uID`.
                    let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
                    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
                    nid.hWnd = hwnd;
                    nid.uID = TRAY_ICON_ID;
                    unsafe {
                        Shell_NotifyIconW(NIM_DELETE, &nid);
                    }
                    state.tray_added = false;
                }
            }
        });
    }

    pub(super) fn hotkey_to_win32(hotkey: QuickSearchHotkey) -> (u32, u32) {
        match hotkey {
            QuickSearchHotkey::CtrlShiftSpace => (MOD_CONTROL | MOD_SHIFT, u32::from(VK_SPACE)),
            QuickSearchHotkey::CtrlAltSpace => (MOD_CONTROL | MOD_ALT, u32::from(VK_SPACE)),
            QuickSearchHotkey::CtrlShiftP => (MOD_CONTROL | MOD_SHIFT, u32::from(b'P')),
            QuickSearchHotkey::CtrlAltK => (MOD_CONTROL | MOD_ALT, u32::from(b'K')),
            QuickSearchHotkey::CtrlShiftK => (MOD_CONTROL | MOD_SHIFT, u32::from(b'K')),
        }
    }

    /// Creates a crisp alpha-blended `HICON` from the embedded app logo PNG, falling back to the
    /// standard Win32 application icon if image decoding or GDI allocation fails.
    pub(super) fn create_tray_icon() -> (HICON, bool) {
        if let Some(icon) = create_icon_from_png_bytes(APP_LOGO_PNG) {
            return (icon, true);
        }
        // SAFETY: Loading a system-defined standard icon returns a shared non-owned handle.
        let fallback = unsafe { LoadIconW(ptr::null_mut(), IDI_APPLICATION) };
        (fallback, false)
    }

    fn create_icon_from_png_bytes(png_bytes: &[u8]) -> Option<HICON> {
        let decoded = image::load_from_memory(png_bytes).ok()?;
        // SAFETY: `GetSystemMetrics` reads standard small icon dimensions.
        let target_w = unsafe { GetSystemMetrics(SM_CXSMICON) }.clamp(16, 64) as u32;
        let target_h = unsafe { GetSystemMetrics(SM_CYSMICON) }.clamp(16, 64) as u32;
        let resized = decoded
            .resize_exact(target_w, target_h, image::imageops::FilterType::Lanczos3)
            .to_rgba8();

        let width = target_w as i32;
        let height = target_h as i32;
        let pixel_count = (target_w as usize).checked_mul(target_h as usize)?;
        let byte_len = pixel_count.checked_mul(4)?;

        // SAFETY: `BITMAPINFO` is POD and initialized with explicit dimensions & format.
        let mut bmi: BITMAPINFO = unsafe { std::mem::zeroed() };
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height, // top-down DIB
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            biSizeImage: byte_len as u32,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        };

        let mut bits_ptr: *mut core::ffi::c_void = ptr::null_mut();
        // SAFETY: `GetDC(null)` acquires the screen DC; released unconditionally below.
        let hdc = unsafe { GetDC(ptr::null_mut()) };
        // SAFETY: `CreateDIBSection` allocates a `byte_len`-byte 32-bit BGRA bitmap buffer.
        let color_bmp: HBITMAP = unsafe {
            CreateDIBSection(hdc, &bmi, DIB_RGB_COLORS, &mut bits_ptr, ptr::null_mut(), 0)
        };
        if !hdc.is_null() {
            // SAFETY: Matches `GetDC(null)` above.
            unsafe {
                ReleaseDC(ptr::null_mut(), hdc);
            }
        }
        if color_bmp.is_null() || bits_ptr.is_null() {
            if !color_bmp.is_null() {
                // SAFETY: Valid GDI bitmap handle.
                unsafe {
                    DeleteObject(color_bmp);
                }
            }
            return None;
        }

        // Write BGRA pixels into the allocated DIB buffer.
        // SAFETY: `bits_ptr` points to `byte_len` writable bytes owned by `color_bmp`.
        let dst = unsafe { std::slice::from_raw_parts_mut(bits_ptr.cast::<u8>(), byte_len) };
        for (src_px, dst_px) in resized
            .as_raw()
            .chunks_exact(4)
            .zip(dst.chunks_exact_mut(4))
        {
            dst_px[0] = src_px[2]; // B
            dst_px[1] = src_px[1]; // G
            dst_px[2] = src_px[0]; // R
            dst_px[3] = src_px[3]; // A
        }

        // SAFETY: Allocates a 1-bpp mask bitmap of matching dimensions.
        let mask_bmp = unsafe { CreateBitmap(width, height, 1, 1, ptr::null()) };
        if mask_bmp.is_null() {
            // SAFETY: Valid GDI bitmap handle.
            unsafe {
                DeleteObject(color_bmp);
            }
            return None;
        }

        let icon_info = ICONINFO {
            fIcon: 1,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask_bmp,
            hbmColor: color_bmp,
        };
        // SAFETY: `icon_info` references two valid GDI bitmaps; `CreateIconIndirect` clones them.
        let hicon = unsafe { CreateIconIndirect(&icon_info) };

        // SAFETY: Release temporary GDI bitmaps now that `CreateIconIndirect` has copied them.
        unsafe {
            DeleteObject(color_bmp);
            DeleteObject(mask_bmp);
        }

        if hicon.is_null() {
            None
        } else {
            Some(hicon)
        }
    }

    fn to_wide_nul(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn write_utf16_fixed(s: &str, dest: &mut [u16]) {
        dest.fill(0);
        let max_units = dest.len().saturating_sub(1);
        for (slot, unit) in dest.iter_mut().take(max_units).zip(s.encode_utf16()) {
            *slot = unit;
        }
    }

    #[cfg(test)]
    pub(super) fn destroy_test_icon(hicon: HICON, owned: bool) {
        if owned && !hicon.is_null() {
            // SAFETY: Destroys an HICON created in unit tests.
            unsafe {
                DestroyIcon(hicon);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_host_starts_updates_and_shuts_down_cleanly() {
        let ctx = egui::Context::default();
        let host = SystemTrayHost::start(ctx, None, false, QuickSearchHotkey::CtrlShiftSpace);
        assert!(host.try_recv().is_none());
        host.update_state(TrayRuntimeState {
            is_unlocked: true,
            hidden_in_tray: false,
            quick_search_active: false,
            has_clipboard_secret: true,
            needs_background_tick: false,
        });
        #[cfg(windows)]
        assert_eq!(host.hotkey_status(), HotkeyStatus::Disabled);
        #[cfg(not(windows))]
        assert_eq!(host.hotkey_status(), HotkeyStatus::Unsupported);
        drop(host);
    }

    #[cfg(windows)]
    #[test]
    fn tray_icon_builds_from_embedded_logo_png() {
        let (hicon, owned) = win_ffi::create_tray_icon();
        assert!(!hicon.is_null());
        assert!(
            owned,
            "expected embedded logo PNG to produce an owned HICON"
        );
        win_ffi::destroy_test_icon(hicon, owned);
    }

    #[cfg(windows)]
    #[test]
    fn active_monitor_overlay_origin_returns_finite_coords() {
        if let Some(pos) = active_monitor_overlay_origin(Vec2::new(560.0, 440.0), 1.0) {
            assert!(pos.x.is_finite());
            assert!(pos.y.is_finite());
        }
    }

    #[cfg(windows)]
    #[test]
    fn all_quick_search_hotkeys_map_to_valid_win32_pairs() {
        for &hk in QuickSearchHotkey::ALL {
            let (mods, vk) = win_ffi::hotkey_to_win32(hk);
            assert_ne!(mods, 0);
            assert_ne!(vk, 0);
        }
    }
}
