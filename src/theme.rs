//! Colours, fonts, icons and small hand-painted widgets for Paperlane.

use std::sync::Arc;

use egui::style::ScrollStyle;
use egui::{
    Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Painter, Pos2,
    Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, Visuals,
};

// ---------------------------------------------------------------------------
// Palette
// ---------------------------------------------------------------------------

pub const INK: Color32 = Color32::from_rgb(23, 35, 48);
pub const SIDEBAR: Color32 = Color32::from_rgb(24, 34, 46);
pub const SIDEBAR_CARD: Color32 = Color32::from_rgb(33, 46, 61);
pub const SIDEBAR_BORDER: Color32 = Color32::from_rgb(48, 64, 83);
pub const SIDEBAR_HOVER: Color32 = Color32::from_rgb(34, 48, 64);
pub const SIDEBAR_ACTIVE: Color32 = Color32::from_rgb(43, 59, 78);
pub const SIDEBAR_MUTED: Color32 = Color32::from_rgb(142, 156, 173);
pub const SIDEBAR_TEXT: Color32 = Color32::from_rgb(216, 223, 231);

pub const ACCENT: Color32 = Color32::from_rgb(226, 98, 63);
pub const ACCENT_HOVER: Color32 = Color32::from_rgb(239, 116, 82);
pub const ACCENT_PRESSED: Color32 = Color32::from_rgb(201, 82, 49);
pub const ACCENT_SOFT: Color32 = Color32::from_rgb(250, 231, 223);
pub const ACCENT_DARK: Color32 = Color32::from_rgb(180, 70, 42);

pub const TOOLBAR: Color32 = Color32::from_rgb(251, 249, 244);
pub const TOOLBAR_HOVER: Color32 = Color32::from_rgb(240, 235, 226);
pub const TOOLBAR_PRESSED: Color32 = Color32::from_rgb(231, 224, 212);
pub const TOOLBAR_LINE: Color32 = Color32::from_rgb(223, 216, 203);
pub const CANVAS: Color32 = Color32::from_rgb(232, 227, 218);
pub const CANVAS_DOT: Color32 = Color32::from_rgb(214, 207, 195);
pub const STATUS_BG: Color32 = Color32::from_rgb(244, 240, 232);
pub const FIELD_BG: Color32 = Color32::from_rgb(255, 255, 255);
pub const FIELD_BORDER: Color32 = Color32::from_rgb(213, 205, 191);

pub const TEXT: Color32 = Color32::from_rgb(28, 38, 50);
pub const MUTED: Color32 = Color32::from_rgb(112, 121, 132);
pub const FAINT: Color32 = Color32::from_rgb(158, 164, 170);
pub const WHITE: Color32 = Color32::WHITE;

// ---------------------------------------------------------------------------
// Typography
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weight {
    Regular,
    Medium,
    SemiBold,
    DisplaySemiBold,
    DisplayBold,
}

impl Weight {
    fn family(self) -> &'static str {
        match self {
            Weight::Regular => "Inter",
            Weight::Medium => "Inter Medium",
            Weight::SemiBold => "Inter SemiBold",
            Weight::DisplaySemiBold => "Display SemiBold",
            Weight::DisplayBold => "Display Bold",
        }
    }
}

pub fn font(weight: Weight, size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(weight.family().into()))
}

