use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use arboard::Clipboard;
use chrono::Utc;
use egui::{
    text::LayoutJob, Align, Align2, Button, Color32, ComboBox, CornerRadius, FontFamily, FontId,
    Frame, Id, Key, Layout, Margin, Modifiers, RichText, ScrollArea, Sense, Stroke, TextEdit,
    TextFormat, Ui, Vec2,
};
use zeroize::Zeroize;

use crate::browser::{detect_installed_browsers, open_url_in_browser, BrowserChoice};
use crate::icons::{draw_app_logo, icon_button, load_logo_texture, paint_app_logo, paint_icon, Icon};
use crate::model::{PasswordEntry, ThemeMode, DEFAULT_CATEGORIES, RECYCLE_BIN_RETENTION_DAYS};
use crate::password_gen::{evaluate_strength, generate_password, GeneratorOptions, StrengthLevel};
use crate::storage::{
    change_master_password, create_new_vault, resolve_vault_path, save_session, unlock_vault,
    UnlockedSession,
};
use crate::theme::{apply_theme, configure_fonts, semibold_family, Palette};

#[derive(Debug, Clone, PartialEq, Eq)]
enum CategoryFilter {
    All,
    Favorites,
    Category(String),
    RecycleBin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SortColumn {
    Title,
    Username,
    Password,
    Url,
    Notes,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ToastKind {
    Success,
    Info,
    Error,
}

struct Toast {
    message: String,
    kind: ToastKind,
    expires_at: Instant,
}

enum AuthTaskKind {
    Unlock,
    Create,
}

struct PendingAuthTask {
    kind: AuthTaskKind,
    rx: Receiver<Result<UnlockedSession, String>>,
}

struct PendingRekeyTask {
    rx: Receiver<Result<UnlockedSession, String>>,
}

struct SplashState {
    started_at: Instant,
    checked_vault: bool,
}

#[derive(Default)]
struct EntryForm {
    editing_id: Option<String>,
    title: String,
    username: String,
    password: String,
    url: String,
    category: String,
    notes: String,
    favorite: bool,
    show_password: bool,
    show_inline_generator: bool,
    error: Option<String>,
    needs_title_focus: bool,
}

impl EntryForm {
    fn clear_secure(&mut self) {
        self.title.zeroize();
        self.username.zeroize();
        self.password.zeroize();
        self.url.zeroize();
        self.category.zeroize();
        self.notes.zeroize();
        self.editing_id = None;
        self.favorite = false;
        self.show_password = false;
        self.show_inline_generator = false;
        self.error = None;
        self.needs_title_focus = false;
    }

    fn from_entry(entry: &PasswordEntry) -> Self {
        Self {
            editing_id: Some(entry.id.clone()),
            title: entry.title.clone(),
            username: entry.username.clone(),
            password: entry.password.clone(),
            url: entry.url.clone(),
            category: entry.category.clone(),
            notes: entry.notes.clone(),
            favorite: entry.favorite,
            show_password: false,
            show_inline_generator: false,
            error: None,
            needs_title_focus: false,
        }
    }

    fn new_with_category(category: String) -> Self {
        Self {
            category,
            needs_title_focus: true,
            ..Self::default()
        }
    }
}

#[derive(Default)]
struct ChangePasswordForm {
    current: String,
    new_pass: String,
    confirm: String,
    show_passwords: bool,
    error: Option<String>,
}

impl ChangePasswordForm {
    fn clear_secure(&mut self) {
        self.current.zeroize();
        self.new_pass.zeroize();
        self.confirm.zeroize();
        self.show_passwords = false;
        self.error = None;
    }
}

pub struct PasswordManagerApp {
    vault_path: PathBuf,
    vault_exists: bool,
    session: Option<UnlockedSession>,

    theme_mode: ThemeMode,
    applied_theme: Option<ThemeMode>,
    palette: Palette,
    logo_tex: Option<egui::TextureHandle>,
    installed_browsers: Vec<BrowserChoice>,
    custom_browser_input: String,

    // Startup splash / loading screen
    splash: Option<SplashState>,

    // Lock / creation screen state
    master_input: String,
    confirm_input: String,
    show_master_input: bool,
    auth_error: Option<String>,
    needs_master_focus: bool,
    pending_auth: Option<PendingAuthTask>,
    pending_rekey: Option<PendingRekeyTask>,

    // Table & workspace state
    filter: CategoryFilter,
    search_query: String,
    focus_search_requested: bool,
    drawer_open: bool,
    sort_col: SortColumn,
    sort_asc: bool,
    selected_entry_id: Option<String>,
    reveal_preview_password: bool,
    confirm_delete_id: Option<String>,
    confirm_empty_bin: bool,

    // Category creation state
    adding_category: bool,
    needs_category_focus: bool,
    new_category_name: String,
    category_error: Option<String>,

    // Modals
    viewing_entry_id: Option<String>,
    editor_form: Option<EntryForm>,
    show_generator_modal: bool,
    generator_opts: GeneratorOptions,
    generated_preview: String,
    show_settings_modal: bool,
    change_pw_form: ChangePasswordForm,

    // Activity, clipboard & inline feedback
    last_activity: Instant,
    copied_secret_to_clipboard: bool,
    recent_copy_key: Option<(String, Instant)>,
    toast: Option<Toast>,
}

impl PasswordManagerApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        configure_fonts(&cc.egui_ctx);

        let vault_path = resolve_vault_path();
        let vault_exists = vault_path.exists();
        let generator_opts = GeneratorOptions::default();
        let generated_preview = generate_password(&generator_opts);
        let theme_mode = ThemeMode::Dark;
        let palette = apply_theme(&cc.egui_ctx, theme_mode);
        let logo_tex = load_logo_texture(&cc.egui_ctx);
        let installed_browsers = detect_installed_browsers();

        Self {
            vault_path,
            vault_exists,
            session: None,
            theme_mode,
            applied_theme: Some(theme_mode),
            palette,
            logo_tex,
            installed_browsers,
            custom_browser_input: String::new(),
            splash: Some(SplashState {
                started_at: Instant::now(),
                checked_vault: false,
            }),
            master_input: String::new(),
            confirm_input: String::new(),
            show_master_input: false,
            auth_error: None,
            needs_master_focus: true,
            pending_auth: None,
            pending_rekey: None,
            filter: CategoryFilter::All,
            search_query: String::new(),
            focus_search_requested: false,
            drawer_open: false,
            sort_col: SortColumn::Title,
            sort_asc: true,
            selected_entry_id: None,
            reveal_preview_password: false,
            confirm_delete_id: None,
            confirm_empty_bin: false,
            adding_category: false,
            needs_category_focus: false,
            new_category_name: String::new(),
            category_error: None,
            viewing_entry_id: None,
            editor_form: None,
            show_generator_modal: false,
            generator_opts,
            generated_preview,
            show_settings_modal: false,
            change_pw_form: ChangePasswordForm::default(),
            last_activity: Instant::now(),
            copied_secret_to_clipboard: false,
            recent_copy_key: None,
            toast: None,
        }
    }

    fn ensure_theme(&mut self, ctx: &egui::Context) -> Palette {
        if self.applied_theme != Some(self.theme_mode) {
            self.palette = apply_theme(ctx, self.theme_mode);
            self.applied_theme = Some(self.theme_mode);
        }
        self.palette
    }

    fn show_toast(&mut self, message: impl Into<String>, kind: ToastKind) {
        self.toast = Some(Toast {
            message: message.into(),
            kind,
            expires_at: Instant::now() + Duration::from_millis(2400),
        });
    }

