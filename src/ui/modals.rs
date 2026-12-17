//! Modal dialogs built on the shared modal shell: View (narrow windows), New/Edit,
//! Password Generator, Settings, Export, Import/Restore, and delete confirmation.

use std::time::Instant;

use egui::{
    Align, ComboBox, CornerRadius, FontId, Frame, Id, Key, Layout, Margin, RichText, Sense, Stroke,
    TextEdit, Ui, Vec2,
};
use mypasskey::browser::BrowserChoice;
use mypasskey::model::{CustomField, ItemKind, QuickSearchHotkey, ThemeMode};
use mypasskey::password_gen::{generate_password, GeneratorMode, GeneratorOptions};
use mypasskey::storage::ImportMode;
use mypasskey::{APP_BUILD_NUMBER, APP_COPYRIGHT_NOTICE, APP_WEBSITE_DISPLAY, APP_WEBSITE_URL};

use crate::icons::{draw_app_logo, icon_button, paint_icon, Icon};
use crate::os_security::CaptureProtectionStatus;
use crate::system_tray::{HotkeyStatus, SystemTrayHost};
use crate::theme::{bold_family, semibold_family, Palette, RADIUS_LG, RADIUS_MD};

use super::widgets::{
    alert, avatar, card, colorized_password_job, eyebrow, form_label, item_kind_icon, modal_footer,
    paint_icon_tile, password_input, pill, render_generator_controls, render_segmented_strength,
    segmented, settings_row, show_modal, subtle_divider, text_input, toggle_switch, Btn, ModalSpec,
    PasswordInput, Tone,
};
use super::{CategoryFilter, EntryForm, PasswordManagerApp, PendingDeleteConfirm, ToastKind};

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

        let subtitle = format!("{}  ·  {}", entry.item_kind.label(), entry.category);
        let spec = ModalSpec::new(
            "view_entry_modal",
            &entry.title,
            item_kind_icon(entry.item_kind),
            520.0,
        )
        .subtitle(&subtitle);
        let (closed, actions) = show_modal(ctx, p, &spec, |ui| {
            self.entry_details_ui(ui, p, &entry, true)
        });

        if let Some(actions) = actions {
            self.apply_detail_actions(&entry, actions);
        }
        if closed {
            self.viewing_entry_id = None;
            self.reset_detail_view_state();
        }
    }

    pub(super) fn render_editor_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(is_edit) = self.editor_form.as_ref().map(|f| f.editing_id.is_some()) else {
            return;
        };
        let categories: Vec<String> = self
            .session
            .as_ref()
            .map(|s| s.data.categories.clone())
            .unwrap_or_default();
        let existing_vault_tags: Vec<String> = self
            .session
            .as_ref()
            .map(|s| {
                s.data
                    .tags_with_counts()
                    .into_iter()
                    .map(|(t, _)| t)
                    .collect()
            })
            .unwrap_or_default();

        let mut save_form = false;
        let mut cancel_form = false;

        let spec = ModalSpec::new(
            "entry_editor_modal",
            if is_edit { "Edit item" } else { "New item" },
            if is_edit { Icon::Pencil } else { Icon::Plus },
            560.0,
        )
        .subtitle("Encrypted with AES-256-GCM as soon as you save");

        let generator_opts = &mut self.generator_opts;
        let editor_form = &mut self.editor_form;
        let (closed, _) = show_modal(ctx, p, &spec, |ui| {
            let Some(form) = editor_form else {
                return;
            };
            let field_w = ui.available_width();

            // ---- Item Type selector ---------------------------------------
            form_label(ui, "Item type", p);
            ui.push_id("editor_item_kind_seg", |ui| {
                let prev_kind = form.item_kind;
                if segmented(
                    ui,
                    p,
                    &mut form.item_kind,
                    &[
                        (ItemKind::Login, ItemKind::Login.short_label()),
                        (ItemKind::SecureNote, ItemKind::SecureNote.short_label()),
                        (ItemKind::PaymentCard, ItemKind::PaymentCard.short_label()),
                        (ItemKind::Wifi, ItemKind::Wifi.short_label()),
                        (ItemKind::ApiKey, ItemKind::ApiKey.short_label()),
                    ],
                    field_w,
                ) {
                    form.error = None;
                    if matches!(form.item_kind, ItemKind::Login | ItemKind::Wifi)
                        && !matches!(prev_kind, ItemKind::Login | ItemKind::Wifi)
                        && form.password.is_empty()
                        && form.editing_id.is_none()
                    {
                        form.password = generate_password(generator_opts);
                        form.show_password = true;
                    }
                }
            });
            ui.add_space(10.0);

            // Title with live avatar preview.
            let title_hint = match form.item_kind {
                ItemKind::Login => "e.g. GitHub, Gmail, Bank",
                ItemKind::SecureNote => "e.g. Recovery Codes, Passport Info",
                ItemKind::PaymentCard => "e.g. Chase Sapphire, Corporate Visa",
                ItemKind::Wifi => "e.g. Home Fiber 5G, Office Guest",
                ItemKind::ApiKey => "e.g. AWS Production, Deploy SSH Key",
            };
            form_label(ui, "Title", p);
            ui.horizontal(|ui| {
                avatar(ui, 38.0, &form.title, &form.url);
                ui.add_space(2.0);
                let w = ui.available_width();
                let title_resp = text_input(ui, &mut form.title, title_hint, w);
                if form.needs_title_focus {
                    title_resp.request_focus();
                    form.needs_title_focus = false;
                }
            });
            ui.add_space(8.0);

            let half = ((field_w - 12.0) / 2.0).floor();

            // ---- Type-specific primary fields -----------------------------
            match form.item_kind {
                ItemKind::Login => {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        ui.vertical(|ui| {
                            ui.set_width(half);
                            form_label(ui, "Category", p);
                            ComboBox::from_id_salt("modal_entry_category_combo")
                                .selected_text(&form.category)
                                .width(half)
                                .height(240.0)
                                .show_ui(ui, |ui| {
                                    for cat in &categories {
                                        ui.selectable_value(&mut form.category, cat.clone(), cat);
                                    }
                                });
                        });
                        ui.vertical(|ui| {
                            ui.set_width(half);
                            form_label(ui, "Username", p);
                            text_input(ui, &mut form.username, "name@example.com", half);
                        });
                    });
                    ui.add_space(8.0);

                    render_editor_password_block(ui, p, form, generator_opts, field_w, "Password");
                    ui.add_space(8.0);

                    form_label(ui, "Website", p);
                    text_input(ui, &mut form.url, "https://example.com", field_w);
                }
                ItemKind::SecureNote => {
                    form_label(ui, "Category", p);
                    ComboBox::from_id_salt("modal_entry_category_combo")
                        .selected_text(&form.category)
                        .width(field_w)
                        .height(240.0)
                        .show_ui(ui, |ui| {
                            for cat in &categories {
                                ui.selectable_value(&mut form.category, cat.clone(), cat);
                            }
                        });
                    ui.add_space(8.0);

                    form_label(ui, "Secure note", p);
                    ui.add_sized(
                        [field_w, 130.0],
                        TextEdit::multiline(&mut form.notes)
                            .hint_text("Write encrypted notes, recovery phrases, license keys…")
                            .desired_rows(6)
                            .desired_width((field_w - 26.0).max(120.0))
                            .margin(Margin::symmetric(12, 10)),
                    );
                }
                ItemKind::PaymentCard => {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        ui.vertical(|ui| {
                            ui.set_width(half);
                            form_label(ui, "Category", p);
                            ComboBox::from_id_salt("modal_entry_category_combo")
                                .selected_text(&form.category)
                                .width(half)
                                .height(240.0)
                                .show_ui(ui, |ui| {
                                    for cat in &categories {
                                        ui.selectable_value(&mut form.category, cat.clone(), cat);
                                    }
                                });
                        });
                        ui.vertical(|ui| {
                            ui.set_width(half);
                            form_label(ui, "Cardholder name", p);
                            text_input(ui, &mut form.cardholder, "Full name on card", half);
                        });
                    });
                    ui.add_space(8.0);

                    form_label(ui, "Card number", p);
                    password_input(
                        ui,
                        p,
                        PasswordInput {
                            text: &mut form.card_number,
                            reveal: &mut form.show_card_number,
                            hint: "4532 1234 5678 9012",
                            id: Id::new("editor_card_number_input"),
                            width: field_w,
                            enabled: true,
                            leading_icon: Some(Icon::CreditCard),
                        },
                    );
                    ui.add_space(8.0);

                    let third = ((field_w - 24.0) / 3.0).floor();
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        ui.vertical(|ui| {
                            ui.set_width(third);
                            form_label(ui, "Expiry (MM/YY)", p);
                            text_input(ui, &mut form.card_expiry, "08/29", third);
                        });
                        ui.vertical(|ui| {
                            ui.set_width(third);
                            form_label(ui, "CVV / Security code", p);
                            password_input(
                                ui,
                                p,
                                PasswordInput {
                                    text: &mut form.card_cvv,
                                    reveal: &mut form.show_card_cvv,
                                    hint: "123",
                                    id: Id::new("editor_card_cvv_input"),
                                    width: third,
                                    enabled: true,
                                    leading_icon: None,
                                },
                            );
                        });
                        ui.vertical(|ui| {
                            ui.set_width(third);
                            form_label(ui, "Brand / Network", p);
                            text_input(ui, &mut form.card_brand, "Visa, Mastercard…", third);
                        });
                    });
                }
                ItemKind::Wifi => {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        ui.vertical(|ui| {
                            ui.set_width(half);
                            form_label(ui, "Category", p);
                            ComboBox::from_id_salt("modal_entry_category_combo")
                                .selected_text(&form.category)
                                .width(half)
                                .height(240.0)
                                .show_ui(ui, |ui| {
                                    for cat in &categories {
                                        ui.selectable_value(&mut form.category, cat.clone(), cat);
                                    }
                                });
                        });
                        ui.vertical(|ui| {
                            ui.set_width(half);
                            form_label(ui, "Security protocol", p);
                            ComboBox::from_id_salt("modal_wifi_security_combo")
                                .selected_text(&form.wifi_security)
                                .width(half)
                                .show_ui(ui, |ui| {
                                    for sec in ["WPA3", "WPA2", "WPA2/WPA3", "WEP", "Open"] {
                                        ui.selectable_value(
                                            &mut form.wifi_security,
                                            sec.to_owned(),
                                            sec,
                                        );
                                    }
                                });
                        });
                    });
                    ui.add_space(8.0);

                    form_label(ui, "Network name (SSID)", p);
                    text_input(ui, &mut form.wifi_ssid, "e.g. HomeNetwork_5G", field_w);
                    ui.add_space(8.0);

                    render_editor_password_block(
                        ui,
                        p,
                        form,
                        generator_opts,
                        field_w,
                        "Wi-Fi password",
                    );
                }
                ItemKind::ApiKey => {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        ui.vertical(|ui| {
                            ui.set_width(half);
                            form_label(ui, "Category", p);
                            ComboBox::from_id_salt("modal_entry_category_combo")
                                .selected_text(&form.category)
                                .width(half)
                                .height(240.0)
                                .show_ui(ui, |ui| {
                                    for cat in &categories {
                                        ui.selectable_value(&mut form.category, cat.clone(), cat);
                                    }
                                });
                        });
                        ui.vertical(|ui| {
                            ui.set_width(half);
                            form_label(ui, "Key ID / Access Key", p);
                            text_input(ui, &mut form.username, "e.g. AKIA…, ed25519", half);
                        });
                    });
                    ui.add_space(8.0);

                    render_editor_password_block(
                        ui,
                        p,
                        form,
                        generator_opts,
                        field_w,
                        "Secret key / Token / Private key",
                    );
                    ui.add_space(8.0);

                    form_label(ui, "Public key (optional)", p);
                    text_input(ui, &mut form.api_public_key, "ssh-ed25519 AAAA…", field_w);
                    ui.add_space(8.0);

                    form_label(ui, "Endpoint / Host (optional)", p);
                    text_input(
                        ui,
                        &mut form.url,
                        "https://api.example.com or ssh://host",
                        field_w,
                    );
                }
            }
            ui.add_space(10.0);

            // ---- Tags (multi-label) ---------------------------------------
            form_label(ui, "Tags", p);
            if !form.tags.is_empty() {
                let mut remove_tag_idx: Option<usize> = None;
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                    for (idx, tag) in form.tags.iter().enumerate() {
                        if Btn::ghost(&format!("#{tag}  ×"))
                            .small()
                            .tooltip("Click to remove tag")
                            .show(ui, p)
                            .clicked()
                        {
                            remove_tag_idx = Some(idx);
                        }
                    }
                });
                if let Some(idx) = remove_tag_idx {
                    form.tags.remove(idx);
                }
                ui.add_space(4.0);
            }
            ui.horizontal(|ui| {
                let add_w = 64.0;
                let gap = 8.0;
                ui.spacing_mut().item_spacing.x = gap;
                let inp_w = (field_w - add_w - gap).max(120.0);
                let resp = text_input(
                    ui,
                    &mut form.tag_input,
                    "Add tags (comma-separated, e.g. prod, billing)",
                    inp_w,
                );
                let enter_pressed = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                let has_comma = form.tag_input.contains(',');
                if Btn::secondary("Add")
                    .height(38.0)
                    .width(add_w)
                    .enabled(!form.tag_input.trim().is_empty())
                    .show(ui, p)
                    .clicked()
                    || enter_pressed
                    || has_comma
                {
                    form.add_tags_from_input();
                }
            });
            let suggested: Vec<&String> = existing_vault_tags
                .iter()
                .filter(|t| !form.tags.iter().any(|cur| cur.eq_ignore_ascii_case(t)))
                .take(8)
                .collect();
            if !suggested.is_empty() {
                ui.add_space(4.0);
                let mut pick_tag: Option<String> = None;
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(5.0, 4.0);
                    ui.label(RichText::new("Existing:").size(11.5).color(p.text_muted));
                    for tag in suggested {
                        if pill(ui, &format!("+ #{tag}"), p.accent_text, p.accent_soft)
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            pick_tag = Some(tag.clone());
                        }
                    }
                });
                if let Some(tag) = pick_tag {
                    form.tags.push(tag);
                }
            }
            ui.add_space(10.0);

            // ---- Custom Fields --------------------------------------------
            ui.horizontal(|ui| {
                form_label(ui, "Custom fields", p);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if Btn::ghost("Add field")
                        .icon(Icon::Plus)
                        .small()
                        .show(ui, p)
                        .clicked()
                    {
                        form.custom_fields.push(CustomField::default());
                    }
                });
            });
            if !form.custom_fields.is_empty() {
                let mut remove_field_idx: Option<usize> = None;
                ui.add_space(4.0);
                for (idx, field) in form.custom_fields.iter_mut().enumerate() {
                    ui.push_id(("custom_field_row", idx), |ui| {
                        ui.horizontal(|ui| {
                            let gap = 6.0;
                            ui.spacing_mut().item_spacing.x = gap;
                            let del_w = 30.0;
                            let mask_w = 30.0;
                            let rem = (field_w - del_w - mask_w - gap * 3.0).max(160.0);
                            let lbl_w = (rem * 0.36).floor();
                            let val_w = (rem - lbl_w).max(80.0);

                            text_input(ui, &mut field.label, "Label", lbl_w);
                            ui.add_sized(
                                [val_w, 38.0],
                                TextEdit::singleline(&mut field.value)
                                    .password(field.hidden)
                                    .hint_text(if field.hidden {
                                        "Hidden value"
                                    } else {
                                        "Value"
                                    })
                                    .desired_width((val_w - 26.0).max(40.0))
                                    .vertical_align(Align::Center)
                                    .margin(Margin::symmetric(10, 9)),
                            );
                            let (mask_icon, mask_tip, mask_tint) = if field.hidden {
                                (
                                    Icon::EyeOff,
                                    "Masked (secret) — click to make plain text",
                                    p.accent_text,
                                )
                            } else {
                                (
                                    Icon::Eye,
                                    "Plain text — click to mask as secret",
                                    p.text_muted,
                                )
                            };
                            if icon_button(ui, mask_icon, mask_tip, mask_w, mask_tint, p.bg_hover)
                                .clicked()
                            {
                                field.hidden = !field.hidden;
                            }
                            if icon_button(
                                ui,
                                Icon::Close,
                                "Remove field",
                                del_w,
                                p.text_muted,
                                p.danger_soft,
                            )
                            .clicked()
                            {
                                remove_field_idx = Some(idx);
                            }
                        });
                    });
                    ui.add_space(4.0);
                }
                if let Some(idx) = remove_field_idx {
                    form.custom_fields.remove(idx);
                }
            }

            if form.item_kind != ItemKind::SecureNote {
                ui.add_space(6.0);
                form_label(ui, "Notes", p);
                ui.add_sized(
                    [field_w, 58.0],
                    TextEdit::multiline(&mut form.notes)
                        .hint_text("Recovery codes, security questions, PINs…")
                        .desired_rows(2)
                        .desired_width((field_w - 26.0).max(120.0))
                        .margin(Margin::symmetric(12, 8)),
                );
            }
            ui.add_space(8.0);
            ui.checkbox(
                &mut form.favorite,
                RichText::new("Add to favorites").color(p.text_secondary),
            );

            if let Some(err) = &form.error {
                ui.add_space(8.0);
                alert(ui, p, Tone::Danger, err);
            }

            modal_footer(ui, |ui| {
                if Btn::primary(if is_edit { "Save changes" } else { "Save item" })
                    .icon(Icon::Check)
                    .tooltip("Save (Ctrl+S)")
                    .show(ui, p)
                    .clicked()
                {
                    save_form = true;
                }
                if Btn::secondary("Cancel").show(ui, p).clicked() {
                    cancel_form = true;
                }
            });
        });

        if closed || cancel_form {
            self.close_editor();
        } else if save_form {
            self.commit_entry_form();
        }
    }

    pub(super) fn render_generator_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.show_generator_modal {
            return;
        }
        let mut copy_pwd: Option<String> = None;
        let copied = self.is_recently_copied("gen_modal");

        let spec = ModalSpec::new("generator_modal", "Password generator", Icon::Key, 480.0)
            .subtitle("Cryptographically secure random passwords and Diceware passphrases");
        let preview = &mut self.generated_preview;
        let opts = &mut self.generator_opts;
        let (closed, _) = show_modal(ctx, p, &spec, |ui| {
            Frame::new()
                .fill(p.bg_input)
                .stroke(Stroke::new(1.0_f32, p.border_strong))
                .corner_radius(CornerRadius::same(RADIUS_LG))
                .inner_margin(Margin::symmetric(16, 14))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let text_w = (ui.available_width() - 72.0).max(120.0);
                        ui.allocate_ui_with_layout(
                            Vec2::new(text_w, 24.0),
                            Layout::top_down(Align::LEFT),
                            |ui| {
                                ui.add(
                                    egui::Label::new(colorized_password_job(preview, p, 17.0))
                                        .wrap(),
                                );
                            },
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            let (ic, tint, bg) = if copied {
                                (Icon::Check, p.success, p.success_soft)
                            } else {
                                (Icon::Copy, p.text_secondary, p.bg_hover)
                            };
                            if icon_button(ui, ic, "Copy", 32.0, tint, bg).clicked() {
                                copy_pwd = Some(preview.clone());
                            }
                            if icon_button(
                                ui,
                                Icon::Refresh,
                                "Regenerate",
                                32.0,
                                p.text_secondary,
                                p.bg_hover,
                            )
                            .clicked()
                            {
                                *preview = generate_password(opts);
                            }
                        });
                    });
                });
            ui.add_space(8.0);
            render_segmented_strength(ui, preview, p);
            subtle_divider(ui, p);
            if render_generator_controls(ui, opts, p) {
                *preview = generate_password(opts);
            }
            modal_footer(ui, |ui| {
                let copy_label = if copied {
                    "Copied"
                } else if opts.mode == GeneratorMode::Passphrase {
                    "Copy passphrase"
                } else {
                    "Copy password"
                };
                if Btn::primary(copy_label)
                    .icon(if copied { Icon::Check } else { Icon::Copy })
                    .show(ui, p)
                    .clicked()
                {
                    copy_pwd = Some(preview.clone());
                }
                if Btn::secondary("Regenerate")
                    .icon(Icon::Refresh)
                    .show(ui, p)
                    .clicked()
                {
                    *preview = generate_password(opts);
                }
            });
        });

        if closed {
            self.show_generator_modal = false;
        }
        if let Some(pwd) = copy_pwd {
            let label = if self.generator_opts.mode == GeneratorMode::Passphrase {
                "Passphrase"
            } else {
                "Password"
            };
            self.copy_to_clipboard(&pwd, label, true, Some("gen_modal".to_owned()));
        }
    }

    pub(super) fn render_settings_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.show_settings_modal {
            return;
        }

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
        let current_lock_on_os = self
            .session
            .as_ref()
            .map_or(true, |s| s.data.settings.lock_on_os_lock_or_sleep);
        let mut new_lock_on_os = current_lock_on_os;
        let current_lock_on_min = self
            .session
            .as_ref()
            .map_or(true, |s| s.data.settings.lock_on_minimize);
        let mut new_lock_on_min = current_lock_on_min;
        let current_capture_prot = self.screen_capture_protection;
        let mut new_capture_prot = current_capture_prot;
        let capture_prot_status = self.capture_protection_status;
        let capture_prot_supported = CaptureProtectionStatus::is_supported_platform();
        let current_hello_enrolled = self.hello_enrolled;
        let mut new_hello_enrolled = current_hello_enrolled;
        let hello_avail = self.hello_availability.clone();
        let hello_busy = self.pending_hello_enroll.is_some();
        let tray_supported = SystemTrayHost::is_supported_platform();
        let current_min_to_tray = self.minimize_to_tray;
        let mut new_min_to_tray = current_min_to_tray;
        let current_close_to_tray = self.close_to_tray;
        let mut new_close_to_tray = current_close_to_tray;
        let current_hk_enabled = self.quick_search_hotkey_enabled;
        let mut new_hk_enabled = current_hk_enabled;
        let current_hk = self.quick_search_hotkey;
        let mut new_hk = current_hk;
        let hotkey_status = self.hotkey_status();
        let current_ext_enabled = self.browser_extension_enabled;
        let mut new_ext_enabled = current_ext_enabled;
        let bridge_running = self.is_browser_bridge_running();
        let reg_status = self.browser_reg_status.clone();
        let chrome_ext_ids = self.chrome_extension_ids.clone();
        let current_auto_updates = self.auto_check_updates;
        let mut new_auto_updates = current_auto_updates;
        let update_checking = self.pending_update_check.is_some();
        let update_summary = self.update_status_summary.clone();
        let mut new_theme = self.theme_mode;
        let current_browser = self.preferred_browser();
        let browser_options = self.installed_browsers.clone();
        let vault_path_str = self.vault_path.display().to_string();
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
        let mut trigger_test_quick_search = false;
        let mut trigger_hide_to_tray = false;
        let mut trigger_register_ext = false;
        let mut trigger_unregister_ext = false;
        let mut trigger_add_chrome_id = false;
        let mut remove_chrome_id: Option<String> = None;
        let mut trigger_check_updates = false;

        let spec = ModalSpec::new("settings_modal", "Settings", Icon::Sliders, 580.0)
            .subtitle("Security, appearance and vault storage");
        let custom_browser_input = &mut self.custom_browser_input;
        let chrome_ext_id_input = &mut self.chrome_ext_id_input;
        let change_pw_form = &mut self.change_pw_form;
        let logo_tex = self.logo_tex.as_ref();

        let (closed, _) = show_modal(ctx, p, &spec, |ui| {
            // ---- Security --------------------------------------------------
            section_title(ui, p, Icon::ShieldCheck, "Security");
            card(p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                settings_row(
                    ui,
                    p,
                    "Auto-lock",
                    "Lock the vault after a period of inactivity.",
                    130.0,
                    |ui| {
                        let timeout_label = |m: u32| -> &'static str {
                            match m {
                                0 => "Never",
                                1 => "1 minute",
                                5 => "5 minutes",
                                10 => "10 minutes",
                                15 => "15 minutes",
                                30 => "30 minutes",
                                _ => "Custom",
                            }
                        };
                        ComboBox::from_id_salt("auto_lock_combo")
                            .selected_text(timeout_label(new_timeout))
                            .width(130.0)
                            .show_ui(ui, |ui| {
                                for &opt in &[1u32, 5, 10, 15, 30, 0] {
                                    ui.selectable_value(&mut new_timeout, opt, timeout_label(opt));
                                }
                            });
                    },
                );
                subtle_divider(ui, p);
                settings_row(
                    ui,
                    p,
                    if cfg!(windows) {
                        "Lock on Windows lock & sleep"
                    } else {
                        "Lock on OS lock & sleep"
                    },
                    "Lock immediately on Windows lock (Win+L), disconnect, or system sleep.",
                    48.0,
                    |ui| {
                        toggle_switch(ui, p, &mut new_lock_on_os, true);
                    },
                );
                subtle_divider(ui, p);
                settings_row(
                    ui,
                    p,
                    "Lock on minimize",
                    "Lock the vault immediately whenever the main window is minimized (including to tray).",
                    48.0,
                    |ui| {
                        toggle_switch(ui, p, &mut new_lock_on_min, true);
                    },
                );
                subtle_divider(ui, p);
                let capture_desc = if !capture_prot_supported {
                    "Hide window during screen sharing (Windows SetWindowDisplayAffinity only)."
                } else if capture_prot_status == CaptureProtectionStatus::BlackedOutMonitorOnly {
                    "Hide revealed secrets from screenshots & screen sharing (blackout mode active)."
                } else {
                    "Hide revealed secrets from screenshots & screen sharing (SetWindowDisplayAffinity)."
                };
                settings_row(
                    ui,
                    p,
                    "Screen-capture protection",
                    capture_desc,
                    48.0,
                    |ui| {
                        toggle_switch(ui, p, &mut new_capture_prot, capture_prot_supported);
                    },
                );
                subtle_divider(ui, p);
                let hello_desc = if hello_busy {
                    "Waiting for Windows Hello verification…".to_owned()
                } else if current_hello_enrolled && hello_avail.is_available() {
                    "Enabled for this vault on this PC. Master password remains the root of trust."
                        .to_owned()
                } else {
                    hello_avail.description()
                };
                let hello_can_toggle =
                    !busy_rekey && !hello_busy && (hello_avail.is_available() || current_hello_enrolled);
                settings_row(
                    ui,
                    p,
                    "Windows Hello Quick Unlock",
                    &hello_desc,
                    48.0,
                    |ui| {
                        if hello_busy {
                            ui.spinner();
                        } else {
                            toggle_switch(ui, p, &mut new_hello_enrolled, hello_can_toggle);
                        }
                    },
                );
                subtle_divider(ui, p);
                settings_row(
                    ui,
                    p,
                    "Clear copied passwords",
                    "Wipe secrets from the clipboard automatically.",
                    130.0,
                    |ui| {
                        let clip_label = |s: u32| -> &'static str {
                            match s {
                                0 => "Never",
                                15 => "After 15 sec",
                                30 => "After 30 sec",
                                60 => "After 60 sec",
                                _ => "Custom",
                            }
                        };
                        ComboBox::from_id_salt("clipboard_clear_combo")
                            .selected_text(clip_label(new_clip_clear))
                            .width(130.0)
                            .show_ui(ui, |ui| {
                                for &opt in &[15u32, 30, 60, 0] {
                                    ui.selectable_value(&mut new_clip_clear, opt, clip_label(opt));
                                }
                            });
                    },
                );
                subtle_divider(ui, p);
                settings_row(
                    ui,
                    p,
                    "Clipboard",
                    "Remove anything MyPassKey copied right now.",
                    130.0,
                    |ui| {
                        if Btn::secondary("Clear now")
                            .icon(Icon::Clipboard)
                            .small()
                            .show(ui, p)
                            .clicked()
                        {
                            trigger_clear_clipboard = true;
                        }
                    },
                );
            });

            // ---- System tray & Quick Search --------------------------------
            ui.add_space(18.0);
            section_title(ui, p, Icon::Search, "System tray & Quick Search");
            card(p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                settings_row(
                    ui,
                    p,
                    "Minimize to system tray",
                    if tray_supported {
                        "Hide MyPassKey in the Windows notification area when minimized instead of the taskbar."
                    } else {
                        "System tray integration is currently available on Windows."
                    },
                    48.0,
                    |ui| {
                        toggle_switch(ui, p, &mut new_min_to_tray, tray_supported);
                    },
                );
                subtle_divider(ui, p);
                settings_row(
                    ui,
                    p,
                    "Close button hides to tray",
                    "Keep MyPassKey running in the tray when clicking ×. Use the tray menu to quit.",
                    48.0,
                    |ui| {
                        toggle_switch(ui, p, &mut new_close_to_tray, tray_supported);
                    },
                );
                subtle_divider(ui, p);
                let hk_desc = match hotkey_status {
                    HotkeyStatus::Active(hk) => format!(
                        "Active ({}) — summon the floating Quick-Search & Copy overlay from any app.",
                        hk.label()
                    ),
                    HotkeyStatus::Conflict(hk) => format!(
                        "{} is already claimed by another app — choose a different shortcut below.",
                        hk.label()
                    ),
                    HotkeyStatus::Failed(code) => {
                        format!("Could not register global hotkey (OS error {code}).")
                    }
                    HotkeyStatus::Unsupported => {
                        "Global hotkeys are currently available on Windows.".to_owned()
                    }
                    HotkeyStatus::Disabled => {
                        "Summon the floating Quick-Search & Copy overlay from any app.".to_owned()
                    }
                };
                settings_row(
                    ui,
                    p,
                    "Global Quick-Search hotkey",
                    &hk_desc,
                    48.0,
                    |ui| {
                        toggle_switch(ui, p, &mut new_hk_enabled, tray_supported);
                    },
                );
                if matches!(hotkey_status, HotkeyStatus::Conflict(_) | HotkeyStatus::Failed(_)) {
                    ui.add_space(6.0);
                    alert(
                        ui,
                        p,
                        Tone::Warning,
                        "Shortcut conflict detected — pick another combination below to activate global Quick Search.",
                    );
                }
                subtle_divider(ui, p);
                settings_row(
                    ui,
                    p,
                    "Quick-Search shortcut",
                    "Press anywhere to search and copy secrets, or press again to dismiss.",
                    165.0,
                    |ui| {
                        ui.add_enabled_ui(tray_supported && new_hk_enabled, |ui| {
                            ComboBox::from_id_salt("quick_search_hotkey_combo")
                                .selected_text(new_hk.label())
                                .width(165.0)
                                .show_ui(ui, |ui| {
                                    for &opt in QuickSearchHotkey::ALL {
                                        ui.selectable_value(&mut new_hk, opt, opt.label());
                                    }
                                });
                        });
                    },
                );
                if tray_supported {
                    subtle_divider(ui, p);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                        if Btn::secondary("Open Quick Search")
                            .icon(Icon::Search)
                            .small()
                            .enabled(!busy_rekey)
                            .tooltip("Preview the lightweight Quick-Search & Copy overlay now")
                            .show(ui, p)
                            .clicked()
                        {
                            trigger_test_quick_search = true;
                        }
                        if Btn::secondary("Hide to tray now")
                            .icon(Icon::Device)
                            .small()
                            .enabled(!busy_rekey)
                            .tooltip("Send MyPassKey to the Windows system tray")
                            .show(ui, p)
                            .clicked()
                        {
                            trigger_hide_to_tray = true;
                        }
                    });
                }
            });

            // ---- Browser extension (Native Messaging) ----------------------
            ui.add_space(18.0);
            section_title(ui, p, Icon::Globe, "Browser extension (Native Messaging)");
            card(p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let bridge_desc = if bridge_running {
                    "Local authenticated bridge active (127.0.0.1, per-session 256-bit token). Zero plaintext when locked."
                } else {
                    "Enable Chrome, Edge & Firefox Native Messaging for URL matching, autofill, and save-login prompts."
                };
                settings_row(
                    ui,
                    p,
                    "Enable browser extension bridge",
                    bridge_desc,
                    48.0,
                    |ui| {
                        toggle_switch(ui, p, &mut new_ext_enabled, true);
                    },
                );
                subtle_divider(ui, p);

                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                    let badge = |ui: &mut Ui, label: &str, active: bool| {
                        let (fg, bg) = if active {
                            Tone::Success.colors(p)
                        } else {
                            Tone::Neutral.colors(p)
                        };
                        let text = if active {
                            format!("{label}: Registered")
                        } else {
                            format!("{label}: Not registered")
                        };
                        pill(ui, &text, fg, bg);
                    };
                    badge(ui, "Chrome", reg_status.chrome_registered);
                    badge(ui, "Edge", reg_status.edge_registered);
                    badge(ui, "Firefox", reg_status.firefox_registered);
                });

                if reg_status.host_exe_path.is_none() {
                    ui.add_space(8.0);
                    alert(
                        ui,
                        p,
                        Tone::Warning,
                        "mypasskey-native-host executable not found next to MyPassKey. Build both binaries (`cargo build`) before registering.",
                    );
                }

                subtle_divider(ui, p);
                ui.label(
                    RichText::new("Chrome / Edge Extension IDs")
                        .font(FontId::new(12.5, semibold_family()))
                        .color(p.text_primary),
                );
                ui.label(
                    RichText::new(
                        "Firefox works automatically. For unpacked Chrome/Edge installs, paste the 32-letter Extension ID from chrome://extensions or edge://extensions.",
                    )
                    .size(11.5)
                    .color(p.text_muted),
                );
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let w = (ui.available_width() - 68.0).max(140.0);
                    text_input(
                        ui,
                        chrome_ext_id_input,
                        "32-letter extension ID (e.g. abcdefgh…)",
                        w,
                    );
                    if Btn::secondary("Add").small().show(ui, p).clicked() {
                        trigger_add_chrome_id = true;
                    }
                });

                if !chrome_ext_ids.is_empty() {
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                        for ext_id in &chrome_ext_ids {
                            Frame::new()
                                .fill(p.bg_elevated)
                                .stroke(Stroke::new(1.0_f32, p.border_subtle))
                                .corner_radius(CornerRadius::same(RADIUS_MD))
                                .inner_margin(Margin::symmetric(8, 3))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 4.0;
                                        ui.label(
                                            RichText::new(ext_id)
                                                .size(11.0)
                                                .monospace()
                                                .color(p.text_secondary),
                                        );
                                        if icon_button(
                                            ui,
                                            Icon::Close,
                                            "Remove extension ID",
                                            18.0,
                                            p.text_muted,
                                            p.danger_soft,
                                        )
                                        .clicked()
                                        {
                                            remove_chrome_id = Some(ext_id.clone());
                                        }
                                    });
                                });
                        }
                    });
                }

                subtle_divider(ui, p);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                    if Btn::primary("Register for Chrome, Edge & Firefox")
                        .icon(Icon::Globe)
                        .small()
                        .enabled(reg_status.host_exe_path.is_some())
                        .tooltip("Writes Native Messaging manifests and per-user HKCU registry keys (no admin needed)")
                        .show(ui, p)
                        .clicked()
                    {
                        trigger_register_ext = true;
                    }
                    if reg_status.any_registered()
                        && Btn::secondary("Unregister")
                            .small()
                            .tooltip("Removes Native Messaging manifests and HKCU registry entries")
                            .show(ui, p)
                            .clicked()
                    {
                        trigger_unregister_ext = true;
                    }
                });
            });

            // ---- Master password ------------------------------------------
            ui.add_space(18.0);
            section_title(ui, p, Icon::Lock, "Master password");
            card(p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let w = ui.available_width();
                ui.add(
                    egui::Label::new(
                        RichText::new(
                            "Changing it re-encrypts the whole vault with a freshly derived key.",
                        )
                        .size(12.0)
                        .color(p.text_muted),
                    )
                    .wrap(),
                );
                ui.add_space(8.0);
                let mut reveal = change_pw_form.show_passwords;
                password_input(
                    ui,
                    p,
                    PasswordInput {
                        text: &mut change_pw_form.current,
                        reveal: &mut reveal,
                        hint: "Current master password",
                        id: Id::new("settings_current_pw"),
                        width: w,
                        enabled: !busy_rekey,
                        leading_icon: Some(Icon::Lock),
                    },
                );
                ui.add_space(6.0);
                password_input(
                    ui,
                    p,
                    PasswordInput {
                        text: &mut change_pw_form.new_pass,
                        reveal: &mut reveal,
                        hint: "New master password",
                        id: Id::new("settings_new_pw"),
                        width: w,
                        enabled: !busy_rekey,
                        leading_icon: Some(Icon::Key),
                    },
                );
                if !change_pw_form.new_pass.is_empty() {
                    ui.add_space(4.0);
                    render_segmented_strength(ui, &change_pw_form.new_pass, p);
                }
                ui.add_space(6.0);
                password_input(
                    ui,
                    p,
                    PasswordInput {
                        text: &mut change_pw_form.confirm,
                        reveal: &mut reveal,
                        hint: "Confirm new master password",
                        id: Id::new("settings_confirm_pw"),
                        width: w,
                        enabled: !busy_rekey,
                        leading_icon: Some(Icon::Key),
                    },
                );
                change_pw_form.show_passwords = reveal;

                if let Some(err) = &change_pw_form.error {
                    ui.add_space(8.0);
                    alert(ui, p, Tone::Danger, err);
                }
                ui.add_space(10.0);
                if busy_rekey {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(
                            RichText::new("Re-encrypting vault…")
                                .font(FontId::new(13.0, semibold_family()))
                                .color(p.accent_text),
                        );
                    });
                } else if Btn::primary("Update master password")
                    .icon(Icon::ShieldCheck)
                    .show(ui, p)
                    .clicked()
                {
                    trigger_change_pw = true;
                }
            });

            // ---- Appearance & browser -------------------------------------
            ui.add_space(18.0);
            section_title(ui, p, Icon::Sun, "Appearance & links");
            card(p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                settings_row(ui, p, "Theme", "Dark or light interface.", 180.0, |ui| {
                    segmented(
                        ui,
                        p,
                        &mut new_theme,
                        &[(ThemeMode::Dark, "Dark"), (ThemeMode::Light, "Light")],
                        180.0,
                    );
                });
                subtle_divider(ui, p);
                settings_row(
                    ui,
                    p,
                    "Open websites with",
                    "Used when you open an item's website.",
                    180.0,
                    |ui| {
                        ComboBox::from_id_salt("settings_browser_combo")
                            .selected_text(current_browser.short_label())
                            .width(180.0)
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
                                    .selectable_label(is_custom, "Custom executable…")
                                    .clicked()
                                {
                                    picked_browser =
                                        Some(BrowserChoice::Custom(custom_browser_input.clone()));
                                }
                            });
                    },
                );
                if matches!(current_browser, BrowserChoice::Custom(_)) {
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let w = (ui.available_width() - 80.0).max(140.0);
                        text_input(ui, custom_browser_input, r"C:\Path\To\browser.exe", w);
                        if Btn::secondary("Apply").show(ui, p).clicked() {
                            trigger_save_custom_browser = true;
                        }
                    });
                }
            });

            // ---- Vault & backups ------------------------------------------
            ui.add_space(18.0);
            section_title(ui, p, Icon::Folder, "Vault & backups");
            card(p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (tile, _) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::hover());
                    paint_icon_tile(
                        ui.painter(),
                        tile,
                        Icon::ShieldCheck,
                        p.success,
                        p.success_soft,
                    );
                    ui.add_space(4.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.label(
                            RichText::new("Encrypted at rest")
                                .font(FontId::new(13.0, semibold_family()))
                                .color(p.text_primary),
                        );
                        ui.label(
                            RichText::new("App-bound Argon2id key derivation  ·  AES-256-GCM (v2)")
                                .size(12.0)
                                .color(p.text_muted),
                        );
                    });
                });
                ui.add_space(10.0);
                Frame::new()
                    .fill(p.bg_input)
                    .stroke(Stroke::new(1.0_f32, p.border_subtle))
                    .corner_radius(CornerRadius::same(RADIUS_MD))
                    .inner_margin(Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let w = (ui.available_width() - 34.0).max(80.0);
                            ui.add_sized(
                                [w, 22.0],
                                egui::Label::new(
                                    RichText::new(&vault_path_str)
                                        .size(11.5)
                                        .monospace()
                                        .color(p.text_secondary),
                                )
                                .truncate(),
                            )
                            .on_hover_text(&vault_path_str);
                            if icon_button(
                                ui,
                                Icon::Copy,
                                "Copy path",
                                26.0,
                                p.text_muted,
                                p.bg_hover,
                            )
                            .clicked()
                            {
                                trigger_copy_path = true;
                            }
                        });
                    });
                ui.add_space(10.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                    if Btn::secondary("Export backup")
                        .icon(Icon::Export)
                        .small()
                        .tooltip("Encrypted .mpkbackup — restorable only with your master password")
                        .show(ui, p)
                        .clicked()
                    {
                        trigger_export_data = true;
                    }
                    if Btn::secondary("Import / restore")
                        .icon(Icon::Import)
                        .small()
                        .tooltip("Merge or restore an encrypted .mpkbackup / .mpk")
                        .show(ui, p)
                        .clicked()
                    {
                        trigger_import_data = true;
                    }
                    if Btn::secondary("Save vault as…")
                        .small()
                        .tooltip("Save the active vault to a new location")
                        .show(ui, p)
                        .clicked()
                    {
                        trigger_save_as = true;
                    }
                    if Btn::secondary("Switch vault…")
                        .small()
                        .enabled(!busy_rekey)
                        .tooltip("Lock and open another vault file")
                        .show(ui, p)
                        .clicked()
                    {
                        trigger_switch_vault = true;
                    }
                });
            });

            // ---- Updates --------------------------------------------------
            ui.add_space(18.0);
            section_title(ui, p, Icon::Refresh, "Updates");
            card(p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                settings_row(
                    ui,
                    p,
                    "Check for updates automatically",
                    "Checks for new releases and mandatory security builds on startup.",
                    48.0,
                    |ui| {
                        toggle_switch(ui, p, &mut new_auto_updates, true);
                    },
                );
                subtle_divider(ui, p);
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.label(
                            RichText::new(format!(
                                "Installed: v{} (build {})",
                                env!("CARGO_PKG_VERSION"),
                                APP_BUILD_NUMBER
                            ))
                            .font(FontId::new(12.5, semibold_family()))
                            .color(p.text_primary),
                        );
                        let status_line = if update_checking {
                            "Checking for updates…".to_owned()
                        } else if let Some(ref s) = update_summary {
                            s.clone()
                        } else {
                            "Required security updates are enforced automatically when detected."
                                .to_owned()
                        };
                        ui.label(RichText::new(status_line).size(11.5).color(p.text_muted));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if update_checking {
                            ui.spinner();
                        } else if Btn::secondary("Check now")
                            .icon(Icon::Refresh)
                            .small()
                            .show(ui, p)
                            .clicked()
                        {
                            trigger_check_updates = true;
                        }
                    });
                });
            });

            // ---- About ----------------------------------------------------
            ui.add_space(18.0);
            ui.horizontal(|ui| {
                draw_app_logo(ui, logo_tex, 34.0, p);
                ui.add_space(4.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(
                        RichText::new(format!(
                            "MyPassKey {} (build {})",
                            env!("CARGO_PKG_VERSION"),
                            APP_BUILD_NUMBER
                        ))
                        .font(FontId::new(13.0, bold_family()))
                        .color(p.text_primary),
                    );
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.label(
                            RichText::new(APP_COPYRIGHT_NOTICE)
                                .size(11.5)
                                .color(p.text_muted),
                        );
                        ui.label(RichText::new("·").size(11.5).color(p.text_muted));
                        if ui
                            .add(
                                egui::Label::new(
                                    RichText::new(APP_WEBSITE_DISPLAY)
                                        .size(11.5)
                                        .color(p.accent_text),
                                )
                                .sense(Sense::click()),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(APP_WEBSITE_URL)
                            .clicked()
                        {
                            trigger_open_website = true;
                        }
                    });
                });
            });
        });

        if closed && !busy_rekey {
            self.show_settings_modal = false;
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
        if new_lock_on_os != current_lock_on_os {
            if let Some(session) = &mut self.session {
                session.data.settings.lock_on_os_lock_or_sleep = new_lock_on_os;
            }
            if self.persist_session() {
                let msg = if new_lock_on_os {
                    "Auto-lock on Windows lock & sleep enabled"
                } else {
                    "Auto-lock on Windows lock & sleep disabled"
                };
                self.show_toast(msg, ToastKind::Success);
            }
        }
        if new_lock_on_min != current_lock_on_min {
            if let Some(session) = &mut self.session {
                session.data.settings.lock_on_minimize = new_lock_on_min;
            }
            if self.persist_session() {
                let msg = if new_lock_on_min {
                    "Auto-lock on minimize enabled"
                } else {
                    "Auto-lock on minimize disabled"
                };
                self.show_toast(msg, ToastKind::Success);
            }
        }
        if new_capture_prot != current_capture_prot {
            self.set_screen_capture_protection_enabled(new_capture_prot, true);
        }
        if new_hello_enrolled != current_hello_enrolled && !hello_busy && !busy_rekey {
            if new_hello_enrolled {
                self.start_enable_windows_hello();
            } else {
                self.disable_windows_hello();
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
        if new_min_to_tray != current_min_to_tray {
            self.set_minimize_to_tray_enabled(new_min_to_tray);
        }
        if new_close_to_tray != current_close_to_tray {
            self.set_close_to_tray_enabled(new_close_to_tray);
        }
        if new_hk_enabled != current_hk_enabled || new_hk != current_hk {
            self.set_quick_search_hotkey_config(new_hk_enabled, new_hk);
        }
        if trigger_test_quick_search && !busy_rekey {
            self.show_settings_modal = false;
            self.change_pw_form.clear_secure();
            self.open_quick_search(ctx, None);
        }
        if trigger_hide_to_tray && !busy_rekey {
            self.show_settings_modal = false;
            self.change_pw_form.clear_secure();
            self.hide_to_tray(ctx, true);
        }
        if new_ext_enabled != current_ext_enabled {
            self.set_browser_extension_enabled(ctx, new_ext_enabled);
        }
        if trigger_add_chrome_id {
            let id = self.chrome_ext_id_input.clone();
            self.add_chrome_extension_id(&id);
        }
        if let Some(id) = remove_chrome_id {
            self.remove_chrome_extension_id(&id);
        }
        if trigger_register_ext {
            self.register_browser_extension_hosts(ctx);
        }
        if trigger_unregister_ext {
            self.unregister_browser_extension_hosts();
        }
        if trigger_clear_clipboard {
            self.clear_clipboard(true);
        }
        if trigger_copy_path {
            self.copy_to_clipboard(&vault_path_str, "Vault path", false, None);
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
        if new_auto_updates != current_auto_updates {
            self.set_auto_check_updates_enabled(new_auto_updates);
        }
        if trigger_check_updates {
            self.start_update_check(true);
        }
    }

    pub(super) fn render_update_available_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(info) = self.available_update_modal.clone() else {
            return;
        };

        let mut download_clicked = false;
        let mut notes_clicked = false;
        let mut skip_clicked = false;
        let mut later_clicked = false;

        let title = format!("Update available — v{}", info.latest_version);
        let subtitle = if let Some(ref date) = info.release_date {
            format!("Released {date}")
        } else {
            "A newer version of MyPassKey is ready to download".to_owned()
        };
        let spec = ModalSpec::new("update_available_modal", &title, Icon::Refresh, 490.0)
            .subtitle(&subtitle)
            .order(egui::Order::Tooltip);

        let (closed, _) = show_modal(ctx, p, &spec, |ui| {
            card(p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 4.0);
                    pill(
                        ui,
                        &format!(
                            "Installed: v{} (build {})",
                            env!("CARGO_PKG_VERSION"),
                            APP_BUILD_NUMBER
                        ),
                        p.text_secondary,
                        p.bg_hover,
                    );
                    ui.label(RichText::new("→").color(p.text_muted));
                    let new_lbl = if info.latest_build > 0 {
                        format!(
                            "Latest: v{} (build {})",
                            info.latest_version, info.latest_build
                        )
                    } else {
                        format!("Latest: v{}", info.latest_version)
                    };
                    let (fg, bg) = Tone::Success.colors(p);
                    pill(ui, &new_lbl, fg, bg);
                });
            });

            if !info.highlights.is_empty() {
                ui.add_space(12.0);
                eyebrow(ui, "What's new", p);
                ui.add_space(6.0);
                for item in &info.highlights {
                    ui.horizontal_top(|ui| {
                        ui.label(RichText::new("•").color(p.accent_text));
                        ui.add(
                            egui::Label::new(
                                RichText::new(item).size(12.5).color(p.text_secondary),
                            )
                            .wrap(),
                        );
                    });
                }
            }

            if let Some(ref sha) = info.installer_sha256 {
                ui.add_space(10.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("Installer SHA-256: {sha}"))
                            .size(11.0)
                            .monospace()
                            .color(p.text_muted),
                    )
                    .truncate(),
                )
                .on_hover_text(sha);
            }

            modal_footer(ui, |ui| {
                if Btn::primary("Download update")
                    .icon(Icon::External)
                    .show(ui, p)
                    .clicked()
                {
                    download_clicked = true;
                }
                if Btn::secondary("Release notes").show(ui, p).clicked() {
                    notes_clicked = true;
                }
                if Btn::ghost("Skip version").show(ui, p).clicked() {
                    skip_clicked = true;
                }
                if Btn::ghost("Later").show(ui, p).clicked() {
                    later_clicked = true;
                }
            });
        });

        if download_clicked {
            self.open_url(&info.download_url);
            self.available_update_modal = None;
        } else if notes_clicked {
            self.open_url(&info.release_notes_url);
        } else if skip_clicked {
            self.skip_update_version(&info.latest_version);
        } else if closed || later_clicked {
            self.available_update_modal = None;
        }
    }

    /// Non-dismissible full-window blocking gate shown whenever the running build is below
    /// `min_required_version` or `min_required_build` (e.g. a critical security fix).
    pub(super) fn render_required_update_gate(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(info) = self.required_update_block.clone() else {
            return;
        };

        let checking = self.pending_update_check.is_some();
        let mut download_clicked = false;
        let mut notes_clicked = false;
        let mut recheck_clicked = false;
        let mut exit_clicked = false;
        let logo_tex = self.logo_tex.as_ref();
        let download_lbl = format!("Download MyPassKey v{}", info.latest_version);

        egui::CentralPanel::default()
            .frame(Frame::new().fill(p.bg_canvas).inner_margin(Margin::same(24)))
            .show(ctx, |ui| {
                let avail_h = ui.available_height();
                let top_pad = ((avail_h - 460.0) * 0.42).max(24.0);
                ui.add_space(top_pad);
                ui.vertical_centered(|ui| {
                    let card_w = ui.available_width().min(540.0);
                    Frame::new()
                        .fill(p.bg_surface)
                        .stroke(Stroke::new(1.5_f32, p.danger))
                        .corner_radius(CornerRadius::same(RADIUS_LG + 2))
                        .shadow(p.float_shadow())
                        .inner_margin(Margin::same(26))
                        .show(ui, |ui| {
                            ui.set_width(card_w);
                            ui.with_layout(Layout::top_down(Align::LEFT), |ui| {
                                ui.horizontal(|ui| {
                                    draw_app_logo(ui, logo_tex, 38.0, p);
                                    ui.add_space(6.0);
                                    ui.vertical(|ui| {
                                        ui.spacing_mut().item_spacing.y = 2.0;
                                        let (fg, bg) = Tone::Danger.colors(p);
                                        pill(ui, "REQUIRED UPDATE", fg, bg);
                                        ui.label(
                                            RichText::new("Update required to run MyPassKey")
                                                .font(FontId::new(19.0, bold_family()))
                                                .color(p.text_primary),
                                        );
                                    });
                                });

                                ui.add_space(14.0);
                                let reason_text = info.reason.as_deref().unwrap_or(
                                    "This version of MyPassKey is below the minimum required build \
                                     due to a critical security or stability fix. Install the latest \
                                     release to continue accessing your vault safely.",
                                );
                                alert(ui, p, Tone::Danger, reason_text);

                                ui.add_space(14.0);
                                card(p).show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
                                        pill(
                                            ui,
                                            &format!(
                                                "Installed: v{} (build {})",
                                                env!("CARGO_PKG_VERSION"),
                                                APP_BUILD_NUMBER
                                            ),
                                            p.text_secondary,
                                            p.bg_hover,
                                        );
                                        let req_lbl = match (
                                            &info.min_required_version,
                                            info.min_required_build,
                                        ) {
                                            (Some(v), Some(b)) => {
                                                format!("Minimum required: v{v} (build {b})")
                                            }
                                            (Some(v), None) => format!("Minimum required: v{v}"),
                                            (None, Some(b)) => {
                                                format!("Minimum required: build {b}")
                                            }
                                            (None, None) => {
                                                format!("Required: v{}", info.latest_version)
                                            }
                                        };
                                        let (dfg, dbg) = Tone::Warning.colors(p);
                                        pill(ui, &req_lbl, dfg, dbg);
                                        let (sfg, sbg) = Tone::Success.colors(p);
                                        pill(
                                            ui,
                                            &format!("Latest: v{}", info.latest_version),
                                            sfg,
                                            sbg,
                                        );
                                    });
                                });

                                if !info.highlights.is_empty() {
                                    ui.add_space(12.0);
                                    eyebrow(ui, "What's in this release", p);
                                    ui.add_space(6.0);
                                    for item in &info.highlights {
                                        ui.horizontal_top(|ui| {
                                            ui.label(RichText::new("•").color(p.accent_text));
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(item)
                                                        .size(12.5)
                                                        .color(p.text_secondary),
                                                )
                                                .wrap(),
                                            );
                                        });
                                    }
                                }

                                ui.add_space(18.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                                    if Btn::primary(&download_lbl)
                                        .icon(Icon::External)
                                        .show(ui, p)
                                        .clicked()
                                    {
                                        download_clicked = true;
                                    }
                                    if Btn::secondary("Release notes").show(ui, p).clicked() {
                                        notes_clicked = true;
                                    }
                                    if checking {
                                        ui.spinner();
                                    } else if Btn::ghost("Re-check")
                                        .icon(Icon::Refresh)
                                        .show(ui, p)
                                        .clicked()
                                    {
                                        recheck_clicked = true;
                                    }
                                    if Btn::danger_soft("Exit").show(ui, p).clicked() {
                                        exit_clicked = true;
                                    }
                                });
                            });
                        });
                });
            });

        if download_clicked {
            self.open_url(&info.download_url);
        } else if notes_clicked {
            self.open_url(&info.release_notes_url);
        } else if recheck_clicked {
            self.start_update_check(true);
        } else if exit_clicked {
            self.request_app_exit(ctx);
        }
    }

    pub(super) fn render_export_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        if self.export_modal.is_none() {
            return;
        }
        let busy = self.pending_export.is_some();
        let mut cancel_clicked = false;
        let mut submit_clicked = false;
        let mut change_dest_clicked = false;

        let spec = ModalSpec::new(
            "export_modal",
            "Export encrypted backup",
            Icon::Export,
            480.0,
        )
        .subtitle("Creates a portable .mpkbackup file")
        .closable(!busy);
        let export_modal = &mut self.export_modal;
        let (closed, _) = show_modal(ctx, p, &spec, |ui| {
            let Some(modal) = export_modal else {
                return;
            };
            alert(
                ui,
                p,
                Tone::Accent,
                "The backup stays encrypted. It can only be restored inside MyPassKey \
                 with your master password.",
            );
            ui.add_space(12.0);

            form_label(ui, "Save to", p);
            let fname = modal
                .dest_path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("export.mpkbackup")
                .to_owned();
            let full = modal.dest_path.display().to_string();
            if file_chip(ui, p, &fname, &full, "Change", !busy) {
                change_dest_clicked = true;
            }
            ui.add_space(12.0);

            form_label(ui, "Master password", p);
            let w = ui.available_width();
            let resp = password_input(
                ui,
                p,
                PasswordInput {
                    text: &mut modal.admin_password,
                    reveal: &mut modal.show_password,
                    hint: "Confirm with your master password",
                    id: Id::new("export_admin_pw"),
                    width: w,
                    enabled: !busy,
                    leading_icon: Some(Icon::Lock),
                },
            );
            if modal.needs_focus && !busy {
                resp.request_focus();
                modal.needs_focus = false;
            }
            if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                submit_clicked = true;
            }

            if let Some(err) = &modal.error {
                ui.add_space(8.0);
                alert(ui, p, Tone::Danger, err);
            }

            if busy {
                ui.add_space(14.0);
                busy_row(ui, p, "Encrypting backup…");
            } else {
                modal_footer(ui, |ui| {
                    if Btn::primary("Export backup")
                        .icon(Icon::Export)
                        .show(ui, p)
                        .clicked()
                    {
                        submit_clicked = true;
                    }
                    if Btn::secondary("Cancel").show(ui, p).clicked() {
                        cancel_clicked = true;
                    }
                });
            }
        });

        if change_dest_clicked && !busy {
            let mut dlg = rfd::FileDialog::new()
                .set_title("Choose Destination for Encrypted Export")
                .add_filter("MyPassKey Encrypted Backup", &["mpkbackup"]);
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

        if (closed || cancel_clicked) && !busy {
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
        let mut cancel_clicked = false;
        let mut submit_clicked = false;
        let mut browse_clicked = false;

        let spec = ModalSpec::new("import_modal", "Import or restore", Icon::Import, 500.0)
            .subtitle("Decrypts an encrypted .mpkbackup or .mpk file")
            .closable(!busy);
        let import_modal = &mut self.import_modal;
        let (closed, _) = show_modal(ctx, p, &spec, |ui| {
            let Some(modal) = import_modal else {
                return;
            };

            form_label(ui, "Backup file", p);
            let fname = modal
                .src_path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("backup.mpkbackup")
                .to_owned();
            let full = modal.src_path.display().to_string();
            if file_chip(ui, p, &fname, &full, "Browse", !busy) {
                browse_clicked = true;
            }
            ui.add_space(12.0);

            form_label(ui, "Restore mode", p);
            let w = ui.available_width();
            ui.add_enabled_ui(!busy, |ui| {
                segmented(
                    ui,
                    p,
                    &mut modal.mode,
                    &[
                        (ImportMode::Merge, "Merge into vault"),
                        (ImportMode::Replace, "Replace vault"),
                    ],
                    w,
                );
            });
            ui.add_space(6.0);
            match modal.mode {
                ImportMode::Merge => {
                    ui.label(
                        RichText::new(
                            "Adds new items and categories. Exact duplicates are skipped.",
                        )
                        .size(12.0)
                        .color(p.text_muted),
                    );
                }
                ImportMode::Replace => alert(
                    ui,
                    p,
                    Tone::Danger,
                    "Replace overwrites every current item and category with the backup's contents.",
                ),
            }
            ui.add_space(12.0);

            form_label(ui, "Backup's master password", p);
            let resp = password_input(
                ui,
                p,
                PasswordInput {
                    text: &mut modal.admin_password,
                    reveal: &mut modal.show_password,
                    hint: "Required to decrypt this file",
                    id: Id::new("import_admin_pw"),
                    width: w,
                    enabled: !busy,
                    leading_icon: Some(Icon::Lock),
                },
            );
            if modal.needs_focus && !busy {
                resp.request_focus();
                modal.needs_focus = false;
            }
            if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                submit_clicked = true;
            }

            if let Some(err) = &modal.error {
                ui.add_space(8.0);
                alert(ui, p, Tone::Danger, err);
            }

            if busy {
                ui.add_space(14.0);
                busy_row(ui, p, "Verifying password and decrypting…");
            } else {
                let replace = modal.mode == ImportMode::Replace;
                modal_footer(ui, |ui| {
                    let btn = if replace {
                        Btn::danger("Decrypt & replace")
                    } else {
                        Btn::primary("Decrypt & merge")
                    };
                    if btn.icon(Icon::Import).show(ui, p).clicked() {
                        submit_clicked = true;
                    }
                    if Btn::secondary("Cancel").show(ui, p).clicked() {
                        cancel_clicked = true;
                    }
                });
            }
        });

        if browse_clicked && !busy {
            let mut dlg = rfd::FileDialog::new()
                .set_title("Select Encrypted Backup or Vault to Import")
                .add_filter("MyPassKey Backups & Vaults", &["mpkbackup", "mpk"])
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

        if (closed || cancel_clicked) && !busy {
            self.close_import_modal();
        } else if submit_clicked && !busy {
            self.submit_import();
        }
    }

    pub(super) fn render_delete_confirm_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(pending) = self.pending_delete.clone() else {
            return;
        };

        let (window_title, icon, headline, detail, confirm_label) = match &pending {
            PendingDeleteConfirm::MoveRecordToTrash { title, .. } => (
                "Move to Recycle Bin",
                Icon::Trash,
                format!("Move \"{title}\" to the Recycle Bin?"),
                "You can restore it from the Recycle Bin for the next 30 days.".to_owned(),
                "Move to Recycle Bin",
            ),
            PendingDeleteConfirm::MoveRecordsToTrash { ids } => (
                "Move items to Recycle Bin",
                Icon::Trash,
                format!("Move {} selected items to the Recycle Bin?", ids.len()),
                "You can restore them from the Recycle Bin for the next 30 days.".to_owned(),
                "Move to Recycle Bin",
            ),
            PendingDeleteConfirm::DeleteRecordForever { title, .. } => (
                "Delete permanently",
                Icon::Alert,
                format!("Permanently delete \"{title}\"?"),
                "This item will be erased and cannot be recovered.".to_owned(),
                "Delete forever",
            ),
            PendingDeleteConfirm::DeleteRecordsForever { ids } => (
                "Delete items permanently",
                Icon::Alert,
                format!("Permanently delete {} selected items?", ids.len()),
                "These items will be erased and cannot be recovered.".to_owned(),
                "Delete forever",
            ),
            PendingDeleteConfirm::DeleteCategory {
                name,
                affected_records,
                fallback_category,
            } => {
                let detail = match *affected_records {
                    0 => "This custom category has no items.".to_owned(),
                    1 => format!("1 item in it will move to \"{fallback_category}\"."),
                    n => format!("{n} items in it will move to \"{fallback_category}\"."),
                };
                (
                    "Delete category",
                    Icon::Folder,
                    format!("Delete the category \"{name}\"?"),
                    detail,
                    "Delete category",
                )
            }
        };

        let mut cancel_clicked = false;
        let mut confirm_clicked = false;
        let spec = ModalSpec::new("delete_confirm_modal", window_title, icon, 440.0)
            .tone(Tone::Danger)
            .order(egui::Order::Tooltip);
        let (closed, _) = show_modal(ctx, p, &spec, |ui| {
            ui.add(
                egui::Label::new(
                    RichText::new(&headline)
                        .font(FontId::new(14.5, semibold_family()))
                        .color(p.text_primary),
                )
                .wrap(),
            );
            ui.add(
                egui::Label::new(RichText::new(&detail).size(13.0).color(p.text_secondary)).wrap(),
            );
            modal_footer(ui, |ui| {
                if Btn::danger(confirm_label).show(ui, p).clicked() {
                    confirm_clicked = true;
                }
                if Btn::secondary("Cancel").show(ui, p).clicked() {
                    cancel_clicked = true;
                }
            });
        });

        if closed || cancel_clicked {
            self.pending_delete = None;
            return;
        }

        if confirm_clicked {
            self.pending_delete = None;
            match pending {
                PendingDeleteConfirm::MoveRecordToTrash { id, .. } => {
                    let moved = self
                        .session
                        .as_mut()
                        .is_some_and(|s| s.data.move_to_trash(&id));
                    if moved {
                        if self.viewing_entry_id.as_deref() == Some(id.as_str()) {
                            self.viewing_entry_id = None;
                            self.reveal_preview_password = false;
                        }
                        if self.selected_entry_id.as_deref() == Some(id.as_str()) {
                            self.selected_entry_id = None;
                        }
                        if self.persist_session() {
                            self.show_toast("Moved to Recycle Bin (kept 30 days)", ToastKind::Info);
                        }
                    }
                }
                PendingDeleteConfirm::MoveRecordsToTrash { ids } => {
                    let count = self
                        .session
                        .as_mut()
                        .map_or(0, |s| s.data.move_entries_to_trash(&ids));
                    self.clear_bulk_selection();
                    if let Some(view_id) = &self.viewing_entry_id {
                        if ids.iter().any(|id| id == view_id) {
                            self.viewing_entry_id = None;
                            self.reveal_preview_password = false;
                        }
                    }
                    if let Some(sel_id) = &self.selected_entry_id {
                        if ids.iter().any(|id| id == sel_id) {
                            self.selected_entry_id = None;
                        }
                    }
                    if count > 0 && self.persist_session() {
                        self.show_toast(
                            format!("Moved {count} items to Recycle Bin (kept 30 days)"),
                            ToastKind::Info,
                        );
                    }
                }
                PendingDeleteConfirm::DeleteRecordForever { id, .. } => {
                    let deleted = self
                        .session
                        .as_mut()
                        .is_some_and(|s| s.data.permanently_delete(&id));
                    if self.viewing_entry_id.as_deref() == Some(id.as_str()) {
                        self.viewing_entry_id = None;
                        self.reveal_preview_password = false;
                    }
                    if self.selected_entry_id.as_deref() == Some(id.as_str()) {
                        self.selected_entry_id = None;
                    }
                    if deleted && self.persist_session() {
                        self.show_toast("Item permanently deleted", ToastKind::Info);
                    }
                }
                PendingDeleteConfirm::DeleteRecordsForever { ids } => {
                    let count = self
                        .session
                        .as_mut()
                        .map_or(0, |s| s.data.permanently_delete_entries(&ids));
                    self.clear_bulk_selection();
                    if let Some(view_id) = &self.viewing_entry_id {
                        if ids.iter().any(|id| id == view_id) {
                            self.viewing_entry_id = None;
                            self.reveal_preview_password = false;
                        }
                    }
                    if let Some(sel_id) = &self.selected_entry_id {
                        if ids.iter().any(|id| id == sel_id) {
                            self.selected_entry_id = None;
                        }
                    }
                    if count > 0 && self.persist_session() {
                        self.show_toast(
                            format!("Permanently deleted {count} items"),
                            ToastKind::Info,
                        );
                    }
                }
                PendingDeleteConfirm::DeleteCategory { name, .. } => {
                    if let Some(session) = &mut self.session {
                        match session.data.remove_category(&name) {
                            Ok(()) => {
                                if self.filter == CategoryFilter::Category(name.clone()) {
                                    self.filter = CategoryFilter::All;
                                }
                                if self.persist_session() {
                                    self.show_toast(format!("Removed '{name}'"), ToastKind::Info);
                                }
                            }
                            Err(err) => self.show_toast(err.to_string(), ToastKind::Error),
                        }
                    }
                }
            }
        }
    }
}

