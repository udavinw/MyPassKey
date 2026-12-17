//! App chrome: the top bar (brand, global search, vault actions) and the bottom
//! security status bar (encryption badge, auto-lock and clipboard countdowns).

use egui::{
    Align, Align2, Color32, CornerRadius, FontFamily, FontId, Frame, Id, Layout, Margin, Rect,
    RichText, Sense, Shape, Stroke, TextEdit, Ui, Vec2,
};
use mypasskey::model::ThemeMode;
use mypasskey::password_gen::generate_password;

use crate::icons::{draw_app_logo, icon_button, paint_icon, Icon};
use crate::os_security::CaptureProtectionStatus;
use crate::system_tray::{HotkeyStatus, SystemTrayHost};
use crate::theme::{bold_family, semibold_family, Palette, RADIUS_MD};

use super::widgets::{mul_alpha, text_width, Btn};
use super::PasswordManagerApp;

impl PasswordManagerApp {
    pub(super) fn render_top_nav_bar(
        &mut self,
        ctx: &egui::Context,
        p: &Palette,
        show_menu_btn: bool,
    ) {
        let win_w = ctx.screen_rect().width();
        let wide = win_w >= 1280.0;
        let compact = win_w < 720.0;

        let mut trigger_import = false;
        let mut trigger_export = false;
        let mut trigger_settings = false;
        let mut trigger_theme = false;
        let mut trigger_lock = false;
        let mut trigger_new = false;
        let mut trigger_generator = false;

        egui::TopBottomPanel::top("app_top_nav")
            .show_separator_line(false)
            .exact_height(56.0)
            .frame(
                Frame::new()
                    .fill(p.bg_sidebar)
                    .inner_margin(Margin::symmetric(14, 10)),
            )
            .show(ctx, |ui| {
                let panel_rect = ui.max_rect().expand2(Vec2::new(14.0, 10.0));
                let bar = ui.max_rect();

                // -- Left: brand -------------------------------------------
                let mut left_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(bar)
                        .layout(Layout::left_to_right(Align::Center)),
                );
                left_ui.spacing_mut().item_spacing.x = 9.0;
                if show_menu_btn
                    && icon_button(
                        &mut left_ui,
                        Icon::Menu,
                        "Categories & filters",
                        32.0,
                        p.text_secondary,
                        p.bg_hover,
                    )
                    .clicked()
                {
                    self.drawer_open = !self.drawer_open;
                }
                draw_app_logo(&mut left_ui, self.logo_tex.as_ref(), 28.0, p);
                if !compact {
                    left_ui.label(
                        RichText::new("MyPassKey")
                            .font(FontId::new(15.5, bold_family()))
                            .color(p.text_primary),
                    );
                }
                let left_edge = left_ui.min_rect().right();

                // -- Right: actions ----------------------------------------
                let mut right_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(bar)
                        .layout(Layout::right_to_left(Align::Center)),
                );
                right_ui.spacing_mut().item_spacing.x = 4.0;
                {
                    let ui = &mut right_ui;
                    let new_label = if compact { "" } else { "New item" };
                    if Btn::primary(new_label)
                        .icon(Icon::Plus)
                        .tooltip("Add a new item (Ctrl+N)")
                        .show(ui, p)
                        .clicked()
                    {
                        trigger_new = true;
                    }
                    ui.add_space(4.0);
                    if Btn::secondary(if compact { "" } else { "Lock" })
                        .icon(Icon::Lock)
                        .tooltip("Lock vault now (Ctrl+L)")
                        .show(ui, p)
                        .clicked()
                    {
                        trigger_lock = true;
                    }
                    vertical_sep(ui, p);

                    let (theme_icon, theme_tip) = match self.theme_mode {
                        ThemeMode::Dark => (Icon::Sun, "Switch to light theme"),
                        ThemeMode::Light => (Icon::Moon, "Switch to dark theme"),
                    };
                    if icon_button(
                        ui,
                        theme_icon,
                        theme_tip,
                        34.0,
                        p.text_secondary,
                        p.bg_hover,
                    )
                    .clicked()
                    {
                        trigger_theme = true;
                    }
                    if nav_action(
                        ui,
                        p,
                        Icon::Sliders,
                        "Settings",
                        wide,
                        self.show_settings_modal,
                    ) {
                        trigger_settings = true;
                    }
                    if !compact {
                        if nav_action(
                            ui,
                            p,
                            Icon::Export,
                            "Export",
                            wide,
                            self.export_modal.is_some(),
                        ) {
                            trigger_export = true;
                        }
                        if nav_action(
                            ui,
                            p,
                            Icon::Import,
                            "Import",
                            wide,
                            self.import_modal.is_some(),
                        ) {
                            trigger_import = true;
                        }
                        if nav_action(
                            ui,
                            p,
                            Icon::Key,
                            "Generator",
                            wide,
                            self.show_generator_modal,
                        ) {
                            trigger_generator = true;
                        }
                    }
                }
                let right_edge = right_ui.min_rect().left();

                // -- Centre: global search ---------------------------------
                let free_span = (right_edge - left_edge - 32.0).max(120.0);
                let search_w = (bar.width() * 0.40).clamp(240.0, 520.0).min(free_span);
                let ideal_left = bar.center().x - search_w * 0.5;
                let min_left = left_edge + 16.0;
                let max_left = (right_edge - 16.0 - search_w).max(min_left);
                let search_rect = Rect::from_min_size(
                    egui::pos2(ideal_left.clamp(min_left, max_left), bar.center().y - 18.0),
                    Vec2::new(search_w, 36.0),
                );
                self.render_search_field(ui, p, search_rect);

                ui.painter().line_segment(
                    [panel_rect.left_bottom(), panel_rect.right_bottom()],
                    Stroke::new(1.0_f32, p.border_subtle),
                );
            });

        if trigger_theme {
            self.toggle_theme();
        }
        if trigger_new {
            self.search_dropdown_open = false;
            self.start_new_entry();
        }
        if trigger_generator {
            self.drawer_open = false;
            self.generated_preview = generate_password(&self.generator_opts);
            self.show_generator_modal = true;
        }
        if trigger_import {
            self.drawer_open = false;
            self.start_import_dialog();
        }
        if trigger_export {
            self.drawer_open = false;
            self.start_export_dialog();
        }
        if trigger_settings {
            self.drawer_open = false;
            self.show_settings_modal = true;
            if !self.hello_availability.is_available() {
                self.refresh_hello_availability();
            }
        }
        if trigger_lock {
            self.lock_vault(Some("Vault locked"));
        }
    }

    fn render_search_field(&mut self, ui: &mut Ui, p: &Palette, search_rect: Rect) {
        self.search_bar_rect = Some(search_rect);
        let bg_idx = ui.painter().add(Shape::Noop);

        let inner = search_rect.shrink2(Vec2::new(12.0, 0.0));
        let mut search_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(inner)
                .layout(Layout::left_to_right(Align::Center)),
        );
        let (ir, _) = search_ui.allocate_exact_size(Vec2::splat(15.0), Sense::hover());
        search_ui.add_space(2.0);

        let show_hint_cap = self.search_query.is_empty() && search_rect.width() >= 260.0;
        let right_pad = if !self.search_query.is_empty() {
            26.0
        } else if show_hint_cap {
            56.0
        } else {
            4.0
        };
        let edit_w = (search_ui.available_width() - right_pad).max(60.0);
        let resp = search_ui.add(
            TextEdit::singleline(&mut self.search_query)
                .id(Id::new("global_search_input"))
                .frame(false)
                .hint_text(RichText::new("Search vault").color(p.text_muted))
                .desired_width(edit_w)
                .vertical_align(Align::Center),
        );
        if self.focus_search_requested {
            resp.request_focus();
            self.focus_search_requested = false;
        }
        if resp.changed() {
            self.search_highlight_idx = 0;
            self.search_dropdown_open = !self.search_query.trim().is_empty();
        } else if resp.gained_focus() && !self.search_query.trim().is_empty() {
            self.search_dropdown_open = true;
        }

        let focused = resp.has_focus() || self.search_dropdown_open;
        paint_icon(
            ui.painter(),
            ir,
            Icon::Search,
            if focused { p.accent_text } else { p.text_muted },
        );

        search_ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if !self.search_query.is_empty() {
                if icon_button(
                    ui,
                    Icon::Close,
                    "Clear search (Esc)",
                    22.0,
                    p.text_muted,
                    p.bg_hover,
                )
                .clicked()
                {
                    self.search_query.clear();
                    self.search_dropdown_open = false;
                    self.search_highlight_idx = 0;
                }
            } else if show_hint_cap {
                let font = FontId::new(10.5, semibold_family());
                let w = text_width(ui, "Ctrl K", font.clone()) + 12.0;
                let (r, _) = ui.allocate_exact_size(Vec2::new(w, 20.0), Sense::hover());
                ui.painter().rect(
                    r,
                    CornerRadius::same(5),
                    p.bg_elevated,
                    Stroke::new(1.0_f32, p.border_strong),
                    egui::StrokeKind::Inside,
                );
                ui.painter().text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    "Ctrl K",
                    font,
                    p.text_muted,
                );
            }
        });

        let hovered = ui.rect_contains_pointer(search_rect);
        let mut shapes = Vec::with_capacity(3);
        if focused {
            shapes.push(Shape::rect_filled(
                search_rect.expand(3.0),
                CornerRadius::same(RADIUS_MD + 3),
                mul_alpha(p.accent, 0.16),
            ));
        }
        shapes.push(Shape::rect_filled(
            search_rect,
            CornerRadius::same(RADIUS_MD),
            p.bg_input,
        ));
        shapes.push(Shape::rect_stroke(
            search_rect,
            CornerRadius::same(RADIUS_MD),
            Stroke::new(
                if focused { 1.5_f32 } else { 1.0_f32 },
                if focused {
                    p.accent
                } else if hovered {
                    p.border_strong
                } else {
                    p.border_subtle
                },
            ),
            egui::StrokeKind::Inside,
        ));
        ui.painter().set(bg_idx, Shape::Vec(shapes));
    }

    pub(super) fn render_status_bar(&mut self, ctx: &egui::Context, p: &Palette) {
        let vault_name = self
            .vault_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("vault.mpk")
            .to_owned();
        let vault_full_path = self.vault_path.display().to_string();
        let lock_timer = self.remaining_auto_lock_short();
        let clip_remaining = self.clipboard_clear_remaining();
        let narrow = ctx.screen_rect().width() < 760.0;
        let capture_supported = CaptureProtectionStatus::is_supported_platform();
        let capture_active = self.capture_protection_status.is_active();
        let tray_supported = SystemTrayHost::is_supported_platform();
        let hotkey_status = self.hotkey_status();
        let mut trigger_clear_clip = false;
        let mut trigger_toggle_capture = false;
        let mut trigger_quick_search = false;

        egui::TopBottomPanel::bottom("security_status_bar")
            .show_separator_line(false)
            .exact_height(30.0)
            .frame(
                Frame::new()
                    .fill(p.bg_sidebar)
                    .inner_margin(Margin::symmetric(14, 0)),
            )
            .show(ctx, |ui| {
                let rect = ui.max_rect().expand2(Vec2::new(14.0, 0.0));
                ui.painter().line_segment(
                    [rect.left_top(), rect.right_top()],
                    Stroke::new(1.0_f32, p.border_subtle),
                );
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let (ir, _) = ui.allocate_exact_size(Vec2::splat(13.0), Sense::hover());
                    paint_icon(ui.painter(), ir, Icon::ShieldCheck, p.success);
                    ui.label(
                        RichText::new(if narrow {
                            "Encrypted"
                        } else {
                            "Encrypted locally"
                        })
                        .font(FontId::new(11.5, semibold_family()))
                        .color(p.success),
                    )
                    .on_hover_text(
                        "Your vault is sealed with AES-256-GCM using a key derived from your \
                         master password with Argon2id. It never leaves this device.",
                    );
                    if !narrow {
                        status_text(ui, p, "AES-256-GCM  ·  Argon2id");
                    }
                    status_dot(ui, p);
                    let (fr, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                    paint_icon(ui.painter(), fr, Icon::Folder, p.text_muted);
                    ui.add(
                        egui::Label::new(
                            RichText::new(&vault_name)
                                .size(11.5)
                                .color(p.text_secondary),
                        )
                        .truncate(),
                    )
                    .on_hover_text(&vault_full_path);

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let lock_txt = if lock_timer == "Off" {
                            "Auto-lock off".to_owned()
                        } else {
                            format!("Auto-lock in {lock_timer}")
                        };
                        ui.label(
                            RichText::new(lock_txt)
                                .font(FontId::new(11.5, FontFamily::Monospace))
                                .color(p.text_secondary),
                        )
                        .on_hover_text("Locks automatically after inactivity — change in Settings");
                        let (cr, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                        paint_icon(ui.painter(), cr, Icon::Clock, p.text_muted);

                        if tray_supported && !narrow {
                            status_dot(ui, p);
                            let (qs_label, qs_col, qs_tip) = match hotkey_status {
                                HotkeyStatus::Active(hk) => (
                                    format!("Quick Search ({})", hk.label()),
                                    p.text_secondary,
                                    "Click or press the global hotkey anywhere to summon the Quick-Search & Copy overlay.",
                                ),
                                HotkeyStatus::Conflict(hk) => (
                                    format!("Hotkey conflict ({})", hk.label()),
                                    p.warning,
                                    "Another app is using this shortcut — change it in Settings, or click here to open Quick Search.",
                                ),
                                _ => (
                                    "Quick Search".to_owned(),
                                    p.text_muted,
                                    "Click to open the Quick-Search & Copy overlay (enable global hotkey in Settings).",
                                ),
                            };
                            let resp = ui
                                .add(
                                    egui::Label::new(
                                        RichText::new(qs_label)
                                            .font(FontId::new(11.5, semibold_family()))
                                            .color(qs_col),
                                    )
                                    .sense(Sense::click()),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .on_hover_text(qs_tip);
                            if resp.clicked() {
                                trigger_quick_search = true;
                            }
                            let (qir, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                            paint_icon(ui.painter(), qir, Icon::Search, qs_col);
                        }

                        if capture_supported {
                            status_dot(ui, p);
                            let (cap_icon, cap_label, cap_color, cap_tip) = if capture_active {
                                (
                                    Icon::EyeOff,
                                    if narrow { "Hidden" } else { "Capture blocked" },
                                    p.success,
                                    "Screen-capture protection is ON (SetWindowDisplayAffinity) — \
                                     window is hidden from screenshots & screen sharing. Click to disable.",
                                )
                            } else {
                                (
                                    Icon::Eye,
                                    if narrow { "Visible" } else { "Capture allowed" },
                                    p.warning,
                                    "Screen-capture protection is OFF — window may be captured by \
                                     screenshots or screen sharing. Click to enable.",
                                )
                            };
                            let resp = ui
                                .add(
                                    egui::Label::new(
                                        RichText::new(cap_label)
                                            .font(FontId::new(11.5, semibold_family()))
                                            .color(cap_color),
                                    )
                                    .sense(Sense::click()),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .on_hover_text(cap_tip);
                            if resp.clicked() {
                                trigger_toggle_capture = true;
                            }
                            let (sr, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                            paint_icon(ui.painter(), sr, cap_icon, cap_color);
                        }

                        if let Some(secs) = clip_remaining {
                            status_dot(ui, p);
                            let resp = ui
                                .add(
                                    egui::Label::new(
                                        RichText::new(format!("Clipboard clears in {secs}s"))
                                            .font(FontId::new(11.5, semibold_family()))
                                            .color(p.warning),
                                    )
                                    .sense(Sense::click()),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .on_hover_text("Click to clear the clipboard now");
                            if resp.clicked() {
                                trigger_clear_clip = true;
                            }
                            let (cr, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                            paint_icon(ui.painter(), cr, Icon::Clipboard, p.warning);
                        }
                    });
                });
            });

        if trigger_clear_clip {
            self.clear_clipboard(true);
        }
        if trigger_toggle_capture {
            self.set_screen_capture_protection_enabled(!self.screen_capture_protection, true);
        }
        if trigger_quick_search {
            self.open_quick_search(ctx, None);
        }
    }
}

fn status_text(ui: &mut Ui, p: &Palette, text: &str) {
    ui.label(RichText::new(text).size(11.5).color(p.text_muted));
}

fn status_dot(ui: &mut Ui, p: &Palette) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(10.0, 10.0), Sense::hover());
    ui.painter().circle_filled(r.center(), 1.5, p.border_strong);
}

fn vertical_sep(ui: &mut Ui, p: &Palette) {
    let (sep, _) = ui.allocate_exact_size(Vec2::new(13.0, 22.0), Sense::hover());
    ui.painter().line_segment(
        [
            egui::pos2(sep.center().x, sep.top()),
            egui::pos2(sep.center().x, sep.bottom()),
        ],
        Stroke::new(1.0_f32, p.border_subtle),
    );
}

/// Top-bar action: icon-only on medium windows, icon + label on wide ones.
fn nav_action(
    ui: &mut Ui,
    p: &Palette,
    icon: Icon,
    label: &str,
    show_label: bool,
    active: bool,
) -> bool {
    if !show_label {
        let tint = if active {
            p.accent_text
        } else {
            p.text_secondary
        };
        let bg = if active { p.accent_soft } else { p.bg_hover };
        return icon_button(ui, icon, label, 34.0, tint, bg).clicked();
    }

    let font = FontId::new(12.5, semibold_family());
    let w = 12.0 + 15.0 + 7.0 + text_width(ui, label, font.clone()) + 12.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 34.0), Sense::click());
    let hovered = resp.hovered() || resp.has_focus();
    let bg = if active {
        p.accent_soft
    } else if hovered {
        p.bg_hover
    } else {
        Color32::TRANSPARENT
    };
    ui.painter()
        .rect_filled(rect, CornerRadius::same(RADIUS_MD), bg);
    let fg = if active {
        p.accent_text
    } else if hovered {
        p.text_primary
    } else {
        p.text_secondary
    };
    paint_icon(
        ui.painter(),
        Rect::from_center_size(
            egui::pos2(rect.left() + 19.5, rect.center().y),
            Vec2::splat(15.0),
        ),
        icon,
        fg,
    );
    ui.painter().text(
        egui::pos2(rect.left() + 34.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        fg,
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}
