//! Reusable stateless UI primitives for RustVault.

use egui::{
    text::LayoutJob, Align, Color32, CornerRadius, FontFamily, FontId, Layout, RichText, Sense,
    Stroke, TextFormat, Ui, Vec2,
};
use rust_vault::password_gen::{evaluate_strength, GeneratorOptions, StrengthLevel};

use crate::icons::{paint_icon, Icon};
use crate::theme::{semibold_family, Palette};

/// Paints single-line ellipsized text cleanly inside a table cell without overflowing.
pub fn paint_cell_text(
    ui: &Ui,
    cell_rect: egui::Rect,
    pad_left: f32,
    pad_right: f32,
    text: &str,
    font: FontId,
    color: Color32,
) {
    if text.is_empty() {
        return;
    }
    let max_w = (cell_rect.width() - pad_left - pad_right).max(8.0);
    let mut job = LayoutJob::single_section(
        text.to_owned(),
        TextFormat {
            font_id: font,
            color,
            ..Default::default()
        },
    );
    job.wrap = egui::text::TextWrapping {
        max_width: max_w,
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    let galley = ui.fonts(|f| f.layout_job(job));
    let y = cell_rect.center().y - galley.size().y * 0.5;
    let clip = ui.painter().with_clip_rect(cell_rect);
    clip.galley(egui::pos2(cell_rect.left() + pad_left, y), galley, color);
}

pub fn draw_cell_divider(painter: &egui::Painter, rect: egui::Rect, p: &Palette) {
    painter.line_segment(
        [
            egui::pos2(rect.right(), rect.top()),
            egui::pos2(rect.right(), rect.bottom()),
        ],
        Stroke::new(1.0_f32, mul_alpha(p.border_subtle, 0.55)),
    );
}

pub fn mul_alpha(color: Color32, factor: f32) -> Color32 {
    let f = factor.clamp(0.0, 1.0);
    Color32::from_rgba_unmultiplied(
        color.r(),
        color.g(),
        color.b(),
        ((color.a() as f32) * f).round() as u8,
    )
}

pub fn form_label(ui: &mut Ui, text: &str, p: &Palette) {
    ui.label(
        RichText::new(text)
            .font(FontId::new(12.0, semibold_family()))
            .color(p.text_secondary),
    );
    ui.add_space(3.0);
}

pub fn section_heading(ui: &mut Ui, text: &str, p: &Palette) {
    ui.label(
        RichText::new(text)
            .font(FontId::new(13.5, semibold_family()))
            .color(p.text_primary),
    );
    ui.add_space(6.0);
}

pub fn subtle_divider(ui: &mut Ui, p: &Palette) {
    ui.add_space(12.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::ZERO, p.border_subtle);
    ui.add_space(12.0);
}

pub fn sidebar_nav_row(
    ui: &mut Ui,
    label: &str,
    count: usize,
    selected: bool,
    icon: Icon,
    icon_tint: Color32,
    p: &Palette,
) -> bool {
    let row_w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(row_w, 32.0), Sense::click());

    let fill = if selected {
        p.bg_selected
    } else if resp.hovered() {
        p.bg_hover
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, CornerRadius::same(7), fill);

    let text_col = if selected { p.accent } else { p.text_secondary };
    let inner = rect.shrink2(Vec2::new(9.0, 4.0));
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::left_to_right(Align::Center)),
    );
    child.horizontal(|ui| {
        let (ir, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
        paint_icon(ui.painter(), ir, icon, icon_tint);
        ui.add_space(2.0);
        ui.label(
            RichText::new(label)
                .font(FontId::new(
                    13.0,
                    if selected {
                        semibold_family()
                    } else {
                        FontFamily::Proportional
                    },
                ))
                .color(text_col),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(count.to_string())
                    .size(11.5)
                    .color(if selected { p.accent } else { p.text_muted }),
            );
        });
    });

    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

