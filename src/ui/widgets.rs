//! Reusable stateless UI primitives: buttons, inputs, avatars, pills, alerts, cards,
//! the modal shell, segmented controls, and password-strength visuals.

use egui::{
    text::LayoutJob, Align, Align2, Color32, CornerRadius, FontFamily, FontId, Frame, Id, Layout,
    Margin, Painter, Rect, Response, RichText, ScrollArea, Sense, Shape, Stroke, TextEdit,
    TextFormat, Ui, Vec2,
};
use mypasskey::model::ItemKind;
use mypasskey::password_gen::{
    evaluate_strength, passphrase_entropy_bits, GeneratorMode, GeneratorOptions, PassphraseCase,
    PassphraseSeparator, StrengthLevel, MAX_PASSPHRASE_WORDS, MIN_PASSPHRASE_WORDS,
};

use crate::icons::{icon_button, paint_icon, Icon};
use crate::theme::{
    bold_family, semibold_family, Palette, RADIUS_LG, RADIUS_MD, RADIUS_SM, RADIUS_XL,
};

/// Solid danger fill that keeps white text readable in both themes.
const DANGER_SOLID: Color32 = Color32::from_rgb(225, 29, 72);
const DANGER_SOLID_HOVER: Color32 = Color32::from_rgb(244, 63, 94);

// ---------------------------------------------------------------------------
// Color & text helpers
// ---------------------------------------------------------------------------

pub fn mul_alpha(color: Color32, factor: f32) -> Color32 {
    // Color32 is premultiplied, so scaling every channel scales opacity correctly.
    color.gamma_multiply(factor.clamp(0.0, 1.0))
}

pub fn text_width(ui: &Ui, text: &str, font: FontId) -> f32 {
    ui.fonts(|f| {
        f.layout_no_wrap(text.to_owned(), font, Color32::WHITE)
            .size()
            .x
    })
}

/// Paints single-line text, ellipsized to `max_w`, vertically centred on `left_center`.
pub fn paint_text_truncated(
    painter: &Painter,
    left_center: egui::Pos2,
    max_w: f32,
    text: &str,
    font: FontId,
    color: Color32,
) -> Rect {
    if text.is_empty() || max_w <= 4.0 {
        return Rect::from_min_size(left_center, Vec2::ZERO);
    }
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
    let galley = painter.layout_job(job);
    let pos = egui::pos2(left_center.x, left_center.y - galley.size().y * 0.5);
    let rect = Rect::from_min_size(pos, galley.size());
    painter.galley(pos, galley, color);
    rect
}

/// Extracts a bare host (`github.com`) from a user-entered URL.
pub fn domain_of(url: &str) -> Option<String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return None;
    }
    let no_scheme = trimmed.split_once("://").map_or(trimmed, |(_, rest)| rest);
    let host = no_scheme.split(['/', '?', '#']).next().unwrap_or_default();
    let host = host.rsplit_once('@').map_or(host, |(_, h)| h);
    let host = host.split(':').next().unwrap_or_default();
    let host = host.strip_prefix("www.").unwrap_or(host);
    if host.is_empty() {
        None
    } else {
        Some(host.to_lowercase())
    }
}

// ---------------------------------------------------------------------------
// Labels, dividers, layout atoms
// ---------------------------------------------------------------------------

pub fn form_label(ui: &mut Ui, text: &str, p: &Palette) {
    ui.label(
        RichText::new(text)
            .font(FontId::new(12.5, semibold_family()))
            .color(p.text_secondary),
    );
    ui.add_space(2.0);
}

/// Small uppercase section label ("CATEGORIES", "USERNAME").
pub fn eyebrow(ui: &mut Ui, text: &str, p: &Palette) -> Response {
    ui.add(
        egui::Label::new(
            RichText::new(text.to_uppercase())
                .font(FontId::new(10.5, semibold_family()))
                .extra_letter_spacing(0.8)
                .color(p.text_muted),
        )
        .selectable(false),
    )
}

pub fn subtle_divider(ui: &mut Ui, p: &Palette) {
    ui.add_space(12.0);
    hline(ui, p.border_subtle);
    ui.add_space(12.0);
}

pub fn hline(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::ZERO, color);
}

pub fn card(p: &Palette) -> Frame {
    Frame::new()
        .fill(p.bg_surface)
        .stroke(Stroke::new(1.0_f32, p.border_subtle))
        .corner_radius(CornerRadius::same(RADIUS_LG))
        .shadow(p.card_shadow())
        .inner_margin(Margin::symmetric(18, 16))
}

pub const fn item_kind_icon(kind: ItemKind) -> Icon {
    match kind {
        ItemKind::Login => Icon::Key,
        ItemKind::SecureNote => Icon::Note,
        ItemKind::PaymentCard => Icon::CreditCard,
        ItemKind::Wifi => Icon::Wifi,
        ItemKind::ApiKey => Icon::Terminal,
    }
}

pub fn paint_icon_tile(painter: &Painter, rect: Rect, icon: Icon, fg: Color32, bg: Color32) {
    let r = (rect.width() * 0.30).round().clamp(4.0, 14.0) as u8;
    painter.rect_filled(rect, CornerRadius::same(r), bg);
    let icon_rect = Rect::from_center_size(rect.center(), rect.size() * 0.50);
    paint_icon(painter, icon_rect, icon, fg);
}

