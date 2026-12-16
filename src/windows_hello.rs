//! Optional Windows Hello biometric / PIN quick unlock.
//!
//! Security model:
//! - The **master password remains the root of trust**; `.mpk` and `.mpkbackup` file formats
//!   are completely unchanged.
//! - The master password is **never** stored on disk.
//! - When the user opts in from Settings (after an active Windows Hello verification), the
//!   vault's derived 256-bit key is sealed locally with Windows DPAPI (`CryptProtectData`,
//!   `CRYPTPROTECT_UI_FORBIDDEN`) bound to the current Windows user account, application-specific
//!   domain entropy, canonical vault path, and vault salt, and stored in
//!   `%APPDATA%\MyPassKey\hello\<vault_id>.mpkhello` (outside the vault file).
//! - Quick unlock requires a fresh Windows Hello consent check (`UserConsentVerifier` /
//!   `IUserConsentVerifierInterop::RequestVerificationForWindowAsync`) before DPAPI unseals the
//!   key and authenticates the `.mpk` vault's AES-256-GCM payload and salt.
//! - All WinRT and DPAPI FFI calls are strictly isolated inside `#[cfg(windows)] mod win_ffi`.

use std::fs;
use std::path::{Path, PathBuf};

use mypasskey::breach::sha1_hex_upper;
use mypasskey::crypto::{CryptoError, KEY_LEN, SALT_LEN};
use mypasskey::storage::{app_data_dir, unlock_vault_with_key, UnlockedSession, VaultError};
use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq;
use zeroize::{Zeroize, Zeroizing};

const ENVELOPE_VERSION: u32 = 1;
const ENTROPY_DOMAIN: &[u8] = b"MyPassKey::WindowsHello::v1::";
const UNSEALED_PAYLOAD_LEN: usize = KEY_LEN + SALT_LEN;

/// Availability of Windows Hello on this machine and user account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HelloAvailability {
    /// Windows Hello (Face, Fingerprint, or PIN) is configured and ready.
    Available,
    /// Windows Hello is supported but not yet configured in Windows Settings.
    NotConfigured,
    /// No compatible Windows Hello authenticator is present.
    DeviceNotPresent,
    /// Windows Hello is disabled by system/group policy.
    DisabledByPolicy,
    /// Windows Hello hardware is temporarily busy.
    Busy,
    /// Platform does not support Windows Hello (non-Windows).
    Unsupported,
    /// Unexpected OS error while querying availability.
    Error(String),
}

impl HelloAvailability {
    pub const fn is_available(&self) -> bool {
        matches!(self, Self::Available)
    }

    pub fn description(&self) -> String {
        match self {
            Self::Available => {
                "Unlock this vault with Windows Hello (Face, Fingerprint, or PIN) on this PC. \
                 Your master password remains the root of trust."
                    .to_owned()
            }
            Self::NotConfigured => {
                "Set up a PIN or biometrics in Windows Settings → Accounts → Sign-in options \
                 to enable Windows Hello quick unlock."
                    .to_owned()
            }
            Self::DeviceNotPresent => {
                "No Windows Hello authenticator is available on this device.".to_owned()
            }
            Self::DisabledByPolicy => {
                "Windows Hello is disabled by your organization's policy.".to_owned()
            }
            Self::Busy => "Windows Hello device is currently busy. Try again shortly.".to_owned(),
            Self::Unsupported => {
                "Windows Hello quick unlock is only available on Windows.".to_owned()
            }
            Self::Error(msg) => format!("Windows Hello check failed: {msg}"),
        }
    }
}

/// Errors produced during Windows Hello verification, enrollment, or quick unlock.
#[derive(Debug)]
pub enum HelloError {
    NotAvailable(HelloAvailability),
    Canceled,
    RetriesExhausted,
    CredentialNotFound,
    StaleCredential,
    DataProtection(String),
    Io(String),
    Vault(VaultError),
    Os(String),
}

impl std::fmt::Display for HelloError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotAvailable(avail) => write!(f, "{}", avail.description()),
            Self::Canceled => write!(f, "Windows Hello verification was canceled."),
            Self::RetriesExhausted => write!(
                f,
                "Too many failed Windows Hello attempts. Unlock with your master password."
            ),
            Self::CredentialNotFound => {
                write!(
                    f,
                    "Windows Hello quick unlock is not set up for this vault."
                )
            }
            Self::StaleCredential => write!(
                f,
                "Master password changed since Windows Hello was enabled. \
                 Unlock with your master password and re-enable Windows Hello."
            ),
            Self::DataProtection(msg) => write!(f, "Windows data protection error: {msg}"),
            Self::Io(msg) => write!(f, "Could not access Windows Hello credential: {msg}"),
            Self::Vault(err) => write!(f, "{err}"),
            Self::Os(msg) => write!(f, "Windows Hello error: {msg}"),
        }
    }
}

