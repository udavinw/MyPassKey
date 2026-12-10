//! Design tokens (Midnight + Indigo), native typography, and egui style wiring.

use std::sync::Arc;

use egui::{
    Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Shadow, Stroke,
    Style, TextStyle, Visuals,
};
use mypasskey::model::ThemeMode;
use mypasskey::password_gen::StrengthLevel;

/// Corner radius scale shared by every component.
pub const RADIUS_SM: u8 = 6;
pub const RADIUS_MD: u8 = 9;
pub const RADIUS_LG: u8 = 12;
pub const RADIUS_XL: u8 = 16;

/// Semantic color system. Surfaces step up in lightness from canvas → elevated.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub is_dark: bool,
    pub bg_canvas: Color32,
    pub bg_sidebar: Color32,
    pub bg_surface: Color32,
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
    pub accent_hover: Color32,
    pub accent_text: Color32,
    pub accent_soft: Color32,
    pub on_accent: Color32,
    pub success: Color32,
    pub success_soft: Color32,
    pub warning: Color32,
    pub warning_soft: Color32,
    pub danger: Color32,
    pub danger_soft: Color32,
    pub star_gold: Color32,
    pub pwd_digit: Color32,
    pub pwd_symbol: Color32,
    pub scrim: Color32,
    pub shadow: Color32,
}

impl Palette {
    pub fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => Self {
                is_dark: true,
                bg_canvas: Color32::from_rgb(9, 11, 18),
                bg_sidebar: Color32::from_rgb(12, 15, 24),
                bg_surface: Color32::from_rgb(15, 18, 29),
                bg_elevated: Color32::from_rgb(21, 25, 39),
                bg_hover: Color32::from_rgb(28, 33, 51),
                bg_selected: Color32::from_rgba_unmultiplied(99, 102, 241, 40),
                bg_input: Color32::from_rgb(11, 13, 22),
                border_subtle: Color32::from_rgb(30, 35, 54),
                border_strong: Color32::from_rgb(47, 54, 80),
                text_primary: Color32::from_rgb(236, 238, 247),
                text_secondary: Color32::from_rgb(170, 176, 199),
                text_muted: Color32::from_rgb(110, 118, 146),
                accent: Color32::from_rgb(99, 102, 241),
                accent_hover: Color32::from_rgb(121, 124, 247),
                accent_text: Color32::from_rgb(165, 170, 255),
                accent_soft: Color32::from_rgba_unmultiplied(99, 102, 241, 34),
                on_accent: Color32::WHITE,
                success: Color32::from_rgb(52, 211, 153),
                success_soft: Color32::from_rgba_unmultiplied(16, 185, 129, 30),
                warning: Color32::from_rgb(251, 191, 36),
                warning_soft: Color32::from_rgba_unmultiplied(245, 158, 11, 28),
                danger: Color32::from_rgb(251, 113, 133),
                danger_soft: Color32::from_rgba_unmultiplied(244, 63, 94, 30),
                star_gold: Color32::from_rgb(251, 191, 36),
                pwd_digit: Color32::from_rgb(125, 211, 252),
                pwd_symbol: Color32::from_rgb(244, 114, 182),
                scrim: Color32::from_black_alpha(150),
                shadow: Color32::from_black_alpha(140),
            },
            ThemeMode::Light => Self {
                is_dark: false,
                bg_canvas: Color32::from_rgb(244, 245, 250),
                bg_sidebar: Color32::from_rgb(237, 239, 247),
                bg_surface: Color32::from_rgb(255, 255, 255),
                bg_elevated: Color32::from_rgb(248, 249, 253),
                bg_hover: Color32::from_rgb(235, 237, 247),
                bg_selected: Color32::from_rgb(233, 234, 254),
                bg_input: Color32::from_rgb(255, 255, 255),
                border_subtle: Color32::from_rgb(225, 228, 239),
                border_strong: Color32::from_rgb(200, 205, 222),
                text_primary: Color32::from_rgb(16, 19, 38),
                text_secondary: Color32::from_rgb(66, 73, 98),
                text_muted: Color32::from_rgb(108, 115, 140),
                accent: Color32::from_rgb(79, 70, 229),
                accent_hover: Color32::from_rgb(67, 56, 202),
                accent_text: Color32::from_rgb(79, 70, 229),
                accent_soft: Color32::from_rgb(238, 239, 255),
                on_accent: Color32::WHITE,
                success: Color32::from_rgb(5, 150, 105),
                success_soft: Color32::from_rgb(214, 247, 231),
                warning: Color32::from_rgb(196, 110, 4),
                warning_soft: Color32::from_rgb(254, 243, 199),
                danger: Color32::from_rgb(225, 29, 72),
                danger_soft: Color32::from_rgb(255, 228, 232),
                star_gold: Color32::from_rgb(217, 140, 6),
                pwd_digit: Color32::from_rgb(37, 99, 235),
                pwd_symbol: Color32::from_rgb(219, 39, 119),
                scrim: Color32::from_rgba_unmultiplied(15, 18, 38, 96),
                shadow: Color32::from_rgba_unmultiplied(20, 24, 60, 40),
            },
        }
    }

    pub fn strength_color(&self, level: StrengthLevel) -> Color32 {
        match level {
            StrengthLevel::Empty => self.border_strong,
            StrengthLevel::VeryWeak => self.danger,
            StrengthLevel::Weak => Color32::from_rgb(249, 115, 22),
            StrengthLevel::Fair => self.warning,
            StrengthLevel::Strong | StrengthLevel::VeryStrong => self.success,
        }
    }

    /// Large, soft drop shadow for floating surfaces (modals, dropdowns).
    pub fn float_shadow(&self) -> Shadow {
        Shadow {
            offset: [0, 18],
            blur: 48,
            spread: 0,
            color: self.shadow,
        }
    }

    /// Subtle shadow for in-page cards.
    pub fn card_shadow(&self) -> Shadow {
        Shadow {
            offset: [0, 2],
            blur: 10,
            spread: 0,
            color: if self.is_dark {
                Color32::from_black_alpha(60)
            } else {
                Color32::from_rgba_unmultiplied(20, 24, 60, 14)
            },
        }
    }
}

