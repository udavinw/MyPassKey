//! Full-width top navigation bar with brand identity, Import, Export, Settings,
//! theme toggle, and quick vault lock controls.

use egui::{
    Align, Color32, CornerRadius, FontId, Frame, Layout, Margin, Rect, RichText, Sense, Stroke, Ui,
    Vec2,
};
use rust_vault::model::ThemeMode;

use crate::icons::{draw_app_logo, icon_button, paint_icon, Icon};
use crate::theme::{semibold_family, Palette};

use super::PasswordManagerApp;

impl PasswordManagerApp {
    pub(super) fn render_top_nav_bar(
        &mut self,
        ctx: &egui::Context,
        p: &Palette,
        show_menu_btn: bool,
    ) {
        let win_w = ctx.screen_rect().width();
        let mut trigger_import = false;
        let mut trigger_export = false;
        let mut trigger_settings = false;
        let mut trigger_theme = false;
        let mut trigger_lock = false;

        let vault_name = self
            .vault_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("vault.rvault")
            .to_owned();
        let vault_full_path = self.vault_path.display().to_string();

        let settings_active = self.show_settings_modal;
        let import_active = self.import_modal.is_some();
        let export_active = self.export_modal.is_some();

        egui::TopBottomPanel::top("app_top_nav")
            .show_separator_line(false)
            .frame(
                Frame::new()
                    .fill(p.bg_sidebar)
                    .inner_margin(Margin::symmetric(14, 7)),
            )
            .show(ctx, |ui| {
                let panel_rect = ui.max_rect().expand2(Vec2::new(14.0, 7.0));
                ui.set_min_height(30.0);

                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;

                    if show_menu_btn
                        && icon_button(
                            ui,
                            Icon::Menu,
                            "Categories & Menu",
                            28.0,
                            p.text_secondary,
                            p.bg_hover,
                        )
                        .clicked()
                    {
                        self.drawer_open = !self.drawer_open;
                    }

                    draw_app_logo(ui, self.logo_tex.as_ref(), 24.0, p);
                    ui.label(
                        RichText::new("RustVault")
                            .font(FontId::new(14.5, semibold_family()))
                            .color(p.text_primary),
                    );

                    if win_w >= 780.0 {
                        Frame::new()
                            .fill(p.bg_elevated)
                            .stroke(Stroke::new(1.0_f32, p.border_subtle))
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(Margin::symmetric(7, 2))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(&vault_name)
                                        .size(11.0)
                                        .color(p.text_muted),
                                )
                                .on_hover_text(&vault_full_path);
                            });
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;

                        if icon_button(
                            ui,
                            Icon::Lock,
                            "Lock Vault (Ctrl+L)",
                            28.0,
                            p.danger,
                            p.danger_soft,
                        )
                        .clicked()
                        {
                            trigger_lock = true;
                        }

                        let (theme_icon, theme_tip) = match self.theme_mode {
                            ThemeMode::Dark => (Icon::Sun, "Switch to Light theme"),
                            ThemeMode::Light => (Icon::Moon, "Switch to Dark theme"),
                        };
                        if icon_button(
                            ui,
                            theme_icon,
                            theme_tip,
                            28.0,
                            p.text_secondary,
                            p.bg_hover,
                        )
                        .clicked()
                        {
                            trigger_theme = true;
                        }

                        // Subtle vertical separator
                        let (sep_r, _) =
                            ui.allocate_exact_size(Vec2::new(9.0, 18.0), Sense::hover());
                        ui.painter().line_segment(
                            [
                                egui::pos2(sep_r.center().x, sep_r.top()),
                                egui::pos2(sep_r.center().x, sep_r.bottom()),
                            ],
                            Stroke::new(1.0_f32, p.border_subtle),
                        );

                        // Right-to-left order -> renders visually as: Import | Export | Settings
                        if top_nav_button(
                            ui,
                            Icon::Sliders,
                            "Settings",
                            "Vault, security, browser & appearance settings",
                            settings_active,
                            p,
                        ) {
                            trigger_settings = true;
                        }
                        if top_nav_button(
                            ui,
                            Icon::Export,
                            "Export",
                            "Export encrypted .rvbackup (requires Master Password)",
                            export_active,
                            p,
                        ) {
                            trigger_export = true;
                        }
                        if top_nav_button(
                            ui,
                            Icon::Import,
                            "Import",
                            "Import / restore encrypted .rvbackup or .rvault (requires Master Password)",
                            import_active,
                            p,
                        ) {
                            trigger_import = true;
                        }
                    });
                });

                ui.painter().line_segment(
                    [panel_rect.left_bottom(), panel_rect.right_bottom()],
                    Stroke::new(1.0_f32, p.border_subtle),
                );
            });

        if trigger_theme {
            self.toggle_theme();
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
        }
        if trigger_lock {
            self.lock_vault(Some("Vault locked"));
        }
    }
}

fn top_nav_button(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    tooltip: &str,
    active: bool,
    p: &Palette,
) -> bool {
    let font = FontId::new(12.5, semibold_family());
    let text_w = ui.fonts(|f| {
        f.layout_no_wrap(label.to_owned(), font.clone(), p.text_primary)
            .size()
            .x
    });
    let total_w = 10.0 + 14.0 + 6.0 + text_w + 10.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(total_w, 28.0), Sense::click());

    if ui.is_rect_visible(rect) {
        let bg = if active {
            p.accent_soft
        } else if response.hovered() || response.has_focus() {
            p.bg_hover
        } else {
            Color32::TRANSPARENT
        };
        if bg != Color32::TRANSPARENT {
            ui.painter().rect_filled(rect, CornerRadius::same(7), bg);
        }
        if active {
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same(7),
                Stroke::new(1.0_f32, p.accent),
                egui::StrokeKind::Inside,
            );
        }

        let fg = if active {
            p.accent
        } else if response.hovered() {
            p.text_primary
        } else {
            p.text_secondary
        };

        let icon_rect = Rect::from_center_size(
            egui::pos2(rect.left() + 17.0, rect.center().y),
            Vec2::splat(14.0),
        );
        paint_icon(ui.painter(), icon_rect, icon, fg);

        ui.painter().text(
            egui::pos2(rect.left() + 30.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            font,
            fg,
        );
    }

    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip)
        .clicked()
}
