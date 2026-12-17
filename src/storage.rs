//! Vault persistence, atomic file writes, local non-sensitive config, and encrypted export/import.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

use crate::crypto::{
    decrypt_backup_or_vault, decrypt_with_key, decrypt_with_password, derive_key,
    encrypt_backup_with_password, encrypt_with_key, generate_salt, CryptoError, KdfParams, KEY_LEN,
    SALT_LEN,
};
use crate::model::{QuickSearchHotkey, ThemeMode, VaultData};
use crate::updater::RequiredUpdateFloor;

pub const VAULT_DEFAULT_FILENAME: &str = "vault.mpk";

#[derive(Debug)]
pub enum VaultError {
    Io(String),
    Serialization(String),
    Crypto(CryptoError),
    PasswordRequired,
    IncorrectPassword,
}

impl std::fmt::Display for VaultError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(msg) | Self::Serialization(msg) => write!(f, "{msg}"),
            Self::Crypto(err) => write!(f, "{err}"),
            Self::PasswordRequired => write!(f, "Master / Admin password is required."),
            Self::IncorrectPassword => write!(f, "Incorrect Master / Admin password."),
        }
    }
}

impl std::error::Error for VaultError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Crypto(err) => Some(err),
            _ => None,
        }
    }
}

impl From<CryptoError> for VaultError {
    fn from(err: CryptoError) -> Self {
        Self::Crypto(err)
    }
}

/// Non-sensitive local preferences storing only the user's chosen vault path, UI theme,
/// startup screen-capture protection state, and system tray / global hotkey preferences.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub vault_path: Option<String>,
    #[serde(default)]
    pub last_theme: ThemeMode,
    #[serde(default = "default_true")]
    pub screen_capture_protection: bool,
    #[serde(default = "default_true")]
    pub minimize_to_tray: bool,
    #[serde(default)]
    pub close_to_tray: bool,
    #[serde(default = "default_true")]
    pub quick_search_hotkey_enabled: bool,
    #[serde(default)]
    pub quick_search_hotkey: QuickSearchHotkey,
    #[serde(default)]
    pub browser_extension_enabled: bool,
    #[serde(default)]
    pub chrome_extension_ids: Vec<String>,
    #[serde(default = "default_true")]
    pub auto_check_updates: bool,
    #[serde(default)]
    pub skipped_update_version: Option<String>,
    #[serde(default)]
    pub required_update_floor: Option<RequiredUpdateFloor>,
    /// Locally trusted custom browser executable path (never auto-trusted from untrusted vault files).
    #[serde(default)]
    pub trusted_custom_browser_path: Option<String>,
}

const fn default_true() -> bool {
    true
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            vault_path: None,
            last_theme: ThemeMode::default(),
            screen_capture_protection: true,
            minimize_to_tray: true,
            close_to_tray: false,
            quick_search_hotkey_enabled: true,
            quick_search_hotkey: QuickSearchHotkey::default(),
            browser_extension_enabled: false,
            chrome_extension_ids: Vec::new(),
            auto_check_updates: true,
            skipped_update_version: None,
            required_update_floor: None,
            trusted_custom_browser_path: None,
        }
    }
}

/// Active decrypted session; all sensitive key & vault memory is zeroized automatically on drop.
pub struct UnlockedSession {
    pub data: VaultData,
    pub key: Zeroizing<[u8; KEY_LEN]>,
    pub salt: [u8; SALT_LEN],
    pub kdf_params: KdfParams,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportMode {
    Merge,
    Replace,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImportSummary {
    pub imported_entries: usize,
    pub skipped_duplicates: usize,
    pub added_categories: usize,
}

fn config_file_path() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("APPDATA")
            .map(|dir| PathBuf::from(dir).join("MyPassKey").join("config.json"))
    }
    #[cfg(not(windows))]
    {
        std::env::var_os("HOME").map(|dir| {
            PathBuf::from(dir)
                .join(".config")
                .join("mypasskey")
                .join("config.json")
        })
    }
}

pub fn load_app_config() -> AppConfig {
    let Some(path) = config_file_path() else {
        return AppConfig::default();
    };
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_app_config(cfg: &AppConfig) {
    let Some(path) = config_file_path() else {
        return;
    };
    if let Ok(json) = serde_json::to_vec_pretty(cfg) {
        let _ = write_private_file_atomic(&path, &json);
    }
}

/// Returns the per-user application data directory (`%APPDATA%\MyPassKey` on Windows).
pub fn app_data_dir() -> Option<PathBuf> {
    default_user_vault_dir()
}

/// Resolves the default user-writable vault directory (`%APPDATA%\MyPassKey` on Windows).
fn default_user_vault_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("APPDATA").map(|dir| PathBuf::from(dir).join("MyPassKey"))
    }
    #[cfg(not(windows))]
    {
        std::env::var_os("HOME").map(|dir| {
            PathBuf::from(dir)
                .join(".local")
                .join("share")
                .join("mypasskey")
        })
    }
}

