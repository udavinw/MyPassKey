//! Authenticated local loopback IPC bridge for `mypasskey-native-host` and Windows
//! per-user (`HKCU`) Native Messaging manifest & registry installation for Chrome, Edge, and Firefox.
//!
//! All Win32 registry FFI calls are strictly isolated inside `#[cfg(windows)] mod win_reg`.

use std::fs;
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use mypasskey::native_messaging::{
    bridge_endpoint_path, chromium_native_manifest_json, firefox_native_manifest_json,
    read_native_message, tokens_equal_ct, write_native_message, BridgeEndpoint, BridgeWireRequest,
    ExtensionRequest, ExtensionResponse, NATIVE_HOST_EXE_NAME, PROTOCOL_VERSION,
};
#[cfg(windows)]
use mypasskey::storage::app_data_dir;
use mypasskey::storage::write_private_file_atomic;
use rand::rngs::OsRng;
use rand::RngCore;
use zeroize::{Zeroize, Zeroizing};

use crate::system_tray::wake_hidden_window;

const ACCEPT_POLL_INTERVAL: Duration = Duration::from_millis(80);
const CLIENT_IO_TIMEOUT: Duration = Duration::from_secs(4);
const UI_REPLY_TIMEOUT: Duration = Duration::from_secs(4);
const MAX_CONCURRENT_CLIENTS: usize = 4;

/// Request forwarded from `mypasskey-native-host` to the UI thread along with its reply channel.
pub struct IncomingBridgeRequest {
    pub request: ExtensionRequest,
    pub reply_tx: Sender<ExtensionResponse>,
}

/// Live local loopback server accepting authenticated requests from `mypasskey-native-host`.
pub struct BrowserBridgeServer {
    rx: Receiver<IncomingBridgeRequest>,
    stop: Arc<AtomicBool>,
    main_hwnd: Arc<AtomicIsize>,
    #[cfg(test)]
    port: u16,
    endpoint_path: PathBuf,
    join_handle: Option<JoinHandle<()>>,
}

impl BrowserBridgeServer {
    /// Starts an ephemeral loopback bridge on `127.0.0.1:0` protected by a freshly generated
    /// 256-bit CSPRNG token written to `%APPDATA%\MyPassKey\native_bridge.json`.
    pub fn start(egui_ctx: egui::Context, main_hwnd: Option<isize>) -> Result<Self, String> {
        let Some(endpoint_path) = bridge_endpoint_path() else {
            return Err("Could not determine MyPassKey application data directory.".to_owned());
        };
        Self::start_with_endpoint_path(egui_ctx, main_hwnd, endpoint_path)
    }

    fn start_with_endpoint_path(
        egui_ctx: egui::Context,
        main_hwnd: Option<isize>,
        endpoint_path: PathBuf,
    ) -> Result<Self, String> {
        let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))
            .map_err(|e| format!("Could not bind local browser bridge: {e}"))?;
        let port = listener
            .local_addr()
            .map_err(|e| format!("Could not inspect local bridge port: {e}"))?
            .port();
        listener
            .set_nonblocking(true)
            .map_err(|e| format!("Could not configure local bridge listener: {e}"))?;

        let token = Arc::new(generate_session_token());
        let mut endpoint = BridgeEndpoint {
            version: PROTOCOL_VERSION,
            port,
            token: (**token).clone(),
            pid: std::process::id(),
        };
        let mut json = Zeroizing::new(
            serde_json::to_vec_pretty(&endpoint)
                .map_err(|e| format!("Failed to serialize bridge descriptor: {e}"))?,
        );
        endpoint.zeroize();
        write_private_file_atomic(&endpoint_path, &json)
            .map_err(|e| format!("Could not write bridge descriptor: {e}"))?;
        json.zeroize();

        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let hwnd_slot = Arc::new(AtomicIsize::new(main_hwnd.unwrap_or(0)));

        let stop_thread = Arc::clone(&stop);
        let hwnd_thread = Arc::clone(&hwnd_slot);
        let join_handle = thread::Builder::new()
            .name("mypasskey-browser-bridge".to_owned())
            .spawn(move || {
                run_bridge_loop(
                    &listener,
                    &token,
                    &tx,
                    &egui_ctx,
                    &hwnd_thread,
                    &stop_thread,
                );
            })
            .map_err(|e| format!("Could not spawn browser bridge thread: {e}"))?;

        Ok(Self {
            rx,
            stop,
            main_hwnd: hwnd_slot,
            #[cfg(test)]
            port,
            endpoint_path,
            join_handle: Some(join_handle),
        })
    }

    pub fn set_main_hwnd(&self, hwnd_raw: isize) {
        self.main_hwnd.store(hwnd_raw, Ordering::SeqCst);
    }

    #[cfg(test)]
    pub const fn port(&self) -> u16 {
        self.port
    }

    /// Drains any pending browser extension request without blocking.
    pub fn try_recv(&self) -> Option<IncomingBridgeRequest> {
        self.rx.try_recv().ok()
    }
}

