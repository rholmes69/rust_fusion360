//! Colour themes for the window chrome (panels, menus, buttons) and the 3D viewport background.
//! The choice is saved in the user's settings as `theme` (one of the ids in [`THEMES`]).
//!
//! The viewport stays fairly dark in every theme, because the sketch overlay, the view cube and
//! the HUD text are drawn in light colours on top of it.

use eframe::egui::{self, Color32, CornerRadius, Stroke, Visuals};
use std::sync::atomic::{AtomicBool, Ordering};

pub const DEFAULT: &str = "formforge_dark";

/// (id saved in settings, name shown in View > Theme)
pub const THEMES: [(&str, &str); 6] = [
    ("formforge_dark", "FormForge Dark"),
    ("windows", "Windows 11"),
    ("linux", "Linux (Ubuntu)"),
    ("dracula", "Dracula"),
    ("nord", "Nord"),
    ("solarized_light", "Solarized Light"),
];

static LIGHT: AtomicBool = AtomicBool::new(false);

struct Palette {
    light: bool,
    /// Side panels and menus bar.
    panel: Color32,
    /// Windows, menus and pop-ups.
    window: Color32,
    /// Text boxes and scroll areas.
    extreme: Color32,
    /// Striped rows.
    faint: Color32,
    text: Color32,
    strong: Color32,
    /// Buttons at rest, hovered and pressed.
    widget: Color32,
    hovered: Color32,
    border: Color32,
    accent: Color32,
    /// Text on top of the accent colour.
    on_accent: Color32,
    corner: u8,
    /// 3D viewport background (linear 0..1).
    viewport: [f32; 3],
}

fn hex(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

fn palette(id: &str) -> Option<Palette> {
    Some(match id {
        "windows" => Palette {
            light: true,
            panel: hex(0xF3F3F3),
            window: hex(0xFBFBFB),
            extreme: hex(0xFFFFFF),
            faint: hex(0xEDEDED),
            text: hex(0x1B1B1B),
            strong: hex(0x000000),
            widget: hex(0xFDFDFD),
            hovered: hex(0xE8EEF7),
            border: hex(0xD5D5D5),
            accent: hex(0x0067C0),
            on_accent: Color32::WHITE,
            corner: 4,
            viewport: [0.30, 0.325, 0.36],
        },
        "linux" => Palette {
            light: false,
            panel: hex(0x2C2C2C),
            window: hex(0x303030),
            extreme: hex(0x1E1E1E),
            faint: hex(0x353535),
            text: hex(0xE6E6E6),
            strong: hex(0xFFFFFF),
            widget: hex(0x3D3D3D),
            hovered: hex(0x4A4A4A),
            border: hex(0x484848),
            accent: hex(0xE95420),
            on_accent: Color32::WHITE,
            corner: 6,
            viewport: [0.205, 0.195, 0.19],
        },
        "dracula" => Palette {
            light: false,
            panel: hex(0x21222C),
            window: hex(0x282A36),
            extreme: hex(0x191A21),
            faint: hex(0x2C2E3B),
            text: hex(0xF8F8F2),
            strong: hex(0xFFFFFF),
            widget: hex(0x44475A),
            hovered: hex(0x565A73),
            border: hex(0x44475A),
            accent: hex(0xBD93F9),
            on_accent: hex(0x282A36),
            corner: 4,
            viewport: [0.157, 0.165, 0.212],
        },
        "nord" => Palette {
            light: false,
            panel: hex(0x2E3440),
            window: hex(0x3B4252),
            extreme: hex(0x272C36),
            faint: hex(0x353C4A),
            text: hex(0xD8DEE9),
            strong: hex(0xECEFF4),
            widget: hex(0x434C5E),
            hovered: hex(0x4C566A),
            border: hex(0x4C566A),
            accent: hex(0x88C0D0),
            on_accent: hex(0x2E3440),
            corner: 4,
            viewport: [0.231, 0.259, 0.322],
        },
        "solarized_light" => Palette {
            light: true,
            panel: hex(0xEEE8D5),
            window: hex(0xFDF6E3),
            extreme: hex(0xFDF6E3),
            faint: hex(0xE6DFCB),
            text: hex(0x586E75),
            strong: hex(0x073642),
            widget: hex(0xF5EFDC),
            hovered: hex(0xE4DDC8),
            border: hex(0xD3CBB4),
            accent: hex(0x268BD2),
            on_accent: Color32::WHITE,
            corner: 3,
            viewport: [0.027, 0.212, 0.259],
        },
        _ => return None,
    })
}

/// The id if it is a known theme, otherwise the default.
pub fn known(id: &str) -> &str {
    THEMES.iter().map(|(k, _)| *k).find(|k| *k == id).unwrap_or(DEFAULT)
}

pub fn visuals(id: &str) -> Visuals {
    let Some(p) = palette(id) else { return Visuals::dark() };
    let mut v = if p.light { Visuals::light() } else { Visuals::dark() };
    v.panel_fill = p.panel;
    v.window_fill = p.window;
    v.extreme_bg_color = p.extreme;
    v.faint_bg_color = p.faint;
    v.code_bg_color = p.faint;
    v.window_stroke = Stroke::new(1.0_f32, p.border);
    v.hyperlink_color = p.accent;
    v.selection.bg_fill = p.accent;
    v.selection.stroke = Stroke::new(1.0_f32, p.on_accent);
    let r = CornerRadius::same(p.corner);
    v.window_corner_radius = CornerRadius::same(p.corner + 2);
    v.menu_corner_radius = r;
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.window;
    w.noninteractive.weak_bg_fill = p.window;
    w.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border);
    w.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text);
    w.inactive.bg_fill = p.widget;
    w.inactive.weak_bg_fill = p.widget;
    w.inactive.bg_stroke = Stroke::new(1.0_f32, p.border);
    w.inactive.fg_stroke = Stroke::new(1.0_f32, p.text);
    w.hovered.bg_fill = p.hovered;
    w.hovered.weak_bg_fill = p.hovered;
    w.hovered.bg_stroke = Stroke::new(1.0_f32, p.accent);
    w.hovered.fg_stroke = Stroke::new(1.5_f32, p.strong);
    // egui uses the active text colour as its "strong" text colour (headings, highlighted
    // buttons), so it must contrast with the panels, not with the accent.
    w.active.bg_fill = p.hovered;
    w.active.weak_bg_fill = p.hovered;
    w.active.bg_stroke = Stroke::new(1.5_f32, p.accent);
    w.active.fg_stroke = Stroke::new(2.0_f32, p.strong);
    w.open.bg_fill = p.hovered;
    w.open.weak_bg_fill = p.hovered;
    w.open.bg_stroke = Stroke::new(1.0_f32, p.border);
    w.open.fg_stroke = Stroke::new(1.0_f32, p.strong);
    for s in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
        s.corner_radius = r;
    }
    v
}