fn section_title(ui: &mut Ui, p: &Palette, icon: Icon, title: &str) {
    ui.horizontal(|ui| {
        let (ir, _) = ui.allocate_exact_size(Vec2::splat(13.0), Sense::hover());
        paint_icon(ui.painter(), ir, icon, p.text_muted);
        eyebrow(ui, title, p);
    });
    ui.add_space(6.0);
}

/// File name + full-path tooltip + action button. Returns `true` when the button is clicked.
fn file_chip(
    ui: &mut Ui,
    p: &Palette,
    name: &str,
    full: &str,
    action: &str,
    enabled: bool,
) -> bool {
    let mut clicked = false;
    Frame::new()
        .fill(p.bg_elevated)
        .stroke(Stroke::new(1.0_f32, p.border_subtle))
        .corner_radius(CornerRadius::same(RADIUS_MD))
        .inner_margin(Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (tile, _) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::hover());
                paint_icon_tile(
                    ui.painter(),
                    tile,
                    Icon::Folder,
                    p.accent_text,
                    p.accent_soft,
                );
                ui.add_space(2.0);
                let w = (ui.available_width() - 90.0).max(60.0);
                ui.add_sized(
                    [w, 22.0],
                    egui::Label::new(
                        RichText::new(name)
                            .font(FontId::new(13.0, semibold_family()))
                            .color(p.text_primary),
                    )
                    .truncate(),
                )
                .on_hover_text(full);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if Btn::secondary(action)
                        .small()
                        .enabled(enabled)
                        .show(ui, p)
                        .clicked()
                    {
                        clicked = true;
                    }
                });
            });
        });
    clicked
}

