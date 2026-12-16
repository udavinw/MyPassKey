//! Lock / first-run vault creation screen (split brand + form layout) and the
//! animated startup splash overlay.

use std::time::{Duration, Instant};

use egui::{
    Align, Align2, Color32, CornerRadius, FontFamily, FontId, Frame, Id, Key, Layout, Margin, Rect,
    RichText, ScrollArea, Sense, Stroke, Ui, Vec2,
};
use mypasskey::model::ThemeMode;
use mypasskey::{APP_COPYRIGHT_NOTICE, APP_WEBSITE_DISPLAY, APP_WEBSITE_URL};

use crate::icons::{draw_app_logo, icon_button, paint_app_logo, paint_icon, Icon};
use crate::os_security::CaptureProtectionStatus;
use crate::theme::{bold_family, semibold_family, Palette, RADIUS_LG, RADIUS_MD};

use super::widgets::{
    alert, eyebrow, form_label, mul_alpha, paint_glow, paint_icon_tile, paint_vertical_gradient,
    password_input, pill, render_segmented_strength, Btn, PasswordInput, Tone,
};
use super::PasswordManagerApp;

const BRAND_TOP: Color32 = Color32::from_rgb(33, 30, 84);
const BRAND_BOTTOM: Color32 = Color32::from_rgb(10, 12, 24);
const BRAND_ACCENT: Color32 = Color32::from_rgb(165, 170, 255);
const BRAND_GLOW: Color32 = Color32::from_rgb(99, 102, 241);

const GUARANTEES: [(Icon, &str, &str); 1] = [(
    Icon::Device,
    "Local-first & offline",
    "No cloud, no account, no telemetry. Your vault never leaves this device.",
)];

