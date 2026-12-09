//! Embedded brand logo loading and minimalist 2px-stroke vector UI icons.

use std::f32::consts::PI;

use egui::{
    pos2, vec2, Color32, ColorImage, CornerRadius, IconData, Pos2, Rect, Response, Sense, Stroke,
    StrokeKind, TextureHandle, TextureOptions, Ui, Vec2,
};

use crate::theme::Palette;

pub const APP_LOGO_PNG: &[u8] = include_bytes!("../assets/logo_256.png");

/// Decodes the embedded PNG into `egui::IconData` for the native window titlebar and taskbar.
pub fn load_window_icon() -> Option<IconData> {
    let img = image::load_from_memory(APP_LOGO_PNG).ok()?.to_rgba8();
    let (width, height) = img.dimensions();
    Some(IconData {
        rgba: img.into_raw(),
        width,
        height,
    })
}

/// Uploads the embedded app logo to GPU memory once for crisp HiDPI rendering across the UI.
pub fn load_logo_texture(ctx: &egui::Context) -> Option<TextureHandle> {
    let img = image::load_from_memory(APP_LOGO_PNG).ok()?.to_rgba8();
    let (width, height) = img.dimensions();
    let color_image = ColorImage::from_rgba_unmultiplied([width as usize, height as usize], &img);
    Some(ctx.load_texture("rustvault_app_logo", color_image, TextureOptions::LINEAR))
}

/// Renders the embedded app logo cleanly inside a UI layout.
pub fn draw_app_logo(ui: &mut Ui, logo: Option<&TextureHandle>, size: f32, p: &Palette) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    paint_app_logo(ui.painter(), rect, logo, 1.0, p);
}

/// Paints the embedded app logo into an exact rect with configurable opacity (used by the splash cross-fade).
pub fn paint_app_logo(
    painter: &egui::Painter,
    rect: Rect,
    logo: Option<&TextureHandle>,
    alpha: f32,
    p: &Palette,
) {
    let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
    if let Some(tex) = logo {
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        painter.image(tex.id(), rect, uv, Color32::from_white_alpha(a));
    } else {
        let cr = (rect.width() * 0.26).round() as u8;
        let bg = Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), a);
        let fg =
            Color32::from_rgba_unmultiplied(p.on_accent.r(), p.on_accent.g(), p.on_accent.b(), a);
        painter.rect_filled(rect, CornerRadius::same(cr), bg);
        let icon_rect = Rect::from_center_size(rect.center(), rect.size() * 0.52);
        paint_icon(painter, icon_rect, Icon::Lock, fg);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Lock,
    Search,
    Plus,
    Sun,
    Moon,
    Key,
    Sliders,
    Eye,
    EyeOff,
    Trash,
    Star,
    StarFilled,
    Menu,
    Close,
    Refresh,
    Grid,
    Folder,
    Import,
    Export,
}

/// Clean icon-only ghost button with smooth hover surface and tooltip.
pub fn icon_button(
    ui: &mut Ui,
    icon: Icon,
    tooltip: &str,
    size: f32,
    tint: Color32,
    hover_bg: Color32,
) -> Response {
    let btn_size = Vec2::splat(size);
    let (rect, response) = ui.allocate_exact_size(btn_size, Sense::click());

    if ui.is_rect_visible(rect) {
        if response.hovered() || response.has_focus() {
            ui.painter()
                .rect_filled(rect, CornerRadius::same(7), hover_bg);
        }
        let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(size * 0.56));
        paint_icon(ui.painter(), icon_rect, icon, tint);
    }

    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip)
}

