//! Core data models for encrypted vault contents, settings, categories, and 30-day Recycle Bin.

use chrono::{Local, NaiveDateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use zeroize::Zeroize;

use crate::browser::BrowserChoice;

pub const DEFAULT_CATEGORIES: &[&str] = &["Personal", "Work", "Social", "Finance"];
pub const RECYCLE_BIN_RETENTION_DAYS: i64 = 30;
pub const MAX_PASSWORD_HISTORY: usize = 20;
pub const STALE_PASSWORD_DAYS: i64 = 365;
const SECONDS_PER_DAY: i64 = 86_400;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CategoryError {
    Empty,
    TooLong,
    AlreadyExists(String),
    CannotDeleteDefault,
    NotFound,
}

impl std::fmt::Display for CategoryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => write!(f, "Category name cannot be empty."),
            Self::TooLong => write!(f, "Category name must be 40 characters or fewer."),
            Self::AlreadyExists(name) => write!(f, "Category '{name}' already exists."),
            Self::CannotDeleteDefault => write!(f, "Default categories cannot be deleted."),
            Self::NotFound => write!(f, "Category not found."),
        }
    }
}

impl std::error::Error for CategoryError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
}

/// Supported global keyboard shortcuts for summoning the Quick-Search overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum QuickSearchHotkey {
    #[default]
    CtrlShiftSpace,
    CtrlAltSpace,
    CtrlShiftP,
    CtrlAltK,
    CtrlShiftK,
}