impl std::error::Error for HelloError {}

#[derive(Debug, Serialize, Deserialize)]
struct HelloEnvelope {
    version: u32,
    salt_hex: String,
    protected_key_hex: String,
}

/// Queries whether Windows Hello is configured and available for the current user.
/// Safe to call from a background thread.
pub fn check_availability() -> HelloAvailability {
    #[cfg(windows)]
    {
        win_ffi::check_availability()
    }
    #[cfg(not(windows))]
    {
        HelloAvailability::Unsupported
    }
}

/// Returns `true` if a device-local Windows Hello quick-unlock credential exists for `vault_path`.
pub fn has_credential(vault_path: &Path) -> bool {
    credential_file_path(vault_path).is_some_and(|p| p.is_file())
}

/// Prompts the user with Windows Hello and, upon verified consent, seals `(key, salt)` locally
/// with Windows DPAPI bound to `vault_path`.
pub fn enroll_with_hello(
    vault_path: &Path,
    key: &[u8; KEY_LEN],
    salt: &[u8; SALT_LEN],
    hwnd_raw: Option<isize>,
) -> Result<(), HelloError> {
    let vault_name = vault_display_name(vault_path);
    let prompt = format!(
        "Verify your identity to enable Windows Hello quick unlock for MyPassKey ({vault_name})."
    );
    verify_user_consent(hwnd_raw, &prompt)?;
    store_credential(vault_path, key, salt)
}

/// Updates an existing device-local Windows Hello credential after a master password rotation
/// (no extra biometric prompt needed since the user just verified their master password).
pub fn refresh_credential_if_enrolled(
    vault_path: &Path,
    new_key: &[u8; KEY_LEN],
    new_salt: &[u8; SALT_LEN],
) -> Result<bool, HelloError> {
    if !has_credential(vault_path) {
        return Ok(false);
    }
    store_credential(vault_path, new_key, new_salt)?;
    Ok(true)
}

/// Prompts the user with Windows Hello, unseals the DPAPI-protected vault key, and unlocks the
/// encrypted `.mpk` vault. Automatically clears the local credential if it is stale.
pub fn unlock_with_hello(
    vault_path: &Path,
    hwnd_raw: Option<isize>,
) -> Result<UnlockedSession, HelloError> {
    if !has_credential(vault_path) {
        return Err(HelloError::CredentialNotFound);
    }
    let vault_name = vault_display_name(vault_path);
    let prompt = format!("Unlock your MyPassKey vault ({vault_name}).");
    verify_user_consent(hwnd_raw, &prompt)?;

    let (key, salt) = load_credential(vault_path)?;
    match unlock_vault_with_key(vault_path, &key, &salt) {
        Ok(session) => Ok(session),
        Err(VaultError::Crypto(CryptoError::DecryptionFailed)) => {
            clear_credential(vault_path);
            Err(HelloError::StaleCredential)
        }
        Err(err) => Err(HelloError::Vault(err)),
    }
}

/// Overwrites and deletes the device-local Windows Hello credential for `vault_path`.
pub fn clear_credential(vault_path: &Path) {
    if let Some(path) = credential_file_path(vault_path) {
        secure_remove_file(&path);
    }
}

fn verify_user_consent(hwnd_raw: Option<isize>, message: &str) -> Result<(), HelloError> {
    #[cfg(windows)]
    {
        win_ffi::request_verification(hwnd_raw.unwrap_or(0), message)
    }
    #[cfg(not(windows))]
    {
        let _ = (hwnd_raw, message);
        Err(HelloError::NotAvailable(HelloAvailability::Unsupported))
    }
}

fn store_credential(
    vault_path: &Path,
    key: &[u8; KEY_LEN],
    salt: &[u8; SALT_LEN],
) -> Result<(), HelloError> {
    let dir = hello_storage_dir()
        .ok_or_else(|| HelloError::Io("Could not locate local application data folder.".into()))?;
    store_credential_in_dir(&dir, vault_path, key, salt)
}

