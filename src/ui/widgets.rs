//! Interactive pieces in the YoRHa style: bracketed buttons, radio rows, the path box.

use super::deco::{self, lerp_color};
use super::list::single_line;
use super::theme::{self, ALERT, AMBER, BONE_RAISED, BONE_RECESSED, BRIGHT, INK};
use eframe::egui::{self, Align2, FontId, Rect, Response, Sense, Shape, Stroke, pos2, vec2};

#[derive(Clone, Copy)]
pub enum Tone {
    Primary,
    Danger,
}

/// A filled button with corner brackets that spread on hover and sink on press.
pub fn bracket_button(ui: &mut egui::Ui, label: &str, tone: Tone, size: egui::Vec2, enabled: bool) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (outer, resp) = ui.allocate_exact_size(size, sense);
    paint_button(ui, outer, &resp, label, tone, enabled);
    resp
}

/// Draw a bracket button into `outer` for an existing response, without allocating
/// layout space (used to place STOP inside a painted card).
fn paint_button(ui: &egui::Ui, outer: Rect, resp: &Response, label: &str, tone: Tone, enabled: bool) {
    if !ui.is_rect_visible(outer) {
        return;
    }
    let size = outer.size();
    let hov = ui.ctx().animate_bool_with_time(resp.id.with("hov"), enabled && resp.hovered(), 0.12);
    let pressed = enabled && resp.is_pointer_button_down_on();
    let rect = outer.shrink(5.0).translate(vec2(0.0, if pressed { 1.0 } else { 0.0 }));

    let (base, text) = match (tone, enabled) {
        (_, false) => (BONE_RECESSED, theme::hairline(0.55)),
        (Tone::Primary, true) => (AMBER, BRIGHT),
        (Tone::Danger, true) => (ALERT, BRIGHT),
    };
    let fill = lerp_color(base, BRIGHT, 0.12 * hov);
    let p = ui.painter();
    p.rect_filled(rect, 0.0, fill);
    p.rect_stroke(rect.shrink(3.0), 0.0, Stroke::new(1.0, BRIGHT.gamma_multiply(0.35)), egui::StrokeKind::Inside);
    deco::brackets(
        p,
        rect.expand(2.0 + 2.5 * hov),
        7.0,
        Stroke::new(1.5, if enabled { INK } else { theme::hairline(0.5) }),
    );
    let font = theme::display((size.y * 0.36).clamp(11.0, 20.0));
    let spaced = single_line(ui, label, font, text, size.y * 0.18, rect.width());
    p.galley(rect.center() - spaced.size() / 2.0, spaced, text);
}

/// One executable entry: a radio mark, the entry text, and an optional right-hand tag.
pub fn radio_row(
    ui: &mut egui::Ui,
    chosen: bool,
    enabled: bool,
    text: &str,
    tag: Option<(&str, egui::Color32)>,
) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), sense);
    let sel = ui.ctx().animate_bool_with_time(resp.id.with("sel"), chosen, 0.15);
    let p = ui.painter();
    if sel > 0.0 {
        p.rect_filled(rect, 0.0, AMBER.gamma_multiply(0.3 * sel));
    } else if enabled && resp.hovered() {
        p.rect_filled(rect, 0.0, INK.gamma_multiply(0.05));
    }
    let c = pos2(rect.left() + 16.0, rect.center().y);
    let ink = if enabled { INK } else { theme::hairline(0.5) };
    p.circle_stroke(c, 6.0, Stroke::new(1.2, ink));
    if sel > 0.0 {
        p.circle_filled(c, 3.5 * sel, AMBER);
    }
    let tag_w = if tag.is_some() { 90.0 } else { 0.0 };
    let galley = single_line(ui, text, FontId::monospace(12.0), ink, 0.0, rect.width() - 40.0 - tag_w);
    let pos = pos2(rect.left() + 32.0, rect.center().y - galley.size().y / 2.0);
    let width = galley.size().x;
    p.galley(pos, galley, ink);
    if !enabled {
        p.hline(pos.x..=pos.x + width, rect.center().y, Stroke::new(1.0, ALERT.gamma_multiply(0.8)));
    }
    if let Some((tag, color)) = tag {
        p.text(pos2(rect.right() - 10.0, rect.center().y), Align2::RIGHT_CENTER, tag, theme::display(10.0), color);
    }
    resp
}