/// The 3D viewport's background colour for a theme.
pub fn viewport_bg(id: &str) -> [f32; 3] {
    palette(id).map(|p| p.viewport).unwrap_or([0.235, 0.245, 0.27])
}

/// Applies a theme to the whole window and remembers whether it is light.
pub fn apply(ctx: &egui::Context, id: &str) {
    let v = visuals(id);
    let light = !v.dark_mode;
    LIGHT.store(light, Ordering::Relaxed);
    let t = if light { egui::Theme::Light } else { egui::Theme::Dark };
    ctx.set_visuals_of(t, v);
    ctx.set_theme(t);
}

/// A status colour (green "ok", red "error", ...) made readable on the current theme: the
/// bright colours chosen for dark panels are darkened on light ones.
pub fn ink(r: u8, g: u8, b: u8) -> Color32 {
    if LIGHT.load(Ordering::Relaxed) {
        let d = |c: u8| (c as f32 * 0.6) as u8;
        Color32::from_rgb(d(r), d(g), d(b))
    } else {
        Color32::from_rgb(r, g, b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_theme_has_a_palette_and_readable_text() {
        for (id, _) in THEMES {
            let v = visuals(id);
            let bg = v.panel_fill;
            let fg = v.widgets.noninteractive.fg_stroke.color;
            let lum = |c: Color32| 0.2126 * c.r() as f32 + 0.7152 * c.g() as f32 + 0.0722 * c.b() as f32;
            assert!((lum(bg) - lum(fg)).abs() > 90.0, "{id}: text too close to the panel colour");
            assert!((lum(bg) - lum(v.strong_text_color())).abs() > 120.0, "{id}: headings too close to the panel colour");
            assert_eq!(v.dark_mode, lum(bg) < 128.0, "{id}: dark_mode doesn't match the panel colour");
            if id != DEFAULT {
                assert!(palette(id).is_some(), "{id} has no palette");
            }
            let bgv = viewport_bg(id);
            assert!(bgv.iter().all(|c| *c < 0.4), "{id}: the viewport must stay dark for the overlays");
        }
        assert_eq!(known("nord"), "nord");
        assert_eq!(known("no-such-theme"), DEFAULT);
    }
}