fn load_credential(
    vault_path: &Path,
) -> Result<(Zeroizing<[u8; KEY_LEN]>, [u8; SALT_LEN]), HelloError> {
    let dir = hello_storage_dir()
        .ok_or_else(|| HelloError::Io("Could not locate local application data folder.".into()))?;
    load_credential_in_dir(&dir, vault_path)
}

fn store_credential_in_dir(
    dir: &Path,
    vault_path: &Path,
    key: &[u8; KEY_LEN],
    salt: &[u8; SALT_LEN],
) -> Result<(), HelloError> {
    fs::create_dir_all(dir).map_err(|e| HelloError::Io(e.to_string()))?;

    let vault_id = vault_identity_id(vault_path);
    let entropy = build_dpapi_entropy(&vault_id, salt);

    let mut payload = Zeroizing::new([0u8; UNSEALED_PAYLOAD_LEN]);
    payload[..KEY_LEN].copy_from_slice(key);
    payload[KEY_LEN..].copy_from_slice(salt);

    let protected = dpapi_protect(&*payload, &entropy)?;
    let envelope = HelloEnvelope {
        version: ENVELOPE_VERSION,
        salt_hex: encode_hex(salt),
        protected_key_hex: encode_hex(&protected),
    };
    let json = serde_json::to_vec_pretty(&envelope)
        .map_err(|e| HelloError::Io(format!("Failed to encode credential envelope: {e}")))?;

    let dest = dir.join(format!("{vault_id}.mpkhello"));
    let tmp = dir.join(format!("{vault_id}.mpkhello.tmp"));
    fs::write(&tmp, &json).map_err(|e| HelloError::Io(e.to_string()))?;
    if fs::rename(&tmp, &dest).is_err() {
        let _ = fs::remove_file(&dest);
        fs::rename(&tmp, &dest).map_err(|e| {
            let _ = fs::remove_file(&tmp);
            HelloError::Io(e.to_string())
        })?;
    }
    Ok(())
}

fn load_credential_in_dir(
    dir: &Path,
    vault_path: &Path,
) -> Result<(Zeroizing<[u8; KEY_LEN]>, [u8; SALT_LEN]), HelloError> {
    let vault_id = vault_identity_id(vault_path);
    let file_path = dir.join(format!("{vault_id}.mpkhello"));
    let raw = fs::read_to_string(&file_path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            HelloError::CredentialNotFound
        } else {
            HelloError::Io(e.to_string())
        }
    })?;

    let envelope: HelloEnvelope =
        serde_json::from_str(&raw).map_err(|_| HelloError::StaleCredential)?;
    if envelope.version != ENVELOPE_VERSION {
        return Err(HelloError::StaleCredential);
    }

    let salt_bytes = decode_hex(&envelope.salt_hex).ok_or(HelloError::StaleCredential)?;
    let salt: [u8; SALT_LEN] = salt_bytes
        .try_into()
        .map_err(|_| HelloError::StaleCredential)?;
    let protected = decode_hex(&envelope.protected_key_hex).ok_or(HelloError::StaleCredential)?;

    let entropy = build_dpapi_entropy(&vault_id, &salt);
    let unsealed = dpapi_unprotect(&protected, &entropy)?;
    if unsealed.len() != UNSEALED_PAYLOAD_LEN {
        return Err(HelloError::StaleCredential);
    }

    let mut key = Zeroizing::new([0u8; KEY_LEN]);
    key.copy_from_slice(&unsealed[..KEY_LEN]);
    let embedded_salt = &unsealed[KEY_LEN..];
    if !bool::from(embedded_salt.ct_eq(&salt)) {
        return Err(HelloError::StaleCredential);
    }

    Ok((key, salt))
}

fn dpapi_protect(plaintext: &[u8], entropy: &[u8]) -> Result<Vec<u8>, HelloError> {
    #[cfg(windows)]
    {
        win_ffi::dpapi_protect(plaintext, entropy)
    }
    #[cfg(not(windows))]
    {
        let _ = (plaintext, entropy);
        Err(HelloError::NotAvailable(HelloAvailability::Unsupported))
    }
}

fn dpapi_unprotect(ciphertext: &[u8], entropy: &[u8]) -> Result<Zeroizing<Vec<u8>>, HelloError> {
    #[cfg(windows)]
    {
        win_ffi::dpapi_unprotect(ciphertext, entropy)
    }
    #[cfg(not(windows))]
    {
        let _ = (ciphertext, entropy);
        Err(HelloError::NotAvailable(HelloAvailability::Unsupported))
    }
}

