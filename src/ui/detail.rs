//! Right-hand detail pane and the shared record-details view (also used by the
//! narrow-window "View" modal).

use chrono::Utc;
use egui::{Align, CornerRadius, FontId, Frame, Layout, Margin, RichText, Sense, Ui, Vec2};
use mypasskey::model::PasswordEntry;
use mypasskey::password_gen::{evaluate_strength, StrengthLevel};

use crate::icons::{icon_button, paint_icon, Icon};
use crate::theme::{bold_family, semibold_family, Palette, RADIUS_MD};

use super::widgets::{
    alert, avatar, card, colorized_password_job, copy_icon_button, domain_of, eyebrow, hline,
    mul_alpha, paint_icon_tile, pill, render_segmented_strength, Btn, Tone,
};
use super::PasswordManagerApp;

pub(super) enum DetailAction {
    Copy(String, &'static str, bool, String),
    OpenUrl(String),
    ToggleReveal,
    ToggleHistoryExpanded,
    ToggleRevealHistory(usize),
    RestoreHistory(usize),
    RemoveHistory(usize),
    ToggleConfirmClearHistory(bool),
    ClearHistory,
    ToggleFav,
    Edit,
    Trash,
    Restore,
    DeleteForever,
    Close,
}

impl PasswordManagerApp {
    /// Renders a record's fields and security insights inside the centered View Details modal.
    pub(super) fn entry_details_ui(
        &self,
        ui: &mut Ui,
        p: &Palette,
        entry: &PasswordEntry,
        in_modal: bool,
    ) -> Vec<DetailAction> {
        let mut actions = Vec::new();
        let is_trashed = entry.is_deleted();
        let browser_short = self.preferred_browser().short_label();

        // ---- Header -------------------------------------------------------
        if !in_modal {
            ui.horizontal(|ui| {
                avatar(ui, 56.0, &entry.title, &entry.url);
                ui.add_space(8.0);
                // Actions claim their space first; the title takes whatever remains.
                let compact_actions = ui.available_width() < 440.0;
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if is_trashed {
                        if Btn::danger_soft(if compact_actions {
                            ""
                        } else {
                            "Delete forever"
                        })
                        .icon(Icon::Trash)
                        .tooltip("Delete forever")
                        .show(ui, p)
                        .clicked()
                        {
                            actions.push(DetailAction::DeleteForever);
                        }
                        if Btn::primary(if compact_actions { "" } else { "Restore" })
                            .icon(Icon::Restore)
                            .tooltip("Restore item")
                            .show(ui, p)
                            .clicked()
                        {
                            actions.push(DetailAction::Restore);
                        }
                    } else {
                        if icon_button(
                            ui,
                            Icon::Trash,
                            "Move to Recycle Bin",
                            34.0,
                            p.text_muted,
                            p.danger_soft,
                        )
                        .clicked()
                        {
                            actions.push(DetailAction::Trash);
                        }
                        let (star, tint, tip) = if entry.favorite {
                            (Icon::StarFilled, p.star_gold, "Remove from favorites")
                        } else {
                            (Icon::Star, p.text_muted, "Add to favorites")
                        };
                        if icon_button(ui, star, tip, 34.0, tint, p.bg_hover).clicked() {
                            actions.push(DetailAction::ToggleFav);
                        }
                        if Btn::secondary(if compact_actions { "" } else { "Edit" })
                            .icon(Icon::Pencil)
                            .tooltip("Edit this item")
                            .show(ui, p)
                            .clicked()
                        {
                            actions.push(DetailAction::Edit);
                        }
                    }
                    ui.add_space(8.0);
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 4.0;
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&entry.title)
                                        .font(FontId::new(21.0, bold_family()))
                                        .color(p.text_primary),
                                )
                                .truncate(),
                            );
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                pill(ui, &entry.category, p.text_secondary, p.bg_hover);
                                if let Some(d) = domain_of(&entry.url) {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(d).size(12.0).color(p.text_muted),
                                        )
                                        .truncate(),
                                    );
                                }
                            });
                        });
                    });
                });
            });
            ui.add_space(20.0);
        }

        if is_trashed {
            let days = entry.days_until_purge(Utc::now().timestamp());
            let txt = if days <= 1 {
                "In Recycle Bin — this item is permanently erased today.".to_owned()
            } else {
                format!("In Recycle Bin — permanently erased in {days} days unless restored.")
            };
            alert(ui, p, Tone::Warning, &txt);
            ui.add_space(12.0);
        }

        // ---- Login fields -------------------------------------------------
        card(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;

            let user_key = format!("view_u_{}", entry.id);
            let user_dbl_clicked = field_row(
                ui,
                p,
                Icon::User,
                "Username",
                (!entry.username.is_empty()).then_some("Double-click to copy username"),
                |ui| {
                    value_label(ui, p, &entry.username, "No username");
                },
                |ui| {
                    if !entry.username.is_empty()
                        && copy_icon_button(
                            ui,
                            p,
                            self.is_recently_copied(&user_key),
                            "Copy username",
                        )
                        .clicked()
                    {
                        actions.push(DetailAction::Copy(
                            entry.username.clone(),
                            "Username",
                            false,
                            user_key.clone(),
                        ));
                    }
                },
            );
            if user_dbl_clicked && !entry.username.is_empty() {
                actions.push(DetailAction::Copy(
                    entry.username.clone(),
                    "Username",
                    false,
                    user_key,
                ));
            }
            row_divider(ui, p);

            let pass_key = format!("view_p_{}", entry.id);
            let pass_dbl_clicked = field_row(
                ui,
                p,
                Icon::Key,
                "Password",
                (!entry.password.is_empty()).then_some("Double-click to copy password"),
                |ui| {
                    if self.reveal_preview_password {
                        ui.add(
                            egui::Label::new(colorized_password_job(&entry.password, p, 15.0))
                                .wrap()
                                .selectable(false),
                        );
                    } else {
                        let dots = "•".repeat(entry.password.chars().count().clamp(8, 20));
                        ui.add(
                            egui::Label::new(
                                RichText::new(dots)
                                    .size(16.0)
                                    .extra_letter_spacing(1.5)
                                    .color(p.text_primary),
                            )
                            .selectable(false),
                        );
                    }
                },
                |ui| {
                    if copy_icon_button(ui, p, self.is_recently_copied(&pass_key), "Copy password")
                        .clicked()
                    {
                        actions.push(DetailAction::Copy(
                            entry.password.clone(),
                            "Password",
                            true,
                            pass_key.clone(),
                        ));
                    }
                    let (eye, tip) = if self.reveal_preview_password {
                        (Icon::EyeOff, "Hide password")
                    } else {
                        (Icon::Eye, "Reveal password")
                    };
                    if icon_button(ui, eye, tip, 28.0, p.text_secondary, p.bg_hover).clicked() {
                        actions.push(DetailAction::ToggleReveal);
                    }
                },
            );
            if pass_dbl_clicked && !entry.password.is_empty() {
                actions.push(DetailAction::Copy(
                    entry.password.clone(),
                    "Password",
                    true,
                    pass_key,
                ));
            }
            ui.horizontal(|ui| {
                ui.add_space(50.0);
                ui.vertical(|ui| {
                    ui.add_space(2.0);
                    render_segmented_strength(ui, &entry.password, p);
                    ui.add_space(10.0);
                });
            });
            row_divider(ui, p);

            let website_tip =
                (!entry.url.is_empty()).then(|| format!("Double-click to open in {browser_short}"));
            let url_dbl_clicked = field_row(
                ui,
                p,
                Icon::Globe,
                "Website",
                website_tip.as_deref(),
                |ui| {
                    if entry.url.is_empty() {
                        value_label(ui, p, "", "No website");
                    } else {
                        ui.add(
                            egui::Label::new(
                                RichText::new(&entry.url).size(14.0).color(p.accent_text),
                            )
                            .truncate()
                            .selectable(false),
                        );
                    }
                },
                |ui| {
                    if !entry.url.is_empty() {
                        let key = format!("view_url_{}", entry.id);
                        if copy_icon_button(ui, p, self.is_recently_copied(&key), "Copy website")
                            .clicked()
                        {
                            actions.push(DetailAction::Copy(
                                entry.url.clone(),
                                "Website",
                                false,
                                key,
                            ));
                        }
                        if icon_button(
                            ui,
                            Icon::External,
                            &format!("Open in {browser_short}"),
                            28.0,
                            p.text_secondary,
                            p.bg_hover,
                        )
                        .clicked()
                        {
                            actions.push(DetailAction::OpenUrl(entry.url.clone()));
                        }
                    }
                },
            );
            if url_dbl_clicked && !entry.url.is_empty() {
                actions.push(DetailAction::OpenUrl(entry.url.clone()));
            }
        });

        // ---- Security insights --------------------------------------------
        if !is_trashed && !entry.password.is_empty() {
            ui.add_space(14.0);
            card(p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                eyebrow(ui, "Security", p);
                ui.add_space(10.0);

                let strength = evaluate_strength(&entry.password);
                let (tone, icon, title, desc) = match strength.level {
                    StrengthLevel::VeryWeak | StrengthLevel::Weak => (
                        Tone::Danger,
                        Icon::Alert,
                        "Weak password",
                        "Easy to guess. Generate a new random password for this account.",
                    ),
                    StrengthLevel::Fair => (
                        Tone::Warning,
                        Icon::Alert,
                        "Fair password",
                        "Adding length or symbols would make it much harder to crack.",
                    ),
                    _ => (
                        Tone::Success,
                        Icon::ShieldCheck,
                        "Strong password",
                        "Long and varied enough to resist brute-force attacks.",
                    ),
                };
                insight_row(ui, p, tone, icon, title, desc);

                ui.add_space(10.0);
                let reuse = self.health.reuse_count(&entry.id);
                if reuse > 0 {
                    let title = if reuse == 1 {
                        "Reused in 1 other item".to_owned()
                    } else {
                        format!("Reused in {reuse} other items")
                    };
                    insight_row(
                        ui,
                        p,
                        Tone::Warning,
                        Icon::Repeat,
                        &title,
                        "If one site is breached, every account sharing this password is exposed.",
                    );
                } else {
                    insight_row(
                        ui,
                        p,
                        Tone::Success,
                        Icon::Check,
                        "Unique password",
                        "Not used by any other item in this vault.",
                    );
                }
            });
        }

        // ---- Notes --------------------------------------------------------
        if !entry.notes.trim().is_empty() {
            ui.add_space(14.0);
            card(p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (ir, _) = ui.allocate_exact_size(Vec2::splat(13.0), Sense::hover());
                    paint_icon(ui.painter(), ir, Icon::Note, p.text_muted);
                    eyebrow(ui, "Notes", p);
                });
                ui.add_space(6.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(&entry.notes)
                            .size(13.5)
                            .color(p.text_secondary),
                    )
                    .wrap(),
                );
            });
        }

        // ---- Password History (collapsible) -------------------------------
        if !entry.password_history.is_empty() {
            ui.add_space(14.0);
            card(p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let hist_count = entry.password_history.len();

                let header_w = ui.available_width();
                let (hdr_rect, hdr_resp) =
                    ui.allocate_exact_size(Vec2::new(header_w, 28.0), Sense::click());
                if hdr_resp.hovered() {
                    ui.painter().rect_filled(
                        hdr_rect.expand2(Vec2::new(6.0, 2.0)),
                        CornerRadius::same(RADIUS_MD),
                        mul_alpha(p.bg_hover, 0.55),
                    );
                }
                if hdr_resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(if self.history_expanded {
                        "Hide previous passwords"
                    } else {
                        "Show previous passwords"
                    })
                    .clicked()
                {
                    actions.push(DetailAction::ToggleHistoryExpanded);
                }

                let mut hdr_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(hdr_rect)
                        .layout(Layout::left_to_right(Align::Center)),
                );
                hdr_ui.spacing_mut().item_spacing.x = 7.0;
                let (ir, _) = hdr_ui.allocate_exact_size(Vec2::splat(13.0), Sense::hover());
                paint_icon(hdr_ui.painter(), ir, Icon::Clock, p.text_muted);
                eyebrow(&mut hdr_ui, "Password history", p);
                pill(
                    &mut hdr_ui,
                    &hist_count.to_string(),
                    p.text_secondary,
                    p.bg_hover,
                );
                hdr_ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let toggle_lbl = if self.history_expanded {
                        "Hide  ▴"
                    } else {
                        "Show  ▾"
                    };
                    ui.label(
                        RichText::new(toggle_lbl)
                            .font(FontId::new(11.5, semibold_family()))
                            .color(p.accent_text),
                    );
                });

                if self.history_expanded {
                    ui.add_space(8.0);
                    row_divider(ui, p);
                    ui.add_space(6.0);

                    for (idx, item) in entry.password_history.iter().enumerate() {
                        if idx > 0 {
                            row_divider(ui, p);
                        }
                        let is_revealed = self.revealed_history_indices.contains(&idx);
                        let copy_key = format!("view_hist_{}_{idx}", entry.id);
                        let actions_w = if is_trashed { 64.0 } else { 124.0 };
                        ui.add_space(5.0);
                        ui.horizontal(|ui| {
                            let hit_w = (ui.available_width() - actions_w).max(100.0);
                            let bg_idx = ui.painter().add(egui::Shape::Noop);
                            let inner = ui.allocate_ui_with_layout(
                                Vec2::new(hit_w, 38.0),
                                Layout::top_down(Align::LEFT),
                                |ui| {
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    if is_revealed {
                                        ui.add(
                                            egui::Label::new(colorized_password_job(
                                                &item.password,
                                                p,
                                                13.5,
                                            ))
                                            .truncate()
                                            .selectable(false),
                                        );
                                    } else {
                                        let dots =
                                            "•".repeat(item.password.chars().count().clamp(8, 18));
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(dots)
                                                    .size(14.5)
                                                    .extra_letter_spacing(1.2)
                                                    .color(p.text_primary),
                                            )
                                            .selectable(false),
                                        );
                                    }
                                    ui.label(
                                        RichText::new(format!("Replaced {}", item.changed_at))
                                            .size(11.0)
                                            .color(p.text_muted),
                                    );
                                },
                            );

                            let hit_rect = inner.response.rect.expand2(Vec2::new(4.0, 2.0));
                            let row_resp = ui
                                .interact(
                                    hit_rect,
                                    ui.id().with("hist_row").with(&entry.id).with(idx),
                                    Sense::click(),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .on_hover_text("Double-click to copy previous password");
                            if row_resp.hovered() {
                                ui.painter().set(
                                    bg_idx,
                                    egui::Shape::rect_filled(
                                        hit_rect,
                                        CornerRadius::same(RADIUS_MD),
                                        mul_alpha(p.bg_hover, 0.55),
                                    ),
                                );
                            }
                            if row_resp.double_clicked() {
                                actions.push(DetailAction::Copy(
                                    item.password.clone(),
                                    "Previous password",
                                    true,
                                    copy_key.clone(),
                                ));
                            }

                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                if !is_trashed {
                                    if icon_button(
                                        ui,
                                        Icon::Trash,
                                        "Delete from history",
                                        28.0,
                                        p.text_muted,
                                        p.danger_soft,
                                    )
                                    .clicked()
                                    {
                                        actions.push(DetailAction::RemoveHistory(idx));
                                    }
                                    if icon_button(
                                        ui,
                                        Icon::Restore,
                                        "Restore as current password",
                                        28.0,
                                        p.accent_text,
                                        p.accent_soft,
                                    )
                                    .clicked()
                                    {
                                        actions.push(DetailAction::RestoreHistory(idx));
                                    }
                                }
                                if copy_icon_button(
                                    ui,
                                    p,
                                    self.is_recently_copied(&copy_key),
                                    "Copy previous password",
                                )
                                .clicked()
                                {
                                    actions.push(DetailAction::Copy(
                                        item.password.clone(),
                                        "Previous password",
                                        true,
                                        copy_key,
                                    ));
                                }
                                let (eye, tip) = if is_revealed {
                                    (Icon::EyeOff, "Hide password")
                                } else {
                                    (Icon::Eye, "Reveal password")
                                };
                                if icon_button(ui, eye, tip, 28.0, p.text_secondary, p.bg_hover)
                                    .clicked()
                                {
                                    actions.push(DetailAction::ToggleRevealHistory(idx));
                                }
                            });
                        });
                        ui.add_space(5.0);
                    }

                    if !is_trashed && hist_count > 1 {
                        ui.add_space(4.0);
                        row_divider(ui, p);
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                if self.confirm_clear_history {
                                    if Btn::danger("Clear all").small().show(ui, p).clicked() {
                                        actions.push(DetailAction::ClearHistory);
                                    }
                                    if Btn::ghost("Cancel").small().show(ui, p).clicked() {
                                        actions
                                            .push(DetailAction::ToggleConfirmClearHistory(false));
                                    }
                                } else if Btn::ghost("Clear history")
                                    .icon(Icon::Trash)
                                    .small()
                                    .show(ui, p)
                                    .clicked()
                                {
                                    actions.push(DetailAction::ToggleConfirmClearHistory(true));
                                }
                            });
                        });
                    }
                }
            });
        }

        // ---- Metadata -----------------------------------------------------
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let (ir, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
            paint_icon(ui.painter(), ir, Icon::Clock, p.text_muted);
            ui.label(
                RichText::new(format!(
                    "Updated {}   ·   Created {}",
                    entry.updated_at, entry.created_at
                ))
                .size(11.5)
                .color(p.text_muted),
            );
        });

        // ---- Modal footer -------------------------------------------------
        if in_modal {
            ui.add_space(18.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if is_trashed {
                    if Btn::danger_soft("Delete forever")
                        .icon(Icon::Trash)
                        .show(ui, p)
                        .clicked()
                    {
                        actions.push(DetailAction::DeleteForever);
                    }
                } else {
                    if icon_button(
                        ui,
                        Icon::Trash,
                        "Move to Recycle Bin",
                        34.0,
                        p.text_muted,
                        p.danger_soft,
                    )
                    .clicked()
                    {
                        actions.push(DetailAction::Trash);
                    }
                    let (star, tint, tip) = if entry.favorite {
                        (Icon::StarFilled, p.star_gold, "Remove from favorites")
                    } else {
                        (Icon::Star, p.text_muted, "Add to favorites")
                    };
                    if icon_button(ui, star, tip, 34.0, tint, p.bg_hover).clicked() {
                        actions.push(DetailAction::ToggleFav);
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if is_trashed {
                        if Btn::primary("Restore")
                            .icon(Icon::Restore)
                            .show(ui, p)
                            .clicked()
                        {
                            actions.push(DetailAction::Restore);
                        }
                    } else if Btn::primary("Edit")
                        .icon(Icon::Pencil)
                        .width(88.0)
                        .show(ui, p)
                        .clicked()
                    {
                        actions.push(DetailAction::Edit);
                    }
                    if Btn::secondary("Close").show(ui, p).clicked() {
                        actions.push(DetailAction::Close);
                    }
                });
            });
        }

        actions
    }

    pub(super) fn apply_detail_actions(
        &mut self,
        entry: &PasswordEntry,
        actions: Vec<DetailAction>,
    ) {
        for action in actions {
            match action {
                DetailAction::Copy(text, label, secret, key) => {
                    self.copy_to_clipboard(&text, label, secret, Some(key));
                }
                DetailAction::OpenUrl(url) => self.open_url(&url),
                DetailAction::ToggleReveal => {
                    self.reveal_preview_password = !self.reveal_preview_password;
                }
                DetailAction::ToggleHistoryExpanded => {
                    self.history_expanded = !self.history_expanded;
                    if !self.history_expanded {
                        self.revealed_history_indices.clear();
                        self.confirm_clear_history = false;
                    }
                }
                DetailAction::ToggleRevealHistory(idx) => {
                    if !self.revealed_history_indices.remove(&idx) {
                        self.revealed_history_indices.insert(idx);
                    }
                }
                DetailAction::RestoreHistory(idx) => {
                    if !entry.is_deleted() {
                        self.restore_password_from_history(&entry.id, idx);
                    }
                }
                DetailAction::RemoveHistory(idx) => {
                    if !entry.is_deleted() {
                        self.remove_password_history_at(&entry.id, idx);
                    }
                }
                DetailAction::ToggleConfirmClearHistory(val) => {
                    self.confirm_clear_history = val;
                }
                DetailAction::ClearHistory => {
                    if !entry.is_deleted() {
                        self.clear_password_history(&entry.id);
                    }
                }
                DetailAction::ToggleFav => {
                    if !entry.is_deleted() {
                        self.toggle_favorite(&entry.id);
                    }
                }
                DetailAction::Edit => self.start_edit_entry(entry),
                DetailAction::Trash => self.request_trash_record(&entry.id),
                DetailAction::Restore => self.restore_record(&entry.id),
                DetailAction::DeleteForever => self.request_delete_record_forever(&entry.id),
                DetailAction::Close => {
                    self.viewing_entry_id = None;
                    self.reset_detail_view_state();
                }
            }
        }
    }
}

