//! Integration tests exercising the public `mypasskey` library API end-to-end.

#![allow(clippy::unwrap_used)]

use std::fs;

use mypasskey::crypto::BACKUP_MAGIC;
use mypasskey::model::{
    ApiKeyDetails, CardDetails, CustomField, ItemKind, PasswordEntry, QuickSearchHotkey, VaultData,
    VaultSettings, WifiDetails,
};
use mypasskey::native_messaging::{
    check_saved_login, match_entries_for_url, resolve_credential_for_url, upsert_browser_login,
    CheckSavedStatus, MatchQuality, SaveLoginOutcome, FIREFOX_EXTENSION_ID,
};
use mypasskey::storage::{
    apply_imported_vault, change_master_password, create_new_vault, export_encrypted_data,
    read_encrypted_import, save_session, unlock_vault, unlock_vault_with_key, AppConfig,
    ImportMode, VaultError,
};
use mypasskey::updater::{
    evaluate_manifest, evaluate_persisted_floor, UpdateCheckOutcome, UpdateManifest, UpdateUrgency,
};
use mypasskey::APP_BUILD_NUMBER;

#[test]
fn full_vault_export_import_rekey_and_recycle_bin_lifecycle() {
    let dir = std::env::temp_dir().join(format!("mypasskey_it_{}", uuid::Uuid::new_v4()));
    let vault_path = dir.join("wallet").join("prod.mpk");
    let export_path = dir.join("exports").join("backup.mpkbackup");

    // 1. Create vault at custom nested directory and store entries
    let mut session = create_new_vault(&vault_path, "ProdMaster#2026").unwrap();
    session.data.add_category("Cloud").unwrap();
    let mut entry = PasswordEntry::new(
        "AWS Console".into(),
        "admin@company.io".into(),
        "OldRoot#Pass2025".into(),
        "https://console.aws.amazon.com".into(),
        "Cloud".into(),
        "Production root account".into(),
        true,
    );
    assert!(entry.update_password("S3cur3!Vault#Pass".into()));
    let entry_id = entry.id.clone();
    session.data.entries.push(entry);
    save_session(&vault_path, &session).unwrap();

    // 2. Export requires exact Master / Admin password and produces unreadable .mpkbackup
    assert!(matches!(
        export_encrypted_data(&export_path, &session, "WrongAdminPass"),
        Err(VaultError::IncorrectPassword)
    ));
    export_encrypted_data(&export_path, &session, "ProdMaster#2026").unwrap();

    let raw_export = fs::read(&export_path).unwrap();
    assert_eq!(&raw_export[0..8], BACKUP_MAGIC);
    assert!(!String::from_utf8_lossy(&raw_export).contains("AWS Console"));
    assert!(!String::from_utf8_lossy(&raw_export).contains("S3cur3!Vault#Pass"));
    assert!(!String::from_utf8_lossy(&raw_export).contains("OldRoot#Pass2025"));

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
    assert_eq!(reopened.data.entries[0].password_history.len(), 1);
    assert_eq!(
        reopened.data.entries[0].password_history[0].password,
        "OldRoot#Pass2025"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn legacy_vault_json_without_password_history_deserializes_cleanly() {
    let legacy_json = r#"{
        "version": 1,
        "categories": ["Personal"],
        "entries": [{
            "id": "legacy-1",
            "title": "Old Entry",
            "username": "user",
            "password": "secret",
            "url": "https://example.com",
            "category": "Personal",
            "notes": "",
            "favorite": false,
            "created_at": "2026-01-01 00:00",
            "updated_at": "2026-01-01 00:00"
        }]
    }"#;
    let vault: VaultData = serde_json::from_str(legacy_json).unwrap();
    assert_eq!(vault.entries.len(), 1);
    assert_eq!(vault.entries[0].item_kind, ItemKind::Login);
    assert!(vault.entries[0].password_history.is_empty());
    assert!(vault.entries[0].tags.is_empty());
    assert!(vault.entries[0].custom_fields.is_empty());
    assert!(vault.settings.lock_on_os_lock_or_sleep);
    assert!(vault.settings.lock_on_minimize);
    assert!(vault.settings.screen_capture_protection);
}

#[test]
fn os_security_and_capture_protection_settings_round_trip_encrypted() {
    let dir = std::env::temp_dir().join(format!("mypasskey_ossec_{}", uuid::Uuid::new_v4()));
    let vault_path = dir.join("ossec.mpk");

    let mut session = create_new_vault(&vault_path, "OsSecMaster#2026").unwrap();
    assert!(session.data.settings.lock_on_os_lock_or_sleep);
    assert!(session.data.settings.lock_on_minimize);
    assert!(session.data.settings.screen_capture_protection);

    session.data.settings.lock_on_os_lock_or_sleep = true;
    session.data.settings.lock_on_minimize = false;
    session.data.settings.screen_capture_protection = false;
    save_session(&vault_path, &session).unwrap();
    drop(session);

    let reopened = unlock_vault(&vault_path, "OsSecMaster#2026").unwrap();
    assert!(reopened.data.settings.lock_on_os_lock_or_sleep);
    assert!(!reopened.data.settings.lock_on_minimize);
    assert!(!reopened.data.settings.screen_capture_protection);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn quick_unlock_key_validates_salt_and_is_invalidated_by_master_password_rotation() {
    let dir = std::env::temp_dir().join(format!("mypasskey_qkey_{}", uuid::Uuid::new_v4()));
    let vault_path = dir.join("quick.mpk");

    let mut session = create_new_vault(&vault_path, "InitialMaster#2026").unwrap();
    let old_key = *session.key;
    let old_salt = session.salt;

    // Pre-derived key unlocks cleanly while master password matches.
    let quick = unlock_vault_with_key(&vault_path, &old_key, &old_salt).unwrap();
    assert_eq!(quick.salt, old_salt);
    drop(quick);

    // After rotating the master password, the previous key/salt must be rejected.
    change_master_password(
        &vault_path,
        &mut session,
        "InitialMaster#2026",
        "NewMaster#2027",
    )
    .unwrap();
    let new_key = *session.key;
    let new_salt = session.salt;
    drop(session);

    assert!(unlock_vault_with_key(&vault_path, &old_key, &old_salt).is_err());
    assert!(unlock_vault_with_key(&vault_path, &new_key, &old_salt).is_err());
    assert!(unlock_vault_with_key(&vault_path, &new_key, &new_salt).is_ok());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn multi_item_types_custom_fields_and_tags_round_trip_encrypted() {
    let dir = std::env::temp_dir().join(format!("mypasskey_types_{}", uuid::Uuid::new_v4()));
    let vault_path = dir.join("types.mpk");

    let mut session = create_new_vault(&vault_path, "TypesMaster#2026").unwrap();

    let mut card = PasswordEntry::new(
        "Corporate Visa".into(),
        String::new(),
        String::new(),
        String::new(),
        "Finance".into(),
        "Travel expenses".into(),
        true,
    );
    card.item_kind = ItemKind::PaymentCard;
    card.card = CardDetails {
        cardholder: "Jane Doe".into(),
        number: "4532 1111 2222 4242".into(),
        expiry: "12/29".into(),
        cvv: "987".into(),
        brand: "Visa".into(),
    };
    card.tags = vec!["billing".into(), "travel".into()];
    card.custom_fields = vec![
        CustomField {
            label: "PIN".into(),
            value: "8642".into(),
            hidden: true,
        },
        CustomField {
            label: "Support Phone".into(),
            value: "1-800-555-0199".into(),
            hidden: false,
        },
    ];

    let mut wifi = PasswordEntry::new(
        "Office 5G".into(),
        String::new(),
        "WifiSecret#99".into(),
        String::new(),
        "Work".into(),
        String::new(),
        false,
    );
    wifi.item_kind = ItemKind::Wifi;
    wifi.wifi = WifiDetails {
        ssid: "CorpNet-5G".into(),
        security: "WPA3".into(),
    };

    let mut key = PasswordEntry::new(
        "Prod Deploy Key".into(),
        "AKIAIOSFODNN7EXAMPLE".into(),
        "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY".into(),
        "https://api.example.com".into(),
        "Work".into(),
        String::new(),
        false,
    );
    key.item_kind = ItemKind::ApiKey;
    key.api_key = ApiKeyDetails {
        public_key: "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5".into(),
    };
    key.tags = vec!["prod".into(), "ssh".into()];

    let mut note = PasswordEntry::new(
        "Emergency Codes".into(),
        String::new(),
        String::new(),
        String::new(),
        "Personal".into(),
        "Backup phrase line 1\nBackup phrase line 2".into(),
        false,
    );
    note.item_kind = ItemKind::SecureNote;

    session.data.entries.extend([card, wifi, key, note]);
    save_session(&vault_path, &session).unwrap();
    drop(session);

    // Ensure zero plaintext leakage of card numbers, CVV, hidden custom fields, or tags on disk
    let raw = fs::read(&vault_path).unwrap();
    let lossy = String::from_utf8_lossy(&raw);
    assert!(!lossy.contains("4532 1111 2222 4242"));
    assert!(!lossy.contains("CorpNet-5G"));
    assert!(!lossy.contains("8642"));
    assert!(!lossy.contains("billing"));

    let reopened = unlock_vault(&vault_path, "TypesMaster#2026").unwrap();
    assert_eq!(reopened.data.entries.len(), 4);
    assert_eq!(reopened.data.entries[0].item_kind, ItemKind::PaymentCard);
    assert_eq!(reopened.data.entries[0].card.masked_number(), "•••• 4242");
    assert_eq!(reopened.data.entries[0].custom_fields.len(), 2);
    assert!(reopened.data.entries[0].custom_fields[0].hidden);
    assert_eq!(reopened.data.entries[0].tags, vec!["billing", "travel"]);
    assert_eq!(reopened.data.entries[1].wifi.ssid, "CorpNet-5G");
    assert_eq!(
        reopened.data.entries[2].api_key.public_key,
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5"
    );
    assert_eq!(reopened.data.entries[3].item_kind, ItemKind::SecureNote);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn tray_and_quick_search_settings_persist_and_remain_v1_compatible() {
    let dir = std::env::temp_dir().join(format!("mypasskey_tray_{}", uuid::Uuid::new_v4()));
    let vault_path = dir.join("tray.mpk");

    // 1. Legacy v1.0.0 VaultSettings & AppConfig JSON without tray/hotkey fields deserialize cleanly.
    let legacy_settings: VaultSettings =
        serde_json::from_str(r#"{"theme":"Dark","auto_lock_minutes":5}"#).unwrap();
    assert!(legacy_settings.minimize_to_tray);
    assert!(!legacy_settings.close_to_tray);
    assert!(legacy_settings.quick_search_hotkey_enabled);
    assert_eq!(
        legacy_settings.quick_search_hotkey,
        QuickSearchHotkey::CtrlShiftSpace
    );

    let legacy_cfg: AppConfig =
        serde_json::from_str(r#"{"vault_path":null,"last_theme":"Light"}"#).unwrap();
    assert!(legacy_cfg.minimize_to_tray);
    assert!(!legacy_cfg.close_to_tray);
    assert!(legacy_cfg.quick_search_hotkey_enabled);
    assert_eq!(
        legacy_cfg.quick_search_hotkey,
        QuickSearchHotkey::CtrlShiftSpace
    );

    // 2. Customized tray & global hotkey settings round-trip inside encrypted `.mpk` vault.
    let mut session = create_new_vault(&vault_path, "TrayMaster#2026").unwrap();
    session.data.settings.minimize_to_tray = false;
    session.data.settings.close_to_tray = true;
    session.data.settings.quick_search_hotkey_enabled = true;
    session.data.settings.quick_search_hotkey = QuickSearchHotkey::CtrlAltK;
    save_session(&vault_path, &session).unwrap();
    drop(session);

    let reopened = unlock_vault(&vault_path, "TrayMaster#2026").unwrap();
    assert!(!reopened.data.settings.minimize_to_tray);
    assert!(reopened.data.settings.close_to_tray);
    assert!(reopened.data.settings.quick_search_hotkey_enabled);
    assert_eq!(
        reopened.data.settings.quick_search_hotkey,
        QuickSearchHotkey::CtrlAltK
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn bulk_operations_and_duplicate_detection_round_trip_encrypted() {
    let dir = std::env::temp_dir().join(format!("mypasskey_bulk_{}", uuid::Uuid::new_v4()));
    let vault_path = dir.join("bulk.mpk");

    let mut session = create_new_vault(&vault_path, "BulkMaster#2026").unwrap();
    let e1 = PasswordEntry::new(
        "GitHub Work".into(),
        "Dev@Company.io".into(),
        "UniquePass#111".into(),
        "https://www.github.com/login".into(),
        "Personal".into(),
        String::new(),
        false,
    );
    let e2 = PasswordEntry::new(
        "GitHub Duplicate".into(),
        "dev@company.io".into(),
        "UniquePass#222".into(),
        "http://github.com/".into(),
        "Personal".into(),
        String::new(),
        false,
    );
    let e3 = PasswordEntry::new(
        "Stripe".into(),
        "billing@company.io".into(),
        "UniquePass#333".into(),
        "https://dashboard.stripe.com".into(),
        "Finance".into(),
        String::new(),
        false,
    );
    let id1 = e1.id.clone();
    let id2 = e2.id.clone();
    let id3 = e3.id.clone();
    session.data.entries.extend([e1, e2, e3]);

    // Detect duplicate URL + username pair across normalized URLs
    let dups = session.data.duplicate_entry_counts();
    assert_eq!(dups.get(&id1), Some(&1));
    assert_eq!(dups.get(&id2), Some(&1));
    assert!(!dups.contains_key(&id3));

    // Batch move category & favorite toggle, then trash the duplicate
    assert_eq!(
        session
            .data
            .move_entries_to_category(&[id1.clone(), id3.clone()], "Work"),
        2
    );
    assert_eq!(
        session
            .data
            .set_entries_favorite(&[id1.clone(), id3.clone()], true),
        2
    );
    assert_eq!(
        session
            .data
            .move_entries_to_trash(std::slice::from_ref(&id2)),
        1
    );
    save_session(&vault_path, &session).unwrap();
    drop(session);

    // Reload from encrypted disk and verify duplicate warning is resolved and batch edits persisted
    let reopened = unlock_vault(&vault_path, "BulkMaster#2026").unwrap();
    assert!(reopened.data.duplicate_entry_counts().is_empty());
    let loaded1 = reopened.data.entries.iter().find(|e| e.id == id1).unwrap();
    let loaded2 = reopened.data.entries.iter().find(|e| e.id == id2).unwrap();
    let loaded3 = reopened.data.entries.iter().find(|e| e.id == id3).unwrap();
    assert_eq!(loaded1.category, "Work");
    assert!(loaded1.favorite);
    assert!(loaded2.is_deleted());
    assert_eq!(loaded3.category, "Work");
    assert!(loaded3.favorite);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn browser_extension_native_messaging_matching_save_and_manifests() {
    let dir = std::env::temp_dir().join(format!("mypasskey_ext_{}", uuid::Uuid::new_v4()));
    let vault_path = dir.join("ext.mpk");

    // 1. Save new browser login, verify URL matching & credential verification, then update password.
    let mut session = create_new_vault(&vault_path, "ExtMaster#2026").unwrap();
    let (outcome, id, title) = upsert_browser_login(
        &mut session.data,
        "https://github.com/login",
        "GitHub",
        "octocat@github.com",
        "Initial#Pass2026",
    )
    .unwrap();
    assert_eq!(outcome, SaveLoginOutcome::Created);
    assert_eq!(title, "GitHub");

    let (host, matches) =
        match_entries_for_url(&session.data, "https://accounts.github.com/signin").unwrap();
    assert_eq!(host, "accounts.github.com");
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].id, id);
    assert_eq!(matches[0].match_quality, MatchQuality::SameDomain);

    let cred =
        resolve_credential_for_url(&session.data, &id, "https://www.github.com/session").unwrap();
    assert_eq!(cred.password, "Initial#Pass2026");
    assert!(resolve_credential_for_url(&session.data, &id, "https://evil-github.com").is_none());

    let (chk, _, _, _) = check_saved_login(
        &session.data,
        "https://github.com/login",
        "octocat@github.com",
        "Rotated#Pass2026",
    )
    .unwrap();
    assert_eq!(chk, CheckSavedStatus::PasswordChanged);

    let (upd_outcome, upd_id, _) = upsert_browser_login(
        &mut session.data,
        "https://github.com/login",
        "GitHub",
        "octocat@github.com",
        "Rotated#Pass2026",
    )
    .unwrap();
    assert_eq!(upd_outcome, SaveLoginOutcome::Updated);
    assert_eq!(upd_id, id);

    session.data.settings.browser_extension_enabled = true;
    session.data.settings.chrome_extension_ids =
        vec!["abcdefghijklmnopabcdefghijklmnop".to_owned()];
    save_session(&vault_path, &session).unwrap();
    drop(session);

    // 2. Reload encrypted vault and verify updated password, archived history, and settings persisted.
    let reopened = unlock_vault(&vault_path, "ExtMaster#2026").unwrap();
    assert!(reopened.data.settings.browser_extension_enabled);
    assert_eq!(
        reopened.data.settings.chrome_extension_ids,
        vec!["abcdefghijklmnopabcdefghijklmnop"]
    );
    assert_eq!(reopened.data.entries[0].password, "Rotated#Pass2026");
    assert_eq!(reopened.data.entries[0].password_history.len(), 1);
    assert_eq!(
        reopened.data.entries[0].password_history[0].password,
        "Initial#Pass2026"
    );

    // 3. Validate shipped browser extension manifests are valid JSON with required Native Messaging keys.
    let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("browser-extension");
    let chromium_manifest: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(manifest_dir.join("manifest.json")).unwrap())
            .unwrap();
    assert_eq!(chromium_manifest["manifest_version"], 3);
    assert!(chromium_manifest["permissions"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p == "nativeMessaging"));

    let firefox_manifest: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(manifest_dir.join("manifest.firefox.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(
        firefox_manifest["browser_specific_settings"]["gecko"]["id"],
        FIREFOX_EXTENSION_ID
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn updater_required_build_gate_and_settings_backward_compatibility() {
    // Legacy v1.0.0 VaultSettings & AppConfig default to `auto_check_updates = true`.
    let legacy_settings: VaultSettings =
        serde_json::from_str(r#"{"theme":"Dark","auto_lock_minutes":5}"#).unwrap();
    assert!(legacy_settings.auto_check_updates);

    let legacy_cfg: AppConfig =
        serde_json::from_str(r#"{"vault_path":null,"last_theme":"Dark"}"#).unwrap();
    assert!(legacy_cfg.auto_check_updates);
    assert!(legacy_cfg.required_update_floor.is_none());

    // A manifest requiring a higher build than APP_BUILD_NUMBER triggers a Required update block.
    let manifest = UpdateManifest {
        schema_version: 1,
        latest_version: "9.9.0".to_owned(),
        latest_build: APP_BUILD_NUMBER + 1,
        min_required_version: Some("9.9.0".to_owned()),
        min_required_build: Some(APP_BUILD_NUMBER + 1),
        required_reason: Some("Major security fix required.".to_owned()),
        release_date: Some("2026-12-25".to_owned()),
        release_notes_url: Some(
            "https://github.com/udavinw/MyPassKey/releases/tag/v9.9.0".to_owned(),
        ),
        download_url: Some(
            "https://github.com/udavinw/MyPassKey/releases/download/v9.9.0/MyPassKey-Setup-9.9.0-x64.exe"
                .to_owned(),
        ),
        portable_url: None,
        macos_arm64_url: Some(
            "https://github.com/udavinw/MyPassKey/releases/download/v9.9.0/MyPassKey-v9.9.0-macos-arm64.dmg"
                .to_owned(),
        ),
        macos_x64_url: Some(
            "https://github.com/udavinw/MyPassKey/releases/download/v9.9.0/MyPassKey-v9.9.0-macos-x64.dmg"
                .to_owned(),
        ),
        linux_x64_url: Some(
            "https://github.com/udavinw/MyPassKey/releases/download/v9.9.0/MyPassKey-v9.9.0-linux-x64.tar.gz"
                .to_owned(),
        ),
        installer_sha256: None,
        highlights: vec!["Critical security update".to_owned()],
    };

    let outcome =
        evaluate_manifest(&manifest, env!("CARGO_PKG_VERSION"), APP_BUILD_NUMBER).unwrap();
    let info = match outcome {
        UpdateCheckOutcome::UpdateAvailable(info) => info,
        UpdateCheckOutcome::UpToDate => unreachable!(),
    };
    assert_eq!(info.urgency, UpdateUrgency::Required);

    // Persisted required floor continues blocking the current build offline and clears after upgrade.
    let floor = info.to_required_floor();
    assert!(
        evaluate_persisted_floor(&floor, env!("CARGO_PKG_VERSION"), APP_BUILD_NUMBER).is_some()
    );
    assert!(evaluate_persisted_floor(&floor, "9.9.0", APP_BUILD_NUMBER + 1).is_none());

    // Hosted `docs/update.json` manifest is valid JSON, matches current release, and requires v1.0.0 to upgrade.
    let hosted_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("docs")
        .join("update.json");
    let hosted: UpdateManifest =
        serde_json::from_str(&fs::read_to_string(hosted_path).unwrap()).unwrap();
    assert_eq!(hosted.latest_version, env!("CARGO_PKG_VERSION"));
    assert_eq!(hosted.latest_build, APP_BUILD_NUMBER);
    assert_eq!(
        evaluate_manifest(&hosted, env!("CARGO_PKG_VERSION"), APP_BUILD_NUMBER).unwrap(),
        UpdateCheckOutcome::UpToDate
    );
    assert!(matches!(
        evaluate_manifest(&hosted, "1.0.0", 1).unwrap(),
        UpdateCheckOutcome::UpdateAvailable(ref u) if u.urgency == UpdateUrgency::Required
    ));
}