pub fn semibold_family() -> FontFamily {
    FontFamily::Name("semibold".into())
}

pub fn bold_family() -> FontFamily {
    FontFamily::Name("bold".into())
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
    let bold_candidates = [
        r"C:\Windows\Fonts\segoeuib.ttf",
        r"C:\Windows\Fonts\seguisb.ttf",
        "/System/Library/Fonts/SFNS.ttf",
        "/usr/share/fonts/truetype/inter/Inter-Bold.ttf",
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

    let default_prop = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();

    for (key, family, candidates) in [
        ("sys_semibold", semibold_family(), &semibold_candidates[..]),
        ("sys_bold", bold_family(), &bold_candidates[..]),
    ] {
        let mut list = Vec::new();
        if let Some(bytes) = load_first_existing(candidates) {
            fonts
                .font_data
                .insert(key.to_owned(), Arc::new(FontData::from_owned(bytes)));
            list.push(key.to_owned());
        }
        list.extend(default_prop.iter().cloned());
        fonts.families.insert(family, list);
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
    paths.iter().find_map(|path| std::fs::read(path).ok())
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

    let mut visuals = if p.is_dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };

    visuals.panel_fill = p.bg_canvas;
    visuals.window_fill = p.bg_surface;
    visuals.extreme_bg_color = p.bg_input;
    visuals.faint_bg_color = p.bg_elevated;
    visuals.code_bg_color = p.bg_elevated;
    visuals.override_text_color = Some(p.text_primary);
    visuals.selection.bg_fill = if p.is_dark {
        Color32::from_rgba_unmultiplied(99, 102, 241, 90)
    } else {
        Color32::from_rgb(199, 202, 255)
    };
    // Focus ring for text inputs.
    visuals.selection.stroke = Stroke::new(1.5_f32, p.accent);
    visuals.text_cursor.stroke = Stroke::new(2.0_f32, p.accent_text);
    visuals.hyperlink_color = p.accent_text;
    visuals.warn_fg_color = p.warning;
    visuals.error_fg_color = p.danger;
    visuals.striped = false;

    visuals.window_corner_radius = CornerRadius::same(RADIUS_XL);
    visuals.menu_corner_radius = CornerRadius::same(RADIUS_MD);
    visuals.window_stroke = Stroke::new(1.0_f32, p.border_strong);
    visuals.window_shadow = p.float_shadow();
    visuals.popup_shadow = Shadow {
        offset: [0, 10],
        blur: 28,
        spread: 0,
        color: p.shadow,
    };

    let cr = CornerRadius::same(RADIUS_MD);
    let w = &mut visuals.widgets;

    w.noninteractive.bg_fill = p.bg_surface;
    w.noninteractive.weak_bg_fill = p.bg_surface;
    w.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border_subtle);
    w.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    w.noninteractive.corner_radius = cr;

    w.inactive.bg_fill = p.bg_elevated;
    w.inactive.weak_bg_fill = p.bg_elevated;
    w.inactive.bg_stroke = Stroke::new(1.0_f32, p.border_strong);
    w.inactive.fg_stroke = Stroke::new(1.0_f32, p.text_secondary);
    w.inactive.corner_radius = cr;

    w.hovered.bg_fill = p.bg_hover;
    w.hovered.weak_bg_fill = p.bg_hover;
    w.hovered.bg_stroke = Stroke::new(1.0_f32, p.accent);
    w.hovered.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    w.hovered.corner_radius = cr;
    w.hovered.expansion = 0.0;

    w.active.bg_fill = p.accent_soft;
    w.active.weak_bg_fill = p.accent_soft;
    w.active.bg_stroke = Stroke::new(1.5_f32, p.accent);
    w.active.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    w.active.corner_radius = cr;
    w.active.expansion = 0.0;

    w.open.bg_fill = p.bg_hover;
    w.open.weak_bg_fill = p.bg_hover;
    w.open.bg_stroke = Stroke::new(1.0_f32, p.accent);
    w.open.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    w.open.corner_radius = cr;

    style.visuals = visuals;
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 7.0);
    style.spacing.interact_size.y = 30.0;
    style.spacing.window_margin = Margin::same(0);
    style.spacing.menu_margin = Margin::same(6);
    style.spacing.combo_height = 260.0;
    style.spacing.slider_rail_height = 5.0;
    style.spacing.scroll.bar_width = 6.0;
    style.spacing.scroll.floating = true;
    style.interaction.tooltip_delay = 0.35;

    ctx.set_style(style);
    p
}
