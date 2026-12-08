//! Tema visual oscuro, moderno y sobrio.

use eframe::egui::{self, Color32, FontId, Rounding, Stroke, TextStyle};

pub const ACCENT: Color32 = Color32::from_rgb(124, 92, 255);
pub const ACCENT_SOFT: Color32 = Color32::from_rgb(58, 46, 122);
pub const BG: Color32 = Color32::from_rgb(15, 16, 22);
pub const PANEL: Color32 = Color32::from_rgb(21, 22, 30);
pub const CARD: Color32 = Color32::from_rgb(29, 31, 42);
pub const CARD_HI: Color32 = Color32::from_rgb(36, 39, 54);
pub const STROKE: Color32 = Color32::from_rgb(44, 47, 63);
pub const TEXT: Color32 = Color32::from_rgb(228, 230, 240);
pub const DIM: Color32 = Color32::from_rgb(138, 144, 166);
pub const OK: Color32 = Color32::from_rgb(72, 199, 142);
pub const ERR: Color32 = Color32::from_rgb(240, 98, 98);
pub const WARN: Color32 = Color32::from_rgb(240, 184, 80);

pub fn apply(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.override_text_color = Some(TEXT);
    v.panel_fill = BG;
    v.window_fill = PANEL;
    v.extreme_bg_color = Color32::from_rgb(12, 13, 18);
    v.faint_bg_color = CARD;
    v.window_rounding = Rounding::same(12.0);
    v.menu_rounding = Rounding::same(8.0);
    v.window_stroke = Stroke::new(1.0, STROKE);
    v.selection.bg_fill = ACCENT_SOFT;
    v.selection.stroke = Stroke::new(1.0, ACCENT);
    v.hyperlink_color = ACCENT;

    let r = Rounding::same(8.0);
    v.widgets.noninteractive.bg_fill = CARD;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, STROKE);
    v.widgets.noninteractive.rounding = r;

    v.widgets.inactive.bg_fill = Color32::from_rgb(38, 41, 56);
    v.widgets.inactive.weak_bg_fill = Color32::from_rgb(38, 41, 56);
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, STROKE);
    v.widgets.inactive.rounding = r;

    v.widgets.hovered.bg_fill = Color32::from_rgb(50, 54, 74);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(50, 54, 74);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT);
    v.widgets.hovered.rounding = r;

    v.widgets.active.bg_fill = ACCENT_SOFT;
    v.widgets.active.weak_bg_fill = ACCENT_SOFT;
    v.widgets.active.bg_stroke = Stroke::new(1.0, ACCENT);
    v.widgets.active.rounding = r;

    v.widgets.open.bg_fill = Color32::from_rgb(50, 54, 74);
    v.widgets.open.weak_bg_fill = Color32::from_rgb(50, 54, 74);
    v.widgets.open.rounding = r;
    ctx.set_visuals(v);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.interact_size.y = 28.0;
    style.spacing.slider_width = 190.0;
    style.spacing.combo_width = 220.0;
    style.text_styles.insert(TextStyle::Heading, FontId::proportional(22.0));
    style.text_styles.insert(TextStyle::Body, FontId::proportional(14.5));
    style.text_styles.insert(TextStyle::Button, FontId::proportional(14.5));
    style.text_styles.insert(TextStyle::Small, FontId::proportional(12.0));
    style.text_styles.insert(TextStyle::Monospace, FontId::monospace(12.5));
    ctx.set_style(style);
}

pub fn icon() -> egui::IconData {
    let n = 64usize;
    let mut rgba = vec![0u8; n * n * 4];
    for y in 0..n {
        for x in 0..n {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            // cuadrado redondeado
            let (cx, cy, half, rad) = (32.0f32, 32.0f32, 30.0f32, 14.0f32);
            let dx = (fx - cx).abs() - (half - rad);
            let dy = (fy - cy).abs() - (half - rad);
            let d = if dx > 0.0 && dy > 0.0 { (dx * dx + dy * dy).sqrt() } else { dx.max(dy) };
            if d > rad {
                continue;
            }
            let t = (fx + fy) / (2.0 * n as f32);
            let (r, g, b) = (
                (124.0 + (60.0 - 124.0) * t) as u8,
                (92.0 + (150.0 - 92.0) * t) as u8,
                (255.0 + (255.0 - 255.0) * t) as u8,
            );
            let mut px = [r, g, b, 255];
            // triángulo de "play"
            let (ax, ay, bx, by, qx, qy) = (24.0, 19.0, 24.0, 45.0, 46.0, 32.0);
            let s = |px: f32, py: f32, x1: f32, y1: f32, x2: f32, y2: f32| (px - x2) * (y1 - y2) - (x1 - x2) * (py - y2);
            let d1 = s(fx, fy, ax, ay, bx, by);
            let d2 = s(fx, fy, bx, by, qx, qy);
            let d3 = s(fx, fy, qx, qy, ax, ay);
            let neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
            let pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
            if !(neg && pos) {
                px = [255, 255, 255, 255];
            }
            let i = (y * n + x) * 4;
            rgba[i..i + 4].copy_from_slice(&px);
        }
    }
    egui::IconData { rgba, width: n as u32, height: n as u32 }
}

/// Logo dibujado (cuadrado redondeado con triángulo de "play")
pub fn logo(ui: &mut egui::Ui, size: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, size * 0.26, ACCENT);
    let c = rect.center();
    let pts = vec![
        egui::pos2(c.x - size * 0.12, c.y - size * 0.24),
        egui::pos2(c.x - size * 0.12, c.y + size * 0.24),
        egui::pos2(c.x + size * 0.26, c.y),
    ];
    p.add(egui::Shape::convex_polygon(pts, Color32::WHITE, Stroke::NONE));
}

/// Punto de estado dibujado
pub fn dot(ui: &mut egui::Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 5.0, color);
}
