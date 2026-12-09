//! Native typography and neutral Light/Dark theme palettes for the desktop interface.

use std::sync::Arc;

use egui::{
    Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Shadow, Stroke,
    Style, TextStyle, Visuals,
};
use rust_vault::model::ThemeMode;
use rust_vault::password_gen::StrengthLevel;

/// Semantic, neutral-first color system with clear 3-pane surface separation.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub bg_canvas: Color32,
    pub bg_sidebar: Color32,
    pub bg_surface: Color32,
    pub bg_row_alt: Color32,
    pub bg_elevated: Color32,
    pub bg_hover: Color32,
    pub bg_selected: Color32,
    pub bg_input: Color32,
    pub border_subtle: Color32,
    pub border_strong: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub on_accent: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub danger: Color32,
    pub danger_soft: Color32,
    pub star_gold: Color32,
    pub pwd_digit: Color32,
    pub pwd_symbol: Color32,
}

impl Palette {
    pub fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => Self {
                bg_canvas: Color32::from_rgb(17, 17, 19),
                bg_sidebar: Color32::from_rgb(20, 20, 23),
                bg_surface: Color32::from_rgb(24, 24, 28),
                bg_row_alt: Color32::from_rgb(28, 28, 33),
                bg_elevated: Color32::from_rgb(33, 33, 39),
                bg_hover: Color32::from_rgb(38, 38, 45),
                bg_selected: Color32::from_rgba_unmultiplied(47, 129, 247, 34),
                bg_input: Color32::from_rgb(18, 18, 21),
                border_subtle: Color32::from_rgb(41, 41, 48),
                border_strong: Color32::from_rgb(58, 58, 68),
                text_primary: Color32::from_rgb(244, 244, 246),
                text_secondary: Color32::from_rgb(188, 188, 198),
                text_muted: Color32::from_rgb(132, 132, 144),
                accent: Color32::from_rgb(47, 129, 247),
                accent_soft: Color32::from_rgba_unmultiplied(47, 129, 247, 30),
                on_accent: Color32::WHITE,
                success: Color32::from_rgb(48, 209, 88),
                warning: Color32::from_rgb(255, 179, 64),
                danger: Color32::from_rgb(255, 69, 58),
                danger_soft: Color32::from_rgba_unmultiplied(255, 69, 58, 28),
                star_gold: Color32::from_rgb(255, 204, 0),
                pwd_digit: Color32::from_rgb(100, 181, 246),
                pwd_symbol: Color32::from_rgb(244, 143, 177),
            },
            ThemeMode::Light => Self {
                bg_canvas: Color32::from_rgb(237, 240, 245),
                bg_sidebar: Color32::from_rgb(229, 233, 239),
                bg_surface: Color32::from_rgb(247, 248, 250),
                bg_row_alt: Color32::from_rgb(241, 244, 248),
                bg_elevated: Color32::from_rgb(235, 239, 245),
                bg_hover: Color32::from_rgb(222, 228, 238),
                bg_selected: Color32::from_rgb(211, 229, 252),
                bg_input: Color32::from_rgb(252, 253, 255),
                border_subtle: Color32::from_rgb(206, 213, 224),
                border_strong: Color32::from_rgb(168, 178, 194),
                text_primary: Color32::from_rgb(24, 30, 41),
                text_secondary: Color32::from_rgb(58, 67, 82),
                text_muted: Color32::from_rgb(92, 102, 118),
                accent: Color32::from_rgb(29, 100, 216),
                accent_soft: Color32::from_rgb(219, 234, 254),
                on_accent: Color32::WHITE,
                success: Color32::from_rgb(18, 128, 66),
                warning: Color32::from_rgb(176, 102, 0),
                danger: Color32::from_rgb(198, 40, 40),
                danger_soft: Color32::from_rgb(252, 224, 224),
                star_gold: Color32::from_rgb(196, 134, 0),
                pwd_digit: Color32::from_rgb(24, 96, 204),
                pwd_symbol: Color32::from_rgb(180, 38, 96),
            },
        }
    }

    pub fn strength_color(&self, level: StrengthLevel) -> Color32 {
        match level {
            StrengthLevel::Empty => self.border_strong,
            StrengthLevel::VeryWeak => self.danger,
            StrengthLevel::Weak => Color32::from_rgb(249, 115, 22),
            StrengthLevel::Fair => self.warning,
            StrengthLevel::Strong => self.success,
            StrengthLevel::VeryStrong => self.success,
        }
    }
}

pub fn semibold_family() -> FontFamily {
    FontFamily::Name("semibold".into())
}

