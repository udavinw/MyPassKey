//! Lightweight floating Quick-Search & Copy overlay summoned via the global hotkey
//! (default `Ctrl+Shift+Space`) or the Windows system tray menu.

use std::time::{Duration, Instant};

use egui::{
    Align, CornerRadius, FontFamily, FontId, Frame, Id, Key, Layout, Margin, Rect, RichText,
    ScrollArea, Sense, Stroke, TextEdit, Ui, Vec2,
};
use mypasskey::model::{ItemKind, PasswordEntry};

use crate::icons::{draw_app_logo, icon_button, paint_icon, Icon};
use crate::theme::{bold_family, semibold_family, Palette, RADIUS_LG, RADIUS_MD};

use super::widgets::{
    alert, domain_of, mul_alpha, paint_avatar, paint_icon_tile, paint_pill_right,
    paint_text_truncated, password_input, Btn, PasswordInput, Tone,
};
use super::{PasswordManagerApp, ToastKind};

pub(super) const QUICK_SEARCH_SIZE: Vec2 = Vec2::new(560.0, 440.0);
pub(super) const NORMAL_MIN_INNER_SIZE: Vec2 = Vec2::new(460.0, 500.0);
pub(super) const OVERLAY_MIN_INNER_SIZE: Vec2 = Vec2::new(420.0, 300.0);

const COPY_DISMISS_DELAY_MS: u64 = 260;
const FOCUS_LOSS_GRACE_MS: u64 = 380;

enum OverlayAction {
    Copy {
        value: String,
        label: &'static str,
        is_secret: bool,
        key: String,
    },
    OpenUrl(String),
    OpenInVault(Option<String>),
    Dismiss,
}

impl PasswordManagerApp {
    pub(super) fn render_quick_search_overlay(&mut self, ctx: &egui::Context, p: &Palette) {
        // Complete scheduled post-copy auto-dismiss cleanly.
        if let Some((_, dismiss_at)) = &self.quick_search_feedback {
            if Instant::now() >= *dismiss_at {
                self.dismiss_quick_search(ctx);
                return;
            }
            ctx.request_repaint_after(Duration::from_millis(24));
        }

        // Auto-dismiss when the user clicks outside onto another window (unless unlocking
        // or interacting with a Windows Hello consent modal).
        let is_focused = ctx.input(|i| i.viewport().focused == Some(true));
        if is_focused {
            self.quick_search_seen_focus = true;
        }
        let elapsed = self
            .quick_search_opened_at
            .map_or(Duration::MAX, |t| t.elapsed());
        let auth_busy = self.pending_auth.is_some() || self.pending_hello_unlock.is_some();
        if !auth_busy
            && self.quick_search_feedback.is_none()
            && self.quick_search_seen_focus
            && !is_focused
            && elapsed >= Duration::from_millis(FOCUS_LOSS_GRACE_MS)
        {
            self.dismiss_quick_search(ctx);
            return;
        }

        // Global Esc dismiss inside the overlay.
        if ctx.input(|i| i.key_pressed(Key::Escape)) && !auth_busy {
            self.dismiss_quick_search(ctx);
            return;
        }

        let mut action: Option<OverlayAction> = None;

        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(p.bg_surface)
                    .stroke(Stroke::new(1.0_f32, p.border_strong))
                    .inner_margin(Margin::ZERO),
            )
            .show(ctx, |ui| {
                if self.session.is_some() {
                    action = self.render_quick_search_unlocked(ctx, ui, p);
                } else {
                    action = self.render_quick_search_locked(ctx, ui, p);
                }
            });