    fn copy_to_clipboard(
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
        match Clipboard::new().and_then(|mut cb| cb.set_text(text.to_owned())) {
            Ok(()) => {
                if is_secret {
                    self.copied_secret_to_clipboard = true;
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

    fn is_recently_copied(&self, key: &str) -> bool {
        self.recent_copy_key
            .as_ref()
            .is_some_and(|(k, exp)| k == key && Instant::now() < *exp)
    }

    fn open_url(&mut self, url: &str) {
        let browser = self.preferred_browser();
        match open_url_in_browser(url, &browser) {
            Ok(()) => {
                self.show_toast(
                    format!("Opened in {}", browser.short_label()),
                    ToastKind::Info,
                );
            }
            Err(e) => {
                self.show_toast(e, ToastKind::Error);
            }
        }
    }

    fn preferred_browser(&self) -> BrowserChoice {
        self.session
            .as_ref()
            .map(|s| s.data.settings.preferred_browser.clone())
            .unwrap_or_default()
    }

    fn set_preferred_browser(&mut self, choice: BrowserChoice) {
        if let BrowserChoice::Custom(ref p) = choice {
            self.custom_browser_input = p.clone();
        }
        if let Some(session) = &mut self.session {
            if session.data.settings.preferred_browser != choice {
                session.data.settings.preferred_browser = choice.clone();
                if self.persist_session() {
                    self.show_toast(
                        format!("Browser set to {}", choice.label()),
                        ToastKind::Success,
                    );
                }
            }
        }
    }

    fn clear_clipboard(&mut self, notify: bool) {
        if let Ok(mut cb) = Clipboard::new() {
            let _ = cb.set_text(String::new());
            self.copied_secret_to_clipboard = false;
            if notify {
                self.show_toast("Clipboard cleared", ToastKind::Info);
            }
        }
    }

    fn persist_session(&mut self) -> bool {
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

    fn toggle_theme(&mut self) {
        self.theme_mode = match self.theme_mode {
            ThemeMode::Dark => ThemeMode::Light,
            ThemeMode::Light => ThemeMode::Dark,
        };
        if let Some(session) = &mut self.session {
            session.data.settings.theme = self.theme_mode;
            self.persist_session();
        }
    }

    fn start_new_entry(&mut self) {
        let default_cat = match &self.filter {
            CategoryFilter::Category(cat) => cat.clone(),
            _ => self
                .session
                .as_ref()
                .and_then(|s| s.data.categories.first().cloned())
                .unwrap_or_else(|| "Personal".to_string()),
        };
        self.viewing_entry_id = None;
        self.editor_form = Some(EntryForm::new_with_category(default_cat));
        self.confirm_delete_id = None;
        self.drawer_open = false;
    }

    fn open_view_entry(&mut self, id: String) {
        self.close_editor();
        self.selected_entry_id = Some(id.clone());
        self.viewing_entry_id = Some(id);
        self.reveal_preview_password = false;
        self.confirm_delete_id = None;
    }

    fn start_edit_entry(&mut self, entry: &PasswordEntry) {
        self.viewing_entry_id = None;
        self.editor_form = Some(EntryForm::from_entry(entry));
        self.confirm_delete_id = None;
    }

    fn close_editor(&mut self) {
        if let Some(ref mut form) = self.editor_form {
            form.clear_secure();
        }
        self.editor_form = None;
    }

    fn lock_vault(&mut self, reason: Option<&str>) {
        self.close_editor();
        self.viewing_entry_id = None;
        self.change_pw_form.clear_secure();
        self.master_input.zeroize();
        self.confirm_input.zeroize();
        self.search_query.clear();
        self.selected_entry_id = None;
        self.reveal_preview_password = false;
        self.confirm_delete_id = None;
        self.confirm_empty_bin = false;
        self.show_settings_modal = false;
        self.show_generator_modal = false;
        self.adding_category = false;
        self.drawer_open = false;
        self.new_category_name.clear();
        self.auth_error = None;
        self.needs_master_focus = true;

        self.session = None;
        self.vault_exists = self.vault_path.exists();

        if self.copied_secret_to_clipboard {
            self.clear_clipboard(false);
        }

        if let Some(msg) = reason {
            self.show_toast(msg, ToastKind::Info);
        }
    }

    fn attempt_create_vault(&mut self) {
        if self.pending_auth.is_some() {
            return;
        }
        if self.master_input.chars().count() < 6 {
            self.auth_error =
                Some("Use at least 6 characters for your master password.".to_string());
            return;
        }
        if self.master_input != self.confirm_input {
            self.auth_error = Some("Passwords do not match.".to_string());
            return;
        }

        self.auth_error = None;
        let path = self.vault_path.clone();
        let password = self.master_input.clone();
        let chosen_theme = self.theme_mode;
        let (tx, rx) = mpsc::channel();

        std::thread::spawn(move || {
            let mut pw = password;
            let res = create_new_vault(&path, &pw).map(|mut session| {
                session.data.settings.theme = chosen_theme;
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

    fn attempt_unlock_vault(&mut self) {
        if self.pending_auth.is_some() {
            return;
        }
        if self.master_input.is_empty() {
            self.auth_error = Some("Enter your master password to continue.".to_string());
            return;
        }

        self.auth_error = None;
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
        if let Some(task) = &self.pending_auth {
            ctx.request_repaint_after(Duration::from_millis(32));
            if let Ok(result) = task.rx.try_recv() {
                let kind = match task.kind {
                    AuthTaskKind::Create => AuthTaskKind::Create,
                    AuthTaskKind::Unlock => AuthTaskKind::Unlock,
                };
                self.pending_auth = None;
                match result {
                    Ok(mut session) => {
                        let purged = session.data.purge_expired_trash();
                        if purged > 0 {
                            let _ = save_session(&self.vault_path, &session);
                        }
                        self.theme_mode = session.data.settings.theme;
                        if let BrowserChoice::Custom(ref p) = session.data.settings.preferred_browser
                        {
                            self.custom_browser_input = p.clone();
                        }
                        self.session = Some(session);
                        self.vault_exists = true;
                        self.master_input.zeroize();
                        self.confirm_input.zeroize();
                        self.auth_error = None;
                        self.last_activity = Instant::now();

                        if let Some(first) = self.filtered_entries().first() {
                            self.selected_entry_id = Some(first.id.clone());
                        }

                        let msg = if purged > 0 {
                            format!("Vault unlocked ({purged} expired trash item(s) purged)")
                        } else {
                            match kind {
                                AuthTaskKind::Create => "Vault created".to_string(),
                                AuthTaskKind::Unlock => "Vault unlocked".to_string(),
                            }
                        };
                        self.show_toast(msg, ToastKind::Success);
                    }
                    Err(err) => {
                        self.auth_error = Some(err);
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
                        self.session = Some(updated_session);
                        self.change_pw_form.clear_secure();
                        self.show_toast("Master password updated", ToastKind::Success);
                    }
                    Err(err) => {
                        self.change_pw_form.error = Some(err);
                    }
                }
            }
        }
    }

    fn handle_global_shortcuts(&mut self, ctx: &egui::Context, filtered_ids: &[String]) {
        if self.session.is_none() {
            return;
        }

        let (ctrl_k, ctrl_n, ctrl_l, ctrl_s, esc, enter, key_up, key_down) = ctx.input(|i| {
            let cmd = i.modifiers.command;
            (
                cmd && (i.key_pressed(Key::K) || i.key_pressed(Key::F)),
                cmd && i.key_pressed(Key::N),
                cmd && i.key_pressed(Key::L),
                cmd && i.key_pressed(Key::S),
                i.key_pressed(Key::Escape),
                i.key_pressed(Key::Enter) && i.modifiers == Modifiers::NONE,
                i.key_pressed(Key::ArrowUp) && i.modifiers == Modifiers::NONE,
                i.key_pressed(Key::ArrowDown) && i.modifiers == Modifiers::NONE,
            )
        });

        let any_modal = self.editor_form.is_some()
            || self.viewing_entry_id.is_some()
            || self.show_settings_modal
            || self.show_generator_modal;

        if ctrl_k && !any_modal {
            self.focus_search_requested = true;
        }
        if ctrl_n && !any_modal {
            self.start_new_entry();
        }
        if ctrl_l && self.pending_rekey.is_none() {
            self.lock_vault(Some("Vault locked"));
            return;
        }
        if ctrl_s && self.editor_form.is_some() {
            self.commit_entry_form();
        }
        if esc {
            if self.editor_form.is_some() {
                self.close_editor();
            } else if self.viewing_entry_id.is_some() {
                self.viewing_entry_id = None;
                self.reveal_preview_password = false;
                self.confirm_delete_id = None;
            } else if self.show_generator_modal {
                self.show_generator_modal = false;
            } else if self.show_settings_modal {
                self.show_settings_modal = false;
                self.change_pw_form.clear_secure();
            } else if self.drawer_open {
                self.drawer_open = false;
            } else if !self.search_query.is_empty() {
                self.search_query.clear();
            }
        }

        if enter && !ctx.wants_keyboard_input() && !any_modal {
            if let Some(id) = self.selected_entry_id.clone() {
                self.open_view_entry(id);
            }
        }

        if (key_up || key_down)
            && !ctx.wants_keyboard_input()
            && !filtered_ids.is_empty()
            && !any_modal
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
                self.selected_entry_id = Some(target_id.clone());
                self.reveal_preview_password = false;
                self.confirm_delete_id = None;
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

        let timeout = Duration::from_secs((timeout_mins as u64) * 60);
        if self.last_activity.elapsed() >= timeout && self.pending_rekey.is_none() {
            self.lock_vault(Some("Auto-locked after inactivity"));
        } else {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
    }

    fn remaining_auto_lock_short(&self) -> String {
        let Some(session) = &self.session else {
            return String::new();
        };
        let mins = session.data.settings.auto_lock_minutes;
        if mins == 0 {
            return "Off".to_string();
        }
        let total = Duration::from_secs((mins as u64) * 60);
        let remaining = total.saturating_sub(self.last_activity.elapsed());
        let secs = remaining.as_secs();
        format!("{:02}:{:02}", secs / 60, secs % 60)
    }

    fn filtered_entries(&self) -> Vec<PasswordEntry> {
        let Some(session) = &self.session else {
            return Vec::new();
        };
        let query = self.search_query.trim().to_lowercase();
        let mut list: Vec<PasswordEntry> = session
            .data
            .entries
            .iter()
            .filter(|e| match &self.filter {
                CategoryFilter::RecycleBin => e.is_deleted(),
                CategoryFilter::All => !e.is_deleted(),
                CategoryFilter::Favorites => !e.is_deleted() && e.favorite,
                CategoryFilter::Category(cat) => {
                    !e.is_deleted() && e.category.eq_ignore_ascii_case(cat)
                }
            })
            .filter(|e| {
                if query.is_empty() {
                    return true;
                }
                e.title.to_lowercase().contains(&query)
                    || e.username.to_lowercase().contains(&query)
                    || e.url.to_lowercase().contains(&query)
                    || e.category.to_lowercase().contains(&query)
                    || e.notes.to_lowercase().contains(&query)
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
                    sa.partial_cmp(&sb).unwrap_or(std::cmp::Ordering::Equal)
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

    fn toggle_sort(&mut self, col: SortColumn) {
        if self.sort_col == col {
            self.sort_asc = !self.sort_asc;
        } else {
            self.sort_col = col;
            self.sort_asc = true;
        }
    }

    fn render_lock_screen(&mut self, ctx: &egui::Context, p: &Palette) {
        let busy = self.pending_auth.is_some();
        let interactive = self.splash.is_none() && !busy;

        egui::TopBottomPanel::top("lock_header")
            .show_separator_line(false)
            .frame(
                Frame::new()
                    .fill(p.bg_canvas)
                    .inner_margin(Margin::symmetric(20, 14)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (icon, tip) = match self.theme_mode {
                            ThemeMode::Dark => (Icon::Sun, "Switch to Light theme"),
                            ThemeMode::Light => (Icon::Moon, "Switch to Dark theme"),
                        };
                        if icon_button(ui, icon, tip, 32.0, p.text_secondary, p.bg_hover).clicked()
                        {
                            self.toggle_theme();
                        }
                    });
                });
            });

        egui::CentralPanel::default()
            .frame(Frame::new().fill(p.bg_canvas))
            .show(ctx, |ui| {
                let avail_w = ui.available_width();
                let avail_h = ui.available_height();
                let card_w = (avail_w - 36.0).clamp(300.0, 388.0);
                let est_card_h = if self.vault_exists { 300.0 } else { 400.0 };
                let top_pad = ((avail_h - est_card_h) * 0.42).max(16.0);

                ScrollArea::vertical().show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.add_space(top_pad);

                        Frame::new()
                            .fill(p.bg_surface)
                            .stroke(Stroke::new(1.0_f32, p.border_subtle))
                            .corner_radius(CornerRadius::same(14))
                            .inner_margin(Margin::same(28))
                            .show(ui, |ui| {
                                ui.set_width(card_w - 56.0);
                                let inner_w = ui.available_width();

                                ui.vertical_centered(|ui| {
                                    draw_app_logo(ui, self.logo_tex.as_ref(), 68.0, p);
                                    ui.add_space(10.0);
                                    ui.label(
                                        RichText::new(if self.vault_exists {
                                            "Unlock RustVault"
                                        } else {
                                            "Set Up RustVault"
                                        })
                                        .font(FontId::new(20.0, semibold_family()))
                                        .color(p.text_primary),
                                    );
                                    ui.add_space(4.0);
                                    let subtitle = if self.vault_exists {
                                        "Enter your master password to open your vault."
                                    } else {
                                        "Choose a master password to protect your vault."
                                    };
                                    ui.label(
                                        RichText::new(subtitle).size(13.0).color(p.text_muted),
                                    );
                                });

                                ui.add_space(24.0);

                                let mut submit = false;

                                ui.with_layout(Layout::top_down(Align::LEFT), |ui| {
                                    form_label(ui, "Master password", p);
                                    let input_w = (inner_w - 42.0).max(160.0);
                                    ui.horizontal(|ui| {
                                        let resp = ui.add_enabled(
                                            interactive,
                                            TextEdit::singleline(&mut self.master_input)
                                                .id(Id::new("master_pw_input"))
                                                .password(!self.show_master_input)
                                                .hint_text("Master password")
                                                .desired_width(input_w)
                                                .margin(Margin::symmetric(11, 9)),
                                        );
                                        if self.needs_master_focus && interactive {
                                            resp.request_focus();
                                            self.needs_master_focus = false;
                                        }
                                        if resp.lost_focus()
                                            && ui.input(|i| i.key_pressed(Key::Enter))
                                            && self.vault_exists
                                        {
                                            submit = true;
                                        }

                                        let eye_icon = if self.show_master_input {
                                            Icon::EyeOff
                                        } else {
                                            Icon::Eye
                                        };
                                        let eye_tip = if self.show_master_input {
                                            "Hide password"
                                        } else {
                                            "Show password"
                                        };
                                        if icon_button(
                                            ui,
                                            eye_icon,
                                            eye_tip,
                                            34.0,
                                            p.text_muted,
                                            p.bg_hover,
                                        )
                                        .clicked()
                                        {
                                            self.show_master_input = !self.show_master_input;
                                        }
                                    });

                                    if !self.vault_exists {
                                        ui.add_space(8.0);
                                        render_segmented_strength(ui, &self.master_input, p);
                                        ui.add_space(12.0);

                                        form_label(ui, "Confirm password", p);
                                        let resp = ui.add_enabled(
                                            interactive,
                                            TextEdit::singleline(&mut self.confirm_input)
                                                .password(!self.show_master_input)
                                                .hint_text("Re-enter master password")
                                                .desired_width(inner_w)
                                                .margin(Margin::symmetric(11, 9)),
                                        );
                                        if resp.lost_focus()
                                            && ui.input(|i| i.key_pressed(Key::Enter))
                                        {
                                            submit = true;
                                        }
                                    }

                                    if let Some(err) = &self.auth_error {
                                        ui.add_space(12.0);
                                        Frame::new()
                                            .fill(p.danger_soft)
                                            .corner_radius(CornerRadius::same(8))
                                            .inner_margin(Margin::symmetric(11, 8))
                                            .show(ui, |ui| {
                                                ui.set_width(ui.available_width());
                                                ui.label(
                                                    RichText::new(err).size(12.5).color(p.danger),
                                                );
                                            });
                                    }

                                    ui.add_space(18.0);

                                    if busy {
                                        Frame::new()
                                            .fill(p.accent_soft)
                                            .corner_radius(CornerRadius::same(8))
                                            .inner_margin(Margin::symmetric(12, 10))
                                            .show(ui, |ui| {
                                                ui.set_width(ui.available_width());
                                                ui.horizontal(|ui| {
                                                    ui.spinner();
                                                    let label = if self.vault_exists {
                                                        "Unlocking vault..."
                                                    } else {
                                                        "Creating encrypted vault..."
                                                    };
                                                    ui.label(
                                                        RichText::new(label)
                                                            .font(FontId::new(
                                                                13.5,
                                                                semibold_family(),
                                                            ))
                                                            .color(p.accent),
                                                    );
                                                });
                                            });
                                    } else {
                                        let btn_text = if self.vault_exists {
                                            "Unlock"
                                        } else {
                                            "Create Vault"
                                        };
                                        let primary_btn = Button::new(
                                            RichText::new(btn_text)
                                                .font(FontId::new(14.0, semibold_family()))
                                                .color(p.on_accent),
                                        )
                                        .fill(p.accent)
                                        .stroke(Stroke::NONE)
                                        .corner_radius(CornerRadius::same(8));

                                        if ui
                                            .add_sized([inner_w, 38.0], primary_btn)
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .clicked()
                                        {
                                            submit = true;
                                        }
                                    }
                                });

                                if submit && interactive {
                                    if self.vault_exists {
                                        self.attempt_unlock_vault();
                                    } else {
                                        self.attempt_create_vault();
                                    }
                                }
                            });
                    });
                });
            });
    }

    fn render_main_workspace(&mut self, ctx: &egui::Context, p: &Palette) {
        let win_w = ctx.screen_rect().width();
        let show_permanent_sidebar = win_w >= 860.0;
        if show_permanent_sidebar {
            self.drawer_open = false;
        }

        let filtered = self.filtered_entries();
        let filtered_ids: Vec<String> = filtered.iter().map(|e| e.id.clone()).collect();
        self.handle_global_shortcuts(ctx, &filtered_ids);
        if self.session.is_none() {
            return;
        }

        if show_permanent_sidebar {
            self.render_sidebar_column(ctx, p);
        }

        self.render_table_workspace(ctx, p, &filtered, !show_permanent_sidebar);

        if !show_permanent_sidebar && self.drawer_open {
            self.render_sidebar_drawer(ctx, p);
        }

        // Subtle backdrop dim whenever any popup dialog is open (clicking outside closes View/Generator/Settings)
        if self.viewing_entry_id.is_some()
            || self.editor_form.is_some()
            || self.show_generator_modal
            || self.show_settings_modal
        {
            let screen = ctx.screen_rect();
            egui::Area::new(Id::new("modal_backdrop_scrim"))
                .order(egui::Order::Middle)
                .fixed_pos(screen.min)
                .show(ctx, |ui| {
                    let resp = ui.allocate_rect(screen, Sense::click());
                    ui.painter().rect_filled(
                        screen,
                        CornerRadius::ZERO,
                        Color32::from_black_alpha(95),
                    );
                    if resp.clicked() && self.editor_form.is_none() {
                        self.viewing_entry_id = None;
                        self.reveal_preview_password = false;
                        self.confirm_delete_id = None;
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
        self.render_generator_modal(ctx, p);
        self.render_settings_modal(ctx, p);
    }

    fn render_sidebar_column(&mut self, ctx: &egui::Context, p: &Palette) {
        egui::SidePanel::left("nav_sidebar")
            .exact_width(222.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(
                Frame::new()
                    .fill(p.bg_sidebar)
                    .inner_margin(Margin::symmetric(12, 14)),
            )
            .show(ctx, |ui| {
                let panel_rect = ui.max_rect().expand2(Vec2::new(12.0, 14.0));
                self.render_sidebar_contents(ui, p, false);
                ui.painter().line_segment(
                    [panel_rect.right_top(), panel_rect.right_bottom()],
                    Stroke::new(1.0_f32, p.border_subtle),
                );
            });
    }

    fn render_sidebar_drawer(&mut self, ctx: &egui::Context, p: &Palette) {
        let screen = ctx.screen_rect();
        egui::Area::new(Id::new("drawer_scrim"))
            .order(egui::Order::Middle)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let resp = ui.allocate_rect(screen, Sense::click());
                ui.painter().rect_filled(
                    screen,
                    CornerRadius::ZERO,
                    Color32::from_black_alpha(110),
                );
                if resp.clicked() {
                    self.drawer_open = false;
                }
            });

        egui::Area::new(Id::new("drawer_surface"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(p.bg_sidebar)
                    .inner_margin(Margin::symmetric(12, 14))
                    .show(ui, |ui| {
                        ui.set_min_size(Vec2::new(234.0, screen.height() - 28.0));
                        ui.set_max_size(Vec2::new(234.0, screen.height() - 28.0));
                        self.render_sidebar_contents(ui, p, true);
                    });
            });
    }

    fn render_sidebar_contents(&mut self, ui: &mut Ui, p: &Palette, is_drawer: bool) {
        let Some(session) = &self.session else {
            return;
        };

        let total_count = session.data.entries.iter().filter(|e| !e.is_deleted()).count();
        let fav_count = session
            .data
            .entries
            .iter()
            .filter(|e| !e.is_deleted() && e.favorite)
            .count();
        let trash_count = session.data.entries.iter().filter(|e| e.is_deleted()).count();
        let categories_with_counts: Vec<(String, usize, bool)> = session
            .data
            .categories
            .iter()
            .map(|cat| {
                let count = session
                    .data
                    .entries
                    .iter()
                    .filter(|e| !e.is_deleted() && e.category.eq_ignore_ascii_case(cat))
                    .count();
                let is_default = DEFAULT_CATEGORIES
                    .iter()
                    .any(|d| d.eq_ignore_ascii_case(cat));
                (cat.clone(), count, is_default)
            })
            .collect();

        let lock_timer = self.remaining_auto_lock_short();
        let mut category_to_delete: Option<String> = None;
        let mut category_to_add: Option<String> = None;
        let mut trigger_new = false;
        let mut trigger_theme = false;
        let mut trigger_generator = false;
        let mut trigger_settings = false;
        let mut trigger_lock = false;

        ui.horizontal(|ui| {
            ui.add_space(2.0);
            draw_app_logo(ui, self.logo_tex.as_ref(), 30.0, p);
            ui.add_space(2.0);
            ui.label(
                RichText::new("RustVault")
                    .font(FontId::new(15.5, semibold_family()))
                    .color(p.text_primary),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if is_drawer {
                    if icon_button(ui, Icon::Close, "Close menu", 28.0, p.text_muted, p.bg_hover)
                        .clicked()
                    {
                        self.drawer_open = false;
                    }
                }
                let (icon, tip) = match self.theme_mode {
                    ThemeMode::Dark => (Icon::Sun, "Switch to Light theme"),
                    ThemeMode::Light => (Icon::Moon, "Switch to Dark theme"),
                };
                if icon_button(ui, icon, tip, 28.0, p.text_secondary, p.bg_hover).clicked() {
                    trigger_theme = true;
                }
            });
        });

        ui.add_space(14.0);

        let new_btn = Button::new(
            RichText::new("+ New Entry")
                .font(FontId::new(13.0, semibold_family()))
                .color(p.on_accent),
        )
        .fill(p.accent)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(8));
        if ui
            .add_sized([ui.available_width(), 34.0], new_btn)
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("Add a new password record (Ctrl+N)")
            .clicked()
        {
            trigger_new = true;
        }

        ui.add_space(14.0);

        if sidebar_nav_row(
            ui,
            "All Items",
            total_count,
            self.filter == CategoryFilter::All,
            Icon::Grid,
            if self.filter == CategoryFilter::All {
                p.accent
            } else {
                p.text_muted
            },
            p,
        ) {
            self.filter = CategoryFilter::All;
            if is_drawer {
                self.drawer_open = false;
            }
        }
        if sidebar_nav_row(
            ui,
            "Favorites",
            fav_count,
            self.filter == CategoryFilter::Favorites,
            Icon::StarFilled,
            p.star_gold,
            p,
        ) {
            self.filter = CategoryFilter::Favorites;
            if is_drawer {
                self.drawer_open = false;
            }
        }

        ui.add_space(16.0);

        ui.horizontal(|ui| {
            ui.add_space(6.0);
            ui.label(
                RichText::new("CATEGORIES")
                    .font(FontId::new(10.5, semibold_family()))
                    .color(p.text_muted),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let icon = if self.adding_category {
                    Icon::Close
                } else {
                    Icon::Plus
                };
                let tip = if self.adding_category {
                    "Cancel"
                } else {
                    "New category"
                };
                if icon_button(ui, icon, tip, 22.0, p.text_muted, p.bg_hover).clicked() {
                    self.adding_category = !self.adding_category;
                    self.needs_category_focus = self.adding_category;
                    self.new_category_name.clear();
                    self.category_error = None;
                }
            });
        });

        if self.adding_category {
            ui.add_space(6.0);
            let avail_w = ui.available_width();
            let gap = 6.0;
            let btn_w = 46.0;
            let edit_w = (avail_w - btn_w - gap).max(90.0);

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                let resp = ui.add_sized(
                    [edit_w, 28.0],
                    TextEdit::singleline(&mut self.new_category_name)
                        .hint_text("Category name...")
                        .margin(Margin::symmetric(8, 5)),
                );
                if self.needs_category_focus {
                    resp.request_focus();
                    self.needs_category_focus = false;
                }
                let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if resp.has_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                    self.adding_category = false;
                    self.new_category_name.clear();
                    self.category_error = None;
                }
                let add_btn = Button::new(
                    RichText::new("Add")
                        .font(FontId::new(12.0, semibold_family()))
                        .color(p.on_accent),
                )
                .fill(p.accent)
                .stroke(Stroke::NONE)
                .corner_radius(CornerRadius::same(6));
                if ui
                    .add_sized([btn_w, 28.0], add_btn)
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                    || enter
                {
                    category_to_add = Some(self.new_category_name.clone());
                }
            });
            if let Some(err) = &self.category_error {
                ui.add_space(2.0);
                ui.add(egui::Label::new(RichText::new(err).size(11.0).color(p.danger)).wrap());
            }
        }

        ui.add_space(4.0);

        ScrollArea::vertical()
            .id_salt(if is_drawer {
                "drawer_cats"
            } else {
                "sidebar_cats"
            })
            .max_height((ui.available_height() - 160.0).max(70.0))
            .show(ui, |ui| {
                for (cat, count, is_default) in &categories_with_counts {
                    let is_selected = self.filter == CategoryFilter::Category(cat.clone());
                    ui.horizontal(|ui| {
                        let row_w = if *is_default {
                            ui.available_width()
                        } else {
                            (ui.available_width() - 28.0).max(80.0)
                        };
                        ui.allocate_ui_with_layout(
                            Vec2::new(row_w, 32.0),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                if sidebar_nav_row(
                                    ui,
                                    cat,
                                    *count,
                                    is_selected,
                                    Icon::Folder,
                                    if is_selected { p.accent } else { p.text_muted },
                                    p,
                                ) {
                                    self.filter = CategoryFilter::Category(cat.clone());
                                    if is_drawer {
                                        self.drawer_open = false;
                                    }
                                }
                            },
                        );
                        if !is_default {
                            if icon_button(
                                ui,
                                Icon::Close,
                                "Delete custom category",
                                20.0,
                                p.text_muted,
                                p.danger_soft,
                            )
                            .clicked()
                            {
                                category_to_delete = Some(cat.clone());
                            }
                        }
                    });
                }
            });

        ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
            if sidebar_action_row(
                ui,
                "Lock Vault",
                Some(&lock_timer),
                Icon::Lock,
                p.danger,
                p.danger_soft,
                p,
            ) {
                trigger_lock = true;
            }
            if sidebar_action_row(
                ui,
                "Settings",
                None,
                Icon::Sliders,
                p.text_secondary,
                p.bg_hover,
                p,
            ) {
                trigger_settings = true;
            }
            if sidebar_action_row(
                ui,
                "Password Generator",
                None,
                Icon::Key,
                p.text_secondary,
                p.bg_hover,
                p,
            ) {
                trigger_generator = true;
            }
            ui.add_space(4.0);
            let (div_r, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
            ui.painter()
                .rect_filled(div_r, CornerRadius::ZERO, p.border_subtle);
            ui.add_space(4.0);
            let bin_selected = self.filter == CategoryFilter::RecycleBin;
            if sidebar_nav_row(
                ui,
                "Recycle Bin",
                trash_count,
                bin_selected,
                Icon::Trash,
                if bin_selected {
                    p.accent
                } else if trash_count > 0 {
                    p.danger
                } else {
                    p.text_muted
                },
                p,
            ) {
                self.filter = CategoryFilter::RecycleBin;
                self.confirm_empty_bin = false;
                if is_drawer {
                    self.drawer_open = false;
                }
            }
        });

        if trigger_theme {
            self.toggle_theme();
        }
        if trigger_new {
            self.start_new_entry();
        }
        if trigger_generator {
            self.generated_preview = generate_password(&self.generator_opts);
            self.show_generator_modal = true;
            self.drawer_open = false;
        }
        if trigger_settings {
            self.show_settings_modal = true;
            self.drawer_open = false;
        }
        if trigger_lock {
            self.lock_vault(Some("Vault locked"));
            return;
        }
        if let Some(new_cat) = category_to_add {
            if let Some(session) = &mut self.session {
                match session.data.add_category(&new_cat) {
                    Ok(created) => {
                        self.adding_category = false;
                        self.new_category_name.clear();
                        self.category_error = None;
                        self.filter = CategoryFilter::Category(created.clone());
                        if self.persist_session() {
                            self.show_toast(format!("Added '{created}'"), ToastKind::Success);
                        }
                    }
                    Err(err) => self.category_error = Some(err),
                }
            }
        }
        if let Some(del_cat) = category_to_delete {
            if let Some(session) = &mut self.session {
                match session.data.remove_category(&del_cat) {
                    Ok(()) => {
                        if self.filter == CategoryFilter::Category(del_cat.clone()) {
                            self.filter = CategoryFilter::All;
                        }
                        if self.persist_session() {
                            self.show_toast(format!("Removed '{del_cat}'"), ToastKind::Info);
                        }
                    }
                    Err(err) => self.show_toast(err, ToastKind::Error),
                }
            }
        }
    }

    fn render_table_workspace(
        &mut self,
        ctx: &egui::Context,
        p: &Palette,
        filtered: &[PasswordEntry],
        show_menu_btn: bool,
    ) {
        let is_recycle_bin = self.filter == CategoryFilter::RecycleBin;
        let now_ts = Utc::now().timestamp();
        let heading = match &self.filter {
            CategoryFilter::All => "All Items".to_string(),
            CategoryFilter::Favorites => "Favorites".to_string(),
            CategoryFilter::Category(c) => c.clone(),
            CategoryFilter::RecycleBin => "Recycle Bin".to_string(),
        };
        let current_browser = self.preferred_browser();
        let browser_options = self.installed_browsers.clone();
        let mut newly_selected_browser: Option<BrowserChoice> = None;

        // Deferred table actions
        let mut act_select: Option<String> = None;
        let mut act_view: Option<String> = None;
        let mut act_copy: Option<(String, &'static str, bool, String)> = None;
        let mut act_open_url: Option<String> = None;
        let mut act_edit: Option<PasswordEntry> = None;
        let mut act_toggle_fav: Option<String> = None;
        let mut act_trash: Option<String> = None;
        let mut act_restore: Option<String> = None;
        let mut act_delete_forever: Option<String> = None;
        let mut act_empty_bin = false;
        let mut act_sort: Option<SortColumn> = None;
        let mut act_new = false;
        let mut act_open_settings = false;

        let selected_entry_opt = self
            .selected_entry_id
            .as_ref()
            .and_then(|id| filtered.iter().find(|e| &e.id == id).cloned());

        egui::CentralPanel::default()
            .frame(Frame::new().fill(p.bg_surface).inner_margin(Margin::ZERO))
            .show(ctx, |ui| {
                // 1. Clean Top Toolbar Bar
                Frame::new()
                    .fill(p.bg_canvas)
                    .inner_margin(Margin::symmetric(16, 10))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if show_menu_btn {
                                if icon_button(
                                    ui,
                                    Icon::Menu,
                                    "Categories & Menu",
                                    30.0,
                                    p.text_secondary,
                                    p.bg_hover,
                                )
                                .clicked()
                                {
                                    self.drawer_open = !self.drawer_open;
                                }
                            }

                            ui.label(
                                RichText::new(&heading)
                                    .font(FontId::new(16.0, semibold_family()))
                                    .color(p.text_primary),
                            );
                            ui.label(
                                RichText::new(format!("{}", filtered.len()))
                                    .size(12.5)
                                    .color(p.text_muted),
                            );

                            ui.add_space(10.0);

                            // Search Box
                            let has_sel = selected_entry_opt.is_some();
                            let right_reserve = 165.0
                                + if show_menu_btn { 76.0 } else { 0.0 }
                                + if has_sel { 114.0 } else { 0.0 };
                            let search_w = (ui.available_width() - right_reserve).clamp(100.0, 310.0);
                            Frame::new()
                                .fill(p.bg_input)
                                .stroke(Stroke::new(1.0_f32, p.border_subtle))
                                .corner_radius(CornerRadius::same(7))
                                .inner_margin(Margin::symmetric(8, 5))
                                .show(ui, |ui| {
                                    ui.set_width(search_w);
                                    ui.horizontal(|ui| {
                                        let (ir, _) = ui.allocate_exact_size(
                                            Vec2::splat(14.0),
                                            Sense::hover(),
                                        );
                                        paint_icon(ui.painter(), ir, Icon::Search, p.text_muted);

                                        let edit_w = (ui.available_width()
                                            - if self.search_query.is_empty() { 40.0 } else { 20.0 })
                                        .max(50.0);
                                        let resp = ui.add(
                                            TextEdit::singleline(&mut self.search_query)
                                                .id(Id::new("table_search_input"))
                                                .frame(false)
                                                .hint_text("Search records...")
                                                .desired_width(edit_w),
                                        );
                                        if self.focus_search_requested {
                                            resp.request_focus();
                                            self.focus_search_requested = false;
                                        }

                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                if !self.search_query.is_empty() {
                                                    if icon_button(
                                                        ui,
                                                        Icon::Close,
                                                        "Clear search (Esc)",
                                                        18.0,
                                                        p.text_muted,
                                                        p.bg_hover,
                                                    )
                                                    .clicked()
                                                    {
                                                        self.search_query.clear();
                                                    }
                                                } else if search_w >= 170.0 {
                                                    Frame::new()
                                                        .fill(p.bg_elevated)
                                                        .stroke(Stroke::new(
                                                            1.0_f32,
                                                            p.border_subtle,
                                                        ))
                                                        .corner_radius(CornerRadius::same(4))
                                                        .inner_margin(Margin::symmetric(4, 1))
                                                        .show(ui, |ui| {
                                                            ui.label(
                                                                RichText::new("Ctrl+K")
                                                                    .size(10.0)
                                                                    .color(p.text_muted),
                                                            );
                                                        });
                                                }
                                            },
                                        );
                                    });
                                });

                            // Right controls: Browser Selector + Compact Add Button
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if show_menu_btn {
                                    let add_btn = Button::new(
                                        RichText::new("+ New")
                                            .font(FontId::new(12.5, semibold_family()))
                                            .color(p.on_accent),
                                    )
                                    .fill(p.accent)
                                    .stroke(Stroke::NONE)
                                    .corner_radius(CornerRadius::same(7));
                                    if ui
                                        .add_sized([64.0, 28.0], add_btn)
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .clicked()
                                    {
                                        act_new = true;
                                    }
                                }

                                let mut browser_val = current_browser.clone();
                                ComboBox::from_id_salt("toolbar_browser_picker")
                                    .selected_text(format!("Browser: {}", browser_val.short_label()))
                                    .width(134.0)
                                    .show_ui(ui, |ui| {
                                        for b in &browser_options {
                                            if ui
                                                .selectable_label(browser_val == *b, b.label())
                                                .clicked()
                                            {
                                                browser_val = b.clone();
                                                newly_selected_browser = Some(b.clone());
                                            }
                                        }
                                        if matches!(browser_val, BrowserChoice::Custom(_)) {
                                            let _ = ui.selectable_label(true, browser_val.label());
                                        }
                                        ui.separator();
                                        if ui.button("Custom browser path...").clicked() {
                                            act_open_settings = true;
                                        }
                                    });

                                if let Some(sel) = &selected_entry_opt {
                                    if is_recycle_bin {
                                        let restore_btn = Button::new(
                                            RichText::new("Restore")
                                                .font(FontId::new(12.5, semibold_family()))
                                                .color(p.on_accent),
                                        )
                                        .fill(p.accent)
                                        .stroke(Stroke::NONE)
                                        .corner_radius(CornerRadius::same(7));
                                        if ui
                                            .add(restore_btn)
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .on_hover_text("Restore selected record")
                                            .clicked()
                                        {
                                            act_restore = Some(sel.id.clone());
                                        }
                                    } else {
                                        if ui
                                            .button("Edit")
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .on_hover_text("Edit selected record")
                                            .clicked()
                                        {
                                            act_edit = Some(sel.clone());
                                        }
                                    }
                                    if ui
                                        .button("View")
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .on_hover_text("View selected record (Enter)")
                                        .clicked()
                                    {
                                        act_view = Some(sel.id.clone());
                                    }
                                }
                            });
                        });
                    });

                // Thin bottom border below toolbar
                let (tb_line, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
                ui.painter()
                    .rect_filled(tb_line, CornerRadius::ZERO, p.border_subtle);

                // Recycle Bin retention notice & Empty Bin bar
                if is_recycle_bin {
                    Frame::new()
                        .fill(p.bg_elevated)
                        .inner_margin(Margin::symmetric(16, 8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "Deleted records are kept for {RECYCLE_BIN_RETENTION_DAYS} days before automatic permanent removal."
                                    ))
                                    .size(12.0)
                                    .color(p.text_muted),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if !filtered.is_empty() {
                                        if self.confirm_empty_bin {
                                            if ui.small_button("Cancel").clicked() {
                                                self.confirm_empty_bin = false;
                                            }
                                            let confirm_btn = Button::new(
                                                RichText::new("Confirm Empty Bin")
                                                    .font(FontId::new(12.0, semibold_family()))
                                                    .color(Color32::WHITE),
                                            )
                                            .fill(p.danger)
                                            .stroke(Stroke::NONE)
                                            .corner_radius(CornerRadius::same(6));
                                            if ui
                                                .add(confirm_btn)
                                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                .clicked()
                                            {
                                                act_empty_bin = true;
                                            }
                                        } else {
                                            let empty_btn = Button::new(
                                                RichText::new("Empty Bin")
                                                    .font(FontId::new(12.0, semibold_family()))
                                                    .color(p.danger),
                                            )
                                            .fill(p.danger_soft)
                                            .stroke(Stroke::new(1.0_f32, p.danger))
                                            .corner_radius(CornerRadius::same(6));
                                            if ui
                                                .add(empty_btn)
                                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                .clicked()
                                            {
                                                self.confirm_empty_bin = true;
                                            }
                                        }
                                    }
                                });
                            });
                        });
                    let (bin_line, _) =
                        ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
                    ui.painter()
                        .rect_filled(bin_line, CornerRadius::ZERO, p.border_subtle);
                }

                // Empty vault / empty bin / no matches state
                if filtered.is_empty() {
                    ui.add_space(90.0);
                    ui.vertical_centered(|ui| {
                        if is_recycle_bin {
                            let (r, _) =
                                ui.allocate_exact_size(Vec2::splat(40.0), Sense::hover());
                            paint_icon(ui.painter(), r, Icon::Trash, p.text_muted);
                        } else {
                            draw_app_logo(ui, self.logo_tex.as_ref(), 68.0, p);
                        }
                        ui.add_space(14.0);
                        let msg = if !self.search_query.trim().is_empty() {
                            "No matching records"
                        } else if is_recycle_bin {
                            "Recycle Bin is empty"
                        } else {
                            "No saved passwords here yet"
                        };
                        ui.label(
                            RichText::new(msg)
                                .font(FontId::new(16.0, semibold_family()))
                                .color(p.text_primary),
                        );
                        ui.add_space(4.0);
                        let sub = if !self.search_query.trim().is_empty() {
                            "Try another keyword or press Esc to clear search."
                        } else if is_recycle_bin {
                            "Records you delete will stay here for 30 days in case you need to restore them."
                        } else {
                            "Add your first entry — double-click username or password to copy, or URL to open."
                        };
                        ui.label(RichText::new(sub).size(12.5).color(p.text_muted));
                        if self.search_query.trim().is_empty() && !is_recycle_bin {
                            ui.add_space(18.0);
                            let btn = Button::new(
                                RichText::new("+ Add First Entry")
                                    .font(FontId::new(13.5, semibold_family()))
                                    .color(p.on_accent),
                            )
                            .fill(p.accent)
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(8));
                            if ui
                                .add_sized([150.0, 36.0], btn)
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                act_new = true;
                            }
                        }
                    });
                    return;
                }

                // 2. Responsive Column Geometry (Title | User Name | Password | URL | Notes)
                let table_w = ui.available_width();
                let show_notes = table_w >= 680.0;
                let (w_title, w_user, w_pass, w_url, w_notes) = if show_notes {
                    let wt = (table_w * 0.25).floor();
                    let wu = (table_w * 0.20).floor();
                    let wp = (table_w * 0.13).floor().clamp(96.0, 150.0);
                    let wurl = (table_w * 0.24).floor();
                    let wn = (table_w - wt - wu - wp - wurl).max(80.0);
                    (wt, wu, wp, wurl, wn)
                } else {
                    let wt = (table_w * 0.30).floor();
                    let wu = (table_w * 0.24).floor();
                    let wp = (table_w * 0.18).floor().max(84.0);
                    let wurl = (table_w - wt - wu - wp).max(90.0);
                    (wt, wu, wp, wurl, 0.0)
                };

                // 3. Sticky Table Header Row
                let header_h = 30.0;
                let (hdr_rect, _) =
                    ui.allocate_exact_size(Vec2::new(table_w, header_h), Sense::hover());
                ui.painter()
                    .rect_filled(hdr_rect, CornerRadius::ZERO, p.bg_elevated);

                let fifth_col_label = if is_recycle_bin { "Expires" } else { "Notes" };
                let cols: Vec<(SortColumn, &str, f32)> = if show_notes {
                    vec![
                        (SortColumn::Title, "Title", w_title),
                        (SortColumn::Username, "User Name", w_user),
                        (SortColumn::Password, "Password", w_pass),
                        (SortColumn::Url, "URL", w_url),
                        (SortColumn::Notes, fifth_col_label, w_notes),
                    ]
                } else {
                    vec![
                        (SortColumn::Title, "Title", w_title),
                        (SortColumn::Username, "User Name", w_user),
                        (SortColumn::Password, "Password", w_pass),
                        (SortColumn::Url, "URL", w_url),
                    ]
                };

                let mut x = hdr_rect.left();
                for (idx, (col_kind, col_label, col_w)) in cols.iter().enumerate() {
                    let cell_rect = egui::Rect::from_min_size(
                        egui::pos2(x, hdr_rect.top()),
                        Vec2::new(*col_w, header_h),
                    );
                    let resp = ui.interact(
                        cell_rect,
                        ui.id().with("col_hdr").with(idx),
                        Sense::click(),
                    );
                    if resp.hovered() {
                        ui.painter()
                            .rect_filled(cell_rect, CornerRadius::ZERO, p.bg_hover);
                    }
                    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        act_sort = Some(*col_kind);
                    }

                    let is_sorted = self.sort_col == *col_kind;
                    let text_col = if is_sorted {
                        p.text_primary
                    } else {
                        p.text_secondary
                    };
                    let label_txt = if is_sorted {
                        if self.sort_asc {
                            format!("{col_label}  ^")
                        } else {
                            format!("{col_label}  v")
                        }
                    } else {
                        (*col_label).to_string()
                    };

                    ui.painter().text(
                        egui::pos2(cell_rect.left() + 10.0, cell_rect.center().y),
                        Align2::LEFT_CENTER,
                        label_txt,
                        FontId::new(12.0, semibold_family()),
                        text_col,
                    );

                    // Subtle vertical column separator
                    if idx + 1 < cols.len() {
                        ui.painter().line_segment(
                            [
                                egui::pos2(cell_rect.right(), hdr_rect.top() + 5.0),
                                egui::pos2(cell_rect.right(), hdr_rect.bottom() - 5.0),
                            ],
                            Stroke::new(1.0_f32, p.border_subtle),
                        );
                    }
                    x += *col_w;
                }

                ui.painter().line_segment(
                    [hdr_rect.left_bottom(), hdr_rect.right_bottom()],
                    Stroke::new(1.0_f32, p.border_subtle),
                );

                // 4. Scrollable Data Rows
                let row_h = 33.0;
                let browser_short = current_browser.short_label();

                ScrollArea::vertical()
                    .id_salt("records_table_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;

                        for (row_idx, entry) in filtered.iter().enumerate() {
                            let is_selected =
                                self.selected_entry_id.as_deref() == Some(entry.id.as_str());
                            let (row_rect, _) = ui.allocate_exact_size(
                                Vec2::new(table_w, row_h),
                                Sense::hover(),
                            );
                            let is_hovered = ui.rect_contains_pointer(row_rect);

                            let bg = if is_selected {
                                p.bg_selected
                            } else if is_hovered {
                                p.bg_hover
                            } else if row_idx % 2 == 1 {
                                p.bg_row_alt
                            } else {
                                p.bg_surface
                            };

                            ui.painter().rect_filled(row_rect, CornerRadius::ZERO, bg);
                            if is_selected {
                                // Crisp accent left indicator & subtle selection outline
                                ui.painter().rect_filled(
                                    egui::Rect::from_min_size(row_rect.min, Vec2::new(3.0, row_h)),
                                    CornerRadius::ZERO,
                                    p.accent,
                                );
                                ui.painter().line_segment(
                                    [row_rect.left_top(), row_rect.right_top()],
                                    Stroke::new(1.0_f32, p.accent_soft),
                                );
                                ui.painter().line_segment(
                                    [row_rect.left_bottom(), row_rect.right_bottom()],
                                    Stroke::new(1.0_f32, p.accent_soft),
                                );
                            }

                            let mut cx = row_rect.left();

                            // --- Cell 1: Title (Key icon + Title; double-click opens View popup) ---
                            let title_rect = egui::Rect::from_min_size(
                                egui::pos2(cx, row_rect.top()),
                                Vec2::new(w_title, row_h),
                            );
                            let title_resp = ui
                                .interact(
                                    title_rect,
                                    ui.id().with("cell_title").with(&entry.id),
                                    Sense::click(),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .on_hover_text(format!(
                                    "{} ({})\nDouble-click to view details",
                                    entry.title, entry.category
                                ));
                            if title_resp.double_clicked() {
                                act_view = Some(entry.id.clone());
                            } else if title_resp.clicked() {
                                act_select = Some(entry.id.clone());
                            }

                            let key_r = egui::Rect::from_center_size(
                                egui::pos2(title_rect.left() + 17.0, title_rect.center().y),
                                Vec2::splat(14.0),
                            );
                            let key_tint = if entry.favorite {
                                p.star_gold
                            } else {
                                p.accent
                            };
                            paint_icon(ui.painter(), key_r, Icon::Key, key_tint);

                            paint_cell_text(
                                ui,
                                title_rect.shrink2(Vec2::new(0.0, 0.0)),
                                31.0,
                                8.0,
                                &entry.title,
                                FontId::new(
                                    13.0,
                                    if is_selected {
                                        semibold_family()
                                    } else {
                                        FontFamily::Proportional
                                    },
                                ),
                                p.text_primary,
                            );
                            draw_cell_divider(ui.painter(), title_rect, p);
                            cx += w_title;

                            // --- Cell 2: User Name (double-click copies username!) ---
                            let user_rect = egui::Rect::from_min_size(
                                egui::pos2(cx, row_rect.top()),
                                Vec2::new(w_user, row_h),
                            );
                            let user_copy_key = format!("tbl_user_{}", entry.id);
                            let user_copied = self.is_recently_copied(&user_copy_key);
                            let user_tip = if entry.username.is_empty() {
                                "No username".to_string()
                            } else {
                                format!("{}\nDouble-click to copy username", entry.username)
                            };
                            let user_resp = ui
                                .interact(
                                    user_rect,
                                    ui.id().with("cell_user").with(&entry.id),
                                    Sense::click(),
                                )
                                .on_hover_cursor(if entry.username.is_empty() {
                                    egui::CursorIcon::Default
                                } else {
                                    egui::CursorIcon::PointingHand
                                })
                                .on_hover_text(user_tip);
                            if user_resp.double_clicked() {
                                act_select = Some(entry.id.clone());
                                if !entry.username.is_empty() {
                                    act_copy = Some((
                                        entry.username.clone(),
                                        "Username",
                                        false,
                                        user_copy_key,
                                    ));
                                }
                            } else if user_resp.clicked() {
                                act_select = Some(entry.id.clone());
                            }

                            let (u_text, u_col) = if user_copied {
                                ("Copied!", p.success)
                            } else {
                                (entry.username.as_str(), p.text_primary)
                            };
                            paint_cell_text(
                                ui,
                                user_rect,
                                10.0,
                                8.0,
                                u_text,
                                FontId::new(
                                    13.0,
                                    if user_copied {
                                        semibold_family()
                                    } else {
                                        FontFamily::Proportional
                                    },
                                ),
                                u_col,
                            );
                            draw_cell_divider(ui.painter(), user_rect, p);
                            cx += w_user;

                            // --- Cell 3: Password (double-click copies password!) ---
                            let pass_rect = egui::Rect::from_min_size(
                                egui::pos2(cx, row_rect.top()),
                                Vec2::new(w_pass, row_h),
                            );
                            let pass_copy_key = format!("tbl_pass_{}", entry.id);
                            let pass_copied = self.is_recently_copied(&pass_copy_key);
                            let pass_resp = ui
                                .interact(
                                    pass_rect,
                                    ui.id().with("cell_pass").with(&entry.id),
                                    Sense::click(),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .on_hover_text("Double-click to copy password");
                            if pass_resp.double_clicked() {
                                act_select = Some(entry.id.clone());
                                act_copy = Some((
                                    entry.password.clone(),
                                    "Password",
                                    true,
                                    pass_copy_key,
                                ));
                            } else if pass_resp.clicked() {
                                act_select = Some(entry.id.clone());
                            }

                            let (pw_text, pw_col, pw_font) = if pass_copied {
                                (
                                    "Copied!",
                                    p.success,
                                    FontId::new(12.5, semibold_family()),
                                )
                            } else {
                                (
                                    "••••••••",
                                    p.text_secondary,
                                    FontId::new(14.0, FontFamily::Monospace),
                                )
                            };
                            paint_cell_text(ui, pass_rect, 10.0, 8.0, pw_text, pw_font, pw_col);
                            draw_cell_divider(ui.painter(), pass_rect, p);
                            cx += w_pass;

                            // --- Cell 4: URL (double-click opens in selected browser!) ---
                            let url_rect = egui::Rect::from_min_size(
                                egui::pos2(cx, row_rect.top()),
                                Vec2::new(w_url, row_h),
                            );
                            let url_tip = if entry.url.is_empty() {
                                "No URL".to_string()
                            } else {
                                format!(
                                    "{}\nDouble-click to open in {}",
                                    entry.url, browser_short
                                )
                            };
                            let url_resp = ui
                                .interact(
                                    url_rect,
                                    ui.id().with("cell_url").with(&entry.id),
                                    Sense::click(),
                                )
                                .on_hover_cursor(if entry.url.is_empty() {
                                    egui::CursorIcon::Default
                                } else {
                                    egui::CursorIcon::PointingHand
                                })
                                .on_hover_text(url_tip);
                            if url_resp.double_clicked() {
                                act_select = Some(entry.id.clone());
                                if !entry.url.is_empty() {
                                    act_open_url = Some(entry.url.clone());
                                }
                            } else if url_resp.clicked() {
                                act_select = Some(entry.id.clone());
                            }

                            paint_cell_text(
                                ui,
                                url_rect,
                                10.0,
                                8.0,
                                &entry.url,
                                FontId::new(13.0, FontFamily::Proportional),
                                p.accent,
                            );
                            if show_notes {
                                draw_cell_divider(ui.painter(), url_rect, p);
                            }
                            cx += w_url;

                            // --- Cell 5: Notes (or Expires countdown in Recycle Bin) ---
                            let mut notes_resp_opt = None;
                            if show_notes {
                                let notes_rect = egui::Rect::from_min_size(
                                    egui::pos2(cx, row_rect.top()),
                                    Vec2::new(w_notes, row_h),
                                );
                                let (cell_text, cell_color, cell_tip) = if is_recycle_bin {
                                    let days = entry.days_until_purge(now_ts);
                                    let txt = if days <= 1 {
                                        "Expires today".to_string()
                                    } else {
                                        format!("{days}d left")
                                    };
                                    let col = if days <= 1 {
                                        p.danger
                                    } else if days <= 5 {
                                        p.warning
                                    } else {
                                        p.text_muted
                                    };
                                    let tip = format!(
                                        "Auto-deletes permanently in {days} day(s)\nDouble-click to view or restore"
                                    );
                                    (txt, col, tip)
                                } else {
                                    let single_line =
                                        entry.notes.replace('\r', "").replace('\n', "  ");
                                    let tip = if entry.notes.trim().is_empty() {
                                        "Double-click to view details".to_string()
                                    } else {
                                        format!("{}\nDouble-click to view details", entry.notes)
                                    };
                                    (single_line, p.text_muted, tip)
                                };
                                let notes_resp = ui
                                    .interact(
                                        notes_rect,
                                        ui.id().with("cell_notes").with(&entry.id),
                                        Sense::click(),
                                    )
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .on_hover_text(cell_tip);
                                if notes_resp.double_clicked() {
                                    act_view = Some(entry.id.clone());
                                } else if notes_resp.clicked() {
                                    act_select = Some(entry.id.clone());
                                }

                                paint_cell_text(
                                    ui,
                                    notes_rect,
                                    10.0,
                                    8.0,
                                    &cell_text,
                                    FontId::new(12.5, FontFamily::Proportional),
                                    cell_color,
                                );
                                notes_resp_opt = Some(notes_resp);
                            }

                            // Subtle row bottom hairline
                            ui.painter().line_segment(
                                [row_rect.left_bottom(), row_rect.right_bottom()],
                                Stroke::new(1.0_f32, mul_alpha(p.border_subtle, 0.55)),
                            );

                            // Right-click context menu on any cell in the row
                            let mut attach_menu = |resp: egui::Response| {
                                resp.context_menu(|ui| {
                                    if !entry.username.is_empty()
                                        && ui.button("Copy User Name").clicked()
                                    {
                                        act_copy = Some((
                                            entry.username.clone(),
                                            "Username",
                                            false,
                                            format!("ctx_u_{}", entry.id),
                                        ));
                                        ui.close_menu();
                                    }
                                    if ui.button("Copy Password").clicked() {
                                        act_copy = Some((
                                            entry.password.clone(),
                                            "Password",
                                            true,
                                            format!("ctx_p_{}", entry.id),
                                        ));
                                        ui.close_menu();
                                    }
                                    if !entry.url.is_empty()
                                        && ui
                                            .button(format!("Open URL in {browser_short}"))
                                            .clicked()
                                    {
                                        act_open_url = Some(entry.url.clone());
                                        ui.close_menu();
                                    }
                                    ui.separator();
                                    if is_recycle_bin {
                                        if ui
                                            .button(
                                                RichText::new("Restore Record").color(p.accent),
                                            )
                                            .clicked()
                                        {
                                            act_restore = Some(entry.id.clone());
                                            ui.close_menu();
                                        }
                                        if ui.button("View Details").clicked() {
                                            act_view = Some(entry.id.clone());
                                            ui.close_menu();
                                        }
                                        ui.separator();
                                        if ui
                                            .button(
                                                RichText::new("Delete Permanently").color(p.danger),
                                            )
                                            .clicked()
                                        {
                                            act_delete_forever = Some(entry.id.clone());
                                            ui.close_menu();
                                        }
                                    } else {
                                        if ui.button("View Details").clicked() {
                                            act_view = Some(entry.id.clone());
                                            ui.close_menu();
                                        }
                                        if ui.button("Edit Entry").clicked() {
                                            act_edit = Some(entry.clone());
                                            ui.close_menu();
                                        }
                                        let fav_lbl = if entry.favorite {
                                            "Remove from Favorites"
                                        } else {
                                            "Add to Favorites"
                                        };
                                        if ui.button(fav_lbl).clicked() {
                                            act_toggle_fav = Some(entry.id.clone());
                                            ui.close_menu();
                                        }
                                        if ui
                                            .button(
                                                RichText::new("Move to Recycle Bin")
                                                    .color(p.danger),
                                            )
                                            .clicked()
                                        {
                                            act_trash = Some(entry.id.clone());
                                            ui.close_menu();
                                        }
                                    }
                                });
                            };
                            attach_menu(title_resp);
                            attach_menu(user_resp);
                            attach_menu(pass_resp);
                            attach_menu(url_resp);
                            if let Some(nr) = notes_resp_opt {
                                attach_menu(nr);
                            }
                        }
                    });
            });

        // Apply deferred actions
        if act_new {
            self.start_new_entry();
        }
        if act_open_settings {
            self.show_settings_modal = true;
        }
        if let Some(b) = newly_selected_browser {
            self.set_preferred_browser(b);
        }
        if let Some(col) = act_sort {
            self.toggle_sort(col);
        }
        if let Some(id) = act_select {
            if self.selected_entry_id.as_deref() != Some(id.as_str()) {
                self.selected_entry_id = Some(id);
                self.reveal_preview_password = false;
                self.confirm_delete_id = None;
            }
        }
        if let Some((text, label, is_secret, key)) = act_copy {
            self.copy_to_clipboard(&text, label, is_secret, Some(key));
        }
        if let Some(url) = act_open_url {
            self.open_url(&url);
        }
        if let Some(id) = act_view {
            self.open_view_entry(id);
        }
        if let Some(entry) = act_edit {
            self.start_edit_entry(&entry);
        }
        if let Some(id) = act_toggle_fav {
            if let Some(session) = &mut self.session {
                if let Some(e) = session.data.entries.iter_mut().find(|e| e.id == id) {
                    e.favorite = !e.favorite;
                    e.touch();
                }
                self.persist_session();
            }
        }
        if let Some(id) = act_trash {
            let moved = self
                .session
                .as_mut()
                .is_some_and(|s| s.data.move_to_trash(&id));
            if moved {
                if self.selected_entry_id.as_deref() == Some(id.as_str()) {
                    self.selected_entry_id = None;
                }
                if self.persist_session() {
                    self.show_toast("Moved to Recycle Bin (kept 30 days)", ToastKind::Info);
                }
            }
        }
        if let Some(id) = act_restore {
            let restored = self
                .session
                .as_mut()
                .is_some_and(|s| s.data.restore_from_trash(&id));
            if restored {
                if self.selected_entry_id.as_deref() == Some(id.as_str()) {
                    self.selected_entry_id = None;
                }
                if self.persist_session() {
                    self.show_toast("Record restored", ToastKind::Success);
                }
            }
        }
        if let Some(id) = act_delete_forever {
            self.open_view_entry(id.clone());
            self.confirm_delete_id = Some(id);
        }
        if act_empty_bin {
            let count = self
                .session
                .as_mut()
                .map(|s| s.data.empty_trash())
                .unwrap_or(0);
            self.confirm_empty_bin = false;
            self.selected_entry_id = None;
            if count > 0 && self.persist_session() {
                self.show_toast(
                    format!("Permanently deleted {count} item(s)"),
                    ToastKind::Info,
                );
            }
        }
    }

    /// Clean centered popup dialog for viewing a saved record's full details.
    fn render_view_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(view_id) = self.viewing_entry_id.clone() else {
            return;
        };

        let entry = self
            .session
            .as_ref()
            .and_then(|s| s.data.entries.iter().find(|e| e.id == view_id).cloned());

        let Some(entry) = entry else {
            self.viewing_entry_id = None;
            return;
        };

        let browser_short = self.preferred_browser().short_label();
        let is_trashed = entry.is_deleted();
        let days_left = entry.days_until_purge(Utc::now().timestamp());
        let mut open = true;
        let mut close_clicked = false;
        let mut act_copy: Option<(String, &'static str, bool, String)> = None;
        let mut act_open_url: Option<String> = None;
        let mut act_edit = false;
        let mut act_toggle_fav = false;
        let mut act_move_to_trash = false;
        let mut act_restore = false;
        let mut act_confirm_delete_forever = false;

        let modal_w = (ctx.screen_rect().width() - 32.0).clamp(320.0, 480.0);
        let modal_h = (ctx.screen_rect().height() - 56.0).clamp(340.0, 520.0);

        egui::Window::new(&entry.title)
            .id(Id::new("view_entry_modal"))
            .order(egui::Order::Foreground)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(modal_w, modal_h))
            .show(ctx, |ui| {
                ScrollArea::vertical().show(ui, |ui| {
                    // Header strip: Category badge + Favorite toggle
                    ui.horizontal(|ui| {
                        Frame::new()
                            .fill(p.bg_elevated)
                            .stroke(Stroke::new(1.0_f32, p.border_subtle))
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(Margin::symmetric(9, 4))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(&entry.category)
                                        .font(FontId::new(11.5, semibold_family()))
                                        .color(p.text_secondary),
                                );
                            });

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let star_icon = if entry.favorite {
                                Icon::StarFilled
                            } else {
                                Icon::Star
                            };
                            let star_col = if entry.favorite {
                                p.star_gold
                            } else {
                                p.text_muted
                            };
                            if icon_button(
                                ui,
                                star_icon,
                                if entry.favorite {
                                    "Remove from Favorites"
                                } else {
                                    "Add to Favorites"
                                },
                                28.0,
                                star_col,
                                p.bg_hover,
                            )
                            .clicked()
                            {
                                act_toggle_fav = true;
                            }
                        });
                    });

                    // Recycle Bin status notice when viewing a trashed item
                    if is_trashed {
                        ui.add_space(10.0);
                        Frame::new()
                            .fill(p.bg_elevated)
                            .stroke(Stroke::new(1.0_f32, p.warning))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::symmetric(12, 8))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                let txt = if days_left <= 1 {
                                    "In Recycle Bin — permanently deletes today".to_string()
                                } else {
                                    format!(
                                        "In Recycle Bin — {days_left} days left before permanent deletion"
                                    )
                                };
                                ui.label(RichText::new(txt).size(12.0).color(p.warning));
                            });
                    }

                    // Inline permanent delete confirmation banner (for trashed items)
                    if self.confirm_delete_id.as_deref() == Some(entry.id.as_str()) {
                        ui.add_space(10.0);
                        Frame::new()
                            .fill(p.danger_soft)
                            .corner_radius(CornerRadius::same(9))
                            .inner_margin(Margin::symmetric(12, 10))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("Delete permanently? This cannot be undone.")
                                            .font(FontId::new(12.0, semibold_family()))
                                            .color(p.danger),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if ui.small_button("Cancel").clicked() {
                                            self.confirm_delete_id = None;
                                        }
                                        let del_btn = Button::new(
                                            RichText::new("Delete Forever")
                                                .font(FontId::new(12.0, semibold_family()))
                                                .color(Color32::WHITE),
                                        )
                                        .fill(p.danger)
                                        .stroke(Stroke::NONE)
                                        .corner_radius(CornerRadius::same(6));
                                        if ui.add(del_btn).clicked() {
                                            act_confirm_delete_forever = true;
                                        }
                                    });
                                });
                            });
                    }

                    ui.add_space(12.0);

                    // Grouped inset credential fields
                    Frame::new()
                        .fill(p.bg_elevated)
                        .stroke(Stroke::new(1.0_f32, p.border_subtle))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(14, 12))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());

                            // Username
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("USER NAME")
                                        .font(FontId::new(10.5, semibold_family()))
                                        .color(p.text_muted),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if !entry.username.is_empty() {
                                        let key = format!("view_u_{}", entry.id);
                                        let copied = self.is_recently_copied(&key);
                                        let lbl = if copied { "Copied" } else { "Copy" };
                                        if ui
                                            .small_button(RichText::new(lbl).color(if copied {
                                                p.success
                                            } else {
                                                p.text_primary
                                            }))
                                            .clicked()
                                        {
                                            act_copy = Some((
                                                entry.username.clone(),
                                                "Username",
                                                false,
                                                key,
                                            ));
                                        }
                                    }
                                });
                            });
                            ui.add(
                                egui::Label::new(
                                    RichText::new(if entry.username.is_empty() {
                                        "Not set"
                                    } else {
                                        &entry.username
                                    })
                                    .size(14.0)
                                    .color(if entry.username.is_empty() {
                                        p.text_muted
                                    } else {
                                        p.text_primary
                                    }),
                                )
                                .wrap(),
                            );

                            subtle_divider(ui, p);

                            // Password
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("PASSWORD")
                                        .font(FontId::new(10.5, semibold_family()))
                                        .color(p.text_muted),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let key = format!("view_p_{}", entry.id);
                                    let copied = self.is_recently_copied(&key);
                                    let lbl = if copied { "Copied" } else { "Copy" };
                                    if ui
                                        .small_button(RichText::new(lbl).color(if copied {
                                            p.success
                                        } else {
                                            p.text_primary
                                        }))
                                        .clicked()
                                    {
                                        act_copy =
                                            Some((entry.password.clone(), "Password", true, key));
                                    }
                                    let eye = if self.reveal_preview_password {
                                        Icon::EyeOff
                                    } else {
                                        Icon::Eye
                                    };
                                    if icon_button(
                                        ui,
                                        eye,
                                        if self.reveal_preview_password {
                                            "Hide password"
                                        } else {
                                            "Reveal password"
                                        },
                                        24.0,
                                        p.text_secondary,
                                        p.bg_hover,
                                    )
                                    .clicked()
                                    {
                                        self.reveal_preview_password =
                                            !self.reveal_preview_password;
                                    }
                                });
                            });
                            if self.reveal_preview_password {
                                ui.add(
                                    egui::Label::new(colorized_password_job(&entry.password, p))
                                        .wrap(),
                                );
                            } else {
                                let dots =
                                    "•".repeat(entry.password.chars().count().clamp(8, 22));
                                ui.label(RichText::new(dots).size(15.0).color(p.text_primary));
                            }
                            ui.add_space(8.0);
                            render_segmented_strength(ui, &entry.password, p);

                            subtle_divider(ui, p);

                            // URL
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("URL")
                                        .font(FontId::new(10.5, semibold_family()))
                                        .color(p.text_muted),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if !entry.url.is_empty() {
                                        if ui
                                            .small_button(format!("Open ({browser_short})"))
                                            .clicked()
                                        {
                                            act_open_url = Some(entry.url.clone());
                                        }
                                        let key = format!("view_url_{}", entry.id);
                                        let copied = self.is_recently_copied(&key);
                                        let lbl = if copied { "Copied" } else { "Copy" };
                                        if ui
                                            .small_button(RichText::new(lbl).color(if copied {
                                                p.success
                                            } else {
                                                p.text_primary
                                            }))
                                            .clicked()
                                        {
                                            act_copy =
                                                Some((entry.url.clone(), "URL", false, key));
                                        }
                                    }
                                });
                            });
                            let url_resp = ui.add(
                                egui::Label::new(
                                    RichText::new(if entry.url.is_empty() {
                                        "Not set"
                                    } else {
                                        &entry.url
                                    })
                                    .size(13.5)
                                    .color(if entry.url.is_empty() {
                                        p.text_muted
                                    } else {
                                        p.accent
                                    }),
                                )
                                .wrap()
                                .sense(if entry.url.is_empty() {
                                    Sense::hover()
                                } else {
                                    Sense::click()
                                }),
                            );
                            if !entry.url.is_empty()
                                && url_resp
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .clicked()
                            {
                                act_open_url = Some(entry.url.clone());
                            }
                        });

                    if !entry.notes.trim().is_empty() {
                        ui.add_space(10.0);
                        Frame::new()
                            .fill(p.bg_elevated)
                            .stroke(Stroke::new(1.0_f32, p.border_subtle))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(Margin::symmetric(14, 12))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(
                                    RichText::new("NOTES")
                                        .font(FontId::new(10.5, semibold_family()))
                                        .color(p.text_muted),
                                );
                                ui.add_space(4.0);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&entry.notes)
                                            .size(13.0)
                                            .color(p.text_secondary),
                                    )
                                    .wrap(),
                                );
                            });
                    }

                    ui.add_space(12.0);
                    ui.label(
                        RichText::new(format!(
                            "Updated {}   •   Created {}",
                            entry.updated_at, entry.created_at
                        ))
                        .size(11.0)
                        .color(p.text_muted),
                    );

                    ui.add_space(16.0);
                    ui.horizontal(|ui| {
                        if is_trashed {
                            let restore_btn = Button::new(
                                RichText::new("Restore")
                                    .font(FontId::new(13.0, semibold_family()))
                                    .color(p.on_accent),
                            )
                            .fill(p.accent)
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(7));
                            if ui
                                .add_sized([92.0, 33.0], restore_btn)
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                act_restore = true;
                            }
                        } else {
                            let edit_btn = Button::new(
                                RichText::new("Edit")
                                    .font(FontId::new(13.0, semibold_family()))
                                    .color(p.on_accent),
                            )
                            .fill(p.accent)
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(7));
                            if ui
                                .add_sized([86.0, 33.0], edit_btn)
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                act_edit = true;
                            }
                        }

                        if ui
                            .add_sized([76.0, 33.0], Button::new("Close"))
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            close_clicked = true;
                        }

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if is_trashed {
                                let del_btn = Button::new(
                                    RichText::new("Delete Forever")
                                        .font(FontId::new(12.5, semibold_family()))
                                        .color(p.danger),
                                )
                                .fill(p.danger_soft)
                                .stroke(Stroke::new(1.0_f32, p.danger))
                                .corner_radius(CornerRadius::same(7));
                                if ui
                                    .add_sized([116.0, 33.0], del_btn)
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    self.confirm_delete_id = Some(entry.id.clone());
                                }
                            } else if icon_button(
                                ui,
                                Icon::Trash,
                                "Move to Recycle Bin (kept 30 days)",
                                32.0,
                                p.danger,
                                p.danger_soft,
                            )
                            .clicked()
                            {
                                act_move_to_trash = true;
                            }
                        });
                    });
                });
            });

        if !open || close_clicked {
            self.viewing_entry_id = None;
            self.reveal_preview_password = false;
            self.confirm_delete_id = None;
        }
        if let Some((text, label, is_secret, key)) = act_copy {
            self.copy_to_clipboard(&text, label, is_secret, Some(key));
        }
        if let Some(url) = act_open_url {
            self.open_url(&url);
        }
        if act_edit {
            self.start_edit_entry(&entry);
        }
        if act_toggle_fav && !is_trashed {
            if let Some(session) = &mut self.session {
                if let Some(e) = session.data.entries.iter_mut().find(|e| e.id == entry.id) {
                    e.favorite = !e.favorite;
                    e.touch();
                }
                self.persist_session();
            }
        }
        if act_move_to_trash {
            let moved = self
                .session
                .as_mut()
                .is_some_and(|s| s.data.move_to_trash(&entry.id));
            if moved {
                self.viewing_entry_id = None;
                self.selected_entry_id = None;
                self.confirm_delete_id = None;
                if self.persist_session() {
                    self.show_toast("Moved to Recycle Bin (kept 30 days)", ToastKind::Info);
                }
            }
        }
        if act_restore {
            let restored = self
                .session
                .as_mut()
                .is_some_and(|s| s.data.restore_from_trash(&entry.id));
            if restored {
                self.viewing_entry_id = None;
                self.selected_entry_id = None;
                self.confirm_delete_id = None;
                if self.persist_session() {
                    self.show_toast("Record restored", ToastKind::Success);
                }
            }
        }
        if act_confirm_delete_forever {
            let deleted = self
                .session
                .as_mut()
                .is_some_and(|s| s.data.permanently_delete(&entry.id));
            self.confirm_delete_id = None;
            self.viewing_entry_id = None;
            self.selected_entry_id = None;
            if deleted && self.persist_session() {
                self.show_toast("Record permanently deleted", ToastKind::Info);
            }
        }
    }

    fn render_editor_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        if self.editor_form.is_none() {
            return;
        }

        let categories: Vec<String> = self
            .session
            .as_ref()
            .map(|s| s.data.categories.clone())
            .unwrap_or_default();

        let title_str = self
            .editor_form
            .as_ref()
            .map(|f| {
                if f.editing_id.is_some() {
                    "Edit Entry"
                } else {
                    "New Entry"
                }
            })
            .unwrap_or("Entry");

        let mut open = true;
        let mut save_form = false;
        let mut cancel_form = false;

        let modal_w = (ctx.screen_rect().width() - 32.0).clamp(320.0, 480.0);
        let modal_h = (ctx.screen_rect().height() - 48.0).clamp(380.0, 560.0);

        egui::Window::new(title_str)
            .order(egui::Order::Foreground)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(modal_w, modal_h))
            .show(ctx, |ui| {
                let Some(form) = &mut self.editor_form else {
                    return;
                };
                ScrollArea::vertical().show(ui, |ui| {
                    let field_w = ui.available_width();

                    form_label(ui, "Title", p);
                    let title_resp = ui.add(
                        TextEdit::singleline(&mut form.title)
                            .hint_text("e.g. GitHub, Gmail, Server Admin")
                            .desired_width(field_w)
                            .margin(Margin::symmetric(10, 8)),
                    );
                    if form.needs_title_focus {
                        title_resp.request_focus();
                        form.needs_title_focus = false;
                    }
                    ui.add_space(10.0);

                    form_label(ui, "Category", p);
                    ComboBox::from_id_salt("modal_entry_category_combo")
                        .selected_text(&form.category)
                        .width(field_w)
                        .show_ui(ui, |ui| {
                            for cat in &categories {
                                ui.selectable_value(&mut form.category, cat.clone(), cat);
                            }
                        });
                    ui.add_space(10.0);

                    form_label(ui, "User Name", p);
                    ui.add(
                        TextEdit::singleline(&mut form.username)
                            .hint_text("name@example.com")
                            .desired_width(field_w)
                            .margin(Margin::symmetric(10, 8)),
                    );
                    ui.add_space(10.0);

                    form_label(ui, "Password", p);
                    ui.horizontal(|ui| {
                        let pw_w = (field_w - 76.0).max(120.0);
                        ui.add(
                            TextEdit::singleline(&mut form.password)
                                .password(!form.show_password)
                                .hint_text("Enter or generate a password")
                                .desired_width(pw_w)
                                .margin(Margin::symmetric(10, 8)),
                        );
                        let eye = if form.show_password {
                            Icon::EyeOff
                        } else {
                            Icon::Eye
                        };
                        if icon_button(
                            ui,
                            eye,
                            if form.show_password { "Hide" } else { "Show" },
                            32.0,
                            p.text_secondary,
                            p.bg_hover,
                        )
                        .clicked()
                        {
                            form.show_password = !form.show_password;
                        }
                        if icon_button(
                            ui,
                            Icon::Refresh,
                            "Generate strong password",
                            32.0,
                            p.accent,
                            p.accent_soft,
                        )
                        .clicked()
                        {
                            form.password = generate_password(&self.generator_opts);
                            form.show_password = true;
                        }
                    });
                    ui.add_space(6.0);
                    render_segmented_strength(ui, &form.password, p);

                    ui.add_space(2.0);
                    let toggle_lbl = if form.show_inline_generator {
                        "Hide generator options"
                    } else {
                        "Generator options"
                    };
                    if ui
                        .add(
                            Button::new(RichText::new(toggle_lbl).size(12.0).color(p.accent))
                                .frame(false),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        form.show_inline_generator = !form.show_inline_generator;
                    }

                    if form.show_inline_generator {
                        Frame::new()
                            .fill(p.bg_elevated)
                            .stroke(Stroke::new(1.0_f32, p.border_subtle))
                            .corner_radius(CornerRadius::same(9))
                            .inner_margin(Margin::same(11))
                            .show(ui, |ui| {
                                if render_generator_controls(ui, &mut self.generator_opts) {
                                    form.password = generate_password(&self.generator_opts);
                                    form.show_password = true;
                                }
                            });
                    }

                    ui.add_space(10.0);

                    form_label(ui, "URL", p);
                    ui.add(
                        TextEdit::singleline(&mut form.url)
                            .hint_text("https://example.com")
                            .desired_width(field_w)
                            .margin(Margin::symmetric(10, 8)),
                    );
                    ui.add_space(10.0);

                    form_label(ui, "Notes", p);
                    ui.add(
                        TextEdit::multiline(&mut form.notes)
                            .hint_text("Recovery codes, server ports, or notes...")
                            .desired_rows(3)
                            .desired_width(field_w)
                            .margin(Margin::symmetric(10, 8)),
                    );
                    ui.add_space(10.0);

                    ui.checkbox(&mut form.favorite, "Pin to Favorites");

                    if let Some(err) = &form.error {
                        ui.add_space(8.0);
                        ui.label(RichText::new(err).size(12.5).color(p.danger));
                    }

                    ui.add_space(16.0);
                    ui.horizontal(|ui| {
                        let save_btn = Button::new(
                            RichText::new("Save Entry")
                                .font(FontId::new(13.5, semibold_family()))
                                .color(p.on_accent),
                        )
                        .fill(p.accent)
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::same(8));
                        if ui
                            .add_sized([110.0, 35.0], save_btn)
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text("Save (Ctrl+S)")
                            .clicked()
                        {
                            save_form = true;
                        }
                        if ui
                            .add_sized([84.0, 35.0], Button::new("Cancel"))
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            cancel_form = true;
                        }
                    });
                });
            });

        if !open || cancel_form {
            self.close_editor();
        } else if save_form {
            self.commit_entry_form();
        }
    }

    fn commit_entry_form(&mut self) {
        let Some(form) = &mut self.editor_form else {
            return;
        };

        let title = form.title.trim().to_string();
        if title.is_empty() {
            form.error = Some("Please enter a title.".to_string());
            return;
        }
        if form.password.is_empty() {
            form.error = Some("Please enter or generate a password.".to_string());
            return;
        }

        let username = form.username.trim().to_string();
        let password = form.password.clone();
        let url = form.url.trim().to_string();
        let category = if form.category.trim().is_empty() {
            "Personal".to_string()
        } else {
            form.category.trim().to_string()
        };
        let notes = form.notes.clone();
        let favorite = form.favorite;
        let editing_id = form.editing_id.clone();

        let saved_id = if let Some(session) = &mut self.session {
            if let Some(id) = editing_id {
                if let Some(existing) = session.data.entries.iter_mut().find(|e| e.id == id) {
                    existing.title = title;
                    existing.username = username;
                    existing.password = password;
                    existing.url = url;
                    existing.category = category;
                    existing.notes = notes;
                    existing.favorite = favorite;
                    existing.touch();
                }
                id
            } else {
                let entry = PasswordEntry::new(
                    title, username, password, url, category, notes, favorite,
                );
                let id = entry.id.clone();
                session.data.entries.push(entry);
                id
            }
        } else {
            return;
        };

        self.close_editor();
        self.selected_entry_id = Some(saved_id);
        self.reveal_preview_password = false;

        if self.persist_session() {
            self.show_toast("Saved", ToastKind::Success);
        }
    }

    fn render_generator_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.show_generator_modal {
            return;
        }

        let mut open = self.show_generator_modal;
        let mut copy_pwd: Option<String> = None;
        let modal_w = (ctx.screen_rect().width() - 32.0).clamp(300.0, 410.0);

        egui::Window::new("Password Generator")
            .order(egui::Order::Foreground)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(modal_w, 300.0))
            .show(ctx, |ui| {
                Frame::new()
                    .fill(p.bg_input)
                    .stroke(Stroke::new(1.0_f32, p.border_subtle))
                    .corner_radius(CornerRadius::same(9))
                    .inner_margin(Margin::symmetric(14, 12))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(
                            egui::Label::new(colorized_password_job(&self.generated_preview, p))
                                .wrap(),
                        );
                    });

                ui.add_space(10.0);
                render_segmented_strength(ui, &self.generated_preview, p);
                ui.add_space(14.0);

                ui.horizontal(|ui| {
                    let copy_btn = Button::new(
                        RichText::new("Copy Password")
                            .font(FontId::new(13.0, semibold_family()))
                            .color(p.on_accent),
                    )
                    .fill(p.accent)
                    .stroke(Stroke::NONE)
                    .corner_radius(CornerRadius::same(7));
                    if ui
                        .add_sized([138.0, 34.0], copy_btn)
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        copy_pwd = Some(self.generated_preview.clone());
                    }
                    if ui
                        .add_sized([108.0, 34.0], Button::new("Regenerate"))
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        self.generated_preview = generate_password(&self.generator_opts);
                    }
                });

                subtle_divider(ui, p);

                if render_generator_controls(ui, &mut self.generator_opts) {
                    self.generated_preview = generate_password(&self.generator_opts);
                }
            });

        self.show_generator_modal = open;
        if let Some(pwd) = copy_pwd {
            self.copy_to_clipboard(&pwd, "Password", true, Some("gen_modal".to_string()));
        }
    }

    fn render_settings_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.show_settings_modal {
            return;
        }

        let mut open = self.show_settings_modal;
        let busy_rekey = self.pending_rekey.is_some();
        let current_timeout = self
            .session
            .as_ref()
            .map(|s| s.data.settings.auto_lock_minutes)
            .unwrap_or(5);
        let mut new_timeout = current_timeout;
        let mut new_theme = self.theme_mode;
        let current_browser = self.preferred_browser();
        let browser_options = self.installed_browsers.clone();
        let mut picked_browser: Option<BrowserChoice> = None;
        let mut trigger_save_custom_browser = false;
        let mut trigger_clear_clipboard = false;
        let mut trigger_copy_path = false;
        let mut trigger_change_pw = false;

        let modal_w = (ctx.screen_rect().width() - 32.0).clamp(320.0, 450.0);
        let modal_h = (ctx.screen_rect().height() - 56.0).clamp(360.0, 540.0);

        egui::Window::new("Settings")
            .order(egui::Order::Foreground)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(modal_w, modal_h))
            .show(ctx, |ui| {
                ScrollArea::vertical().show(ui, |ui| {
                    section_heading(ui, "Appearance", p);
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut new_theme, ThemeMode::Dark, "Dark");
                        ui.selectable_value(&mut new_theme, ThemeMode::Light, "Light");
                    });

                    subtle_divider(ui, p);

                    section_heading(ui, "Browser for Opening URLs", p);
                    ui.label(
                        RichText::new("Double-clicking any URL cell opens it in this browser.")
                            .size(12.0)
                            .color(p.text_muted),
                    );
                    ui.add_space(6.0);
                    let w = ui.available_width();
                    ComboBox::from_id_salt("settings_browser_combo")
                        .selected_text(current_browser.label())
                        .width(w)
                        .show_ui(ui, |ui| {
                            for b in &browser_options {
                                if ui
                                    .selectable_label(current_browser == *b, b.label())
                                    .clicked()
                                {
                                    picked_browser = Some(b.clone());
                                }
                            }
                            let is_custom = matches!(current_browser, BrowserChoice::Custom(_));
                            if ui.selectable_label(is_custom, "Custom executable...").clicked() {
                                picked_browser =
                                    Some(BrowserChoice::Custom(self.custom_browser_input.clone()));
                            }
                        });

                    if matches!(current_browser, BrowserChoice::Custom(_)) {
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.add(
                                TextEdit::singleline(&mut self.custom_browser_input)
                                    .hint_text(r"C:\Path\To\browser.exe")
                                    .desired_width((w - 64.0).max(140.0))
                                    .margin(Margin::symmetric(8, 6)),
                            );
                            if ui.button("Apply").clicked() {
                                trigger_save_custom_browser = true;
                            }
                        });
                    }

                    subtle_divider(ui, p);

                    section_heading(ui, "Security", p);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Auto-lock after inactivity")
                                .size(13.0)
                                .color(p.text_secondary),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let timeout_label = |m: u32| -> &'static str {
                                match m {
                                    0 => "Never",
                                    1 => "1 min",
                                    5 => "5 min",
                                    10 => "10 min",
                                    15 => "15 min",
                                    30 => "30 min",
                                    _ => "Custom",
                                }
                            };
                            ComboBox::from_id_salt("auto_lock_combo")
                                .selected_text(timeout_label(new_timeout))
                                .width(110.0)
                                .show_ui(ui, |ui| {
                                    for &opt in &[1u32, 5, 10, 15, 30, 0] {
                                        ui.selectable_value(
                                            &mut new_timeout,
                                            opt,
                                            timeout_label(opt),
                                        );
                                    }
                                });
                        });
                    });

                    ui.add_space(8.0);
                    if ui.button("Clear Clipboard").clicked() {
                        trigger_clear_clipboard = true;
                    }

                    subtle_divider(ui, p);

                    section_heading(ui, "Change Master Password", p);
                    ui.add_enabled(
                        !busy_rekey,
                        TextEdit::singleline(&mut self.change_pw_form.current)
                            .password(!self.change_pw_form.show_passwords)
                            .hint_text("Current master password")
                            .desired_width(w)
                            .margin(Margin::symmetric(10, 7)),
                    );
                    ui.add_space(6.0);
                    ui.add_enabled(
                        !busy_rekey,
                        TextEdit::singleline(&mut self.change_pw_form.new_pass)
                            .password(!self.change_pw_form.show_passwords)
                            .hint_text("New master password")
                            .desired_width(w)
                            .margin(Margin::symmetric(10, 7)),
                    );
                    if !self.change_pw_form.new_pass.is_empty() {
                        ui.add_space(5.0);
                        render_segmented_strength(ui, &self.change_pw_form.new_pass, p);
                    }
                    ui.add_space(6.0);
                    ui.add_enabled(
                        !busy_rekey,
                        TextEdit::singleline(&mut self.change_pw_form.confirm)
                            .password(!self.change_pw_form.show_passwords)
                            .hint_text("Confirm new password")
                            .desired_width(w)
                            .margin(Margin::symmetric(10, 7)),
                    );
                    ui.add_space(6.0);
                    ui.checkbox(&mut self.change_pw_form.show_passwords, "Show passwords");

                    if let Some(err) = &self.change_pw_form.error {
                        ui.add_space(4.0);
                        ui.label(RichText::new(err).size(12.0).color(p.danger));
                    }

                    ui.add_space(8.0);
                    if busy_rekey {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(
                                RichText::new("Re-encrypting vault...")
                                    .size(13.0)
                                    .color(p.accent),
                            );
                        });
                    } else {
                        let update_btn = Button::new(
                            RichText::new("Update Master Password")
                                .font(FontId::new(13.0, semibold_family()))
                                .color(p.on_accent),
                        )
                        .fill(p.accent)
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::same(7));
                        if ui
                            .add(update_btn)
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            trigger_change_pw = true;
                        }
                    }

                    subtle_divider(ui, p);

                    section_heading(ui, "Vault File", p);
                    ui.label(
                        RichText::new("Encrypted with AES-256-GCM + Argon2id")
                            .size(12.0)
                            .color(p.text_muted),
                    );
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(self.vault_path.display().to_string())
                                .size(11.5)
                                .monospace()
                                .color(p.text_secondary),
                        );
                        if ui.small_button("Copy Path").clicked() {
                            trigger_copy_path = true;
                        }
                    });
                });
            });

        self.show_settings_modal = open;
        if !open && !busy_rekey {
            self.change_pw_form.clear_secure();
        }

        if new_theme != self.theme_mode {
            self.theme_mode = new_theme;
            if let Some(session) = &mut self.session {
                session.data.settings.theme = new_theme;
            }
            self.persist_session();
        }
        if let Some(b) = picked_browser {
            self.set_preferred_browser(b);
        }
        if trigger_save_custom_browser {
            let trimmed = self.custom_browser_input.trim().to_string();
            self.set_preferred_browser(BrowserChoice::Custom(trimmed));
        }
        if new_timeout != current_timeout {
            if let Some(session) = &mut self.session {
                session.data.settings.auto_lock_minutes = new_timeout;
            }
            self.last_activity = Instant::now();
            if self.persist_session() {
                self.show_toast("Auto-lock updated", ToastKind::Success);
            }
        }
        if trigger_clear_clipboard {
            self.clear_clipboard(true);
        }
        if trigger_copy_path {
            let path_str = self.vault_path.display().to_string();
            self.copy_to_clipboard(&path_str, "Vault path", false, None);
        }
        if trigger_change_pw && !busy_rekey {
            self.handle_change_master_password();
        }
    }

    fn handle_change_master_password(&mut self) {
        if self.change_pw_form.new_pass.chars().count() < 6 {
            self.change_pw_form.error =
                Some("New master password must be at least 6 characters.".to_string());
            return;
        }
        if self.change_pw_form.new_pass != self.change_pw_form.confirm {
            self.change_pw_form.error = Some("New passwords do not match.".to_string());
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

    fn render_splash_overlay(&mut self, ctx: &egui::Context, p: &Palette) {
        const LOAD_DURATION_SECS: f32 = 1.45;
        const FADE_DURATION_SECS: f32 = 0.30;
        const TOTAL_DURATION_SECS: f32 = LOAD_DURATION_SECS + FADE_DURATION_SECS;

        let Some(splash) = &mut self.splash else {
            return;
        };

        let elapsed = splash.started_at.elapsed().as_secs_f32();
        let skip = ctx.input(|i| {
            i.key_pressed(Key::Escape)
                || i.key_pressed(Key::Space)
                || i.key_pressed(Key::Enter)
        });

        if elapsed >= TOTAL_DURATION_SECS || skip {
            self.vault_exists = self.vault_path.exists();
            self.splash = None;
            self.needs_master_focus = true;
            return;
        }

        if !splash.checked_vault && elapsed >= LOAD_DURATION_SECS * 0.40 {
            self.vault_exists = self.vault_path.exists();
            splash.checked_vault = true;
        }

        let raw_t = (elapsed / LOAD_DURATION_SECS).clamp(0.0, 1.0);
        let progress = 1.0 - (1.0 - raw_t).powi(3);

        let fade_in = (elapsed / 0.22).clamp(0.0, 1.0);
        let fade_out = if elapsed > LOAD_DURATION_SECS {
            1.0 - ((elapsed - LOAD_DURATION_SECS) / FADE_DURATION_SECS).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let overlay_alpha = fade_out;
        let content_alpha = fade_in * fade_out;

        let stage_text = if progress < 0.36 {
            "Initializing vault engine..."
        } else if progress < 0.76 {
            "Checking encrypted storage..."
        } else if progress < 0.98 {
            "Preparing secure workspace..."
        } else {
            "Ready"
        };

        let screen = ctx.screen_rect();

        egui::Area::new(Id::new("startup_splash_overlay"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (rect, _) = ui.allocate_exact_size(screen.size(), Sense::click());
                let painter = ui.painter();

                painter.rect_filled(rect, CornerRadius::ZERO, mul_alpha(p.bg_canvas, overlay_alpha));

                let center = rect.center();
                let pulse = (elapsed * 3.2).sin() * 0.5 + 0.5;
                let emblem_center = egui::pos2(center.x, center.y - 58.0);
                let ring_r = 48.0 + pulse * 6.0;
                painter.circle_filled(
                    emblem_center,
                    ring_r + 14.0,
                    mul_alpha(p.accent, 0.06 * content_alpha),
                );
                painter.circle_stroke(
                    emblem_center,
                    ring_r,
                    Stroke::new(
                        1.2_f32,
                        mul_alpha(p.accent, (0.18 + 0.14 * pulse) * content_alpha),
                    ),
                );

                let mark_rect = egui::Rect::from_center_size(emblem_center, Vec2::splat(86.0));
                paint_app_logo(painter, mark_rect, self.logo_tex.as_ref(), content_alpha, p);

                painter.text(
                    egui::pos2(center.x, center.y + 12.0),
                    Align2::CENTER_CENTER,
                    "RustVault",
                    FontId::new(24.0, semibold_family()),
                    mul_alpha(p.text_primary, content_alpha),
                );
                painter.text(
                    egui::pos2(center.x, center.y + 37.0),
                    Align2::CENTER_CENTER,
                    "Encrypted Password Vault",
                    FontId::new(13.0, FontFamily::Proportional),
                    mul_alpha(p.text_muted, content_alpha),
                );

                let bar_w = (screen.width() - 80.0).clamp(180.0, 248.0);
                let bar_h = 4.0;
                let bar_rect = egui::Rect::from_center_size(
                    egui::pos2(center.x, center.y + 72.0),
                    Vec2::new(bar_w, bar_h),
                );
                painter.rect_filled(
                    bar_rect,
                    CornerRadius::same(2),
                    mul_alpha(p.border_subtle, content_alpha),
                );

                let fill_w = (bar_w * progress).max(6.0);
                let fill_rect = egui::Rect::from_min_size(bar_rect.min, Vec2::new(fill_w, bar_h));
                painter.rect_filled(
                    fill_rect,
                    CornerRadius::same(2),
                    mul_alpha(p.accent, content_alpha),
                );

                let meta_y = bar_rect.bottom() + 14.0;
                painter.text(
                    egui::pos2(bar_rect.left(), meta_y),
                    Align2::LEFT_CENTER,
                    stage_text,
                    FontId::new(11.5, FontFamily::Proportional),
                    mul_alpha(p.text_muted, content_alpha),
                );
                let pct = format!("{:.0}%", (progress * 100.0).round());
                painter.text(
                    egui::pos2(bar_rect.right(), meta_y),
                    Align2::RIGHT_CENTER,
                    pct,
                    FontId::new(11.5, FontFamily::Monospace),
                    mul_alpha(p.text_secondary, content_alpha),
                );
            });

        ctx.request_repaint();
    }

    fn render_toast(&mut self, ctx: &egui::Context, p: &Palette) {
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
        if Instant::now() >= toast.expires_at {
            self.toast = None;
            return;
        }

        let (accent_dot, text_col) = match toast.kind {
            ToastKind::Success => (p.success, p.text_primary),
            ToastKind::Info => (p.accent, p.text_primary),
            ToastKind::Error => (p.danger, p.danger),
        };

        egui::Area::new(Id::new("toast_overlay"))
            .anchor(Align2::RIGHT_BOTTOM, Vec2::new(-18.0, -18.0))
            .order(egui::Order::Tooltip)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(p.bg_surface)
                    .stroke(Stroke::new(1.0_f32, p.border_strong))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::symmetric(13, 9))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (dot_r, _) =
                                ui.allocate_exact_size(Vec2::splat(7.0), Sense::hover());
                            ui.painter().circle_filled(dot_r.center(), 3.5, accent_dot);
                            ui.label(
                                RichText::new(&toast.message)
                                    .font(FontId::new(12.5, semibold_family()))
                                    .color(text_col),
                            );
                        });
                    });
            });

        ctx.request_repaint_after(Duration::from_millis(200));
    }
}