// ---------------------------------------------------------------------------
// Tones (semantic color pairs)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Accent,
    Success,
    Warning,
    Danger,
    Neutral,
}

impl Tone {
    /// `(foreground, soft background)`
    pub fn colors(self, p: &Palette) -> (Color32, Color32) {
        match self {
            Self::Accent => (p.accent_text, p.accent_soft),
            Self::Success => (p.success, p.success_soft),
            Self::Warning => (p.warning, p.warning_soft),
            Self::Danger => (p.danger, p.danger_soft),
            Self::Neutral => (p.text_secondary, p.bg_hover),
        }
    }
}

// ---------------------------------------------------------------------------
// Buttons
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    Primary,
    Secondary,
    Ghost,
    Danger,
    DangerSoft,
}

/// Painted button with consistent sizing, hover states and an optional leading icon.
pub struct Btn<'a> {
    label: &'a str,
    kind: ButtonKind,
    icon: Option<Icon>,
    min_width: f32,
    height: f32,
    enabled: bool,
    tooltip: Option<&'a str>,
}

impl<'a> Btn<'a> {
    fn new(kind: ButtonKind, label: &'a str) -> Self {
        Self {
            label,
            kind,
            icon: None,
            min_width: 0.0,
            height: 34.0,
            enabled: true,
            tooltip: None,
        }
    }
    pub fn primary(label: &'a str) -> Self {
        Self::new(ButtonKind::Primary, label)
    }
    pub fn secondary(label: &'a str) -> Self {
        Self::new(ButtonKind::Secondary, label)
    }
    pub fn ghost(label: &'a str) -> Self {
        Self::new(ButtonKind::Ghost, label)
    }
    pub fn danger(label: &'a str) -> Self {
        Self::new(ButtonKind::Danger, label)
    }
    pub fn danger_soft(label: &'a str) -> Self {
        Self::new(ButtonKind::DangerSoft, label)
    }
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }
    pub fn width(mut self, w: f32) -> Self {
        self.min_width = w;
        self
    }
    pub fn height(mut self, h: f32) -> Self {
        self.height = h;
        self
    }
    pub fn small(mut self) -> Self {
        self.height = 28.0;
        self
    }
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
    pub fn tooltip(mut self, tip: &'a str) -> Self {
        self.tooltip = Some(tip);
        self
    }

    pub fn show(self, ui: &mut Ui, p: &Palette) -> Response {
        let small = self.height < 31.0;
        let font = FontId::new(if small { 12.5 } else { 13.0 }, semibold_family());
        let icon_sz = if small { 13.0 } else { 14.0 };
        let pad_x = if small { 10.0 } else { 14.0 };
        let gap = 7.0;
        let label_w = text_width(ui, self.label, font.clone());
        let content_w = label_w
            + self.icon.map_or(0.0, |_| {
                icon_sz + if self.label.is_empty() { 0.0 } else { gap }
            });
        let width = (content_w + pad_x * 2.0).max(self.min_width);

        let sense = if self.enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, self.height), sense);

        if ui.is_rect_visible(rect) {
            let hovered = self.enabled && (resp.hovered() || resp.has_focus());
            let pressed = self.enabled && resp.is_pointer_button_down_on();
            let cr = CornerRadius::same(RADIUS_MD);

            let (fill, stroke, fg) = match self.kind {
                ButtonKind::Primary => (
                    if hovered { p.accent_hover } else { p.accent },
                    Stroke::NONE,
                    p.on_accent,
                ),
                ButtonKind::Secondary => (
                    if hovered { p.bg_hover } else { p.bg_elevated },
                    Stroke::new(1.0_f32, p.border_strong),
                    p.text_primary,
                ),
                ButtonKind::Ghost => (
                    if hovered {
                        p.bg_hover
                    } else {
                        Color32::TRANSPARENT
                    },
                    Stroke::NONE,
                    if hovered {
                        p.text_primary
                    } else {
                        p.text_secondary
                    },
                ),
                ButtonKind::Danger => (
                    if hovered {
                        DANGER_SOLID_HOVER
                    } else {
                        DANGER_SOLID
                    },
                    Stroke::NONE,
                    Color32::WHITE,
                ),
                ButtonKind::DangerSoft => (
                    if hovered {
                        mul_alpha(p.danger, 0.22)
                    } else {
                        p.danger_soft
                    },
                    Stroke::new(1.0_f32, mul_alpha(p.danger, 0.45)),
                    p.danger,
                ),
            };

            let alpha = if self.enabled { 1.0 } else { 0.45 };
            let draw_rect = if pressed { rect.shrink(0.5) } else { rect };

            if matches!(self.kind, ButtonKind::Primary | ButtonKind::Danger) && self.enabled {
                let glow = egui::Shadow {
                    offset: [0, 4],
                    blur: 14,
                    spread: 0,
                    color: mul_alpha(fill, if hovered { 0.45 } else { 0.28 }),
                };
                ui.painter().add(glow.as_shape(draw_rect, cr));
            }
            ui.painter().rect(
                draw_rect,
                cr,
                mul_alpha(fill, alpha),
                Stroke::new(stroke.width, mul_alpha(stroke.color, alpha)),
                egui::StrokeKind::Inside,
            );
            if matches!(self.kind, ButtonKind::Primary) && self.enabled {
                // Subtle top highlight for a lifted, glassy finish.
                ui.painter().line_segment(
                    [
                        egui::pos2(draw_rect.left() + 6.0, draw_rect.top() + 0.75),
                        egui::pos2(draw_rect.right() - 6.0, draw_rect.top() + 0.75),
                    ],
                    Stroke::new(1.0_f32, Color32::from_white_alpha(38)),
                );
            }

            let fg = mul_alpha(fg, alpha);
            let mut x = rect.center().x - content_w * 0.5;
            if let Some(icon) = self.icon {
                let ir = Rect::from_center_size(
                    egui::pos2(x + icon_sz * 0.5, rect.center().y),
                    Vec2::splat(icon_sz),
                );
                paint_icon(ui.painter(), ir, icon, fg);
                x += icon_sz + gap;
            }
            if !self.label.is_empty() {
                ui.painter().text(
                    egui::pos2(x, rect.center().y),
                    Align2::LEFT_CENTER,
                    self.label,
                    font,
                    fg,
                );
            }
        }

        let label = self.label.to_owned();
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label));
        let resp = if self.enabled {
            resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        } else {
            resp
        };
        match self.tooltip {
            Some(tip) => resp.on_hover_text(tip),
            None => resp,
        }
    }
}

