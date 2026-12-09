//! Centered search toolbar, KeePass-style 5-column sortable table, and live global search dropdown.

use chrono::Utc;
use egui::{
    Align, Align2, Button, Color32, ComboBox, CornerRadius, FontFamily, FontId, Frame, Id, Key,
    Layout, Margin, RichText, ScrollArea, Sense, Stroke, TextEdit, Vec2,
};
use rust_vault::browser::BrowserChoice;
use rust_vault::model::{PasswordEntry, ThemeMode, RECYCLE_BIN_RETENTION_DAYS};

use crate::icons::{draw_app_logo, icon_button, paint_icon, Icon};
use crate::theme::{semibold_family, Palette};

use super::widgets::{draw_cell_divider, mul_alpha, paint_cell_text};
use super::{CategoryFilter, PasswordManagerApp, SortColumn, ToastKind};

impl PasswordManagerApp {
    pub(super) fn render_table_workspace(
        &mut self,
        ctx: &egui::Context,
        p: &Palette,
        filtered: &[PasswordEntry],
        show_menu_btn: bool,
    ) {
        let is_recycle_bin = self.filter == CategoryFilter::RecycleBin;
        let now_ts = Utc::now().timestamp();
        let heading = match &self.filter {
            CategoryFilter::All => "All Items".to_owned(),
            CategoryFilter::Favorites => "Favorites".to_owned(),
            CategoryFilter::Category(c) => c.clone(),
            CategoryFilter::RecycleBin => "Recycle Bin".to_owned(),
        };
        let current_browser = self.preferred_browser();
        let browser_options = self.installed_browsers.clone();
        let mut newly_selected_browser: Option<BrowserChoice> = None;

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
                // 1. Clean Top Toolbar Bar with Centered Global Search
                Frame::new()
                    .fill(p.bg_canvas)
                    .inner_margin(Margin::symmetric(16, 10))
                    .show(ui, |ui| {
                        let bar_w = ui.available_width();
                        let bar_h = 34.0;
                        let (bar_rect, _) =
                            ui.allocate_exact_size(Vec2::new(bar_w, bar_h), Sense::hover());

                        let mut left_ui = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(bar_rect)
                                .layout(Layout::left_to_right(Align::Center)),
                        );
                        left_ui.horizontal(|ui| {
                            if show_menu_btn
                                && icon_button(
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
                        });
                        let left_edge = left_ui.min_rect().right();

                        let mut right_ui = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(bar_rect)
                                .layout(Layout::right_to_left(Align::Center)),
                        );
                        right_ui.horizontal(|ui| {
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
                                } else if ui
                                    .button("Edit")
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .on_hover_text("Edit selected record")
                                    .clicked()
                                {
                                    act_edit = Some(sel.clone());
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
                        let right_edge = right_ui.min_rect().left();

                        // Centered Global Omnibox Search Bar
                        let free_span = (right_edge - left_edge - 24.0).max(110.0);
                        let search_w = (bar_w * 0.42).clamp(200.0, 460.0).min(free_span);
                        let ideal_left = bar_rect.center().x - search_w * 0.5;
                        let min_left = left_edge + 12.0;
                        let max_left = (right_edge - 12.0 - search_w).max(min_left);
                        let search_x = ideal_left.clamp(min_left, max_left);
                        let search_rect = egui::Rect::from_min_size(
                            egui::pos2(search_x, bar_rect.top() + 1.0),
                            Vec2::new(search_w, bar_h - 2.0),
                        );
                        self.search_bar_rect = Some(search_rect);

                        let is_active =
                            self.search_dropdown_open && !self.search_query.trim().is_empty();
                        let border_col = if is_active { p.accent } else { p.border_subtle };
                        ui.painter().rect(
                            search_rect,
                            CornerRadius::same(8),
                            p.bg_input,
                            Stroke::new(if is_active { 1.5_f32 } else { 1.0_f32 }, border_col),
                            egui::StrokeKind::Inside,
                        );

                        let inner_search_rect = search_rect.shrink2(Vec2::new(10.0, 4.0));
                        let mut search_ui = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(inner_search_rect)
                                .layout(Layout::left_to_right(Align::Center)),
                        );
                        search_ui.horizontal(|ui| {
                            let (ir, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                            paint_icon(
                                ui.painter(),
                                ir,
                                Icon::Search,
                                if is_active { p.accent } else { p.text_muted },
                            );

                            let right_pad = if self.search_query.is_empty() {
                                if search_w >= 210.0 {
                                    44.0
                                } else {
                                    4.0
                                }
                            } else {
                                24.0
                            };
                            let edit_w = (ui.available_width() - right_pad).max(60.0);
                            let resp = ui.add(
                                TextEdit::singleline(&mut self.search_query)
                                    .id(Id::new("table_search_input"))
                                    .frame(false)
                                    .hint_text("Search all records...")
                                    .desired_width(edit_w),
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

                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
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
                                        self.search_dropdown_open = false;
                                        self.search_highlight_idx = 0;
                                    }
                                } else if search_w >= 210.0 {
                                    Frame::new()
                                        .fill(p.bg_elevated)
                                        .stroke(Stroke::new(1.0_f32, p.border_subtle))
                                        .corner_radius(CornerRadius::same(4))
                                        .inner_margin(Margin::symmetric(5, 1))
                                        .show(ui, |ui| {
                                            ui.label(
                                                RichText::new("Ctrl+K")
                                                    .size(10.0)
                                                    .color(p.text_muted),
                                            );
                                        });
                                }
                            });
                        });
                    });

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

                // Empty vault / empty bin state
                if filtered.is_empty() {
                    ui.add_space(90.0);
                    ui.vertical_centered(|ui| {
                        if is_recycle_bin {
                            let (r, _) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::hover());
                            paint_icon(ui.painter(), r, Icon::Trash, p.text_muted);
                        } else {
                            draw_app_logo(ui, self.logo_tex.as_ref(), 68.0, p);
                        }
                        ui.add_space(14.0);
                        let msg = if is_recycle_bin {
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
                        let sub = if is_recycle_bin {
                            "Records you delete will stay here for 30 days in case you need to restore them."
                        } else {
                            "Add your first entry — double-click username or password to copy, or URL to open."
                        };
                        ui.label(RichText::new(sub).size(12.5).color(p.text_muted));
                        if !is_recycle_bin {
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

                // 2. Responsive Column Geometry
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
                        (*col_label).to_owned()
                    };

                    ui.painter().text(
                        egui::pos2(cell_rect.left() + 10.0, cell_rect.center().y),
                        Align2::LEFT_CENTER,
                        label_txt,
                        FontId::new(12.0, semibold_family()),
                        text_col,
                    );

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
                            let (row_rect, _) =
                                ui.allocate_exact_size(Vec2::new(table_w, row_h), Sense::hover());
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

                            // Cell 1: Title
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
                            let key_tint = if entry.favorite { p.star_gold } else { p.accent };
                            paint_icon(ui.painter(), key_r, Icon::Key, key_tint);

                            paint_cell_text(
                                ui,
                                title_rect,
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

                            // Cell 2: User Name
                            let user_rect = egui::Rect::from_min_size(
                                egui::pos2(cx, row_rect.top()),
                                Vec2::new(w_user, row_h),
                            );
                            let user_copy_key = format!("tbl_user_{}", entry.id);
                            let user_copied = self.is_recently_copied(&user_copy_key);
                            let user_tip = if entry.username.is_empty() {
                                "No username".to_owned()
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

                            // Cell 3: Password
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
                                ("Copied!", p.success, FontId::new(12.5, semibold_family()))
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

                            // Cell 4: URL
                            let url_rect = egui::Rect::from_min_size(
                                egui::pos2(cx, row_rect.top()),
                                Vec2::new(w_url, row_h),
                            );
                            let url_tip = if entry.url.is_empty() {
                                "No URL".to_owned()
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

                            // Cell 5: Notes or Expires countdown
                            let mut notes_resp_opt = None;
                            if show_notes {
                                let notes_rect = egui::Rect::from_min_size(
                                    egui::pos2(cx, row_rect.top()),
                                    Vec2::new(w_notes, row_h),
                                );
                                let (cell_text, cell_color, cell_tip) = if is_recycle_bin {
                                    let days = entry.days_until_purge(now_ts);
                                    let txt = if days <= 1 {
                                        "Expires today".to_owned()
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
                                        "Double-click to view details".to_owned()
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

                            ui.painter().line_segment(
                                [row_rect.left_bottom(), row_rect.right_bottom()],
                                Stroke::new(1.0_f32, mul_alpha(p.border_subtle, 0.55)),
                            );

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
                                            .button(RichText::new("Restore Record").color(p.accent))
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
            let count = self.session.as_mut().map_or(0, |s| s.data.empty_trash());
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

    pub(super) fn render_search_dropdown(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.search_dropdown_open || self.search_query.trim().is_empty() {
            return;
        }
        let Some(anchor_rect) = self.search_bar_rect else {
            return;
        };

        let results = self.global_search_results();
        let browser_short = self.preferred_browser().short_label();

        if !results.is_empty() {
            self.search_highlight_idx = self.search_highlight_idx.min(results.len() - 1);
            let (down, up, enter) = ctx.input(|i| {
                (
                    i.key_pressed(Key::ArrowDown),
                    i.key_pressed(Key::ArrowUp),
                    i.key_pressed(Key::Enter),
                )
            });
            if down {
                self.search_highlight_idx = (self.search_highlight_idx + 1) % results.len();
            } else if up {
                self.search_highlight_idx = if self.search_highlight_idx == 0 {
                    results.len() - 1
                } else {
                    self.search_highlight_idx - 1
                };
            } else if enter {
                let picked = results[self.search_highlight_idx].clone();
                self.search_dropdown_open = false;
                self.filter = CategoryFilter::Category(picked.category);
                self.open_view_entry(picked.id);
                return;
            }
        }

        let screen = ctx.screen_rect();
        let drop_w = anchor_rect
            .width()
            .max(360.0)
            .min((screen.width() - 24.0).max(260.0));
        let drop_x = (anchor_rect.center().x - drop_w * 0.5).clamp(
            screen.left() + 12.0,
            (screen.right() - 12.0 - drop_w).max(12.0),
        );
        let drop_pos = egui::pos2(drop_x, anchor_rect.bottom() + 6.0);

        let mut act_open_entry: Option<PasswordEntry> = None;
        let mut act_copy: Option<(String, &'static str, bool, String)> = None;
        let mut act_open_url: Option<String> = None;

        let area_resp = egui::Area::new(Id::new("global_search_dropdown"))
            .order(egui::Order::Foreground)
            .fixed_pos(drop_pos)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(p.bg_surface)
                    .stroke(Stroke::new(1.0_f32, p.border_strong))
                    .corner_radius(CornerRadius::same(11))
                    .shadow(egui::Shadow {
                        offset: [0, 12],
                        blur: 30,
                        spread: 0,
                        color: Color32::from_black_alpha(
                            if self.theme_mode == ThemeMode::Dark {
                                145
                            } else {
                                38
                            },
                        ),
                    })
                    .inner_margin(Margin::symmetric(8, 8))
                    .show(ui, |ui| {
                        ui.set_width(drop_w - 16.0);

                        ui.horizontal(|ui| {
                            ui.add_space(6.0);
                            let count_txt = match results.len() {
                                0 => "No matching records".to_owned(),
                                1 => "1 result across all categories".to_owned(),
                                n => format!("{n} results across all categories"),
                            };
                            ui.label(
                                RichText::new(count_txt)
                                    .font(FontId::new(11.5, semibold_family()))
                                    .color(p.text_muted),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new("Enter to view  •  Esc to close")
                                        .size(10.5)
                                        .color(p.text_muted),
                                );
                            });
                        });

                        ui.add_space(6.0);
                        let (div_r, _) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 1.0),
                            Sense::hover(),
                        );
                        ui.painter()
                            .rect_filled(div_r, CornerRadius::ZERO, p.border_subtle);
                        ui.add_space(4.0);

                        if results.is_empty() {
                            ui.add_space(18.0);
                            ui.vertical_centered(|ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "No records found for \"{}\"",
                                        self.search_query.trim()
                                    ))
                                    .size(13.0)
                                    .color(p.text_secondary),
                                );
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new(
                                        "Try searching by title, username, URL, category, or notes.",
                                    )
                                    .size(11.5)
                                    .color(p.text_muted),
                                );
                            });
                            ui.add_space(18.0);
                            return;
                        }

                        let list_max_h = (screen.bottom() - drop_pos.y - 68.0).clamp(160.0, 380.0);
                        ScrollArea::vertical()
                            .id_salt("search_dropdown_scroll")
                            .max_height(list_max_h)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 3.0;

                                for (idx, entry) in results.iter().enumerate() {
                                    let row_w = ui.available_width();
                                    let row_h = 54.0;
                                    let (row_rect, row_resp) = ui.allocate_exact_size(
                                        Vec2::new(row_w, row_h),
                                        Sense::click(),
                                    );
                                    let hovered =
                                        row_resp.hovered() || ui.rect_contains_pointer(row_rect);
                                    if hovered {
                                        self.search_highlight_idx = idx;
                                    }
                                    let highlighted = idx == self.search_highlight_idx;

                                    let bg = if highlighted {
                                        p.bg_selected
                                    } else if hovered {
                                        p.bg_hover
                                    } else {
                                        Color32::TRANSPARENT
                                    };
                                    ui.painter().rect_filled(row_rect, CornerRadius::same(8), bg);

                                    let inner = row_rect.shrink2(Vec2::new(10.0, 7.0));
                                    let mut child = ui.new_child(
                                        egui::UiBuilder::new()
                                            .max_rect(inner)
                                            .layout(Layout::left_to_right(Align::Center)),
                                    );

                                    let mut action_clicked = false;
                                    child.horizontal(|ui| {
                                        let (kr, _) = ui.allocate_exact_size(
                                            Vec2::splat(16.0),
                                            Sense::hover(),
                                        );
                                        let key_col =
                                            if entry.favorite { p.star_gold } else { p.accent };
                                        paint_icon(ui.painter(), kr, Icon::Key, key_col);
                                        ui.add_space(4.0);

                                        let actions_reserve =
                                            if entry.url.is_empty() { 106.0 } else { 154.0 };
                                        let text_w =
                                            (ui.available_width() - actions_reserve).max(90.0);

                                        ui.allocate_ui_with_layout(
                                            Vec2::new(text_w, 40.0),
                                            Layout::top_down(Align::LEFT),
                                            |ui| {
                                                ui.spacing_mut().item_spacing.y = 2.0;
                                                ui.horizontal(|ui| {
                                                    ui.add(
                                                        egui::Label::new(
                                                            RichText::new(&entry.title)
                                                                .font(FontId::new(
                                                                    13.5,
                                                                    semibold_family(),
                                                                ))
                                                                .color(p.text_primary),
                                                        )
                                                        .truncate(),
                                                    );
                                                    Frame::new()
                                                        .fill(p.bg_elevated)
                                                        .stroke(Stroke::new(
                                                            1.0_f32,
                                                            p.border_subtle,
                                                        ))
                                                        .corner_radius(CornerRadius::same(5))
                                                        .inner_margin(Margin::symmetric(6, 1))
                                                        .show(ui, |ui| {
                                                            ui.label(
                                                                RichText::new(&entry.category)
                                                                    .size(10.5)
                                                                    .color(p.text_muted),
                                                            );
                                                        });
                                                });

                                                let sub = match (
                                                    entry.username.is_empty(),
                                                    entry.url.is_empty(),
                                                ) {
                                                    (false, false) => {
                                                        format!(
                                                            "{}  •  {}",
                                                            entry.username, entry.url
                                                        )
                                                    }
                                                    (false, true) => entry.username.clone(),
                                                    (true, false) => entry.url.clone(),
                                                    (true, true) => entry
                                                        .notes
                                                        .replace('\r', "")
                                                        .replace('\n', " "),
                                                };
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(sub)
                                                            .size(11.5)
                                                            .color(p.text_muted),
                                                    )
                                                    .truncate(),
                                                );
                                            },
                                        );

                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                ui.spacing_mut().item_spacing.x = 4.0;
                                                if !entry.url.is_empty()
                                                    && ui
                                                        .small_button("Open")
                                                        .on_hover_cursor(
                                                            egui::CursorIcon::PointingHand,
                                                        )
                                                        .on_hover_text(format!(
                                                            "Open in {browser_short}"
                                                        ))
                                                        .clicked()
                                                {
                                                    act_open_url = Some(entry.url.clone());
                                                    action_clicked = true;
                                                }

                                                let pw_key = format!("srch_p_{}", entry.id);
                                                let pw_copied = self.is_recently_copied(&pw_key);
                                                if ui
                                                    .small_button(
                                                        RichText::new(if pw_copied {
                                                            "Copied"
                                                        } else {
                                                            "Pass"
                                                        })
                                                        .color(if pw_copied {
                                                            p.success
                                                        } else {
                                                            p.text_primary
                                                        }),
                                                    )
                                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                    .on_hover_text("Copy password")
                                                    .clicked()
                                                {
                                                    act_copy = Some((
                                                        entry.password.clone(),
                                                        "Password",
                                                        true,
                                                        pw_key,
                                                    ));
                                                    action_clicked = true;
                                                }

                                                if !entry.username.is_empty() {
                                                    let u_key = format!("srch_u_{}", entry.id);
                                                    let u_copied = self.is_recently_copied(&u_key);
                                                    if ui
                                                        .small_button(
                                                            RichText::new(if u_copied {
                                                                "Copied"
                                                            } else {
                                                                "User"
                                                            })
                                                            .color(if u_copied {
                                                                p.success
                                                            } else {
                                                                p.text_primary
                                                            }),
                                                        )
                                                        .on_hover_cursor(
                                                            egui::CursorIcon::PointingHand,
                                                        )
                                                        .on_hover_text("Copy username")
                                                        .clicked()
                                                    {
                                                        act_copy = Some((
                                                            entry.username.clone(),
                                                            "Username",
                                                            false,
                                                            u_key,
                                                        ));
                                                        action_clicked = true;
                                                    }
                                                }
                                            },
                                        );
                                    });

                                    if row_resp
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .clicked()
                                        && !action_clicked
                                    {
                                        act_open_entry = Some(entry.clone());
                                    }
                                }
                            });
                    });
            });

        let clicked_outside = ctx.input(|i| {
            if i.pointer.any_pressed() {
                if let Some(pos) = i.pointer.interact_pos() {
                    return !anchor_rect.contains(pos) && !area_resp.response.rect.contains(pos);
                }
            }
            false
        });
        if clicked_outside {
            self.search_dropdown_open = false;
        }

        if let Some((text, label, is_secret, key)) = act_copy {
            self.copy_to_clipboard(&text, label, is_secret, Some(key));
        }
        if let Some(url) = act_open_url {
            self.open_url(&url);
        }
        if let Some(entry) = act_open_entry {
            self.search_dropdown_open = false;
            self.filter = CategoryFilter::Category(entry.category);
            self.open_view_entry(entry.id);
        }
    }
}