impl QuickSearchHotkey {
    pub const ALL: &'static [Self] = &[
        Self::CtrlShiftSpace,
        Self::CtrlAltSpace,
        Self::CtrlShiftP,
        Self::CtrlAltK,
        Self::CtrlShiftK,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::CtrlShiftSpace => "Ctrl+Shift+Space",
            Self::CtrlAltSpace => "Ctrl+Alt+Space",
            Self::CtrlShiftP => "Ctrl+Shift+P",
            Self::CtrlAltK => "Ctrl+Alt+K",
            Self::CtrlShiftK => "Ctrl+Shift+K",
        }
    }

    pub const fn short_caps(self) -> &'static [&'static str] {
        match self {
            Self::CtrlShiftSpace => &["Ctrl", "Shift", "Space"],
            Self::CtrlAltSpace => &["Ctrl", "Alt", "Space"],
            Self::CtrlShiftP => &["Ctrl", "Shift", "P"],
            Self::CtrlAltK => &["Ctrl", "Alt", "K"],
            Self::CtrlShiftK => &["Ctrl", "Shift", "K"],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VaultSettings {
    #[serde(default)]
    pub theme: ThemeMode,
    /// Inactivity timeout in minutes before auto-locking. `0` disables auto-lock.
    #[serde(default = "default_auto_lock_minutes")]
    pub auto_lock_minutes: u32,
    /// Preferred browser for opening saved URLs.
    #[serde(default)]
    pub preferred_browser: BrowserChoice,
    /// Seconds before automatically clearing copied passwords from clipboard. `0` disables auto-clear.
    #[serde(default = "default_clipboard_clear_seconds")]
    pub clipboard_clear_seconds: u32,
    /// Immediately lock the vault on OS session lock (`Win+L`), session disconnect, or system sleep.
    #[serde(default = "default_true")]
    pub lock_on_os_lock_or_sleep: bool,
    /// Immediately lock the vault when the main window is minimized.
    #[serde(default = "default_true")]
    pub lock_on_minimize: bool,
    /// Exclude the application window from screenshots and screen sharing (`SetWindowDisplayAffinity` on Windows).
    #[serde(default = "default_true")]
    pub screen_capture_protection: bool,
    /// Hide the main window to the Windows system tray when minimized.
    #[serde(default = "default_true")]
    pub minimize_to_tray: bool,
    /// Keep MyPassKey running in the Windows system tray when the window close (`×`) button is clicked.
    #[serde(default)]
    pub close_to_tray: bool,
    /// Register a system-wide hotkey to summon the lightweight Quick-Search & Copy overlay.
    #[serde(default = "default_true")]
    pub quick_search_hotkey_enabled: bool,
    /// Chosen global hotkey combination for the Quick-Search overlay.
    #[serde(default)]
    pub quick_search_hotkey: QuickSearchHotkey,
}

const fn default_auto_lock_minutes() -> u32 {
    5
}

const fn default_clipboard_clear_seconds() -> u32 {
    30
}

const fn default_true() -> bool {
    true
}

impl Default for VaultSettings {
    fn default() -> Self {
        Self {
            theme: ThemeMode::Dark,
            auto_lock_minutes: default_auto_lock_minutes(),
            preferred_browser: BrowserChoice::SystemDefault,
            clipboard_clear_seconds: default_clipboard_clear_seconds(),
            lock_on_os_lock_or_sleep: true,
            lock_on_minimize: true,
            screen_capture_protection: true,
            minimize_to_tray: true,
            close_to_tray: false,
            quick_search_hotkey_enabled: true,
            quick_search_hotkey: QuickSearchHotkey::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ItemKind {
    #[default]
    Login,
    SecureNote,
    PaymentCard,
    Wifi,
    ApiKey,
}

impl ItemKind {
    pub const ALL: &'static [Self] = &[
        Self::Login,
        Self::SecureNote,
        Self::PaymentCard,
        Self::Wifi,
        Self::ApiKey,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Login => "Login",
            Self::SecureNote => "Secure Note",
            Self::PaymentCard => "Payment Card",
            Self::Wifi => "Wi-Fi",
            Self::ApiKey => "API / SSH Key",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Login => "Login",
            Self::SecureNote => "Note",
            Self::PaymentCard => "Card",
            Self::Wifi => "Wi-Fi",
            Self::ApiKey => "API/SSH",
        }
    }

    pub const fn checks_password_health(self) -> bool {
        matches!(self, Self::Login | Self::Wifi)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct CustomField {
    pub label: String,
    pub value: String,
    #[serde(default)]
    pub hidden: bool,
}

impl Zeroize for CustomField {
    fn zeroize(&mut self) {
        self.label.zeroize();
        self.value.zeroize();
        self.hidden = false;
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct CardDetails {
    #[serde(default)]
    pub cardholder: String,
    #[serde(default)]
    pub number: String,
    #[serde(default)]
    pub expiry: String,
    #[serde(default)]
    pub cvv: String,
    #[serde(default)]
    pub brand: String,
}

impl CardDetails {
    pub fn is_empty(&self) -> bool {
        self.cardholder.is_empty()
            && self.number.is_empty()
            && self.expiry.is_empty()
            && self.cvv.is_empty()
            && self.brand.is_empty()
    }

    /// Returns a masked card preview such as `•••• 4242` when at least 4 digits exist.
    pub fn masked_number(&self) -> String {
        let digits: String = self.number.chars().filter(char::is_ascii_digit).collect();
        if digits.len() >= 4 {
            format!("•••• {}", &digits[digits.len() - 4..])
        } else if !self.number.trim().is_empty() {
            "•••• ••••".to_owned()
        } else {
            String::new()
        }
    }
}

impl Zeroize for CardDetails {
    fn zeroize(&mut self) {
        self.cardholder.zeroize();
        self.number.zeroize();
        self.expiry.zeroize();
        self.cvv.zeroize();
        self.brand.zeroize();
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WifiDetails {
    #[serde(default)]
    pub ssid: String,
    #[serde(default)]
    pub security: String,
}

impl WifiDetails {
    pub fn is_empty(&self) -> bool {
        self.ssid.is_empty() && self.security.is_empty()
    }
}

impl Zeroize for WifiDetails {
    fn zeroize(&mut self) {
        self.ssid.zeroize();
        self.security.zeroize();
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ApiKeyDetails {
    #[serde(default)]
    pub public_key: String,
}

impl ApiKeyDetails {
    pub fn is_empty(&self) -> bool {
        self.public_key.is_empty()
    }
}

impl Zeroize for ApiKeyDetails {
    fn zeroize(&mut self) {
        self.public_key.zeroize();
    }
}

/// Normalizes a list of tags (trims whitespace, strips leading `#`, limits to 24 chars,
/// and deduplicates case-insensitively while preserving order).
pub fn normalize_tags(raw: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for tag in raw {
        let cleaned: String = tag
            .trim()
            .trim_start_matches('#')
            .trim()
            .chars()
            .take(24)
            .collect();
        if cleaned.is_empty() {
            continue;
        }
        if !out
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(&cleaned))
        {
            out.push(cleaned);
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PasswordHistoryItem {
    pub password: String,
    pub changed_at: String,
}

impl Zeroize for PasswordHistoryItem {
    fn zeroize(&mut self) {
        self.password.zeroize();
        self.changed_at.zeroize();
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PasswordEntry {
    pub id: String,
    #[serde(default)]
    pub item_kind: ItemKind,
    pub title: String,
    pub username: String,
    pub password: String,
    pub url: String,
    pub category: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub custom_fields: Vec<CustomField>,
    #[serde(default, skip_serializing_if = "CardDetails::is_empty")]
    pub card: CardDetails,
    #[serde(default, skip_serializing_if = "WifiDetails::is_empty")]
    pub wifi: WifiDetails,
    #[serde(default, skip_serializing_if = "ApiKeyDetails::is_empty")]
    pub api_key: ApiKeyDetails,
    #[serde(default)]
    pub favorite: bool,
    pub created_at: String,
    pub updated_at: String,
    /// Unix timestamp (UTC seconds) when the active password was last set or changed.
    #[serde(default)]
    pub password_updated_at: Option<i64>,
    /// Previous passwords archived automatically whenever the password changes (newest first).
    #[serde(default)]
    pub password_history: Vec<PasswordHistoryItem>,
    /// Unix timestamp (UTC seconds) when moved to Recycle Bin; `None` if active.
    #[serde(default)]
    pub deleted_at: Option<i64>,
}

impl Zeroize for PasswordEntry {
    fn zeroize(&mut self) {
        self.id.zeroize();
        self.item_kind = ItemKind::Login;
        self.title.zeroize();
        self.username.zeroize();
        self.password.zeroize();
        self.url.zeroize();
        self.category.zeroize();
        self.notes.zeroize();
        for tag in &mut self.tags {
            tag.zeroize();
        }
        self.tags.clear();
        for field in &mut self.custom_fields {
            field.zeroize();
        }
        self.custom_fields.clear();
        self.card.zeroize();
        self.wifi.zeroize();
        self.api_key.zeroize();
        self.favorite = false;
        self.created_at.zeroize();
        self.updated_at.zeroize();
        self.password_updated_at = None;
        for item in &mut self.password_history {
            item.zeroize();
        }
        self.password_history.clear();
        self.deleted_at = None;
    }
}

impl PasswordEntry {
    pub fn new(
        title: String,
        username: String,
        password: String,
        url: String,
        category: String,
        notes: String,
        favorite: bool,
    ) -> Self {
        let now = current_timestamp();
        let password_updated_at = (!password.is_empty()).then(|| Utc::now().timestamp());
        Self {
            id: Uuid::new_v4().to_string(),
            item_kind: ItemKind::Login,
            title,
            username,
            password,
            url,
            category,
            notes,
            tags: Vec::new(),
            custom_fields: Vec::new(),
            card: CardDetails::default(),
            wifi: WifiDetails::default(),
            api_key: ApiKeyDetails::default(),
            favorite,
            created_at: now.clone(),
            updated_at: now,
            password_updated_at,
            password_history: Vec::new(),
            deleted_at: None,
        }
    }

    pub fn touch(&mut self) {
        self.updated_at = current_timestamp();
    }

    /// Replaces `self.password` with `new_password`, archiving the previous non-empty password
    /// with a timestamp (capped at [`MAX_PASSWORD_HISTORY`], newest first).
    /// Returns `true` if the password actually changed.
    pub fn update_password(&mut self, new_password: String) -> bool {
        if self.password == new_password {
            return false;
        }
        let previous = std::mem::replace(&mut self.password, new_password);
        self.password_updated_at = (!self.password.is_empty()).then(|| Utc::now().timestamp());
        if !previous.is_empty() {
            self.password_history.insert(
                0,
                PasswordHistoryItem {
                    password: previous,
                    changed_at: current_timestamp(),
                },
            );
            while self.password_history.len() > MAX_PASSWORD_HISTORY {
                if let Some(mut evicted) = self.password_history.pop() {
                    evicted.zeroize();
                }
            }
        }
        true
    }

    /// Restores the archived password at `index` as the active password, archiving the
    /// current password first so restoring is always non-destructive.
    pub fn restore_password_from_history(&mut self, index: usize) -> bool {
        if index >= self.password_history.len() {
            return false;
        }
        let mut item = self.password_history.remove(index);
        let restored = std::mem::take(&mut item.password);
        item.zeroize();
        if self.update_password(restored) {
            self.touch();
            true
        } else {
            false
        }
    }

    /// Removes and zeroizes a single archived password entry by index.
    pub fn remove_password_history_at(&mut self, index: usize) -> bool {
        if index >= self.password_history.len() {
            return false;
        }
        let mut removed = self.password_history.remove(index);
        removed.zeroize();
        self.touch();
        true
    }

    /// Clears and zeroizes all archived passwords for this entry.
    pub fn clear_password_history(&mut self) -> usize {
        let count = self.password_history.len();
        for item in &mut self.password_history {
            item.zeroize();
        }
        self.password_history.clear();
        if count > 0 {
            self.touch();
        }
        count
    }

    pub fn has_tag(&self, tag: &str) -> bool {
        self.tags.iter().any(|t| t.eq_ignore_ascii_case(tag))
    }

    /// Age of the active password in whole days relative to `now_ts`, or `None` if no password.
    pub fn password_age_days_at(&self, now_ts: i64) -> Option<i64> {
        if self.password.is_empty() {
            return None;
        }
        let changed_ts = self
            .password_updated_at
            .or_else(|| parse_entry_timestamp(&self.updated_at))
            .or_else(|| parse_entry_timestamp(&self.created_at))?;
        Some((now_ts - changed_ts).max(0) / SECONDS_PER_DAY)
    }

    /// Age of the active password in whole days relative to the current UTC clock.
    pub fn password_age_days(&self) -> Option<i64> {
        self.password_age_days_at(Utc::now().timestamp())
    }

    /// Returns `true` when a password-checked item's password has not been rotated for
    /// at least [`STALE_PASSWORD_DAYS`] (365 days).
    pub fn is_password_stale_at(&self, now_ts: i64) -> bool {
        self.item_kind.checks_password_health()
            && self
                .password_age_days_at(now_ts)
                .is_some_and(|days| days >= STALE_PASSWORD_DAYS)
    }

    pub fn is_password_stale(&self) -> bool {
        self.is_password_stale_at(Utc::now().timestamp())
    }

    pub const fn is_deleted(&self) -> bool {
        self.deleted_at.is_some()
    }

    /// Days remaining before permanent automatic deletion (`0..=30`).
    pub fn days_until_purge(&self, now_ts: i64) -> i64 {
        let Some(del_ts) = self.deleted_at else {
            return RECYCLE_BIN_RETENTION_DAYS;
        };
        let elapsed_secs = (now_ts - del_ts).max(0);
        let remaining_secs = (RECYCLE_BIN_RETENTION_DAYS * SECONDS_PER_DAY) - elapsed_secs;
        if remaining_secs <= 0 {
            0
        } else {
            (remaining_secs + SECONDS_PER_DAY - 1) / SECONDS_PER_DAY
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VaultData {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default = "default_categories")]
    pub categories: Vec<String>,
    #[serde(default)]
    pub entries: Vec<PasswordEntry>,
    #[serde(default)]
    pub settings: VaultSettings,
}

const fn default_version() -> u32 {
    1
}

pub fn default_categories() -> Vec<String> {
    DEFAULT_CATEGORIES.iter().map(|s| (*s).to_owned()).collect()
}

impl Default for VaultData {
    fn default() -> Self {
        Self {
            version: default_version(),
            categories: default_categories(),
            entries: Vec::new(),
            settings: VaultSettings::default(),
        }
    }
}

impl Zeroize for VaultData {
    fn zeroize(&mut self) {
        for entry in &mut self.entries {
            entry.zeroize();
        }
        self.entries.clear();
        for cat in &mut self.categories {
            cat.zeroize();
        }
        self.categories.clear();
    }
}

impl Drop for VaultData {
    fn drop(&mut self) {
        self.zeroize();
    }
}

impl VaultData {
    /// Ensures default categories exist and every entry's category is registered.
    pub fn normalize(&mut self) {
        if self.categories.is_empty() {
            self.categories = default_categories();
        }
        let mut missing = Vec::new();
        for entry in &self.entries {
            if !entry.category.is_empty()
                && !self
                    .categories
                    .iter()
                    .any(|c| c.eq_ignore_ascii_case(&entry.category))
                && !missing
                    .iter()
                    .any(|c: &String| c.eq_ignore_ascii_case(&entry.category))
            {
                missing.push(entry.category.clone());
            }
        }
        self.categories.extend(missing);
    }

    pub fn add_category(&mut self, name: &str) -> Result<String, CategoryError> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(CategoryError::Empty);
        }
        if trimmed.len() > 40 {
            return Err(CategoryError::TooLong);
        }
        if self
            .categories
            .iter()
            .any(|c| c.eq_ignore_ascii_case(trimmed))
        {
            return Err(CategoryError::AlreadyExists(trimmed.to_owned()));
        }
        let created = trimmed.to_owned();
        self.categories.push(created.clone());
        Ok(created)
    }

    /// Removes a custom category and reassigns its entries to the fallback category.
    pub fn remove_category(&mut self, name: &str) -> Result<(), CategoryError> {
        if DEFAULT_CATEGORIES
            .iter()
            .any(|d| d.eq_ignore_ascii_case(name))
        {
            return Err(CategoryError::CannotDeleteDefault);
        }
        let Some(pos) = self
            .categories
            .iter()
            .position(|c| c.eq_ignore_ascii_case(name))
        else {
            return Err(CategoryError::NotFound);
        };
        self.categories.remove(pos);
        let fallback = self
            .categories
            .first()
            .cloned()
            .unwrap_or_else(|| "Personal".to_owned());
        for entry in &mut self.entries {
            if entry.category.eq_ignore_ascii_case(name) {
                entry.category.clone_from(&fallback);
                entry.touch();
            }
        }
        Ok(())
    }

    pub fn move_to_trash(&mut self, id: &str) -> bool {
        if let Some(entry) = self
            .entries
            .iter_mut()
            .find(|e| e.id == id && !e.is_deleted())
        {
            entry.deleted_at = Some(Utc::now().timestamp());
            entry.favorite = false;
            entry.touch();
            true
        } else {
            false
        }
    }

    pub fn restore_from_trash(&mut self, id: &str) -> bool {
        let fallback = self
            .categories
            .first()
            .cloned()
            .unwrap_or_else(|| "Personal".to_owned());
        let valid_categories = self.categories.clone();

        if let Some(entry) = self
            .entries
            .iter_mut()
            .find(|e| e.id == id && e.is_deleted())
        {
            entry.deleted_at = None;
            if !valid_categories
                .iter()
                .any(|c| c.eq_ignore_ascii_case(&entry.category))
            {
                entry.category = fallback;
            }
            entry.touch();
            true
        } else {
            false
        }
    }

    pub fn permanently_delete(&mut self, id: &str) -> bool {
        if let Some(pos) = self.entries.iter().position(|e| e.id == id) {
            let mut removed = self.entries.remove(pos);
            removed.zeroize();
            true
        } else {
            false
        }
    }

    pub fn empty_trash(&mut self) -> usize {
        let mut removed_count = 0usize;
        let mut i = 0;
        while i < self.entries.len() {
            if self.entries[i].is_deleted() {
                let mut removed = self.entries.remove(i);
                removed.zeroize();
                removed_count += 1;
            } else {
                i += 1;
            }
        }
        removed_count
    }

    /// Collects all distinct tags across active entries, sorted alphabetically with counts.
    pub fn tags_with_counts(&self) -> Vec<(String, usize)> {
        let mut counts: Vec<(String, usize)> = Vec::new();
        for entry in self.entries.iter().filter(|e| !e.is_deleted()) {
            for tag in &entry.tags {
                if let Some((_, c)) = counts
                    .iter_mut()
                    .find(|(existing, _)| existing.eq_ignore_ascii_case(tag))
                {
                    *c += 1;
                } else {
                    counts.push((tag.clone(), 1));
                }
            }
        }
        counts.sort_by_key(|a| a.0.to_lowercase());
        counts
    }

    /// Permanently removes entries that have spent 30+ days in the Recycle Bin.
    pub fn purge_expired_trash(&mut self) -> usize {
        self.purge_expired_trash_at(Utc::now().timestamp())
    }

    pub fn purge_expired_trash_at(&mut self, now_ts: i64) -> usize {
        let cutoff = RECYCLE_BIN_RETENTION_DAYS * SECONDS_PER_DAY;
        let mut purged = 0usize;
        let mut i = 0;
        while i < self.entries.len() {
            let expired = self.entries[i]
                .deleted_at
                .is_some_and(|del_ts| now_ts - del_ts >= cutoff);
            if expired {
                let mut removed = self.entries.remove(i);
                removed.zeroize();
                purged += 1;
            } else {
                i += 1;
            }
        }
        purged
    }
}

pub fn current_timestamp() -> String {
    Local::now().format("%Y-%m-%d %H:%M").to_string()
}

fn parse_entry_timestamp(ts: &str) -> Option<i64> {
    NaiveDateTime::parse_from_str(ts.trim(), "%Y-%m-%d %H:%M")
        .ok()
        .map(|dt| dt.and_utc().timestamp())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn recycle_bin_retains_29_days_and_purges_after_30_days() {
        let mut vault = VaultData::default();
        let mut fresh = PasswordEntry::new(
            "Recent".into(),
            "u1".into(),
            "p1".into(),
            String::new(),
            "Personal".into(),
            String::new(),
            true,
        );
        let mut old = PasswordEntry::new(
            "Expired".into(),
            "u2".into(),
            "p2".into(),
            String::new(),
            "Personal".into(),
            String::new(),
            false,
        );
        let base_now = 1_800_000_000_i64;
        fresh.deleted_at = Some(base_now - 29 * SECONDS_PER_DAY);
        old.deleted_at = Some(base_now - 30 * SECONDS_PER_DAY - 1);

        let fresh_id = fresh.id.clone();
        vault.entries.push(fresh);
        vault.entries.push(old);

        assert_eq!(vault.entries[0].days_until_purge(base_now), 1);
        assert_eq!(vault.entries[1].days_until_purge(base_now), 0);

        let purged = vault.purge_expired_trash_at(base_now);
        assert_eq!(purged, 1);
        assert_eq!(vault.entries.len(), 1);
        assert_eq!(vault.entries[0].id, fresh_id);

        assert!(vault.restore_from_trash(&fresh_id));
        assert!(!vault.entries[0].is_deleted());
    }

    #[test]
    fn password_history_archives_caps_restores_and_clears() {
        let mut entry = PasswordEntry::new(
            "GitHub".into(),
            "dev@example.com".into(),
            "PassV1!".into(),
            "https://github.com".into(),
            "Work".into(),
            String::new(),
            false,
        );

        // Unchanged password does not create a history item
        assert!(!entry.update_password("PassV1!".into()));
        assert!(entry.password_history.is_empty());

        // Changing password archives previous password newest-first with a timestamp
        assert!(entry.update_password("PassV2!".into()));
        assert!(entry.update_password("PassV3!".into()));
        assert_eq!(entry.password, "PassV3!");
        assert_eq!(entry.password_history.len(), 2);
        assert_eq!(entry.password_history[0].password, "PassV2!");
        assert_eq!(entry.password_history[1].password, "PassV1!");
        assert!(!entry.password_history[0].changed_at.is_empty());

        // Restoring an old password is non-destructive (archives current password at index 0)
        assert!(entry.restore_password_from_history(1));
        assert_eq!(entry.password, "PassV1!");
        assert_eq!(entry.password_history.len(), 2);
        assert_eq!(entry.password_history[0].password, "PassV3!");
        assert_eq!(entry.password_history[1].password, "PassV2!");

        // Removing a single item works cleanly
        assert!(entry.remove_password_history_at(1));
        assert_eq!(entry.password_history.len(), 1);
        assert_eq!(entry.password_history[0].password, "PassV3!");

        // Capping at MAX_PASSWORD_HISTORY evicts the oldest entries
        for i in 0..(MAX_PASSWORD_HISTORY + 5) {
            assert!(entry.update_password(format!("Rotated#{i}")));
        }
        assert_eq!(entry.password_history.len(), MAX_PASSWORD_HISTORY);

        // Clearing removes all history items
        let cleared = entry.clear_password_history();
        assert_eq!(cleared, MAX_PASSWORD_HISTORY);
        assert!(entry.password_history.is_empty());
    }

    #[test]
    fn tags_normalization_counts_and_card_masking() {
        let tags = normalize_tags(&[
            "  #Prod ".into(),
            "billing".into(),
            "PROD".into(),
            "".into(),
            "###".into(),
        ]);
        assert_eq!(tags, vec!["Prod", "billing"]);

        let card = CardDetails {
            cardholder: "Alex Rivera".into(),
            number: "4532 1234 5678 9012".into(),
            expiry: "08/29".into(),
            cvv: "777".into(),
            brand: "Visa".into(),
        };
        assert_eq!(card.masked_number(), "•••• 9012");

        let mut vault = VaultData::default();
        let mut e1 = PasswordEntry::new(
            "API".into(),
            "k1".into(),
            "sec".into(),
            String::new(),
            "Work".into(),
            String::new(),
            false,
        );
        e1.item_kind = ItemKind::ApiKey;
        e1.tags = vec!["prod".into(), "aws".into()];
        let mut e2 = PasswordEntry::new(
            "Card".into(),
            String::new(),
            String::new(),
            String::new(),
            "Finance".into(),
            String::new(),
            false,
        );
        e2.item_kind = ItemKind::PaymentCard;
        e2.tags = vec!["PROD".into(), "billing".into()];
        vault.entries.push(e1);
        vault.entries.push(e2);

        let counts = vault.tags_with_counts();
        assert_eq!(
            counts,
            vec![
                ("aws".to_owned(), 1),
                ("billing".to_owned(), 1),
                ("prod".to_owned(), 2),
            ]
        );
    }

    #[test]
    fn stale_password_detection_flags_over_one_year_and_legacy_timestamps() {
        let now = 1_800_000_000_i64;
        let mut fresh = PasswordEntry::new(
            "Fresh".into(),
            "u".into(),
            "Strong#Pass99".into(),
            String::new(),
            "Personal".into(),
            String::new(),
            false,
        );
        fresh.password_updated_at = Some(now - 30 * SECONDS_PER_DAY);
        assert_eq!(fresh.password_age_days_at(now), Some(30));
        assert!(!fresh.is_password_stale_at(now));

        let mut stale = PasswordEntry::new(
            "Old".into(),
            "u".into(),
            "Strong#Pass99".into(),
            String::new(),
            "Personal".into(),
            String::new(),
            false,
        );
        stale.password_updated_at = Some(now - (STALE_PASSWORD_DAYS + 10) * SECONDS_PER_DAY);
        assert!(stale.is_password_stale_at(now));

        // Legacy entries without `password_updated_at` fall back to `updated_at` string
        let mut legacy = PasswordEntry::new(
            "Legacy".into(),
            "u".into(),
            "Strong#Pass99".into(),
            String::new(),
            "Personal".into(),
            String::new(),
            false,
        );
        legacy.password_updated_at = None;
        legacy.updated_at = "2024-01-15 10:00".to_owned();
        assert!(legacy.is_password_stale_at(now));

        // Non-password items (e.g. SecureNote) are never flagged stale
        stale.item_kind = ItemKind::SecureNote;
        assert!(!stale.is_password_stale_at(now));
    }

    #[test]
    fn vault_settings_defaults_and_legacy_deserialization_enable_os_security() {
        let defaults = VaultSettings::default();
        assert!(defaults.lock_on_os_lock_or_sleep);
        assert!(defaults.lock_on_minimize);
        assert!(defaults.screen_capture_protection);

        let legacy_json = r#"{"theme":"Dark","auto_lock_minutes":10}"#;
        let parsed: VaultSettings = serde_json::from_str(legacy_json).unwrap();
        assert_eq!(parsed.auto_lock_minutes, 10);
        assert!(parsed.lock_on_os_lock_or_sleep);
        assert!(parsed.lock_on_minimize);
        assert!(parsed.screen_capture_protection);
    }
}