impl Drop for BrowserBridgeServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = fs::remove_file(&self.endpoint_path);
        if let Some(handle) = self.join_handle.take() {
            let _ = handle.join();
        }
    }
}

fn generate_session_token() -> Zeroizing<String> {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    let mut hex = String::with_capacity(64);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(hex, "{b:02x}");
    }
    bytes.zeroize();
    Zeroizing::new(hex)
}

struct ActiveClientGuard(Arc<AtomicUsize>);

impl Drop for ActiveClientGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

fn run_bridge_loop(
    listener: &TcpListener,
    session_token: &Arc<Zeroizing<String>>,
    tx: &Sender<IncomingBridgeRequest>,
    egui_ctx: &egui::Context,
    main_hwnd: &Arc<AtomicIsize>,
    stop: &AtomicBool,
) {
    let active_clients = Arc::new(AtomicUsize::new(0));
    while !stop.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((mut stream, peer)) => {
                if !peer.ip().is_loopback() {
                    continue;
                }
                let prev = active_clients.fetch_add(1, Ordering::AcqRel);
                if prev >= MAX_CONCURRENT_CLIENTS {
                    active_clients.fetch_sub(1, Ordering::AcqRel);
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_write_timeout(Some(Duration::from_millis(250)));
                    let busy = ExtensionResponse::err(
                        "busy",
                        "Too many simultaneous browser extension requests.",
                    );
                    if let Ok(encoded) = serde_json::to_vec(&busy) {
                        let _ = write_native_message(&mut stream, &encoded);
                    }
                    continue;
                }

                let guard = ActiveClientGuard(Arc::clone(&active_clients));
                let token_clone = Arc::clone(session_token);
                let tx_clone = tx.clone();
                let ctx_clone = egui_ctx.clone();
                let hwnd_clone = Arc::clone(main_hwnd);
                let spawn_res = thread::Builder::new()
                    .name("mypasskey-bridge-client".to_owned())
                    .spawn(move || {
                        let _guard = guard;
                        handle_client_stream(
                            stream,
                            token_clone.as_str(),
                            &tx_clone,
                            &ctx_clone,
                            &hwnd_clone,
                        );
                    });
                if spawn_res.is_err() {
                    // Thread spawn failed; ActiveClientGuard already moved or dropped.
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(ACCEPT_POLL_INTERVAL);
            }
            Err(_) => {
                thread::sleep(ACCEPT_POLL_INTERVAL);
            }
        }
    }
}