/// Icon button that swaps to a green check for a moment after copying.
pub fn copy_icon_button(ui: &mut Ui, p: &Palette, copied: bool, tooltip: &str) -> Response {
    if copied {
        icon_button(ui, Icon::Check, "Copied", 28.0, p.success, p.success_soft)
    } else {
        icon_button(ui, Icon::Copy, tooltip, 28.0, p.text_secondary, p.bg_hover)
    }
}

// ---------------------------------------------------------------------------
// Pills, alerts, avatars
// ---------------------------------------------------------------------------

pub fn pill(ui: &mut Ui, text: &str, fg: Color32, bg: Color32) -> Response {
    let font = FontId::new(11.0, semibold_family());
    let w = text_width(ui, text, font.clone()) + 16.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 20.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(10), bg);
    ui.painter()
        .text(rect.center(), Align2::CENTER_CENTER, text, font, fg);
    resp
}

/// Pill with a leading icon, painted at an exact position (right-aligned to `right_center`).
pub fn paint_pill_right(
    painter: &Painter,
    right_center: egui::Pos2,
    text: &str,
    icon: Option<Icon>,
    fg: Color32,
    bg: Color32,
) -> Rect {
    let font = FontId::new(10.5, semibold_family());
    let galley = painter.layout_no_wrap(text.to_owned(), font, fg);
    let icon_w = if icon.is_some() { 14.0 } else { 0.0 };
    let w = galley.size().x + 14.0 + icon_w;
    let rect = Rect::from_min_size(
        egui::pos2(right_center.x - w, right_center.y - 9.5),
        Vec2::new(w, 19.0),
    );
    painter.rect_filled(rect, CornerRadius::same(10), bg);
    let mut x = rect.left() + 7.0;
    if let Some(ic) = icon {
        paint_icon(
            painter,
            Rect::from_center_size(egui::pos2(x + 5.0, rect.center().y), Vec2::splat(10.0)),
            ic,
            fg,
        );
        x += icon_w;
    }
    painter.galley(
        egui::pos2(x, rect.center().y - galley.size().y * 0.5),
        galley,
        fg,
    );
    rect
}

pub fn alert(ui: &mut Ui, p: &Palette, tone: Tone, text: &str) {
    let (fg, bg) = tone.colors(p);
    let icon = match tone {
        Tone::Success => Icon::ShieldCheck,
        Tone::Warning | Tone::Danger => Icon::Alert,
        Tone::Accent | Tone::Neutral => Icon::Info,
    };
    Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, mul_alpha(fg, 0.28)))
        .corner_radius(CornerRadius::same(RADIUS_MD))
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                let (ir, _) = ui.allocate_exact_size(Vec2::splat(15.0), Sense::hover());
                paint_icon(ui.painter(), ir.translate(Vec2::new(0.0, 1.0)), icon, fg);
                ui.add_space(2.0);
                ui.add(
                    egui::Label::new(RichText::new(text).size(12.5).color(if p.is_dark {
                        fg
                    } else {
                        p.text_primary
                    }))
                    .wrap(),
                );
            });
        });
}

/// Deep, saturated tile colors that keep white monograms readable in both themes.
const AVATAR_COLORS: [Color32; 14] = [
    Color32::from_rgb(79, 70, 229),
    Color32::from_rgb(124, 58, 237),
    Color32::from_rgb(37, 99, 235),
    Color32::from_rgb(2, 132, 199),
    Color32::from_rgb(13, 148, 136),
    Color32::from_rgb(5, 150, 105),
    Color32::from_rgb(225, 29, 72),
    Color32::from_rgb(234, 88, 12),
    Color32::from_rgb(192, 38, 211),
    Color32::from_rgb(8, 145, 178),
    Color32::from_rgb(71, 85, 105),
    Color32::from_rgb(180, 83, 9),
    Color32::from_rgb(219, 39, 119),
    Color32::from_rgb(77, 124, 15),
];

fn hash_str(s: &str) -> u32 {
    // FNV-1a — stable across runs so avatars keep their color.
    let mut h: u32 = 0x811c_9dc5;
    for b in s.bytes() {
        h ^= u32::from(b);
        h = h.wrapping_mul(0x0100_0193);
    }
    h
}