impl eframe::App for PasswordManagerApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_background_tasks(ctx);
        self.track_inactivity(ctx);
        let palette = self.ensure_theme(ctx);

        if self.session.is_none() {
            self.render_lock_screen(ctx, &palette);
        } else {
            self.render_main_workspace(ctx, &palette);
        }

        self.render_splash_overlay(ctx, &palette);
        self.render_toast(ctx, &palette);
    }
}

/// Paints single-line ellipsized text cleanly inside a table cell without ever overflowing.
fn paint_cell_text(
    ui: &Ui,
    cell_rect: egui::Rect,
    pad_left: f32,
    pad_right: f32,
    text: &str,
    font: FontId,
    color: Color32,
) {
    if text.is_empty() {
        return;
    }
    let max_w = (cell_rect.width() - pad_left - pad_right).max(8.0);
    let mut job = LayoutJob::single_section(
        text.to_owned(),
        TextFormat {
            font_id: font,
            color,
            ..Default::default()
        },
    );
    job.wrap = egui::text::TextWrapping {
        max_width: max_w,
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    let galley = ui.fonts(|f| f.layout_job(job));
    let y = cell_rect.center().y - galley.size().y * 0.5;
    let clip = ui.painter().with_clip_rect(cell_rect);
    clip.galley(egui::pos2(cell_rect.left() + pad_left, y), galley, color);
}

fn draw_cell_divider(painter: &egui::Painter, rect: egui::Rect, p: &Palette) {
    painter.line_segment(
        [
            egui::pos2(rect.right(), rect.top()),
            egui::pos2(rect.right(), rect.bottom()),
        ],
        Stroke::new(1.0_f32, mul_alpha(p.border_subtle, 0.55)),
    );
}

fn mul_alpha(color: Color32, factor: f32) -> Color32 {
    let f = factor.clamp(0.0, 1.0);
    Color32::from_rgba_unmultiplied(
        color.r(),
        color.g(),
        color.b(),
        ((color.a() as f32) * f).round() as u8,
    )
}

fn form_label(ui: &mut Ui, text: &str, p: &Palette) {
    ui.label(
        RichText::new(text)
            .font(FontId::new(12.0, semibold_family()))
            .color(p.text_secondary),
    );
    ui.add_space(3.0);
}

fn section_heading(ui: &mut Ui, text: &str, p: &Palette) {
    ui.label(
        RichText::new(text)
            .font(FontId::new(13.5, semibold_family()))
            .color(p.text_primary),
    );
    ui.add_space(6.0);
}

fn subtle_divider(ui: &mut Ui, p: &Palette) {
    ui.add_space(12.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::ZERO, p.border_subtle);
    ui.add_space(12.0);
}

fn sidebar_nav_row(
    ui: &mut Ui,
    label: &str,
    count: usize,
    selected: bool,
    icon: Icon,
    icon_tint: Color32,
    p: &Palette,
) -> bool {
    let row_w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(row_w, 32.0), Sense::click());

    let fill = if selected {
        p.bg_selected
    } else if resp.hovered() {
        p.bg_hover
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, CornerRadius::same(7), fill);

    let text_col = if selected { p.accent } else { p.text_secondary };
    let inner = rect.shrink2(Vec2::new(9.0, 4.0));
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::left_to_right(Align::Center)),
    );
    child.horizontal(|ui| {
        let (ir, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
        paint_icon(ui.painter(), ir, icon, icon_tint);
        ui.add_space(2.0);
        ui.label(
            RichText::new(label)
                .font(FontId::new(
                    13.0,
                    if selected {
                        semibold_family()
                    } else {
                        FontFamily::Proportional
                    },
                ))
                .color(text_col),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(count.to_string())
                    .size(11.5)
                    .color(if selected { p.accent } else { p.text_muted }),
            );
        });
    });

    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