/// Resolves the initial vault path:
/// 1. User's previously selected custom path (from `AppConfig`), if set.
/// 2. Existing portable `vault.mpk` next to the executable.
/// 3. User-writable application data folder (`%APPDATA%\MyPassKey\vault.mpk`) so
///    installations in read-only directories like `Program Files` always work out of the box.
pub fn resolve_initial_vault_path(cfg: &AppConfig) -> PathBuf {
    if let Some(saved) = &cfg.vault_path {
        let trimmed = saved.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }

    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."));

    let portable = exe_dir.join(VAULT_DEFAULT_FILENAME);
    if portable.exists() {
        return portable;
    }

    if let Some(user_dir) = default_user_vault_dir() {
        return user_dir.join(VAULT_DEFAULT_FILENAME);
    }

    portable
}

pub fn create_new_vault(path: &Path, master_password: &str) -> Result<UnlockedSession, VaultError> {
    let salt = generate_salt();
    let kdf_params = KdfParams::default();
    let key = derive_key(master_password, &salt, kdf_params)?;
    let data = VaultData::default();

    save_vault_data(path, &data, &key, &salt, kdf_params)?;

    Ok(UnlockedSession {
        data,
        key,
        salt,
        kdf_params,
    })
}

pub fn unlock_vault(path: &Path, master_password: &str) -> Result<UnlockedSession, VaultError> {
    let blob =
        fs::read(path).map_err(|e| VaultError::Io(format!("Could not read vault file: {e}")))?;
    let decrypted = decrypt_with_password(&blob, master_password)?;

    let mut data: VaultData = serde_json::from_slice(&decrypted.plaintext)
        .map_err(|e| VaultError::Serialization(format!("Vault data is corrupted: {e}")))?;
    data.normalize();

    Ok(UnlockedSession {
        data,
        key: decrypted.key,
        salt: decrypted.salt,
        kdf_params: decrypted.params,
    })
}

/// Unlocks an encrypted `.mpk` vault using a pre-derived 256-bit key and expected salt
/// (e.g. unwrapped via Windows Hello + DPAPI quick unlock).
pub fn unlock_vault_with_key(
    path: &Path,
    key: &[u8; KEY_LEN],
    expected_salt: &[u8; SALT_LEN],
) -> Result<UnlockedSession, VaultError> {
    let blob =
        fs::read(path).map_err(|e| VaultError::Io(format!("Could not read vault file: {e}")))?;
    let decrypted = decrypt_with_key(&blob, key, expected_salt)?;

    let mut data: VaultData = serde_json::from_slice(&decrypted.plaintext)
        .map_err(|e| VaultError::Serialization(format!("Vault data is corrupted: {e}")))?;
    data.normalize();

    Ok(UnlockedSession {
        data,
        key: decrypted.key,
        salt: decrypted.salt,
        kdf_params: decrypted.params,
    })
}

pub fn save_session(path: &Path, session: &UnlockedSession) -> Result<(), VaultError> {
    save_vault_data(
        path,
        &session.data,
        &session.key,
        &session.salt,
        session.kdf_params,
    )
}

/// Verifies `admin_password` against the active session key in constant time via `subtle`.
pub fn verify_session_password(
    session: &UnlockedSession,
    admin_password: &str,
) -> Result<(), VaultError> {
    if admin_password.is_empty() {
        return Err(VaultError::PasswordRequired);
    }
    let check_key = derive_key(admin_password, &session.salt, session.kdf_params)?;
    if bool::from(check_key.ct_eq(&*session.key)) {
        Ok(())
    } else {
        Err(VaultError::IncorrectPassword)
    }
}

/// Authorizes with the vault's Master / Admin password and exports all data into a dedicated
/// app-bound encrypted `.mpkbackup` file that cannot be read outside MyPassKey.
pub fn export_encrypted_data(
    dest_path: &Path,
    session: &UnlockedSession,
    admin_password: &str,
) -> Result<(), VaultError> {
    verify_session_password(session, admin_password)?;

    let serialized = Zeroizing::new(
        serde_json::to_vec(&session.data)
            .map_err(|e| VaultError::Serialization(format!("Failed to serialize export: {e}")))?,
    );
    let encrypted = encrypt_backup_with_password(&serialized, admin_password)?;
    atomic_write_bytes(dest_path, &encrypted)
}

/// Decrypts an encrypted `.mpkbackup` (or `.mpk`) file using the required Master / Admin password.
pub fn read_encrypted_import(
    src_path: &Path,
    admin_password: &str,
) -> Result<VaultData, VaultError> {
    if admin_password.is_empty() {
        return Err(VaultError::PasswordRequired);
    }
    let blob = fs::read(src_path)
        .map_err(|e| VaultError::Io(format!("Could not read backup file: {e}")))?;
    let plaintext = decrypt_backup_or_vault(&blob, admin_password)?;
    let mut data: VaultData = serde_json::from_slice(&plaintext)
        .map_err(|e| VaultError::Serialization(format!("Backup payload is corrupted: {e}")))?;
    data.normalize();
    data.purge_expired_trash();
    Ok(data)
}