/// Rounded monogram tile with a stable color derived from the site/title.
pub fn paint_avatar(painter: &Painter, rect: Rect, title: &str, url: &str) {
    let domain = domain_of(url);
    let seed = domain
        .as_deref()
        .map_or_else(|| title.trim().to_lowercase(), str::to_owned);
    let letter = title
        .chars()
        .find(|c| c.is_alphanumeric())
        .or_else(|| domain.as_deref().and_then(|d| d.chars().next()))
        .map_or_else(|| "•".to_owned(), |c| c.to_uppercase().collect());

    let fill = AVATAR_COLORS[(hash_str(&seed) as usize) % AVATAR_COLORS.len()];
    let r = (rect.width() * 0.28).round() as u8;
    painter.rect_filled(rect, CornerRadius::same(r), fill);
    // Soft top sheen for depth.
    let top = Rect::from_min_max(rect.min, egui::pos2(rect.right(), rect.center().y));
    painter.rect_filled(
        top,
        CornerRadius {
            nw: r,
            ne: r,
            sw: 0,
            se: 0,
        },
        Color32::from_white_alpha(16),
    );
    painter.rect_stroke(
        rect,
        CornerRadius::same(r),
        Stroke::new(1.0_f32, Color32::from_white_alpha(28)),
        egui::StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        letter,
        FontId::new((rect.height() * 0.46).round(), bold_family()),
        Color32::WHITE,
    );
}

pub fn avatar(ui: &mut Ui, size: f32, title: &str, url: &str) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    paint_avatar(ui.painter(), rect, title, url);
}

// ---------------------------------------------------------------------------
// Inputs
// ---------------------------------------------------------------------------

pub fn text_input(ui: &mut Ui, text: &mut String, hint: &str, width: f32) -> Response {
    ui.add_sized(
        [width, 38.0],
        TextEdit::singleline(text)
            .hint_text(hint)
            .desired_width((width - 26.0).max(40.0))
            .vertical_align(Align::Center)
            .margin(Margin::symmetric(12, 9)),
    )
}

/// Password input with an inline reveal toggle drawn inside the field.
pub struct PasswordInput<'a> {
    pub text: &'a mut String,
    pub reveal: &'a mut bool,
    pub hint: &'a str,
    pub id: Id,
    pub width: f32,
    pub enabled: bool,
    pub leading_icon: Option<Icon>,
}

