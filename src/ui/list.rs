//! Full-width 5-column sortable records table with per-cell double-click actions
//! (copy username/password, open URL in selected browser, view details modal),
//! plus the global search dropdown anchored to the top-bar search field.

use chrono::Utc;
use egui::{
    Align, Align2, ComboBox, CornerRadius, FontFamily, FontId, Frame, Id, Key, Layout, Margin,
    Rect, RichText, ScrollArea, Sense, Stroke, Vec2,
};
use mypasskey::browser::BrowserChoice;
use mypasskey::model::{ItemKind, PasswordEntry, RECYCLE_BIN_RETENTION_DAYS};

use crate::icons::{icon_button, paint_icon, Icon};
use crate::theme::{bold_family, semibold_family, Palette, RADIUS_LG, RADIUS_MD};

use super::widgets::{
    domain_of, hline, mul_alpha, paint_avatar, paint_icon_tile, paint_pill_right,
    paint_text_truncated, Btn, Tone,
};
use super::{CategoryFilter, PasswordManagerApp, SortColumn, ToastKind};

type CopyAction = (String, &'static str, bool, String);

#[derive(Default)]
struct ListActions {
    select_click: Option<(String, bool, bool)>,
    toggle_check: Option<String>,
    toggle_select_all: bool,
    clear_bulk: bool,
    bulk_move_category: Option<String>,
    bulk_set_favorite: Option<bool>,
    bulk_trash: bool,
    bulk_restore: bool,
    bulk_delete_forever: bool,
    view: Option<String>,
    copy: Option<CopyAction>,
    open_url: Option<String>,
    edit: Option<PasswordEntry>,
    toggle_fav: Option<String>,
    trash: Option<String>,
    restore: Option<String>,
    delete_forever: Option<String>,
    empty_bin: bool,
    sort: Option<SortColumn>,
    new_entry: bool,
    run_breach_check: bool,
    set_browser: Option<BrowserChoice>,
    set_kind_filter: Option<Option<ItemKind>>,
}

impl PasswordManagerApp {
    pub(super) fn render_list_panel(
        &mut self,
        ctx: &egui::Context,
        p: &Palette,
        filtered: &[PasswordEntry],
    ) {
        let frame = Frame::new().fill(p.bg_canvas).inner_margin(Margin::ZERO);
        let mut acts = ListActions::default();

        egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
            self.table_contents(ui, p, filtered, &mut acts);
        });

        self.apply_list_actions(acts, filtered);
    }

    fn table_contents(
        &mut self,
        ui: &mut egui::Ui,
        p: &Palette,
        filtered: &[PasswordEntry],
        acts: &mut ListActions,
    ) {
        let is_bin = self.filter == CategoryFilter::RecycleBin;
        let now_ts = Utc::now().timestamp();
        let current_browser = self.preferred_browser();
        let browser_short = current_browser.short_label();
        let browser_options = self.installed_browsers.clone();
        let categories: Vec<String> = self
            .session
            .as_ref()
            .map(|s| s.data.categories.clone())
            .unwrap_or_default();
        let selected_entry = self
            .selected_entry_id
            .as_ref()
            .and_then(|id| filtered.iter().find(|e| &e.id == id).cloned());
        let bulk_count = filtered
            .iter()
            .filter(|e| self.selected_ids.contains(&e.id))
            .count();
        let all_selected_favorited = bulk_count > 0
            && filtered
                .iter()
                .filter(|e| self.selected_ids.contains(&e.id))
                .all(|e| e.favorite);

        // ---- Header Toolbar -----------------------------------------------
        Frame::new()
            .fill(p.bg_surface)
            .inner_margin(Margin {
                left: 18,
                right: 16,
                top: 12,
                bottom: 12,
            })
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(self.filter.heading())
                            .font(FontId::new(17.0, bold_family()))
                            .color(p.text_primary),
                    );
                    ui.label(
                        RichText::new(filtered.len().to_string())
                            .size(12.5)
                            .color(p.text_muted),
                    );

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;

                        let mut browser_val = current_browser.clone();
                        ComboBox::from_id_salt("toolbar_browser_picker")
                            .selected_text(format!("Browser: {}", browser_val.short_label()))
                            .width(138.0)
                            .show_ui(ui, |ui| {
                                for b in &browser_options {
                                    if ui
                                        .selectable_label(browser_val == *b, b.label())
                                        .clicked()
                                    {
                                        browser_val = b.clone();
                                        acts.set_browser = Some(b.clone());
                                    }
                                }
                                if matches!(browser_val, BrowserChoice::Custom(_)) {
                                    let _ = ui.selectable_label(true, browser_val.label());
                                }
                            });

                        let kind_label = match self.kind_filter {
                            None => "Type: All".to_owned(),
                            Some(k) => format!("Type: {}", k.short_label()),
                        };
                        ComboBox::from_id_salt("toolbar_kind_picker")
                            .selected_text(kind_label)
                            .width(114.0)
                            .show_ui(ui, |ui| {
                                if ui
                                    .selectable_label(self.kind_filter.is_none(), "All types")
                                    .clicked()
                                {
                                    acts.set_kind_filter = Some(None);
                                }
                                for &kind in ItemKind::ALL {
                                    if ui
                                        .selectable_label(
                                            self.kind_filter == Some(kind),
                                            kind.label(),
                                        )
                                        .clicked()
                                    {
                                        acts.set_kind_filter = Some(Some(kind));
                                    }
                                }
                            });

                        if bulk_count <= 1 {
                            if let Some(sel) = &selected_entry {
                                if is_bin {
                                    if Btn::danger_soft("Delete forever")
                                        .small()
                                        .icon(Icon::Trash)
                                        .show(ui, p)
                                        .clicked()
                                    {
                                        acts.delete_forever = Some(sel.id.clone());
                                    }
                                    if Btn::primary("Restore")
                                        .small()
                                        .icon(Icon::Restore)
                                        .show(ui, p)
                                        .clicked()
                                    {
                                        acts.restore = Some(sel.id.clone());
                                    }
                                    if Btn::secondary("View").small().show(ui, p).clicked() {
                                        acts.view = Some(sel.id.clone());
                                    }
                                } else {
                                    if icon_button(
                                        ui,
                                        Icon::Trash,
                                        "Move selected record to Recycle Bin",
                                        28.0,
                                        p.text_muted,
                                        p.danger_soft,
                                    )
                                    .clicked()
                                    {
                                        acts.trash = Some(sel.id.clone());
                                    }
                                    if Btn::secondary("Edit")
                                        .small()
                                        .icon(Icon::Pencil)
                                        .show(ui, p)
                                        .clicked()
                                    {
                                        acts.edit = Some(sel.clone());
                                    }
                                    if Btn::secondary("View").small().show(ui, p).clicked() {
                                        acts.view = Some(sel.id.clone());
                                    }
                                }
                            }
                        }
                    });
                });

                if bulk_count > 0 {
                    ui.add_space(10.0);
                    Frame::new()
                        .fill(p.accent_soft)
                        .stroke(Stroke::new(1.0_f32, mul_alpha(p.accent, 0.45)))
                        .corner_radius(CornerRadius::same(RADIUS_MD))
                        .inner_margin(Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
                                ui.label(
                                    RichText::new(format!("{bulk_count} selected"))
                                        .font(FontId::new(12.5, semibold_family()))
                                        .color(p.accent_text),
                                );
                                if bulk_count < filtered.len()
                                    && Btn::ghost(&format!("Select all ({})", filtered.len()))
                                        .small()
                                        .tooltip("Select all visible items (Ctrl+A)")
                                        .show(ui, p)
                                        .clicked()
                                {
                                    acts.toggle_select_all = true;
                                }
                                if Btn::ghost("Clear")
                                    .small()
                                    .tooltip("Clear selection (Esc)")
                                    .show(ui, p)
                                    .clicked()
                                {
                                    acts.clear_bulk = true;
                                }

                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    if is_bin {
                                        if Btn::danger_soft("Delete forever")
                                            .small()
                                            .icon(Icon::Trash)
                                            .tooltip("Permanently erase all selected items")
                                            .show(ui, p)
                                            .clicked()
                                        {
                                            acts.bulk_delete_forever = true;
                                        }
                                        if Btn::primary("Restore")
                                            .small()
                                            .icon(Icon::Restore)
                                            .tooltip("Restore all selected items from Recycle Bin")
                                            .show(ui, p)
                                            .clicked()
                                        {
                                            acts.bulk_restore = true;
                                        }
                                    } else {
                                        if Btn::danger_soft("Move to bin")
                                            .small()
                                            .icon(Icon::Trash)
                                            .tooltip("Move selected items to Recycle Bin (Del)")
                                            .show(ui, p)
                                            .clicked()
                                        {
                                            acts.bulk_trash = true;
                                        }
                                        let (fav_label, fav_icon, fav_target) =
                                            if all_selected_favorited {
                                                ("Unfavorite", Icon::Star, false)
                                            } else {
                                                ("Favorite", Icon::StarFilled, true)
                                            };
                                        if Btn::secondary(fav_label)
                                            .small()
                                            .icon(fav_icon)
                                            .tooltip(if fav_target {
                                                "Add all selected items to Favorites"
                                            } else {
                                                "Remove all selected items from Favorites"
                                            })
                                            .show(ui, p)
                                            .clicked()
                                        {
                                            acts.bulk_set_favorite = Some(fav_target);
                                        }
                                        ComboBox::from_id_salt("bulk_move_category_combo")
                                            .selected_text("Move to category…")
                                            .width(148.0)
                                            .show_ui(ui, |ui| {
                                                for cat in &categories {
                                                    if ui.selectable_label(false, cat).clicked() {
                                                        acts.bulk_move_category = Some(cat.clone());
                                                    }
                                                }
                                            });
                                    }
                                });
                            });
                        });
                }

                if is_bin {
                    ui.add_space(10.0);
                    Frame::new()
                        .fill(p.bg_elevated)
                        .stroke(Stroke::new(1.0_f32, p.border_subtle))
                        .corner_radius(CornerRadius::same(RADIUS_MD))
                        .inner_margin(Margin::symmetric(12, 9))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                let (ir, _) =
                                    ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                                paint_icon(ui.painter(), ir, Icon::Clock, p.text_muted);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(format!(
                                            "Items are erased after {RECYCLE_BIN_RETENTION_DAYS} days."
                                        ))
                                        .size(12.0)
                                        .color(p.text_secondary),
                                    )
                                    .truncate(),
                                );
                                if !filtered.is_empty() {
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if self.confirm_empty_bin {
                                            if Btn::danger("Erase all")
                                                .small()
                                                .show(ui, p)
                                                .clicked()
                                            {
                                                acts.empty_bin = true;
                                            }
                                            if Btn::ghost("Cancel").small().show(ui, p).clicked() {
                                                self.confirm_empty_bin = false;
                                            }
                                        } else if Btn::danger_soft("Empty bin")
                                            .small()
                                            .show(ui, p)
                                            .clicked()
                                        {
                                            self.confirm_empty_bin = true;
                                        }
                                    });
                                }
                            });
                        });
                }
            });
        hline(ui, p.border_subtle);

        // ---- Empty state --------------------------------------------------
        if filtered.is_empty() {
            self.list_empty_state(ui, p, acts);
            return;
        }

        // ---- Responsive 5-Column Geometry (+ leading checkbox column) -----
        let table_w = ui.available_width();
        let w_check = 36.0;
        let data_w = (table_w - w_check).max(320.0);
        let show_notes = data_w >= 660.0;
        let (w_title, w_user, w_pass, w_url, w_notes) = if show_notes {
            let wt = (data_w * 0.25).floor();
            let wu = (data_w * 0.20).floor();
            let wp = (data_w * 0.14).floor().clamp(104.0, 156.0);
            let wurl = (data_w * 0.23).floor();
            let wn = (data_w - wt - wu - wp - wurl).max(84.0);
            (wt, wu, wp, wurl, wn)
        } else {
            let wt = (data_w * 0.30).floor();
            let wu = (data_w * 0.24).floor();
            let wp = (data_w * 0.18).floor().max(88.0);
            let wurl = (data_w - wt - wu - wp).max(90.0);
            (wt, wu, wp, wurl, 0.0)
        };

        // ---- Sticky Column Header Row -------------------------------------
        let header_h = 32.0;
        let (hdr_rect, _) = ui.allocate_exact_size(Vec2::new(table_w, header_h), Sense::hover());
        ui.painter()
            .rect_filled(hdr_rect, CornerRadius::ZERO, p.bg_elevated);

        // Header Select-All checkbox
        let hdr_check_rect = Rect::from_min_size(hdr_rect.min, Vec2::new(w_check, header_h));
        let hdr_check_state = if bulk_count == 0 {
            CheckState::Unchecked
        } else if bulk_count == filtered.len() {
            CheckState::Checked
        } else {
            CheckState::Indeterminate
        };
        let hdr_check_resp = ui
            .interact(
                hdr_check_rect,
                ui.id().with("tbl_hdr_select_all"),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(if hdr_check_state == CheckState::Checked {
                "Deselect all (Esc)"
            } else {
                "Select all visible items (Ctrl+A)"
            });
        paint_checkbox(
            ui.painter(),
            hdr_check_rect.center(),
            hdr_check_state,
            hdr_check_resp.hovered(),
            p,
        );
        if hdr_check_resp.clicked() {
            acts.toggle_select_all = true;
        }
        ui.painter().line_segment(
            [
                egui::pos2(hdr_check_rect.right(), hdr_rect.top() + 6.0),
                egui::pos2(hdr_check_rect.right(), hdr_rect.bottom() - 6.0),
            ],
            Stroke::new(1.0_f32, p.border_subtle),
        );

        let fifth_col_label = if is_bin { "Expires" } else { "Notes" };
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

        let mut x = hdr_rect.left() + w_check;
        for (idx, (col_kind, col_label, col_w)) in cols.iter().enumerate() {
            let cell_rect =
                Rect::from_min_size(egui::pos2(x, hdr_rect.top()), Vec2::new(*col_w, header_h));
            let resp = ui.interact(
                cell_rect,
                ui.id().with("tbl_col_hdr").with(idx),
                Sense::click(),
            );
            if resp.hovered() {
                ui.painter()
                    .rect_filled(cell_rect, CornerRadius::ZERO, p.bg_hover);
            }
            if resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                acts.sort = Some(*col_kind);
            }

            let is_sorted = self.sort_col == *col_kind;
            let text_col = if is_sorted {
                p.text_primary
            } else {
                p.text_secondary
            };
            let label_txt = if is_sorted {
                let arrow = if self.sort_asc { "↑" } else { "↓" };
                format!("{col_label}  {arrow}")
            } else {
                (*col_label).to_owned()
            };

            ui.painter().text(
                egui::pos2(cell_rect.left() + 12.0, cell_rect.center().y),
                Align2::LEFT_CENTER,
                label_txt,
                FontId::new(12.0, semibold_family()),
                text_col,
            );

            if idx + 1 < cols.len() {
                ui.painter().line_segment(
                    [
                        egui::pos2(cell_rect.right(), hdr_rect.top() + 6.0),
                        egui::pos2(cell_rect.right(), hdr_rect.bottom() - 6.0),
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

        // ---- Scrollable Table Rows ----------------------------------------
        let row_h = 38.0;
        let scroll_to_selected = std::mem::take(&mut self.scroll_selected_into_view);

        let (ctrl_held, shift_held) = ui.input(|i| (i.modifiers.command, i.modifiers.shift));

        ScrollArea::vertical()
            .id_salt("records_table_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;

                for (row_idx, entry) in filtered.iter().enumerate() {
                    let is_checked = self.selected_ids.contains(&entry.id);
                    let is_primary =
                        self.selected_entry_id.as_deref() == Some(entry.id.as_str());
                    let is_selected = is_checked || (bulk_count == 0 && is_primary);
                    let (row_rect, row_alloc_resp) =
                        ui.allocate_exact_size(Vec2::new(table_w, row_h), Sense::hover());
                    if is_primary && scroll_to_selected {
                        row_alloc_resp.scroll_to_me(None);
                    }
                    let is_hovered = ui.rect_contains_pointer(row_rect);

                    let row_bg = if is_selected {
                        p.bg_selected
                    } else if is_hovered {
                        p.bg_hover
                    } else if row_idx % 2 == 1 {
                        p.bg_surface
                    } else {
                        p.bg_canvas
                    };

                    ui.painter()
                        .rect_filled(row_rect, CornerRadius::ZERO, row_bg);
                    if is_selected {
                        ui.painter().rect_filled(
                            Rect::from_min_size(row_rect.min, Vec2::new(3.0, row_h)),
                            CornerRadius::ZERO,
                            p.accent,
                        );
                        ui.painter().line_segment(
                            [row_rect.left_top(), row_rect.right_top()],
                            Stroke::new(1.0_f32, mul_alpha(p.accent, 0.35)),
                        );
                        ui.painter().line_segment(
                            [row_rect.left_bottom(), row_rect.right_bottom()],
                            Stroke::new(1.0_f32, mul_alpha(p.accent, 0.35)),
                        );
                    } else {
                        ui.painter().line_segment(
                            [row_rect.left_bottom(), row_rect.right_bottom()],
                            Stroke::new(1.0_f32, mul_alpha(p.border_subtle, 0.5)),
                        );
                    }

                    let mut cx = row_rect.left();

                    // ---- Cell 0: Multi-select Checkbox --------------------
                    let check_rect = Rect::from_min_size(
                        egui::pos2(cx, row_rect.top()),
                        Vec2::new(w_check, row_h),
                    );
                    let check_resp = ui
                        .interact(
                            check_rect,
                            ui.id().with("tbl_chk").with(&entry.id),
                            Sense::click(),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(if is_checked {
                            "Deselect item"
                        } else {
                            "Select item for bulk actions"
                        });
                    paint_checkbox(
                        ui.painter(),
                        check_rect.center(),
                        if is_checked {
                            CheckState::Checked
                        } else {
                            CheckState::Unchecked
                        },
                        check_resp.hovered(),
                        p,
                    );
                    if check_resp.clicked() {
                        acts.toggle_check = Some(entry.id.clone());
                    }
                    draw_cell_divider(ui.painter(), check_rect, p);
                    cx += w_check;

                    // ---- Cell 1: Title ------------------------------------
                    let title_rect = Rect::from_min_size(
                        egui::pos2(cx, row_rect.top()),
                        Vec2::new(w_title, row_h),
                    );
                    let title_resp = ui
                        .interact(
                            title_rect,
                            ui.id().with("tbl_title").with(&entry.id),
                            Sense::click(),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(format!(
                            "{} ({})\nDouble-click to view details · Ctrl/Shift-click to multi-select",
                            entry.title, entry.category
                        ));
                    if title_resp.double_clicked() {
                        acts.view = Some(entry.id.clone());
                    } else if title_resp.clicked() {
                        acts.select_click = Some((entry.id.clone(), ctrl_held, shift_held));
                    }

                    let av = Rect::from_center_size(
                        egui::pos2(title_rect.left() + 22.0, title_rect.center().y),
                        Vec2::splat(22.0),
                    );
                    paint_avatar(ui.painter(), av, &entry.title, &entry.url);

                    let mut title_right = title_rect.right() - 8.0;
                    if !is_bin {
                        if entry.item_kind != ItemKind::Login {
                            let (fg, bg) = Tone::Accent.colors(p);
                            let r = paint_pill_right(
                                ui.painter(),
                                egui::pos2(title_right, title_rect.center().y),
                                entry.item_kind.short_label(),
                                None,
                                fg,
                                bg,
                            );
                            title_right = r.left() - 5.0;
                        }
                        if self.health.is_breached(&entry.id) {
                            let (fg, bg) = Tone::Danger.colors(p);
                            let r = paint_pill_right(
                                ui.painter(),
                                egui::pos2(title_right, title_rect.center().y),
                                "Breached",
                                None,
                                fg,
                                bg,
                            );
                            title_right = r.left() - 5.0;
                        } else if self.health.is_weak(&entry.id) {
                            let (fg, bg) = Tone::Danger.colors(p);
                            let r = paint_pill_right(
                                ui.painter(),
                                egui::pos2(title_right, title_rect.center().y),
                                "Weak",
                                None,
                                fg,
                                bg,
                            );
                            title_right = r.left() - 5.0;
                        } else if self.health.reuse_count(&entry.id) > 0 {
                            let (fg, bg) = Tone::Warning.colors(p);
                            let r = paint_pill_right(
                                ui.painter(),
                                egui::pos2(title_right, title_rect.center().y),
                                "Reused",
                                None,
                                fg,
                                bg,
                            );
                            title_right = r.left() - 5.0;
                        } else if self.health.is_stale(&entry.id) {
                            let (fg, bg) = Tone::Warning.colors(p);
                            let r = paint_pill_right(
                                ui.painter(),
                                egui::pos2(title_right, title_rect.center().y),
                                "Stale",
                                None,
                                fg,
                                bg,
                            );
                            title_right = r.left() - 5.0;
                        }
                        if self.health.duplicate_count(&entry.id) > 0 {
                            let (fg, bg) = Tone::Warning.colors(p);
                            let r = paint_pill_right(
                                ui.painter(),
                                egui::pos2(title_right, title_rect.center().y),
                                "Duplicate",
                                None,
                                fg,
                                bg,
                            );
                            title_right = r.left() - 5.0;
                        }
                    }
                    if entry.favorite {
                        let star_r = Rect::from_center_size(
                            egui::pos2(title_right - 7.0, title_rect.center().y),
                            Vec2::splat(13.0),
                        );
                        paint_icon(ui.painter(), star_r, Icon::StarFilled, p.star_gold);
                        title_right = star_r.left() - 6.0;
                    }

                    let title_left = av.right() + 9.0;
                    paint_text_truncated(
                        ui.painter(),
                        egui::pos2(title_left, title_rect.center().y),
                        (title_right - title_left).max(20.0),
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

                    // ---- Cell 2: User Name / Primary Identifier -----------
                    let user_rect = Rect::from_min_size(
                        egui::pos2(cx, row_rect.top()),
                        Vec2::new(w_user, row_h),
                    );
                    let user_copy_key = format!("tbl_user_{}", entry.id);
                    let user_copied = self.is_recently_copied(&user_copy_key);
                    let (id_val, id_copy_label): (&str, &'static str) = match entry.item_kind {
                        ItemKind::Login => (entry.username.as_str(), "Username"),
                        ItemKind::ApiKey => (entry.username.as_str(), "Key ID"),
                        ItemKind::PaymentCard => (entry.card.cardholder.as_str(), "Cardholder"),
                        ItemKind::Wifi => (entry.wifi.ssid.as_str(), "SSID"),
                        ItemKind::SecureNote => ("", "Secure note"),
                    };
                    let user_tip = if entry.item_kind == ItemKind::SecureNote {
                        "Encrypted Secure Note\nDouble-click to view details".to_owned()
                    } else if id_val.is_empty() {
                        format!("No {id_copy_label}")
                    } else {
                        format!("{id_val}\nDouble-click to copy {id_copy_label}")
                    };
                    let user_resp = ui
                        .interact(
                            user_rect,
                            ui.id().with("tbl_user").with(&entry.id),
                            Sense::click(),
                        )
                        .on_hover_cursor(
                            if entry.item_kind == ItemKind::SecureNote || !id_val.is_empty() {
                                egui::CursorIcon::PointingHand
                            } else {
                                egui::CursorIcon::Default
                            },
                        )
                        .on_hover_text(user_tip);
                    if user_resp.double_clicked() {
                        acts.select_click = Some((entry.id.clone(), false, false));
                        if entry.item_kind == ItemKind::SecureNote {
                            acts.view = Some(entry.id.clone());
                        } else if !id_val.is_empty() {
                            acts.copy =
                                Some((id_val.to_owned(), id_copy_label, false, user_copy_key));
                        }
                    } else if user_resp.clicked() {
                        acts.select_click = Some((entry.id.clone(), ctrl_held, shift_held));
                    }

                    let (u_text, u_col) = if user_copied {
                        ("Copied!", p.success)
                    } else if entry.item_kind == ItemKind::SecureNote {
                        ("Secure Note", p.text_muted)
                    } else if id_val.is_empty() {
                        ("—", p.text_muted)
                    } else {
                        (id_val, p.text_primary)
                    };
                    paint_text_truncated(
                        ui.painter(),
                        egui::pos2(user_rect.left() + 12.0, user_rect.center().y),
                        (user_rect.width() - 20.0).max(12.0),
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

                    // ---- Cell 3: Password / Primary Secret ----------------
                    let pass_rect = Rect::from_min_size(
                        egui::pos2(cx, row_rect.top()),
                        Vec2::new(w_pass, row_h),
                    );
                    let pass_copy_key = format!("tbl_pass_{}", entry.id);
                    let pass_copied = self.is_recently_copied(&pass_copy_key);
                    let (secret_val, secret_label, secret_display): (&str, &'static str, String) =
                        match entry.item_kind {
                            ItemKind::PaymentCard => (
                                entry.card.number.as_str(),
                                "Card number",
                                entry.card.masked_number(),
                            ),
                            ItemKind::SecureNote => ("", "Secure note", String::new()),
                            ItemKind::Login | ItemKind::Wifi | ItemKind::ApiKey => (
                                entry.password.as_str(),
                                if entry.item_kind == ItemKind::ApiKey {
                                    "Secret key"
                                } else {
                                    "Password"
                                },
                                if entry.password.is_empty() {
                                    String::new()
                                } else {
                                    "••••••••".to_owned()
                                },
                            ),
                        };
                    let has_secret = !secret_val.is_empty();
                    let pass_tip = if has_secret {
                        format!("Double-click to copy {secret_label}")
                    } else {
                        "Double-click to view details".to_owned()
                    };
                    let pass_resp = ui
                        .interact(
                            pass_rect,
                            ui.id().with("tbl_pass").with(&entry.id),
                            Sense::click(),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(pass_tip);
                    if pass_resp.double_clicked() {
                        acts.select_click = Some((entry.id.clone(), false, false));
                        if has_secret {
                            acts.copy =
                                Some((secret_val.to_owned(), secret_label, true, pass_copy_key));
                        } else {
                            acts.view = Some(entry.id.clone());
                        }
                    } else if pass_resp.clicked() {
                        acts.select_click = Some((entry.id.clone(), ctrl_held, shift_held));
                    }

                    let (p_text, p_font, p_col) = if pass_copied {
                        ("Copied!", FontId::new(13.0, semibold_family()), p.success)
                    } else if has_secret {
                        (
                            secret_display.as_str(),
                            FontId::new(13.0, FontFamily::Monospace),
                            p.text_secondary,
                        )
                    } else {
                        (
                            "—",
                            FontId::new(13.0, FontFamily::Proportional),
                            p.text_muted,
                        )
                    };
                    paint_text_truncated(
                        ui.painter(),
                        egui::pos2(pass_rect.left() + 12.0, pass_rect.center().y),
                        (pass_rect.width() - 20.0).max(12.0),
                        p_text,
                        p_font,
                        p_col,
                    );
                    draw_cell_divider(ui.painter(), pass_rect, p);
                    cx += w_pass;

                    // ---- Cell 4: URL / Metadata ---------------------------
                    let url_rect = Rect::from_min_size(
                        egui::pos2(cx, row_rect.top()),
                        Vec2::new(w_url, row_h),
                    );
                    let has_url = !entry.url.trim().is_empty();
                    let meta_url_display = match entry.item_kind {
                        ItemKind::Login | ItemKind::ApiKey => None,
                        ItemKind::PaymentCard => {
                            let b = entry.card.brand.trim();
                            let e = entry.card.expiry.trim();
                            match (b.is_empty(), e.is_empty()) {
                                (false, false) => Some(format!("{b} · {e}")),
                                (false, true) => Some(b.to_owned()),
                                (true, false) => Some(format!("Exp {e}")),
                                (true, true) => None,
                            }
                        }
                        ItemKind::Wifi => (!entry.wifi.security.trim().is_empty())
                            .then(|| entry.wifi.security.clone()),
                        ItemKind::SecureNote => None,
                    };
                    let url_tip = if has_url {
                        format!("{}\nDouble-click to open in {browser_short}", entry.url)
                    } else if let Some(ref meta) = meta_url_display {
                        format!("{meta}\nDouble-click to view details")
                    } else {
                        "No URL".to_owned()
                    };
                    let url_resp = ui
                        .interact(
                            url_rect,
                            ui.id().with("tbl_url").with(&entry.id),
                            Sense::click(),
                        )
                        .on_hover_cursor(if has_url || meta_url_display.is_some() {
                            egui::CursorIcon::PointingHand
                        } else {
                            egui::CursorIcon::Default
                        })
                        .on_hover_text(url_tip);
                    if url_resp.double_clicked() {
                        acts.select_click = Some((entry.id.clone(), false, false));
                        if has_url {
                            acts.open_url = Some(entry.url.clone());
                        } else if meta_url_display.is_some() {
                            acts.view = Some(entry.id.clone());
                        }
                    } else if url_resp.clicked() {
                        acts.select_click = Some((entry.id.clone(), ctrl_held, shift_held));
                    }

                    let (url_txt, url_col) = if has_url {
                        (entry.url.as_str(), p.accent_text)
                    } else if let Some(ref meta) = meta_url_display {
                        (meta.as_str(), p.text_secondary)
                    } else {
                        ("—", p.text_muted)
                    };
                    paint_text_truncated(
                        ui.painter(),
                        egui::pos2(url_rect.left() + 12.0, url_rect.center().y),
                        (url_rect.width() - 20.0).max(12.0),
                        url_txt,
                        FontId::new(13.0, FontFamily::Proportional),
                        url_col,
                    );
                    if show_notes {
                        draw_cell_divider(ui.painter(), url_rect, p);
                    }
                    cx += w_url;

                    // ---- Cell 5: Notes / Tags / Expires -------------------
                    let notes_resp_opt = if show_notes {
                        let notes_rect = Rect::from_min_size(
                            egui::pos2(cx, row_rect.top()),
                            Vec2::new(w_notes, row_h),
                        );
                        let (display_text, hover_tip, text_col) = if is_bin {
                            let days = entry.days_until_purge(now_ts);
                            let label = if days <= 1 {
                                "Erased today".to_owned()
                            } else {
                                format!("{days} days left")
                            };
                            let tip = format!("{label}\nDouble-click to view or restore");
                            let col = if days <= 3 { p.danger } else { p.warning };
                            (label, tip, col)
                        } else {
                            let flat = entry.notes.replace(['\r', '\n'], " ");
                            let tags_str = entry
                                .tags
                                .iter()
                                .map(|t| format!("#{t}"))
                                .collect::<Vec<_>>()
                                .join(" ");
                            if !flat.trim().is_empty() {
                                let tip = if tags_str.is_empty() {
                                    format!("{}\nDouble-click to view details", entry.notes)
                                } else {
                                    format!(
                                        "{}\nTags: {tags_str}\nDouble-click to view details",
                                        entry.notes
                                    )
                                };
                                (flat, tip, p.text_secondary)
                            } else if !tags_str.is_empty() {
                                let tip = format!("Tags: {tags_str}\nDouble-click to view details");
                                (tags_str, tip, p.accent_text)
                            } else {
                                (
                                    String::new(),
                                    "Double-click to view details".to_owned(),
                                    p.text_secondary,
                                )
                            }
                        };

                        let notes_resp = ui
                            .interact(
                                notes_rect,
                                ui.id().with("tbl_notes").with(&entry.id),
                                Sense::click(),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(hover_tip);
                        if notes_resp.double_clicked() {
                            acts.view = Some(entry.id.clone());
                        } else if notes_resp.clicked() {
                            acts.select_click = Some((entry.id.clone(), ctrl_held, shift_held));
                        }

                        if !display_text.trim().is_empty() {
                            paint_text_truncated(
                                ui.painter(),
                                egui::pos2(notes_rect.left() + 12.0, notes_rect.center().y),
                                (notes_rect.width() - 20.0).max(12.0),
                                &display_text,
                                FontId::new(12.5, FontFamily::Proportional),
                                text_col,
                            );
                        }
                        Some(notes_resp)
                    } else {
                        None
                    };

                    // Right-click context menu on every cell (bulk menu when multi-selected)
                    let use_bulk_menu = bulk_count > 1 && is_checked;
                    let mut attach_menu = |resp: egui::Response| {
                        resp.context_menu(|ui| {
                            if use_bulk_menu {
                                bulk_context_menu(
                                    ui,
                                    p,
                                    bulk_count,
                                    is_bin,
                                    all_selected_favorited,
                                    &categories,
                                    acts,
                                );
                            } else {
                                entry_context_menu(ui, p, entry, is_bin, &browser_short, acts);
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
    }

    fn list_empty_state(&self, ui: &mut egui::Ui, p: &Palette, acts: &mut ListActions) {
        let (icon, tone, title, sub, cta) = match &self.filter {
            CategoryFilter::RecycleBin => (
                Icon::Trash,
                Tone::Neutral,
                "Recycle Bin is empty",
                "Deleted items stay here for 30 days so you can restore them.",
                false,
            ),
            CategoryFilter::Weak => (
                Icon::ShieldCheck,
                Tone::Success,
                "No weak passwords",
                "Every saved password meets the strength threshold.",
                false,
            ),
            CategoryFilter::Reused => (
                Icon::ShieldCheck,
                Tone::Success,
                "No reused passwords",
                "Each item uses a unique password. Nice work.",
                false,
            ),
            CategoryFilter::Stale => (
                Icon::ShieldCheck,
                Tone::Success,
                "No stale passwords",
                "Every saved password has been updated within the past year.",
                false,
            ),
            CategoryFilter::Breached => {
                if self.breach_checked_once {
                    (
                        Icon::ShieldCheck,
                        Tone::Success,
                        "No breached passwords found",
                        "None of your checked passwords appeared in known HIBP data breaches.",
                        false,
                    )
                } else {
                    (
                        Icon::ShieldCheck,
                        Tone::Accent,
                        "Breach check is opt-in",
                        "Run a manual k-Anonymity check against Have I Been Pwned. Only the first 5 SHA-1 hash characters are sent; passwords never leave this device.",
                        false,
                    )
                }
            }
            CategoryFilter::Duplicates => (
                Icon::ShieldCheck,
                Tone::Success,
                "No duplicate accounts",
                "Every website and username combination in your vault is unique.",
                false,
            ),
            CategoryFilter::Favorites => (
                Icon::Star,
                Tone::Warning,
                "No favorites yet",
                "Star an item to pin it here for quick access.",
                false,
            ),
            CategoryFilter::Tag(_) => (
                Icon::Tag,
                Tone::Accent,
                "No items with this tag",
                "Add tags when creating or editing any item to group entries across categories.",
                true,
            ),
            _ => (
                Icon::Key,
                Tone::Accent,
                "Nothing saved here yet",
                "Add a login and MyPassKey will encrypt it on this device.",
                true,
            ),
        };
        ui.add_space((ui.available_height() * 0.22).max(28.0));
        ui.vertical_centered(|ui| {
            let (fg, bg) = tone.colors(p);
            let (tile, _) = ui.allocate_exact_size(Vec2::splat(56.0), Sense::hover());
            paint_icon_tile(ui.painter(), tile, icon, fg, bg);
            ui.add_space(14.0);
            ui.label(
                RichText::new(title)
                    .font(FontId::new(15.5, semibold_family()))
                    .color(p.text_primary),
            );
            ui.add_space(2.0);
            ui.add(
                egui::Label::new(RichText::new(sub).size(12.5).color(p.text_muted))
                    .wrap()
                    .halign(Align::Center),
            );
            if cta {
                ui.add_space(16.0);
                if Btn::primary("New item")
                    .icon(Icon::Plus)
                    .show(ui, p)
                    .clicked()
                {
                    acts.new_entry = true;
                }
            } else if self.filter == CategoryFilter::Breached && self.pending_breach.is_none() {
                ui.add_space(16.0);
                if Btn::primary(if self.breach_checked_once {
                    "Re-check for breaches"
                } else {
                    "Check for breaches"
                })
                .icon(Icon::ShieldCheck)
                .show(ui, p)
                .clicked()
                {
                    acts.run_breach_check = true;
                }
            }
        });
    }

    fn apply_list_actions(&mut self, acts: ListActions, filtered: &[PasswordEntry]) {
        if acts.new_entry {
            self.start_new_entry();
        }
        if acts.run_breach_check {
            self.start_breach_check();
        }
        if let Some(browser) = acts.set_browser {
            self.set_preferred_browser(browser);
        }
        if let Some(kind_filter) = acts.set_kind_filter {
            if self.kind_filter != kind_filter {
                self.clear_bulk_selection();
            }
            self.kind_filter = kind_filter;
        }
        if let Some(col) = acts.sort {
            self.toggle_sort(col);
        }
        if acts.clear_bulk {
            self.clear_bulk_selection();
        }
        if acts.toggle_select_all {
            let all_visible_selected =
                !filtered.is_empty() && filtered.iter().all(|e| self.selected_ids.contains(&e.id));
            if all_visible_selected {
                self.clear_bulk_selection();
            } else {
                self.selected_ids = filtered.iter().map(|e| e.id.clone()).collect();
                self.selection_anchor_id = filtered.first().map(|e| e.id.clone());
            }
        }
        if let Some(id) = acts.toggle_check {
            if !self.selected_ids.remove(&id) {
                self.selected_ids.insert(id.clone());
            }
            self.selection_anchor_id = Some(id.clone());
            if self.selected_entry_id.as_deref() != Some(id.as_str()) {
                self.selected_entry_id = Some(id);
                self.reset_detail_view_state();
            }
        }
        if let Some((id, ctrl_held, shift_held)) = acts.select_click {
            if shift_held {
                let anchor_id = self
                    .selection_anchor_id
                    .as_deref()
                    .or(self.selected_entry_id.as_deref());
                let target_idx = filtered.iter().position(|e| e.id == id);
                let anchor_idx =
                    anchor_id.and_then(|aid| filtered.iter().position(|e| e.id == aid));
                if let (Some(a), Some(b)) = (anchor_idx, target_idx) {
                    let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
                    for item in &filtered[lo..=hi] {
                        self.selected_ids.insert(item.id.clone());
                    }
                } else {
                    self.selected_ids.insert(id.clone());
                    self.selection_anchor_id = Some(id.clone());
                }
            } else if ctrl_held {
                if self.selected_ids.is_empty() {
                    if let Some(prev) = self.selected_entry_id.clone() {
                        if prev != id && filtered.iter().any(|e| e.id == prev) {
                            self.selected_ids.insert(prev);
                        }
                    }
                }
                if !self.selected_ids.remove(&id) {
                    self.selected_ids.insert(id.clone());
                }
                self.selection_anchor_id = Some(id.clone());
            } else {
                self.selected_ids.clear();
                self.selection_anchor_id = Some(id.clone());
            }

            if self.selected_entry_id.as_deref() != Some(id.as_str()) {
                self.selected_entry_id = Some(id);
                self.reset_detail_view_state();
            }
        }

        let visible_selected_ids: Vec<String> = filtered
            .iter()
            .filter(|e| self.selected_ids.contains(&e.id))
            .map(|e| e.id.clone())
            .collect();
        if let Some(cat) = acts.bulk_move_category {
            self.bulk_move_category(&visible_selected_ids, &cat);
        }
        if let Some(fav) = acts.bulk_set_favorite {
            self.bulk_set_favorite(&visible_selected_ids, fav);
        }
        if acts.bulk_trash {
            self.request_bulk_trash_records(visible_selected_ids.clone());
        }
        if acts.bulk_restore {
            self.bulk_restore_records(&visible_selected_ids);
        }
        if acts.bulk_delete_forever {
            self.request_bulk_delete_records_forever(visible_selected_ids);
        }

        if let Some((text, label, is_secret, key)) = acts.copy {
            self.copy_to_clipboard(&text, label, is_secret, Some(key));
        }
        if let Some(url) = acts.open_url {
            self.open_url(&url);
        }
        if let Some(id) = acts.view {
            self.open_view_entry(id);
        }
        if let Some(entry) = acts.edit {
            self.start_edit_entry(&entry);
        }
        if let Some(id) = acts.toggle_fav {
            self.toggle_favorite(&id);
        }
        if let Some(id) = acts.trash {
            self.request_trash_record(&id);
        }
        if let Some(id) = acts.restore {
            self.restore_record(&id);
        }
        if let Some(id) = acts.delete_forever {
            self.request_delete_record_forever(&id);
        }
        if acts.empty_bin {
            let count = self.session.as_mut().map_or(0, |s| s.data.empty_trash());
            self.confirm_empty_bin = false;
            self.selected_entry_id = None;
            self.clear_bulk_selection();
            if count > 0 && self.persist_session() {
                self.show_toast(
                    format!("Permanently erased {count} item(s)"),
                    ToastKind::Info,
                );
            }
        }
    }

    pub(super) fn toggle_favorite(&mut self, id: &str) {
        if let Some(session) = &mut self.session {
            if let Some(e) = session.data.entries.iter_mut().find(|e| e.id == id) {
                e.favorite = !e.favorite;
                e.touch();
            }
            self.persist_session();
        }
    }

    pub(super) fn restore_record(&mut self, id: &str) {
        let restored = self
            .session
            .as_mut()
            .is_some_and(|s| s.data.restore_from_trash(id));
        if restored {
            if self.viewing_entry_id.as_deref() == Some(id) {
                self.viewing_entry_id = None;
            }
            if self.selected_entry_id.as_deref() == Some(id) {
                self.selected_entry_id = None;
            }
            if self.persist_session() {
                self.show_toast("Item restored", ToastKind::Success);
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
                let picked_id = results[self.search_highlight_idx].id.clone();
                self.reveal_entry_from_search(picked_id);
                return;
            }
        }

        let screen = ctx.screen_rect();
        let drop_w = anchor_rect
            .width()
            .max(420.0)
            .min((screen.width() - 24.0).max(260.0));
        let drop_x = (anchor_rect.center().x - drop_w * 0.5).clamp(
            screen.left() + 12.0,
            (screen.right() - 12.0 - drop_w).max(12.0),
        );
        let drop_pos = egui::pos2(drop_x, anchor_rect.bottom() + 8.0);

        let mut act_open_id: Option<String> = None;
        let mut act_copy: Option<CopyAction> = None;
        let mut act_open_url: Option<String> = None;

        let area_resp = egui::Area::new(Id::new("global_search_dropdown"))
            .order(egui::Order::Foreground)
            .fixed_pos(drop_pos)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(p.bg_surface)
                    .stroke(Stroke::new(1.0_f32, p.border_strong))
                    .corner_radius(CornerRadius::same(RADIUS_LG + 2))
                    .shadow(p.float_shadow())
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        ui.set_width(drop_w - 16.0);

                        ui.horizontal(|ui| {
                            ui.add_space(8.0);
                            let count_txt = match results.len() {
                                0 => "No matches".to_owned(),
                                1 => "1 match".to_owned(),
                                n => format!("{n} matches"),
                            };
                            ui.label(
                                RichText::new(count_txt.to_uppercase())
                                    .font(FontId::new(10.5, semibold_family()))
                                    .color(p.text_muted),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.add_space(6.0);
                                for (k, d) in [("Esc", "close"), ("Enter", "open"), ("↑↓", "move")]
                                {
                                    ui.label(RichText::new(d).size(11.0).color(p.text_muted));
                                    key_cap(ui, p, k);
                                    ui.add_space(4.0);
                                }
                            });
                        });
                        ui.add_space(2.0);
                        hline(ui, p.border_subtle);
                        ui.add_space(4.0);

                        if results.is_empty() {
                            ui.add_space(22.0);
                            ui.vertical_centered(|ui| {
                                let (tile, _) =
                                    ui.allocate_exact_size(Vec2::splat(40.0), Sense::hover());
                                paint_icon_tile(
                                    ui.painter(),
                                    tile,
                                    Icon::Search,
                                    p.text_muted,
                                    p.bg_hover,
                                );
                                ui.add_space(8.0);
                                ui.label(
                                    RichText::new(format!(
                                        "No items match \"{}\"",
                                        self.search_query.trim()
                                    ))
                                    .font(FontId::new(13.0, semibold_family()))
                                    .color(p.text_secondary),
                                );
                                ui.label(
                                    RichText::new(
                                        "Search covers titles, usernames, tags, item types, custom fields and notes.",
                                    )
                                    .size(11.5)
                                    .color(p.text_muted),
                                );
                            });
                            ui.add_space(22.0);
                            return;
                        }

                        let list_max_h = (screen.bottom() - drop_pos.y - 80.0).clamp(160.0, 420.0);
                        ScrollArea::vertical()
                            .id_salt("search_dropdown_scroll")
                            .max_height(list_max_h)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                let row_w = ui.available_width();

                                for (idx, entry) in results.iter().enumerate() {
                                    let (row_rect, row_resp) = ui.allocate_exact_size(
                                        Vec2::new(row_w, 52.0),
                                        Sense::click(),
                                    );
                                    if ui.rect_contains_pointer(row_rect) {
                                        self.search_highlight_idx = idx;
                                    }
                                    let highlighted = idx == self.search_highlight_idx;
                                    if highlighted {
                                        ui.painter().rect_filled(
                                            row_rect,
                                            CornerRadius::same(RADIUS_MD),
                                            p.bg_selected,
                                        );
                                    }

                                    let av = Rect::from_center_size(
                                        egui::pos2(row_rect.left() + 26.0, row_rect.center().y),
                                        Vec2::splat(32.0),
                                    );
                                    paint_avatar(ui.painter(), av, &entry.title, &entry.url);

                                    // Quick actions
                                    let btn_area = Rect::from_min_max(
                                        egui::pos2(row_rect.right() - 110.0, row_rect.top()),
                                        egui::pos2(row_rect.right() - 6.0, row_rect.bottom()),
                                    );
                                    let mut child = ui.new_child(
                                        egui::UiBuilder::new()
                                            .max_rect(btn_area)
                                            .layout(Layout::right_to_left(Align::Center)),
                                    );
                                    child.spacing_mut().item_spacing.x = 2.0;
                                    if !entry.url.is_empty()
                                        && icon_button(
                                            &mut child,
                                            Icon::External,
                                            "Open website",
                                            30.0,
                                            p.text_secondary,
                                            p.bg_hover,
                                        )
                                        .clicked()
                                    {
                                        act_open_url = Some(entry.url.clone());
                                    }
                                    let (primary_secret, secret_tip) = match entry.item_kind {
                                        ItemKind::PaymentCard => {
                                            (entry.card.number.as_str(), "Copy card number")
                                        }
                                        ItemKind::SecureNote => {
                                            (entry.notes.as_str(), "Copy note")
                                        }
                                        _ => (entry.password.as_str(), "Copy password"),
                                    };
                                    if !primary_secret.is_empty() {
                                        let pw_key = format!("srch_p_{}", entry.id);
                                        let (ic, tint) = if self.is_recently_copied(&pw_key) {
                                            (Icon::Check, p.success)
                                        } else {
                                            (Icon::Key, p.text_secondary)
                                        };
                                        if icon_button(&mut child, ic, secret_tip, 30.0, tint, p.bg_hover)
                                            .clicked()
                                        {
                                            act_copy = Some((
                                                primary_secret.to_owned(),
                                                match entry.item_kind {
                                                    ItemKind::PaymentCard => "Card number",
                                                    ItemKind::SecureNote => "Secure note",
                                                    _ => "Password",
                                                },
                                                true,
                                                pw_key,
                                            ));
                                        }
                                    }
                                    let (primary_id, id_tip, id_lbl) = match entry.item_kind {
                                        ItemKind::Wifi => {
                                            (entry.wifi.ssid.as_str(), "Copy SSID", "SSID")
                                        }
                                        ItemKind::PaymentCard => (
                                            entry.card.cardholder.as_str(),
                                            "Copy cardholder",
                                            "Cardholder",
                                        ),
                                        ItemKind::ApiKey => {
                                            (entry.username.as_str(), "Copy Key ID", "Key ID")
                                        }
                                        ItemKind::Login => {
                                            (entry.username.as_str(), "Copy username", "Username")
                                        }
                                        ItemKind::SecureNote => ("", "", ""),
                                    };
                                    if !primary_id.is_empty() {
                                        let u_key = format!("srch_u_{}", entry.id);
                                        let (ic, tint) = if self.is_recently_copied(&u_key) {
                                            (Icon::Check, p.success)
                                        } else {
                                            (Icon::User, p.text_secondary)
                                        };
                                        if icon_button(&mut child, ic, id_tip, 30.0, tint, p.bg_hover)
                                            .clicked()
                                        {
                                            act_copy = Some((
                                                primary_id.to_owned(),
                                                id_lbl,
                                                false,
                                                u_key,
                                            ));
                                        }
                                    }
                                    let actions_left = child.min_rect().left();

                                    let text_left = av.right() + 12.0;
                                    // Category pill to the right of the title block.
                                    let pill_text = if entry.item_kind == ItemKind::Login {
                                        entry.category.clone()
                                    } else {
                                        format!(
                                            "{} · {}",
                                            entry.item_kind.short_label(),
                                            entry.category
                                        )
                                    };
                                    let pill = paint_pill_right(
                                        ui.painter(),
                                        egui::pos2(actions_left - 8.0, row_rect.center().y),
                                        &pill_text,
                                        None,
                                        p.text_muted,
                                        p.bg_hover,
                                    );
                                    let text_w = (pill.left() - 10.0 - text_left).max(40.0);
                                    paint_text_truncated(
                                        ui.painter(),
                                        egui::pos2(text_left, row_rect.center().y - 8.0),
                                        text_w,
                                        &entry.title,
                                        FontId::new(13.5, semibold_family()),
                                        p.text_primary,
                                    );
                                    let sub = match entry.item_kind {
                                        ItemKind::PaymentCard => {
                                            let m = entry.card.masked_number();
                                            if entry.card.cardholder.is_empty() {
                                                m
                                            } else if m.is_empty() {
                                                entry.card.cardholder.clone()
                                            } else {
                                                format!("{}  ·  {m}", entry.card.cardholder)
                                            }
                                        }
                                        ItemKind::Wifi => {
                                            if entry.wifi.security.is_empty() {
                                                entry.wifi.ssid.clone()
                                            } else {
                                                format!(
                                                    "{}  ·  {}",
                                                    entry.wifi.ssid, entry.wifi.security
                                                )
                                            }
                                        }
                                        ItemKind::SecureNote => {
                                            entry.notes.replace(['\r', '\n'], " ")
                                        }
                                        ItemKind::Login | ItemKind::ApiKey => {
                                            match (entry.username.is_empty(), domain_of(&entry.url)) {
                                                (false, Some(d)) => {
                                                    format!("{}  ·  {d}", entry.username)
                                                }
                                                (false, None) => entry.username.clone(),
                                                (true, Some(d)) => d,
                                                (true, None) => {
                                                    entry.notes.replace(['\r', '\n'], " ")
                                                }
                                            }
                                        }
                                    };
                                    paint_text_truncated(
                                        ui.painter(),
                                        egui::pos2(text_left, row_rect.center().y + 10.0),
                                        text_w,
                                        &sub,
                                        FontId::new(11.5, FontFamily::Proportional),
                                        p.text_muted,
                                    );

                                    if row_resp
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .clicked()
                                    {
                                        act_open_id = Some(entry.id.clone());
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
        } else if let Some(url) = act_open_url {
            self.open_url(&url);
        } else if let Some(id) = act_open_id {
            self.reveal_entry_from_search(id);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CheckState {
    Unchecked,
    Indeterminate,
    Checked,
}

fn paint_checkbox(
    painter: &egui::Painter,
    center: egui::Pos2,
    state: CheckState,
    hovered: bool,
    p: &Palette,
) {
    let rect = Rect::from_center_size(center, Vec2::splat(16.0));
    match state {
        CheckState::Unchecked => {
            if hovered {
                painter.rect_filled(rect, CornerRadius::same(4), p.bg_input);
            }
            painter.rect_stroke(
                rect,
                CornerRadius::same(4),
                Stroke::new(1.25_f32, if hovered { p.accent } else { p.border_strong }),
                egui::StrokeKind::Inside,
            );
        }
        CheckState::Checked => {
            painter.rect_filled(rect, CornerRadius::same(4), p.accent);
            let icon_rect = Rect::from_center_size(center, Vec2::splat(11.0));
            paint_icon(painter, icon_rect, Icon::Check, p.on_accent);
        }
        CheckState::Indeterminate => {
            painter.rect_filled(rect, CornerRadius::same(4), p.accent);
            painter.line_segment(
                [
                    egui::pos2(center.x - 4.0, center.y),
                    egui::pos2(center.x + 4.0, center.y),
                ],
                Stroke::new(2.0_f32, p.on_accent),
            );
        }
    }
}

fn bulk_context_menu(
    ui: &mut egui::Ui,
    p: &Palette,
    count: usize,
    is_bin: bool,
    all_favorited: bool,
    categories: &[String],
    acts: &mut ListActions,
) {
    ui.set_min_width(210.0);
    ui.label(
        RichText::new(format!("{count} items selected"))
            .font(FontId::new(11.5, semibold_family()))
            .color(p.text_muted),
    );
    ui.separator();
    if is_bin {
        if ui
            .button(RichText::new(format!("Restore {count} items")).color(p.accent_text))
            .clicked()
        {
            acts.bulk_restore = true;
            ui.close_menu();
        }
        ui.separator();
        if ui
            .button(RichText::new(format!("Delete {count} items permanently")).color(p.danger))
            .clicked()
        {
            acts.bulk_delete_forever = true;
            ui.close_menu();
        }
    } else {
        ui.menu_button("Move to category", |ui| {
            for cat in categories {
                if ui.button(cat).clicked() {
                    acts.bulk_move_category = Some(cat.clone());
                    ui.close_menu();
                }
            }
        });
        let fav_lbl = if all_favorited {
            "Remove from favorites"
        } else {
            "Add to favorites"
        };
        if ui.button(fav_lbl).clicked() {
            acts.bulk_set_favorite = Some(!all_favorited);
            ui.close_menu();
        }
        ui.separator();
        if ui
            .button(RichText::new(format!("Move {count} items to Recycle Bin")).color(p.danger))
            .clicked()
        {
            acts.bulk_trash = true;
            ui.close_menu();
        }
    }
    ui.separator();
    if ui.button("Clear selection").clicked() {
        acts.clear_bulk = true;
        ui.close_menu();
    }
}

fn draw_cell_divider(painter: &egui::Painter, rect: Rect, p: &Palette) {
    painter.line_segment(
        [
            egui::pos2(rect.right(), rect.top()),
            egui::pos2(rect.right(), rect.bottom()),
        ],
        Stroke::new(1.0_f32, mul_alpha(p.border_subtle, 0.5)),
    );
}

fn key_cap(ui: &mut egui::Ui, p: &Palette, key: &str) {
    Frame::new()
        .fill(p.bg_elevated)
        .stroke(Stroke::new(1.0_f32, p.border_strong))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin::symmetric(5, 0))
        .show(ui, |ui| {
            ui.label(
                RichText::new(key)
                    .font(FontId::new(10.5, semibold_family()))
                    .color(p.text_secondary),
            );
        });
}

fn entry_context_menu(
    ui: &mut egui::Ui,
    p: &Palette,
    entry: &PasswordEntry,
    is_bin: bool,
    browser_short: &str,
    acts: &mut ListActions,
) {
    ui.set_min_width(190.0);
    match entry.item_kind {
        ItemKind::Login => {
            if !entry.username.is_empty() && ui.button("Copy username").clicked() {
                acts.copy = Some((
                    entry.username.clone(),
                    "Username",
                    false,
                    format!("ctx_u_{}", entry.id),
                ));
                ui.close_menu();
            }
            if !entry.password.is_empty() && ui.button("Copy password").clicked() {
                acts.copy = Some((
                    entry.password.clone(),
                    "Password",
                    true,
                    format!("ctx_p_{}", entry.id),
                ));
                ui.close_menu();
            }
        }
        ItemKind::SecureNote => {
            if !entry.notes.is_empty() && ui.button("Copy note").clicked() {
                acts.copy = Some((
                    entry.notes.clone(),
                    "Secure note",
                    true,
                    format!("ctx_n_{}", entry.id),
                ));
                ui.close_menu();
            }
        }
        ItemKind::PaymentCard => {
            if !entry.card.number.is_empty() && ui.button("Copy card number").clicked() {
                acts.copy = Some((
                    entry.card.number.clone(),
                    "Card number",
                    true,
                    format!("ctx_cn_{}", entry.id),
                ));
                ui.close_menu();
            }
            if !entry.card.cvv.is_empty() && ui.button("Copy CVV").clicked() {
                acts.copy = Some((
                    entry.card.cvv.clone(),
                    "CVV",
                    true,
                    format!("ctx_cvv_{}", entry.id),
                ));
                ui.close_menu();
            }
        }
        ItemKind::Wifi => {
            if !entry.wifi.ssid.is_empty() && ui.button("Copy SSID").clicked() {
                acts.copy = Some((
                    entry.wifi.ssid.clone(),
                    "SSID",
                    false,
                    format!("ctx_ssid_{}", entry.id),
                ));
                ui.close_menu();
            }
            if !entry.password.is_empty() && ui.button("Copy Wi-Fi password").clicked() {
                acts.copy = Some((
                    entry.password.clone(),
                    "Password",
                    true,
                    format!("ctx_wp_{}", entry.id),
                ));
                ui.close_menu();
            }
        }
        ItemKind::ApiKey => {
            if !entry.username.is_empty() && ui.button("Copy Key ID").clicked() {
                acts.copy = Some((
                    entry.username.clone(),
                    "Key ID",
                    false,
                    format!("ctx_kid_{}", entry.id),
                ));
                ui.close_menu();
            }
            if !entry.password.is_empty() && ui.button("Copy secret key").clicked() {
                acts.copy = Some((
                    entry.password.clone(),
                    "Secret key",
                    true,
                    format!("ctx_sk_{}", entry.id),
                ));
                ui.close_menu();
            }
            if !entry.api_key.public_key.is_empty() && ui.button("Copy public key").clicked() {
                acts.copy = Some((
                    entry.api_key.public_key.clone(),
                    "Public key",
                    false,
                    format!("ctx_pk_{}", entry.id),
                ));
                ui.close_menu();
            }
        }
    }
    if !entry.url.is_empty() && ui.button(format!("Open in {browser_short}")).clicked() {
        acts.open_url = Some(entry.url.clone());
        ui.close_menu();
    }
    ui.separator();
    if is_bin {
        if ui
            .button(RichText::new("Restore").color(p.accent_text))
            .clicked()
        {
            acts.restore = Some(entry.id.clone());
            ui.close_menu();
        }
        if ui.button("View details").clicked() {
            acts.view = Some(entry.id.clone());
            ui.close_menu();
        }
        ui.separator();
        if ui
            .button(RichText::new("Delete permanently").color(p.danger))
            .clicked()
        {
            acts.delete_forever = Some(entry.id.clone());
            ui.close_menu();
        }
    } else {
        if ui.button("View details").clicked() {
            acts.view = Some(entry.id.clone());
            ui.close_menu();
        }
        if ui.button("Edit").clicked() {
            acts.edit = Some(entry.clone());
            ui.close_menu();
        }
        let fav_lbl = if entry.favorite {
            "Remove from favorites"
        } else {
            "Add to favorites"
        };
        if ui.button(fav_lbl).clicked() {
            acts.toggle_fav = Some(entry.id.clone());
            ui.close_menu();
        }
        ui.separator();
        if ui
            .button(RichText::new("Move to Recycle Bin").color(p.danger))
            .clicked()
        {
            acts.trash = Some(entry.id.clone());
            ui.close_menu();
        }
    }
}
