//! Procedural icon rendering. Each icon is drawn into a square box — the bar's
//! [`ICON_BOX`], or whatever size a panel asks for; the renderer hands us a
//! center point and the box width, we draw vectors into a canvas's draw list
//! through [`Scene`]. Glyphs are Untitled UI's (see [`art`]), except the
//! weather, battery, signal and numerals, which are drawn to their own rules.
//!
//! Several icons accept smoothly-interpolated state floats (∈ [0, 1]) so the
//! widget can spring a value between two extremes (e.g. tiled ↔ floating,
//! battery normal ↔ battery saver) and the icon morphs continuously.

mod art;
mod battery;
mod bluetooth;
mod brightness;
mod caffeine;
mod ethernet;
mod glyph;
mod layout;
mod live;
mod logos;
mod notifications;
mod numerals;
mod orb;
mod rune;
mod screenshare;
mod signal;
mod untitled;
mod volume;
mod weather;
mod wifi;

pub use battery::BAR_HEIGHT as BATTERY_HEIGHT;

use crate::scene::Scene;
use crownui::prelude::Color;
use kurbo::Rect;

use crate::theme::Palette;
use crownbar_widgets::Icon;

pub const ICON_BOX: f32 = 22.0;

/// The bar's battery cell, reading included, from `origin`, its left edge and
/// vertical centre, `height` tall — [`BATTERY_HEIGHT`] give or take the snap
/// to the pixel grid.
pub fn draw_battery(
    scene: &mut Scene<'_>,
    origin: kurbo::Point,
    height: f64,
    state: crownbar_widgets::BatteryState,
    fg: Color,
    p: &Palette,
) {
    battery::draw_bar(scene, origin, height, state, fg, p);
}

/// How much room `icon` takes along a pill. Square for all but the battery,
/// whose accessory grows the glyph as it fades in.
pub fn advance(icon: Icon) -> f32 {
    match icon {
        Icon::Battery(state) => battery::advance(state),
        _ => ICON_BOX,
    }
}

/// Dispatch + draw one icon in the bar's standard [`ICON_BOX`], centered at
/// (cx, cy). `fg` is the foreground stroke/fill color; the icon picks accent
/// colors from it.
pub fn draw(scene: &mut Scene<'_>, icon: Icon, cx: f32, cy: f32, fg: Color, p: &Palette) {
    draw_sized(scene, icon, cx, cy, ICON_BOX, fg, p)
}

/// As [`draw`], in a box of `size` rather than [`ICON_BOX`]. The popup panels
/// draw the same icons smaller than the bar does.
pub fn draw_sized(
    scene: &mut Scene<'_>,
    icon: Icon,
    cx: f32,
    cy: f32,
    size: f32,
    fg: Color,
    p: &Palette,
) {
    let bounds = Rect::new(
        (cx - size * 0.5) as f64,
        (cy - size * 0.5) as f64,
        (cx + size * 0.5) as f64,
        (cy + size * 0.5) as f64,
    );
    draw_in(scene, icon, bounds, fg, p)
}

/// As [`draw`], into an explicit box. Useful where the glyph is not square —
/// the small battery cell on a device row.
pub fn draw_in(scene: &mut Scene<'_>, icon: Icon, bounds: Rect, fg: Color, p: &Palette) {
    match icon {
        Icon::None => {}
        Icon::Wifi(state) => wifi::draw(scene, bounds, fg, state),
        Icon::Bluetooth { on } => bluetooth::draw(scene, bounds, fg, on),
        Icon::Caffeine { on } => caffeine::draw(scene, bounds, fg, on),
        Icon::Volume { level, muted } => volume::draw(scene, bounds, fg, level, muted),
        Icon::Brightness { level } => brightness::draw(scene, bounds, fg, level),
        Icon::Battery(state) => battery::draw(scene, bounds, fg, state),
        Icon::Layout { tiled } => layout::draw(scene, bounds, fg, tiled),
        Icon::Notifications { open, silenced } => {
            notifications::draw(scene, bounds, fg, open, silenced)
        }
        Icon::Weather {
            from,
            to,
            blend,
            night,
        } => weather::draw(scene, bounds, from, to, blend, night, &p.weather),
        Icon::ScreenShare { pulse } => screenshare::draw(scene, bounds, fg, p.danger, pulse),
        Icon::Live {
            glyph,
            accent,
            progress,
            pulse,
        } => live::draw(
            scene,
            bounds,
            live::Look {
                glyph,
                progress,
                pulse,
                fg,
                accent: p.accent(accent),
            },
        ),
        Icon::Signal { strength } => signal::draw(scene, bounds, fg, strength),
        Icon::Rune(r) => rune::draw(scene, bounds, fg, r),
        Icon::Orb { level, phase, mood } => orb::draw(
            scene,
            bounds,
            fg,
            p.accent(crownbar_integrations::live::Accent::Violet),
            level,
            phase,
            mood,
        ),
    }
}

pub(super) fn fade(c: Color, alpha: f32) -> Color {
    Color {
        a: c.a * alpha.clamp(0.0, 1.0),
        ..c
    }
}

pub(super) fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t.clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use crownui::{ext::DrawList, prelude::BLACK};

    use super::*;

    pub(in crate::icons) const BOX: Rect = Rect::new(0.0, 0.0, 22.0, 22.0);
    pub(in crate::icons) const INK: Color = BLACK;

    /// How many commands `draw` records.
    pub(in crate::icons) fn commands_drawn(draw: impl FnOnce(&mut Scene<'_>)) -> usize {
        let mut list = DrawList::new();
        draw(&mut Scene::new(&mut list));
        list.commands().len()
    }
}