pub fn password_input(ui: &mut Ui, p: &Palette, input: PasswordInput<'_>) -> Response {
    let PasswordInput {
        text,
        reveal,
        hint,
        id,
        width,
        enabled,
        leading_icon,
    } = input;
    let height = 40.0;
    let (outer, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let bg_idx = ui.painter().add(Shape::Noop);

    let lead_w = if leading_icon.is_some() { 30.0 } else { 0.0 };
    let edit_rect = Rect::from_min_max(
        egui::pos2(outer.left() + 12.0 + lead_w, outer.top()),
        egui::pos2(outer.right() - 40.0, outer.bottom()),
    );
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(edit_rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    let resp = child.add_enabled(
        enabled,
        TextEdit::singleline(text)
            .id(id)
            .frame(false)
            .password(!*reveal)
            .hint_text(RichText::new(hint).color(p.text_muted))
            .font(if *reveal {
                FontId::new(14.0, FontFamily::Monospace)
            } else {
                FontId::new(14.0, FontFamily::Proportional)
            })
            .desired_width(edit_rect.width())
            .vertical_align(Align::Center),
    );

    let focused = resp.has_focus();
    let hovered = ui.rect_contains_pointer(outer);
    let border = if focused {
        Stroke::new(1.5_f32, p.accent)
    } else if hovered && enabled {
        Stroke::new(1.0_f32, mul_alpha(p.accent, 0.7))
    } else {
        Stroke::new(1.0_f32, p.border_strong)
    };
    let mut shapes = Vec::with_capacity(2);
    if focused {
        shapes.push(Shape::rect_filled(
            outer.expand(3.0),
            CornerRadius::same(RADIUS_MD + 3),
            mul_alpha(p.accent, 0.16),
        ));
    }
    shapes.push(Shape::rect_filled(
        outer,
        CornerRadius::same(RADIUS_MD),
        p.bg_input,
    ));
    shapes.push(Shape::rect_stroke(
        outer,
        CornerRadius::same(RADIUS_MD),
        border,
        egui::StrokeKind::Inside,
    ));
    ui.painter().set(bg_idx, Shape::Vec(shapes));

    if let Some(icon) = leading_icon {
        let ir = Rect::from_center_size(
            egui::pos2(outer.left() + 22.0, outer.center().y),
            Vec2::splat(15.0),
        );
        paint_icon(
            ui.painter(),
            ir,
            icon,
            if focused { p.accent_text } else { p.text_muted },
        );
    }

    let eye_rect = Rect::from_center_size(
        egui::pos2(outer.right() - 21.0, outer.center().y),
        Vec2::splat(30.0),
    );
    let mut eye_ui = ui.new_child(egui::UiBuilder::new().max_rect(eye_rect));
    let (eye_icon, eye_tip) = if *reveal {
        (Icon::EyeOff, "Hide password")
    } else {
        (Icon::Eye, "Show password")
    };
    if icon_button(
        &mut eye_ui,
        eye_icon,
        eye_tip,
        30.0,
        p.text_muted,
        p.bg_hover,
    )
    .clicked()
    {
        *reveal = !*reveal;
    }

    resp
}

/// Pill-shaped segmented control. Returns `true` when the selection changed.
pub fn segmented<T: PartialEq + Copy>(
    ui: &mut Ui,
    p: &Palette,
    current: &mut T,
    options: &[(T, &str)],
    width: f32,
) -> bool {
    let h = 32.0;
    let (outer, _) = ui.allocate_exact_size(Vec2::new(width, h), Sense::hover());
    ui.painter().rect(
        outer,
        CornerRadius::same(RADIUS_MD),
        p.bg_input,
        Stroke::new(1.0_f32, p.border_subtle),
        egui::StrokeKind::Inside,
    );
    let n = options.len().max(1) as f32;
    let seg_w = (outer.width() - 6.0) / n;
    let mut changed = false;
    for (i, (value, label)) in options.iter().enumerate() {
        let r = Rect::from_min_size(
            egui::pos2(outer.left() + 3.0 + seg_w * i as f32, outer.top() + 3.0),
            Vec2::new(seg_w, h - 6.0),
        );
        let resp = ui
            .interact(r, ui.id().with(("seg", i)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let selected = *current == *value;
        if selected {
            ui.painter()
                .rect_filled(r, CornerRadius::same(RADIUS_SM + 1), p.accent);
        } else if resp.hovered() {
            ui.painter()
                .rect_filled(r, CornerRadius::same(RADIUS_SM + 1), p.bg_hover);
        }
        ui.painter().text(
            r.center(),
            Align2::CENTER_CENTER,
            *label,
            FontId::new(12.5, semibold_family()),
            if selected {
                p.on_accent
            } else {
                p.text_secondary
            },
        );
        if resp.clicked() && !selected {
            *current = *value;
            changed = true;
        }
    }
    changed
}

/// Toggle chip (used for generator character classes).
fn toggle_chip(ui: &mut Ui, p: &Palette, on: &mut bool, label: &str, width: f32) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 34.0), Sense::click());
    let hovered = resp.hovered();
    let (fill, stroke, fg) = if *on {
        (p.accent_soft, Stroke::new(1.0_f32, p.accent), p.accent_text)
    } else {
        (
            if hovered { p.bg_hover } else { p.bg_input },
            Stroke::new(1.0_f32, p.border_strong),
            p.text_secondary,
        )
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(RADIUS_MD),
        fill,
        stroke,
        egui::StrokeKind::Inside,
    );
    let check = Rect::from_center_size(
        egui::pos2(rect.left() + 17.0, rect.center().y),
        Vec2::splat(12.0),
    );
    if *on {
        paint_icon(ui.painter(), check, Icon::Check, p.accent_text);
    } else {
        ui.painter().rect_stroke(
            check.shrink(1.0),
            CornerRadius::same(3),
            Stroke::new(1.2_f32, p.border_strong),
            egui::StrokeKind::Middle,
        );
    }
    ui.painter().text(
        egui::pos2(rect.left() + 31.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::new(13.0, FontFamily::Monospace),
        fg,
    );
    let clicked = resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked();
    if clicked {
        *on = !*on;
    }
    clicked
}

// ---------------------------------------------------------------------------
// Sidebar rows
// ---------------------------------------------------------------------------

pub struct NavRow<'a> {
    pub label: &'a str,
    pub count: Option<usize>,
    pub selected: bool,
    pub icon: Icon,
    pub icon_tint: Color32,
    /// Reserve space on the right (e.g. for a hover delete button).
    pub trailing_reserve: f32,
    pub count_tone: Option<Tone>,
}

pub fn sidebar_nav_row(ui: &mut Ui, p: &Palette, row: &NavRow<'_>) -> Response {
    let row_w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(row_w, 32.0), Sense::click());
    let hovered = resp.hovered();

    if row.selected {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(RADIUS_MD), p.bg_selected);
        ui.painter().rect_filled(
            Rect::from_min_size(
                egui::pos2(rect.left(), rect.top() + 8.0),
                Vec2::new(3.0, rect.height() - 16.0),
            ),
            CornerRadius::same(2),
            p.accent,
        );
    } else if hovered {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(RADIUS_MD), p.bg_hover);
    }

    let icon_r = Rect::from_center_size(
        egui::pos2(rect.left() + 20.0, rect.center().y),
        Vec2::splat(15.0),
    );
    paint_icon(ui.painter(), icon_r, row.icon, row.icon_tint);

    let text_col = if row.selected || hovered {
        p.text_primary
    } else {
        p.text_secondary
    };
    let font = FontId::new(
        13.0,
        if row.selected {
            semibold_family()
        } else {
            FontFamily::Proportional
        },
    );

    let mut right_edge = rect.right() - 10.0 - row.trailing_reserve;
    if let Some(count) = row.count {
        let txt = count.to_string();
        match row.count_tone {
            Some(tone) if count > 0 => {
                let (fg, bg) = tone.colors(p);
                let r = paint_pill_right(
                    ui.painter(),
                    egui::pos2(right_edge + 2.0, rect.center().y),
                    &txt,
                    None,
                    fg,
                    bg,
                );
                right_edge = r.left() - 6.0;
            }
            _ => {
                let g = ui.painter().layout_no_wrap(
                    txt,
                    FontId::new(11.5, FontFamily::Proportional),
                    if row.selected {
                        p.accent_text
                    } else {
                        p.text_muted
                    },
                );
                let w = g.size().x;
                ui.painter().galley(
                    egui::pos2(right_edge - w, rect.center().y - g.size().y * 0.5),
                    g,
                    p.text_muted,
                );
                right_edge -= w + 8.0;
            }
        }
    }

    let text_left = rect.left() + 36.0;
    paint_text_truncated(
        ui.painter(),
        egui::pos2(text_left, rect.center().y),
        right_edge - text_left,
        row.label,
        font,
        text_col,
    );

    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

