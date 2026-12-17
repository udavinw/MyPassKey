//! Top-level application state, background workers, shortcuts, and lifecycle management.

mod detail;
mod list;
mod lock_screen;
mod modals;
mod quick_search;
mod sidebar;
mod top_nav;
mod widgets;

use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use arboard::Clipboard;
use egui::{
    Align2, CornerRadius, FontId, Frame, Id, Key, Margin, Modifiers, RichText, Sense, Stroke, Vec2,
};
use mypasskey::breach::{check_hashes_against_hibp, BreachError, PasswordHashQuery};
use mypasskey::browser::{detect_installed_browsers, open_url_in_browser, BrowserChoice};
use mypasskey::model::{
    normalize_tags, ApiKeyDetails, CardDetails, CustomField, ItemKind, PasswordEntry,
    QuickSearchHotkey, ThemeMode, VaultData, WifiDetails,
};
use mypasskey::native_messaging::{
    check_saved_login, is_valid_chromium_extension_id, match_entries_for_url,
    normalize_chromium_extension_ids, resolve_credential_for_url, upsert_browser_login,
    ExtensionRequest, ExtensionResponse, ResponsePayload, SaveLoginOutcome, PROTOCOL_VERSION,
};
use mypasskey::password_gen::{
    evaluate_strength, generate_password, GeneratorOptions, StrengthLevel,
};
use mypasskey::storage::{
    apply_imported_vault, change_master_password, create_new_vault, export_encrypted_data,
    load_app_config, read_encrypted_import, resolve_initial_vault_path, save_app_config,
    save_session, unlock_vault, AppConfig, ImportMode, UnlockedSession, VaultError,
};
use mypasskey::updater::{
    check_for_updates, evaluate_persisted_floor, RequiredUpdateFloor, UpdateCheckOutcome,
    UpdateError, UpdateInfo, UpdateUrgency,
};
use mypasskey::APP_BUILD_NUMBER;
use subtle::ConstantTimeEq;
use zeroize::{Zeroize, Zeroizing};

use crate::browser_bridge::{
    query_registration_status, register_native_messaging_hosts, unregister_native_messaging_hosts,
    BrowserBridgeServer, BrowserRegistrationStatus,
};
use crate::icons::{load_logo_texture, paint_icon, Icon};
use crate::os_security::{
    copy_secret_excluding_history, extract_window_handle, is_window_minimized,
    set_screen_capture_protection, CaptureProtectionStatus, OsSessionMonitor,
};
use crate::system_tray::{
    active_monitor_overlay_origin, force_foreground_window, restore_foreground_window,
    wake_hidden_window, HotkeyStatus, SystemTrayHost, TrayEvent, TrayRuntimeState,
};
use crate::theme::{apply_theme, configure_fonts, semibold_family, Palette, RADIUS_LG};
use crate::windows_hello::{
    check_availability as check_hello_availability, clear_credential as clear_hello_credential,
    enroll_with_hello, has_credential as has_hello_credential,
    refresh_credential_if_enrolled as refresh_hello_credential, unlock_with_hello,
    HelloAvailability, HelloError,
};

use quick_search::{NORMAL_MIN_INNER_SIZE, OVERLAY_MIN_INNER_SIZE, QUICK_SEARCH_SIZE};