impl PasswordManagerApp {
    pub(super) fn render_lock_screen(&mut self, ctx: &egui::Context, p: &Palette) {
        let split = ctx.screen_rect().width() >= 900.0;

        if !split {
            egui::TopBottomPanel::bottom("lock_footer")
                .show_separator_line(false)
                .frame(
                    Frame::new()
                        .fill(p.bg_canvas)
                        .inner_margin(Margin::symmetric(16, 12)),
                )
                .show(ctx, |ui| {
                    footer_credit(ui, p.text_muted, p.accent_text, true);
                });
        }

        egui::CentralPanel::default()
            .frame(Frame::new().fill(p.bg_canvas).inner_margin(Margin::ZERO))
            .show(ctx, |ui| {
                let full = ui.max_rect();
                let form_rect = if split {
                    let brand_w = (full.width() * 0.46).clamp(400.0, 580.0);
                    let brand_rect =
                        Rect::from_min_size(full.min, Vec2::new(brand_w, full.height()));
                    self.paint_brand_panel(ui, brand_rect);
                    Rect::from_min_max(egui::pos2(brand_rect.right(), full.top()), full.max)
                } else {
                    full
                };

                // Top-right utility buttons (screen-capture protection + theme toggle).
                let show_capture_btn = CaptureProtectionStatus::is_supported_platform();
                let bar_w = if show_capture_btn { 76.0 } else { 36.0 };
                let toggle_rect = Rect::from_min_size(
                    egui::pos2(form_rect.right() - bar_w - 16.0, form_rect.top() + 16.0),
                    Vec2::new(bar_w, 36.0),
                );
                let mut toggle_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(toggle_rect)
                        .layout(Layout::right_to_left(Align::Center)),
                );
                toggle_ui.spacing_mut().item_spacing.x = 4.0;
                let (icon, tip) = match self.theme_mode {
                    ThemeMode::Dark => (Icon::Sun, "Switch to light theme"),
                    ThemeMode::Light => (Icon::Moon, "Switch to dark theme"),
                };
                if icon_button(
                    &mut toggle_ui,
                    icon,
                    tip,
                    36.0,
                    p.text_secondary,
                    p.bg_hover,
                )
                .clicked()
                {
                    self.toggle_theme();
                }
                if show_capture_btn {
                    let active = self.capture_protection_status.is_active();
                    let (cap_icon, cap_tip, cap_tint) = if active {
                        (
                            Icon::EyeOff,
                            "Screen-capture protection is ON — click to disable",
                            p.success,
                        )
                    } else {
                        (
                            Icon::Eye,
                            "Screen-capture protection is OFF — click to enable",
                            p.text_muted,
                        )
                    };
                    if icon_button(
                        &mut toggle_ui,
                        cap_icon,
                        cap_tip,
                        36.0,
                        cap_tint,
                        p.bg_hover,
                    )
                    .clicked()
                    {
                        self.set_screen_capture_protection_enabled(
                            !self.screen_capture_protection,
                            true,
                        );
                    }
                }

                let mut form_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(form_rect.shrink2(Vec2::new(24.0, 0.0)))
                        .layout(Layout::top_down(Align::Center)),
                );
                ScrollArea::vertical()
                    .id_salt("lock_form_scroll")
                    .auto_shrink([false, false])
                    .show(&mut form_ui, |ui| {
                        let est_h = if self.vault_exists { 470.0 } else { 640.0 };
                        let top_pad = ((ui.available_height() - est_h) * 0.45).max(56.0);
                        ui.vertical_centered(|ui| {
                            ui.add_space(top_pad);
                            let form_w = ui.available_width().min(392.0);
                            ui.allocate_ui_with_layout(
                                Vec2::new(form_w, 0.0),
                                Layout::top_down(Align::LEFT),
                                |ui| {
                                    ui.set_width(form_w);
                                    self.render_lock_form(ctx, ui, p, split);
                                },
                            );
                            ui.add_space(32.0);
                        });
                    });
            });
    }

    fn paint_brand_panel(&self, ui: &mut Ui, rect: Rect) {
        let painter = ui.painter_at(rect);
        paint_vertical_gradient(&painter, rect, BRAND_TOP, BRAND_BOTTOM);
        paint_glow(
            &painter,
            egui::pos2(rect.left() + rect.width() * 0.2, rect.top() + 60.0),
            rect.width() * 0.85,
            mul_alpha(BRAND_GLOW, 0.42),
        );
        paint_glow(
            &painter,
            egui::pos2(rect.right() - 10.0, rect.bottom() - 40.0),
            rect.width() * 0.6,
            Color32::from_rgba_unmultiplied(139, 92, 246, 80),
        );
        // Faint dot grid for texture.
        let step = 26.0;
        let mut y = rect.top() + step * 0.5;
        while y < rect.bottom() {
            let mut x = rect.left() + step * 0.5;
            while x < rect.right() {
                painter.circle_filled(egui::pos2(x, y), 0.9, Color32::from_white_alpha(9));
                x += step;
            }
            y += step;
        }
        painter.line_segment(
            [rect.right_top(), rect.right_bottom()],
            Stroke::new(1.0_f32, Color32::from_white_alpha(18)),
        );

        let content = rect.shrink2(Vec2::new(48.0, 40.0));
        let mut cui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(content)
                .layout(Layout::top_down(Align::LEFT)),
        );
        cui.horizontal(|ui| {
            draw_app_logo(
                ui,
                self.logo_tex.as_ref(),
                34.0,
                &Palette::for_mode(ThemeMode::Dark),
            );
            ui.add_space(2.0);
            ui.label(
                RichText::new("MyPassKey")
                    .font(FontId::new(18.0, bold_family()))
                    .color(Color32::WHITE),
            );
        });

        let block_h = 280.0;
        let pad = ((content.height() - block_h) * 0.42).max(28.0);
        cui.add_space(pad);
        cui.label(
            RichText::new("PRIVATE  ·  OFFLINE  ·  ENCRYPTED")
                .font(FontId::new(11.0, semibold_family()))
                .extra_letter_spacing(1.2)
                .color(BRAND_ACCENT),
        );
        cui.add_space(10.0);
        cui.label(
            RichText::new("Your passwords,\nsealed on this device.")
                .font(FontId::new(31.0, bold_family()))
                .line_height(Some(38.0))
                .color(Color32::WHITE),
        );
        cui.add_space(12.0);
        cui.add(
            egui::Label::new(
                RichText::new(
                    "MyPassKey encrypts every record before it touches the disk. \
                     Only you hold the key.",
                )
                .size(14.0)
                .line_height(Some(21.0))
                .color(Color32::from_white_alpha(175)),
            )
            .wrap(),
        );
        cui.add_space(30.0);

        for (icon, title, desc) in GUARANTEES {
            cui.horizontal_top(|ui| {
                let (tile, _) = ui.allocate_exact_size(Vec2::splat(38.0), Sense::hover());
                ui.painter().rect(
                    tile,
                    CornerRadius::same(RADIUS_MD + 1),
                    Color32::from_white_alpha(12),
                    Stroke::new(1.0_f32, Color32::from_white_alpha(22)),
                    egui::StrokeKind::Inside,
                );
                paint_icon(
                    ui.painter(),
                    Rect::from_center_size(tile.center(), Vec2::splat(18.0)),
                    icon,
                    BRAND_ACCENT,
                );
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(
                        RichText::new(title)
                            .font(FontId::new(14.0, semibold_family()))
                            .color(Color32::WHITE),
                    );
                    ui.add(
                        egui::Label::new(
                            RichText::new(desc)
                                .size(12.5)
                                .line_height(Some(18.0))
                                .color(Color32::from_white_alpha(150)),
                        )
                        .wrap(),
                    );
                });
            });
            cui.add_space(16.0);
        }

        let footer_rect = Rect::from_min_max(
            egui::pos2(content.left(), content.bottom() - 18.0),
            content.max,
        );
        let mut fui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(footer_rect)
                .layout(Layout::left_to_right(Align::Center)),
        );
        footer_credit(
            &mut fui,
            Color32::from_white_alpha(120),
            BRAND_ACCENT,
            false,
        );
    }

    fn render_lock_form(&mut self, ctx: &egui::Context, ui: &mut Ui, p: &Palette, split: bool) {
        let busy = self.pending_auth.is_some() || self.pending_hello_unlock.is_some();
        let interactive = self.splash.is_none() && !busy;
        let width = ui.available_width();
        let mut submit = false;
        let mut trigger_hello = false;

        if !split {
            ui.vertical_centered(|ui| {
                draw_app_logo(ui, self.logo_tex.as_ref(), 60.0, p);
            });
            ui.add_space(18.0);
        }

        ui.label(
            RichText::new(if self.vault_exists {
                "Welcome back"
            } else {
                "Create your vault"
            })
            .font(FontId::new(26.0, bold_family()))
            .color(p.text_primary),
        );
        ui.add_space(2.0);
        ui.add(
            egui::Label::new(
                RichText::new(if self.vault_exists {
                    "Enter your master password to unlock MyPassKey."
                } else {
                    "Choose a master password. It is the only key to your encrypted data."
                })
                .size(13.5)
                .color(p.text_muted),
            )
            .wrap(),
        );
        ui.add_space(22.0);

        // ---- Vault file chip ------------------------------------------------
        let vault_name = self
            .vault_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("vault.mpk")
            .to_owned();
        let full_path_str = self.vault_path.display().to_string();
        let mut pick_open = false;
        let mut pick_new = false;
        Frame::new()
            .fill(p.bg_surface)
            .stroke(Stroke::new(1.0_f32, p.border_subtle))
            .corner_radius(CornerRadius::same(RADIUS_LG))
            .inner_margin(Margin::symmetric(10, 9))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (tile, _) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::hover());
                    paint_icon_tile(
                        ui.painter(),
                        tile,
                        Icon::Folder,
                        p.accent_text,
                        p.accent_soft,
                    );
                    ui.add_space(4.0);
                    let text_w = (ui.available_width() - 118.0).max(80.0);
                    ui.allocate_ui_with_layout(
                        Vec2::new(text_w, 34.0),
                        Layout::top_down(Align::LEFT),
                        |ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            eyebrow(
                                ui,
                                if self.vault_exists {
                                    "Vault file"
                                } else {
                                    "New vault location"
                                },
                                p,
                            );
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&vault_name)
                                        .font(FontId::new(13.0, semibold_family()))
                                        .color(p.text_primary),
                                )
                                .truncate(),
                            )
                            .on_hover_text(&full_path_str);
                        },
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        if Btn::ghost("New")
                            .small()
                            .enabled(interactive)
                            .tooltip("Choose where to create a new encrypted vault")
                            .show(ui, p)
                            .clicked()
                        {
                            pick_new = true;
                        }
                        if Btn::ghost("Open")
                            .small()
                            .enabled(interactive)
                            .tooltip("Open an existing vault file")
                            .show(ui, p)
                            .clicked()
                        {
                            pick_open = true;
                        }
                    });
                });
            });
        ui.add_space(18.0);

        if let Some(notice) = &self.auto_lock_notice {
            if self.auth_error.is_none() {
                alert(ui, p, Tone::Accent, notice);
                ui.add_space(12.0);
            }
        }

        // ---- Password fields ------------------------------------------------
        form_label(ui, "Master password", p);
        let resp = password_input(
            ui,
            p,
            PasswordInput {
                text: &mut self.master_input,
                reveal: &mut self.show_master_input,
                hint: "Enter master password",
                id: Id::new("master_pw_input"),
                width,
                enabled: interactive,
                leading_icon: Some(Icon::Lock),
            },
        );
        if resp.changed() {
            self.auto_lock_notice = None;
        }
        if self.needs_master_focus && interactive {
            resp.request_focus();
            self.needs_master_focus = false;
        }
        if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && self.vault_exists {
            submit = true;
        }

        if !self.vault_exists {
            ui.add_space(8.0);
            render_segmented_strength(ui, &self.master_input, p);
            ui.add_space(12.0);
            form_label(ui, "Confirm master password", p);
            let resp = password_input(
                ui,
                p,
                PasswordInput {
                    text: &mut self.confirm_input,
                    reveal: &mut self.show_master_input,
                    hint: "Re-enter master password",
                    id: Id::new("confirm_pw_input"),
                    width,
                    enabled: interactive,
                    leading_icon: Some(Icon::Lock),
                },
            );
            if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                submit = true;
            }
            ui.add_space(12.0);
            alert(
                ui,
                p,
                Tone::Warning,
                "There is no password reset. If you forget your master password, \
                 the vault cannot be decrypted — by anyone.",
            );
        }

        if let Some(err) = &self.auth_error {
            ui.add_space(12.0);
            alert(ui, p, Tone::Danger, err);
        }

        ui.add_space(20.0);

        if busy {
            Frame::new()
                .fill(p.accent_soft)
                .stroke(Stroke::new(1.0_f32, mul_alpha(p.accent, 0.4)))
                .corner_radius(CornerRadius::same(RADIUS_MD))
                .inner_margin(Margin::symmetric(14, 11))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(
                            RichText::new(if self.pending_hello_unlock.is_some() {
                                "Waiting for Windows Hello…"
                            } else if self.vault_exists {
                                "Deriving key with Argon2id…"
                            } else {
                                "Creating encrypted vault…"
                            })
                            .font(FontId::new(13.5, semibold_family()))
                            .color(p.accent_text),
                        );
                    });
                });
        } else {
            let cooldown_remaining = self.unlock_cooldown_until.and_then(|until| {
                let now = Instant::now();
                (now < until).then(|| until.duration_since(now).as_secs() + 1)
            });
            if cooldown_remaining.is_some() {
                ctx.request_repaint_after(Duration::from_millis(250));
            }
            let (btn_text, icon) = if let Some(secs) = cooldown_remaining {
                (format!("Try again in {secs}s"), Icon::Clock)
            } else if self.vault_exists {
                ("Unlock vault".to_owned(), Icon::Lock)
            } else {
                ("Create encrypted vault".to_owned(), Icon::ShieldCheck)
            };
            if Btn::primary(&btn_text)
                .icon(icon)
                .width(width)
                .height(44.0)
                .enabled(interactive && cooldown_remaining.is_none())
                .show(ui, p)
                .clicked()
            {
                submit = true;
            }
            if self.vault_exists && self.hello_enrolled && self.hello_availability.is_available() {
                ui.add_space(10.0);
                if Btn::secondary("Unlock with Windows Hello")
                    .icon(Icon::Fingerprint)
                    .width(width)
                    .height(42.0)
                    .enabled(interactive && cooldown_remaining.is_none())
                    .tooltip("Quick unlock using Windows Hello (Face, Fingerprint, or PIN)")
                    .show(ui, p)
                    .clicked()
                {
                    trigger_hello = true;
                }
            }
        }

        ui.add_space(16.0);
        ui.vertical_centered(|ui| {
            ui.horizontal(|ui| {
                let txt = "Zero-knowledge — your master password is never stored";
                let tw = super::widgets::text_width(
                    ui,
                    txt,
                    FontId::new(11.5, FontFamily::Proportional),
                ) + 18.0;
                ui.add_space(((ui.available_width() - tw) * 0.5).max(0.0));
                ui.spacing_mut().item_spacing.x = 5.0;
                let (ir, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                paint_icon(ui.painter(), ir, Icon::ShieldCheck, p.success);
                ui.label(RichText::new(txt).size(11.5).color(p.text_muted));
            });
        });

        if !split {
            ui.add_space(14.0);
            ui.vertical_centered(|ui| {
                ui.horizontal(|ui| {
                    let labels = ["AES-256-GCM", "Argon2id", "Offline"];
                    let est = 3.0 * 84.0;
                    ui.add_space(((ui.available_width() - est) * 0.5).max(0.0));
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for l in labels {
                        pill(ui, l, p.accent_text, p.accent_soft);
                    }
                });
            });
        }

        if pick_open {
            self.pick_open_existing_vault();
        }
        if pick_new {
            self.pick_new_vault_location();
        }
        if trigger_hello && interactive {
            self.attempt_windows_hello_unlock();
        } else if submit && interactive {
            if self.vault_exists {
                self.attempt_unlock_vault();
            } else {
                self.attempt_create_vault();
            }
        }
    }

    pub(super) fn render_splash_overlay(&mut self, ctx: &egui::Context, p: &Palette) {
        const LOAD_DURATION_SECS: f32 = 1.45;
        const FADE_DURATION_SECS: f32 = 0.30;
        const TOTAL_DURATION_SECS: f32 = LOAD_DURATION_SECS + FADE_DURATION_SECS;

        let Some(splash) = &mut self.splash else {
            return;
        };

        let elapsed = splash.started_at.elapsed().as_secs_f32();
        let skip = ctx.input(|i| {
            i.key_pressed(Key::Escape) || i.key_pressed(Key::Space) || i.key_pressed(Key::Enter)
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
            "Initializing crypto engine…"
        } else if progress < 0.76 {
            "Checking encrypted storage…"
        } else if progress < 0.98 {
            "Preparing secure workspace…"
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

                painter.rect_filled(
                    rect,
                    CornerRadius::ZERO,
                    mul_alpha(p.bg_canvas, overlay_alpha),
                );

                let center = rect.center();
                let pulse = (elapsed * 3.0).sin() * 0.5 + 0.5;
                let emblem_center = egui::pos2(center.x, center.y - 58.0);
                paint_glow(
                    painter,
                    emblem_center,
                    150.0 + pulse * 12.0,
                    mul_alpha(p.accent, 0.32 * content_alpha),
                );
                painter.circle_stroke(
                    emblem_center,
                    58.0 + pulse * 5.0,
                    Stroke::new(
                        1.2_f32,
                        mul_alpha(p.accent, (0.16 + 0.14 * pulse) * content_alpha),
                    ),
                );

                let mark_rect = egui::Rect::from_center_size(emblem_center, Vec2::splat(84.0));
                paint_app_logo(painter, mark_rect, self.logo_tex.as_ref(), content_alpha, p);

                painter.text(
                    egui::pos2(center.x, center.y + 14.0),
                    Align2::CENTER_CENTER,
                    "MyPassKey",
                    FontId::new(26.0, bold_family()),
                    mul_alpha(p.text_primary, content_alpha),
                );
                painter.text(
                    egui::pos2(center.x, center.y + 40.0),
                    Align2::CENTER_CENTER,
                    "Encrypted password vault",
                    FontId::new(13.0, FontFamily::Proportional),
                    mul_alpha(p.text_muted, content_alpha),
                );

                let bar_w = (screen.width() - 80.0).clamp(180.0, 260.0);
                let bar_rect = egui::Rect::from_center_size(
                    egui::pos2(center.x, center.y + 76.0),
                    Vec2::new(bar_w, 4.0),
                );
                painter.rect_filled(
                    bar_rect,
                    CornerRadius::same(2),
                    mul_alpha(p.border_subtle, content_alpha),
                );
                let fill_w = (bar_w * progress).max(6.0);
                painter.rect_filled(
                    egui::Rect::from_min_size(bar_rect.min, Vec2::new(fill_w, 4.0)),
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
                painter.text(
                    egui::pos2(bar_rect.right(), meta_y),
                    Align2::RIGHT_CENTER,
                    format!("{:.0}%", (progress * 100.0).round()),
                    FontId::new(11.5, FontFamily::Monospace),
                    mul_alpha(p.text_secondary, content_alpha),
                );

                painter.text(
                    egui::pos2(center.x, rect.bottom() - 24.0),
                    Align2::CENTER_CENTER,
                    format!("{APP_COPYRIGHT_NOTICE}  ·  {APP_WEBSITE_DISPLAY}"),
                    FontId::new(11.5, FontFamily::Proportional),
                    mul_alpha(p.text_muted, content_alpha * 0.85),
                );
            });

        ctx.request_repaint();
    }
}

fn footer_credit(ui: &mut Ui, muted: Color32, link: Color32, center: bool) {
    ui.horizontal(|ui| {
        let notice = format!("{APP_COPYRIGHT_NOTICE}  ·  ");
        if center {
            let total_w = super::widgets::text_width(
                ui,
                &format!("{notice}{APP_WEBSITE_DISPLAY}"),
                FontId::new(11.5, FontFamily::Proportional),
            );
            ui.add_space(((ui.available_width() - total_w) * 0.5).max(0.0));
        }
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.label(RichText::new(notice).size(11.5).color(muted));
        let resp = ui
            .add(
                egui::Label::new(RichText::new(APP_WEBSITE_DISPLAY).size(11.5).color(link))
                    .sense(Sense::click()),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(APP_WEBSITE_URL);
        if resp.clicked() {
            let _ = open::that(APP_WEBSITE_URL);
        }
    });
}
