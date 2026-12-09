//! Lock / first-time vault creation screen and animated startup splash overlay.

use std::time::{Duration, Instant};

use egui::{
    Align, Align2, Button, CornerRadius, FontFamily, FontId, Frame, Id, Key, Layout, Margin,
    RichText, ScrollArea, Sense, Stroke, TextEdit, Vec2,
};
use rust_vault::model::ThemeMode;
use rust_vault::{APP_COPYRIGHT_NOTICE, APP_WEBSITE_DISPLAY, APP_WEBSITE_URL};

use crate::icons::{draw_app_logo, icon_button, paint_app_logo, paint_icon, Icon};
use crate::theme::{semibold_family, Palette};

use super::widgets::{form_label, mul_alpha, render_segmented_strength, subtle_divider};
use super::PasswordManagerApp;

impl PasswordManagerApp {
    pub(super) fn render_lock_screen(&mut self, ctx: &egui::Context, p: &Palette) {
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

        egui::TopBottomPanel::bottom("lock_footer")
            .show_separator_line(false)
            .frame(
                Frame::new()
                    .fill(p.bg_canvas)
                    .inner_margin(Margin::symmetric(16, 12)),
            )
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.horizontal(|ui| {
                        let notice_text = format!("{APP_COPYRIGHT_NOTICE}  ·  ");
                        let text_w = ui.fonts(|f| {
                            f.layout_no_wrap(
                                format!("{notice_text}{APP_WEBSITE_DISPLAY}"),
                                FontId::new(11.5, FontFamily::Proportional),
                                p.text_muted,
                            )
                            .size()
                            .x
                        });
                        let pad = ((ui.available_width() - text_w) * 0.5).max(0.0);
                        ui.add_space(pad);
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.label(RichText::new(notice_text).size(11.5).color(p.text_muted));
                        let link = ui
                            .add(
                                egui::Label::new(
                                    RichText::new(APP_WEBSITE_DISPLAY)
                                        .size(11.5)
                                        .color(p.accent),
                                )
                                .sense(Sense::click()),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(APP_WEBSITE_URL);
                        if link.clicked() {
                            let _ = open::that(APP_WEBSITE_URL);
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
                let est_card_h = if self.vault_exists { 340.0 } else { 440.0 };
                let top_pad = ((avail_h - est_card_h) * 0.42).max(16.0);

                ScrollArea::vertical().show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.add_space(top_pad);

                        let card_border = if self.theme_mode == ThemeMode::Light {
                            p.border_strong
                        } else {
                            p.border_subtle
                        };
                        let card_shadow = egui::Shadow {
                            offset: [0, 8],
                            blur: 24,
                            spread: 0,
                            color: egui::Color32::from_black_alpha(
                                if self.theme_mode == ThemeMode::Light {
                                    28
                                } else {
                                    90
                                },
                            ),
                        };
                        Frame::new()
                            .fill(p.bg_surface)
                            .stroke(Stroke::new(1.0_f32, card_border))
                            .shadow(card_shadow)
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
                                        let cooldown_remaining =
                                            self.unlock_cooldown_until.and_then(|until| {
                                                let now = Instant::now();
                                                if now < until {
                                                    Some(until.duration_since(now).as_secs() + 1)
                                                } else {
                                                    None
                                                }
                                            });
                                        if cooldown_remaining.is_some() {
                                            ctx.request_repaint_after(Duration::from_millis(250));
                                        }

                                        let btn_text = if let Some(secs) = cooldown_remaining {
                                            format!("Retry in {secs}s")
                                        } else if self.vault_exists {
                                            "Unlock".to_owned()
                                        } else {
                                            "Create Vault".to_owned()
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
                                            .add_enabled(
                                                interactive && cooldown_remaining.is_none(),
                                                primary_btn.min_size(Vec2::new(inner_w, 38.0)),
                                            )
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .clicked()
                                        {
                                            submit = true;
                                        }
                                    }

                                    // Compact Vault File selector strip
                                    subtle_divider(ui, p);
                                    let vault_name = self
                                        .vault_path
                                        .file_name()
                                        .and_then(|s| s.to_str())
                                        .unwrap_or("vault.rvault")
                                        .to_owned();
                                    let full_path_str = self.vault_path.display().to_string();
                                    ui.horizontal(|ui| {
                                        let (fr, _) = ui.allocate_exact_size(
                                            Vec2::splat(13.0),
                                            Sense::hover(),
                                        );
                                        paint_icon(ui.painter(), fr, Icon::Folder, p.text_muted);
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&vault_name)
                                                    .size(12.0)
                                                    .color(p.text_secondary),
                                            )
                                            .truncate(),
                                        )
                                        .on_hover_text(&full_path_str);

                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                if ui
                                                    .add_enabled(
                                                        interactive,
                                                        Button::new(
                                                            RichText::new("Save Path...")
                                                                .size(11.5),
                                                        ),
                                                    )
                                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                    .on_hover_text(
                                                        "Choose where to create a new encrypted vault",
                                                    )
                                                    .clicked()
                                                {
                                                    self.pick_new_vault_location();
                                                }
                                                if ui
                                                    .add_enabled(
                                                        interactive,
                                                        Button::new(
                                                            RichText::new("Open...").size(11.5),
                                                        ),
                                                    )
                                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                    .on_hover_text("Open an existing vault file")
                                                    .clicked()
                                                {
                                                    self.pick_open_existing_vault();
                                                }
                                            },
                                        );
                                    });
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

                painter.rect_filled(
                    rect,
                    CornerRadius::ZERO,
                    mul_alpha(p.bg_canvas, overlay_alpha),
                );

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