/// Read-only path with a copy control on the right. Returns true when copy was clicked.
pub fn path_box(ui: &mut egui::Ui, path: &str, copied: bool) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 0.0, BONE_RAISED.gamma_multiply(0.6));
    p.rect_stroke(rect, 0.0, Stroke::new(1.0, theme::hairline(0.4)), egui::StrokeKind::Inside);
    let button = Rect::from_min_max(pos2(rect.right() - 74.0, rect.top()), rect.right_bottom());
    // Show the home folder as ~ so the file name at the end stays visible; hover for the full path.
    let home = std::env::var("HOME").unwrap_or_default();
    let shown = match path.strip_prefix(&home) {
        Some(rest) if !home.is_empty() => format!("~{rest}"),
        _ => path.to_owned(),
    };
    let galley = single_line(ui, &shown, FontId::monospace(11.5), INK, 0.0, rect.width() - 96.0);
    p.galley(pos2(rect.left() + 10.0, rect.center().y - galley.size().y / 2.0), galley, INK);
    let text_area = Rect::from_min_max(rect.min, pos2(rect.right() - 74.0, rect.bottom()));
    ui.interact(text_area, ui.scope_id().with(("path", path)), Sense::hover()).on_hover_text(path);

    let resp = ui.interact(button, ui.scope_id().with(("copy", path)), Sense::click());
    let hov = resp.hovered();
    let p = ui.painter();
    p.vline(button.left(), rect.y_range().shrink(6.0), Stroke::new(1.0, theme::hairline(0.4)));
    let color = if copied {
        AMBER
    } else if hov {
        INK
    } else {
        theme::hairline(0.75)
    };
    // Two overlapping sheets, then the word.
    let icon = pos2(button.left() + 16.0, rect.center().y);
    for off in [vec2(-2.0, -2.0), vec2(2.0, 2.0)] {
        p.rect_stroke(
            Rect::from_center_size(icon + off, vec2(8.0, 10.0)),
            0.0,
            Stroke::new(1.2, color),
            egui::StrokeKind::Inside,
        );
    }
    p.text(
        pos2(button.left() + 28.0, rect.center().y),
        Align2::LEFT_CENTER,
        if copied { "COPIED" } else { "COPY" },
        theme::display(10.0),
        color,
    );
    resp.clicked()
}

/// Small outlined diamond used as a title marker.
pub fn title_diamond(ui: &mut egui::Ui, size: f32, fill: egui::Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(size * 2.4, size * 2.4), Sense::hover());
    let c = rect.center();
    ui.painter().add(Shape::convex_polygon(
        vec![c + vec2(0.0, -size), c + vec2(size, 0.0), c + vec2(0.0, size), c + vec2(-size, 0.0)],
        fill,
        Stroke::new(2.0, AMBER),
    ));
}

/// A rubber-stamp "ACTIVE" mark. `age` is seconds since the stand-in started:
/// the stamp drops in large and faint, then settles slightly askew.
pub fn stamp(ui: &mut egui::Ui, age: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(170.0, 64.0), Sense::hover());
    let t = (age / 0.4).clamp(0.0, 1.0);
    let ease = 1.0 - (1.0 - t).powi(3);
    let scale = 1.0 + 0.9 * (1.0 - ease);
    let angle = -0.14 - 0.12 * (1.0 - ease);
    let color = ALERT.gamma_multiply(0.25 + 0.75 * ease);

    let galley = single_line(ui, "ACTIVE", theme::display(22.0 * scale), color, 4.0 * scale, f32::INFINITY);
    let c = rect.center();
    let half = galley.size() / 2.0 + vec2(14.0, 8.0) * scale;
    let rot = egui::emath::Rot2::from_angle(angle);
    let corners = |h: egui::Vec2| -> Vec<egui::Pos2> {
        [vec2(-h.x, -h.y), vec2(h.x, -h.y), vec2(h.x, h.y), vec2(-h.x, h.y)].into_iter().map(|v| c + rot * v).collect()
    };
    let p = ui.painter();
    p.add(Shape::closed_line(corners(half), Stroke::new(2.5, color)));
    p.add(Shape::closed_line(corners(half - vec2(4.0, 4.0)), Stroke::new(1.0, color)));
    let pos = c - galley.size() / 2.0;
    p.add(egui::epaint::TextShape::new(pos, galley, color).with_angle_and_anchor(angle, Align2::CENTER_CENTER));
    if t < 1.0 {
        ui.ctx().request_repaint();
    }
}