fn hello_storage_dir() -> Option<PathBuf> {
    app_data_dir().map(|dir| dir.join("hello"))
}

fn credential_file_path(vault_path: &Path) -> Option<PathBuf> {
    let dir = hello_storage_dir()?;
    let id = vault_identity_id(vault_path);
    Some(dir.join(format!("{id}.mpkhello")))
}

fn vault_identity_id(vault_path: &Path) -> String {
    let canonical = fs::canonicalize(vault_path).unwrap_or_else(|_| vault_path.to_path_buf());
    let normalized = canonical.to_string_lossy();
    #[cfg(windows)]
    let key_material = normalized.to_lowercase();
    #[cfg(not(windows))]
    let key_material = normalized.into_owned();
    sha1_hex_upper(&key_material)
}

fn build_dpapi_entropy(vault_id: &str, salt: &[u8; SALT_LEN]) -> Vec<u8> {
    let mut out = Vec::with_capacity(ENTROPY_DOMAIN.len() + vault_id.len() + SALT_LEN);
    out.extend_from_slice(ENTROPY_DOMAIN);
    out.extend_from_slice(vault_id.as_bytes());
    out.extend_from_slice(salt);
    out
}

fn vault_display_name(vault_path: &Path) -> String {
    vault_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("vault.mpk")
        .to_owned()
}

fn secure_remove_file(path: &Path) {
    if let Ok(meta) = fs::metadata(path) {
        let len = usize::try_from(meta.len()).unwrap_or(0).min(64 * 1024);
        if len > 0 {
            let mut zeros = vec![0u8; len];
            let _ = fs::write(path, &zeros);
            zeros.zeroize();
        }
    }
    let _ = fs::remove_file(path);
}

fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn decode_hex(s: &str) -> Option<Vec<u8>> {
    let bytes = s.as_bytes();
    if bytes.len() % 2 != 0 {
        return None;
    }
    let nibble = |c: u8| -> Option<u8> {
        match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            b'A'..=b'F' => Some(c - b'A' + 10),
            _ => None,
        }
    };
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks_exact(2) {
        let hi = nibble(pair[0])?;
        let lo = nibble(pair[1])?;
        out.push((hi << 4) | lo);
    }
    Some(out)
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod win_ffi {
    use std::ffi::c_void;
    use std::ptr;

    use windows::core::{factory, HSTRING};
    use windows::Foundation::IAsyncOperation;
    use windows::Security::Credentials::UI::{
        UserConsentVerificationResult, UserConsentVerifier, UserConsentVerifierAvailability,
    };
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::WinRT::{
        IUserConsentVerifierInterop, RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED,
    };
    use windows_sys::Win32::Foundation::{GetLastError, LocalFree};
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };
    use zeroize::Zeroizing;

    use super::{HelloAvailability, HelloError};

    /// RAII guard for WinRT apartment initialization on a worker thread.
    struct WinRtGuard {
        should_uninit: bool,
    }

    impl WinRtGuard {
        fn init_mta() -> Self {
            // SAFETY: Initializes WinRT MTA for the calling worker thread; if the thread
            // already belongs to an STA (`RPC_E_CHANGED_MODE`), we leave it alone and skip
            // `RoUninitialize`.
            let should_uninit = unsafe { RoInitialize(RO_INIT_MULTITHREADED).is_ok() };
            Self { should_uninit }
        }
    }

    impl Drop for WinRtGuard {
        fn drop(&mut self) {
            if self.should_uninit {
                // SAFETY: Balanced with the successful `RoInitialize` above on this thread.
                unsafe {
                    RoUninitialize();
                }
            }
        }
    }

    pub(super) fn check_availability() -> HelloAvailability {
        let _guard = WinRtGuard::init_mta();
        let op = match UserConsentVerifier::CheckAvailabilityAsync() {
            Ok(op) => op,
            Err(e) => return HelloAvailability::Error(e.message()),
        };
        match op.get() {
            Ok(UserConsentVerifierAvailability::Available) => HelloAvailability::Available,
            Ok(UserConsentVerifierAvailability::NotConfiguredForUser) => {
                HelloAvailability::NotConfigured
            }
            Ok(UserConsentVerifierAvailability::DeviceNotPresent) => {
                HelloAvailability::DeviceNotPresent
            }
            Ok(UserConsentVerifierAvailability::DisabledByPolicy) => {
                HelloAvailability::DisabledByPolicy
            }
            Ok(UserConsentVerifierAvailability::DeviceBusy) => HelloAvailability::Busy,
            Ok(other) => HelloAvailability::Error(format!("Unknown status ({})", other.0)),
            Err(e) => HelloAvailability::Error(e.message()),
        }
    }

    pub(super) fn request_verification(hwnd_raw: isize, message: &str) -> Result<(), HelloError> {
        let _guard = WinRtGuard::init_mta();
        let hmsg = HSTRING::from(message);

        let op: IAsyncOperation<UserConsentVerificationResult> = if hwnd_raw != 0 {
            let interop: IUserConsentVerifierInterop =
                factory::<UserConsentVerifier, IUserConsentVerifierInterop>()
                    .map_err(|e| HelloError::Os(e.message()))?;
            let hwnd = HWND(hwnd_raw as *mut c_void);
            // SAFETY: `hwnd` is the application's live top-level window handle and `hmsg` is
            // a valid WinRT `HSTRING`.
            unsafe {
                interop
                    .RequestVerificationForWindowAsync(hwnd, &hmsg)
                    .map_err(|e| HelloError::Os(e.message()))?
            }
        } else {
            UserConsentVerifier::RequestVerificationAsync(&hmsg)
                .map_err(|e| HelloError::Os(e.message()))?
        };

        let result = op.get().map_err(|e| HelloError::Os(e.message()))?;
        match result {
            UserConsentVerificationResult::Verified => Ok(()),
            UserConsentVerificationResult::Canceled => Err(HelloError::Canceled),
            UserConsentVerificationResult::RetriesExhausted => Err(HelloError::RetriesExhausted),
            UserConsentVerificationResult::NotConfiguredForUser => {
                Err(HelloError::NotAvailable(HelloAvailability::NotConfigured))
            }
            UserConsentVerificationResult::DeviceNotPresent => Err(HelloError::NotAvailable(
                HelloAvailability::DeviceNotPresent,
            )),
            UserConsentVerificationResult::DisabledByPolicy => Err(HelloError::NotAvailable(
                HelloAvailability::DisabledByPolicy,
            )),
            UserConsentVerificationResult::DeviceBusy => {
                Err(HelloError::NotAvailable(HelloAvailability::Busy))
            }
            other => Err(HelloError::Os(format!(
                "Verification returned status {}",
                other.0
            ))),
        }
    }

    pub(super) fn dpapi_protect(plaintext: &[u8], entropy: &[u8]) -> Result<Vec<u8>, HelloError> {
        let Ok(in_len) = u32::try_from(plaintext.len()) else {
            return Err(HelloError::DataProtection("Payload too large.".into()));
        };
        let Ok(ent_len) = u32::try_from(entropy.len()) else {
            return Err(HelloError::DataProtection("Entropy too large.".into()));
        };

        let in_blob = CRYPT_INTEGER_BLOB {
            cbData: in_len,
            pbData: plaintext.as_ptr().cast_mut(),
        };
        let ent_blob = CRYPT_INTEGER_BLOB {
            cbData: ent_len,
            pbData: entropy.as_ptr().cast_mut(),
        };
        let descr: Vec<u16> = "MyPassKey Windows Hello Key\0".encode_utf16().collect();
        let mut out_blob = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: ptr::null_mut(),
        };

        // SAFETY: Input blobs reference live slices for the duration of the call; `out_blob`
        // receives a heap buffer allocated by DPAPI which we immediately copy and `LocalFree`.
        let ok = unsafe {
            CryptProtectData(
                &in_blob,
                descr.as_ptr(),
                &ent_blob,
                ptr::null(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out_blob,
            )
        };
        if ok == 0 {
            // SAFETY: Reads the calling thread's last Win32 error code.
            let code = unsafe { GetLastError() };
            return Err(HelloError::DataProtection(format!(
                "CryptProtectData failed (error {code})"
            )));
        }

        // SAFETY: `out_blob.pbData` is valid for `out_blob.cbData` bytes as guaranteed by DPAPI.
        let result = unsafe {
            let bytes = if out_blob.pbData.is_null() || out_blob.cbData == 0 {
                Vec::new()
            } else {
                std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize).to_vec()
            };
            if !out_blob.pbData.is_null() {
                LocalFree(out_blob.pbData.cast());
            }
            bytes
        };
        Ok(result)
    }

    pub(super) fn dpapi_unprotect(
        ciphertext: &[u8],
        entropy: &[u8],
    ) -> Result<Zeroizing<Vec<u8>>, HelloError> {
        let Ok(in_len) = u32::try_from(ciphertext.len()) else {
            return Err(HelloError::DataProtection("Ciphertext too large.".into()));
        };
        let Ok(ent_len) = u32::try_from(entropy.len()) else {
            return Err(HelloError::DataProtection("Entropy too large.".into()));
        };

        let in_blob = CRYPT_INTEGER_BLOB {
            cbData: in_len,
            pbData: ciphertext.as_ptr().cast_mut(),
        };
        let ent_blob = CRYPT_INTEGER_BLOB {
            cbData: ent_len,
            pbData: entropy.as_ptr().cast_mut(),
        };
        let mut out_blob = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: ptr::null_mut(),
        };

        // SAFETY: Input blobs reference live slices for the duration of the call; `out_blob`
        // receives a DPAPI-allocated plaintext buffer that we copy, zeroize in place, and free.
        let ok = unsafe {
            CryptUnprotectData(
                &in_blob,
                ptr::null_mut(),
                &ent_blob,
                ptr::null(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out_blob,
            )
        };
        if ok == 0 {
            // SAFETY: Reads the calling thread's last Win32 error code.
            let code = unsafe { GetLastError() };
            return Err(HelloError::DataProtection(format!(
                "CryptUnprotectData failed (error {code})"
            )));
        }

        // SAFETY: `out_blob.pbData` is valid for `out_blob.cbData` bytes; we wipe it with
        // zeroes before calling `LocalFree` so decrypted key material never lingers in heap memory.
        let plain = unsafe {
            let mut out = Zeroizing::new(Vec::new());
            if !out_blob.pbData.is_null() && out_blob.cbData > 0 {
                let len = out_blob.cbData as usize;
                out.extend_from_slice(std::slice::from_raw_parts(out_blob.pbData, len));
                ptr::write_bytes(out_blob.pbData, 0, len);
            }
            if !out_blob.pbData.is_null() {
                LocalFree(out_blob.pbData.cast());
            }
            out
        };
        Ok(plain)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn hex_round_trip_and_invalid_input_handling() {
        let bytes = [0x00u8, 0x0f, 0x42, 0xab, 0xff];
        let encoded = encode_hex(&bytes);
        assert_eq!(encoded, "000f42abff");
        assert_eq!(decode_hex(&encoded).unwrap(), bytes);
        assert!(decode_hex("abc").is_none());
        assert!(decode_hex("zz").is_none());
    }

    #[cfg(windows)]
    #[test]
    fn dpapi_credential_envelope_round_trip_and_vault_binding() {
        use mypasskey::storage::{create_new_vault, save_session};

        let dir = std::env::temp_dir().join(format!("mypasskey_hello_{}", uuid::Uuid::new_v4()));
        let hello_dir = dir.join("hello");
        let vault_path = dir.join("vault.mpk");
        let other_vault_path = dir.join("other.mpk");

        let session = create_new_vault(&vault_path, "HelloRoot#2026").unwrap();
        save_session(&vault_path, &session).unwrap();

        store_credential_in_dir(&hello_dir, &vault_path, &session.key, &session.salt).unwrap();

        // Stored file on disk must never contain the raw key bytes in hex or plaintext password.
        let vault_id = vault_identity_id(&vault_path);
        let raw_file = fs::read_to_string(hello_dir.join(format!("{vault_id}.mpkhello"))).unwrap();
        assert!(!raw_file.contains(&encode_hex(&*session.key)));
        assert!(!raw_file.contains("HelloRoot#2026"));

        // Unsealing for the bound vault succeeds and unlocks the real encrypted .mpk vault.
        let (unsealed_key, unsealed_salt) =
            load_credential_in_dir(&hello_dir, &vault_path).unwrap();
        assert_eq!(*unsealed_key, *session.key);
        assert_eq!(unsealed_salt, session.salt);
        let unlocked = unlock_vault_with_key(&vault_path, &unsealed_key, &unsealed_salt).unwrap();
        assert_eq!(*unlocked.key, *session.key);

        // Copying the envelope to another vault's identity fails DPAPI entropy verification.
        let other_id = vault_identity_id(&other_vault_path);
        fs::copy(
            hello_dir.join(format!("{vault_id}.mpkhello")),
            hello_dir.join(format!("{other_id}.mpkhello")),
        )
        .unwrap();
        assert!(load_credential_in_dir(&hello_dir, &other_vault_path).is_err());

        // Availability check runs cleanly without panicking.
        let _avail = check_availability();

        let _ = fs::remove_dir_all(&dir);
    }
}