// ---------------------------------------------------------------------------
// Password visuals
// ---------------------------------------------------------------------------

pub fn render_segmented_strength(ui: &mut Ui, password: &str, p: &Palette) {
    let info = evaluate_strength(password);
    let active_segments = match info.level {
        StrengthLevel::Empty => 0,
        StrengthLevel::VeryWeak => 1,
        StrengthLevel::Weak => 2,
        StrengthLevel::Fair => 3,
        StrengthLevel::Strong => 4,
        StrengthLevel::VeryStrong => 5,
    };
    let color = p.strength_color(info.level);

    ui.horizontal(|ui| {
        let gap = 4.0;
        let label_w = 120.0;
        let seg_total = (ui.available_width() - label_w).clamp(90.0, 260.0);
        let seg_w = (seg_total - gap * 4.0) / 5.0;
        ui.spacing_mut().item_spacing.x = gap;

        for i in 0..5 {
            let (rect, _) = ui.allocate_exact_size(Vec2::new(seg_w, 5.0), Sense::hover());
            let fill = if i < active_segments {
                color
            } else {
                p.border_subtle
            };
            ui.painter().rect_filled(rect, CornerRadius::same(3), fill);
        }

        if !password.is_empty() {
            ui.add_space(6.0);
            let hover_tip = info.warnings.first().map_or_else(
                || {
                    "Pattern-aware strength estimate (dictionary, keyboard, sequences, dates)"
                        .to_owned()
                },
                |w| format!("Warning: {w}"),
            );
            ui.label(
                RichText::new(info.label)
                    .font(FontId::new(12.0, semibold_family()))
                    .color(color),
            )
            .on_hover_text(hover_tip);
            ui.label(
                RichText::new(format!("{:.0} bits", info.entropy_bits))
                    .size(11.5)
                    .color(p.text_muted),
            );
        }
    });
    if let Some(first_warn) = info.warnings.first() {
        if matches!(
            info.level,
            StrengthLevel::VeryWeak | StrengthLevel::Weak | StrengthLevel::Fair
        ) {
            ui.label(RichText::new(*first_warn).size(11.5).color(color));
        }
    }
}

pub fn colorized_password_job(password: &str, p: &Palette, size: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    let font = FontId::new(size, FontFamily::Monospace);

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
                extra_letter_spacing: 0.6,
                ..Default::default()
            },
        );
    }
    job
}

pub fn render_generator_controls(ui: &mut Ui, opts: &mut GeneratorOptions, p: &Palette) -> bool {
    let mut changed = false;
    let avail_w = ui.available_width();

    // ---- Mode toggle: Random vs. Diceware Passphrase -----------------------
    ui.push_id("gen_mode_seg", |ui| {
        changed |= segmented(
            ui,
            p,
            &mut opts.mode,
            &[
                (GeneratorMode::Random, "Random password"),
                (GeneratorMode::Passphrase, "Passphrase (Diceware)"),
            ],
            avail_w,
        );
    });
    ui.add_space(12.0);

    match opts.mode {
        GeneratorMode::Random => {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Length")
                        .font(FontId::new(13.0, semibold_family()))
                        .color(p.text_secondary),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    pill(ui, &opts.length.to_string(), p.accent_text, p.accent_soft);
                });
            });
            ui.add_space(2.0);
            ui.spacing_mut().slider_width = ui.available_width() - 8.0;
            if ui
                .add(egui::Slider::new(&mut opts.length, 8..=64).show_value(false))
                .changed()
            {
                changed = true;
            }
            ui.add_space(10.0);

            let gap = 8.0;
            let chip_w = ((ui.available_width() - gap) / 2.0).floor();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                changed |= toggle_chip(ui, p, &mut opts.lowercase, "a – z", chip_w);
                changed |= toggle_chip(ui, p, &mut opts.uppercase, "A – Z", chip_w);
            });
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                changed |= toggle_chip(ui, p, &mut opts.digits, "0 – 9", chip_w);
                changed |= toggle_chip(ui, p, &mut opts.symbols, "! @ # $", chip_w);
            });
            ui.add_space(10.0);

            if ui
                .checkbox(
                    &mut opts.exclude_ambiguous,
                    RichText::new("Avoid look-alike characters (0 O 1 l I)")
                        .size(12.5)
                        .color(p.text_secondary),
                )
                .changed()
            {
                changed = true;
            }

            if !opts.lowercase && !opts.uppercase && !opts.digits && !opts.symbols {
                opts.lowercase = true;
                changed = true;
            }
        }
        GeneratorMode::Passphrase => {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Words")
                        .font(FontId::new(13.0, semibold_family()))
                        .color(p.text_secondary),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let bits = passphrase_entropy_bits(opts);
                    pill(
                        ui,
                        &format!("~{bits:.0} bits"),
                        p.text_secondary,
                        p.bg_hover,
                    )
                    .on_hover_text("True Diceware cryptographic entropy from the 2,200+ word list");
                    pill(
                        ui,
                        &format!("{} words", opts.word_count),
                        p.accent_text,
                        p.accent_soft,
                    );
                });
            });
            ui.add_space(2.0);
            ui.spacing_mut().slider_width = ui.available_width() - 8.0;
            if ui
                .add(
                    egui::Slider::new(
                        &mut opts.word_count,
                        MIN_PASSPHRASE_WORDS..=MAX_PASSPHRASE_WORDS,
                    )
                    .show_value(false),
                )
                .changed()
            {
                changed = true;
            }
            ui.add_space(10.0);

            form_label(ui, "Separator", p);
            let sep_w = ui.available_width();
            ui.push_id("gen_sep_seg", |ui| {
                changed |= segmented(
                    ui,
                    p,
                    &mut opts.separator,
                    &[
                        (
                            PassphraseSeparator::Hyphen,
                            PassphraseSeparator::Hyphen.short_label(),
                        ),
                        (
                            PassphraseSeparator::Space,
                            PassphraseSeparator::Space.short_label(),
                        ),
                        (
                            PassphraseSeparator::Period,
                            PassphraseSeparator::Period.short_label(),
                        ),
                        (
                            PassphraseSeparator::Underscore,
                            PassphraseSeparator::Underscore.short_label(),
                        ),
                        (
                            PassphraseSeparator::None,
                            PassphraseSeparator::None.short_label(),
                        ),
                    ],
                    sep_w,
                );
            });
            ui.add_space(10.0);

            form_label(ui, "Capitalization", p);
            let case_w = ui.available_width();
            ui.push_id("gen_case_seg", |ui| {
                changed |= segmented(
                    ui,
                    p,
                    &mut opts.capitalization,
                    &[
                        (PassphraseCase::Lowercase, PassphraseCase::Lowercase.label()),
                        (PassphraseCase::TitleCase, PassphraseCase::TitleCase.label()),
                        (PassphraseCase::Uppercase, PassphraseCase::Uppercase.label()),
                    ],
                    case_w,
                );
            });
            ui.add_space(10.0);

            if ui
                .checkbox(
                    &mut opts.include_number,
                    RichText::new("Include numeric suffix (e.g. 42)")
                        .size(12.5)
                        .color(p.text_secondary),
                )
                .changed()
            {
                changed = true;
            }
        }
    }

    changed
}