pub fn paint_icon(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let w = rect.width();
    let h = rect.height();
    let c = rect.center();
    let sw = (w * 0.11).clamp(1.35, 2.2);
    let stroke = Stroke::new(sw, color);

    let pt = |nx: f32, ny: f32| -> Pos2 { pos2(rect.left() + nx * w, rect.top() + ny * h) };

    match icon {
        Icon::Lock => {
            let body = Rect::from_min_max(pt(0.18, 0.44), pt(0.82, 0.90));
            painter.rect_stroke(
                body,
                CornerRadius::same((w * 0.14) as u8),
                stroke,
                StrokeKind::Middle,
            );
            // Shackle arch
            let mut pts = Vec::with_capacity(11);
            let arch_cx = rect.left() + 0.50 * w;
            let arch_cy = rect.top() + 0.30 * h;
            let rx = 0.18 * w;
            let ry = 0.18 * h;
            pts.push(pt(0.32, 0.44));
            for i in 0..=8 {
                let angle = PI + (i as f32 / 8.0) * PI;
                pts.push(pos2(arch_cx + angle.cos() * rx, arch_cy + angle.sin() * ry));
            }
            pts.push(pt(0.68, 0.44));
            painter.add(egui::Shape::line(pts, stroke));
            painter.circle_filled(pt(0.50, 0.67), (w * 0.075).max(1.3), color);
        }
        Icon::Search => {
            painter.circle_stroke(pt(0.43, 0.43), w * 0.27, stroke);
            painter.line_segment([pt(0.63, 0.63), pt(0.86, 0.86)], stroke);
        }
        Icon::Plus => {
            painter.line_segment([pt(0.50, 0.18), pt(0.50, 0.82)], stroke);
            painter.line_segment([pt(0.18, 0.50), pt(0.82, 0.50)], stroke);
        }
        Icon::Close => {
            painter.line_segment([pt(0.22, 0.22), pt(0.78, 0.78)], stroke);
            painter.line_segment([pt(0.78, 0.22), pt(0.22, 0.78)], stroke);
        }
        Icon::Sun => {
            painter.circle_stroke(c, w * 0.20, stroke);
            for i in 0..8 {
                let a = (i as f32) * (PI / 4.0);
                let p1 = c + vec2(a.cos(), a.sin()) * (w * 0.31);
                let p2 = c + vec2(a.cos(), a.sin()) * (w * 0.43);
                painter.line_segment([p1, p2], stroke);
            }
        }
        Icon::Moon => {
            // Smooth outer arc from top-right through left & bottom to bottom-right,
            // closed cleanly with a quadratic Bezier inner crescent curve.
            let r = w * 0.36;
            let a_start = -0.38 * PI;
            let a_end = -1.86 * PI; // equivalent to +0.14 * PI
            let mut pts = Vec::with_capacity(24);
            for i in 0..=14 {
                let t = i as f32 / 14.0;
                let a = a_start + t * (a_end - a_start);
                pts.push(c + vec2(a.cos(), a.sin()) * r);
            }
            if let (Some(&p_start), Some(&p_end)) = (pts.first(), pts.last()) {
                let p_ctrl = c + vec2(-w * 0.10, h * 0.10);
                for i in 1..10 {
                    let t = i as f32 / 10.0;
                    let omt = 1.0 - t;
                    let x = omt * omt * p_end.x + 2.0 * omt * t * p_ctrl.x + t * t * p_start.x;
                    let y = omt * omt * p_end.y + 2.0 * omt * t * p_ctrl.y + t * t * p_start.y;
                    pts.push(pos2(x, y));
                }
            }
            painter.add(egui::Shape::closed_line(pts, stroke));
        }
        Icon::Key => {
            painter.circle_stroke(pt(0.32, 0.50), w * 0.19, stroke);
            painter.line_segment([pt(0.51, 0.50), pt(0.88, 0.50)], stroke);
            painter.line_segment([pt(0.73, 0.50), pt(0.73, 0.68)], stroke);
            painter.line_segment([pt(0.86, 0.50), pt(0.86, 0.64)], stroke);
        }
        Icon::Sliders => {
            painter.line_segment([pt(0.14, 0.28), pt(0.86, 0.28)], stroke);
            painter.circle_filled(pt(0.36, 0.28), w * 0.10, color);
            painter.line_segment([pt(0.14, 0.52), pt(0.86, 0.52)], stroke);
            painter.circle_filled(pt(0.66, 0.52), w * 0.10, color);
            painter.line_segment([pt(0.14, 0.76), pt(0.86, 0.76)], stroke);
            painter.circle_filled(pt(0.42, 0.76), w * 0.10, color);
        }
        Icon::Eye | Icon::EyeOff => {
            let mut top = Vec::with_capacity(9);
            let mut bot = Vec::with_capacity(9);
            for i in 0..=8 {
                let t = i as f32 / 8.0;
                let x = 0.10 + t * 0.80;
                let curve = (t * PI).sin() * 0.24;
                top.push(pt(x, 0.50 - curve));
                bot.push(pt(x, 0.50 + curve));
            }
            painter.add(egui::Shape::line(top, stroke));
            painter.add(egui::Shape::line(bot, stroke));
            painter.circle_stroke(c, w * 0.13, stroke);
            if icon == Icon::EyeOff {
                painter.line_segment([pt(0.18, 0.82), pt(0.82, 0.18)], stroke);
            }
        }
        Icon::Trash => {
            painter.line_segment([pt(0.16, 0.26), pt(0.84, 0.26)], stroke);
            painter.add(egui::Shape::line(
                vec![
                    pt(0.36, 0.26),
                    pt(0.36, 0.15),
                    pt(0.64, 0.15),
                    pt(0.64, 0.26),
                ],
                stroke,
            ));
            painter.add(egui::Shape::line(
                vec![
                    pt(0.24, 0.26),
                    pt(0.29, 0.84),
                    pt(0.71, 0.84),
                    pt(0.76, 0.26),
                ],
                stroke,
            ));
            painter.line_segment([pt(0.43, 0.42), pt(0.43, 0.70)], stroke);
            painter.line_segment([pt(0.57, 0.42), pt(0.57, 0.70)], stroke);
        }
        Icon::Star | Icon::StarFilled => {
            let mut pts = Vec::with_capacity(10);
            let outer = w * 0.42;
            let inner = w * 0.19;
            for i in 0..10 {
                let a = -PI / 2.0 + (i as f32) * (PI / 5.0);
                let r = if i % 2 == 0 { outer } else { inner };
                pts.push(c + vec2(a.cos(), a.sin()) * r);
            }
            if icon == Icon::StarFilled {
                // Triangulate from center so the concave star fills cleanly
                for i in 0..10 {
                    let next = (i + 1) % 10;
                    painter.add(egui::Shape::convex_polygon(
                        vec![c, pts[i], pts[next]],
                        color,
                        Stroke::NONE,
                    ));
                }
            } else {
                painter.add(egui::Shape::closed_line(pts, stroke));
            }
        }
        Icon::Menu => {
            painter.line_segment([pt(0.16, 0.28), pt(0.84, 0.28)], stroke);
            painter.line_segment([pt(0.16, 0.50), pt(0.84, 0.50)], stroke);
            painter.line_segment([pt(0.16, 0.72), pt(0.84, 0.72)], stroke);
        }
        Icon::Refresh => {
            let mut pts = Vec::with_capacity(14);
            let r = w * 0.34;
            for i in 0..=12 {
                let a = -0.25 * PI + (i as f32 / 12.0) * (1.55 * PI);
                pts.push(c + vec2(a.cos(), a.sin()) * r);
            }
            painter.add(egui::Shape::line(pts, stroke));
            painter.add(egui::Shape::line(
                vec![pt(0.62, 0.26), pt(0.82, 0.26), pt(0.82, 0.08)],
                stroke,
            ));
        }
        Icon::Grid => {
            let cr = CornerRadius::same((w * 0.08) as u8);
            painter.rect_stroke(
                Rect::from_min_max(pt(0.16, 0.16), pt(0.44, 0.44)),
                cr,
                stroke,
                StrokeKind::Middle,
            );
            painter.rect_stroke(
                Rect::from_min_max(pt(0.56, 0.16), pt(0.84, 0.44)),
                cr,
                stroke,
                StrokeKind::Middle,
            );
            painter.rect_stroke(
                Rect::from_min_max(pt(0.16, 0.56), pt(0.44, 0.84)),
                cr,
                stroke,
                StrokeKind::Middle,
            );
            painter.rect_stroke(
                Rect::from_min_max(pt(0.56, 0.56), pt(0.84, 0.84)),
                cr,
                stroke,
                StrokeKind::Middle,
            );
        }
        Icon::Folder => {
            painter.add(egui::Shape::closed_line(
                vec![
                    pt(0.14, 0.24),
                    pt(0.42, 0.24),
                    pt(0.50, 0.34),
                    pt(0.86, 0.34),
                    pt(0.86, 0.80),
                    pt(0.14, 0.80),
                ],
                stroke,
            ));
        }
        Icon::Import => {
            // Downward arrow into open tray
            painter.line_segment([pt(0.50, 0.14), pt(0.50, 0.62)], stroke);
            painter.add(egui::Shape::line(
                vec![pt(0.32, 0.44), pt(0.50, 0.62), pt(0.68, 0.44)],
                stroke,
            ));
            painter.add(egui::Shape::line(
                vec![
                    pt(0.18, 0.64),
                    pt(0.18, 0.84),
                    pt(0.82, 0.84),
                    pt(0.82, 0.64),
                ],
                stroke,
            ));
        }
        Icon::Export => {
            // Upward arrow out of open tray
            painter.line_segment([pt(0.50, 0.60), pt(0.50, 0.14)], stroke);
            painter.add(egui::Shape::line(
                vec![pt(0.32, 0.32), pt(0.50, 0.14), pt(0.68, 0.32)],
                stroke,
            ));
            painter.add(egui::Shape::line(
                vec![
                    pt(0.18, 0.64),
                    pt(0.18, 0.84),
                    pt(0.82, 0.84),
                    pt(0.82, 0.64),
                ],
                stroke,
            ));
        }
    }
}