        if let Some(act) = action {
            match act {
                OverlayAction::Copy {
                    value,
                    label,
                    is_secret,
                    key,
                } => {
                    self.copy_to_clipboard(&value, label, is_secret, Some(key));
                    let msg = if is_secret {
                        let secs = self
                            .session
                            .as_ref()
                            .map_or(30, |s| s.data.settings.clipboard_clear_seconds);
                        if secs > 0 {
                            format!("{label} copied — auto-clears in {secs}s")
                        } else {
                            format!("{label} copied")
                        }
                    } else {
                        format!("{label} copied")
                    };
                    self.quick_search_feedback = Some((
                        msg,
                        Instant::now() + Duration::from_millis(COPY_DISMISS_DELAY_MS),
                    ));
                    ctx.request_repaint_after(Duration::from_millis(24));
                }
                OverlayAction::OpenUrl(url) => {
                    self.open_url(&url);
                    self.dismiss_quick_search(ctx);
                }
                OverlayAction::OpenInVault(entry_id) => {
                    self.expand_quick_search_to_main(ctx, entry_id);
                }
                OverlayAction::Dismiss => {
                    self.dismiss_quick_search(ctx);
                }
            }
        }
    }

    fn render_quick_search_unlocked(
        &mut self,
        ctx: &egui::Context,
        ui: &mut Ui,
        p: &Palette,
    ) -> Option<OverlayAction> {
        let mut action: Option<OverlayAction> = None;
        let query_trimmed = self.quick_search_query.trim().to_owned();
        let results = if query_trimmed.is_empty() {
            self.quick_search_default_entries()
        } else {
            self.search_entries_for_query(&query_trimmed)
        };

        if results.is_empty() {
            self.quick_search_highlight_idx = 0;
        } else if self.quick_search_highlight_idx >= results.len() {
            self.quick_search_highlight_idx = results.len() - 1;
        }

        // Keyboard navigation & copy shortcuts.
        let (key_down, key_up, enter, ctrl_enter, shift_enter, ctrl_o) = ctx.input(|i| {
            let cmd = i.modifiers.command;
            let shift = i.modifiers.shift;
            (
                i.key_pressed(Key::ArrowDown),
                i.key_pressed(Key::ArrowUp),
                i.key_pressed(Key::Enter) && !cmd && !shift,
                i.key_pressed(Key::Enter) && cmd,
                i.key_pressed(Key::Enter) && shift && !cmd,
                cmd && i.key_pressed(Key::O),
            )
        });

        let mut scrolled_by_keys = false;
        if !results.is_empty() && self.quick_search_feedback.is_none() {
            if key_down {
                self.quick_search_highlight_idx =
                    (self.quick_search_highlight_idx + 1).min(results.len() - 1);
                scrolled_by_keys = true;
            } else if key_up {
                self.quick_search_highlight_idx = self.quick_search_highlight_idx.saturating_sub(1);
                scrolled_by_keys = true;
            } else if let Some(entry) = results.get(self.quick_search_highlight_idx) {
                if ctrl_o && !entry.url.trim().is_empty() {
                    action = Some(OverlayAction::OpenUrl(entry.url.clone()));
                } else if ctrl_enter || shift_enter {
                    if let Some((val, lbl)) = primary_identifier(entry) {
                        action = Some(OverlayAction::Copy {
                            value: val.to_owned(),
                            label: lbl,
                            is_secret: false,
                            key: format!("qs_u_{}", entry.id),
                        });
                    } else {
                        self.show_toast("No username or identifier on this item", ToastKind::Info);
                    }
                } else if enter {
                    if let Some((val, lbl)) = primary_secret(entry) {
                        action = Some(OverlayAction::Copy {
                            value: val.to_owned(),
                            label: lbl,
                            is_secret: true,
                            key: format!("qs_p_{}", entry.id),
                        });
                    } else if let Some((val, lbl)) = primary_identifier(entry) {
                        action = Some(OverlayAction::Copy {
                            value: val.to_owned(),
                            label: lbl,
                            is_secret: false,
                            key: format!("qs_u_{}", entry.id),
                        });
                    } else {
                        action = Some(OverlayAction::OpenInVault(Some(entry.id.clone())));
                    }
                }
            }
        }

        // ---- Top search header (draggable) --------------------------------
        let header_h = 54.0;
        let (header_rect, header_resp) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), header_h),
            Sense::click_and_drag(),
        );
        if header_resp.drag_started() {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        ui.painter()
            .rect_filled(header_rect, CornerRadius::ZERO, p.bg_sidebar);
        ui.painter().line_segment(
            [header_rect.left_bottom(), header_rect.right_bottom()],
            Stroke::new(1.0_f32, p.border_subtle),
        );

        let header_inner = header_rect.shrink2(Vec2::new(14.0, 8.0));
        let mut hui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(header_inner)
                .layout(Layout::left_to_right(Align::Center)),
        );
        hui.spacing_mut().item_spacing.x = 8.0;

        let (sir, _) = hui.allocate_exact_size(Vec2::splat(17.0), Sense::hover());
        paint_icon(hui.painter(), sir, Icon::Search, p.accent_text);

        let right_controls_w = if self.quick_search_query.is_empty() {
            122.0
        } else {
            150.0
        };
        let input_w = (hui.available_width() - right_controls_w).max(120.0);
        let edit_resp = hui.add(
            TextEdit::singleline(&mut self.quick_search_query)
                .id(Id::new("quick_search_overlay_input"))
                .frame(false)
                .font(FontId::new(15.0, FontFamily::Proportional))
                .hint_text(
                    RichText::new("Quick search passwords, cards, Wi-Fi, notes…")
                        .color(p.text_muted),
                )
                .desired_width(input_w)
                .vertical_align(Align::Center),
        );
        if self.quick_search_needs_focus {
            edit_resp.request_focus();
            self.quick_search_needs_focus = false;
        }
        if edit_resp.changed() {
            self.quick_search_highlight_idx = 0;
        }

        hui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if icon_button(
                ui,
                Icon::Close,
                "Close Quick Search (Esc)",
                28.0,
                p.text_muted,
                p.bg_hover,
            )
            .clicked()
            {
                action = Some(OverlayAction::Dismiss);
            }
            if Btn::ghost("Vault")
                .icon(Icon::Grid)
                .small()
                .tooltip("Open full MyPassKey window")
                .show(ui, p)
                .clicked()
            {
                action = Some(OverlayAction::OpenInVault(None));
            }
            if !self.quick_search_query.is_empty()
                && icon_button(
                    ui,
                    Icon::Close,
                    "Clear query",
                    22.0,
                    p.text_muted,
                    p.bg_hover,
                )
                .clicked()
            {
                self.quick_search_query.clear();
                self.quick_search_highlight_idx = 0;
                self.quick_search_needs_focus = true;
            }
        });

        // ---- Confirmation banner after copy -------------------------------
        if let Some((msg, _)) = &self.quick_search_feedback {
            Frame::new()
                .fill(p.success_soft)
                .inner_margin(Margin::symmetric(14, 7))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let (ir, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                        paint_icon(ui.painter(), ir, Icon::Check, p.success);
                        ui.label(
                            RichText::new(msg)
                                .font(FontId::new(12.5, semibold_family()))
                                .color(p.success),
                        );
                    });
                });
        }

        // ---- Sub-header label ---------------------------------------------
        let footer_h = 32.0;
        let subheader_h = 26.0;
        let body_h = (ui.available_height() - footer_h).max(80.0);
        let list_h = (body_h - subheader_h).max(40.0);

        Frame::new()
            .fill(p.bg_surface)
            .inner_margin(Margin {
                left: 14,
                right: 14,
                top: 8,
                bottom: 2,
            })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let heading = if query_trimmed.is_empty() {
                        "FAVORITES & RECENT"
                    } else {
                        "SEARCH RESULTS"
                    };
                    ui.label(
                        RichText::new(heading)
                            .font(FontId::new(10.5, semibold_family()))
                            .extra_letter_spacing(0.8)
                            .color(p.text_muted),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let count_txt = match results.len() {
                            0 => "No matches".to_owned(),
                            1 => "1 item".to_owned(),
                            n => format!("{n} items"),
                        };
                        ui.label(RichText::new(count_txt).size(11.0).color(p.text_muted));
                    });
                });
            });

        // ---- Results list -------------------------------------------------
        let pointer_moved = ctx.input(|i| i.pointer.delta().length_sq() > 0.25);

        Frame::new()
            .fill(p.bg_surface)
            .inner_margin(Margin::symmetric(8, 4))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_min_height(list_h);
                if results.is_empty() {
                    ui.allocate_ui_with_layout(
                        Vec2::new(ui.available_width(), list_h),
                        Layout::centered_and_justified(egui::Direction::TopDown),
                        |ui| {
                            ui.vertical_centered(|ui| {
                                ui.add_space(54.0);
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
                                let empty_title = if query_trimmed.is_empty() {
                                    "Your vault has no items yet".to_owned()
                                } else {
                                    format!("No items match \"{query_trimmed}\"")
                                };
                                ui.label(
                                    RichText::new(empty_title)
                                        .font(FontId::new(13.5, semibold_family()))
                                        .color(p.text_secondary),
                                );
                                ui.add_space(2.0);
                                ui.label(
                                    RichText::new(
                                        "Try searching by title, username, URL, tag, SSID, or note.",
                                    )
                                    .size(11.5)
                                    .color(p.text_muted),
                                );
                            });
                        },
                    );
                } else {
                    ScrollArea::vertical()
                        .id_salt("quick_search_results_scroll")
                        .max_height(list_h)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            let row_w = ui.available_width();

                            for (idx, entry) in results.iter().enumerate() {
                                let (row_rect, row_resp) =
                                    ui.allocate_exact_size(Vec2::new(row_w, 54.0), Sense::click());

                                if pointer_moved && ui.rect_contains_pointer(row_rect) {
                                    self.quick_search_highlight_idx = idx;
                                }
                                let highlighted = idx == self.quick_search_highlight_idx;
                                if highlighted && scrolled_by_keys {
                                    row_resp.scroll_to_me(Some(Align::Center));
                                }

                                if highlighted {
                                    ui.painter().rect_filled(
                                        row_rect,
                                        CornerRadius::same(RADIUS_MD),
                                        p.bg_selected,
                                    );
                                    let bar_rect = Rect::from_min_size(
                                        egui::pos2(row_rect.left() + 2.0, row_rect.top() + 10.0),
                                        Vec2::new(3.0, row_rect.height() - 20.0),
                                    );
                                    ui.painter().rect_filled(
                                        bar_rect,
                                        CornerRadius::same(2),
                                        p.accent,
                                    );
                                }

                                let av = Rect::from_center_size(
                                    egui::pos2(row_rect.left() + 28.0, row_rect.center().y),
                                    Vec2::splat(32.0),
                                );
                                paint_avatar(ui.painter(), av, &entry.title, &entry.url);

                                // Right-hand quick copy/open action buttons
                                let btn_area = Rect::from_min_max(
                                    egui::pos2(row_rect.right() - 134.0, row_rect.top()),
                                    egui::pos2(row_rect.right() - 6.0, row_rect.bottom()),
                                );
                                let mut child = ui.new_child(
                                    egui::UiBuilder::new()
                                        .max_rect(btn_area)
                                        .layout(Layout::right_to_left(Align::Center)),
                                );
                                child.spacing_mut().item_spacing.x = 2.0;

                                if icon_button(
                                    &mut child,
                                    Icon::Eye,
                                    "View details in full vault",
                                    28.0,
                                    p.text_muted,
                                    p.bg_hover,
                                )
                                .clicked()
                                {
                                    action = Some(OverlayAction::OpenInVault(Some(
                                        entry.id.clone(),
                                    )));
                                }

                                if !entry.url.trim().is_empty()
                                    && icon_button(
                                        &mut child,
                                        Icon::External,
                                        "Open website (Ctrl+O)",
                                        28.0,
                                        p.text_secondary,
                                        p.bg_hover,
                                    )
                                    .clicked()
                                {
                                    action = Some(OverlayAction::OpenUrl(entry.url.clone()));
                                }

                                if let Some((sec_val, sec_lbl)) = primary_secret(entry) {
                                    let p_key = format!("qs_p_{}", entry.id);
                                    let (ic, tint) = if self.is_recently_copied(&p_key) {
                                        (Icon::Check, p.success)
                                    } else {
                                        (Icon::Key, p.accent_text)
                                    };
                                    if icon_button(
                                        &mut child,
                                        ic,
                                        &format!("Copy {sec_lbl} (Enter)"),
                                        28.0,
                                        tint,
                                        p.bg_hover,
                                    )
                                    .clicked()
                                    {
                                        action = Some(OverlayAction::Copy {
                                            value: sec_val.to_owned(),
                                            label: sec_lbl,
                                            is_secret: true,
                                            key: p_key,
                                        });
                                    }
                                }

                                if let Some((id_val, id_lbl)) = primary_identifier(entry) {
                                    let u_key = format!("qs_u_{}", entry.id);
                                    let (ic, tint) = if self.is_recently_copied(&u_key) {
                                        (Icon::Check, p.success)
                                    } else {
                                        (Icon::User, p.text_secondary)
                                    };
                                    if icon_button(
                                        &mut child,
                                        ic,
                                        &format!("Copy {id_lbl} (Ctrl+Enter)"),
                                        28.0,
                                        tint,
                                        p.bg_hover,
                                    )
                                    .clicked()
                                    {
                                        action = Some(OverlayAction::Copy {
                                            value: id_val.to_owned(),
                                            label: id_lbl,
                                            is_secret: false,
                                            key: u_key,
                                        });
                                    }
                                }

                                let actions_left = child.min_rect().left();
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
                                    egui::pos2(actions_left - 6.0, row_rect.center().y),
                                    &pill_text,
                                    None,
                                    p.text_muted,
                                    p.bg_hover,
                                );

                                let mut title_right = pill.left() - 8.0;
                                if entry.favorite {
                                    let star_r = Rect::from_center_size(
                                        egui::pos2(title_right - 6.0, row_rect.center().y - 8.0),
                                        Vec2::splat(11.5),
                                    );
                                    paint_icon(
                                        ui.painter(),
                                        star_r,
                                        Icon::StarFilled,
                                        p.star_gold,
                                    );
                                    title_right = star_r.left() - 5.0;
                                }

                                let text_left = av.right() + 10.0;
                                let title_w = (title_right - text_left).max(40.0);
                                let sub_w = (pill.left() - 8.0 - text_left).max(40.0);

                                paint_text_truncated(
                                    ui.painter(),
                                    egui::pos2(text_left, row_rect.center().y - 8.0),
                                    title_w,
                                    &entry.title,
                                    FontId::new(13.5, semibold_family()),
                                    p.text_primary,
                                );
                                let sub = entry_subtitle(entry);
                                paint_text_truncated(
                                    ui.painter(),
                                    egui::pos2(text_left, row_rect.center().y + 10.0),
                                    sub_w,
                                    &sub,
                                    FontId::new(11.5, FontFamily::Proportional),
                                    p.text_muted,
                                );

                                if row_resp
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .clicked()
                                    && action.is_none()
                                {
                                    if let Some((sec_val, sec_lbl)) = primary_secret(entry) {
                                        action = Some(OverlayAction::Copy {
                                            value: sec_val.to_owned(),
                                            label: sec_lbl,
                                            is_secret: true,
                                            key: format!("qs_p_{}", entry.id),
                                        });
                                    } else if let Some((id_val, id_lbl)) = primary_identifier(entry)
                                    {
                                        action = Some(OverlayAction::Copy {
                                            value: id_val.to_owned(),
                                            label: id_lbl,
                                            is_secret: false,
                                            key: format!("qs_u_{}", entry.id),
                                        });
                                    } else {
                                        action = Some(OverlayAction::OpenInVault(Some(
                                            entry.id.clone(),
                                        )));
                                    }
                                }
                            }
                        });
                }
            });

        // ---- Bottom shortcut legend bar -----------------------------------
        let footer_rect = Rect::from_min_max(
            egui::pos2(ui.max_rect().left(), ui.max_rect().bottom() - footer_h),
            ui.max_rect().max,
        );
        ui.painter()
            .rect_filled(footer_rect, CornerRadius::ZERO, p.bg_sidebar);
        ui.painter().line_segment(
            [footer_rect.left_top(), footer_rect.right_top()],
            Stroke::new(1.0_f32, p.border_subtle),
        );
        let mut fui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(footer_rect.shrink2(Vec2::new(12.0, 0.0)))
                .layout(Layout::left_to_right(Align::Center)),
        );
        fui.spacing_mut().item_spacing.x = 6.0;
        key_cap(&mut fui, p, "↑↓");
        fui.label(RichText::new("Select").size(11.0).color(p.text_muted));
        fui.add_space(4.0);
        key_cap(&mut fui, p, "Enter");
        fui.label(RichText::new("Copy secret").size(11.0).color(p.text_muted));
        fui.add_space(4.0);
        key_cap(&mut fui, p, "Ctrl+Enter");
        fui.label(RichText::new("Copy user").size(11.0).color(p.text_muted));
        fui.add_space(4.0);
        key_cap(&mut fui, p, "Esc");
        fui.label(RichText::new("Close").size(11.0).color(p.text_muted));

        fui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let hk_label = self.quick_search_hotkey.label();
            ui.label(
                RichText::new(hk_label)
                    .font(FontId::new(10.5, FontFamily::Monospace))
                    .color(p.text_muted),
            );
        });

        action
    }

    fn render_quick_search_locked(
        &mut self,
        ctx: &egui::Context,
        ui: &mut Ui,
        p: &Palette,
    ) -> Option<OverlayAction> {
        let mut action: Option<OverlayAction> = None;
        let busy = self.pending_auth.is_some() || self.pending_hello_unlock.is_some();
        let mut submit = false;
        let mut trigger_hello = false;

        // ---- Draggable Header ---------------------------------------------
        let header_h = 52.0;
        let (header_rect, header_resp) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), header_h),
            Sense::click_and_drag(),
        );
        if header_resp.drag_started() {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        ui.painter()
            .rect_filled(header_rect, CornerRadius::ZERO, p.bg_sidebar);
        ui.painter().line_segment(
            [header_rect.left_bottom(), header_rect.right_bottom()],
            Stroke::new(1.0_f32, p.border_subtle),
        );

        let mut hui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(header_rect.shrink2(Vec2::new(14.0, 8.0)))
                .layout(Layout::left_to_right(Align::Center)),
        );
        hui.spacing_mut().item_spacing.x = 8.0;
        draw_app_logo(&mut hui, self.logo_tex.as_ref(), 24.0, p);
        hui.label(
            RichText::new("MyPassKey Quick Search")
                .font(FontId::new(14.0, bold_family()))
                .color(p.text_primary),
        );
        hui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if icon_button(
                ui,
                Icon::Close,
                "Close Quick Search (Esc)",
                28.0,
                p.text_muted,
                p.bg_hover,
            )
            .clicked()
            {
                action = Some(OverlayAction::Dismiss);
            }
            if Btn::ghost("Full window")
                .icon(Icon::External)
                .small()
                .enabled(!busy)
                .show(ui, p)
                .clicked()
            {
                action = Some(OverlayAction::OpenInVault(None));
            }
        });

        // ---- Compact Unlock Body ------------------------------------------
        let vault_name = self
            .vault_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("vault.mpk")
            .to_owned();

        Frame::new()
            .fill(p.bg_surface)
            .inner_margin(Margin::symmetric(28, 22))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());

                ui.horizontal(|ui| {
                    let (tile, _) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::hover());
                    paint_icon_tile(ui.painter(), tile, Icon::Lock, p.accent_text, p.accent_soft);
                    ui.add_space(6.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.label(
                            RichText::new(if self.vault_exists {
                                "Vault is locked"
                            } else {
                                "No vault created yet"
                            })
                            .font(FontId::new(15.5, bold_family()))
                            .color(p.text_primary),
                        );
                        ui.label(
                            RichText::new(if self.vault_exists {
                                format!("Unlock {vault_name} to search and copy credentials.")
                            } else {
                                "Open the full window to create your encrypted vault.".to_owned()
                            })
                            .size(12.5)
                            .color(p.text_muted),
                        );
                    });
                });

                if let Some(notice) = &self.auto_lock_notice {
                    ui.add_space(12.0);
                    alert(ui, p, Tone::Accent, notice);
                }

                ui.add_space(16.0);

                let w = ui.available_width();
                if !self.vault_exists {
                    if Btn::primary("Open MyPassKey to create vault")
                        .icon(Icon::External)
                        .width(w)
                        .show(ui, p)
                        .clicked()
                    {
                        action = Some(OverlayAction::OpenInVault(None));
                    }
                    return;
                }

                let resp = password_input(
                    ui,
                    p,
                    PasswordInput {
                        text: &mut self.master_input,
                        reveal: &mut self.show_master_input,
                        hint: "Master password",
                        id: Id::new("quick_search_master_pw"),
                        width: w,
                        enabled: !busy,
                        leading_icon: Some(Icon::Lock),
                    },
                );
                if self.quick_search_needs_focus && !busy {
                    resp.request_focus();
                    self.quick_search_needs_focus = false;
                }
                if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    submit = true;
                }

                if let Some(err) = &self.auth_error {
                    ui.add_space(10.0);
                    alert(ui, p, Tone::Danger, err);
                }

                ui.add_space(14.0);

                if busy {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        let label = if self.pending_hello_unlock.is_some() {
                            "Waiting for Windows Hello verification…"
                        } else {
                            "Unlocking vault…"
                        };
                        ui.label(
                            RichText::new(label)
                                .font(FontId::new(13.0, semibold_family()))
                                .color(p.accent_text),
                        );
                    });
                } else {
                    if Btn::primary("Unlock & Search")
                        .icon(Icon::Lock)
                        .width(w)
                        .show(ui, p)
                        .clicked()
                    {
                        submit = true;
                    }

                    if self.hello_enrolled && self.hello_availability.is_available() {
                        ui.add_space(8.0);
                        if Btn::secondary("Unlock with Windows Hello")
                            .icon(Icon::Fingerprint)
                            .width(w)
                            .show(ui, p)
                            .clicked()
                        {
                            trigger_hello = true;
                        }
                    }
                }
            });

        if submit && !busy {
            self.attempt_unlock_vault();
        } else if trigger_hello && !busy {
            self.attempt_windows_hello_unlock();
        }

        // Bottom subtle hint bar for locked state
        let footer_h = 30.0;
        let footer_rect = Rect::from_min_max(
            egui::pos2(ui.max_rect().left(), ui.max_rect().bottom() - footer_h),
            ui.max_rect().max,
        );
        ui.painter()
            .rect_filled(footer_rect, CornerRadius::ZERO, p.bg_sidebar);
        ui.painter().line_segment(
            [footer_rect.left_top(), footer_rect.right_top()],
            Stroke::new(1.0_f32, p.border_subtle),
        );
        let mut fui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(footer_rect.shrink2(Vec2::new(14.0, 0.0)))
                .layout(Layout::left_to_right(Align::Center)),
        );
        fui.spacing_mut().item_spacing.x = 6.0;
        let (ir, _) = fui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
        paint_icon(fui.painter(), ir, Icon::ShieldCheck, p.success);
        fui.label(
            RichText::new("Zero plaintext in memory while locked")
                .size(11.0)
                .color(p.text_muted),
        );
        fui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            key_cap(ui, p, "Esc");
            ui.label(RichText::new("Dismiss").size(11.0).color(p.text_muted));
        });

        action
    }
}