pub fn sidebar_action_row(
    ui: &mut Ui,
    label: &str,
    trailing: Option<&str>,
    icon: Icon,
    tint: Color32,
    hover_bg: Color32,
    p: &Palette,
) -> bool {
    let row_w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(row_w, 30.0), Sense::click());

    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(7), hover_bg);
    }

    let inner = rect.shrink2(Vec2::new(9.0, 4.0));
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::left_to_right(Align::Center)),
    );
    child.horizontal(|ui| {
        let (ir, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
        paint_icon(ui.painter(), ir, icon, tint);
        ui.add_space(2.0);
        ui.label(RichText::new(label).size(12.5).color(tint));
        if let Some(right_text) = trailing {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(right_text)
                        .size(11.0)
                        .monospace()
                        .color(p.text_muted),
                );
            });
        }
    });

    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

pub fn render_segmented_strength(ui: &mut Ui, password: &str, p: &Palette) {
    let info = evaluate_strength(password);
    let active_segments = match info.level {
        StrengthLevel::Empty => 0,
        StrengthLevel::VeryWeak | StrengthLevel::Weak => 1,
        StrengthLevel::Fair => 2,
        StrengthLevel::Strong => 3,
        StrengthLevel::VeryStrong => 4,
    };
    let color = p.strength_color(info.level);

    ui.horizontal(|ui| {
        let gap = 4.0;
        let seg_total = (ui.available_width() - 88.0).clamp(80.0, 210.0);
        let seg_w = (seg_total - gap * 3.0) / 4.0;

        for i in 0..4 {
            let (rect, _) = ui.allocate_exact_size(Vec2::new(seg_w, 4.5), Sense::hover());
            let fill = if i < active_segments {
                color
            } else {
                p.border_subtle
            };
            ui.painter().rect_filled(rect, CornerRadius::same(2), fill);
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let lbl = if password.is_empty() { "" } else { info.label };
            let resp = ui.label(
                RichText::new(lbl)
                    .font(FontId::new(11.5, semibold_family()))
                    .color(color),
            );
            if !password.is_empty() {
                resp.on_hover_text(format!(
                    "Estimated ~{:.0} bits of entropy",
                    info.entropy_bits
                ));
            }
        });
    });
}

pub fn colorized_password_job(password: &str, p: &Palette) -> LayoutJob {
    let mut job = LayoutJob::default();
    let font = FontId::new(13.5, FontFamily::Monospace);

    for ch in password.chars() {
        let color = if ch.is_ascii_digit() {
            p.pwd_digit
        } else if ch.is_ascii_alphabetic() {
            p.text_primary
        } else {
            p.pwd_symbol
        };
        let mut buf = [0u8; 4];
        job.append(
            ch.encode_utf8(&mut buf),
            0.0,
            TextFormat {
                font_id: font.clone(),
                color,
                ..Default::default()
            },
        );
    }
    job
}

pub fn render_generator_controls(ui: &mut Ui, opts: &mut GeneratorOptions) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!("Length: {}", opts.length))
                .font(FontId::new(13.0, semibold_family())),
        );
        if ui
            .add(egui::Slider::new(&mut opts.length, 8..=64))
            .changed()
        {
            changed = true;
        }
    });
    ui.add_space(4.0);

    ui.columns(2, |cols| {
        if cols[0].checkbox(&mut opts.lowercase, "a–z").changed() {
            changed = true;
        }
        if cols[0].checkbox(&mut opts.uppercase, "A–Z").changed() {
            changed = true;
        }
        if cols[1].checkbox(&mut opts.digits, "0–9").changed() {
            changed = true;
        }
        if cols[1].checkbox(&mut opts.symbols, "!@#$").changed() {
            changed = true;
        }
    });

    if ui
        .checkbox(
            &mut opts.exclude_ambiguous,
            "Exclude ambiguous (0, O, 1, l, I)",
        )
        .changed()
    {
        changed = true;
    }

    if !opts.lowercase && !opts.uppercase && !opts.digits && !opts.symbols {
        opts.lowercase = true;
        changed = true;
    }

    changed
}