fn field_row(
    ui: &mut Ui,
    p: &Palette,
    icon: Icon,
    label: &str,
    dblclick_tip: Option<&str>,
    add_value: impl FnOnce(&mut Ui),
    add_actions: impl FnOnce(&mut Ui),
) -> bool {
    ui.add_space(6.0);
    let mut double_clicked = false;
    ui.horizontal(|ui| {
        let actions_w = 72.0;
        let hit_w = (ui.available_width() - actions_w).max(120.0);
        let bg_idx = ui.painter().add(egui::Shape::Noop);

        let inner = ui.allocate_ui_with_layout(
            Vec2::new(hit_w, 44.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                Frame::new()
                    .inner_margin(Margin::symmetric(4, 4))
                    .show(ui, |ui| {
                        ui.set_min_width((hit_w - 8.0).max(80.0));
                        let (tile, _) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::hover());
                        paint_icon_tile(ui.painter(), tile, icon, p.text_secondary, p.bg_hover);
                        ui.add_space(6.0);
                        let value_w = ui.available_width().max(60.0);
                        ui.allocate_ui_with_layout(
                            Vec2::new(value_w, 36.0),
                            Layout::top_down(Align::LEFT),
                            |ui| {
                                ui.spacing_mut().item_spacing.y = 3.0;
                                eyebrow(ui, label, p);
                                add_value(ui);
                            },
                        );
                    });
            },
        );

        if let Some(tip) = dblclick_tip {
            let hit_rect = inner.response.rect;
            let resp = ui
                .interact(
                    hit_rect,
                    ui.id().with("detail_field").with(label),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(tip);
            if resp.hovered() {
                ui.painter().set(
                    bg_idx,
                    egui::Shape::rect_filled(
                        hit_rect,
                        CornerRadius::same(RADIUS_MD),
                        mul_alpha(p.bg_hover, 0.55),
                    ),
                );
            }
            if resp.double_clicked() {
                double_clicked = true;
            }
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            add_actions(ui);
        });
    });
    ui.add_space(6.0);
    double_clicked
}

fn value_label(ui: &mut Ui, p: &Palette, value: &str, empty: &str) {
    let (txt, col) = if value.is_empty() {
        (empty, p.text_muted)
    } else {
        (value, p.text_primary)
    };
    ui.add(
        egui::Label::new(RichText::new(txt).size(14.0).color(col))
            .truncate()
            .selectable(false),
    );
}

fn row_divider(ui: &mut Ui, p: &Palette) {
    hline(ui, mul_alpha(p.border_subtle, 0.8));
}

fn insight_row(ui: &mut Ui, p: &Palette, tone: Tone, icon: Icon, title: &str, desc: &str) {
    let (fg, bg) = tone.colors(p);
    ui.horizontal(|ui| {
        let (tile, _) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::hover());
        paint_icon_tile(ui.painter(), tile, icon, fg, bg);
        ui.add_space(6.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(
                RichText::new(title)
                    .font(FontId::new(13.0, semibold_family()))
                    .color(p.text_primary),
            );
            ui.add(egui::Label::new(RichText::new(desc).size(12.0).color(p.text_muted)).wrap());
        });
    });
}
