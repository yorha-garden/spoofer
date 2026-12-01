//! The banner radar. Every running stand-in is a blip; the sweep turns while
//! anything runs, spins fast while the catalog loads, and rests when idle.
//! Every label shows real state; nothing here is decorative data.

use super::deco;
use super::theme::{self, AMBER, BONE_RAISED, INK};
use eframe::egui::{self, Align2, Color32, FontId, Mesh, Pos2, Rect, Sense, Shape, Stroke, pos2, vec2};
use std::f32::consts::{PI, TAU};

pub struct Blip<'a> {
    pub id: &'a str,
    pub name: &'a str,
}

pub enum Status {
    Linking,
    Idle,
    Active,
}

pub struct Radar<'a> {
    pub status: Status,
    pub blips: Vec<Blip<'a>>,
    pub catalog: usize,
    pub source: &'a str,
    /// Uptime of the longest-running stand-in, in seconds.
    pub uptime: Option<u64>,
}

/// Stable 0..1 value from a string (FNV-1a), so a game keeps its spot on the scope.
fn unit(s: &str, salt: u32) -> f32 {
    let mut h: u32 = 0x811c_9dc5 ^ salt;
    for b in s.bytes() {
        h = (h ^ b as u32).wrapping_mul(0x0100_0193);
    }
    (h % 10_000) as f32 / 10_000.0
}

fn circle_points(c: Pos2, r: f32, n: usize) -> Vec<Pos2> {
    (0..=n).map(|i| c + egui::Vec2::angled(TAU * i as f32 / n as f32) * r).collect()
}

fn info_box(painter: &egui::Painter, anchor: Pos2, align_right: bool, lines: &[(&str, String)]) {
    let font = FontId::monospace(11.0);
    let rows: Vec<String> = lines.iter().map(|(k, v)| format!("{k:<7} : {v}")).collect();
    let width = rows.iter().map(|r| r.chars().count()).max().unwrap_or(0) as f32 * 6.8 + 20.0;
    let height = rows.len() as f32 * 16.0 + 10.0;
    let left = if align_right { anchor.x - width } else { anchor.x };
    let rect = Rect::from_min_size(pos2(left, anchor.y - height / 2.0), vec2(width, height));
    let stroke = Stroke::new(1.0, INK);
    // Bracket on the open side only, like a callout.
    let x = if align_right { rect.left() } else { rect.right() };
    let dx = if align_right { 6.0 } else { -6.0 };
    painter.add(Shape::line(
        vec![pos2(x + dx, rect.top()), pos2(x, rect.top()), pos2(x, rect.bottom()), pos2(x + dx, rect.bottom())],
        stroke,
    ));
    for (i, row) in rows.iter().enumerate() {
        let y = rect.top() + 5.0 + i as f32 * 16.0;
        painter.text(pos2(rect.left() + 10.0, y), Align2::LEFT_TOP, row, font.clone(), INK);
    }
}

