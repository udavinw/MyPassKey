use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use zeroize::Zeroizing;

use crate::crypto::{
    decrypt_with_password, derive_key, encrypt_with_key, generate_salt, KdfParams, KEY_LEN,
    SALT_LEN,
};
use crate::model::VaultData;

pub const VAULT_FILENAME: &str = "vault.enc";

pub struct UnlockedSession {
    pub data: VaultData,
    pub key: Zeroizing<[u8; KEY_LEN]>,
    pub salt: [u8; SALT_LEN],
    pub kdf_params: KdfParams,
}

/// Resolves the portable `vault.enc` path right next to the running executable.
pub fn resolve_vault_path() -> PathBuf {
    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(dir) = exe_path.parent() {
            return dir.join(VAULT_FILENAME);
        }
    }
    PathBuf::from(VAULT_FILENAME)
}

pub fn create_new_vault(path: &Path, master_password: &str) -> Result<UnlockedSession, String> {
    let salt = generate_salt();
    let kdf_params = KdfParams::default();
    let key = derive_key(master_password, &salt, kdf_params).map_err(|e| e.to_string())?;
    let data = VaultData::default();

    save_vault_data(path, &data, &key, &salt, kdf_params)?;

    Ok(UnlockedSession {
        data,
        key,
        salt,
        kdf_params,
    })
}

pub fn unlock_vault(path: &Path, master_password: &str) -> Result<UnlockedSession, String> {
    let blob = fs::read(path).map_err(|e| format!("Could not read vault file: {e}"))?;
    let decrypted = decrypt_with_password(&blob, master_password).map_err(|e| e.to_string())?;

    let mut data: VaultData = serde_json::from_slice(&decrypted.plaintext)
        .map_err(|e| format!("Vault data is corrupted: {e}"))?;
    data.normalize();

    Ok(UnlockedSession {
        data,
        key: decrypted.key,
        salt: decrypted.salt,
        kdf_params: decrypted.params,
    })
}

pub fn save_session(path: &Path, session: &UnlockedSession) -> Result<(), String> {
    save_vault_data(
        path,
        &session.data,
        &session.key,
        &session.salt,
        session.kdf_params,
    )
}

pub fn change_master_password(
    path: &Path,
    session: &mut UnlockedSession,
    current_password: &str,
    new_password: &str,
) -> Result<(), String> {
    // Verify current master password against the active derived key
    let check_key =
        derive_key(current_password, &session.salt, session.kdf_params).map_err(|e| e.to_string())?;
    if !constant_time_eq(&*check_key, &*session.key) {
        return Err("Current master password is incorrect.".to_string());
    }

    let new_salt = generate_salt();
    let new_params = KdfParams::default();
    let new_key = derive_key(new_password, &new_salt, new_params).map_err(|e| e.to_string())?;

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
) -> Result<(), String> {
    let serialized = Zeroizing::new(
        serde_json::to_vec(data).map_err(|e| format!("Failed to serialize vault: {e}"))?,
    );
    let encrypted =
        encrypt_with_key(&serialized, key, salt, kdf_params).map_err(|e| e.to_string())?;

    // Atomic write via temporary file in the same directory
    let tmp_path = path.with_extension("enc.tmp");
    {
        let mut file =
            File::create(&tmp_path).map_err(|e| format!("Could not create temp file: {e}"))?;
        file.write_all(&encrypted)
            .map_err(|e| format!("Could not write vault data: {e}"))?;
        file.sync_all()
            .map_err(|e| format!("Could not flush vault data to disk: {e}"))?;
    }

    // On Windows, fs::rename fails if destination exists; handle gracefully.
    if let Err(rename_err) = fs::rename(&tmp_path, path) {
        if path.exists() {
            let backup_path = path.with_extension("enc.bak");
            let _ = fs::remove_file(&backup_path);
            fs::rename(path, &backup_path)
                .map_err(|e| format!("Failed to replace vault file: {e}"))?;
            if let Err(e) = fs::rename(&tmp_path, path) {
                // Attempt rollback
                let _ = fs::rename(&backup_path, path);
                return Err(format!("Failed to finalize vault save: {e}"));
            }
            let _ = fs::remove_file(&backup_path);
        } else {
            return Err(format!("Failed to save vault file: {rename_err}"));
        }
    }

    Ok(())
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::PasswordEntry;

    #[test]
    fn create_save_unlock_and_rekey_vault() {
        let dir = std::env::temp_dir().join(format!("rust_vault_test_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let vault_path = dir.join(VAULT_FILENAME);

        let mut session = create_new_vault(&vault_path, "MasterPass#123").unwrap();
        session.data.entries.push(PasswordEntry::new(
            "GitHub".into(),
            "octocat".into(),
            "s3cr3t!Pass".into(),
            "https://github.com".into(),
            "Work".into(),
            "2FA enabled".into(),
            true,
        ));
        save_session(&vault_path, &session).unwrap();
        drop(session);

        let mut reopened = unlock_vault(&vault_path, "MasterPass#123").unwrap();
        assert_eq!(reopened.data.entries.len(), 1);
        assert_eq!(reopened.data.entries[0].title, "GitHub");
        assert_eq!(reopened.data.entries[0].notes, "2FA enabled");

        change_master_password(&vault_path, &mut reopened, "MasterPass#123", "NewMaster#456")
            .unwrap();
        drop(reopened);

        assert!(unlock_vault(&vault_path, "MasterPass#123").is_err());
        let reopened2 = unlock_vault(&vault_path, "NewMaster#456").unwrap();
        assert_eq!(reopened2.data.entries[0].password, "s3cr3t!Pass");

        let _ = fs::remove_dir_all(&dir);
    }
}