pub fn install_fonts_and_style(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    let files: [(&str, &[u8]); 5] = [
        ("Inter", include_bytes!("../assets/fonts/Inter-Regular.ttf")),
        ("Inter Medium", include_bytes!("../assets/fonts/Inter-Medium.ttf")),
        ("Inter SemiBold", include_bytes!("../assets/fonts/Inter-SemiBold.ttf")),
        ("Display SemiBold", include_bytes!("../assets/fonts/InterDisplay-SemiBold.ttf")),
        ("Display Bold", include_bytes!("../assets/fonts/InterDisplay-Bold.ttf")),
    ];

    for (name, bytes) in files {
        fonts
            .font_data
            .insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
        fonts.families.insert(
            FontFamily::Name(name.into()),
            vec![name.to_owned(), "Inter".to_owned()],
        );
    }

    if let Some(family) = fonts.families.get_mut(&FontFamily::Proportional) {
        family.insert(0, "Inter".to_owned());
    }
    if let Some(family) = fonts.families.get_mut(&FontFamily::Monospace) {
        family.insert(0, "Inter".to_owned());
    }
    ctx.set_fonts(fonts);
    ctx.set_theme(egui::ThemePreference::Dark);

    let mut style = (*ctx.global_style()).clone();
    let mut visuals = Visuals::dark();
    visuals.override_text_color = Some(TEXT);
    visuals.panel_fill = SIDEBAR;
    visuals.window_fill = INK;
    visuals.window_stroke = Stroke::new(1.0, SIDEBAR_BORDER);
    visuals.window_corner_radius = CornerRadius::same(14);
    visuals.extreme_bg_color = Color32::from_rgb(37, 51, 68);
    visuals.faint_bg_color = SIDEBAR_CARD;
    visuals.selection.bg_fill = ACCENT;
    visuals.selection.stroke = Stroke::new(1.0, WHITE);
    visuals.hyperlink_color = ACCENT_HOVER;
    visuals.widgets.noninteractive.bg_fill = SIDEBAR_CARD;
    visuals.widgets.inactive.bg_fill = SIDEBAR_CARD;
    visuals.widgets.inactive.weak_bg_fill = SIDEBAR_CARD;
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, SIDEBAR_TEXT);
    visuals.widgets.hovered.bg_fill = SIDEBAR_ACTIVE;
    visuals.widgets.hovered.weak_bg_fill = SIDEBAR_ACTIVE;
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, WHITE);
    visuals.widgets.active.bg_fill = ACCENT;
    visuals.widgets.active.weak_bg_fill = ACCENT;
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, WHITE);
    style.visuals = visuals;

    style.spacing.item_spacing = Vec2::new(8.0, 6.0);
    style.spacing.button_padding = Vec2::new(12.0, 7.0);
    style.spacing.interact_size = Vec2::new(36.0, 34.0);
    style.spacing.text_edit_width = 180.0;

    let mut scroll = ScrollStyle::floating();
    scroll.bar_width = 9.0;
    scroll.floating_width = 5.0;
    scroll.floating_allocated_width = 4.0;
    scroll.dormant_handle_opacity = 0.42;
    scroll.active_handle_opacity = 0.62;
    scroll.interact_handle_opacity = 0.82;
    scroll.dormant_background_opacity = 0.0;
    scroll.active_background_opacity = 0.12;
    scroll.interact_background_opacity = 0.22;
    style.spacing.scroll = scroll;

    ctx.set_global_style(style);
}

// ---------------------------------------------------------------------------
// Icons
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Sidebar,
    Folder,
    Left,
    Right,
    First,
    Last,
    Plus,
    Minus,
    FitWidth,
    FitPage,
    Rotate,
    SinglePage,
    Continuous,
    Lock,
    FileText,
    Warning,
    Printer,
    Search,
    Bookmark,
    BookmarkFilled,
    Close,
    Edit,
    Update,
    Check,
    Camera,
}

fn arrow_head(painter: &Painter, tip: Pos2, dir: Vec2, size: f32, color: Color32) {
    let d = dir.normalized();
    let n = Vec2::new(-d.y, d.x);
    let base = tip - d * size;
    let left = base + n * (size * 0.58);
    let right = base - n * (size * 0.58);
    painter.add(Shape::convex_polygon(
        vec![tip, left, right],
        color,
        Stroke::NONE,
    ));
}

