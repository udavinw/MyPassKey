//! Left navigation: vault views, password-health card, categories, and the
//! responsive slide-over drawer used on narrow windows.

use egui::{
    Align, CornerRadius, FontId, Frame, Id, Key, Layout, Margin, Rect, RichText, ScrollArea, Sense,
    Stroke, TextEdit, Ui, Vec2,
};
use mypasskey::model::DEFAULT_CATEGORIES;
use mypasskey::password_gen::generate_password;

use crate::icons::{draw_app_logo, icon_button, Icon};
use crate::theme::{bold_family, semibold_family, Palette, RADIUS_LG};

use super::widgets::{eyebrow, hline, sidebar_nav_row, Btn, NavRow, Tone};
use super::{CategoryFilter, PasswordManagerApp, ToastKind};

const SIDEBAR_W: f32 = 248.0;

impl PasswordManagerApp {
    pub(super) fn render_sidebar_column(&mut self, ctx: &egui::Context, p: &Palette) {
        egui::SidePanel::left("nav_sidebar")
            .exact_width(SIDEBAR_W)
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
                ui.painter()
                    .rect_filled(screen, CornerRadius::ZERO, p.scrim);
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
                    .shadow(p.float_shadow())
                    .inner_margin(Margin::symmetric(12, 14))
                    .show(ui, |ui| {
                        let size = Vec2::new(SIDEBAR_W + 12.0, screen.height() - 28.0);
                        ui.set_min_size(size);
                        ui.set_max_size(size);
                        self.render_sidebar_contents(ui, p, true);
                    });
            });
    }

    fn render_sidebar_contents(&mut self, ui: &mut Ui, p: &Palette, is_drawer: bool) {
        let Some(session) = &self.session else {
            return;
        };

        let active = || session.data.entries.iter().filter(|e| !e.is_deleted());
        let total_count = active().count();
        let fav_count = active().filter(|e| e.favorite).count();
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
                let count = active()
                    .filter(|e| e.category.eq_ignore_ascii_case(cat))
                    .count();
                let is_default = DEFAULT_CATEGORIES
                    .iter()
                    .any(|d| d.eq_ignore_ascii_case(cat));
                (cat.clone(), count, is_default)
            })
            .collect();
        let tags_with_counts = session.data.tags_with_counts();
        let weak_count = self.health.weak_count();
        let reused_count = self.health.reused_count();
        let stale_count = self.health.stale_count();
        let breached_count = self.health.breached_count();
        let duplicates_count = self.health.duplicates_count();
        let score = self.health.score();
        let breach_busy = self
            .pending_breach
            .as_ref()
            .map(|t| (t.done_prefixes, t.total_prefixes));

        let mut new_filter: Option<CategoryFilter> = None;
        let mut category_to_delete: Option<String> = None;
        let mut category_to_add: Option<String> = None;
        let mut trigger_generator = false;
        let mut trigger_breach_check = false;

        ui.spacing_mut().item_spacing.y = 2.0;

        if is_drawer {
            ui.horizontal(|ui| {
                draw_app_logo(ui, self.logo_tex.as_ref(), 28.0, p);
                ui.label(
                    RichText::new("MyPassKey")
                        .font(FontId::new(15.5, bold_family()))
                        .color(p.text_primary),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if icon_button(
                        ui,
                        Icon::Close,
                        "Close menu",
                        30.0,
                        p.text_muted,
                        p.bg_hover,
                    )
                    .clicked()
                    {
                        self.drawer_open = false;
                    }
                });
            });
            ui.add_space(14.0);
        }

        // ---- Vault views ----------------------------------------------------
        for (filter, label, count, icon, tint) in [
            (
                CategoryFilter::All,
                "All items",
                total_count,
                Icon::Grid,
                None,
            ),
            (
                CategoryFilter::Favorites,
                "Favorites",
                fav_count,
                Icon::StarFilled,
                Some(p.star_gold),
            ),
        ] {
            let selected = self.filter == filter;
            let resp = sidebar_nav_row(
                ui,
                p,
                &NavRow {
                    label,
                    count: Some(count),
                    selected,
                    icon,
                    icon_tint: tint.unwrap_or(if selected {
                        p.accent_text
                    } else {
                        p.text_muted
                    }),
                    trailing_reserve: 0.0,
                    count_tone: None,
                },
            );
            if resp.clicked() {
                new_filter = Some(filter);
            }
        }

        // ---- Password health ----------------------------------------------
        ui.add_space(16.0);
        ui.horizontal(|ui| {
            ui.add_space(10.0);
            eyebrow(ui, "Security", p);
        });
        ui.add_space(6.0);
        Frame::new()
            .fill(p.bg_surface)
            .stroke(Stroke::new(1.0_f32, p.border_subtle))
            .corner_radius(CornerRadius::same(RADIUS_LG))
            .inner_margin(Margin::same(6))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                Frame::new()
                    .inner_margin(Margin {
                        left: 8,
                        right: 8,
                        top: 6,
                        bottom: 8,
                    })
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 6.0;
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Vault health")
                                    .font(FontId::new(12.5, semibold_family()))
                                    .color(p.text_secondary),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let (txt, col) = match score {
                                    Some(s) => (format!("{s}%"), score_color(p, s)),
                                    None => ("—".to_owned(), p.text_muted),
                                };
                                ui.label(
                                    RichText::new(txt)
                                        .font(FontId::new(15.0, bold_family()))
                                        .color(col),
                                );
                            });
                        });
                        let (bar, _) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 6.0),
                            Sense::hover(),
                        );
                        ui.painter()
                            .rect_filled(bar, CornerRadius::same(3), p.bg_hover);
                        if let Some(s) = score {
                            let fill_w = (bar.width() * f32::from(s) / 100.0).max(6.0);
                            ui.painter().rect_filled(
                                Rect::from_min_size(bar.min, Vec2::new(fill_w, bar.height())),
                                CornerRadius::same(3),
                                score_color(p, s),
                            );
                        }
                    });
                for (filter, label, count, icon, tone) in [
                    (
                        CategoryFilter::Weak,
                        "Weak passwords",
                        weak_count,
                        Icon::Alert,
                        Tone::Danger,
                    ),
                    (
                        CategoryFilter::Reused,
                        "Reused passwords",
                        reused_count,
                        Icon::Repeat,
                        Tone::Warning,
                    ),
                    (
                        CategoryFilter::Stale,
                        "Stale (>1 yr)",
                        stale_count,
                        Icon::Clock,
                        Tone::Warning,
                    ),
                    (
                        CategoryFilter::Breached,
                        "Breached",
                        breached_count,
                        Icon::ShieldCheck,
                        Tone::Danger,
                    ),
                    (
                        CategoryFilter::Duplicates,
                        "Duplicates",
                        duplicates_count,
                        Icon::Copy,
                        Tone::Warning,
                    ),
                ] {
                    let selected = self.filter == filter;
                    let resp = sidebar_nav_row(
                        ui,
                        p,
                        &NavRow {
                            label,
                            count: Some(count),
                            selected,
                            icon,
                            icon_tint: if count > 0 {
                                tone.colors(p).0
                            } else {
                                p.text_muted
                            },
                            trailing_reserve: 0.0,
                            count_tone: Some(tone),
                        },
                    );
                    if resp.clicked() {
                        new_filter = Some(filter);
                    }
                }
                ui.add_space(6.0);
                let check_w = ui.available_width();
                if let Some((done, total)) = breach_busy {
                    ui.horizontal(|ui| {
                        ui.add_space(8.0);
                        ui.spinner();
                        let txt = if total > 0 {
                            format!("Checking {done}/{total}…")
                        } else {
                            "Checking breaches…".to_owned()
                        };
                        ui.label(RichText::new(txt).size(11.5).color(p.text_muted));
                    });
                } else {
                    let lbl = if self.breach_checked_once {
                        "Re-check breaches"
                    } else {
                        "Check for breaches"
                    };
                    if Btn::secondary(lbl)
                        .icon(Icon::ShieldCheck)
                        .small()
                        .width(check_w)
                        .tooltip("Opt-in HIBP k-Anonymity check: sends only the first 5 chars of each SHA-1 hash — passwords never leave your device.")
                        .show(ui, p)
                        .clicked()
                    {
                        trigger_breach_check = true;
                    }
                }
            });

        // ---- Categories -----------------------------------------------------
        ui.add_space(16.0);
        ui.horizontal(|ui| {
            ui.add_space(10.0);
            eyebrow(ui, "Categories", p);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (icon, tip) = if self.adding_category {
                    (Icon::Close, "Cancel")
                } else {
                    (Icon::Plus, "New category")
                };
                if icon_button(ui, icon, tip, 24.0, p.text_muted, p.bg_hover).clicked() {
                    self.adding_category = !self.adding_category;
                    self.needs_category_focus = self.adding_category;
                    self.new_category_name.clear();
                    self.category_error = None;
                }
            });
        });

        if self.adding_category {
            ui.add_space(6.0);
            let row_w = ui.available_width();
            let gap = 6.0;
            let btn_w = 50.0;
            let edit_w = (row_w - btn_w - gap).max(80.0);
            ui.allocate_ui_with_layout(
                Vec2::new(row_w, 30.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    let resp = ui.add_sized(
                        [edit_w, 30.0],
                        TextEdit::singleline(&mut self.new_category_name)
                            .hint_text("Category name")
                            .desired_width((edit_w - 18.0).max(40.0))
                            .vertical_align(Align::Center)
                            .margin(Margin::symmetric(8, 6)),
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
                    if Btn::primary("Add")
                        .height(30.0)
                        .width(btn_w)
                        .show(ui, p)
                        .clicked()
                        || enter
                    {
                        category_to_add = Some(self.new_category_name.clone());
                    }
                },
            );
            if let Some(err) = &self.category_error {
                ui.add_space(2.0);
                ui.add(egui::Label::new(RichText::new(err).size(11.5).color(p.danger)).wrap());
            }
        }
        ui.add_space(4.0);

        let bottom_reserved = 84.0;
        ScrollArea::vertical()
            .id_salt(if is_drawer {
                "drawer_cats"
            } else {
                "sidebar_cats"
            })
            .max_height((ui.available_height() - bottom_reserved).max(64.0))
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                for (cat, count, is_default) in &categories_with_counts {
                    let filter = CategoryFilter::Category(cat.clone());
                    let selected = self.filter == filter;
                    let resp = sidebar_nav_row(
                        ui,
                        p,
                        &NavRow {
                            label: cat,
                            count: Some(*count),
                            selected,
                            icon: Icon::Folder,
                            icon_tint: if selected {
                                p.accent_text
                            } else {
                                p.text_muted
                            },
                            trailing_reserve: if *is_default { 0.0 } else { 22.0 },
                            count_tone: None,
                        },
                    );
                    let row_rect = resp.rect;
                    if resp.clicked() {
                        new_filter = Some(filter);
                    }
                    if !*is_default {
                        let show_delete = ui.rect_contains_pointer(row_rect) || selected;
                        if show_delete {
                            let btn_rect = Rect::from_center_size(
                                egui::pos2(row_rect.right() - 16.0, row_rect.center().y),
                                Vec2::splat(22.0),
                            );
                            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(btn_rect));
                            if icon_button(
                                &mut child,
                                Icon::Close,
                                "Delete category",
                                22.0,
                                p.text_muted,
                                p.danger_soft,
                            )
                            .clicked()
                            {
                                category_to_delete = Some(cat.clone());
                            }
                        }
                    }
                }

                if !tags_with_counts.is_empty() {
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        ui.add_space(10.0);
                        eyebrow(ui, "Tags", p);
                    });
                    ui.add_space(4.0);
                    for (tag, count) in &tags_with_counts {
                        let filter = CategoryFilter::Tag(tag.clone());
                        let selected = self.filter == filter;
                        let tag_lbl = format!("#{tag}");
                        let resp = sidebar_nav_row(
                            ui,
                            p,
                            &NavRow {
                                label: &tag_lbl,
                                count: Some(*count),
                                selected,
                                icon: Icon::Tag,
                                icon_tint: if selected {
                                    p.accent_text
                                } else {
                                    p.text_muted
                                },
                                trailing_reserve: 0.0,
                                count_tone: None,
                            },
                        );
                        if resp.clicked() {
                            new_filter = Some(filter);
                        }
                    }
                }
            });

        // ---- Bottom ---------------------------------------------------------
        ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let bin_selected = self.filter == CategoryFilter::RecycleBin;
            if sidebar_nav_row(
                ui,
                p,
                &NavRow {
                    label: "Recycle Bin",
                    count: Some(trash_count),
                    selected: bin_selected,
                    icon: Icon::Trash,
                    icon_tint: if bin_selected {
                        p.accent_text
                    } else {
                        p.text_muted
                    },
                    trailing_reserve: 0.0,
                    count_tone: None,
                },
            )
            .clicked()
            {
                new_filter = Some(CategoryFilter::RecycleBin);
            }
            if sidebar_nav_row(
                ui,
                p,
                &NavRow {
                    label: "Password generator",
                    count: None,
                    selected: false,
                    icon: Icon::Key,
                    icon_tint: p.text_muted,
                    trailing_reserve: 0.0,
                    count_tone: None,
                },
            )
            .clicked()
            {
                trigger_generator = true;
            }
            ui.add_space(6.0);
            hline(ui, p.border_subtle);
            ui.add_space(6.0);
        });

        if let Some(f) = new_filter {
            if f != self.filter {
                self.clear_bulk_selection();
            }
            if f == CategoryFilter::RecycleBin {
                self.confirm_empty_bin = false;
            }
            self.filter = f;
            if is_drawer {
                self.drawer_open = false;
            }
        }
        if trigger_generator {
            self.generated_preview = generate_password(&self.generator_opts);
            self.show_generator_modal = true;
            self.drawer_open = false;
        }
        if trigger_breach_check {
            self.start_breach_check();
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
            self.request_delete_category(&del_cat);
        }
    }
}

fn score_color(p: &Palette, score: u8) -> egui::Color32 {
    if score >= 80 {
        p.success
    } else if score >= 50 {
        p.warning
    } else {
        p.danger
    }
}
