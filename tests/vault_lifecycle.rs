//! Integration tests exercising the public `rust_vault` library API end-to-end.

#![allow(clippy::unwrap_used)]

use std::fs;

use rust_vault::crypto::BACKUP_MAGIC;
use rust_vault::model::{PasswordEntry, VaultData};
use rust_vault::storage::{
    apply_imported_vault, change_master_password, create_new_vault, export_encrypted_data,
    read_encrypted_import, save_session, unlock_vault, ImportMode, VaultError,
};

#[test]
fn full_vault_export_import_rekey_and_recycle_bin_lifecycle() {
    let dir = std::env::temp_dir().join(format!("rust_vault_it_{}", uuid::Uuid::new_v4()));
    let vault_path = dir.join("wallet").join("prod.rvault");
    let export_path = dir.join("exports").join("backup.rvbackup");

    // 1. Create vault at custom nested directory and store entries
    let mut session = create_new_vault(&vault_path, "ProdMaster#2026").unwrap();
    session.data.add_category("Cloud").unwrap();
    let entry = PasswordEntry::new(
        "AWS Console".into(),
        "admin@company.io".into(),
        "S3cur3!Vault#Pass".into(),
        "https://console.aws.amazon.com".into(),
        "Cloud".into(),
        "Production root account".into(),
        true,
    );
    let entry_id = entry.id.clone();
    session.data.entries.push(entry);
    save_session(&vault_path, &session).unwrap();

    // 2. Export requires exact Master / Admin password and produces unreadable .rvbackup
    assert!(matches!(
        export_encrypted_data(&export_path, &session, "WrongAdminPass"),
        Err(VaultError::IncorrectPassword)
    ));
    export_encrypted_data(&export_path, &session, "ProdMaster#2026").unwrap();

    let raw_export = fs::read(&export_path).unwrap();
    assert_eq!(&raw_export[0..8], BACKUP_MAGIC);
    assert!(!String::from_utf8_lossy(&raw_export).contains("AWS Console"));
    assert!(!String::from_utf8_lossy(&raw_export).contains("S3cur3!Vault#Pass"));

    // 3. Restoring without or with wrong admin password is rejected
    assert!(read_encrypted_import(&export_path, "").is_err());
    assert!(read_encrypted_import(&export_path, "NotThePassword").is_err());

    // 4. Valid password decrypts and supports both Merge (deduped) and Replace
    let imported = read_encrypted_import(&export_path, "ProdMaster#2026").unwrap();
    let mut target = VaultData::default();
    let s1 = apply_imported_vault(&mut target, &imported, ImportMode::Merge);
    assert_eq!(s1.imported_entries, 1);
    assert_eq!(s1.added_categories, 1);

    let s2 = apply_imported_vault(&mut target, &imported, ImportMode::Merge);
    assert_eq!(s2.imported_entries, 0);
    assert_eq!(s2.skipped_duplicates, 1);

    let s3 = apply_imported_vault(&mut target, &imported, ImportMode::Replace);
    assert_eq!(s3.imported_entries, 1);

    // 5. Soft-delete to Recycle Bin & restore
    assert!(session.data.move_to_trash(&entry_id));
    assert!(session.data.entries[0].is_deleted());
    assert!(session.data.restore_from_trash(&entry_id));
    assert!(!session.data.entries[0].is_deleted());

    // 6. Rotate master password & verify old password fails
    change_master_password(
        &vault_path,
        &mut session,
        "ProdMaster#2026",
        "RotatedMaster#2027",
    )
    .unwrap();
    drop(session);

    assert!(unlock_vault(&vault_path, "ProdMaster#2026").is_err());
    let reopened = unlock_vault(&vault_path, "RotatedMaster#2027").unwrap();
    assert_eq!(reopened.data.entries[0].password, "S3cur3!Vault#Pass");

    let _ = fs::remove_dir_all(&dir);
}
