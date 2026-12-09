//! Centered modal popups: View Record, Add/Edit Record, Export Data, Import/Restore,
//! Password Generator, and Settings.

use std::time::Instant;

use chrono::Utc;
use egui::{
    Align, Align2, Button, Color32, ComboBox, CornerRadius, FontId, Frame, Id, Key, Layout, Margin,
    RichText, ScrollArea, Sense, Stroke, TextEdit, Vec2,
};
use rust_vault::browser::BrowserChoice;
use rust_vault::model::ThemeMode;
use rust_vault::password_gen::generate_password;
use rust_vault::storage::ImportMode;
use rust_vault::{APP_COPYRIGHT_NOTICE, APP_WEBSITE_DISPLAY, APP_WEBSITE_URL};

use crate::icons::{icon_button, Icon};
use crate::theme::{semibold_family, Palette};

use super::widgets::{
    colorized_password_job, form_label, render_generator_controls, render_segmented_strength,
    section_heading, subtle_divider,
};
use super::{PasswordManagerApp, ToastKind};

impl PasswordManagerApp {
    pub(super) fn render_view_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(view_id) = self.viewing_entry_id.clone() else {
            return;
        };

        let entry = self
            .session
            .as_ref()
            .and_then(|s| s.data.entries.iter().find(|e| e.id == view_id).cloned());

        let Some(entry) = entry else {
            self.viewing_entry_id = None;
            return;
        };

