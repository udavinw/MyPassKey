//! Left navigation rail, custom category management, Recycle Bin link, and responsive drawer.

use egui::{
    Align, Button, Color32, CornerRadius, FontId, Frame, Id, Key, Layout, Margin, RichText,
    ScrollArea, Sense, Stroke, TextEdit, Ui, Vec2,
};
use rust_vault::model::{ThemeMode, DEFAULT_CATEGORIES};
use rust_vault::password_gen::generate_password;

use crate::icons::{draw_app_logo, icon_button, Icon};
use crate::theme::{semibold_family, Palette};

use super::widgets::{sidebar_action_row, sidebar_nav_row};
use super::{CategoryFilter, PasswordManagerApp, ToastKind};

impl PasswordManagerApp {
    pub(super) fn render_sidebar_column(&mut self, ctx: &egui::Context, p: &Palette) {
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

    pub(super) fn render_sidebar_drawer(&mut self, ctx: &egui::Context, p: &Palette) {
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

        let total_count = session
            .data
            .entries
            .iter()
            .filter(|e| !e.is_deleted())
            .count();
        let fav_count = session
            .data
            .entries
            .iter()
            .filter(|e| !e.is_deleted() && e.favorite)
            .count();
        let trash_count = session
            .data
            .entries
            .iter()
            .filter(|e| e.is_deleted())
            .count();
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
                if is_drawer
                    && icon_button(
                        ui,
                        Icon::Close,
                        "Close menu",
                        28.0,
                        p.text_muted,
                        p.bg_hover,
                    )
                    .clicked()
                {
                    self.drawer_open = false;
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
                        if !is_default
                            && icon_button(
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
                    Err(err) => self.category_error = Some(err.to_string()),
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
                    Err(err) => self.show_toast(err.to_string(), ToastKind::Error),
                }
            }
        }
    }
}