fn primary_secret(entry: &PasswordEntry) -> Option<(&str, &'static str)> {
    match entry.item_kind {
        ItemKind::PaymentCard => {
            if !entry.card.number.is_empty() {
                Some((entry.card.number.as_str(), "Card number"))
            } else if !entry.card.cvv.is_empty() {
                Some((entry.card.cvv.as_str(), "CVV"))
            } else {
                None
            }
        }
        ItemKind::SecureNote => (!entry.notes.is_empty()).then_some((entry.notes.as_str(), "Note")),
        ItemKind::ApiKey => {
            (!entry.password.is_empty()).then_some((entry.password.as_str(), "Secret key"))
        }
        ItemKind::Login | ItemKind::Wifi => {
            (!entry.password.is_empty()).then_some((entry.password.as_str(), "Password"))
        }
    }
}

fn primary_identifier(entry: &PasswordEntry) -> Option<(&str, &'static str)> {
    match entry.item_kind {
        ItemKind::Wifi => {
            (!entry.wifi.ssid.is_empty()).then_some((entry.wifi.ssid.as_str(), "SSID"))
        }
        ItemKind::PaymentCard => (!entry.card.cardholder.is_empty())
            .then_some((entry.card.cardholder.as_str(), "Cardholder")),
        ItemKind::ApiKey => {
            (!entry.username.is_empty()).then_some((entry.username.as_str(), "Key ID"))
        }
        ItemKind::Login => {
            (!entry.username.is_empty()).then_some((entry.username.as_str(), "Username"))
        }
        ItemKind::SecureNote => None,
    }
}

fn entry_subtitle(entry: &PasswordEntry) -> String {
    match entry.item_kind {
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
                format!("{}  ·  {}", entry.wifi.ssid, entry.wifi.security)
            }
        }
        ItemKind::SecureNote => entry.notes.replace(['\r', '\n'], " "),
        ItemKind::Login | ItemKind::ApiKey => {
            match (entry.username.is_empty(), domain_of(&entry.url)) {
                (false, Some(d)) => format!("{}  ·  {d}", entry.username),
                (false, None) => entry.username.clone(),
                (true, Some(d)) => d,
                (true, None) => entry.notes.replace(['\r', '\n'], " "),
            }
        }
    }
}

fn key_cap(ui: &mut Ui, p: &Palette, key: &str) {
    Frame::new()
        .fill(mul_alpha(p.bg_elevated, 0.95))
        .stroke(Stroke::new(1.0_f32, p.border_strong))
        .corner_radius(CornerRadius::same(RADIUS_LG.min(4)))
        .inner_margin(Margin::symmetric(5, 0))
        .show(ui, |ui| {
            ui.label(
                RichText::new(key)
                    .font(FontId::new(10.0, semibold_family()))
                    .color(p.text_secondary),
            );
        });
}