/// Paints a crisp 24-unit icon inside `rect` (expected to be square).
pub fn paint_icon(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let c = rect.center();
    let u = rect.width().min(rect.height()) / 24.0;
    let p = |x: f32, y: f32| -> Pos2 { c + Vec2::new(x * u, y * u) };
    let stroke = Stroke::new((1.9 * u).max(1.25), color);
    let thin = Stroke::new((1.55 * u).max(1.1), color);
    let line = |pts: Vec<Pos2>, s: Stroke| Shape::line(pts, s);
    let poly = |pts: Vec<Pos2>, s: Stroke| Shape::closed_line(pts, s);

    match icon {
        Icon::Sidebar => {
            let outer = Rect::from_min_max(p(-9.0, -7.5), p(9.0, 7.5));
            let panel = Rect::from_min_max(p(-9.0, -7.5), p(-2.6, 7.5));
            painter.rect_filled(panel, CornerRadius::same((2.2 * u).max(1.0) as u8), color);
            painter.rect_stroke(outer, CornerRadius::same((2.2 * u).max(1.0) as u8), stroke, StrokeKind::Middle);
            painter.line_segment([p(-2.6, -7.5), p(-2.6, 7.5)], stroke);
            for y in [-2.8, 0.2, 3.2] {
                painter.line_segment([p(1.0, y), p(5.4, y)], thin);
            }
        }
        Icon::Folder => {
            let pts = vec![
                p(-9.5, 6.8),
                p(-9.5, -5.8),
                p(-2.6, -5.8),
                p(-0.4, -3.2),
                p(9.5, -3.2),
                p(9.5, 6.8),
            ];
            painter.add(poly(pts, stroke));
        }
        Icon::Left => {
            painter.add(line(vec![p(3.6, -6.5), p(-3.4, 0.0), p(3.6, 6.5)], stroke));
        }
        Icon::Right => {
            painter.add(line(vec![p(-3.6, -6.5), p(3.4, 0.0), p(-3.6, 6.5)], stroke));
        }
        Icon::First => {
            painter.line_segment([p(-6.8, -6.2), p(-6.8, 6.2)], stroke);
            painter.add(line(vec![p(4.4, -6.2), p(-1.6, 0.0), p(4.4, 6.2)], stroke));
        }
        Icon::Last => {
            painter.line_segment([p(6.8, -6.2), p(6.8, 6.2)], stroke);
            painter.add(line(vec![p(-4.4, -6.2), p(1.6, 0.0), p(-4.4, 6.2)], stroke));
        }
        Icon::Plus => {
            painter.line_segment([p(-6.5, 0.0), p(6.5, 0.0)], stroke);
            painter.line_segment([p(0.0, -6.5), p(0.0, 6.5)], stroke);
        }
        Icon::Minus => {
            painter.line_segment([p(-6.5, 0.0), p(6.5, 0.0)], stroke);
        }
        Icon::FitWidth => {
            painter.line_segment([p(-8.8, -5.0), p(-8.8, 5.0)], stroke);
            painter.line_segment([p(8.8, -5.0), p(8.8, 5.0)], stroke);
            painter.line_segment([p(-4.8, 0.0), p(4.8, 0.0)], stroke);
            arrow_head(painter, p(-6.4, 0.0), Vec2::new(-1.0, 0.0), 3.6 * u, color);
            arrow_head(painter, p(6.4, 0.0), Vec2::new(1.0, 0.0), 3.6 * u, color);
        }
        Icon::FitPage => {
            // Four corner brackets around a small page.
            let a = 8.6;
            let b = 3.6;
            for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                painter.add(line(
                    vec![
                        p(sx * b, sy * a),
                        p(sx * a, sy * a),
                        p(sx * a, sy * b),
                    ],
                    thin,
                ));
            }
            let inner = Rect::from_min_max(p(-3.6, -4.6), p(3.6, 4.6));
            painter.rect_stroke(inner, CornerRadius::same(1), thin, StrokeKind::Middle);
        }
        Icon::Rotate => {
            let center = p(0.0, 0.6);
            let r = 6.6 * u;
            let start = 0.65_f32;
            let end = 5.35_f32;
            let mut pts = Vec::new();
            let steps = 26;
            for i in 0..=steps {
                let a = start + (end - start) * i as f32 / steps as f32;
                pts.push(center + Vec2::new(a.cos() * r, a.sin() * r));
            }
            painter.add(line(pts, stroke));
            let tangent = Vec2::new(-end.sin(), end.cos());
            let tip = center + Vec2::new(end.cos() * r, end.sin() * r) + tangent * 1.3 * u;
            arrow_head(painter, tip, tangent, 4.4 * u, color);
        }
        Icon::SinglePage => {
            let outer = Rect::from_min_max(p(-6.4, -8.2), p(6.4, 8.2));
            painter.rect_stroke(outer, CornerRadius::same((2.0 * u).max(1.0) as u8), stroke, StrokeKind::Middle);
            painter.line_segment([p(-3.2, -3.4), p(3.2, -3.4)], thin);
            painter.line_segment([p(-3.2, 0.0), p(3.2, 0.0)], thin);
            painter.line_segment([p(-3.2, 3.4), p(0.8, 3.4)], thin);
        }
        Icon::Continuous => {
            let top = Rect::from_min_max(p(-6.4, -8.2), p(6.4, -1.4));
            let bottom = Rect::from_min_max(p(-6.4, 1.4), p(6.4, 8.2));
            painter.rect_stroke(top, CornerRadius::same((1.8 * u).max(1.0) as u8), stroke, StrokeKind::Middle);
            painter.rect_stroke(bottom, CornerRadius::same((1.8 * u).max(1.0) as u8), stroke, StrokeKind::Middle);
            painter.line_segment([p(-0.2, -5.4), p(2.2, -5.4)], thin);
            painter.line_segment([p(-0.2, 4.2), p(2.2, 4.2)], thin);
        }
        Icon::Lock => {
            let body = Rect::from_min_max(p(-6.8, -1.0), p(6.8, 8.2));
            painter.rect_stroke(body, CornerRadius::same((2.2 * u).max(1.0) as u8), stroke, StrokeKind::Middle);
            let center = p(0.0, -1.0);
            let r = 3.9 * u;
            let mut pts = Vec::new();
            for i in 0..=16 {
                let a = std::f32::consts::PI + std::f32::consts::PI * i as f32 / 16.0;
                pts.push(center + Vec2::new(a.cos() * r, a.sin() * r));
            }
            painter.add(line(pts, stroke));
            painter.circle_filled(p(0.0, 3.0), 1.35 * u, color);
            painter.line_segment([p(0.0, 3.6), p(0.0, 5.4)], stroke);
        }
        Icon::FileText => {
            let pts = vec![
                p(-6.8, -9.0),
                p(2.2, -9.0),
                p(6.8, -4.4),
                p(6.8, 9.0),
                p(-6.8, 9.0),
            ];
            painter.add(poly(pts, stroke));
            painter.add(line(vec![p(2.2, -9.0), p(2.2, -4.4), p(6.8, -4.4)], thin));
            painter.line_segment([p(-3.4, 0.2), p(3.6, 0.2)], thin);
            painter.line_segment([p(-3.4, 3.8), p(3.6, 3.8)], thin);
        }
        Icon::Warning => {
            painter.add(poly(
                vec![p(0.0, -8.4), p(9.2, 7.6), p(-9.2, 7.6)],
                stroke,
            ));
            painter.line_segment([p(0.0, -2.8), p(0.0, 2.6)], stroke);
            painter.circle_filled(p(0.0, 5.4), 1.15 * u, color);
        }
        Icon::Printer => {
            // Paper feed rising out of the top of the printer.
            painter.add(poly(
                vec![p(-4.8, -3.8), p(-4.8, -8.8), p(4.8, -8.8), p(4.8, -3.8)],
                thin,
            ));
            // Printer body with a status light.
            let body = Rect::from_min_max(p(-9.0, -3.8), p(9.0, 3.6));
            painter.rect_stroke(
                body,
                CornerRadius::same((2.3 * u).max(1.0) as u8),
                stroke,
                StrokeKind::Middle,
            );
            painter.circle_filled(p(5.4, -0.6), 1.05 * u, color);
            // Printed sheet coming out at the front.
            painter.add(line(
                vec![p(-5.2, 8.8), p(-5.2, 3.6)],
                stroke,
            ));
            painter.add(line(
                vec![p(5.2, 3.6), p(5.2, 8.8)],
                stroke,
            ));
            painter.add(line(
                vec![p(-5.2, 8.8), p(5.2, 8.8)],
                stroke,
            ));
            painter.line_segment([p(-2.5, 5.5), p(2.5, 5.5)], thin);
            painter.line_segment([p(-2.5, 7.2), p(1.2, 7.2)], thin);
        }
        Icon::Search => {
            let center = p(-1.6, -1.6);
            painter.circle_stroke(center, 6.0 * u, stroke);
            painter.line_segment([p(3.0, 3.0), p(8.4, 8.4)], Stroke::new((2.3 * u).max(1.4), color));
        }
        Icon::Bookmark => {
            let pts = vec![
                p(-5.4, -8.4),
                p(5.4, -8.4),
                p(5.4, 8.6),
                p(0.0, 4.4),
                p(-5.4, 8.6),
            ];
            painter.add(poly(pts, stroke));
        }
        Icon::BookmarkFilled => {
            // A convex banner plus a pointed tail gives the classic solid ribbon.
            let banner = Rect::from_min_max(p(-5.6, -8.6), p(5.6, 3.6));
            painter.rect_filled(banner, CornerRadius::same((1.2 * u).max(1.0) as u8), color);
            painter.add(Shape::convex_polygon(
                vec![p(-5.6, 3.0), p(5.6, 3.0), p(0.0, 8.8)],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Close => {
            painter.line_segment([p(-6.0, -6.0), p(6.0, 6.0)], stroke);
            painter.line_segment([p(-6.0, 6.0), p(6.0, -6.0)], stroke);
        }
        Icon::Edit => {
            let pts = vec![
                p(-8.2, 8.2),
                p(-6.4, 3.2),
                p(4.0, -7.2),
                p(7.2, -4.0),
                p(-3.2, 6.4),
            ];
            painter.add(poly(pts, thin));
            painter.line_segment([p(2.0, -5.2), p(5.2, -2.0)], thin);
        }
        Icon::Update => {
            // A near-complete circular arrow around a downward arrow: check for / fetch update.
            let center = p(0.0, 0.0);
            let r = 8.1 * u;
            let start = -2.2_f32;
            let end = 3.7_f32;
            let mut pts = Vec::new();
            let steps = 30;
            for i in 0..=steps {
                let a = start + (end - start) * i as f32 / steps as f32;
                pts.push(center + Vec2::new(a.cos() * r, a.sin() * r));
            }
            painter.add(line(pts, thin));
            let tangent = Vec2::new(-end.sin(), end.cos());
            let tip = center + Vec2::new(end.cos() * r, end.sin() * r) + tangent * 1.0 * u;
            arrow_head(painter, tip, tangent, 4.2 * u, color);
            painter.line_segment([p(0.0, -3.4), p(0.0, 4.2)], stroke);
            arrow_head(painter, p(0.0, 5.8), Vec2::new(0.0, 1.0), 4.0 * u, color);
        }
        Icon::Camera => {
            // A simple camera: body with a lens circle and a small viewfinder bump.
            let rect = Rect::from_min_max(p(-8.5, -4.5), p(8.5, 7.5));
            painter.rect_stroke(rect, CornerRadius::same(2), thin, StrokeKind::Inside);
            painter.rect_stroke(Rect::from_min_max(p(-3.5, -7.0), p(3.5, -4.5)), CornerRadius::same(1), thin, StrokeKind::Inside);
            painter.circle_stroke(p(0.0, 1.5), 3.6 * u, thin);
            painter.circle_filled(p(0.0, 1.5), 1.4 * u, color);
            painter.circle_filled(p(5.8, -2.6), 0.9 * u, color);
        }
        Icon::Check => {
            painter.add(line(vec![p(-8.0, 0.4), p(-2.6, 5.8), p(8.2, -5.6)], stroke));
        }
    }
}

// ---------------------------------------------------------------------------
// Widgets
// ---------------------------------------------------------------------------

/// A square 34x34 toolbar icon button.
pub fn icon_button(ui: &mut Ui, icon: Icon, tooltip: &str, active: bool, enabled: bool) -> Response {
    let size = Vec2::splat(34.0);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let hovered = enabled && resp.hovered();
    let pressed = enabled && resp.is_pointer_button_down_on();

    let (bg, fg) = if !enabled {
        (Color32::TRANSPARENT, FAINT.gamma_multiply(0.55))
    } else if pressed {
        (TOOLBAR_PRESSED, ACCENT_DARK)
    } else if active {
        (ACCENT_SOFT, ACCENT)
    } else if hovered {
        (TOOLBAR_HOVER, INK)
    } else {
        (Color32::TRANSPARENT, MUTED)
    };

    if bg != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, CornerRadius::same(9), bg);
    }
    let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(18.0));
    paint_icon(ui.painter(), icon_rect, icon, fg);

    if enabled && !tooltip.is_empty() {
        resp.on_hover_text(
            egui::RichText::new(tooltip)
                .font(font(Weight::Medium, 11.0))
                .color(SIDEBAR_TEXT),
        )
    } else {
        resp
    }
}