fn handle_client_stream(
    mut stream: TcpStream,
    expected_token: &str,
    tx: &Sender<IncomingBridgeRequest>,
    egui_ctx: &egui::Context,
    main_hwnd: &AtomicIsize,
) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(CLIENT_IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(CLIENT_IO_TIMEOUT));

    let Ok(Some(mut raw)) = read_native_message(&mut stream) else {
        return;
    };

    let mut response = match serde_json::from_slice::<BridgeWireRequest>(&raw) {
        Ok(mut wire) => {
            let authed = tokens_equal_ct(expected_token, &wire.token);
            wire.token.zeroize();
            if !authed {
                wire.request.zeroize();
                ExtensionResponse::err("unauthorized", "Invalid bridge session token.")
            } else {
                let (reply_tx, reply_rx) = mpsc::channel();
                let sent = tx.send(IncomingBridgeRequest {
                    request: wire.request,
                    reply_tx,
                });
                if sent.is_err() {
                    ExtensionResponse::err("app_shutting_down", "MyPassKey is closing.")
                } else {
                    let hwnd = main_hwnd.load(Ordering::SeqCst);
                    if hwnd != 0 {
                        wake_hidden_window(hwnd);
                    }
                    egui_ctx.request_repaint();

                    match reply_rx.recv_timeout(UI_REPLY_TIMEOUT) {
                        Ok(resp) => resp,
                        Err(_) => ExtensionResponse::err(
                            "timeout",
                            "Timed out waiting for MyPassKey to process the request.",
                        ),
                    }
                }
            }
        }
        Err(err) => ExtensionResponse::err(
            "invalid_request",
            format!("Malformed bridge wire request: {err}"),
        ),
    };
    raw.zeroize();

    if let Ok(mut encoded) = serde_json::to_vec(&response) {
        let _ = write_native_message(&mut stream, &encoded);
        encoded.zeroize();
    }
    response.zeroize();
}

/// Live registration status for the Chrome, Edge, and Firefox Native Messaging manifests.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BrowserRegistrationStatus {
    pub host_exe_path: Option<PathBuf>,
    pub chrome_registered: bool,
    pub edge_registered: bool,
    pub firefox_registered: bool,
}

impl BrowserRegistrationStatus {
    pub const fn any_registered(&self) -> bool {
        self.chrome_registered || self.edge_registered || self.firefox_registered
    }
}

/// Locates `mypasskey-native-host.exe` next to the currently running executable.
pub fn locate_native_host_exe() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let candidate = dir.join(NATIVE_HOST_EXE_NAME);
    if candidate.is_file() {
        return Some(candidate);
    }
    None
}

/// Directory storing the generated Native Messaging manifest JSON files (Windows).
#[cfg(windows)]
pub fn native_manifests_dir() -> Option<PathBuf> {
    app_data_dir().map(|d| d.join("native-messaging"))
}

/// Writes the Chromium & Firefox Native Messaging manifests and registers them per-user
/// (Windows `HKCU` registry keys, macOS `~/Library/Application Support/...`, or Linux
/// `~/.config/...` & `~/.mozilla/native-messaging-hosts/...` — no admin rights required).
pub fn register_native_messaging_hosts(
    chrome_extension_ids: &[String],
) -> Result<BrowserRegistrationStatus, String> {
    let host_exe = locate_native_host_exe().ok_or_else(|| {
        format!(
            "Could not find {NATIVE_HOST_EXE_NAME} next to MyPassKey. Build or install both binaries together."
        )
    })?;
    let host_str = host_exe.to_string_lossy().into_owned();
    let chromium_json = chromium_native_manifest_json(&host_str, chrome_extension_ids);
    let firefox_json = firefox_native_manifest_json(&host_str);

    #[cfg(windows)]
    {
        let manifests_dir = native_manifests_dir()
            .ok_or_else(|| "Could not determine application data directory.".to_owned())?;
        fs::create_dir_all(&manifests_dir)
            .map_err(|e| format!("Could not create native messaging folder: {e}"))?;

        let chromium_path = manifests_dir.join("com.mypasskey.native.chromium.json");
        let firefox_path = manifests_dir.join("com.mypasskey.native.firefox.json");

        fs::write(&chromium_path, &chromium_json)
            .map_err(|e| format!("Could not write Chrome/Edge manifest: {e}"))?;
        fs::write(&firefox_path, &firefox_json)
            .map_err(|e| format!("Could not write Firefox manifest: {e}"))?;

        win_reg::register_hkcu_manifests(&chromium_path, &firefox_path)?;
    }

    #[cfg(not(windows))]
    {
        unix_reg::register_user_manifests(&chromium_json, &firefox_json)?;
    }

    Ok(query_registration_status())
}