        let browser_short = self.preferred_browser().short_label();
        let is_trashed = entry.is_deleted();
        let days_left = entry.days_until_purge(Utc::now().timestamp());
        let mut open = true;
        let mut close_clicked = false;
        let mut act_copy: Option<(String, &'static str, bool, String)> = None;
        let mut act_open_url: Option<String> = None;
        let mut act_edit = false;
        let mut act_toggle_fav = false;
        let mut act_move_to_trash = false;
        let mut act_restore = false;
        let mut act_confirm_delete_forever = false;

        let modal_w = (ctx.screen_rect().width() - 32.0).clamp(320.0, 480.0);
        let modal_h = (ctx.screen_rect().height() - 56.0).clamp(340.0, 520.0);

        egui::Window::new(&entry.title)
            .id(Id::new("view_entry_modal"))
            .order(egui::Order::Foreground)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(modal_w, modal_h))
            .show(ctx, |ui| {
                ScrollArea::vertical().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        Frame::new()
                            .fill(p.bg_elevated)
                            .stroke(Stroke::new(1.0_f32, p.border_subtle))
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(Margin::symmetric(9, 4))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(&entry.category)
                                        .font(FontId::new(11.5, semibold_family()))
                                        .color(p.text_secondary),
                                );
                            });

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let star_icon = if entry.favorite {
                                Icon::StarFilled
                            } else {
                                Icon::Star
                            };
                            let star_col = if entry.favorite {
                                p.star_gold
                            } else {
                                p.text_muted
                            };
                            if icon_button(
                                ui,
                                star_icon,
                                if entry.favorite {
                                    "Remove from Favorites"
                                } else {
                                    "Add to Favorites"
                                },
                                28.0,
                                star_col,
                                p.bg_hover,
                            )
                            .clicked()
                            {
                                act_toggle_fav = true;
                            }
                        });
                    });

                    if is_trashed {
                        ui.add_space(10.0);
                        Frame::new()
                            .fill(p.bg_elevated)
                            .stroke(Stroke::new(1.0_f32, p.warning))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::symmetric(12, 8))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                let txt = if days_left <= 1 {
                                    "In Recycle Bin — permanently deletes today".to_owned()
                                } else {
                                    format!(
                                        "In Recycle Bin — {days_left} days left before permanent deletion"
                                    )
                                };
                                ui.label(RichText::new(txt).size(12.0).color(p.warning));
                            });
                    }

                    if self.confirm_delete_id.as_deref() == Some(entry.id.as_str()) {
                        ui.add_space(10.0);
                        Frame::new()
                            .fill(p.danger_soft)
                            .corner_radius(CornerRadius::same(9))
                            .inner_margin(Margin::symmetric(12, 10))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("Delete permanently? This cannot be undone.")
                                            .font(FontId::new(12.0, semibold_family()))
                                            .color(p.danger),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if ui.small_button("Cancel").clicked() {
                                            self.confirm_delete_id = None;
                                        }
                                        let del_btn = Button::new(
                                            RichText::new("Delete Forever")
                                                .font(FontId::new(12.0, semibold_family()))
                                                .color(Color32::WHITE),
                                        )
                                        .fill(p.danger)
                                        .stroke(Stroke::NONE)
                                        .corner_radius(CornerRadius::same(6));
                                        if ui.add(del_btn).clicked() {
                                            act_confirm_delete_forever = true;
                                        }
                                    });
                                });
                            });
                    }

                    ui.add_space(12.0);

                    Frame::new()
                        .fill(p.bg_elevated)
                        .stroke(Stroke::new(1.0_f32, p.border_subtle))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(14, 12))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());

                            // Username
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("USER NAME")
                                        .font(FontId::new(10.5, semibold_family()))
                                        .color(p.text_muted),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if !entry.username.is_empty() {
                                        let key = format!("view_u_{}", entry.id);
                                        let copied = self.is_recently_copied(&key);
                                        let lbl = if copied { "Copied" } else { "Copy" };
                                        if ui
                                            .small_button(RichText::new(lbl).color(if copied {
                                                p.success
                                            } else {
                                                p.text_primary
                                            }))
                                            .clicked()
                                        {
                                            act_copy = Some((
                                                entry.username.clone(),
                                                "Username",
                                                false,
                                                key,
                                            ));
                                        }
                                    }
                                });
                            });
                            ui.add(
                                egui::Label::new(
                                    RichText::new(if entry.username.is_empty() {
                                        "Not set"
                                    } else {
                                        &entry.username
                                    })
                                    .size(14.0)
                                    .color(if entry.username.is_empty() {
                                        p.text_muted
                                    } else {
                                        p.text_primary
                                    }),
                                )
                                .wrap(),
                            );

                            subtle_divider(ui, p);

                            // Password
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("PASSWORD")
                                        .font(FontId::new(10.5, semibold_family()))
                                        .color(p.text_muted),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let key = format!("view_p_{}", entry.id);
                                    let copied = self.is_recently_copied(&key);
                                    let lbl = if copied { "Copied" } else { "Copy" };
                                    if ui
                                        .small_button(RichText::new(lbl).color(if copied {
                                            p.success
                                        } else {
                                            p.text_primary
                                        }))
                                        .clicked()
                                    {
                                        act_copy =
                                            Some((entry.password.clone(), "Password", true, key));
                                    }
                                    let eye = if self.reveal_preview_password {
                                        Icon::EyeOff
                                    } else {
                                        Icon::Eye
                                    };
                                    if icon_button(
                                        ui,
                                        eye,
                                        if self.reveal_preview_password {
                                            "Hide password"
                                        } else {
                                            "Reveal password"
                                        },
                                        24.0,
                                        p.text_secondary,
                                        p.bg_hover,
                                    )
                                    .clicked()
                                    {
                                        self.reveal_preview_password =
                                            !self.reveal_preview_password;
                                    }
                                });
                            });
                            if self.reveal_preview_password {
                                ui.add(
                                    egui::Label::new(colorized_password_job(&entry.password, p))
                                        .wrap(),
                                );
                            } else {
                                let dots =
                                    "•".repeat(entry.password.chars().count().clamp(8, 22));
                                ui.label(RichText::new(dots).size(15.0).color(p.text_primary));
                            }
                            ui.add_space(8.0);
                            render_segmented_strength(ui, &entry.password, p);

                            subtle_divider(ui, p);

                            // URL
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("URL")
                                        .font(FontId::new(10.5, semibold_family()))
                                        .color(p.text_muted),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if !entry.url.is_empty() {
                                        if ui
                                            .small_button(format!("Open ({browser_short})"))
                                            .clicked()
                                        {
                                            act_open_url = Some(entry.url.clone());
                                        }
                                        let key = format!("view_url_{}", entry.id);
                                        let copied = self.is_recently_copied(&key);
                                        let lbl = if copied { "Copied" } else { "Copy" };
                                        if ui
                                            .small_button(RichText::new(lbl).color(if copied {
                                                p.success
                                            } else {
                                                p.text_primary
                                            }))
                                            .clicked()
                                        {
                                            act_copy =
                                                Some((entry.url.clone(), "URL", false, key));
                                        }
                                    }
                                });
                            });
                            let url_resp = ui.add(
                                egui::Label::new(
                                    RichText::new(if entry.url.is_empty() {
                                        "Not set"
                                    } else {
                                        &entry.url
                                    })
                                    .size(13.5)
                                    .color(if entry.url.is_empty() {
                                        p.text_muted
                                    } else {
                                        p.accent
                                    }),
                                )
                                .wrap()
                                .sense(if entry.url.is_empty() {
                                    Sense::hover()
                                } else {
                                    Sense::click()
                                }),
                            );
                            if !entry.url.is_empty()
                                && url_resp
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .clicked()
                            {
                                act_open_url = Some(entry.url.clone());
                            }
                        });

                    if !entry.notes.trim().is_empty() {
                        ui.add_space(10.0);
                        Frame::new()
                            .fill(p.bg_elevated)
                            .stroke(Stroke::new(1.0_f32, p.border_subtle))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(Margin::symmetric(14, 12))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(
                                    RichText::new("NOTES")
                                        .font(FontId::new(10.5, semibold_family()))
                                        .color(p.text_muted),
                                );
                                ui.add_space(4.0);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&entry.notes)
                                            .size(13.0)
                                            .color(p.text_secondary),
                                    )
                                    .wrap(),
                                );
                            });
                    }

                    ui.add_space(12.0);
                    ui.label(
                        RichText::new(format!(
                            "Updated {}   •   Created {}",
                            entry.updated_at, entry.created_at
                        ))
                        .size(11.0)
                        .color(p.text_muted),
                    );

                    ui.add_space(16.0);
                    ui.horizontal(|ui| {
                        if is_trashed {
                            let restore_btn = Button::new(
                                RichText::new("Restore")
                                    .font(FontId::new(13.0, semibold_family()))
                                    .color(p.on_accent),
                            )
                            .fill(p.accent)
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(7));
                            if ui
                                .add_sized([92.0, 33.0], restore_btn)
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                act_restore = true;
                            }
                        } else {
                            let edit_btn = Button::new(
                                RichText::new("Edit")
                                    .font(FontId::new(13.0, semibold_family()))
                                    .color(p.on_accent),
                            )
                            .fill(p.accent)
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(7));
                            if ui
                                .add_sized([86.0, 33.0], edit_btn)
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                act_edit = true;
                            }
                        }

                        if ui
                            .add_sized([76.0, 33.0], Button::new("Close"))
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            close_clicked = true;
                        }

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if is_trashed {
                                let del_btn = Button::new(
                                    RichText::new("Delete Forever")
                                        .font(FontId::new(12.5, semibold_family()))
                                        .color(p.danger),
                                )
                                .fill(p.danger_soft)
                                .stroke(Stroke::new(1.0_f32, p.danger))
                                .corner_radius(CornerRadius::same(7));
                                if ui
                                    .add_sized([116.0, 33.0], del_btn)
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    self.confirm_delete_id = Some(entry.id.clone());
                                }
                            } else if icon_button(
                                ui,
                                Icon::Trash,
                                "Move to Recycle Bin (kept 30 days)",
                                32.0,
                                p.danger,
                                p.danger_soft,
                            )
                            .clicked()
                            {
                                act_move_to_trash = true;
                            }
                        });
                    });
                });
            });

        if !open || close_clicked {
            self.viewing_entry_id = None;
            self.reveal_preview_password = false;
            self.confirm_delete_id = None;
        }
        if let Some((text, label, is_secret, key)) = act_copy {
            self.copy_to_clipboard(&text, label, is_secret, Some(key));
        }
        if let Some(url) = act_open_url {
            self.open_url(&url);
        }
        if act_edit {
            self.start_edit_entry(&entry);
        }
        if act_toggle_fav && !is_trashed {
            if let Some(session) = &mut self.session {
                if let Some(e) = session.data.entries.iter_mut().find(|e| e.id == entry.id) {
                    e.favorite = !e.favorite;
                    e.touch();
                }
                self.persist_session();
            }
        }
        if act_move_to_trash {
            let moved = self
                .session
                .as_mut()
                .is_some_and(|s| s.data.move_to_trash(&entry.id));
            if moved {
                self.viewing_entry_id = None;
                self.selected_entry_id = None;
                self.confirm_delete_id = None;
                if self.persist_session() {
                    self.show_toast("Moved to Recycle Bin (kept 30 days)", ToastKind::Info);
                }
            }
        }
        if act_restore {
            let restored = self
                .session
                .as_mut()
                .is_some_and(|s| s.data.restore_from_trash(&entry.id));
            if restored {
                self.viewing_entry_id = None;
                self.selected_entry_id = None;
                self.confirm_delete_id = None;
                if self.persist_session() {
                    self.show_toast("Record restored", ToastKind::Success);
                }
            }
        }
        if act_confirm_delete_forever {
            let deleted = self
                .session
                .as_mut()
                .is_some_and(|s| s.data.permanently_delete(&entry.id));
            self.confirm_delete_id = None;
            self.viewing_entry_id = None;
            self.selected_entry_id = None;
            if deleted && self.persist_session() {
                self.show_toast("Record permanently deleted", ToastKind::Info);
            }
        }
    }

    pub(super) fn render_editor_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        if self.editor_form.is_none() {
            return;
        }

        let categories: Vec<String> = self
            .session
            .as_ref()
            .map(|s| s.data.categories.clone())
            .unwrap_or_default();

        let title_str = self.editor_form.as_ref().map_or("Entry", |f| {
            if f.editing_id.is_some() {
                "Edit Entry"
            } else {
                "New Entry"
            }
        });

        let mut open = true;
        let mut save_form = false;
        let mut cancel_form = false;

        let modal_w = (ctx.screen_rect().width() - 32.0).clamp(320.0, 480.0);
        let modal_h = (ctx.screen_rect().height() - 48.0).clamp(380.0, 560.0);

        egui::Window::new(title_str)
            .order(egui::Order::Foreground)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(modal_w, modal_h))
            .show(ctx, |ui| {
                let Some(form) = &mut self.editor_form else {
                    return;
                };
                ScrollArea::vertical().show(ui, |ui| {
                    let field_w = ui.available_width();

                    form_label(ui, "Title", p);
                    let title_resp = ui.add(
                        TextEdit::singleline(&mut form.title)
                            .hint_text("e.g. GitHub, Gmail, Server Admin")
                            .desired_width(field_w)
                            .margin(Margin::symmetric(10, 8)),
                    );
                    if form.needs_title_focus {
                        title_resp.request_focus();
                        form.needs_title_focus = false;
                    }
                    ui.add_space(10.0);

                    form_label(ui, "Category", p);
                    ComboBox::from_id_salt("modal_entry_category_combo")
                        .selected_text(&form.category)
                        .width(field_w)
                        .show_ui(ui, |ui| {
                            for cat in &categories {
                                ui.selectable_value(&mut form.category, cat.clone(), cat);
                            }
                        });
                    ui.add_space(10.0);

                    form_label(ui, "User Name", p);
                    ui.add(
                        TextEdit::singleline(&mut form.username)
                            .hint_text("name@example.com")
                            .desired_width(field_w)
                            .margin(Margin::symmetric(10, 8)),
                    );
                    ui.add_space(10.0);

                    form_label(ui, "Password", p);
                    ui.horizontal(|ui| {
                        let pw_w = (field_w - 76.0).max(120.0);
                        ui.add(
                            TextEdit::singleline(&mut form.password)
                                .password(!form.show_password)
                                .hint_text("Enter or generate a password")
                                .desired_width(pw_w)
                                .margin(Margin::symmetric(10, 8)),
                        );
                        let eye = if form.show_password {
                            Icon::EyeOff
                        } else {
                            Icon::Eye
                        };
                        if icon_button(
                            ui,
                            eye,
                            if form.show_password { "Hide" } else { "Show" },
                            32.0,
                            p.text_secondary,
                            p.bg_hover,
                        )
                        .clicked()
                        {
                            form.show_password = !form.show_password;
                        }
                        if icon_button(
                            ui,
                            Icon::Refresh,
                            "Generate strong password",
                            32.0,
                            p.accent,
                            p.accent_soft,
                        )
                        .clicked()
                        {
                            form.password = generate_password(&self.generator_opts);
                            form.show_password = true;
                        }
                    });
                    ui.add_space(6.0);
                    render_segmented_strength(ui, &form.password, p);

                    ui.add_space(2.0);
                    let toggle_lbl = if form.show_inline_generator {
                        "Hide generator options"
                    } else {
                        "Generator options"
                    };
                    if ui
                        .add(
                            Button::new(RichText::new(toggle_lbl).size(12.0).color(p.accent))
                                .frame(false),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        form.show_inline_generator = !form.show_inline_generator;
                    }

                    if form.show_inline_generator {
                        Frame::new()
                            .fill(p.bg_elevated)
                            .stroke(Stroke::new(1.0_f32, p.border_subtle))
                            .corner_radius(CornerRadius::same(9))
                            .inner_margin(Margin::same(11))
                            .show(ui, |ui| {
                                if render_generator_controls(ui, &mut self.generator_opts) {
                                    form.password = generate_password(&self.generator_opts);
                                    form.show_password = true;
                                }
                            });
                    }

                    ui.add_space(10.0);

                    form_label(ui, "URL", p);
                    ui.add(
                        TextEdit::singleline(&mut form.url)
                            .hint_text("https://example.com")
                            .desired_width(field_w)
                            .margin(Margin::symmetric(10, 8)),
                    );
                    ui.add_space(10.0);

                    form_label(ui, "Notes", p);
                    ui.add(
                        TextEdit::multiline(&mut form.notes)
                            .hint_text("Recovery codes, server ports, or notes...")
                            .desired_rows(3)
                            .desired_width(field_w)
                            .margin(Margin::symmetric(10, 8)),
                    );
                    ui.add_space(10.0);

                    ui.checkbox(&mut form.favorite, "Pin to Favorites");

                    if let Some(err) = &form.error {
                        ui.add_space(8.0);
                        ui.label(RichText::new(err).size(12.5).color(p.danger));
                    }

                    ui.add_space(16.0);
                    ui.horizontal(|ui| {
                        let save_btn = Button::new(
                            RichText::new("Save Entry")
                                .font(FontId::new(13.5, semibold_family()))
                                .color(p.on_accent),
                        )
                        .fill(p.accent)
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::same(8));
                        if ui
                            .add_sized([110.0, 35.0], save_btn)
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text("Save (Ctrl+S)")
                            .clicked()
                        {
                            save_form = true;
                        }
                        if ui
                            .add_sized([84.0, 35.0], Button::new("Cancel"))
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            cancel_form = true;
                        }
                    });
                });
            });

        if !open || cancel_form {
            self.close_editor();
        } else if save_form {
            self.commit_entry_form();
        }
    }

    pub(super) fn render_generator_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.show_generator_modal {
            return;
        }

        let mut open = self.show_generator_modal;
        let mut copy_pwd: Option<String> = None;
        let modal_w = (ctx.screen_rect().width() - 32.0).clamp(300.0, 410.0);

        egui::Window::new("Password Generator")
            .order(egui::Order::Foreground)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(modal_w, 300.0))
            .show(ctx, |ui| {
                Frame::new()
                    .fill(p.bg_input)
                    .stroke(Stroke::new(1.0_f32, p.border_subtle))
                    .corner_radius(CornerRadius::same(9))
                    .inner_margin(Margin::symmetric(14, 12))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(
                            egui::Label::new(colorized_password_job(&self.generated_preview, p))
                                .wrap(),
                        );
                    });

                ui.add_space(10.0);
                render_segmented_strength(ui, &self.generated_preview, p);
                ui.add_space(14.0);

                ui.horizontal(|ui| {
                    let copy_btn = Button::new(
                        RichText::new("Copy Password")
                            .font(FontId::new(13.0, semibold_family()))
                            .color(p.on_accent),
                    )
                    .fill(p.accent)
                    .stroke(Stroke::NONE)
                    .corner_radius(CornerRadius::same(7));
                    if ui
                        .add_sized([138.0, 34.0], copy_btn)
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        copy_pwd = Some(self.generated_preview.clone());
                    }
                    if ui
                        .add_sized([108.0, 34.0], Button::new("Regenerate"))
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        self.generated_preview = generate_password(&self.generator_opts);
                    }
                });

                subtle_divider(ui, p);

                if render_generator_controls(ui, &mut self.generator_opts) {
                    self.generated_preview = generate_password(&self.generator_opts);
                }
            });

        self.show_generator_modal = open;
        if let Some(pwd) = copy_pwd {
            self.copy_to_clipboard(&pwd, "Password", true, Some("gen_modal".to_owned()));
        }
    }

    pub(super) fn render_settings_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.show_settings_modal {
            return;
        }

        let mut open = self.show_settings_modal;
        let busy_rekey = self.pending_rekey.is_some();
        let current_timeout = self
            .session
            .as_ref()
            .map_or(5, |s| s.data.settings.auto_lock_minutes);
        let mut new_timeout = current_timeout;
        let current_clip_clear = self
            .session
            .as_ref()
            .map_or(30, |s| s.data.settings.clipboard_clear_seconds);
        let mut new_clip_clear = current_clip_clear;
        let mut new_theme = self.theme_mode;
        let current_browser = self.preferred_browser();
        let browser_options = self.installed_browsers.clone();
        let mut picked_browser: Option<BrowserChoice> = None;
        let mut trigger_save_custom_browser = false;
        let mut trigger_clear_clipboard = false;
        let mut trigger_copy_path = false;
        let mut trigger_save_as = false;
        let mut trigger_export_data = false;
        let mut trigger_import_data = false;
        let mut trigger_open_website = false;
        let mut trigger_switch_vault = false;
        let mut trigger_change_pw = false;

        let modal_w = (ctx.screen_rect().width() - 32.0).clamp(320.0, 450.0);
        let modal_h = (ctx.screen_rect().height() - 56.0).clamp(360.0, 540.0);

        egui::Window::new("Settings")
            .order(egui::Order::Foreground)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(modal_w, modal_h))
            .show(ctx, |ui| {
                ScrollArea::vertical().show(ui, |ui| {
                    section_heading(ui, "Appearance", p);
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut new_theme, ThemeMode::Dark, "Dark");
                        ui.selectable_value(&mut new_theme, ThemeMode::Light, "Light");
                    });

                    subtle_divider(ui, p);

                    section_heading(ui, "Browser for Opening URLs", p);
                    ui.label(
                        RichText::new("Double-clicking any URL cell opens it in this browser.")
                            .size(12.0)
                            .color(p.text_muted),
                    );
                    ui.add_space(6.0);
                    let w = ui.available_width();
                    ComboBox::from_id_salt("settings_browser_combo")
                        .selected_text(current_browser.label())
                        .width(w)
                        .show_ui(ui, |ui| {
                            for b in &browser_options {
                                if ui
                                    .selectable_label(current_browser == *b, b.label())
                                    .clicked()
                                {
                                    picked_browser = Some(b.clone());
                                }
                            }
                            let is_custom = matches!(current_browser, BrowserChoice::Custom(_));
                            if ui
                                .selectable_label(is_custom, "Custom executable...")
                                .clicked()
                            {
                                picked_browser =
                                    Some(BrowserChoice::Custom(self.custom_browser_input.clone()));
                            }
                        });

                    if matches!(current_browser, BrowserChoice::Custom(_)) {
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.add(
                                TextEdit::singleline(&mut self.custom_browser_input)
                                    .hint_text(r"C:\Path\To\browser.exe")
                                    .desired_width((w - 64.0).max(140.0))
                                    .margin(Margin::symmetric(8, 6)),
                            );
                            if ui.button("Apply").clicked() {
                                trigger_save_custom_browser = true;
                            }
                        });
                    }

                    subtle_divider(ui, p);

                    section_heading(ui, "Security", p);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Auto-lock after inactivity")
                                .size(13.0)
                                .color(p.text_secondary),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let timeout_label = |m: u32| -> &'static str {
                                match m {
                                    0 => "Never",
                                    1 => "1 min",
                                    5 => "5 min",
                                    10 => "10 min",
                                    15 => "15 min",
                                    30 => "30 min",
                                    _ => "Custom",
                                }
                            };
                            ComboBox::from_id_salt("auto_lock_combo")
                                .selected_text(timeout_label(new_timeout))
                                .width(110.0)
                                .show_ui(ui, |ui| {
                                    for &opt in &[1u32, 5, 10, 15, 30, 0] {
                                        ui.selectable_value(
                                            &mut new_timeout,
                                            opt,
                                            timeout_label(opt),
                                        );
                                    }
                                });
                        });
                    });

                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Auto-clear copied passwords")
                                .size(13.0)
                                .color(p.text_secondary),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let clip_label = |s: u32| -> &'static str {
                                match s {
                                    0 => "Off",
                                    15 => "15 sec",
                                    30 => "30 sec",
                                    60 => "60 sec",
                                    _ => "Custom",
                                }
                            };
                            ComboBox::from_id_salt("clipboard_clear_combo")
                                .selected_text(clip_label(new_clip_clear))
                                .width(110.0)
                                .show_ui(ui, |ui| {
                                    for &opt in &[15u32, 30, 60, 0] {
                                        ui.selectable_value(
                                            &mut new_clip_clear,
                                            opt,
                                            clip_label(opt),
                                        );
                                    }
                                });
                        });
                    });

                    ui.add_space(8.0);
                    if ui.button("Clear Clipboard Now").clicked() {
                        trigger_clear_clipboard = true;
                    }

                    subtle_divider(ui, p);

                    section_heading(ui, "Change Master Password", p);
                    ui.add_enabled(
                        !busy_rekey,
                        TextEdit::singleline(&mut self.change_pw_form.current)
                            .password(!self.change_pw_form.show_passwords)
                            .hint_text("Current master password")
                            .desired_width(w)
                            .margin(Margin::symmetric(10, 7)),
                    );
                    ui.add_space(6.0);
                    ui.add_enabled(
                        !busy_rekey,
                        TextEdit::singleline(&mut self.change_pw_form.new_pass)
                            .password(!self.change_pw_form.show_passwords)
                            .hint_text("New master password")
                            .desired_width(w)
                            .margin(Margin::symmetric(10, 7)),
                    );
                    if !self.change_pw_form.new_pass.is_empty() {
                        ui.add_space(5.0);
                        render_segmented_strength(ui, &self.change_pw_form.new_pass, p);
                    }
                    ui.add_space(6.0);
                    ui.add_enabled(
                        !busy_rekey,
                        TextEdit::singleline(&mut self.change_pw_form.confirm)
                            .password(!self.change_pw_form.show_passwords)
                            .hint_text("Confirm new password")
                            .desired_width(w)
                            .margin(Margin::symmetric(10, 7)),
                    );
                    ui.add_space(6.0);
                    ui.checkbox(&mut self.change_pw_form.show_passwords, "Show passwords");

                    if let Some(err) = &self.change_pw_form.error {
                        ui.add_space(4.0);
                        ui.label(RichText::new(err).size(12.0).color(p.danger));
                    }

                    ui.add_space(8.0);
                    if busy_rekey {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(
                                RichText::new("Re-encrypting vault...")
                                    .size(13.0)
                                    .color(p.accent),
                            );
                        });
                    } else {
                        let update_btn = Button::new(
                            RichText::new("Update Master Password")
                                .font(FontId::new(13.0, semibold_family()))
                                .color(p.on_accent),
                        )
                        .fill(p.accent)
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::same(7));
                        if ui
                            .add(update_btn)
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            trigger_change_pw = true;
                        }
                    }

                    subtle_divider(ui, p);

                    section_heading(ui, "Vault Storage & Backup", p);
                    ui.label(
                        RichText::new("Encrypted with App-Bound Argon2id + AES-256-GCM (v2)")
                            .size(12.0)
                            .color(p.text_muted),
                    );
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(self.vault_path.display().to_string())
                                .size(11.5)
                                .monospace()
                                .color(p.text_secondary),
                        );
                        if ui.small_button("Copy Path").clicked() {
                            trigger_copy_path = true;
                        }
                    });
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        let exp_btn = Button::new(
                            RichText::new("Export Data...")
                                .font(FontId::new(12.5, semibold_family()))
                                .color(p.on_accent),
                        )
                        .fill(p.accent)
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::same(7));
                        if ui
                            .add(exp_btn)
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(
                                "Export encrypted .rvbackup (readable only by RustVault + Master Password)",
                            )
                            .clicked()
                        {
                            trigger_export_data = true;
                        }
                        if ui
                            .button("Import / Restore...")
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(
                                "Restore or merge an encrypted .rvbackup / .rvault (requires Master Password)",
                            )
                            .clicked()
                        {
                            trigger_import_data = true;
                        }
                    });
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .button("Save Vault As...")
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text("Save your active vault to a new folder or filename")
                            .clicked()
                        {
                            trigger_save_as = true;
                        }
                        if ui
                            .button("Switch Vault...")
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text("Lock and open or create another vault file")
                            .clicked()
                        {
                            trigger_switch_vault = true;
                        }
                    });

                    subtle_divider(ui, p);
                    section_heading(ui, "ABOUT", p);
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(format!("RustVault v{}", env!("CARGO_PKG_VERSION")))
                            .font(FontId::new(13.0, semibold_family()))
                            .color(p.text_primary),
                    );
                    ui.add_space(2.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.label(
                            RichText::new(APP_COPYRIGHT_NOTICE)
                                .size(12.0)
                                .color(p.text_secondary),
                        );
                        ui.label(RichText::new("·").size(12.0).color(p.text_muted));
                        let site_resp = ui
                            .add(
                                egui::Label::new(
                                    RichText::new(APP_WEBSITE_DISPLAY)
                                        .size(12.0)
                                        .color(p.accent),
                                )
                                .sense(Sense::click()),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(APP_WEBSITE_URL);
                        if site_resp.clicked() {
                            trigger_open_website = true;
                        }
                    });
                });
            });

        self.show_settings_modal = open;
        if !open && !busy_rekey {
            self.change_pw_form.clear_secure();
        }

        if new_theme != self.theme_mode {
            self.theme_mode = new_theme;
            self.persist_app_config();
            if let Some(session) = &mut self.session {
                session.data.settings.theme = new_theme;
            }
            self.persist_session();
        }
        if let Some(b) = picked_browser {
            self.set_preferred_browser(b);
        }
        if trigger_save_custom_browser {
            let trimmed = self.custom_browser_input.trim().to_owned();
            self.set_preferred_browser(BrowserChoice::Custom(trimmed));
        }
        if new_timeout != current_timeout {
            if let Some(session) = &mut self.session {
                session.data.settings.auto_lock_minutes = new_timeout;
            }
            self.last_activity = Instant::now();
            if self.persist_session() {
                self.show_toast("Auto-lock updated", ToastKind::Success);
            }
        }
        if new_clip_clear != current_clip_clear {
            if let Some(session) = &mut self.session {
                session.data.settings.clipboard_clear_seconds = new_clip_clear;
            }
            if self.persist_session() {
                self.show_toast("Clipboard auto-clear updated", ToastKind::Success);
            }
        }
        if trigger_clear_clipboard {
            self.clear_clipboard(true);
        }
        if trigger_copy_path {
            let path_str = self.vault_path.display().to_string();
            self.copy_to_clipboard(&path_str, "Vault path", false, None);
        }
        if trigger_save_as {
            self.save_vault_as_dialog();
        }
        if trigger_export_data {
            self.start_export_dialog();
        }
        if trigger_import_data {
            self.start_import_dialog();
        }
        if trigger_switch_vault && !busy_rekey {
            self.lock_vault(None);
            self.pick_open_existing_vault();
        }
        if trigger_change_pw && !busy_rekey {
            self.handle_change_master_password();
        }
        if trigger_open_website {
            self.open_url(APP_WEBSITE_URL);
        }
    }

    pub(super) fn render_export_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        if self.export_modal.is_none() {
            return;
        }
        let busy = self.pending_export.is_some();
        let mut open = true;
        let mut cancel_clicked = false;
        let mut submit_clicked = false;
        let mut change_dest_clicked = false;

        let modal_w = (ctx.screen_rect().width() - 32.0).clamp(320.0, 440.0);

        egui::Window::new("Export Encrypted Data")
            .order(egui::Order::Foreground)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(modal_w, 265.0))
            .show(ctx, |ui| {
                let Some(modal) = &mut self.export_modal else {
                    return;
                };
                ui.add(
                    egui::Label::new(
                        RichText::new(
                            "Your data will be saved as an encrypted .rvbackup file that can only be read and restored inside RustVault with your Master / Admin password.",
                        )
                        .size(12.5)
                        .color(p.text_secondary),
                    )
                    .wrap(),
                );
                ui.add_space(12.0);

                form_label(ui, "Export file", p);
                let fname = modal
                    .dest_path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("export.rvbackup")
                    .to_owned();
                let full_dest = modal.dest_path.display().to_string();
                Frame::new()
                    .fill(p.bg_elevated)
                    .stroke(Stroke::new(1.0_f32, p.border_subtle))
                    .corner_radius(CornerRadius::same(7))
                    .inner_margin(Margin::symmetric(10, 7))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&fname).size(12.5).color(p.text_primary),
                                )
                                .truncate(),
                            )
                            .on_hover_text(&full_dest);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.add_enabled(!busy, Button::new("Change...")).clicked() {
                                    change_dest_clicked = true;
                                }
                            });
                        });
                    });

                ui.add_space(12.0);
                form_label(ui, "Master / Admin Password", p);
                let avail_w = ui.available_width();
                ui.horizontal(|ui| {
                    let resp = ui.add_enabled(
                        !busy,
                        TextEdit::singleline(&mut modal.admin_password)
                            .id(Id::new("export_admin_pw"))
                            .password(!modal.show_password)
                            .hint_text("Enter Master / Admin password")
                            .desired_width((avail_w - 42.0).max(150.0))
                            .margin(Margin::symmetric(10, 8)),
                    );
                    if modal.needs_focus && !busy {
                        resp.request_focus();
                        modal.needs_focus = false;
                    }
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        submit_clicked = true;
                    }
                    let eye = if modal.show_password {
                        Icon::EyeOff
                    } else {
                        Icon::Eye
                    };
                    if icon_button(
                        ui,
                        eye,
                        "Show/Hide password",
                        32.0,
                        p.text_muted,
                        p.bg_hover,
                    )
                    .clicked()
                    {
                        modal.show_password = !modal.show_password;
                    }
                });

                if let Some(err) = &modal.error {
                    ui.add_space(8.0);
                    ui.label(RichText::new(err).size(12.0).color(p.danger));
                }

                ui.add_space(16.0);
                if busy {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(
                            RichText::new("Encrypting backup...")
                                .font(FontId::new(13.0, semibold_family()))
                                .color(p.accent),
                        );
                    });
                } else {
                    ui.horizontal(|ui| {
                        let btn = Button::new(
                            RichText::new("Export Encrypted Backup")
                                .font(FontId::new(13.0, semibold_family()))
                                .color(p.on_accent),
                        )
                        .fill(p.accent)
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::same(7));
                        if ui
                            .add_sized([184.0, 34.0], btn)
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            submit_clicked = true;
                        }
                        if ui
                            .add_sized([80.0, 34.0], Button::new("Cancel"))
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            cancel_clicked = true;
                        }
                    });
                }
            });

        if change_dest_clicked && !busy {
            let mut dlg = rfd::FileDialog::new()
                .set_title("Choose Destination for Encrypted Export")
                .add_filter("RustVault Encrypted Backup", &["rvbackup"]);
            if let Some(modal) = &self.export_modal {
                if let Some(parent) = modal.dest_path.parent() {
                    if parent.exists() {
                        dlg = dlg.set_directory(parent);
                    }
                }
            }
            if let Some(new_dest) = dlg.save_file() {
                if let Some(modal) = &mut self.export_modal {
                    modal.dest_path = new_dest;
                }
            }
        }

        if (!open || cancel_clicked) && !busy {
            self.close_export_modal();
        } else if submit_clicked && !busy {
            self.submit_export();
        }
    }

    pub(super) fn render_import_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        if self.import_modal.is_none() {
            return;
        }
        let busy = self.pending_import.is_some();
        let mut open = true;
        let mut cancel_clicked = false;
        let mut submit_clicked = false;
        let mut browse_clicked = false;

        let modal_w = (ctx.screen_rect().width() - 32.0).clamp(320.0, 450.0);

        egui::Window::new("Import / Restore Encrypted Data")
            .order(egui::Order::Foreground)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(modal_w, 330.0))
            .show(ctx, |ui| {
                let Some(modal) = &mut self.import_modal else {
                    return;
                };
                ui.add(
                    egui::Label::new(
                        RichText::new(
                            "Enter the Master / Admin password that protects this backup file. Restoration is blocked without the valid password.",
                        )
                        .size(12.5)
                        .color(p.text_secondary),
                    )
                    .wrap(),
                );
                ui.add_space(12.0);

                form_label(ui, "Backup file", p);
                let fname = modal
                    .src_path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("backup.rvbackup")
                    .to_owned();
                let full_src = modal.src_path.display().to_string();
                Frame::new()
                    .fill(p.bg_elevated)
                    .stroke(Stroke::new(1.0_f32, p.border_subtle))
                    .corner_radius(CornerRadius::same(7))
                    .inner_margin(Margin::symmetric(10, 7))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&fname).size(12.5).color(p.text_primary),
                                )
                                .truncate(),
                            )
                            .on_hover_text(&full_src);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.add_enabled(!busy, Button::new("Browse...")).clicked() {
                                    browse_clicked = true;
                                }
                            });
                        });
                    });

                ui.add_space(12.0);
                form_label(ui, "Restore mode", p);
                ui.horizontal(|ui| {
                    ui.add_enabled_ui(!busy, |ui| {
                        ui.radio_value(
                            &mut modal.mode,
                            ImportMode::Merge,
                            "Merge with current records",
                        );
                        ui.radio_value(
                            &mut modal.mode,
                            ImportMode::Replace,
                            "Replace entire vault",
                        );
                    });
                });
                if modal.mode == ImportMode::Replace {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(
                            "Warning: Replace mode overwrites all current records and categories.",
                        )
                        .size(11.5)
                        .color(p.warning),
                    );
                }

                ui.add_space(12.0);
                form_label(ui, "Master / Admin Password *", p);
                let avail_w = ui.available_width();
                ui.horizontal(|ui| {
                    let resp = ui.add_enabled(
                        !busy,
                        TextEdit::singleline(&mut modal.admin_password)
                            .id(Id::new("import_admin_pw"))
                            .password(!modal.show_password)
                            .hint_text("Required to decrypt & restore")
                            .desired_width((avail_w - 42.0).max(150.0))
                            .margin(Margin::symmetric(10, 8)),
                    );
                    if modal.needs_focus && !busy {
                        resp.request_focus();
                        modal.needs_focus = false;
                    }
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        submit_clicked = true;
                    }
                    let eye = if modal.show_password {
                        Icon::EyeOff
                    } else {
                        Icon::Eye
                    };
                    if icon_button(
                        ui,
                        eye,
                        "Show/Hide password",
                        32.0,
                        p.text_muted,
                        p.bg_hover,
                    )
                    .clicked()
                    {
                        modal.show_password = !modal.show_password;
                    }
                });

                if let Some(err) = &modal.error {
                    ui.add_space(8.0);
                    Frame::new()
                        .fill(p.danger_soft)
                        .corner_radius(CornerRadius::same(7))
                        .inner_margin(Margin::symmetric(10, 7))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(RichText::new(err).size(12.0).color(p.danger));
                        });
                }

                ui.add_space(16.0);
                if busy {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(
                            RichText::new("Verifying password & restoring...")
                                .font(FontId::new(13.0, semibold_family()))
                                .color(p.accent),
                        );
                    });
                } else {
                    ui.horizontal(|ui| {
                        let lbl = match modal.mode {
                            ImportMode::Merge => "Decrypt & Merge",
                            ImportMode::Replace => "Decrypt & Replace",
                        };
                        let btn = Button::new(
                            RichText::new(lbl)
                                .font(FontId::new(13.0, semibold_family()))
                                .color(p.on_accent),
                        )
                        .fill(if modal.mode == ImportMode::Replace {
                            p.danger
                        } else {
                            p.accent
                        })
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::same(7));
                        if ui
                            .add_sized([156.0, 34.0], btn)
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            submit_clicked = true;
                        }
                        if ui
                            .add_sized([80.0, 34.0], Button::new("Cancel"))
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            cancel_clicked = true;
                        }
                    });
                }
            });

        if browse_clicked && !busy {
            let mut dlg = rfd::FileDialog::new()
                .set_title("Select Encrypted Backup or Vault to Import")
                .add_filter("RustVault Backups & Vaults", &["rvbackup", "rvault", "enc"])
                .add_filter("All Files", &["*"]);
            if let Some(modal) = &self.import_modal {
                if let Some(parent) = modal.src_path.parent() {
                    if parent.exists() {
                        dlg = dlg.set_directory(parent);
                    }
                }
            }
            if let Some(new_src) = dlg.pick_file() {
                if let Some(modal) = &mut self.import_modal {
                    modal.src_path = new_src;
                    modal.error = None;
                }
            }
        }

        if (!open || cancel_clicked) && !busy {
            self.close_import_modal();
        } else if submit_clicked && !busy {
            self.submit_import();
        }
    }
}