/// A toolbar button with a small icon and a text label (used for the page-view switch).
/// The terracotta "Open PDF" button in the sidebar.
pub fn accent_button(ui: &mut Ui, width: f32, label: &str, icon: Option<Icon>) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 42.0), Sense::click());
    let hovered = resp.hovered();
    let pressed = resp.is_pointer_button_down_on();
    let bg = if pressed {
        ACCENT_PRESSED
    } else if hovered {
        ACCENT_HOVER
    } else {
        ACCENT
    };

    let painter = ui.painter();
    // Soft glow under the button.
    if hovered {
        painter.rect_filled(rect.expand(2.0).translate(Vec2::new(0.0, 2.0)), CornerRadius::same(13), Color32::from_rgba_unmultiplied(226, 98, 63, 38));
    }
    painter.rect_filled(rect, CornerRadius::same(11), bg);

    let f = font(Weight::SemiBold, 13.5);
    let galley = painter.layout_no_wrap(label.to_owned(), f.clone(), WHITE);
    let content_w = galley.size().x + if icon.is_some() { 26.0 } else { 0.0 };
    let left = rect.center().x - content_w / 2.0;
    if let Some(icon) = icon {
        let icon_rect = Rect::from_center_size(Pos2::new(left + 8.5, rect.center().y), Vec2::splat(17.0));
        paint_icon(painter, icon_rect, icon, WHITE);
    }
    painter.text(
        Pos2::new(left + if icon.is_some() { 26.0 } else { 0.0 }, rect.center().y - 0.5),
        Align2::LEFT_CENTER,
        label,
        f,
        WHITE,
    );
    resp
}