/// Removes per-user Native Messaging registry keys / manifest JSON files.
pub fn unregister_native_messaging_hosts() -> Result<BrowserRegistrationStatus, String> {
    #[cfg(windows)]
    {
        win_reg::unregister_hkcu_manifests();
        if let Some(dir) = native_manifests_dir() {
            let _ = fs::remove_file(dir.join("com.mypasskey.native.chromium.json"));
            let _ = fs::remove_file(dir.join("com.mypasskey.native.firefox.json"));
        }
    }
    #[cfg(not(windows))]
    {
        unix_reg::unregister_user_manifests();
    }
    Ok(query_registration_status())
}

/// Queries whether the native host binary is present and registered for Chrome, Edge, and Firefox.
pub fn query_registration_status() -> BrowserRegistrationStatus {
    let host_exe_path = locate_native_host_exe();
    #[cfg(windows)]
    {
        let (chrome, edge, firefox) = win_reg::query_hkcu_registration();
        BrowserRegistrationStatus {
            host_exe_path,
            chrome_registered: chrome,
            edge_registered: edge,
            firefox_registered: firefox,
        }
    }
    #[cfg(not(windows))]
    {
        let (chrome, edge, firefox) = unix_reg::query_user_registration();
        BrowserRegistrationStatus {
            host_exe_path,
            chrome_registered: chrome,
            edge_registered: edge,
            firefox_registered: firefox,
        }
    }
}

#[cfg(not(windows))]
mod unix_reg {
    use std::fs;
    use std::path::{Path, PathBuf};

    use mypasskey::native_messaging::NATIVE_HOST_NAME;

    fn manifest_filename() -> String {
        format!("{NATIVE_HOST_NAME}.json")
    }

    fn browser_manifest_paths() -> Option<(PathBuf, PathBuf, PathBuf)> {
        let home = PathBuf::from(std::env::var_os("HOME")?);
        let file = manifest_filename();
        #[cfg(target_os = "macos")]
        {
            let app_support = home.join("Library").join("Application Support");
            Some((
                app_support
                    .join("Google")
                    .join("Chrome")
                    .join("NativeMessagingHosts")
                    .join(&file),
                app_support
                    .join("Microsoft Edge")
                    .join("NativeMessagingHosts")
                    .join(&file),
                app_support
                    .join("Mozilla")
                    .join("NativeMessagingHosts")
                    .join(&file),
            ))
        }
        #[cfg(not(target_os = "macos"))]
        {
            let config = home.join(".config");
            Some((
                config
                    .join("google-chrome")
                    .join("NativeMessagingHosts")
                    .join(&file),
                config
                    .join("microsoft-edge")
                    .join("NativeMessagingHosts")
                    .join(&file),
                home.join(".mozilla")
                    .join("native-messaging-hosts")
                    .join(&file),
            ))
        }
    }