// ---------------------------------------------------------------------------
// Modal shell
// ---------------------------------------------------------------------------

pub struct ModalSpec<'a> {
    pub id: &'a str,
    pub title: &'a str,
    pub subtitle: Option<&'a str>,
    pub icon: Icon,
    pub tone: Tone,
    pub width: f32,
    pub order: egui::Order,
    pub closable: bool,
}

impl<'a> ModalSpec<'a> {
    pub fn new(id: &'a str, title: &'a str, icon: Icon, width: f32) -> Self {
        Self {
            id,
            title,
            subtitle: None,
            icon,
            tone: Tone::Accent,
            width,
            order: egui::Order::Foreground,
            closable: true,
        }
    }
    pub fn subtitle(mut self, s: &'a str) -> Self {
        self.subtitle = Some(s);
        self
    }
    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }
    pub fn order(mut self, order: egui::Order) -> Self {
        self.order = order;
        self
    }
    pub fn closable(mut self, closable: bool) -> Self {
        self.closable = closable;
        self
    }
}

/// Shows a centred modal with a branded header. Returns `(close_clicked, body_result)`.
pub fn show_modal<R>(
    ctx: &egui::Context,
    p: &Palette,
    spec: &ModalSpec<'_>,
    body: impl FnOnce(&mut Ui) -> R,
) -> (bool, Option<R>) {
    let screen = ctx.screen_rect();
    let width = spec.width.min(screen.width() - 32.0).max(280.0);
    let max_body_h = (screen.height() - 150.0).max(180.0);
    let mut close_clicked = false;

    let inner = egui::Window::new(spec.title)
        .id(Id::new(spec.id))
        .title_bar(false)
        .order(spec.order)
        .collapsible(false)
        .auto_sized()
        .movable(false)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .frame(
            Frame::new()
                .fill(p.bg_surface)
                .stroke(Stroke::new(1.0_f32, p.border_strong))
                .corner_radius(CornerRadius::same(RADIUS_XL))
                .shadow(p.float_shadow()),
        )
        .show(ctx, |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 0.0;

            Frame::new()
                .inner_margin(Margin {
                    left: 22,
                    right: 14,
                    top: 18,
                    bottom: 16,
                })
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (fg, bg) = spec.tone.colors(p);
                        let (tile, _) = ui.allocate_exact_size(Vec2::splat(38.0), Sense::hover());
                        paint_icon_tile(ui.painter(), tile, spec.icon, fg, bg);
                        ui.add_space(4.0);
                        let text_w = (ui.available_width() - 44.0).max(80.0);
                        ui.allocate_ui_with_layout(
                            Vec2::new(text_w, 38.0),
                            Layout::top_down(Align::LEFT),
                            |ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                if spec.subtitle.is_none() {
                                    ui.add_space(9.0);
                                }
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(spec.title)
                                            .font(FontId::new(16.0, semibold_family()))
                                            .color(p.text_primary),
                                    )
                                    .truncate(),
                                );
                                if let Some(sub) = spec.subtitle {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(sub).size(12.0).color(p.text_muted),
                                        )
                                        .truncate(),
                                    );
                                }
                            },
                        );
                        if spec.closable {
                            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                                if icon_button(
                                    ui,
                                    Icon::Close,
                                    "Close (Esc)",
                                    30.0,
                                    p.text_muted,
                                    p.bg_hover,
                                )
                                .clicked()
                                {
                                    close_clicked = true;
                                }
                            });
                        }
                    });
                });

            hline(ui, p.border_subtle);

            Frame::new()
                .inner_margin(Margin {
                    left: 22,
                    right: 22,
                    top: 18,
                    bottom: 20,
                })
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    ScrollArea::vertical()
                        .id_salt((spec.id, "body"))
                        .min_scrolled_height(max_body_h)
                        .max_height(max_body_h)
                        .auto_shrink([false, true])
                        .show(ui, body)
                        .inner
                })
                .inner
        });

    (close_clicked, inner.and_then(|r| r.inner))
}