fn sidebar_action_row(
    ui: &mut Ui,
    label: &str,
    trailing: Option<&str>,
    icon: Icon,
    tint: Color32,
    hover_bg: Color32,
    p: &Palette,
) -> bool {
    let row_w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(row_w, 30.0), Sense::click());

    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(7), hover_bg);
    }

    let inner = rect.shrink2(Vec2::new(9.0, 4.0));
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::left_to_right(Align::Center)),
    );
    child.horizontal(|ui| {
        let (ir, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
        paint_icon(ui.painter(), ir, icon, tint);
        ui.add_space(2.0);
        ui.label(RichText::new(label).size(12.5).color(tint));
        if let Some(right_text) = trailing {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(right_text)
                        .size(11.0)
                        .monospace()
                        .color(p.text_muted),
                );
            });
        }
    });

    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

fn render_segmented_strength(ui: &mut Ui, password: &str, p: &Palette) {
    let info = evaluate_strength(password);
    let active_segments = match info.level {
        StrengthLevel::Empty => 0,
        StrengthLevel::VeryWeak => 1,
        StrengthLevel::Weak => 1,
        StrengthLevel::Fair => 2,
        StrengthLevel::Strong => 3,
        StrengthLevel::VeryStrong => 4,
    };
    let color = p.strength_color(info.level);

    ui.horizontal(|ui| {
        let gap = 4.0;
        let seg_total = (ui.available_width() - 88.0).clamp(80.0, 210.0);
        let seg_w = (seg_total - gap * 3.0) / 4.0;

        for i in 0..4 {
            let (rect, _) = ui.allocate_exact_size(Vec2::new(seg_w, 4.5), Sense::hover());
            let fill = if i < active_segments {
                color
            } else {
                p.border_subtle
            };
            ui.painter().rect_filled(rect, CornerRadius::same(2), fill);
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let lbl = if password.is_empty() { "" } else { info.label };
            let resp = ui.label(
                RichText::new(lbl)
                    .font(FontId::new(11.5, semibold_family()))
                    .color(color),
            );
            if !password.is_empty() {
                resp.on_hover_text(format!("Estimated ~{:.0} bits of entropy", info.entropy_bits));
            }
        });
    });
}