    fn write_manifest(path: &Path, content: &str) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Could not create {}: {e}", parent.display()))?;
        }
        fs::write(path, content).map_err(|e| format!("Could not write {}: {e}", path.display()))
    }

    pub(super) fn register_user_manifests(
        chromium_json: &str,
        firefox_json: &str,
    ) -> Result<(), String> {
        let Some((chrome, edge, firefox)) = browser_manifest_paths() else {
            return Err("Could not determine HOME directory for Native Messaging.".to_owned());
        };
        write_manifest(&chrome, chromium_json)?;
        write_manifest(&edge, chromium_json)?;
        write_manifest(&firefox, firefox_json)?;
        Ok(())
    }

    pub(super) fn unregister_user_manifests() {
        if let Some((chrome, edge, firefox)) = browser_manifest_paths() {
            let _ = fs::remove_file(chrome);
            let _ = fs::remove_file(edge);
            let _ = fs::remove_file(firefox);
        }
    }

    pub(super) fn query_user_registration() -> (bool, bool, bool) {
        match browser_manifest_paths() {
            Some((chrome, edge, firefox)) => (chrome.is_file(), edge.is_file(), firefox.is_file()),
            None => (false, false, false),
        }
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod win_reg {
    use std::path::Path;
    use std::ptr;

    use mypasskey::native_messaging::NATIVE_HOST_NAME;
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegDeleteKeyW, RegOpenKeyExW, RegQueryValueExW,
        RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE,
        REG_SZ,
    };

    const CHROME_SUBKEY: &str = r"Software\Google\Chrome\NativeMessagingHosts";
    const EDGE_SUBKEY: &str = r"Software\Microsoft\Edge\NativeMessagingHosts";
    const FIREFOX_SUBKEY: &str = r"Software\Mozilla\NativeMessagingHosts";

    fn to_wide_nul(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn full_host_subkey(base: &str) -> String {
        format!(r"{base}\{NATIVE_HOST_NAME}")
    }

    fn write_default_sz(subkey: &str, value: &str) -> Result<(), String> {
        let subkey_w = to_wide_nul(subkey);
        let value_w = to_wide_nul(value);
        let mut hkey: HKEY = ptr::null_mut();
        // SAFETY: `subkey_w` is NUL-terminated UTF-16 and `hkey` receives the opened handle.
        let status = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                subkey_w.as_ptr(),
                0,
                ptr::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                ptr::null(),
                &mut hkey,
                ptr::null_mut(),
            )
        };
        if status != ERROR_SUCCESS {
            return Err(format!(
                "Could not create registry key HKCU\\{subkey} (error {status})"
            ));
        }

        let byte_len = (value_w.len() * std::mem::size_of::<u16>()) as u32;
        // SAFETY: `hkey` is valid and `value_w` is NUL-terminated UTF-16 of `byte_len` bytes.
        let set_status = unsafe {
            RegSetValueExW(
                hkey,
                ptr::null(),
                0,
                REG_SZ,
                value_w.as_ptr().cast::<u8>(),
                byte_len,
            )
        };
        // SAFETY: Matches `RegCreateKeyExW` above.
        unsafe {
            RegCloseKey(hkey);
        }
        if set_status != ERROR_SUCCESS {
            return Err(format!(
                "Could not write registry value HKCU\\{subkey} (error {set_status})"
            ));
        }
        Ok(())
    }

    fn delete_key(subkey: &str) {
        let subkey_w = to_wide_nul(subkey);
        // SAFETY: `subkey_w` is NUL-terminated UTF-16.
        unsafe {
            RegDeleteKeyW(HKEY_CURRENT_USER, subkey_w.as_ptr());
        }
    }

    fn is_registered_manifest_present(subkey: &str) -> bool {
        let subkey_w = to_wide_nul(subkey);
        let mut hkey: HKEY = ptr::null_mut();
        // SAFETY: Opens `HKCU\<subkey>` read-only.
        let open_status =
            unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey_w.as_ptr(), 0, KEY_READ, &mut hkey) };
        if open_status != ERROR_SUCCESS || hkey.is_null() {
            return false;
        }

        let mut val_type: u32 = 0;
        let mut byte_len: u32 = 0;
        // SAFETY: Queries size of default REG_SZ value.
        let size_status = unsafe {
            RegQueryValueExW(
                hkey,
                ptr::null(),
                ptr::null_mut(),
                &mut val_type,
                ptr::null_mut(),
                &mut byte_len,
            )
        };
        if size_status != ERROR_SUCCESS || val_type != REG_SZ || !(2..=65536).contains(&byte_len) {
            // SAFETY: Closes opened registry key.
            unsafe {
                RegCloseKey(hkey);
            }
            return false;
        }

        let unit_len = (byte_len as usize).div_ceil(2);
        let mut buf = vec![0u16; unit_len];
        // SAFETY: `buf` has capacity for at least `byte_len` bytes.
        let read_status = unsafe {
            RegQueryValueExW(
                hkey,
                ptr::null(),
                ptr::null_mut(),
                &mut val_type,
                buf.as_mut_ptr().cast::<u8>(),
                &mut byte_len,
            )
        };
        // SAFETY: Closes opened registry key.
        unsafe {
            RegCloseKey(hkey);
        }
        if read_status != ERROR_SUCCESS {
            return false;
        }

        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let path_str = String::from_utf16_lossy(&buf[..end]);
        Path::new(path_str.trim()).is_file()
    }

    pub(super) fn register_hkcu_manifests(
        chromium_manifest: &Path,
        firefox_manifest: &Path,
    ) -> Result<(), String> {
        let chromium_str = chromium_manifest.to_string_lossy().into_owned();
        let firefox_str = firefox_manifest.to_string_lossy().into_owned();
        write_default_sz(&full_host_subkey(CHROME_SUBKEY), &chromium_str)?;
        write_default_sz(&full_host_subkey(EDGE_SUBKEY), &chromium_str)?;
        write_default_sz(&full_host_subkey(FIREFOX_SUBKEY), &firefox_str)?;
        Ok(())
    }

    pub(super) fn unregister_hkcu_manifests() {
        delete_key(&full_host_subkey(CHROME_SUBKEY));
        delete_key(&full_host_subkey(EDGE_SUBKEY));
        delete_key(&full_host_subkey(FIREFOX_SUBKEY));
    }

    pub(super) fn query_hkcu_registration() -> (bool, bool, bool) {
        (
            is_registered_manifest_present(&full_host_subkey(CHROME_SUBKEY)),
            is_registered_manifest_present(&full_host_subkey(EDGE_SUBKEY)),
            is_registered_manifest_present(&full_host_subkey(FIREFOX_SUBKEY)),
        )
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use mypasskey::native_messaging::ResponsePayload;

    #[test]
    fn authenticated_bridge_accepts_valid_token_rejects_bad_token_and_cleans_up() {
        let dir = std::env::temp_dir().join(format!("mypasskey_bridge_{}", uuid::Uuid::new_v4()));
        let endpoint_path = dir.join("native_bridge.json");
        let ctx = egui::Context::default();
        let server =
            BrowserBridgeServer::start_with_endpoint_path(ctx, None, endpoint_path.clone())
                .unwrap();
        assert!(endpoint_path.is_file());

        let ep: BridgeEndpoint =
            serde_json::from_str(&fs::read_to_string(&endpoint_path).unwrap()).unwrap();
        assert_eq!(ep.port, server.port());
        assert_eq!(ep.token.len(), 64);

        // 1. Wrong token is rejected immediately without reaching UI channel
        {
            let mut stream =
                TcpStream::connect(SocketAddr::from((Ipv4Addr::LOCALHOST, ep.port))).unwrap();
            let bad = BridgeWireRequest {
                token: "0".repeat(64),
                request: ExtensionRequest::Ping,
            };
            write_native_message(&mut stream, &serde_json::to_vec(&bad).unwrap()).unwrap();
            let raw_resp = read_native_message(&mut stream).unwrap().unwrap();
            let resp: ExtensionResponse = serde_json::from_slice(&raw_resp).unwrap();
            assert!(!resp.ok);
            assert_eq!(resp.code.as_deref(), Some("unauthorized"));
        }

        // 2. Valid token reaches the UI receiver and returns the UI reply
        let port = ep.port;
        let token = ep.token.clone();
        let client_handle = thread::spawn(move || {
            let mut stream =
                TcpStream::connect(SocketAddr::from((Ipv4Addr::LOCALHOST, port))).unwrap();
            let req = BridgeWireRequest {
                token,
                request: ExtensionRequest::Ping,
            };
            write_native_message(&mut stream, &serde_json::to_vec(&req).unwrap()).unwrap();
            let raw_resp = read_native_message(&mut stream).unwrap().unwrap();
            serde_json::from_slice::<ExtensionResponse>(&raw_resp).unwrap()
        });

        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        let incoming = loop {
            if let Some(msg) = server.try_recv() {
                break msg;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "bridge request did not arrive"
            );
            thread::sleep(Duration::from_millis(10));
        };
        assert!(matches!(incoming.request, ExtensionRequest::Ping));
        incoming
            .reply_tx
            .send(ExtensionResponse::ok(ResponsePayload::Pong {
                protocol_version: PROTOCOL_VERSION,
                app_version: "1.0.0".to_owned(),
                unlocked: true,
                vault_name: "vault.mpk".to_owned(),
            }))
            .unwrap();

        let resp = client_handle.join().unwrap();
        assert!(resp.ok);
        assert!(matches!(
            resp.data,
            Some(ResponsePayload::Pong { unlocked: true, .. })
        ));

        // 3. Dropping the server removes the bridge descriptor file cleanly
        drop(server);
        assert!(!endpoint_path.exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