/// Truncates `text` with an ellipsis so it fits in `max_width` using `f`.
pub fn truncate(painter: &Painter, text: &str, f: &FontId, max_width: f32) -> String {
    if max_width <= 0.0 {
        return String::new();
    }
    let full = painter.layout_no_wrap(text.to_owned(), f.clone(), Color32::WHITE);
    if full.size().x <= max_width {
        return text.to_owned();
    }
    let ellipsis = "…";
    let mut low = 0usize;
    let mut high = text.chars().count();
    while low < high {
        let mid = (low + high + 1) / 2;
        let candidate: String = text.chars().take(mid).collect::<String>() + ellipsis;
        let width = painter
            .layout_no_wrap(candidate, f.clone(), Color32::WHITE)
            .size()
            .x;
        if width <= max_width {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    text.chars().take(low).collect::<String>() + ellipsis
}

/// Rounded pill used for labels such as the page count.
/// Draws the little Paperlane mark: a folded sheet with a terracotta bookmark.
pub fn paint_logo(painter: &Painter, rect: Rect) {
    painter.rect_filled(rect, CornerRadius::same(10), ACCENT);
    let c = rect.center();
    let s = rect.width() * 0.34;
    let page = Rect::from_center_size(c + Vec2::new(0.0, 0.2), Vec2::new(s * 1.05, s * 1.38));
    painter.rect_filled(page, CornerRadius::same(2), Color32::from_rgb(255, 247, 238));
    // Folded corner.
    let fold = 4.2 * (rect.width() / 34.0);
    let tr = page.right_top();
    painter.add(Shape::convex_polygon(
        vec![tr - Vec2::new(fold, 0.0), tr, tr + Vec2::new(0.0, fold)],
        Color32::from_rgb(247, 207, 191),
        Stroke::NONE,
    ));
    // Tiny text lines.
    let line = Stroke::new((rect.width() * 0.038).max(1.0), Color32::from_rgb(196, 88, 58));
    let lx0 = page.left() + 4.0 * rect.width() / 34.0;
    let lx1 = page.right() - 4.0 * rect.width() / 34.0;
    for (i, frac) in [0.45, 0.60, 0.75].iter().enumerate() {
        let y = page.top() + page.height() * frac;
        let end = if i == 2 { lx0 + (lx1 - lx0) * 0.55 } else { lx1 };
        painter.line_segment([Pos2::new(lx0, y), Pos2::new(end, y)], line);
    }
}

/// App icon bitmap for the OS window / taskbar (64x64 RGBA).
pub fn app_icon() -> egui::IconData {
    let size = 64usize;
    let mut rgba = vec![0u8; size * size * 4];
    let set = |buf: &mut Vec<u8>, x: usize, y: usize, c: [u8; 4]| {
        if x < size && y < size {
            let i = (y * size + x) * 4;
            buf[i..i + 4].copy_from_slice(&c);
        }
    };
    let radius = 15.0_f32;
    for y in 0..size {
        for x in 0..size {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let qx = (px - 32.0).abs() - (32.0 - radius);
            let qy = (py - 32.0).abs() - (32.0 - radius);
            let dist = qx.max(0.0).hypot(qy.max(0.0)) + qx.min(0.0).max(qy.min(0.0)) - radius;
            if dist <= 0.5 {
                let alpha = ((0.5 - dist).clamp(0.0, 1.0) * 255.0) as u8;
                set(&mut rgba, x, y, [226, 98, 63, alpha]);
            }
        }
    }
    // Page with folded corner.
    for y in 16..48 {
        for x in 21..44 {
            let fold = x + y < 44 + 16 + 9;
            let c = if !fold { [251, 241, 226, 255] } else { [247, 207, 191, 255] };
            set(&mut rgba, x, y, c);
        }
    }
    // Text lines.
    for y in [29usize, 35, 41] {
        let end = if y == 41 { 35 } else { 40 };
        for x in 26..end {
            set(&mut rgba, x, y, [196, 88, 58, 255]);
        }
    }
    egui::IconData {
        rgba,
        width: size as u32,
        height: size as u32,
    }
}