#[derive(Debug, Clone, Copy)]
struct SavedWindowState {
    outer_pos: Option<egui::Pos2>,
    inner_size: Vec2,
    maximized: bool,
    was_hidden_in_tray: bool,
    was_minimized: bool,
    previous_foreground_hwnd: Option<isize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum CategoryFilter {
    All,
    Favorites,
    Category(String),
    Tag(String),
    Weak,
    Reused,
    Stale,
    Breached,
    Duplicates,
    RecycleBin,
}

impl CategoryFilter {
    pub(super) fn heading(&self) -> String {
        match self {
            Self::All => "All Items".to_owned(),
            Self::Favorites => "Favorites".to_owned(),
            Self::Category(c) => c.clone(),
            Self::Tag(t) => format!("#{t}"),
            Self::Weak => "Weak Passwords".to_owned(),
            Self::Reused => "Reused Passwords".to_owned(),
            Self::Stale => "Stale Passwords (>1 yr)".to_owned(),
            Self::Breached => "Breached Passwords".to_owned(),
            Self::Duplicates => "Duplicate Accounts".to_owned(),
            Self::RecycleBin => "Recycle Bin".to_owned(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SortColumn {
    Title,
    Username,
    Password,
    Url,
    /// Notes column (or deletion/expiration time inside the Recycle Bin).
    Notes,
}

/// Password-health findings for the unlocked vault. Holds record ids only — never secrets.
#[derive(Default)]
pub(super) struct VaultHealth {
    weak_ids: HashSet<String>,
    /// Record id -> number of *other* active records sharing the same password.
    reuse_counts: HashMap<String, usize>,
    /// Active password-checked records unchanged for 365+ days.
    stale_ids: HashSet<String>,
    /// Active password-checked records matched by the opt-in HIBP breach check.
    breached_ids: HashSet<String>,
    /// Record id -> number of *other* active records sharing the same normalized URL + username.
    duplicate_counts: HashMap<String, usize>,
    /// Subset of `duplicate_counts` belonging to password-health-checked records (for Vault Health score).
    health_duplicate_ids: HashSet<String>,
    active_total: usize,
}

impl VaultHealth {
    /// Lightweight fingerprint of vault entries, breach counts, and current UTC day so
    /// `VaultHealth::compute` only runs when vault data or breach results actually change.
    fn fingerprint(data: &VaultData, breach_counts: &HashMap<String, u64>) -> u64 {
        let mut hasher = DefaultHasher::new();
        let utc_day = chrono::Utc::now().timestamp().div_euclid(86_400);
        utc_day.hash(&mut hasher);
        data.entries.len().hash(&mut hasher);
        breach_counts.len().hash(&mut hasher);
        for e in &data.entries {
            e.id.hash(&mut hasher);
            e.item_kind.label().hash(&mut hasher);
            e.updated_at.hash(&mut hasher);
            e.deleted_at.hash(&mut hasher);
            e.password_updated_at.hash(&mut hasher);
            e.url.hash(&mut hasher);
            e.username.hash(&mut hasher);
            e.password.len().hash(&mut hasher);
            breach_counts
                .get(&e.id)
                .copied()
                .unwrap_or(0)
                .hash(&mut hasher);
        }
        hasher.finish()
    }

    fn compute(data: &VaultData, breach_counts: &HashMap<String, u64>) -> Self {
        let mut weak_ids = HashSet::new();
        let mut stale_ids = HashSet::new();
        let mut breached_ids = HashSet::new();
        let mut groups: HashMap<&str, Vec<&str>> = HashMap::new();
        let mut active_total = 0;
        let now_ts = chrono::Utc::now().timestamp();
        let duplicate_counts = data.duplicate_entry_counts();
        let mut health_duplicate_ids = HashSet::new();
        for e in data.entries.iter().filter(|e| !e.is_deleted()) {
            if !e.item_kind.checks_password_health() {
                continue;
            }
            active_total += 1;
            if duplicate_counts.contains_key(&e.id) {
                health_duplicate_ids.insert(e.id.clone());
            }
            if e.password.is_empty() {
                continue;
            }
            if matches!(
                evaluate_strength(&e.password).level,
                StrengthLevel::VeryWeak | StrengthLevel::Weak
            ) {
                weak_ids.insert(e.id.clone());
            }
            if e.is_password_stale_at(now_ts) {
                stale_ids.insert(e.id.clone());
            }
            if breach_counts.get(&e.id).copied().unwrap_or(0) > 0 {
                breached_ids.insert(e.id.clone());
            }
            groups.entry(e.password.as_str()).or_default().push(&e.id);
        }
        let mut reuse_counts = HashMap::new();
        for ids in groups.values().filter(|ids| ids.len() > 1) {
            for id in ids {
                reuse_counts.insert((*id).to_owned(), ids.len() - 1);
            }
        }
        Self {
            weak_ids,
            reuse_counts,
            stale_ids,
            breached_ids,
            duplicate_counts,
            health_duplicate_ids,
            active_total,
        }
    }

    pub(super) fn is_weak(&self, id: &str) -> bool {
        self.weak_ids.contains(id)
    }

    pub(super) fn reuse_count(&self, id: &str) -> usize {
        self.reuse_counts.get(id).copied().unwrap_or(0)
    }

    pub(super) fn is_stale(&self, id: &str) -> bool {
        self.stale_ids.contains(id)
    }

    pub(super) fn is_breached(&self, id: &str) -> bool {
        self.breached_ids.contains(id)
    }

    pub(super) fn duplicate_count(&self, id: &str) -> usize {
        self.duplicate_counts.get(id).copied().unwrap_or(0)
    }

    pub(super) fn weak_count(&self) -> usize {
        self.weak_ids.len()
    }

    pub(super) fn reused_count(&self) -> usize {
        self.reuse_counts.len()
    }

    pub(super) fn stale_count(&self) -> usize {
        self.stale_ids.len()
    }

    pub(super) fn breached_count(&self) -> usize {
        self.breached_ids.len()
    }

    pub(super) fn duplicates_count(&self) -> usize {
        self.duplicate_counts.len()
    }

    /// Percentage of active records with no weak/reused/stale/breached/duplicate finding.
    pub(super) fn score(&self) -> Option<u8> {
        if self.active_total == 0 {
            return None;
        }
        let flagged = self
            .weak_ids
            .iter()
            .chain(self.reuse_counts.keys())
            .chain(self.stale_ids.iter())
            .chain(self.breached_ids.iter())
            .chain(self.health_duplicate_ids.iter())
            .collect::<HashSet<_>>()
            .len();
        let healthy = self.active_total.saturating_sub(flagged);
        Some(((healthy * 100) / self.active_total) as u8)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum PendingDeleteConfirm {
    MoveRecordToTrash {
        id: String,
        title: String,
    },
    MoveRecordsToTrash {
        ids: Vec<String>,
    },
    DeleteRecordForever {
        id: String,
        title: String,
    },
    DeleteRecordsForever {
        ids: Vec<String>,
    },
    DeleteCategory {
        name: String,
        affected_records: usize,
        fallback_category: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ToastKind {
    Success,
    Info,
    Error,
}

pub(super) struct Toast {
    message: String,
    kind: ToastKind,
    expires_at: Instant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AuthTaskKind {
    Unlock,
    Create,
}

pub(super) struct PendingAuthTask {
    kind: AuthTaskKind,
    rx: Receiver<Result<UnlockedSession, VaultError>>,
}

pub(super) struct PendingRekeyTask {
    rx: Receiver<Result<UnlockedSession, VaultError>>,
}

pub(super) struct PendingExportTask {
    rx: Receiver<Result<(), VaultError>>,
}

pub(super) struct PendingImportTask {
    mode: ImportMode,
    rx: Receiver<Result<VaultData, VaultError>>,
}

pub(super) enum BreachWorkerMsg {
    Progress(usize, usize),
    Done(Result<HashMap<String, u64>, BreachError>),
}

pub(super) struct PendingBreachTask {
    rx: Receiver<BreachWorkerMsg>,
    pub(super) done_prefixes: usize,
    pub(super) total_prefixes: usize,
}

pub(super) struct PendingHelloCheck {
    rx: Receiver<HelloAvailability>,
}

pub(super) struct PendingHelloEnroll {
    rx: Receiver<Result<(), HelloError>>,
}

pub(super) struct PendingHelloUnlock {
    rx: Receiver<Result<UnlockedSession, HelloError>>,
}

pub(super) struct PendingUpdateCheck {
    manual: bool,
    rx: Receiver<Result<UpdateCheckOutcome, UpdateError>>,
}

pub(super) struct SplashState {
    pub(super) started_at: Instant,
    pub(super) checked_vault: bool,
}

#[derive(Default)]
pub(super) struct EntryForm {
    pub(super) editing_id: Option<String>,
    pub(super) item_kind: ItemKind,
    pub(super) title: String,
    pub(super) username: String,
    pub(super) password: String,
    pub(super) url: String,
    pub(super) category: String,
    pub(super) notes: String,
    pub(super) tags: Vec<String>,
    pub(super) tag_input: String,
    pub(super) custom_fields: Vec<CustomField>,
    pub(super) cardholder: String,
    pub(super) card_number: String,
    pub(super) card_expiry: String,
    pub(super) card_cvv: String,
    pub(super) card_brand: String,
    pub(super) show_card_number: bool,
    pub(super) show_card_cvv: bool,
    pub(super) wifi_ssid: String,
    pub(super) wifi_security: String,
    pub(super) api_public_key: String,
    pub(super) favorite: bool,
    pub(super) show_password: bool,
    pub(super) show_inline_generator: bool,
    pub(super) error: Option<String>,
    pub(super) needs_title_focus: bool,
}

impl EntryForm {
    pub(super) fn clear_secure(&mut self) {
        self.item_kind = ItemKind::Login;
        self.title.zeroize();
        self.username.zeroize();
        self.password.zeroize();
        self.url.zeroize();
        self.category.zeroize();
        self.notes.zeroize();
        for t in &mut self.tags {
            t.zeroize();
        }
        self.tags.clear();
        self.tag_input.zeroize();
        for f in &mut self.custom_fields {
            f.zeroize();
        }
        self.custom_fields.clear();
        self.cardholder.zeroize();
        self.card_number.zeroize();
        self.card_expiry.zeroize();
        self.card_cvv.zeroize();
        self.card_brand.zeroize();
        self.show_card_number = false;
        self.show_card_cvv = false;
        self.wifi_ssid.zeroize();
        self.wifi_security.zeroize();
        self.api_public_key.zeroize();
        self.editing_id = None;
        self.favorite = false;
        self.show_password = false;
        self.show_inline_generator = false;
        self.error = None;
        self.needs_title_focus = false;
    }

    pub(super) fn from_entry(entry: &PasswordEntry) -> Self {
        Self {
            editing_id: Some(entry.id.clone()),
            item_kind: entry.item_kind,
            title: entry.title.clone(),
            username: entry.username.clone(),
            password: entry.password.clone(),
            url: entry.url.clone(),
            category: entry.category.clone(),
            notes: entry.notes.clone(),
            tags: entry.tags.clone(),
            tag_input: String::new(),
            custom_fields: entry.custom_fields.clone(),
            cardholder: entry.card.cardholder.clone(),
            card_number: entry.card.number.clone(),
            card_expiry: entry.card.expiry.clone(),
            card_cvv: entry.card.cvv.clone(),
            card_brand: entry.card.brand.clone(),
            show_card_number: false,
            show_card_cvv: false,
            wifi_ssid: entry.wifi.ssid.clone(),
            wifi_security: if entry.wifi.security.is_empty() {
                "WPA3".to_owned()
            } else {
                entry.wifi.security.clone()
            },
            api_public_key: entry.api_key.public_key.clone(),
            favorite: entry.favorite,
            show_password: false,
            show_inline_generator: false,
            error: None,
            needs_title_focus: false,
        }
    }

    pub(super) fn new_with_category(
        category: String,
        initial_password: String,
        initial_kind: ItemKind,
        initial_tag: Option<String>,
    ) -> Self {
        let tags = initial_tag.into_iter().collect();
        let password = if matches!(initial_kind, ItemKind::Login | ItemKind::Wifi) {
            initial_password
        } else {
            String::new()
        };
        Self {
            item_kind: initial_kind,
            category,
            password,
            tags,
            wifi_security: "WPA3".to_owned(),
            show_password: true,
            needs_title_focus: true,
            ..Self::default()
        }
    }

    pub(super) fn add_tags_from_input(&mut self) {
        let parts: Vec<String> = self
            .tag_input
            .split([',', ';'])
            .map(|s| s.trim().to_owned())
            .collect();
        let mut combined = self.tags.clone();
        combined.extend(parts);
        self.tags = normalize_tags(&combined);
        self.tag_input.clear();
    }
}

#[derive(Default)]
pub(super) struct ChangePasswordForm {
    pub(super) current: String,
    pub(super) new_pass: String,
    pub(super) confirm: String,
    pub(super) show_passwords: bool,
    pub(super) error: Option<String>,
}

impl ChangePasswordForm {
    pub(super) fn clear_secure(&mut self) {
        self.current.zeroize();
        self.new_pass.zeroize();
        self.confirm.zeroize();
        self.show_passwords = false;
        self.error = None;
    }
}

pub(super) struct ExportModalState {
    pub(super) dest_path: PathBuf,
    pub(super) admin_password: String,
    pub(super) show_password: bool,
    pub(super) error: Option<String>,
    pub(super) needs_focus: bool,
}

impl ExportModalState {
    fn new(dest_path: PathBuf) -> Self {
        Self {
            dest_path,
            admin_password: String::new(),
            show_password: false,
            error: None,
            needs_focus: true,
        }
    }

    fn clear_secure(&mut self) {
        self.admin_password.zeroize();
        self.show_password = false;
        self.error = None;
    }
}

pub(super) struct ImportModalState {
    pub(super) src_path: PathBuf,
    pub(super) admin_password: String,
    pub(super) show_password: bool,
    pub(super) mode: ImportMode,
    pub(super) error: Option<String>,
    pub(super) needs_focus: bool,
}

impl ImportModalState {
    fn new(src_path: PathBuf) -> Self {
        Self {
            src_path,
            admin_password: String::new(),
            show_password: false,
            mode: ImportMode::Merge,
            error: None,
            needs_focus: true,
        }
    }

    fn clear_secure(&mut self) {
        self.admin_password.zeroize();
        self.show_password = false;
        self.error = None;
    }
}

pub struct PasswordManagerApp {
    pub(super) vault_path: PathBuf,
    pub(super) vault_exists: bool,
    pub(super) session: Option<UnlockedSession>,

    pub(super) theme_mode: ThemeMode,
    applied_theme: Option<ThemeMode>,
    palette: Palette,
    pub(super) logo_tex: Option<egui::TextureHandle>,
    pub(super) installed_browsers: Vec<BrowserChoice>,
    pub(super) custom_browser_input: String,
    trusted_custom_browser_path: Option<String>,

    pub(super) splash: Option<SplashState>,

    pub(super) master_input: String,
    pub(super) confirm_input: String,
    pub(super) show_master_input: bool,
    pub(super) auth_error: Option<String>,
    pub(super) needs_master_focus: bool,
    failed_unlock_attempts: u32,
    pub(super) unlock_cooldown_until: Option<Instant>,
    pub(super) pending_auth: Option<PendingAuthTask>,
    pub(super) pending_rekey: Option<PendingRekeyTask>,
    pub(super) pending_export: Option<PendingExportTask>,
    pub(super) pending_import: Option<PendingImportTask>,
    pub(super) pending_breach: Option<PendingBreachTask>,
    pub(super) breach_counts: HashMap<String, u64>,
    pub(super) breach_checked_once: bool,

    pub(super) filter: CategoryFilter,
    pub(super) kind_filter: Option<ItemKind>,
    pub(super) search_query: String,
    pub(super) focus_search_requested: bool,
    pub(super) search_dropdown_open: bool,
    pub(super) search_highlight_idx: usize,
    pub(super) search_bar_rect: Option<egui::Rect>,
    pub(super) drawer_open: bool,
    pub(super) health: VaultHealth,
    health_fingerprint: Option<u64>,
    pub(super) sort_col: SortColumn,
    pub(super) sort_asc: bool,
    pub(super) selected_entry_id: Option<String>,
    pub(super) selected_ids: HashSet<String>,
    pub(super) selection_anchor_id: Option<String>,
    pub(super) scroll_selected_into_view: bool,
    pub(super) reveal_preview_password: bool,
    pub(super) reveal_card_number: bool,
    pub(super) reveal_card_cvv: bool,
    pub(super) revealed_custom_fields: HashSet<usize>,
    pub(super) history_expanded: bool,
    pub(super) revealed_history_indices: HashSet<usize>,
    pub(super) confirm_clear_history: bool,
    pub(super) pending_delete: Option<PendingDeleteConfirm>,
    pub(super) confirm_empty_bin: bool,

    pub(super) adding_category: bool,
    pub(super) needs_category_focus: bool,
    pub(super) new_category_name: String,
    pub(super) category_error: Option<String>,

    pub(super) viewing_entry_id: Option<String>,
    pub(super) editor_form: Option<EntryForm>,
    pub(super) export_modal: Option<ExportModalState>,
    pub(super) import_modal: Option<ImportModalState>,
    pub(super) show_generator_modal: bool,
    pub(super) generator_opts: GeneratorOptions,
    pub(super) generated_preview: String,
    pub(super) show_settings_modal: bool,
    pub(super) change_pw_form: ChangePasswordForm,

    pub(super) last_activity: Instant,
    copied_secret_to_clipboard: bool,
    last_copied_secret: Option<Zeroizing<String>>,
    clipboard_auto_clear: Option<(Zeroizing<String>, Instant)>,
    recent_copy_key: Option<(String, Instant)>,
    toast: Option<Toast>,

    pub(super) screen_capture_protection: bool,
    pub(super) capture_protection_status: CaptureProtectionStatus,
    applied_capture_protection: Option<bool>,
    window_hwnd: Option<isize>,
    os_monitor: OsSessionMonitor,
    was_minimized: bool,
    deferred_os_lock: Option<&'static str>,
    pub(super) auto_lock_notice: Option<String>,

    pub(super) hello_availability: HelloAvailability,
    pub(super) hello_enrolled: bool,
    pub(super) pending_hello_check: Option<PendingHelloCheck>,
    pub(super) pending_hello_enroll: Option<PendingHelloEnroll>,
    pub(super) pending_hello_unlock: Option<PendingHelloUnlock>,

    pub(super) minimize_to_tray: bool,
    pub(super) close_to_tray: bool,
    pub(super) quick_search_hotkey_enabled: bool,
    pub(super) quick_search_hotkey: QuickSearchHotkey,
    system_tray: SystemTrayHost,
    hidden_in_tray: bool,
    allow_app_exit: bool,
    pending_foreground_focus: bool,
    last_normal_outer_pos: Option<egui::Pos2>,
    last_normal_inner_size: Vec2,
    last_normal_maximized: bool,
    saved_window_state: Option<SavedWindowState>,
    pub(super) quick_search_active: bool,
    pub(super) quick_search_query: String,
    pub(super) quick_search_highlight_idx: usize,
    pub(super) quick_search_needs_focus: bool,
    pub(super) quick_search_seen_focus: bool,
    pub(super) quick_search_opened_at: Option<Instant>,
    pub(super) quick_search_feedback: Option<(String, Instant)>,

    pub(super) browser_extension_enabled: bool,
    pub(super) chrome_extension_ids: Vec<String>,
    pub(super) chrome_ext_id_input: String,
    pub(super) browser_reg_status: BrowserRegistrationStatus,
    browser_bridge: Option<BrowserBridgeServer>,

    pub(super) auto_check_updates: bool,
    pub(super) skipped_update_version: Option<String>,
    required_update_floor: Option<RequiredUpdateFloor>,
    pub(super) pending_update_check: Option<PendingUpdateCheck>,
    pub(super) available_update_modal: Option<UpdateInfo>,
    pub(super) required_update_block: Option<UpdateInfo>,
    pub(super) update_status_summary: Option<String>,
}

impl PasswordManagerApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        configure_fonts(&cc.egui_ctx);

        let app_cfg = load_app_config();
        let vault_path = resolve_initial_vault_path(&app_cfg);
        let vault_exists = vault_path.exists();
        let generator_opts = GeneratorOptions::default();
        let generated_preview = generate_password(&generator_opts);
        let theme_mode = app_cfg.last_theme;
        let screen_capture_protection = app_cfg.screen_capture_protection;
        let minimize_to_tray = app_cfg.minimize_to_tray;
        let close_to_tray = app_cfg.close_to_tray;
        let quick_search_hotkey_enabled = app_cfg.quick_search_hotkey_enabled;
        let quick_search_hotkey = app_cfg.quick_search_hotkey;
        let browser_extension_enabled = app_cfg.browser_extension_enabled;
        let chrome_extension_ids = normalize_chromium_extension_ids(&app_cfg.chrome_extension_ids);
        let browser_reg_status = query_registration_status();
        let auto_check_updates = app_cfg.auto_check_updates;
        let skipped_update_version = app_cfg.skipped_update_version.clone();
        let trusted_custom_browser_path = app_cfg.trusted_custom_browser_path.clone();
        let mut required_update_floor = app_cfg.required_update_floor.clone();
        let required_update_block = required_update_floor.as_ref().and_then(|floor| {
            evaluate_persisted_floor(floor, env!("CARGO_PKG_VERSION"), APP_BUILD_NUMBER)
        });
        if required_update_floor.is_some() && required_update_block.is_none() {
            // The user has upgraded past the previously persisted minimum required build.
            required_update_floor = None;
            let mut cleaned_cfg = app_cfg.clone();
            cleaned_cfg.required_update_floor = None;
            save_app_config(&cleaned_cfg);
        }
        let palette = apply_theme(&cc.egui_ctx, theme_mode);
        let logo_tex = load_logo_texture(&cc.egui_ctx);
        let installed_browsers = detect_installed_browsers();
        let window_hwnd = extract_window_handle(cc);
        let (capture_protection_status, applied_capture_protection) = match window_hwnd {
            Some(hwnd) => (
                set_screen_capture_protection(hwnd, screen_capture_protection),
                Some(screen_capture_protection),
            ),
            None => (
                if CaptureProtectionStatus::is_supported_platform() {
                    CaptureProtectionStatus::Disabled
                } else {
                    CaptureProtectionStatus::Unsupported
                },
                None,
            ),
        };
        let os_monitor = OsSessionMonitor::start(cc.egui_ctx.clone());
        if let Some(hwnd) = window_hwnd {
            os_monitor.set_main_hwnd(hwnd);
        }
        let system_tray = SystemTrayHost::start(
            cc.egui_ctx.clone(),
            window_hwnd,
            quick_search_hotkey_enabled,
            quick_search_hotkey,
        );
        let browser_bridge = if browser_extension_enabled {
            BrowserBridgeServer::start(cc.egui_ctx.clone(), window_hwnd).ok()
        } else {
            None
        };
        let hello_enrolled = has_hello_credential(&vault_path);
        let pending_hello_check = spawn_hello_availability_check();
        let pending_update_check = if auto_check_updates {
            Some(spawn_update_check(false))
        } else {
            None
        };

        Self {
            vault_path,
            vault_exists,
            session: None,
            theme_mode,
            applied_theme: Some(theme_mode),
            palette,
            logo_tex,
            installed_browsers,
            custom_browser_input: trusted_custom_browser_path.clone().unwrap_or_default(),
            trusted_custom_browser_path,
            splash: Some(SplashState {
                started_at: Instant::now(),
                checked_vault: false,
            }),
            master_input: String::new(),
            confirm_input: String::new(),
            show_master_input: false,
            auth_error: None,
            needs_master_focus: true,
            failed_unlock_attempts: 0,
            unlock_cooldown_until: None,
            pending_auth: None,
            pending_rekey: None,
            pending_export: None,
            pending_import: None,
            pending_breach: None,
            breach_counts: HashMap::new(),
            breach_checked_once: false,
            filter: CategoryFilter::All,
            kind_filter: None,
            search_query: String::new(),
            focus_search_requested: false,
            search_dropdown_open: false,
            search_highlight_idx: 0,
            search_bar_rect: None,
            drawer_open: false,
            health: VaultHealth::default(),
            health_fingerprint: None,
            sort_col: SortColumn::Title,
            sort_asc: true,
            selected_entry_id: None,
            selected_ids: HashSet::new(),
            selection_anchor_id: None,
            scroll_selected_into_view: false,
            reveal_preview_password: false,
            reveal_card_number: false,
            reveal_card_cvv: false,
            revealed_custom_fields: HashSet::new(),
            history_expanded: false,
            revealed_history_indices: HashSet::new(),
            confirm_clear_history: false,
            pending_delete: None,
            confirm_empty_bin: false,
            adding_category: false,
            needs_category_focus: false,
            new_category_name: String::new(),
            category_error: None,
            viewing_entry_id: None,
            editor_form: None,
            export_modal: None,
            import_modal: None,
            show_generator_modal: false,
            generator_opts,
            generated_preview,
            show_settings_modal: false,
            change_pw_form: ChangePasswordForm::default(),
            last_activity: Instant::now(),
            copied_secret_to_clipboard: false,
            last_copied_secret: None,
            clipboard_auto_clear: None,
            recent_copy_key: None,
            toast: None,
            screen_capture_protection,
            capture_protection_status,
            applied_capture_protection,
            window_hwnd,
            os_monitor,
            was_minimized: false,
            deferred_os_lock: None,
            auto_lock_notice: None,
            hello_availability: if cfg!(windows) {
                HelloAvailability::NotConfigured
            } else {
                HelloAvailability::Unsupported
            },
            hello_enrolled,
            pending_hello_check: Some(pending_hello_check),
            pending_hello_enroll: None,
            pending_hello_unlock: None,
            minimize_to_tray,
            close_to_tray,
            quick_search_hotkey_enabled,
            quick_search_hotkey,
            system_tray,
            hidden_in_tray: false,
            allow_app_exit: false,
            pending_foreground_focus: false,
            last_normal_outer_pos: None,
            last_normal_inner_size: Vec2::new(1060.0, 680.0),
            last_normal_maximized: false,
            saved_window_state: None,
            quick_search_active: false,
            quick_search_query: String::new(),
            quick_search_highlight_idx: 0,
            quick_search_needs_focus: false,
            quick_search_seen_focus: false,
            quick_search_opened_at: None,
            quick_search_feedback: None,
            browser_extension_enabled,
            chrome_extension_ids,
            chrome_ext_id_input: String::new(),
            browser_reg_status,
            browser_bridge,
            auto_check_updates,
            skipped_update_version,
            required_update_floor,
            pending_update_check,
            available_update_modal: None,
            required_update_block,
            update_status_summary: None,
        }
    }

    pub(super) fn persist_app_config(&self) {
        let cfg = AppConfig {
            vault_path: Some(self.vault_path.to_string_lossy().into_owned()),
            last_theme: self.theme_mode,
            screen_capture_protection: self.screen_capture_protection,
            minimize_to_tray: self.minimize_to_tray,
            close_to_tray: self.close_to_tray,
            quick_search_hotkey_enabled: self.quick_search_hotkey_enabled,
            quick_search_hotkey: self.quick_search_hotkey,
            browser_extension_enabled: self.browser_extension_enabled,
            chrome_extension_ids: self.chrome_extension_ids.clone(),
            auto_check_updates: self.auto_check_updates,
            skipped_update_version: self.skipped_update_version.clone(),
            required_update_floor: self.required_update_floor.clone(),
            trusted_custom_browser_path: self.trusted_custom_browser_path.clone(),
        };
        save_app_config(&cfg);
    }

    pub(super) fn set_auto_check_updates_enabled(&mut self, enabled: bool) {
        self.auto_check_updates = enabled;
        self.persist_app_config();
        if let Some(session) = &mut self.session {
            session.data.settings.auto_check_updates = enabled;
            let _ = self.persist_session();
        }
        let msg = if enabled {
            "Automatic update checks enabled"
        } else {
            "Automatic update checks disabled"
        };
        self.show_toast(msg, ToastKind::Success);
    }

    pub(super) fn start_update_check(&mut self, manual: bool) {
        if self.pending_update_check.is_some() {
            return;
        }
        self.pending_update_check = Some(spawn_update_check(manual));
    }

    pub(super) fn skip_update_version(&mut self, version: &str) {
        self.skipped_update_version = Some(version.to_owned());
        self.available_update_modal = None;
        self.persist_app_config();
        self.show_toast(format!("Skipped v{version} reminder"), ToastKind::Info);
    }

    pub(super) fn request_app_exit(&mut self, ctx: &egui::Context) {
        self.allow_app_exit = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        if self.hidden_in_tray {
            if let Some(hwnd) = self.window_hwnd {
                wake_hidden_window(hwnd);
            }
        }
        ctx.request_repaint();
    }

    fn set_active_vault_path(&mut self, new_path: PathBuf) {
        self.vault_path = new_path;
        self.vault_exists = self.vault_path.exists();
        self.hello_enrolled = has_hello_credential(&self.vault_path);
        self.auth_error = None;
        self.auto_lock_notice = None;
        self.failed_unlock_attempts = 0;
        self.unlock_cooldown_until = None;
        self.master_input.zeroize();
        self.confirm_input.zeroize();
        self.needs_master_focus = true;
        self.persist_app_config();
    }

    pub(super) fn pick_open_existing_vault(&mut self) {
        let mut dlg = rfd::FileDialog::new()
            .set_title("Open Encrypted Vault")
            .add_filter("MyPassKey Vaults", &["mpk"])
            .add_filter("All Files", &["*"]);
        if let Some(parent) = self.vault_path.parent() {
            if parent.exists() {
                dlg = dlg.set_directory(parent);
            }
        }
        if let Some(chosen) = dlg.pick_file() {
            self.set_active_vault_path(chosen);
            self.show_toast("Vault selected", ToastKind::Info);
        }
    }

    pub(super) fn pick_new_vault_location(&mut self) {
        let mut dlg = rfd::FileDialog::new()
            .set_title("Choose Location for New Vault")
            .set_file_name("vault.mpk")
            .add_filter("MyPassKey Encrypted File", &["mpk"]);
        if let Some(parent) = self.vault_path.parent() {
            if parent.exists() {
                dlg = dlg.set_directory(parent);
            }
        }
        if let Some(chosen) = dlg.save_file() {
            self.set_active_vault_path(chosen);
            self.show_toast("Vault location updated", ToastKind::Info);
        }
    }

    pub(super) fn save_vault_as_dialog(&mut self) {
        let Some(session) = &self.session else {
            return;
        };
        let mut dlg = rfd::FileDialog::new()
            .set_title("Save Encrypted Vault As")
            .set_file_name(
                self.vault_path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("vault.mpk"),
            )
            .add_filter("MyPassKey Encrypted File", &["mpk"]);
        if let Some(parent) = self.vault_path.parent() {
            if parent.exists() {
                dlg = dlg.set_directory(parent);
            }
        }
        if let Some(dest) = dlg.save_file() {
            match save_session(&dest, session) {
                Ok(()) => {
                    self.vault_path = dest;
                    self.vault_exists = true;
                    self.hello_enrolled = has_hello_credential(&self.vault_path);
                    self.persist_app_config();
                    self.show_toast("Vault saved to new location", ToastKind::Success);
                }
                Err(e) => {
                    self.show_toast(format!("Save As failed: {e}"), ToastKind::Error);
                }
            }
        }
    }

    pub(super) fn start_export_dialog(&mut self) {
        let default_name = format!(
            "mypasskey-export-{}.mpkbackup",
            chrono::Local::now().format("%Y-%m-%d")
        );
        let mut dlg = rfd::FileDialog::new()
            .set_title("Choose Destination for Encrypted Export")
            .set_file_name(&default_name)
            .add_filter("MyPassKey Encrypted Backup", &["mpkbackup"]);
        if let Some(parent) = self.vault_path.parent() {
            if parent.exists() {
                dlg = dlg.set_directory(parent);
            }
        }
        if let Some(dest) = dlg.save_file() {
            self.show_settings_modal = false;
            self.export_modal = Some(ExportModalState::new(dest));
        }
    }

    pub(super) fn start_import_dialog(&mut self) {
        let mut dlg = rfd::FileDialog::new()
            .set_title("Select Encrypted Backup or Vault to Import")
            .add_filter("MyPassKey Backups & Vaults", &["mpkbackup", "mpk"])
            .add_filter("All Files", &["*"]);
        if let Some(parent) = self.vault_path.parent() {
            if parent.exists() {
                dlg = dlg.set_directory(parent);
            }
        }
        if let Some(src) = dlg.pick_file() {
            self.show_settings_modal = false;
            self.import_modal = Some(ImportModalState::new(src));
        }
    }

    pub(super) fn close_export_modal(&mut self) {
        if let Some(ref mut m) = self.export_modal {
            m.clear_secure();
        }
        self.export_modal = None;
    }

    pub(super) fn close_import_modal(&mut self) {
        if let Some(ref mut m) = self.import_modal {
            m.clear_secure();
        }
        self.import_modal = None;
    }

    pub(super) fn submit_export(&mut self) {
        if self.pending_export.is_some() {
            return;
        }
        let Some(modal) = &mut self.export_modal else {
            return;
        };
        if modal.admin_password.is_empty() {
            modal.error = Some("Enter your Master / Admin password to export.".to_owned());
            return;
        }
        let Some(session) = &self.session else {
            return;
        };

        modal.error = None;
        let dest = modal.dest_path.clone();
        let pw = modal.admin_password.clone();
        let cloned_session = UnlockedSession {
            data: session.data.clone(),
            key: session.key.clone(),
            salt: session.salt,
            kdf_params: session.kdf_params,
        };
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut admin_pw = pw;
            let res = export_encrypted_data(&dest, &cloned_session, &admin_pw);
            admin_pw.zeroize();
            let _ = tx.send(res);
        });
        self.pending_export = Some(PendingExportTask { rx });
    }

    pub(super) fn submit_import(&mut self) {
        if self.pending_import.is_some() {
            return;
        }
        let Some(modal) = &mut self.import_modal else {
            return;
        };
        if modal.admin_password.is_empty() {
            modal.error =
                Some("Master / Admin password is required to restore this backup.".to_owned());
            return;
        }

        modal.error = None;
        let src = modal.src_path.clone();
        let pw = modal.admin_password.clone();
        let mode = modal.mode;
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut admin_pw = pw;
            let res = read_encrypted_import(&src, &admin_pw);
            admin_pw.zeroize();
            let _ = tx.send(res);
        });
        self.pending_import = Some(PendingImportTask { mode, rx });
    }

    fn ensure_theme(&mut self, ctx: &egui::Context) -> Palette {
        if self.applied_theme != Some(self.theme_mode) {
            self.palette = apply_theme(ctx, self.theme_mode);
            self.applied_theme = Some(self.theme_mode);
        }
        self.palette
    }

    pub(super) fn show_toast(&mut self, message: impl Into<String>, kind: ToastKind) {
        self.toast = Some(Toast {
            message: message.into(),
            kind,
            expires_at: Instant::now() + Duration::from_millis(2600),
        });
    }

    pub(super) fn copy_to_clipboard(
        &mut self,
        text: &str,
        label: &str,
        is_secret: bool,
        feedback_key: Option<String>,
    ) {
        if text.is_empty() {
            self.show_toast(format!("{label} is empty"), ToastKind::Info);
            return;
        }
        let write_result: Result<(), String> = if is_secret {
            match copy_secret_excluding_history(text) {
                Ok(true) => Ok(()),
                Ok(false) => Clipboard::new()
                    .and_then(|mut cb| cb.set_text(text.to_owned()))
                    .map_err(|e| e.to_string()),
                Err(err) => Err(err),
            }
        } else {
            Clipboard::new()
                .and_then(|mut cb| cb.set_text(text.to_owned()))
                .map_err(|e| e.to_string())
        };
        match write_result {
            Ok(()) => {
                if is_secret {
                    self.copied_secret_to_clipboard = true;
                    self.last_copied_secret = Some(Zeroizing::new(text.to_owned()));
                    let clear_secs = self
                        .session
                        .as_ref()
                        .map_or(30, |s| s.data.settings.clipboard_clear_seconds);
                    if clear_secs > 0 {
                        self.clipboard_auto_clear = Some((
                            Zeroizing::new(text.to_owned()),
                            Instant::now() + Duration::from_secs(u64::from(clear_secs)),
                        ));
                    } else {
                        self.clipboard_auto_clear = None;
                    }
                }
                if let Some(key) = feedback_key {
                    self.recent_copy_key =
                        Some((key, Instant::now() + Duration::from_millis(1200)));
                }
                self.show_toast(format!("{label} copied"), ToastKind::Success);
            }
            Err(e) => {
                self.show_toast(format!("Clipboard error: {e}"), ToastKind::Error);
            }
        }
    }

    fn check_clipboard_auto_clear(&mut self, ctx: &egui::Context) {
        let Some((expected_secret, clear_at)) = &self.clipboard_auto_clear else {
            return;
        };
        if Instant::now() >= *clear_at {
            if let Ok(mut cb) = Clipboard::new() {
                if let Ok(mut current) = cb.get_text() {
                    let matches = current.len() == expected_secret.len()
                        && bool::from(current.as_bytes().ct_eq(expected_secret.as_bytes()));
                    current.zeroize();
                    if matches {
                        let _ = cb.set_text(String::new());
                        self.copied_secret_to_clipboard = false;
                        self.last_copied_secret = None;
                        self.show_toast("Clipboard auto-cleared", ToastKind::Info);
                    }
                }
            }
            self.clipboard_auto_clear = None;
        } else {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
    }

    fn clear_clipboard_if_matches_secret(&mut self) {
        let Some(expected_secret) = self.last_copied_secret.take() else {
            return;
        };
        if let Ok(mut cb) = Clipboard::new() {
            if let Ok(mut current) = cb.get_text() {
                let matches = current.len() == expected_secret.len()
                    && bool::from(current.as_bytes().ct_eq(expected_secret.as_bytes()));
                current.zeroize();
                if matches {
                    let _ = cb.set_text(String::new());
                }
            }
        }
        self.copied_secret_to_clipboard = false;
        self.clipboard_auto_clear = None;
    }

    /// Seconds until a copied secret is wiped from the clipboard, if a wipe is pending.
    pub(super) fn clipboard_clear_remaining(&self) -> Option<u64> {
        self.clipboard_auto_clear
            .as_ref()
            .map(|(_, at)| at.saturating_duration_since(Instant::now()).as_secs() + 1)
    }

    pub(super) fn is_recently_copied(&self, key: &str) -> bool {
        self.recent_copy_key
            .as_ref()
            .is_some_and(|(k, exp)| k == key && Instant::now() < *exp)
    }

    pub(super) fn open_url(&mut self, url: &str) {
        let browser = self.preferred_browser();
        match open_url_in_browser(url, &browser) {
            Ok(()) => {
                self.show_toast(
                    format!("Opened in {}", browser.short_label()),
                    ToastKind::Info,
                );
            }
            Err(e) => {
                self.show_toast(e.to_string(), ToastKind::Error);
            }
        }
    }

    pub(super) fn preferred_browser(&self) -> BrowserChoice {
        match self
            .session
            .as_ref()
            .map(|s| s.data.settings.preferred_browser.clone())
            .unwrap_or_default()
        {
            // Never auto-trust a Custom executable path loaded from an untrusted `.mpk` vault;
            // only execute it if it matches the locally trusted path stored in `AppConfig`.
            BrowserChoice::Custom(ref p)
                if self.trusted_custom_browser_path.as_deref() != Some(p.as_str()) =>
            {
                BrowserChoice::SystemDefault
            }
            other => other,
        }
    }

    pub(super) fn set_preferred_browser(&mut self, choice: BrowserChoice) {
        if let BrowserChoice::Custom(ref p) = choice {
            let trimmed = p.trim().to_owned();
            self.custom_browser_input.clone_from(&trimmed);
            self.trusted_custom_browser_path = Some(trimmed);
            self.persist_app_config();
        }
        if let Some(session) = &mut self.session {
            if session.data.settings.preferred_browser != choice {
                let label = choice.label();
                session.data.settings.preferred_browser = choice;
                if self.persist_session() {
                    self.show_toast(format!("Browser set to {label}"), ToastKind::Success);
                }
            }
        }
    }

    pub(super) fn clear_clipboard(&mut self, notify: bool) {
        if let Ok(mut cb) = Clipboard::new() {
            let _ = cb.set_text(String::new());
            self.copied_secret_to_clipboard = false;
            self.last_copied_secret = None;
            self.clipboard_auto_clear = None;
            if notify {
                self.show_toast("Clipboard cleared", ToastKind::Info);
            }
        }
    }

    pub(super) fn persist_session(&mut self) -> bool {
        if let Some(session) = &self.session {
            match save_session(&self.vault_path, session) {
                Ok(()) => true,
                Err(e) => {
                    self.show_toast(format!("Save failed: {e}"), ToastKind::Error);
                    false
                }
            }
        } else {
            false
        }
    }

    pub(super) fn toggle_theme(&mut self) {
        self.theme_mode = match self.theme_mode {
            ThemeMode::Dark => ThemeMode::Light,
            ThemeMode::Light => ThemeMode::Dark,
        };
        self.persist_app_config();
        if let Some(session) = &mut self.session {
            session.data.settings.theme = self.theme_mode;
            self.persist_session();
        }
    }

    pub(super) fn start_new_entry(&mut self) {
        let default_cat = match &self.filter {
            CategoryFilter::Category(cat) => cat.clone(),
            _ => self
                .session
                .as_ref()
                .and_then(|s| s.data.categories.first().cloned())
                .unwrap_or_else(|| "Personal".to_owned()),
        };
        let initial_tag = match &self.filter {
            CategoryFilter::Tag(tag) => Some(tag.clone()),
            _ => None,
        };
        let initial_kind = self.kind_filter.unwrap_or(ItemKind::Login);
        let initial_password = generate_password(&self.generator_opts);
        self.viewing_entry_id = None;
        self.editor_form = Some(EntryForm::new_with_category(
            default_cat,
            initial_password,
            initial_kind,
            initial_tag,
        ));
        self.pending_delete = None;
        self.drawer_open = false;
    }

    pub(super) fn reset_detail_view_state(&mut self) {
        self.reveal_preview_password = false;
        self.reveal_card_number = false;
        self.reveal_card_cvv = false;
        self.revealed_custom_fields.clear();
        self.history_expanded = false;
        self.revealed_history_indices.clear();
        self.confirm_clear_history = false;
    }

    /// Opens a record in the centered View Details popup modal.
    pub(super) fn open_view_entry(&mut self, id: String) {
        self.close_editor();
        if self.selected_entry_id.as_deref() != Some(id.as_str()) {
            self.reset_detail_view_state();
        }
        self.selected_entry_id = Some(id.clone());
        self.viewing_entry_id = Some(id);
        self.pending_delete = None;
    }

    /// Opens a search hit, widening the filter when the record is not in the current view.
    pub(super) fn reveal_entry_from_search(&mut self, id: String) {
        self.search_dropdown_open = false;
        if !self.filtered_entries().iter().any(|e| e.id == id) {
            self.filter = CategoryFilter::All;
            self.kind_filter = None;
        }
        self.open_view_entry(id);
    }

    pub(super) fn start_edit_entry(&mut self, entry: &PasswordEntry) {
        self.viewing_entry_id = None;
        self.editor_form = Some(EntryForm::from_entry(entry));
        self.pending_delete = None;
    }

    pub(super) fn request_trash_record(&mut self, id: &str) {
        let Some(title) = self.session.as_ref().and_then(|s| {
            s.data
                .entries
                .iter()
                .find(|e| e.id == id)
                .map(|e| e.title.clone())
        }) else {
            return;
        };
        self.pending_delete = Some(PendingDeleteConfirm::MoveRecordToTrash {
            id: id.to_owned(),
            title,
        });
    }

    pub(super) fn request_delete_record_forever(&mut self, id: &str) {
        let Some(title) = self.session.as_ref().and_then(|s| {
            s.data
                .entries
                .iter()
                .find(|e| e.id == id)
                .map(|e| e.title.clone())
        }) else {
            return;
        };
        self.pending_delete = Some(PendingDeleteConfirm::DeleteRecordForever {
            id: id.to_owned(),
            title,
        });
    }

    pub(super) fn request_bulk_trash_records(&mut self, ids: Vec<String>) {
        if ids.is_empty() {
            return;
        }
        if ids.len() == 1 {
            if let Some(id) = ids.first() {
                self.request_trash_record(id);
            }
            return;
        }
        self.pending_delete = Some(PendingDeleteConfirm::MoveRecordsToTrash { ids });
    }

    pub(super) fn request_bulk_delete_records_forever(&mut self, ids: Vec<String>) {
        if ids.is_empty() {
            return;
        }
        if ids.len() == 1 {
            if let Some(id) = ids.first() {
                self.request_delete_record_forever(id);
            }
            return;
        }
        self.pending_delete = Some(PendingDeleteConfirm::DeleteRecordsForever { ids });
    }

    pub(super) fn bulk_move_category(&mut self, ids: &[String], category: &str) {
        if ids.is_empty() {
            return;
        }
        let moved = self
            .session
            .as_mut()
            .map_or(0, |s| s.data.move_entries_to_category(ids, category));
        self.selected_ids.clear();
        self.selection_anchor_id = None;
        if moved > 0 {
            if self.persist_session() {
                let noun = if moved == 1 { "item" } else { "items" };
                self.show_toast(
                    format!("Moved {moved} {noun} to {category}"),
                    ToastKind::Success,
                );
            }
        } else {
            self.show_toast(
                format!("Selected items are already in {category}"),
                ToastKind::Info,
            );
        }
    }

    pub(super) fn bulk_set_favorite(&mut self, ids: &[String], favorite: bool) {
        if ids.is_empty() {
            return;
        }
        let updated = self
            .session
            .as_mut()
            .map_or(0, |s| s.data.set_entries_favorite(ids, favorite));
        self.selected_ids.clear();
        self.selection_anchor_id = None;
        if updated > 0 && self.persist_session() {
            let noun = if updated == 1 { "item" } else { "items" };
            let msg = if favorite {
                format!("Added {updated} {noun} to favorites")
            } else {
                format!("Removed {updated} {noun} from favorites")
            };
            self.show_toast(msg, ToastKind::Success);
        }
    }

    pub(super) fn bulk_restore_records(&mut self, ids: &[String]) {
        if ids.is_empty() {
            return;
        }
        let restored = self
            .session
            .as_mut()
            .map_or(0, |s| s.data.restore_entries_from_trash(ids));
        self.selected_ids.clear();
        self.selection_anchor_id = None;
        if let Some(sel) = &self.selected_entry_id {
            if ids.iter().any(|id| id == sel) {
                self.selected_entry_id = None;
            }
        }
        if restored > 0 && self.persist_session() {
            let noun = if restored == 1 { "item" } else { "items" };
            self.show_toast(format!("Restored {restored} {noun}"), ToastKind::Success);
        }
    }

    pub(super) fn clear_bulk_selection(&mut self) {
        self.selected_ids.clear();
        self.selection_anchor_id = None;
    }

    pub(super) fn request_delete_category(&mut self, name: &str) {
        let Some(session) = &self.session else {
            return;
        };
        let affected_records = session
            .data
            .entries
            .iter()
            .filter(|e| e.category.eq_ignore_ascii_case(name))
            .count();
        let fallback_category = session
            .data
            .categories
            .iter()
            .find(|c| !c.eq_ignore_ascii_case(name))
            .cloned()
            .unwrap_or_else(|| "Personal".to_owned());
        self.drawer_open = false;
        self.pending_delete = Some(PendingDeleteConfirm::DeleteCategory {
            name: name.to_owned(),
            affected_records,
            fallback_category,
        });
    }

    pub(super) fn close_editor(&mut self) {
        if let Some(ref mut form) = self.editor_form {
            form.clear_secure();
        }
        self.editor_form = None;
    }

    pub(super) fn commit_entry_form(&mut self) {
        let Some(form) = &mut self.editor_form else {
            return;
        };

        if !form.tag_input.trim().is_empty() {
            form.add_tags_from_input();
        }

        let item_kind = form.item_kind;
        let title = form.title.trim().to_owned();
        if title.is_empty() {
            form.error = Some("Please enter a title.".to_owned());
            return;
        }
        if item_kind == ItemKind::Login && form.password.is_empty() {
            form.error = Some("Please enter or generate a password.".to_owned());
            return;
        }
        if item_kind == ItemKind::PaymentCard && form.card_number.trim().is_empty() {
            form.error = Some("Please enter a card number.".to_owned());
            return;
        }
        if item_kind == ItemKind::Wifi && form.wifi_ssid.trim().is_empty() {
            form.error = Some("Please enter a Wi-Fi network name (SSID).".to_owned());
            return;
        }

        let username = match item_kind {
            ItemKind::Login | ItemKind::ApiKey => form.username.trim().to_owned(),
            _ => String::new(),
        };
        let password = match item_kind {
            ItemKind::Login | ItemKind::Wifi | ItemKind::ApiKey => form.password.clone(),
            ItemKind::SecureNote | ItemKind::PaymentCard => String::new(),
        };
        let url = match item_kind {
            ItemKind::Login | ItemKind::ApiKey => form.url.trim().to_owned(),
            _ => String::new(),
        };
        let category = if form.category.trim().is_empty() {
            "Personal".to_owned()
        } else {
            form.category.trim().to_owned()
        };
        let notes = form.notes.clone();
        let tags = normalize_tags(&form.tags);
        let custom_fields: Vec<CustomField> = form
            .custom_fields
            .iter()
            .filter_map(|f| {
                let lbl = f.label.trim();
                let val = f.value.trim();
                if lbl.is_empty() && val.is_empty() {
                    return None;
                }
                Some(CustomField {
                    label: if lbl.is_empty() {
                        "Custom field".to_owned()
                    } else {
                        lbl.to_owned()
                    },
                    value: f.value.clone(),
                    hidden: f.hidden,
                })
            })
            .collect();
        let card = if item_kind == ItemKind::PaymentCard {
            CardDetails {
                cardholder: form.cardholder.trim().to_owned(),
                number: form.card_number.trim().to_owned(),
                expiry: form.card_expiry.trim().to_owned(),
                cvv: form.card_cvv.trim().to_owned(),
                brand: form.card_brand.trim().to_owned(),
            }
        } else {
            CardDetails::default()
        };
        let wifi = if item_kind == ItemKind::Wifi {
            WifiDetails {
                ssid: form.wifi_ssid.trim().to_owned(),
                security: if form.wifi_security.trim().is_empty() {
                    "WPA3".to_owned()
                } else {
                    form.wifi_security.trim().to_owned()
                },
            }
        } else {
            WifiDetails::default()
        };
        let api_key = if item_kind == ItemKind::ApiKey {
            ApiKeyDetails {
                public_key: form.api_public_key.trim().to_owned(),
            }
        } else {
            ApiKeyDetails::default()
        };
        let favorite = form.favorite;
        let editing_id = form.editing_id.clone();

        let saved_id = if let Some(session) = &mut self.session {
            if let Some(id) = editing_id {
                if let Some(existing) = session.data.entries.iter_mut().find(|e| e.id == id) {
                    existing.item_kind = item_kind;
                    existing.title = title;
                    existing.username = username;
                    if password.is_empty() {
                        existing.password.zeroize();
                        self.breach_counts.remove(&id);
                    } else if existing.update_password(password) {
                        self.breach_counts.remove(&id);
                    }
                    existing.url = url;
                    existing.category = category;
                    existing.notes = notes;
                    existing.tags = tags;
                    existing.custom_fields = custom_fields;
                    existing.card = card;
                    existing.wifi = wifi;
                    existing.api_key = api_key;
                    existing.favorite = favorite;
                    existing.touch();
                }
                id
            } else {
                let mut entry =
                    PasswordEntry::new(title, username, password, url, category, notes, favorite);
                entry.item_kind = item_kind;
                entry.tags = tags;
                entry.custom_fields = custom_fields;
                entry.card = card;
                entry.wifi = wifi;
                entry.api_key = api_key;
                let id = entry.id.clone();
                session.data.entries.push(entry);
                id
            }
        } else {
            return;
        };

        self.close_editor();
        self.selected_entry_id = Some(saved_id);
        self.reset_detail_view_state();

        if self.persist_session() {
            self.show_toast("Saved", ToastKind::Success);
        }
    }

    pub(super) fn restore_password_from_history(&mut self, entry_id: &str, index: usize) {
        let restored = self.session.as_mut().is_some_and(|s| {
            s.data
                .entries
                .iter_mut()
                .find(|e| e.id == entry_id && !e.is_deleted())
                .is_some_and(|e| e.restore_password_from_history(index))
        });
        if restored {
            self.breach_counts.remove(entry_id);
            self.revealed_history_indices.clear();
            self.confirm_clear_history = false;
            if self.persist_session() {
                self.show_toast("Password restored from history", ToastKind::Success);
            }
        }
    }

    pub(super) fn remove_password_history_at(&mut self, entry_id: &str, index: usize) {
        let removed = self.session.as_mut().is_some_and(|s| {
            s.data
                .entries
                .iter_mut()
                .find(|e| e.id == entry_id && !e.is_deleted())
                .is_some_and(|e| e.remove_password_history_at(index))
        });
        if removed {
            self.revealed_history_indices.clear();
            self.confirm_clear_history = false;
            if self.persist_session() {
                self.show_toast("Removed from password history", ToastKind::Info);
            }
        }
    }

    pub(super) fn clear_password_history(&mut self, entry_id: &str) {
        let removed = self.session.as_mut().map_or(0, |s| {
            s.data
                .entries
                .iter_mut()
                .find(|e| e.id == entry_id && !e.is_deleted())
                .map_or(0, PasswordEntry::clear_password_history)
        });
        self.confirm_clear_history = false;
        self.revealed_history_indices.clear();
        if removed > 0 {
            self.history_expanded = false;
            if self.persist_session() {
                self.show_toast(
                    format!("Cleared {removed} historical password(s)"),
                    ToastKind::Info,
                );
            }
        }
    }

    pub(super) fn handle_change_master_password(&mut self) {
        if self.change_pw_form.new_pass.chars().count() < 8 {
            self.change_pw_form.error =
                Some("New master password must be at least 8 characters.".to_owned());
            return;
        }
        if self.change_pw_form.new_pass != self.change_pw_form.confirm {
            self.change_pw_form.error = Some("New passwords do not match.".to_owned());
            return;
        }

        if let Some(session) = &self.session {
            self.change_pw_form.error = None;
            let path = self.vault_path.clone();
            let current_pw = self.change_pw_form.current.clone();
            let new_pw = self.change_pw_form.new_pass.clone();
            let mut cloned_session = UnlockedSession {
                data: session.data.clone(),
                key: session.key.clone(),
                salt: session.salt,
                kdf_params: session.kdf_params,
            };

            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let mut cur = current_pw;
                let mut nxt = new_pw;
                let res = change_master_password(&path, &mut cloned_session, &cur, &nxt)
                    .map(|()| cloned_session);
                cur.zeroize();
                nxt.zeroize();
                let _ = tx.send(res);
            });
            self.pending_rekey = Some(PendingRekeyTask { rx });
        }
    }

    pub(super) fn has_blocking_crypto_task(&self) -> bool {
        self.pending_rekey.is_some()
            || self.pending_export.is_some()
            || self.pending_import.is_some()
    }

    fn sync_capture_protection(&mut self, frame: &eframe::Frame) {
        if self.window_hwnd.is_none() {
            if let Some(hwnd) = extract_window_handle(frame) {
                self.window_hwnd = Some(hwnd);
                self.os_monitor.set_main_hwnd(hwnd);
                self.system_tray.set_main_hwnd(hwnd);
                if let Some(bridge) = &self.browser_bridge {
                    bridge.set_main_hwnd(hwnd);
                }
            }
        }
        if self.applied_capture_protection != Some(self.screen_capture_protection) {
            if let Some(hwnd) = self.window_hwnd {
                self.capture_protection_status =
                    set_screen_capture_protection(hwnd, self.screen_capture_protection);
                self.applied_capture_protection = Some(self.screen_capture_protection);
            }
        }
    }

    pub(super) fn hotkey_status(&self) -> HotkeyStatus {
        self.system_tray.hotkey_status()
    }

    pub(super) fn is_browser_bridge_running(&self) -> bool {
        self.browser_bridge.is_some()
    }

    pub(super) fn set_browser_extension_enabled(&mut self, ctx: &egui::Context, enabled: bool) {
        self.browser_extension_enabled = enabled;
        if enabled {
            if self.browser_bridge.is_none() {
                match BrowserBridgeServer::start(ctx.clone(), self.window_hwnd) {
                    Ok(server) => {
                        self.browser_bridge = Some(server);
                        self.show_toast("Browser extension bridge enabled", ToastKind::Success);
                    }
                    Err(err) => {
                        self.browser_extension_enabled = false;
                        self.show_toast(err, ToastKind::Error);
                    }
                }
            }
        } else {
            self.browser_bridge = None;
            self.show_toast("Browser extension bridge disabled", ToastKind::Info);
        }
        self.persist_app_config();
        if let Some(session) = &mut self.session {
            session.data.settings.browser_extension_enabled = self.browser_extension_enabled;
            let _ = self.persist_session();
        }
    }

    pub(super) fn add_chrome_extension_id(&mut self, raw_id: &str) {
        let trimmed = raw_id.trim().to_ascii_lowercase();
        if !is_valid_chromium_extension_id(&trimmed) {
            self.show_toast(
                "Extension ID must be 32 lowercase letters (a–p) from chrome://extensions or edge://extensions",
                ToastKind::Error,
            );
            return;
        }
        if !self.chrome_extension_ids.contains(&trimmed) {
            self.chrome_extension_ids.push(trimmed);
            self.persist_app_config();
            if let Some(session) = &mut self.session {
                session.data.settings.chrome_extension_ids = self.chrome_extension_ids.clone();
                let _ = self.persist_session();
            }
        }
        self.chrome_ext_id_input.clear();
        if self.browser_reg_status.any_registered() {
            match register_native_messaging_hosts(&self.chrome_extension_ids) {
                Ok(status) => {
                    self.browser_reg_status = status;
                    self.show_toast(
                        "Extension ID authorized & Chrome/Edge manifest updated",
                        ToastKind::Success,
                    );
                }
                Err(err) => self.show_toast(err, ToastKind::Error),
            }
        } else {
            self.show_toast(
                "Extension ID added — click Register to install manifests",
                ToastKind::Success,
            );
        }
    }

    pub(super) fn remove_chrome_extension_id(&mut self, id: &str) {
        self.chrome_extension_ids.retain(|x| x != id);
        self.persist_app_config();
        if let Some(session) = &mut self.session {
            session.data.settings.chrome_extension_ids = self.chrome_extension_ids.clone();
            let _ = self.persist_session();
        }
        if self.browser_reg_status.any_registered() {
            if let Ok(status) = register_native_messaging_hosts(&self.chrome_extension_ids) {
                self.browser_reg_status = status;
            }
        }
    }

    pub(super) fn register_browser_extension_hosts(&mut self, ctx: &egui::Context) {
        if !self.chrome_ext_id_input.trim().is_empty() {
            let pending = self.chrome_ext_id_input.clone();
            if is_valid_chromium_extension_id(&pending.trim().to_ascii_lowercase()) {
                self.add_chrome_extension_id(&pending);
            }
        }
        match register_native_messaging_hosts(&self.chrome_extension_ids) {
            Ok(status) => {
                self.browser_reg_status = status;
                if !self.browser_extension_enabled {
                    self.set_browser_extension_enabled(ctx, true);
                }
                self.show_toast(
                    "Native Messaging registered for Chrome, Edge & Firefox",
                    ToastKind::Success,
                );
            }
            Err(err) => {
                self.show_toast(err, ToastKind::Error);
            }
        }
    }

    pub(super) fn unregister_browser_extension_hosts(&mut self) {
        match unregister_native_messaging_hosts() {
            Ok(status) => {
                self.browser_reg_status = status;
                self.show_toast("Native Messaging hosts unregistered", ToastKind::Info);
            }
            Err(err) => {
                self.show_toast(err, ToastKind::Error);
            }
        }
    }

    fn poll_browser_bridge_requests(&mut self) {
        let mut pending = Vec::new();
        if let Some(bridge) = &self.browser_bridge {
            while let Some(req) = bridge.try_recv() {
                pending.push(req);
            }
        }

        for mut incoming in pending {
            let response = self.handle_extension_request(&incoming.request);
            incoming.request.zeroize();
            let _ = incoming.reply_tx.send(response);
        }
    }

    fn handle_extension_request(&mut self, request: &ExtensionRequest) -> ExtensionResponse {
        if self.required_update_block.is_some() {
            return ExtensionResponse::err(
                "update_required",
                "A required MyPassKey update must be installed before using the app.",
            );
        }
        match request {
            ExtensionRequest::Ping => {
                let vault_name = self
                    .vault_path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("vault.mpk")
                    .to_owned();
                ExtensionResponse::ok(ResponsePayload::Pong {
                    protocol_version: PROTOCOL_VERSION,
                    app_version: env!("CARGO_PKG_VERSION").to_owned(),
                    unlocked: self.session.is_some(),
                    vault_name,
                })
            }
            ExtensionRequest::GeneratePassword => {
                let password = generate_password(&self.generator_opts);
                ExtensionResponse::ok(ResponsePayload::GeneratedPassword { password })
            }
            ExtensionRequest::CopyCredentialPassword { id, url } => {
                let Some(session) = &self.session else {
                    return ExtensionResponse::err(
                        "vault_locked",
                        "MyPassKey vault is locked. Unlock MyPassKey to copy passwords.",
                    );
                };
                let clear_seconds = session.data.settings.clipboard_clear_seconds;
                match resolve_credential_for_url(&session.data, id, url) {
                    Some(mut credential) => {
                        self.last_activity = Instant::now();
                        self.copy_to_clipboard(&credential.password, "Password", true, None);
                        credential.zeroize();
                        ExtensionResponse::ok(ResponsePayload::Copied { clear_seconds })
                    }
                    None => ExtensionResponse::err(
                        "not_found",
                        "No matching login found for this website.",
                    ),
                }
            }
            ExtensionRequest::CopySecret { secret, label } => {
                if secret.is_empty() {
                    return ExtensionResponse::err("invalid_input", "Secret is empty.");
                }
                let clear_seconds = self
                    .session
                    .as_ref()
                    .map_or(30, |s| s.data.settings.clipboard_clear_seconds);
                let safe_label = if label.trim().is_empty() {
                    "Password"
                } else {
                    label.trim()
                };
                self.copy_to_clipboard(secret, safe_label, true, None);
                ExtensionResponse::ok(ResponsePayload::Copied { clear_seconds })
            }
            ExtensionRequest::GetMatches { url } => {
                let Some(session) = &self.session else {
                    return ExtensionResponse::err(
                        "vault_locked",
                        "MyPassKey vault is locked. Unlock MyPassKey to access logins.",
                    );
                };
                match match_entries_for_url(&session.data, url) {
                    Some((host, matches)) => {
                        ExtensionResponse::ok(ResponsePayload::Matches { host, matches })
                    }
                    None => ExtensionResponse::err(
                        "unsupported_url",
                        "Autofill is only available on http:// and https:// pages.",
                    ),
                }
            }
            ExtensionRequest::GetCredential { id, url } => {
                let Some(session) = &self.session else {
                    return ExtensionResponse::err(
                        "vault_locked",
                        "MyPassKey vault is locked. Unlock MyPassKey to autofill.",
                    );
                };
                match resolve_credential_for_url(&session.data, id, url) {
                    Some(credential) => {
                        self.last_activity = Instant::now();
                        ExtensionResponse::ok(ResponsePayload::Credential { credential })
                    }
                    None => ExtensionResponse::err(
                        "not_found",
                        "No matching login found for this website.",
                    ),
                }
            }
            ExtensionRequest::CheckSaved {
                url,
                username,
                password,
            } => {
                let Some(session) = &self.session else {
                    return ExtensionResponse::err("vault_locked", "MyPassKey vault is locked.");
                };
                match check_saved_login(&session.data, url, username, password) {
                    Some((status, host, existing_id, existing_title)) => {
                        ExtensionResponse::ok(ResponsePayload::CheckSavedResult {
                            status,
                            host,
                            existing_id,
                            existing_title,
                        })
                    }
                    None => ExtensionResponse::err(
                        "invalid_input",
                        "Cannot check credentials for this page.",
                    ),
                }
            }
            ExtensionRequest::SaveLogin {
                url,
                title,
                username,
                password,
            } => {
                if self.has_blocking_crypto_task() {
                    return ExtensionResponse::err(
                        "busy",
                        "MyPassKey is busy with another vault operation. Try again shortly.",
                    );
                }
                let Some(session) = &mut self.session else {
                    return ExtensionResponse::err(
                        "vault_locked",
                        "MyPassKey vault is locked. Unlock MyPassKey to save logins.",
                    );
                };
                match upsert_browser_login(&mut session.data, url, title, username, password) {
                    Ok((outcome, id, saved_title)) => {
                        self.last_activity = Instant::now();
                        if outcome != SaveLoginOutcome::AlreadySaved {
                            self.breach_counts.remove(&id);
                            if !self.persist_session() {
                                return ExtensionResponse::err(
                                    "save_failed",
                                    "Failed to write encrypted vault to disk.",
                                );
                            }
                            let msg = match outcome {
                                SaveLoginOutcome::Created => {
                                    format!("Saved \"{saved_title}\" from browser")
                                }
                                SaveLoginOutcome::Updated => {
                                    format!("Updated \"{saved_title}\" password from browser")
                                }
                                SaveLoginOutcome::AlreadySaved => String::new(),
                            };
                            if !msg.is_empty() {
                                self.show_toast(msg, ToastKind::Success);
                            }
                        }
                        ExtensionResponse::ok(ResponsePayload::SaveResult {
                            outcome,
                            id,
                            title: saved_title,
                        })
                    }
                    Err(err) => ExtensionResponse::err("invalid_input", err),
                }
            }
        }
    }

    pub(super) fn set_minimize_to_tray_enabled(&mut self, enabled: bool) {
        self.minimize_to_tray = enabled;
        self.persist_app_config();
        if let Some(session) = &mut self.session {
            session.data.settings.minimize_to_tray = enabled;
            let _ = self.persist_session();
        }
        let msg = if enabled {
            "Minimize to system tray enabled"
        } else {
            "Minimize to system tray disabled"
        };
        self.show_toast(msg, ToastKind::Success);
    }

    pub(super) fn set_close_to_tray_enabled(&mut self, enabled: bool) {
        self.close_to_tray = enabled;
        self.persist_app_config();
        if let Some(session) = &mut self.session {
            session.data.settings.close_to_tray = enabled;
            let _ = self.persist_session();
        }
        let msg = if enabled {
            "Close button now hides MyPassKey to tray"
        } else {
            "Close button now exits MyPassKey"
        };
        self.show_toast(msg, ToastKind::Success);
    }

    pub(super) fn set_quick_search_hotkey_config(
        &mut self,
        enabled: bool,
        hotkey: QuickSearchHotkey,
    ) {
        self.quick_search_hotkey_enabled = enabled;
        self.quick_search_hotkey = hotkey;
        self.system_tray.update_hotkey(enabled, hotkey);
        self.persist_app_config();
        if let Some(session) = &mut self.session {
            session.data.settings.quick_search_hotkey_enabled = enabled;
            session.data.settings.quick_search_hotkey = hotkey;
            let _ = self.persist_session();
        }
        if enabled {
            self.show_toast(
                format!("Quick-Search hotkey set to {}", hotkey.label()),
                ToastKind::Success,
            );
        } else {
            self.show_toast("Global Quick-Search hotkey disabled", ToastKind::Info);
        }
    }

    fn record_normal_window_geometry(&mut self, ctx: &egui::Context) {
        if self.hidden_in_tray || self.quick_search_active {
            return;
        }
        let (minimized, maximized, outer_rect, inner_rect) = ctx.input(|i| {
            let vp = i.viewport();
            (
                vp.minimized == Some(true),
                vp.maximized == Some(true),
                vp.outer_rect,
                vp.inner_rect,
            )
        });
        if minimized {
            return;
        }
        self.last_normal_maximized = maximized;
        if !maximized {
            if let Some(outer) = outer_rect {
                self.last_normal_outer_pos = Some(outer.min);
            }
            if let Some(inner) = inner_rect {
                if inner.width() >= 400.0 && inner.height() >= 400.0 {
                    self.last_normal_inner_size = inner.size();
                }
            }
        }
    }

    pub(super) fn hide_to_tray(&mut self, ctx: &egui::Context, apply_minimize_lock: bool) {
        if !SystemTrayHost::is_supported_platform() {
            return;
        }
        self.record_normal_window_geometry(ctx);
        if apply_minimize_lock
            && self
                .session
                .as_ref()
                .is_some_and(|s| s.data.settings.lock_on_minimize)
        {
            if self.has_blocking_crypto_task() {
                self.deferred_os_lock = Some("Auto-locked on minimize to tray");
            } else {
                self.lock_vault_with_notice("Auto-locked on minimize to tray");
            }
        }
        self.hidden_in_tray = true;
        self.was_minimized = false;
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
    }

    pub(super) fn restore_from_tray(&mut self, ctx: &egui::Context) {
        if self.quick_search_active {
            self.expand_quick_search_to_main(ctx, None);
            return;
        }
        self.hidden_in_tray = false;
        self.was_minimized = false;
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        self.pending_foreground_focus = true;
        ctx.request_repaint();
        self.applied_capture_protection = None;
    }

    pub(super) fn open_quick_search(
        &mut self,
        ctx: &egui::Context,
        prev_foreground: Option<isize>,
    ) {
        if self.has_blocking_crypto_task() {
            self.restore_from_tray(ctx);
            return;
        }

        let prev_fg = prev_foreground.filter(|&fg| Some(fg) != self.window_hwnd);
        let was_minimized = !self.hidden_in_tray
            && (ctx.input(|i| i.viewport().minimized == Some(true))
                || self.window_hwnd.is_some_and(is_window_minimized));

        if !self.quick_search_active {
            self.record_normal_window_geometry(ctx);
            self.saved_window_state = Some(SavedWindowState {
                outer_pos: self.last_normal_outer_pos,
                inner_size: self.last_normal_inner_size,
                maximized: self.last_normal_maximized,
                was_hidden_in_tray: self.hidden_in_tray,
                was_minimized,
                previous_foreground_hwnd: prev_fg,
            });
        }

        self.splash = None;
        self.quick_search_active = true;
        self.hidden_in_tray = false;
        self.was_minimized = false;
        self.quick_search_query.clear();
        self.quick_search_highlight_idx = 0;
        self.quick_search_feedback = None;
        self.quick_search_needs_focus = true;
        self.quick_search_seen_focus = false;
        self.quick_search_opened_at = Some(Instant::now());
        self.search_dropdown_open = false;

        let overlay_origin =
            active_monitor_overlay_origin(QUICK_SEARCH_SIZE, ctx.pixels_per_point());

        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(OVERLAY_MIN_INNER_SIZE));
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(QUICK_SEARCH_SIZE));
        if let Some(pos) = overlay_origin {
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos));
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(
            egui::WindowLevel::AlwaysOnTop,
        ));
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        self.pending_foreground_focus = true;
        ctx.request_repaint();
        self.applied_capture_protection = None;
    }

    pub(super) fn toggle_quick_search(
        &mut self,
        ctx: &egui::Context,
        prev_foreground: Option<isize>,
    ) {
        if self.required_update_block.is_some() {
            self.restore_from_tray(ctx);
            return;
        }
        if self.quick_search_active {
            self.dismiss_quick_search(ctx);
        } else {
            self.open_quick_search(ctx, prev_foreground);
        }
    }

    pub(super) fn dismiss_quick_search(&mut self, ctx: &egui::Context) {
        if !self.quick_search_active {
            return;
        }
        self.quick_search_active = false;
        self.quick_search_query.clear();
        self.quick_search_highlight_idx = 0;
        self.quick_search_feedback = None;
        self.quick_search_needs_focus = false;
        self.quick_search_seen_focus = false;
        self.quick_search_opened_at = None;
        if self.session.is_none() {
            self.master_input.zeroize();
        }

        let saved = self.saved_window_state.take().unwrap_or(SavedWindowState {
            outer_pos: self.last_normal_outer_pos,
            inner_size: self.last_normal_inner_size,
            maximized: self.last_normal_maximized,
            was_hidden_in_tray: false,
            was_minimized: false,
            previous_foreground_hwnd: None,
        });

        if saved.was_hidden_in_tray && SystemTrayHost::is_supported_platform() {
            // Hide first so normal chrome & dimensions restore quietly without any visual flash.
            self.hidden_in_tray = true;
            self.was_minimized = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        }

        ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(
            egui::WindowLevel::Normal,
        ));
        ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(NORMAL_MIN_INNER_SIZE));
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(saved.inner_size));
        if let Some(pos) = saved.outer_pos {
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos));
        }
        if saved.maximized {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
        }

        if !saved.was_hidden_in_tray && saved.was_minimized {
            self.was_minimized = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }

        if let Some(prev_fg) = saved.previous_foreground_hwnd {
            restore_foreground_window(prev_fg);
        }
        self.applied_capture_protection = None;
    }

    pub(super) fn expand_quick_search_to_main(
        &mut self,
        ctx: &egui::Context,
        open_entry_id: Option<String>,
    ) {
        self.quick_search_active = false;
        self.quick_search_query.clear();
        self.quick_search_highlight_idx = 0;
        self.quick_search_feedback = None;
        self.quick_search_needs_focus = false;
        self.quick_search_seen_focus = false;
        self.quick_search_opened_at = None;
        self.hidden_in_tray = false;
        self.was_minimized = false;

        let saved = self.saved_window_state.take().unwrap_or(SavedWindowState {
            outer_pos: self.last_normal_outer_pos,
            inner_size: self.last_normal_inner_size,
            maximized: self.last_normal_maximized,
            was_hidden_in_tray: false,
            was_minimized: false,
            previous_foreground_hwnd: None,
        });

        ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(
            egui::WindowLevel::Normal,
        ));
        ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(NORMAL_MIN_INNER_SIZE));
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(saved.inner_size));
        if let Some(pos) = saved.outer_pos {
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos));
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        if saved.maximized {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        self.pending_foreground_focus = true;
        ctx.request_repaint();
        self.applied_capture_protection = None;

        if let Some(id) = open_entry_id {
            self.reveal_entry_from_search(id);
        }
    }

    fn handle_tray_and_window_lifecycle(&mut self, ctx: &egui::Context) {
        // Handle close (`×`) button interception when close-to-tray or Quick-Search is active.
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_app_exit {
            if self.quick_search_active {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.dismiss_quick_search(ctx);
            } else if self.close_to_tray
                && self.required_update_block.is_none()
                && SystemTrayHost::is_supported_platform()
                && !self.has_blocking_crypto_task()
            {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.hide_to_tray(ctx, true);
            }
        }

        while let Some(event) = self.system_tray.try_recv() {
            match event {
                TrayEvent::ShowMainWindow => {
                    self.restore_from_tray(ctx);
                }
                TrayEvent::HideToTray => {
                    if self.quick_search_active {
                        self.dismiss_quick_search(ctx);
                    } else if !self.hidden_in_tray {
                        self.hide_to_tray(ctx, true);
                    }
                }
                TrayEvent::SummonQuickSearch { prev_foreground } => {
                    self.toggle_quick_search(ctx, prev_foreground);
                }
                TrayEvent::LockVault => {
                    if self.session.is_some() {
                        if self.has_blocking_crypto_task() {
                            self.deferred_os_lock = Some("Locked from system tray");
                        } else {
                            self.lock_vault_with_notice("Locked from system tray");
                        }
                    }
                }
                TrayEvent::ClearClipboard => {
                    self.clear_clipboard(true);
                }
                TrayEvent::Quit => {
                    if self.has_blocking_crypto_task() {
                        self.restore_from_tray(ctx);
                        self.show_toast(
                            "Please wait for the active vault operation to finish before quitting",
                            ToastKind::Info,
                        );
                    } else {
                        self.allow_app_exit = true;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        if self.hidden_in_tray {
                            if let Some(hwnd) = self.window_hwnd {
                                wake_hidden_window(hwnd);
                            }
                        }
                        ctx.request_repaint();
                    }
                }
            }
        }
    }

    fn sync_tray_runtime_state(&self) {
        let needs_background_tick = self.allow_app_exit
            || self.session.is_some()
            || self.clipboard_auto_clear.is_some()
            || self.pending_auth.is_some()
            || self.pending_rekey.is_some()
            || self.pending_export.is_some()
            || self.pending_import.is_some()
            || self.pending_breach.is_some()
            || self.pending_hello_unlock.is_some()
            || self.pending_hello_enroll.is_some()
            || self.pending_update_check.is_some();

        self.system_tray.update_state(TrayRuntimeState {
            is_unlocked: self.session.is_some(),
            hidden_in_tray: self.hidden_in_tray,
            quick_search_active: self.quick_search_active,
            has_clipboard_secret: self.copied_secret_to_clipboard
                || self.clipboard_auto_clear.is_some(),
            needs_background_tick,
        });
    }

    pub(super) fn set_screen_capture_protection_enabled(&mut self, enabled: bool, notify: bool) {
        self.screen_capture_protection = enabled;
        self.applied_capture_protection = None;
        if let Some(hwnd) = self.window_hwnd {
            self.capture_protection_status = set_screen_capture_protection(hwnd, enabled);
            self.applied_capture_protection = Some(enabled);
        } else if !CaptureProtectionStatus::is_supported_platform() {
            self.capture_protection_status = CaptureProtectionStatus::Unsupported;
        }
        self.persist_app_config();
        if let Some(session) = &mut self.session {
            session.data.settings.screen_capture_protection = enabled;
            let _ = self.persist_session();
        }
        if notify {
            match self.capture_protection_status {
                CaptureProtectionStatus::ExcludedFromCapture => {
                    self.show_toast("Screen-capture protection enabled", ToastKind::Success);
                }
                CaptureProtectionStatus::BlackedOutMonitorOnly => {
                    self.show_toast(
                        "Screen-capture protection enabled (blackout mode)",
                        ToastKind::Success,
                    );
                }
                CaptureProtectionStatus::Disabled => {
                    self.show_toast("Screen-capture protection disabled", ToastKind::Info);
                }
                CaptureProtectionStatus::Unsupported => {
                    self.show_toast("Screen-capture protection is Windows-only", ToastKind::Info);
                }
                CaptureProtectionStatus::Failed(code) => {
                    self.show_toast(
                        format!("Screen-capture protection failed (OS error {code})"),
                        ToastKind::Error,
                    );
                }
            }
        }
    }

    pub(super) fn lock_vault_with_notice(&mut self, reason: &str) {
        self.lock_vault(Some(reason));
        self.auto_lock_notice = Some(reason.to_owned());
    }

    fn check_os_security_events(&mut self, ctx: &egui::Context) {
        let mut triggered_reason: Option<&'static str> = None;

        while let Some(event) = self.os_monitor.try_recv() {
            if self
                .session
                .as_ref()
                .is_some_and(|s| s.data.settings.lock_on_os_lock_or_sleep)
                && triggered_reason.is_none()
            {
                triggered_reason = Some(event.lock_reason());
            }
        }

        let is_minimized = !self.hidden_in_tray
            && !self.quick_search_active
            && (ctx.input(|i| i.viewport().minimized == Some(true))
                || self.window_hwnd.is_some_and(is_window_minimized));
        let just_minimized = is_minimized && !self.was_minimized;
        if just_minimized
            && self
                .session
                .as_ref()
                .is_some_and(|s| s.data.settings.lock_on_minimize)
            && triggered_reason.is_none()
        {
            triggered_reason = Some(
                if self.minimize_to_tray && SystemTrayHost::is_supported_platform() {
                    "Auto-locked on minimize to tray"
                } else {
                    "Auto-locked on minimize"
                },
            );
        }
        self.was_minimized = is_minimized;

        if let Some(reason) = triggered_reason {
            if self.has_blocking_crypto_task() {
                self.deferred_os_lock = Some(reason);
            } else {
                self.lock_vault_with_notice(reason);
            }
        } else if let Some(reason) = self.deferred_os_lock {
            if !self.has_blocking_crypto_task() {
                self.deferred_os_lock = None;
                if self.session.is_some() {
                    self.lock_vault_with_notice(reason);
                }
            }
        }

        if just_minimized && self.minimize_to_tray && SystemTrayHost::is_supported_platform() {
            self.hide_to_tray(ctx, false);
        }

        // Keep a lightweight 1s safety check active when visible and either lock-on-minimize
        // or minimize-to-tray is enabled (e.g. Win+D / Win+M minimize).
        if !self.hidden_in_tray
            && !self.quick_search_active
            && (self.minimize_to_tray
                || self
                    .session
                    .as_ref()
                    .is_some_and(|s| s.data.settings.lock_on_minimize))
        {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
    }

    pub(super) fn lock_vault(&mut self, reason: Option<&str>) {
        self.close_editor();
        self.close_export_modal();
        self.close_import_modal();
        self.viewing_entry_id = None;
        self.change_pw_form.clear_secure();
        self.master_input.zeroize();
        self.confirm_input.zeroize();
        self.generated_preview.zeroize();
        self.search_query.clear();
        self.search_dropdown_open = false;
        self.search_highlight_idx = 0;
        self.search_bar_rect = None;
        self.quick_search_query.clear();
        self.quick_search_highlight_idx = 0;
        self.quick_search_feedback = None;
        if self.quick_search_active {
            self.quick_search_needs_focus = true;
        }
        self.kind_filter = None;
        self.selected_entry_id = None;
        self.selected_ids.clear();
        self.selection_anchor_id = None;
        self.reset_detail_view_state();
        self.pending_delete = None;
        self.confirm_empty_bin = false;
        self.show_settings_modal = false;
        self.show_generator_modal = false;
        self.adding_category = false;
        self.drawer_open = false;
        self.new_category_name.clear();
        self.auth_error = None;
        self.auto_lock_notice = None;
        self.deferred_os_lock = None;
        self.needs_master_focus = true;
        self.pending_breach = None;
        self.pending_hello_enroll = None;
        self.breach_counts.clear();
        self.breach_checked_once = false;

        self.session = None;
        self.health = VaultHealth::default();
        self.health_fingerprint = None;
        self.vault_exists = self.vault_path.exists();
        self.hello_enrolled = has_hello_credential(&self.vault_path);

        self.clear_clipboard_if_matches_secret();
        self.copied_secret_to_clipboard = false;
        self.clipboard_auto_clear = None;

        if let Some(msg) = reason {
            self.show_toast(msg, ToastKind::Info);
        }
    }

    pub(super) fn attempt_create_vault(&mut self) {
        if self.pending_auth.is_some() {
            return;
        }
        if self.master_input.chars().count() < 8 {
            self.auth_error =
                Some("Use at least 8 characters for your master password.".to_owned());
            return;
        }
        if self.master_input != self.confirm_input {
            self.auth_error = Some("Passwords do not match.".to_owned());
            return;
        }

        self.auth_error = None;
        self.auto_lock_notice = None;
        self.persist_app_config();
        let path = self.vault_path.clone();
        let password = self.master_input.clone();
        let chosen_theme = self.theme_mode;
        let chosen_capture_protection = self.screen_capture_protection;
        let chosen_min_to_tray = self.minimize_to_tray;
        let chosen_close_to_tray = self.close_to_tray;
        let chosen_hk_enabled = self.quick_search_hotkey_enabled;
        let chosen_hk = self.quick_search_hotkey;
        let chosen_ext_enabled = self.browser_extension_enabled;
        let chosen_ext_ids = self.chrome_extension_ids.clone();
        let chosen_auto_updates = self.auto_check_updates;
        let (tx, rx) = mpsc::channel();

        std::thread::spawn(move || {
            let mut pw = password;
            let res = create_new_vault(&path, &pw).map(|mut session| {
                session.data.settings.theme = chosen_theme;
                session.data.settings.screen_capture_protection = chosen_capture_protection;
                session.data.settings.minimize_to_tray = chosen_min_to_tray;
                session.data.settings.close_to_tray = chosen_close_to_tray;
                session.data.settings.quick_search_hotkey_enabled = chosen_hk_enabled;
                session.data.settings.quick_search_hotkey = chosen_hk;
                session.data.settings.browser_extension_enabled = chosen_ext_enabled;
                session.data.settings.chrome_extension_ids = chosen_ext_ids;
                session.data.settings.auto_check_updates = chosen_auto_updates;
                let _ = save_session(&path, &session);
                session
            });
            pw.zeroize();
            let _ = tx.send(res);
        });

        self.pending_auth = Some(PendingAuthTask {
            kind: AuthTaskKind::Create,
            rx,
        });
    }

    pub(super) fn refresh_hello_availability(&mut self) {
        if self.pending_hello_check.is_none() && cfg!(windows) {
            self.pending_hello_check = Some(spawn_hello_availability_check());
        }
    }

    pub(super) fn start_enable_windows_hello(&mut self) {
        if self.pending_hello_enroll.is_some() || self.has_blocking_crypto_task() {
            return;
        }
        let Some(session) = &self.session else {
            return;
        };
        let vault_path = self.vault_path.clone();
        let key = session.key.clone();
        let salt = session.salt;
        let hwnd = self.window_hwnd;
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let res = enroll_with_hello(&vault_path, &key, &salt, hwnd);
            let _ = tx.send(res);
        });
        self.pending_hello_enroll = Some(PendingHelloEnroll { rx });
    }

    pub(super) fn disable_windows_hello(&mut self) {
        clear_hello_credential(&self.vault_path);
        self.hello_enrolled = false;
        self.show_toast("Windows Hello Quick Unlock disabled", ToastKind::Info);
    }

    pub(super) fn attempt_windows_hello_unlock(&mut self) {
        if self.pending_auth.is_some() || self.pending_hello_unlock.is_some() {
            return;
        }
        if let Some(until) = self.unlock_cooldown_until {
            if Instant::now() < until {
                let secs = until.saturating_duration_since(Instant::now()).as_secs() + 1;
                self.auth_error = Some(format!(
                    "Too many failed attempts. Please wait {secs}s before retrying."
                ));
                return;
            }
            self.unlock_cooldown_until = None;
        }
        self.auth_error = None;
        self.auto_lock_notice = None;
        let vault_path = self.vault_path.clone();
        let hwnd = self.window_hwnd;
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let res = unlock_with_hello(&vault_path, hwnd);
            let _ = tx.send(res);
        });
        self.pending_hello_unlock = Some(PendingHelloUnlock { rx });
    }

    fn complete_unlock_session(&mut self, mut session: UnlockedSession, default_toast: &str) {
        let purged = session.data.purge_expired_trash();
        if purged > 0 {
            let _ = save_session(&self.vault_path, &session);
        }
        self.theme_mode = session.data.settings.theme;
        self.screen_capture_protection = session.data.settings.screen_capture_protection;
        self.minimize_to_tray = session.data.settings.minimize_to_tray;
        self.close_to_tray = session.data.settings.close_to_tray;
        self.quick_search_hotkey_enabled = session.data.settings.quick_search_hotkey_enabled;
        self.quick_search_hotkey = session.data.settings.quick_search_hotkey;
        self.auto_check_updates = session.data.settings.auto_check_updates;
        if !session.data.settings.chrome_extension_ids.is_empty() {
            self.chrome_extension_ids =
                normalize_chromium_extension_ids(&session.data.settings.chrome_extension_ids);
        }
        self.system_tray
            .update_hotkey(self.quick_search_hotkey_enabled, self.quick_search_hotkey);
        self.applied_capture_protection = None;
        if let BrowserChoice::Custom(ref p) = session.data.settings.preferred_browser {
            if self.trusted_custom_browser_path.as_deref() == Some(p.as_str()) {
                self.custom_browser_input.clone_from(p);
            }
        }
        self.session = Some(session);
        self.vault_exists = true;
        self.hello_enrolled = has_hello_credential(&self.vault_path);
        self.failed_unlock_attempts = 0;
        self.unlock_cooldown_until = None;
        self.auto_lock_notice = None;
        self.deferred_os_lock = None;
        self.persist_app_config();
        self.master_input.zeroize();
        self.confirm_input.zeroize();
        self.auth_error = None;
        self.last_activity = Instant::now();
        if self.quick_search_active {
            self.quick_search_needs_focus = true;
        }

        if let Some(first) = self.filtered_entries().first() {
            self.selected_entry_id = Some(first.id.clone());
        }

        let msg = if purged > 0 {
            format!("{default_toast} ({purged} expired trash item(s) purged)")
        } else {
            default_toast.to_owned()
        };
        self.show_toast(msg, ToastKind::Success);
    }

    pub(super) fn attempt_unlock_vault(&mut self) {
        if self.pending_auth.is_some() || self.pending_hello_unlock.is_some() {
            return;
        }
        if let Some(until) = self.unlock_cooldown_until {
            if Instant::now() < until {
                let secs = until.saturating_duration_since(Instant::now()).as_secs() + 1;
                self.auth_error = Some(format!(
                    "Too many failed attempts. Please wait {secs}s before retrying."
                ));
                return;
            }
            self.unlock_cooldown_until = None;
        }
        if self.master_input.is_empty() {
            self.auth_error = Some("Enter your master password to continue.".to_owned());
            return;
        }

        self.auth_error = None;
        self.auto_lock_notice = None;
        let path = self.vault_path.clone();
        let password = self.master_input.clone();
        let (tx, rx) = mpsc::channel();

        std::thread::spawn(move || {
            let mut pw = password;
            let res = unlock_vault(&path, &pw);
            pw.zeroize();
            let _ = tx.send(res);
        });

        self.pending_auth = Some(PendingAuthTask {
            kind: AuthTaskKind::Unlock,
            rx,
        });
    }

    fn poll_background_tasks(&mut self, ctx: &egui::Context) {
        if let Some(task) = &self.pending_update_check {
            ctx.request_repaint_after(Duration::from_millis(80));
            if let Ok(result) = task.rx.try_recv() {
                let manual = task.manual;
                self.pending_update_check = None;
                match result {
                    Ok(UpdateCheckOutcome::UpToDate) => {
                        let had_floor = self.required_update_floor.is_some();
                        self.required_update_floor = None;
                        self.required_update_block = None;
                        if had_floor {
                            self.persist_app_config();
                        }
                        self.update_status_summary = Some(format!(
                            "Up to date (v{} · build {})",
                            env!("CARGO_PKG_VERSION"),
                            APP_BUILD_NUMBER
                        ));
                        if manual {
                            self.show_toast("MyPassKey is up to date", ToastKind::Success);
                        }
                    }
                    Ok(UpdateCheckOutcome::UpdateAvailable(info)) => {
                        let info = *info;
                        if info.urgency == UpdateUrgency::Required {
                            self.required_update_floor = Some(info.to_required_floor());
                            self.persist_app_config();
                            self.available_update_modal = None;
                            if self.session.is_some() {
                                if self.has_blocking_crypto_task() {
                                    self.deferred_os_lock =
                                        Some("Auto-locked for required security update");
                                } else {
                                    self.lock_vault(None);
                                }
                            }
                            if self.quick_search_active {
                                self.expand_quick_search_to_main(ctx, None);
                            } else if self.hidden_in_tray {
                                self.restore_from_tray(ctx);
                            }
                            self.update_status_summary =
                                Some(format!("Required update: v{}", info.latest_version));
                            self.required_update_block = Some(info);
                        } else {
                            self.update_status_summary = Some(format!(
                                "Update available: v{} (build {})",
                                info.latest_version, info.latest_build
                            ));
                            let skipped = self.skipped_update_version.as_deref()
                                == Some(info.latest_version.as_str());
                            if manual || !skipped {
                                self.available_update_modal = Some(info);
                            }
                        }
                    }
                    Err(err) => {
                        self.update_status_summary =
                            Some("Could not check for updates (offline)".to_owned());
                        if manual {
                            self.show_toast(err.to_string(), ToastKind::Error);
                        }
                    }
                }
            }
        }

        if let Some(task) = &self.pending_hello_check {
            ctx.request_repaint_after(Duration::from_millis(50));
            if let Ok(avail) = task.rx.try_recv() {
                self.pending_hello_check = None;
                self.hello_availability = avail;
            }
        }

        if let Some(task) = &self.pending_hello_enroll {
            ctx.request_repaint_after(Duration::from_millis(50));
            if let Ok(result) = task.rx.try_recv() {
                self.pending_hello_enroll = None;
                match result {
                    Ok(()) => {
                        self.hello_enrolled = has_hello_credential(&self.vault_path);
                        self.show_toast("Windows Hello Quick Unlock enabled", ToastKind::Success);
                    }
                    Err(HelloError::Canceled) => {
                        self.show_toast("Windows Hello setup canceled", ToastKind::Info);
                    }
                    Err(err) => {
                        self.show_toast(err.to_string(), ToastKind::Error);
                    }
                }
            }
        }

        if let Some(task) = &self.pending_hello_unlock {
            ctx.request_repaint_after(Duration::from_millis(50));
            if let Ok(result) = task.rx.try_recv() {
                self.pending_hello_unlock = None;
                match result {
                    Ok(session) => {
                        self.complete_unlock_session(session, "Unlocked with Windows Hello");
                    }
                    Err(HelloError::Canceled) => {
                        self.show_toast("Windows Hello canceled", ToastKind::Info);
                        self.needs_master_focus = true;
                    }
                    Err(err @ (HelloError::StaleCredential | HelloError::CredentialNotFound)) => {
                        self.hello_enrolled = has_hello_credential(&self.vault_path);
                        self.auth_error = Some(err.to_string());
                        self.needs_master_focus = true;
                    }
                    Err(err) => {
                        self.auth_error = Some(err.to_string());
                        self.needs_master_focus = true;
                    }
                }
            }
        }

        if let Some(task) = &self.pending_auth {
            ctx.request_repaint_after(Duration::from_millis(32));
            if let Ok(result) = task.rx.try_recv() {
                let kind = task.kind;
                self.pending_auth = None;
                match result {
                    Ok(session) => {
                        let label = match kind {
                            AuthTaskKind::Create => "Vault created",
                            AuthTaskKind::Unlock => "Vault unlocked",
                        };
                        self.complete_unlock_session(session, label);
                    }
                    Err(err) => {
                        if matches!(kind, AuthTaskKind::Unlock) {
                            self.failed_unlock_attempts =
                                self.failed_unlock_attempts.saturating_add(1);
                            if self.failed_unlock_attempts >= 3 {
                                let exponent = (self.failed_unlock_attempts - 3).min(4);
                                let wait_secs = (2u64 << exponent).min(30);
                                self.unlock_cooldown_until =
                                    Some(Instant::now() + Duration::from_secs(wait_secs));
                                self.auth_error = Some(format!(
                                    "{err} Too many attempts — retry in {wait_secs}s."
                                ));
                            } else {
                                self.auth_error = Some(err.to_string());
                            }
                        } else {
                            self.auth_error = Some(err.to_string());
                        }
                        self.needs_master_focus = true;
                    }
                }
            }
        }

        if let Some(task) = &self.pending_rekey {
            ctx.request_repaint_after(Duration::from_millis(32));
            if let Ok(result) = task.rx.try_recv() {
                self.pending_rekey = None;
                match result {
                    Ok(updated_session) => {
                        if self.hello_enrolled
                            && refresh_hello_credential(
                                &self.vault_path,
                                &updated_session.key,
                                &updated_session.salt,
                            )
                            .is_err()
                        {
                            clear_hello_credential(&self.vault_path);
                            self.hello_enrolled = false;
                        }
                        self.session = Some(updated_session);
                        self.change_pw_form.clear_secure();
                        self.show_toast("Master password updated", ToastKind::Success);
                    }
                    Err(err) => {
                        self.change_pw_form.error = Some(err.to_string());
                    }
                }
            }
        }

        if let Some(task) = &self.pending_export {
            ctx.request_repaint_after(Duration::from_millis(32));
            if let Ok(result) = task.rx.try_recv() {
                self.pending_export = None;
                match result {
                    Ok(()) => {
                        self.close_export_modal();
                        self.show_toast("Encrypted backup exported", ToastKind::Success);
                    }
                    Err(err) => {
                        if let Some(ref mut modal) = self.export_modal {
                            modal.error = Some(err.to_string());
                            modal.needs_focus = true;
                        }
                    }
                }
            }
        }

        if let Some(task) = &mut self.pending_breach {
            ctx.request_repaint_after(Duration::from_millis(40));
            let mut finished: Option<Result<HashMap<String, u64>, BreachError>> = None;
            while let Ok(msg) = task.rx.try_recv() {
                match msg {
                    BreachWorkerMsg::Progress(done, total) => {
                        task.done_prefixes = done;
                        task.total_prefixes = total;
                    }
                    BreachWorkerMsg::Done(res) => {
                        finished = Some(res);
                        break;
                    }
                }
            }
            if let Some(res) = finished {
                self.pending_breach = None;
                match res {
                    Ok(map) => {
                        let found = map.len();
                        self.breach_counts = map;
                        self.breach_checked_once = true;
                        if found == 0 {
                            self.show_toast(
                                "Breach check complete — no compromised passwords found",
                                ToastKind::Success,
                            );
                        } else {
                            self.show_toast(
                                format!("Breach check found {found} compromised password(s)"),
                                ToastKind::Error,
                            );
                        }
                    }
                    Err(err) => {
                        self.show_toast(err.to_string(), ToastKind::Error);
                    }
                }
            }
        }

        if let Some(task) = &self.pending_import {
            ctx.request_repaint_after(Duration::from_millis(32));
            if let Ok(result) = task.rx.try_recv() {
                let mode = task.mode;
                self.pending_import = None;
                match result {
                    Ok(imported_data) => {
                        if let Some(session) = &mut self.session {
                            let summary =
                                apply_imported_vault(&mut session.data, &imported_data, mode);
                            if self.persist_session() {
                                self.close_import_modal();
                                self.selected_entry_id = None;
                                self.filter = CategoryFilter::All;
                                let msg = match mode {
                                    ImportMode::Replace => format!(
                                        "Vault restored ({} record(s))",
                                        summary.imported_entries
                                    ),
                                    ImportMode::Merge => {
                                        if summary.skipped_duplicates > 0 {
                                            format!(
                                                "Imported {} record(s) ({} duplicate(s) skipped)",
                                                summary.imported_entries,
                                                summary.skipped_duplicates
                                            )
                                        } else {
                                            format!(
                                                "Imported {} record(s)",
                                                summary.imported_entries
                                            )
                                        }
                                    }
                                };
                                self.show_toast(msg, ToastKind::Success);
                            }
                        }
                    }
                    Err(err) => {
                        if let Some(ref mut modal) = self.import_modal {
                            modal.error = Some(err.to_string());
                            modal.needs_focus = true;
                        }
                    }
                }
            }
        }
    }

    /// Opt-in manual HIBP k-Anonymity breach check (hashes passwords locally on the UI thread
    /// and sends only 5-char SHA-1 prefixes from a background worker).
    pub(super) fn start_breach_check(&mut self) {
        if self.pending_breach.is_some() {
            return;
        }
        let Some(session) = &self.session else {
            return;
        };
        let queries: Vec<PasswordHashQuery> = session
            .data
            .entries
            .iter()
            .filter(|e| {
                !e.is_deleted() && e.item_kind.checks_password_health() && !e.password.is_empty()
            })
            .map(|e| PasswordHashQuery::from_password(e.id.clone(), &e.password))
            .collect();

        if queries.is_empty() {
            self.breach_counts.clear();
            self.breach_checked_once = true;
            self.show_toast("No passwords to check", ToastKind::Info);
            return;
        }

        let (tx, rx) = mpsc::channel();
        let tx_done = tx.clone();
        std::thread::spawn(move || {
            let mut local_queries = queries;
            let result = check_hashes_against_hibp(&local_queries, |done, total| {
                let _ = tx.send(BreachWorkerMsg::Progress(done, total));
            });
            for q in &mut local_queries {
                q.prefix.zeroize();
                q.suffix.zeroize();
            }
            let _ = tx_done.send(BreachWorkerMsg::Done(result));
        });

        self.pending_breach = Some(PendingBreachTask {
            rx,
            done_prefixes: 0,
            total_prefixes: 0,
        });
    }

    fn handle_global_shortcuts(&mut self, ctx: &egui::Context, filtered_ids: &[String]) {
        if self.session.is_none() {
            return;
        }

        let (ctrl_k, ctrl_n, ctrl_l, ctrl_s, ctrl_a, del_key, esc, enter, key_up, key_down) = ctx
            .input(|i| {
                let cmd = i.modifiers.command;
                (
                    cmd && (i.key_pressed(Key::K) || i.key_pressed(Key::F)),
                    cmd && i.key_pressed(Key::N),
                    cmd && i.key_pressed(Key::L),
                    cmd && i.key_pressed(Key::S),
                    cmd && i.key_pressed(Key::A),
                    i.key_pressed(Key::Delete) && i.modifiers == Modifiers::NONE,
                    i.key_pressed(Key::Escape),
                    i.key_pressed(Key::Enter) && i.modifiers == Modifiers::NONE,
                    i.key_pressed(Key::ArrowUp) && i.modifiers == Modifiers::NONE,
                    i.key_pressed(Key::ArrowDown) && i.modifiers == Modifiers::NONE,
                )
            });

        let any_modal = self.editor_form.is_some()
            || self.viewing_entry_id.is_some()
            || self.export_modal.is_some()
            || self.import_modal.is_some()
            || self.pending_delete.is_some()
            || self.available_update_modal.is_some()
            || self.show_settings_modal
            || self.show_generator_modal;

        if ctrl_k && !any_modal {
            self.focus_search_requested = true;
            if !self.search_query.trim().is_empty() {
                self.search_dropdown_open = true;
            }
        }
        if ctrl_n && !any_modal {
            self.search_dropdown_open = false;
            self.start_new_entry();
        }
        if ctrl_l
            && self.pending_rekey.is_none()
            && self.pending_export.is_none()
            && self.pending_import.is_none()
        {
            self.lock_vault(Some("Vault locked"));
            return;
        }
        if ctrl_s && self.editor_form.is_some() {
            self.commit_entry_form();
        }
        if ctrl_a
            && !any_modal
            && !self.search_dropdown_open
            && !ctx.wants_keyboard_input()
            && !filtered_ids.is_empty()
        {
            self.selected_ids = filtered_ids.iter().cloned().collect();
            self.selection_anchor_id = filtered_ids.first().cloned();
        }
        if del_key
            && !any_modal
            && !self.search_dropdown_open
            && !ctx.wants_keyboard_input()
            && !self.selected_ids.is_empty()
        {
            let ids: Vec<String> = filtered_ids
                .iter()
                .filter(|id| self.selected_ids.contains(*id))
                .cloned()
                .collect();
            if self.filter == CategoryFilter::RecycleBin {
                self.request_bulk_delete_records_forever(ids);
            } else {
                self.request_bulk_trash_records(ids);
            }
        }
        if esc {
            if self.pending_delete.is_some() {
                self.pending_delete = None;
            } else if self.available_update_modal.is_some() {
                self.available_update_modal = None;
            } else if self.editor_form.is_some() {
                self.close_editor();
            } else if self.export_modal.is_some() && self.pending_export.is_none() {
                self.close_export_modal();
            } else if self.import_modal.is_some() && self.pending_import.is_none() {
                self.close_import_modal();
            } else if self.viewing_entry_id.is_some() {
                self.viewing_entry_id = None;
                self.reset_detail_view_state();
            } else if self.show_generator_modal {
                self.show_generator_modal = false;
            } else if self.show_settings_modal {
                self.show_settings_modal = false;
                self.change_pw_form.clear_secure();
            } else if self.drawer_open {
                self.drawer_open = false;
            } else if !self.selected_ids.is_empty() {
                self.clear_bulk_selection();
            } else if self.search_dropdown_open || !self.search_query.is_empty() {
                self.search_dropdown_open = false;
                self.search_query.clear();
                self.search_highlight_idx = 0;
            }
        }

        if enter && !ctx.wants_keyboard_input() && !any_modal && !self.search_dropdown_open {
            if let Some(id) = self.selected_entry_id.clone() {
                self.open_view_entry(id);
            }
        }

        if (key_up || key_down)
            && !ctx.wants_keyboard_input()
            && !filtered_ids.is_empty()
            && !any_modal
            && !self.search_dropdown_open
        {
            let current_idx = self
                .selected_entry_id
                .as_ref()
                .and_then(|id| filtered_ids.iter().position(|x| x == id));
            let next_idx = match current_idx {
                Some(idx) if key_down => (idx + 1).min(filtered_ids.len() - 1),
                Some(idx) if key_up => idx.saturating_sub(1),
                None => 0,
                Some(idx) => idx,
            };
            if let Some(target_id) = filtered_ids.get(next_idx) {
                if self.selected_entry_id.as_deref() != Some(target_id.as_str()) {
                    self.reset_detail_view_state();
                }
                self.selected_entry_id = Some(target_id.clone());
                self.scroll_selected_into_view = true;
            }
        }
    }

    fn track_inactivity(&mut self, ctx: &egui::Context) {
        let Some(session) = &self.session else {
            return;
        };
        let timeout_mins = session.data.settings.auto_lock_minutes;
        if timeout_mins == 0 {
            return;
        }

        let user_active = ctx.input(|i| {
            !i.events.is_empty()
                || i.pointer.any_down()
                || i.pointer.delta().length_sq() > 0.0
                || i.raw_scroll_delta.length_sq() > 0.0
        });

        if user_active {
            self.last_activity = Instant::now();
        }

        let timeout = Duration::from_secs(u64::from(timeout_mins) * 60);
        if self.last_activity.elapsed() >= timeout && !self.has_blocking_crypto_task() {
            self.lock_vault_with_notice("Auto-locked after inactivity");
        } else {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
    }

    pub(super) fn remaining_auto_lock_short(&self) -> String {
        let Some(session) = &self.session else {
            return String::new();
        };
        let mins = session.data.settings.auto_lock_minutes;
        if mins == 0 {
            return "Off".to_owned();
        }
        let total = Duration::from_secs(u64::from(mins) * 60);
        let remaining = total.saturating_sub(self.last_activity.elapsed());
        let secs = remaining.as_secs();
        format!("{:02}:{:02}", secs / 60, secs % 60)
    }

    fn filtered_entries(&self) -> Vec<PasswordEntry> {
        let Some(session) = &self.session else {
            return Vec::new();
        };
        let mut list: Vec<PasswordEntry> = session
            .data
            .entries
            .iter()
            .filter(|e| {
                let matches_scope = match &self.filter {
                    CategoryFilter::RecycleBin => e.is_deleted(),
                    CategoryFilter::All => !e.is_deleted(),
                    CategoryFilter::Favorites => !e.is_deleted() && e.favorite,
                    CategoryFilter::Category(cat) => {
                        !e.is_deleted() && e.category.eq_ignore_ascii_case(cat)
                    }
                    CategoryFilter::Tag(tag) => !e.is_deleted() && e.has_tag(tag),
                    CategoryFilter::Weak => !e.is_deleted() && self.health.is_weak(&e.id),
                    CategoryFilter::Reused => !e.is_deleted() && self.health.reuse_count(&e.id) > 0,
                    CategoryFilter::Stale => !e.is_deleted() && self.health.is_stale(&e.id),
                    CategoryFilter::Breached => !e.is_deleted() && self.health.is_breached(&e.id),
                    CategoryFilter::Duplicates => {
                        !e.is_deleted() && self.health.duplicate_count(&e.id) > 0
                    }
                };
                let matches_kind = self.kind_filter.map_or(true, |kind| e.item_kind == kind);
                matches_scope && matches_kind
            })
            .cloned()
            .collect();

        let asc = self.sort_asc;
        let col = self.sort_col;
        let in_bin = self.filter == CategoryFilter::RecycleBin;
        list.sort_by(|a, b| {
            let ord = match col {
                SortColumn::Title => a.title.to_lowercase().cmp(&b.title.to_lowercase()),
                SortColumn::Username => a.username.to_lowercase().cmp(&b.username.to_lowercase()),
                SortColumn::Password => {
                    let sa = evaluate_strength(&a.password).entropy_bits;
                    let sb = evaluate_strength(&b.password).entropy_bits;
                    sa.total_cmp(&sb)
                }
                SortColumn::Url => a.url.to_lowercase().cmp(&b.url.to_lowercase()),
                SortColumn::Notes if in_bin => a.deleted_at.cmp(&b.deleted_at),
                SortColumn::Notes => a.notes.to_lowercase().cmp(&b.notes.to_lowercase()),
            };
            if asc {
                ord
            } else {
                ord.reverse()
            }
        });
        list
    }

    pub(super) fn global_search_results(&self) -> Vec<PasswordEntry> {
        self.search_entries_for_query(&self.search_query)
    }

    pub(super) fn quick_search_default_entries(&self) -> Vec<PasswordEntry> {
        let Some(session) = &self.session else {
            return Vec::new();
        };
        let mut entries: Vec<PasswordEntry> = session
            .data
            .entries
            .iter()
            .filter(|e| !e.is_deleted())
            .cloned()
            .collect();
        entries.sort_by(|a, b| {
            b.favorite
                .cmp(&a.favorite)
                .then_with(|| b.updated_at.cmp(&a.updated_at))
                .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
        });
        entries.truncate(15);
        entries
    }

    pub(super) fn search_entries_for_query(&self, raw_query: &str) -> Vec<PasswordEntry> {
        let Some(session) = &self.session else {
            return Vec::new();
        };
        let query = raw_query.trim().to_lowercase();
        if query.is_empty() {
            return Vec::new();
        }

        let mut scored: Vec<(u8, PasswordEntry)> = session
            .data
            .entries
            .iter()
            .filter(|e| !e.is_deleted())
            .filter_map(|e| {
                let title_l = e.title.to_lowercase();
                let user_l = e.username.to_lowercase();
                let url_l = e.url.to_lowercase();
                let cat_l = e.category.to_lowercase();
                let notes_l = e.notes.to_lowercase();
                let kind_l = e.item_kind.label().to_lowercase();
                let card_l = format!(
                    "{} {}",
                    e.card.cardholder.to_lowercase(),
                    e.card.brand.to_lowercase()
                );
                let wifi_l = e.wifi.ssid.to_lowercase();
                let tag_match = e.tags.iter().any(|t| t.to_lowercase().contains(&query));
                let custom_match = e.custom_fields.iter().any(|f| {
                    f.label.to_lowercase().contains(&query)
                        || (!f.hidden && f.value.to_lowercase().contains(&query))
                });

                let rank = if title_l.starts_with(&query) {
                    0
                } else if title_l.contains(&query) {
                    1
                } else if user_l.contains(&query)
                    || url_l.contains(&query)
                    || wifi_l.contains(&query)
                    || card_l.contains(&query)
                    || tag_match
                {
                    2
                } else if cat_l.contains(&query)
                    || notes_l.contains(&query)
                    || kind_l.contains(&query)
                    || custom_match
                {
                    3
                } else {
                    return None;
                };
                Some((rank, e.clone()))
            })
            .collect();

        scored.sort_by(|(ra, a), (rb, b)| {
            ra.cmp(rb)
                .then_with(|| b.favorite.cmp(&a.favorite))
                .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
        });
        scored.into_iter().map(|(_, e)| e).collect()
    }

    pub(super) fn toggle_sort(&mut self, col: SortColumn) {
        if self.sort_col == col {
            self.sort_asc = !self.sort_asc;
        } else {
            self.sort_col = col;
            self.sort_asc = true;
        }
    }

    fn render_main_workspace(&mut self, ctx: &egui::Context, p: &Palette) {
        let win_w = ctx.screen_rect().width();
        let show_sidebar = win_w >= 860.0;
        if show_sidebar {
            self.drawer_open = false;
        }
        if let Some(session) = &self.session {
            let fp = VaultHealth::fingerprint(&session.data, &self.breach_counts);
            if self.health_fingerprint != Some(fp) {
                self.health = VaultHealth::compute(&session.data, &self.breach_counts);
                self.health_fingerprint = Some(fp);
            }
        }

        let filtered = self.filtered_entries();
        if self.selected_entry_id.is_some()
            && !filtered
                .iter()
                .any(|e| self.selected_entry_id.as_deref() == Some(e.id.as_str()))
        {
            self.selected_entry_id = None;
            self.reset_detail_view_state();
        }
        let filtered_ids: Vec<String> = filtered.iter().map(|e| e.id.clone()).collect();
        if !self.selected_ids.is_empty() {
            let visible_set: HashSet<&str> = filtered_ids.iter().map(String::as_str).collect();
            self.selected_ids
                .retain(|id| visible_set.contains(id.as_str()));
            if self.selected_ids.is_empty() {
                self.selection_anchor_id = None;
            }
        }
        self.handle_global_shortcuts(ctx, &filtered_ids);
        if self.session.is_none() {
            return;
        }

        self.render_top_nav_bar(ctx, p, !show_sidebar);
        if self.session.is_none() {
            return;
        }
        self.render_status_bar(ctx, p);

        if show_sidebar {
            self.render_sidebar_column(ctx, p);
        }
        self.render_list_panel(ctx, p, &filtered);

        if !show_sidebar && self.drawer_open {
            self.render_sidebar_drawer(ctx, p);
        }

        let any_modal = self.viewing_entry_id.is_some()
            || self.editor_form.is_some()
            || self.export_modal.is_some()
            || self.import_modal.is_some()
            || self.pending_delete.is_some()
            || self.available_update_modal.is_some()
            || self.show_generator_modal
            || self.show_settings_modal;

        if !any_modal {
            self.render_search_dropdown(ctx, p);
        }

        if any_modal {
            let screen = ctx.screen_rect();
            egui::Area::new(Id::new("modal_backdrop_scrim"))
                .order(egui::Order::Middle)
                .fixed_pos(screen.min)
                .show(ctx, |ui| {
                    let resp = ui.allocate_rect(screen, Sense::click());
                    ui.painter()
                        .rect_filled(screen, CornerRadius::ZERO, p.scrim);
                    if resp.clicked()
                        && self.editor_form.is_none()
                        && self.export_modal.is_none()
                        && self.import_modal.is_none()
                        && self.pending_delete.is_none()
                    {
                        self.viewing_entry_id = None;
                        self.reset_detail_view_state();
                        self.show_generator_modal = false;
                        if self.pending_rekey.is_none() {
                            self.show_settings_modal = false;
                            self.change_pw_form.clear_secure();
                        }
                    }
                });
        }

        self.render_view_modal(ctx, p);
        self.render_editor_modal(ctx, p);
        self.render_export_modal(ctx, p);
        self.render_import_modal(ctx, p);
        self.render_generator_modal(ctx, p);
        self.render_settings_modal(ctx, p);
        self.render_delete_confirm_modal(ctx, p);
    }

    fn render_toast(&mut self, ctx: &egui::Context, p: &Palette) {
        const TOAST_SECS: f32 = 2.6;

        if let Some((_, exp)) = &self.recent_copy_key {
            if Instant::now() >= *exp {
                self.recent_copy_key = None;
            } else {
                ctx.request_repaint_after(Duration::from_millis(120));
            }
        }

        let Some(toast) = &self.toast else {
            return;
        };
        let now = Instant::now();
        if now >= toast.expires_at {
            self.toast = None;
            return;
        }

        let remaining = toast.expires_at.duration_since(now).as_secs_f32();
        let elapsed = TOAST_SECS - remaining;
        let opacity = (elapsed / 0.15).min(remaining / 0.3).clamp(0.0, 1.0);
        let lift = (1.0 - (elapsed / 0.18).clamp(0.0, 1.0)) * 8.0;

        let (icon, fg, bg) = match toast.kind {
            ToastKind::Success => (Icon::Check, p.success, p.success_soft),
            ToastKind::Info => (Icon::Info, p.accent_text, p.accent_soft),
            ToastKind::Error => (Icon::Alert, p.danger, p.danger_soft),
        };
        let bottom_offset = if self.session.is_some() { 48.0 } else { 56.0 };

        egui::Area::new(Id::new("toast_overlay"))
            .anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -bottom_offset + lift))
            .order(egui::Order::Tooltip)
            .interactable(false)
            .show(ctx, |ui| {
                ui.multiply_opacity(opacity);
                Frame::new()
                    .fill(if p.is_dark {
                        p.bg_elevated
                    } else {
                        p.bg_surface
                    })
                    .stroke(Stroke::new(1.0_f32, p.border_strong))
                    .corner_radius(CornerRadius::same(RADIUS_LG))
                    .shadow(p.float_shadow())
                    .inner_margin(Margin {
                        left: 10,
                        right: 16,
                        top: 9,
                        bottom: 9,
                    })
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (tile, _) =
                                ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
                            ui.painter().rect_filled(tile, CornerRadius::same(7), bg);
                            paint_icon(
                                ui.painter(),
                                egui::Rect::from_center_size(tile.center(), Vec2::splat(13.0)),
                                icon,
                                fg,
                            );
                            ui.add_space(2.0);
                            ui.label(
                                RichText::new(&toast.message)
                                    .font(FontId::new(13.0, semibold_family()))
                                    .color(p.text_primary),
                            );
                        });
                    });
            });

        ctx.request_repaint_after(Duration::from_millis(16));
    }
}