/// Right-aligned action row at the bottom of a modal body.
pub fn modal_footer(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.add_space(16.0);
    let w = ui.available_width();
    ui.allocate_ui_with_layout(
        Vec2::new(w, 36.0),
        Layout::right_to_left(Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            add(ui);
        },
    );
}

/// A pill-shaped on/off toggle switch suitable for settings rows.
/// Returns `true` when the user toggles the state.
pub fn toggle_switch(ui: &mut Ui, p: &Palette, on: &mut bool, enabled: bool) -> bool {
    let size = Vec2::new(40.0, 22.0);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(size, sense);

    let toggled = enabled && resp.clicked();
    if toggled {
        *on = !*on;
    }

    if ui.is_rect_visible(rect) {
        let hovered = enabled && (resp.hovered() || resp.has_focus());
        let alpha = if enabled { 1.0 } else { 0.45 };
        let track_r = CornerRadius::same(11);
        let (track_fill, track_stroke) = if *on {
            (
                mul_alpha(if hovered { p.accent_hover } else { p.accent }, alpha),
                Stroke::NONE,
            )
        } else {
            (
                mul_alpha(if hovered { p.bg_hover } else { p.bg_input }, alpha),
                Stroke::new(1.0_f32, mul_alpha(p.border_strong, alpha)),
            )
        };
        ui.painter().rect(
            rect,
            track_r,
            track_fill,
            track_stroke,
            egui::StrokeKind::Inside,
        );

        let knob_r = 7.5;
        let knob_x = if *on {
            rect.right() - 11.0
        } else {
            rect.left() + 11.0
        };
        let knob_fill = if *on {
            mul_alpha(p.on_accent, alpha)
        } else {
            mul_alpha(p.text_muted, alpha)
        };
        ui.painter()
            .circle_filled(egui::pos2(knob_x, rect.center().y), knob_r, knob_fill);
    }

    let resp = if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    };
    let _ = resp;
    toggled
}

/// A settings row: title + description on the left, control on the right.
pub fn settings_row(
    ui: &mut Ui,
    p: &Palette,
    title: &str,
    desc: &str,
    control_w: f32,
    control: impl FnOnce(&mut Ui),
) {
    ui.horizontal(|ui| {
        let text_w = (ui.available_width() - control_w - 12.0).max(120.0);
        ui.allocate_ui_with_layout(
            Vec2::new(text_w, 34.0),
            Layout::top_down(Align::LEFT),
            |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(
                    RichText::new(title)
                        .font(FontId::new(13.0, semibold_family()))
                        .color(p.text_primary),
                );
                ui.add(egui::Label::new(RichText::new(desc).size(12.0).color(p.text_muted)).wrap());
            },
        );
        ui.with_layout(Layout::right_to_left(Align::Center), control);
    });
}

/// Paints a vertical two-stop gradient (used by the lock-screen brand panel).
pub fn paint_vertical_gradient(painter: &Painter, rect: Rect, top: Color32, bottom: Color32) {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 3, 2);
    painter.add(Shape::mesh(mesh));
}

/// Smooth radial glow: a triangle-fan mesh fading from `color` at the centre to
/// fully transparent at `radius` (eased through an intermediate ring).
pub fn paint_glow(painter: &Painter, center: egui::Pos2, radius: f32, color: Color32) {
    const SEGMENTS: usize = 72;
    let rings = [(0.0, 1.0), (0.35, 0.55), (0.65, 0.2), (1.0, 0.0)];
    let mut mesh = egui::Mesh::default();
    for (ri, &(r_frac, a_frac)) in rings.iter().enumerate() {
        let c = mul_alpha(color, a_frac);
        if ri == 0 {
            mesh.colored_vertex(center, c);
            continue;
        }
        for i in 0..SEGMENTS {
            let a = i as f32 / SEGMENTS as f32 * std::f32::consts::TAU;
            mesh.colored_vertex(center + Vec2::angled(a) * radius * r_frac, c);
        }
    }
    let seg = SEGMENTS as u32;
    for i in 0..seg {
        let n = (i + 1) % seg;
        mesh.add_triangle(0, 1 + i, 1 + n);
    }
    for ring in 0..2u32 {
        let a0 = 1 + ring * seg;
        let b0 = a0 + seg;
        for i in 0..seg {
            let n = (i + 1) % seg;
            mesh.add_triangle(a0 + i, b0 + i, b0 + n);
            mesh.add_triangle(a0 + i, b0 + n, a0 + n);
        }
    }
    painter.add(Shape::mesh(mesh));
}
