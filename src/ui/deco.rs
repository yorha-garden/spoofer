//! Shared decoration: the hex-grid field, corner brackets, section rules, the switch.

use super::theme::{self, AMBER, BONE_RAISED, BONE_RECESSED, INK};
use eframe::egui::{self, Painter, Rect, Response, Sense, Shape, Stroke, pos2, vec2};

/// Faint pointy-top hexagon grid, like the desktop wallpaper.
pub fn hex_grid(painter: &Painter, rect: Rect, radius: f32) {
    let stroke = Stroke::new(1.0, theme::hairline(0.045));
    let w = 3f32.sqrt() * radius;
    let h = 1.5 * radius;
    let rows = (rect.height() / h).ceil() as i32 + 1;
    let cols = (rect.width() / w).ceil() as i32 + 1;
    for row in 0..rows {
        let offset = if row % 2 == 0 { 0.0 } else { w / 2.0 };
        for col in 0..cols {
            let c = pos2(rect.left() + col as f32 * w + offset, rect.top() + row as f32 * h);
            let pts = (0..6)
                .map(|k| {
                    let a = std::f32::consts::FRAC_PI_3 * k as f32 + std::f32::consts::FRAC_PI_6;
                    c + vec2(a.cos(), a.sin()) * radius
                })
                .collect();
            painter.add(Shape::closed_line(pts, stroke));
        }
    }
}

/// L-shaped marks on the four corners of `rect`.
pub fn brackets(painter: &Painter, rect: Rect, len: f32, stroke: Stroke) {
    for (corner, dx, dy) in [
        (rect.left_top(), 1.0, 1.0),
        (rect.right_top(), -1.0, 1.0),
        (rect.left_bottom(), 1.0, -1.0),
        (rect.right_bottom(), -1.0, -1.0),
    ] {
        painter.add(Shape::line(vec![corner + vec2(dx * len, 0.0), corner, corner + vec2(0.0, dy * len)], stroke));
    }
}

/// A title wrapped in corner brackets, e.g. the sidebar's DETECTABLE GAMES.
pub fn framed_title(ui: &mut egui::Ui, text: &str) {
    let galley = egui::WidgetText::from(theme::caps(text, 15.0)).into_galley(
        ui,
        Some(egui::TextWrapMode::Truncate),
        ui.available_width() - 24.0,
        egui::FontSelection::Default,
    );
    let (rect, _) = ui.allocate_exact_size(vec2(galley.size().x + 24.0, galley.size().y + 14.0), Sense::hover());
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, INK);
    brackets(ui.painter(), rect, 8.0, Stroke::new(1.5, INK));
}

/// Section heading: a corner mark, the letter-spaced title, then a rule to the right edge.
pub fn section(ui: &mut egui::Ui, title: &str) {
    ui.horizontal(|ui| {
        let stroke = Stroke::new(1.5, INK);
        let (r, _) = ui.allocate_exact_size(vec2(10.0, 18.0), Sense::hover());
        ui.painter().add(Shape::line(
            vec![pos2(r.left(), r.bottom() - 4.0), r.left_top(), pos2(r.left() + 8.0, r.top())],
            stroke,
        ));
        ui.label(theme::caps(title, 13.0));
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
        let y = r.center().y;
        ui.painter().hline(r.left() + 6.0..=r.right(), y, Stroke::new(1.0, theme::hairline(0.55)));
        ui.painter().add(Shape::line(vec![pos2(r.right() - 8.0, r.top()), r.right_top(), pos2(r.right(), y)], stroke));
    });
    ui.add_space(6.0);
}

/// Square on/off switch with a sliding knob.
pub fn switch(ui: &mut egui::Ui, on: &mut bool) -> Response {
    let (rect, mut resp) = ui.allocate_exact_size(vec2(36.0, 16.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool_with_time(resp.id, *on, 0.15);
    let p = ui.painter();
    p.rect_filled(rect, 0.0, lerp_color(BONE_RECESSED, AMBER, t));
    p.rect_stroke(rect, 0.0, Stroke::new(1.0, INK), egui::StrokeKind::Inside);
    let knob = Rect::from_center_size(
        pos2(egui::lerp(rect.left() + 8.0..=rect.right() - 8.0, t), rect.center().y),
        vec2(10.0, 10.0),
    );
    p.rect_filled(knob, 0.0, BONE_RAISED);
    p.rect_stroke(knob, 0.0, Stroke::new(1.0, INK), egui::StrokeKind::Inside);
    resp
}

pub fn lerp_color(a: egui::Color32, b: egui::Color32, t: f32) -> egui::Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    egui::Color32::from_rgba_unmultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), l(a.a(), b.a()))
}

/// 10469 -> "10,469".
pub fn count(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::count;

    #[test]
    fn count_groups_thousands() {
        assert_eq!(count(0), "0");
        assert_eq!(count(999), "999");
        assert_eq!(count(1000), "1,000");
        assert_eq!(count(10469), "10,469");
        assert_eq!(count(1234567), "1,234,567");
    }
}