impl Drop for PasswordManagerApp {
    fn drop(&mut self) {
        self.close_editor();
        self.close_export_modal();
        self.close_import_modal();
        self.change_pw_form.clear_secure();
        self.master_input.zeroize();
        self.confirm_input.zeroize();
        self.generated_preview.zeroize();
        self.session = None;
        self.clear_clipboard_if_matches_secret();
    }
}

impl eframe::App for PasswordManagerApp {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.sync_capture_protection(frame);
        if self.pending_foreground_focus && !self.hidden_in_tray {
            self.pending_foreground_focus = false;
            if let Some(hwnd) = self.window_hwnd {
                force_foreground_window(hwnd);
            }
        }
        self.record_normal_window_geometry(ctx);
        self.handle_tray_and_window_lifecycle(ctx);
        self.poll_browser_bridge_requests();
        self.check_os_security_events(ctx);
        self.poll_background_tasks(ctx);
        self.track_inactivity(ctx);
        self.check_clipboard_auto_clear(ctx);
        self.sync_tray_runtime_state();

        if self.hidden_in_tray && !self.quick_search_active {
            return;
        }

        let palette = self.ensure_theme(ctx);

        if self.required_update_block.is_some() {
            self.render_required_update_gate(ctx, &palette);
            self.render_toast(ctx, &palette);
            return;
        }

        if self.quick_search_active {
            self.render_quick_search_overlay(ctx, &palette);
            self.render_toast(ctx, &palette);
            return;
        }

        if self.session.is_none() {
            self.render_lock_screen(ctx, &palette);
        } else {
            self.render_main_workspace(ctx, &palette);
        }

        if self.splash.is_none() {
            self.render_update_available_modal(ctx, &palette);
        }
        self.render_splash_overlay(ctx, &palette);
        self.render_toast(ctx, &palette);
    }
}

fn spawn_hello_availability_check() -> PendingHelloCheck {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(check_hello_availability());
    });
    PendingHelloCheck { rx }
}

fn spawn_update_check(manual: bool) -> PendingUpdateCheck {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(check_for_updates(
            env!("CARGO_PKG_VERSION"),
            APP_BUILD_NUMBER,
        ));
    });
    PendingUpdateCheck { manual, rx }
}