pub fn show(ui: &mut egui::Ui, radar: &Radar, height: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let painter = ui.painter_at(rect);
    let time = ui.input(|i| i.time) as f32;

    painter.rect_filled(rect, 0.0, BONE_RAISED.gamma_multiply(0.35));
    painter.rect_stroke(rect, 0.0, Stroke::new(1.0, theme::hairline(0.3)), egui::StrokeKind::Inside);
    deco::brackets(&painter, rect.shrink(4.0), 10.0, Stroke::new(1.5, INK));

    // Title, top left.
    let d = rect.left_top() + vec2(22.0, 22.0);
    painter.add(Shape::convex_polygon(
        vec![d + vec2(0.0, -5.0), d + vec2(5.0, 0.0), d + vec2(0.0, 5.0), d + vec2(-5.0, 0.0)],
        INK.gamma_multiply(0.8),
        Stroke::NONE,
    ));
    painter.text(d + vec2(14.0, -7.0), Align2::LEFT_TOP, "F I E L D   T E R M I N A L", theme::display(11.0), INK);
    painter.text(
        d + vec2(14.0, 8.0),
        Align2::LEFT_TOP,
        "// UPLINK RADAR",
        FontId::monospace(10.0),
        theme::hairline(0.75),
    );

    let c = rect.center() + vec2(0.0, 6.0);
    let r = height * 0.4;
    let faint = Stroke::new(1.0, theme::hairline(0.35));

    // Crosshair and rings.
    painter.add(Shape::dashed_line(&[pos2(c.x - r * 1.35, c.y), pos2(c.x + r * 1.35, c.y)], faint, 6.0, 4.0));
    painter.add(Shape::dashed_line(&[pos2(c.x, rect.top() + 10.0), pos2(c.x, rect.bottom() - 10.0)], faint, 6.0, 4.0));
    for k in 1..=4 {
        let rr = r * k as f32 / 4.0;
        let stroke = Stroke::new(1.0, if k == 4 { AMBER.gamma_multiply(0.8) } else { AMBER.gamma_multiply(0.45) });
        painter.extend(Shape::dashed_line(&circle_points(c, rr, 96), stroke, 3.0, 3.0));
    }
    for deg in (0..360).step_by(10) {
        let a = (deg as f32).to_radians();
        let len = if deg % 30 == 0 { 7.0 } else { 3.5 };
        let dir = egui::Vec2::angled(a);
        painter.line_segment([c + dir * (r + 3.0), c + dir * (r + 3.0 + len)], faint);
    }

    // Sweep.
    let (speed, strength) = match radar.status {
        Status::Linking => (3.2, 0.45),
        Status::Active => (0.9, 0.4),
        Status::Idle => (0.0, 0.18),
    };
    let sweep = if speed > 0.0 { (time * speed).rem_euclid(TAU) } else { -PI / 4.0 + TAU };
    let trail = 1.0;
    let mut mesh = Mesh::default();
    mesh.colored_vertex(c, Color32::TRANSPARENT);
    let steps = 24;
    for i in 0..=steps {
        let f = i as f32 / steps as f32;
        let a = sweep - trail * (1.0 - f);
        mesh.colored_vertex(c + egui::Vec2::angled(a) * r, AMBER.gamma_multiply(strength * f * f));
        if i > 0 {
            mesh.add_triangle(0, i, i + 1);
        }
    }
    painter.add(Shape::mesh(mesh));
    painter
        .line_segment([c, c + egui::Vec2::angled(sweep) * r], Stroke::new(1.5, AMBER.gamma_multiply(0.4 + strength)));

    // Emitter hexagon.
    let hex: Vec<Pos2> = (0..6).map(|k| c + egui::Vec2::angled(PI / 3.0 * k as f32 + PI / 6.0) * 10.0).collect();
    painter.add(Shape::convex_polygon(hex, BONE_RAISED, Stroke::new(1.5, INK)));
    if !matches!(radar.status, Status::Idle) {
        painter.circle_filled(c, 3.0, AMBER);
    }

    // Blips with leader lines to their names.
    for blip in &radar.blips {
        let a = unit(blip.id, 1) * TAU;
        let dist = r * (0.38 + 0.52 * unit(blip.id, 2));
        let p = c + egui::Vec2::angled(a) * dist;
        let behind = (sweep - a).rem_euclid(TAU) / TAU;
        let glow = (1.0 - behind).powi(3);
        let s = 5.0;
        painter.add(Shape::convex_polygon(
            vec![p + vec2(0.0, -s), p + vec2(s, 0.0), p + vec2(0.0, s), p + vec2(-s, 0.0)],
            AMBER.gamma_multiply(0.45 + 0.55 * glow),
            Stroke::new(1.0, INK),
        ));
        deco::brackets(
            &painter,
            Rect::from_center_size(p, vec2(18.0, 18.0)),
            4.0,
            Stroke::new(1.0, INK.gamma_multiply(0.7)),
        );
        let right = a.cos() >= 0.0;
        let elbow = pos2(if right { c.x + r + 22.0 } else { c.x - r - 22.0 }, p.y);
        let leader = Stroke::new(1.0, INK.gamma_multiply(0.6));
        painter.add(Shape::line(vec![p + vec2(if right { 9.0 } else { -9.0 }, 0.0), elbow], leader));
        let upper = blip.name.to_uppercase();
        let name: String = if upper.chars().count() > 22 {
            upper.chars().take(21).chain(std::iter::once('…')).collect()
        } else {
            upper
        };
        let align = if right { Align2::LEFT_CENTER } else { Align2::RIGHT_CENTER };
        painter.text(elbow + vec2(if right { 4.0 } else { -4.0 }, 0.0), align, name, theme::display(10.0), INK);
    }

    // Side read-outs, only when there is room beside the labels.
    if rect.width() > 760.0 {
        let status = match radar.status {
            Status::Linking => "LINKING",
            Status::Idle => "IDLE",
            Status::Active => "ACTIVE",
        };
        let uptime = radar.uptime.map(crate::spoof::fmt_elapsed).unwrap_or_else(|| "--:--:--".into());
        info_box(
            &painter,
            pos2(rect.left() + 24.0, c.y + 22.0),
            false,
            &[("STATUS", status.into()), ("UPTIME", uptime)],
        );
        let source: String = radar.source.to_uppercase().chars().take(20).collect();
        info_box(
            &painter,
            pos2(rect.right() - 24.0, c.y),
            true,
            &[
                ("LINKS", radar.blips.len().to_string()),
                ("CATALOG", deco::count(radar.catalog)),
                ("SOURCE", if source.is_empty() { "—".into() } else { source }),
            ],
        );
    }
}

#[cfg(test)]
mod tests {
    use super::unit;

    #[test]
    fn blip_positions_are_stable_and_in_range() {
        let a = unit("1094338979426586624", 1);
        assert_eq!(a, unit("1094338979426586624", 1));
        assert!((0.0..1.0).contains(&a));
        assert_ne!(unit("1094338979426586624", 1), unit("1094338979426586624", 2));
    }
}