/// Merges or replaces `target` vault data with `imported` vault data.
pub fn apply_imported_vault(
    target: &mut VaultData,
    imported: &VaultData,
    mode: ImportMode,
) -> ImportSummary {
    match mode {
        ImportMode::Replace => {
            let count = imported.entries.len();
            let added_cats = imported.categories.len();
            target.categories.clone_from(&imported.categories);
            target.entries.clone_from(&imported.entries);
            target.normalize();
            ImportSummary {
                imported_entries: count,
                skipped_duplicates: 0,
                added_categories: added_cats,
            }
        }
        ImportMode::Merge => {
            let mut added_categories = 0usize;
            for cat in &imported.categories {
                if !target
                    .categories
                    .iter()
                    .any(|c| c.eq_ignore_ascii_case(cat))
                {
                    target.categories.push(cat.clone());
                    added_categories += 1;
                }
            }

            let mut imported_entries = 0usize;
            let mut skipped_duplicates = 0usize;
            for entry in &imported.entries {
                let duplicate = target.entries.iter().any(|existing| {
                    existing.id == entry.id
                        || (existing.item_kind == entry.item_kind
                            && existing.title.eq_ignore_ascii_case(&entry.title)
                            && existing.username == entry.username
                            && existing.password == entry.password
                            && existing.url == entry.url
                            && existing.card == entry.card
                            && existing.wifi == entry.wifi
                            && existing.is_deleted() == entry.is_deleted())
                });
                if duplicate {
                    skipped_duplicates += 1;
                } else {
                    target.entries.push(entry.clone());
                    imported_entries += 1;
                }
            }
            target.normalize();
            ImportSummary {
                imported_entries,
                skipped_duplicates,
                added_categories,
            }
        }
    }
}

pub fn change_master_password(
    path: &Path,
    session: &mut UnlockedSession,
    current_password: &str,
    new_password: &str,
) -> Result<(), VaultError> {
    verify_session_password(session, current_password)?;

    let new_salt = generate_salt();
    let new_params = KdfParams::default();
    let new_key = derive_key(new_password, &new_salt, new_params)?;

    save_vault_data(path, &session.data, &new_key, &new_salt, new_params)?;

    session.key = new_key;
    session.salt = new_salt;
    session.kdf_params = new_params;
    Ok(())
}

fn save_vault_data(
    path: &Path,
    data: &VaultData,
    key: &[u8; KEY_LEN],
    salt: &[u8; SALT_LEN],
    kdf_params: KdfParams,
) -> Result<(), VaultError> {
    let serialized = Zeroizing::new(
        serde_json::to_vec(data)
            .map_err(|e| VaultError::Serialization(format!("Failed to serialize vault: {e}")))?,
    );
    let encrypted = encrypt_with_key(&serialized, key, salt, kdf_params)?;
    atomic_write_bytes(path, &encrypted)
}

/// Atomically writes `bytes` to `path` and restricts permissions to owner-only (`0600`) on Unix.
pub fn write_private_file_atomic(path: &Path, bytes: &[u8]) -> Result<(), VaultError> {
    atomic_write_bytes(path, bytes)
}

fn set_owner_only_permissions(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
}

fn atomic_write_bytes(path: &Path, bytes: &[u8]) -> Result<(), VaultError> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| VaultError::Io(format!("Could not create directory: {e}")))?;
        }
    }

    let tmp_path = sibling_temp_path(path, "tmp");
    {
        let mut file = File::create(&tmp_path)
            .map_err(|e| VaultError::Io(format!("Could not create temp file: {e}")))?;
        set_owner_only_permissions(&tmp_path);
        if let Err(e) = file.write_all(bytes) {
            let _ = fs::remove_file(&tmp_path);
            return Err(VaultError::Io(format!("Could not write data: {e}")));
        }
        if let Err(e) = file.sync_all() {
            let _ = fs::remove_file(&tmp_path);
            return Err(VaultError::Io(format!("Could not flush data to disk: {e}")));
        }
    }

    if let Err(rename_err) = fs::rename(&tmp_path, path) {
        if path.exists() {
            let backup_path = sibling_temp_path(path, "bak");
            let _ = fs::remove_file(&backup_path);
            if let Err(e) = fs::rename(path, &backup_path) {
                let _ = fs::remove_file(&tmp_path);
                return Err(VaultError::Io(format!("Failed to replace file: {e}")));
            }
            if let Err(e) = fs::rename(&tmp_path, path) {
                let _ = fs::rename(&backup_path, path);
                let _ = fs::remove_file(&tmp_path);
                return Err(VaultError::Io(format!("Failed to finalize save: {e}")));
            }
            let _ = fs::remove_file(&backup_path);
        } else {
            let _ = fs::remove_file(&tmp_path);
            return Err(VaultError::Io(format!("Failed to save file: {rename_err}")));
        }
    }

    Ok(())
}

fn sibling_temp_path(path: &Path, suffix: &str) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(format!(".{suffix}"));
    PathBuf::from(os)
}