fn colorized_password_job(password: &str, p: &Palette) -> LayoutJob {
    let mut job = LayoutJob::default();
    let font = FontId::new(13.5, FontFamily::Monospace);

    for ch in password.chars() {
        let color = if ch.is_ascii_digit() {
            p.pwd_digit
        } else if ch.is_ascii_alphabetic() {
            p.text_primary
        } else {
            p.pwd_symbol
        };
        let mut buf = [0u8; 4];
        job.append(
            ch.encode_utf8(&mut buf),
            0.0,
            TextFormat {
                font_id: font.clone(),
                color,
                ..Default::default()
            },
        );
    }
    job
}

fn render_generator_controls(ui: &mut Ui, opts: &mut GeneratorOptions) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!("Length: {}", opts.length))
                .font(FontId::new(13.0, semibold_family())),
        );
        if ui.add(egui::Slider::new(&mut opts.length, 8..=64)).changed() {
            changed = true;
        }
    });
    ui.add_space(4.0);

    ui.columns(2, |cols| {
        if cols[0].checkbox(&mut opts.lowercase, "a–z").changed() {
            changed = true;
        }
        if cols[0].checkbox(&mut opts.uppercase, "A–Z").changed() {
            changed = true;
        }
        if cols[1].checkbox(&mut opts.digits, "0–9").changed() {
            changed = true;
        }
        if cols[1].checkbox(&mut opts.symbols, "!@#$").changed() {
            changed = true;
        }
    });

    if ui
        .checkbox(&mut opts.exclude_ambiguous, "Exclude ambiguous (0, O, 1, l, I)")
        .changed()
    {
        changed = true;
    }

    if !opts.lowercase && !opts.uppercase && !opts.digits && !opts.symbols {
        opts.lowercase = true;
        changed = true;
    }

    changed
}
