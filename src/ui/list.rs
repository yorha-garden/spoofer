//! Sidebar pieces: the search field and one game row.

use super::deco;
use super::theme::{self, AMBER, INK};
use crate::catalog::Route;
use eframe::egui::{self, Align2, FontId, Rect, Response, Sense, Shape, Stroke, pos2, vec2};
use egui::text::{LayoutJob, TextFormat, TextWrapping};

pub const ROW_HEIGHT: f32 = 44.0;

/// One line of text, cut with "…" at `max_width`.
pub fn single_line(
    ui: &egui::Ui,
    text: &str,
    font: FontId,
    color: egui::Color32,
    spacing: f32,
    max_width: f32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = LayoutJob::single_section(
        text.to_owned(),
        TextFormat { font_id: font, color, extra_letter_spacing: spacing, ..Default::default() },
    );
    job.wrap = TextWrapping::truncate_at_width(max_width.max(10.0));
    ui.painter().layout_job(job)
}

/// Search field with a magnifier drawn in its left margin.
pub fn search(ui: &mut egui::Ui, query: &mut String) -> Response {
    let resp = ui.add(
        egui::TextEdit::singleline(query)
            .hint_text(theme::caps("Game, app or Xbox ID", 11.0))
            .margin(egui::Margin { left: 30, right: 8, top: 7, bottom: 7 })
            .desired_width(f32::INFINITY),
    );
    let c = pos2(resp.rect.left() + 15.0, resp.rect.center().y - 1.0);
    let stroke = Stroke::new(1.5, INK);
    ui.painter().circle_stroke(c, 5.0, stroke);
    ui.painter().line_segment([c + vec2(3.6, 3.6), c + vec2(7.5, 7.5)], stroke);
    resp
}

/// A game row: diamond marker, name in spaced capitals, availability or ID beneath.
/// Selection grows an amber bar from the left and fills the diamond.
pub fn row(ui: &mut egui::Ui, game: &crate::catalog::Game, selected: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), Sense::click());
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    let ctx = ui.ctx();
    let sel = ctx.animate_bool_with_time(resp.id.with("sel"), selected, 0.18);
    let hov = ctx.animate_bool_with_time(resp.id.with("hov"), resp.hovered(), 0.12);
    let p = ui.painter();

    if hov > 0.0 {
        p.rect_filled(rect, 0.0, INK.gamma_multiply(0.06 * hov));
    }
    if sel > 0.0 {
        let eased = 1.0 - (1.0 - sel).powi(3);
        let bar = Rect::from_min_size(rect.min, vec2(rect.width() * eased, rect.height()));
        p.rect_filled(bar, 0.0, AMBER.gamma_multiply(0.32));
        p.rect_filled(Rect::from_min_size(rect.min, vec2(3.0, rect.height())), 0.0, AMBER.gamma_multiply(sel));
    }

    let d = pos2(rect.left() + 20.0, rect.center().y);
    let s = 6.0 + 1.5 * hov.max(sel);
    let diamond = vec![d + vec2(0.0, -s), d + vec2(s, 0.0), d + vec2(0.0, s), d + vec2(-s, 0.0)];
    p.add(Shape::convex_polygon(
        diamond,
        deco::lerp_color(egui::Color32::TRANSPARENT, AMBER, sel),
        Stroke::new(1.2, INK),
    ));

    let left = rect.left() + 40.0;
    let width = rect.right() - left - 8.0;
    let title = single_line(ui, &game.name.to_uppercase(), theme::display(12.5), INK, 1.6, width);
    p.galley(pos2(left, rect.top() + 6.0), title, INK);
    p.text(
        pos2(left, rect.bottom() - 7.0),
        Align2::LEFT_BOTTOM,
        match game.route() {
            Route::Desktop => format!("APP ID  {}", game.id),
            Route::SteamId(id) => format!("STEAM ID  {id}"),
            Route::Registered => "XBOX  /  REGISTERED GAMES".into(),
        },
        FontId::monospace(10.0),
        theme::hairline(0.7),
    );
    resp
}
