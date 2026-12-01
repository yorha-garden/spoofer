//! YoRHa palette, fonts and widget visuals.
//!
//! Colours mirror launcher/palette.sh (light mode). Fonts are the ones the rest of
//! the YoRHa desktop uses, read from the system at runtime rather than bundled:
//! Avenir Next for text, Cascadia Code (then SF Mono, then Menlo) for monospace.
//! Anything missing falls back to egui's built-in fonts.

use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, RichText, Stroke};
use std::sync::Arc;

pub const BONE: Color32 = Color32::from_rgb(0xCA, 0xC5, 0xB0);
pub const BONE_RAISED: Color32 = Color32::from_rgb(0xD6, 0xD2, 0xC1);
pub const BONE_RECESSED: Color32 = Color32::from_rgb(0xB5, 0xB0, 0x9A);
pub const INK: Color32 = Color32::from_rgb(0x4A, 0x47, 0x41);
pub const AMBER: Color32 = Color32::from_rgb(0xBC, 0x9A, 0x5A);
pub const ALERT: Color32 = Color32::from_rgb(0xBB, 0x3B, 0x36);
pub const BRIGHT: Color32 = Color32::from_rgb(0xEF, 0xEB, 0xDB);

/// Faint ink for grids and rules drawn over the bone field.
pub fn hairline(alpha: f32) -> Color32 {
    INK.gamma_multiply(alpha)
}

const DISPLAY: &str = "display";

/// Letter-spaced heading font (Avenir Next Demi Bold when available).
pub fn display(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(DISPLAY.into()))
}

/// Uppercase, letter-spaced label in the display face.
pub fn caps(text: &str, size: f32) -> RichText {
    RichText::new(text.to_uppercase()).font(display(size)).extra_letter_spacing(size * 0.22)
}

pub fn mono(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text.into()).font(FontId::monospace(size))
}

/// Read one face of a system font file, if it exists.
fn system_face(path: &str, index: u32) -> Option<FontData> {
    let path = path.replacen('~', &std::env::var("HOME").unwrap_or_default(), 1);
    let bytes = std::fs::read(path).ok()?;
    Some(FontData::from_blob(Arc::new(bytes), index))
}

fn fonts() -> FontDefinitions {
    let mut defs = FontDefinitions::default();
    let mut put = |name: &str, family: FontFamily, data: Option<FontData>| {
        if let Some(data) = data {
            defs.font_data.insert(name.into(), Arc::new(data));
            defs.families.entry(family).or_default().insert(0, name.into());
        }
    };
    const AVENIR: &str = "/System/Library/Fonts/Avenir Next.ttc";
    // Face indices inside Avenir Next.ttc: 7 Regular, 2 Demi Bold.
    put("avenir", FontFamily::Proportional, system_face(AVENIR, 7));
    // Monospace: the last one inserted wins, so go from weakest to strongest choice.
    put("menlo", FontFamily::Monospace, system_face("/System/Library/Fonts/Menlo.ttc", 0));
    put("sf-mono", FontFamily::Monospace, system_face("/System/Library/Fonts/SFNSMono.ttf", 0));
    put("cascadia", FontFamily::Monospace, system_face("~/Library/Fonts/CascadiaCode-Regular.otf", 0));

    let mut display = Vec::new();
    if let Some(data) = system_face(AVENIR, 2) {
        defs.font_data.insert("avenir-demi".into(), Arc::new(data));
        display.push("avenir-demi".to_string());
    }
    display.extend(defs.families[&FontFamily::Proportional].iter().cloned());
    defs.families.insert(FontFamily::Name(DISPLAY.into()), display);
    defs
}

pub fn apply(ctx: &egui::Context) {
    ctx.set_fonts(fonts());

    let mut v = egui::Visuals::light();
    v.panel_fill = BONE;
    v.window_fill = BONE;
    v.extreme_bg_color = BONE_RAISED;
    v.faint_bg_color = BONE_RAISED;
    v.override_text_color = Some(INK);
    v.selection.bg_fill = AMBER.gamma_multiply(0.45);
    v.selection.stroke = Stroke::new(1.0, INK);
    v.hyperlink_color = AMBER;
    v.window_stroke = Stroke::new(1.0, hairline(0.4));
    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = CornerRadius::ZERO;
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, hairline(0.35));
    v.widgets.inactive.bg_fill = BONE_RAISED;
    v.widgets.inactive.weak_bg_fill = BONE_RAISED;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, hairline(0.45));
    v.widgets.hovered.bg_fill = AMBER.gamma_multiply(0.25);
    v.widgets.hovered.weak_bg_fill = AMBER.gamma_multiply(0.25);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, INK);
    v.widgets.active.bg_fill = AMBER.gamma_multiply(0.5);
    v.widgets.active.weak_bg_fill = AMBER.gamma_multiply(0.5);
    v.window_corner_radius = CornerRadius::ZERO;
    v.menu_corner_radius = CornerRadius::ZERO;
    // Pin light mode so eframe does not swap in its own dark visuals.
    ctx.set_theme(egui::Theme::Light);
    ctx.set_visuals_of(egui::Theme::Light, v);
}