fn busy_row(ui: &mut Ui, p: &Palette, text: &str) {
    Frame::new()
        .fill(p.accent_soft)
        .corner_radius(CornerRadius::same(RADIUS_MD))
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(
                    RichText::new(text)
                        .font(FontId::new(13.0, semibold_family()))
                        .color(p.accent_text),
                );
            });
        });
}

fn render_editor_password_block(
    ui: &mut Ui,
    p: &Palette,
    form: &mut EntryForm,
    generator_opts: &mut GeneratorOptions,
    field_w: f32,
    label: &str,
) {
    form_label(ui, label, p);
    ui.horizontal(|ui| {
        let gap = 8.0;
        let regen_w = 42.0;
        ui.spacing_mut().item_spacing.x = gap;
        let pw_w = (field_w - regen_w - gap).max(140.0);
        password_input(
            ui,
            p,
            PasswordInput {
                text: &mut form.password,
                reveal: &mut form.show_password,
                hint: "Enter or generate a secret",
                id: Id::new("editor_password_input"),
                width: pw_w,
                enabled: true,
                leading_icon: Some(Icon::Key),
            },
        );
        if Btn::secondary("")
            .icon(Icon::Refresh)
            .height(40.0)
            .width(regen_w)
            .tooltip("Regenerate strong secret")
            .show(ui, p)
            .clicked()
        {
            form.password = generate_password(generator_opts);
            form.show_password = true;
        }
    });
    ui.add_space(4.0);
    render_segmented_strength(ui, &form.password, p);
    let toggle_lbl = if form.show_inline_generator {
        "Hide generator options"
    } else {
        "Generator options"
    };
    if Btn::ghost(toggle_lbl)
        .icon(Icon::Sliders)
        .small()
        .show(ui, p)
        .clicked()
    {
        form.show_inline_generator = !form.show_inline_generator;
    }
    if form.show_inline_generator {
        Frame::new()
            .fill(p.bg_elevated)
            .stroke(Stroke::new(1.0_f32, p.border_subtle))
            .corner_radius(CornerRadius::same(RADIUS_LG))
            .inner_margin(Margin::same(14))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if render_generator_controls(ui, generator_opts, p) {
                    form.password = generate_password(generator_opts);
                    form.show_password = true;
                }
            });
    }
}