/// What one running card shows.
pub struct Card<'a> {
    pub name: &'a str,
    pub id: &'a str,
    pub pid: u32,
    pub exe: &'a str,
    pub secs: u64,
}

/// A running stand-in: pulsing marker, name, a timer ring that fills once a
/// minute, pid and executable, and STOP. Returns true when STOP was clicked.
pub fn running_card(ui: &mut egui::Ui, card: &Card) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 78.0), Sense::hover());
    let time = ui.input(|i| i.time) as f32;
    let p = ui.painter();
    p.rect_filled(rect, 0.0, BONE_RAISED.gamma_multiply(0.45));
    p.rect_stroke(rect, 0.0, Stroke::new(1.0, theme::hairline(0.35)), egui::StrokeKind::Inside);
    deco::brackets(p, rect.shrink(3.0), 8.0, Stroke::new(1.2, INK));

    // Marker that breathes while the stand-in is alive.
    let d = pos2(rect.left() + 28.0, rect.center().y);
    let pulse = 0.55 + 0.45 * (time * 2.2).sin().abs();
    let s = 9.0;
    p.add(Shape::convex_polygon(
        vec![d + vec2(0.0, -s), d + vec2(s, 0.0), d + vec2(0.0, s), d + vec2(-s, 0.0)],
        AMBER.gamma_multiply(pulse),
        Stroke::new(1.5, INK),
    ));

    let split = rect.left() + (rect.width() * 0.4).max(220.0);
    let name_w = split - rect.left() - 64.0;
    let title = single_line(ui, &card.name.to_uppercase(), theme::display(15.0), INK, 2.4, name_w);
    p.galley(pos2(rect.left() + 52.0, rect.center().y - 20.0), title, INK);
    p.text(
        pos2(rect.left() + 52.0, rect.center().y + 6.0),
        Align2::LEFT_TOP,
        format!("APP ID  {}", card.id),
        FontId::monospace(11.0),
        theme::hairline(0.7),
    );
    p.vline(split, rect.y_range().shrink(14.0), Stroke::new(1.0, theme::hairline(0.4)));

    // Timer ring: a full turn per minute around the elapsed time.
    let c = pos2(split + 52.0, rect.center().y);
    let r = 29.0;
    p.circle_stroke(c, r, Stroke::new(3.0, theme::hairline(0.18)));
    let frac = (card.secs % 60) as f32 / 60.0 + time.fract() / 60.0;
    let n = (64.0 * frac).ceil().max(2.0) as usize;
    let arc: Vec<_> = (0..=n)
        .map(|i| {
            c + egui::Vec2::angled(-std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * frac * i as f32 / n as f32)
                * r
        })
        .collect();
    p.add(Shape::line(arc, Stroke::new(3.0, AMBER)));
    p.text(c, Align2::CENTER_CENTER, crate::spoof::fmt_elapsed(card.secs), FontId::monospace(12.0), INK);

    let info_x = c.x + r + 24.0;
    let info_w = rect.right() - 140.0 - info_x;
    let pid = single_line(ui, &format!("PID  {}", card.pid), FontId::monospace(12.0), INK, 0.0, info_w);
    p.galley(pos2(info_x, rect.center().y - 18.0), pid, INK);
    let exe = single_line(ui, &format!("EXE  {}", card.exe), FontId::monospace(12.0), INK, 0.0, info_w);
    p.galley(pos2(info_x, rect.center().y + 3.0), exe, INK);

    let stop = Rect::from_center_size(pos2(rect.right() - 70.0, rect.center().y), vec2(112.0, 46.0));
    let resp = ui.interact(stop, ui.scope_id().with(("stop", card.id)), Sense::click());
    paint_button(ui, stop, &resp, "STOP", Tone::Danger, true);
    resp.clicked()
}