pub fn configure_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    let regular_candidates = [
        r"C:\Windows\Fonts\segoeui.ttf",
        "/System/Library/Fonts/SFNS.ttf",
        "/usr/share/fonts/truetype/inter/Inter-Regular.ttf",
    ];
    let semibold_candidates = [
        r"C:\Windows\Fonts\seguisb.ttf",
        r"C:\Windows\Fonts\segoeuib.ttf",
        "/System/Library/Fonts/SFNS.ttf",
        "/usr/share/fonts/truetype/inter/Inter-SemiBold.ttf",
    ];
    let mono_candidates = [
        r"C:\Windows\Fonts\CascadiaMono.ttf",
        r"C:\Windows\Fonts\consola.ttf",
        "/System/Library/Fonts/SFNSMono.ttf",
    ];

    if let Some(bytes) = load_first_existing(&regular_candidates) {
        fonts.font_data.insert(
            "sys_regular".to_owned(),
            Arc::new(FontData::from_owned(bytes)),
        );
        if let Some(list) = fonts.families.get_mut(&FontFamily::Proportional) {
            list.insert(0, "sys_regular".to_owned());
        }
    }

    if let Some(bytes) = load_first_existing(&semibold_candidates) {
        fonts.font_data.insert(
            "sys_semibold".to_owned(),
            Arc::new(FontData::from_owned(bytes)),
        );
        let mut family = vec!["sys_semibold".to_owned()];
        if let Some(default_prop) = fonts.families.get(&FontFamily::Proportional) {
            family.extend(default_prop.iter().cloned());
        }
        fonts.families.insert(semibold_family(), family);
    } else if let Some(default_prop) = fonts.families.get(&FontFamily::Proportional).cloned() {
        fonts.families.insert(semibold_family(), default_prop);
    }

    if let Some(bytes) = load_first_existing(&mono_candidates) {
        fonts
            .font_data
            .insert("sys_mono".to_owned(), Arc::new(FontData::from_owned(bytes)));
        if let Some(list) = fonts.families.get_mut(&FontFamily::Monospace) {
            list.insert(0, "sys_mono".to_owned());
        }
    }

    ctx.set_fonts(fonts);
}

fn load_first_existing(paths: &[&str]) -> Option<Vec<u8>> {
    for path in paths {
        if let Ok(bytes) = std::fs::read(path) {
            return Some(bytes);
        }
    }
    None
}

pub fn apply_theme(ctx: &egui::Context, mode: ThemeMode) -> Palette {
    let p = Palette::for_mode(mode);
    let mut style = Style {
        text_styles: [
            (
                TextStyle::Small,
                FontId::new(11.5, FontFamily::Proportional),
            ),
            (TextStyle::Body, FontId::new(13.5, FontFamily::Proportional)),
            (TextStyle::Button, FontId::new(13.0, semibold_family())),
            (TextStyle::Heading, FontId::new(18.0, semibold_family())),
            (
                TextStyle::Monospace,
                FontId::new(13.5, FontFamily::Monospace),
            ),
        ]
        .into(),
        ..Style::default()
    };

    let mut visuals = match mode {
        ThemeMode::Dark => Visuals::dark(),
        ThemeMode::Light => Visuals::light(),
    };

    visuals.panel_fill = p.bg_canvas;
    visuals.window_fill = p.bg_surface;
    visuals.extreme_bg_color = p.bg_input;
    visuals.faint_bg_color = p.bg_elevated;
    visuals.override_text_color = Some(p.text_primary);
    visuals.selection.bg_fill = p.accent_soft;
    visuals.selection.stroke = Stroke::new(1.0_f32, p.accent);
    visuals.text_cursor.stroke = Stroke::new(2.0_f32, p.accent);
    visuals.hyperlink_color = p.accent;
    visuals.warn_fg_color = p.warning;
    visuals.error_fg_color = p.danger;

    let is_light = mode == ThemeMode::Light;
    let control_border = if is_light {
        p.border_strong
    } else {
        p.border_subtle
    };

    visuals.window_corner_radius = CornerRadius::same(12);
    visuals.menu_corner_radius = CornerRadius::same(8);
    visuals.window_stroke = Stroke::new(1.0_f32, control_border);
    visuals.window_shadow = Shadow {
        offset: [0, 10],
        blur: 28,
        spread: 0,
        color: Color32::from_black_alpha(if is_light { 44 } else { 120 }),
    };

    let cr = CornerRadius::same(7);
    visuals.widgets.noninteractive.bg_fill = p.bg_surface;
    visuals.widgets.noninteractive.weak_bg_fill = p.bg_surface;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border_subtle);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.noninteractive.corner_radius = cr;

    visuals.widgets.inactive.bg_fill = p.bg_elevated;
    visuals.widgets.inactive.weak_bg_fill = p.bg_elevated;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, control_border);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.inactive.corner_radius = cr;

    visuals.widgets.hovered.bg_fill = p.bg_hover;
    visuals.widgets.hovered.weak_bg_fill = p.bg_hover;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.border_strong);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.hovered.corner_radius = cr;

    visuals.widgets.active.bg_fill = p.accent_soft;
    visuals.widgets.active.weak_bg_fill = p.accent_soft;
    visuals.widgets.active.bg_stroke = Stroke::new(1.5_f32, p.accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.active.corner_radius = cr;

    visuals.widgets.open.bg_fill = p.bg_hover;
    visuals.widgets.open.weak_bg_fill = p.bg_hover;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, p.accent);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.open.corner_radius = cr;

    style.visuals = visuals;
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(10.0, 6.0);
    style.spacing.window_margin = Margin::same(18);
    style.spacing.scroll.bar_width = 5.0;
    style.spacing.scroll.floating = true;
    style.interaction.tooltip_delay = 0.35;

    ctx.set_style(style);
    p
}
