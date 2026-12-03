//! A live activity's island: a black capsule on the bar and black glass for
//! its panel, the same in light and dark mode, so every activity reads the
//! same over any wallpaper and beside any other.

use crownbar_integrations::live::wire::Accent;
use crownui::{
    kit::{Theme, ThemeMode},
    prelude::{Color, Shadow, Vector},
};

use super::{Glass, PillState, Stops, chip, opaque, rgb, with_alpha};
use crate::util::contrast::{relative_luminance, to_encoded, to_linear};

const BLACK: Color = rgb(0x00_00_00);
const WHITE: Color = rgb(0xFF_FF_FF);
/// The capsule at rest, under the pointer, and while its panel is open.
const FILL_ALPHAS: [f32; 3] = [0.80, 0.88, 0.94];
/// The black glass behind the panel's rows.
const PANEL_OPACITY: f32 = 0.86;
const SHADOW_ALPHA: f32 = 0.30;
const SHADOW_BLUR: f32 = 6.0;
const SHADOW_DROP: f32 = 1.0;
const RIM_ALPHA: f32 = 0.10;
/// The most light an app-colored capsule gives back in any state, so white
/// ink on it keeps a contrast of 3.5 : 1 or more.
const APP_FILL_MAX_LUMINANCE: f32 = 0.24;
/// How far the bottom of an app-colored capsule goes toward black.
const APP_FILL_SHADE: f32 = 0.22;
/// How far an app-colored capsule goes toward white at rest, under the
/// pointer, and while its panel is open.
const APP_FILL_LIFTS: [f32; 3] = [0.0, 0.08, 0.14];
const APP_FILL_MAX_LIFT: f32 = APP_FILL_LIFTS[2];
/// Halvings in the search for the light an app color keeps.
const DIMMING_SEARCH_STEPS: u32 = 24;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IslandLook {
    fills: [Color; 3],
    pub shadow: Shadow,
    /// The one-pixel light along the capsule's top inside edge.
    pub rim: Color,
    pub glass: Glass,
    /// The theme an island's parts are drawn in: white ink on black.
    pub theme: Theme,
}

impl IslandLook {
    pub fn new(theme: &Theme) -> Self {
        let dark = Theme {
            mode: ThemeMode::Dark,
            ..*theme
        };
        let glass = Glass::new(&dark, PANEL_OPACITY);
        Self {
            fills: FILL_ALPHAS.map(|alpha| with_alpha(BLACK, alpha)),
            shadow: Shadow {
                color: with_alpha(BLACK, SHADOW_ALPHA),
                blur: SHADOW_BLUR,
                offset: Vector::new(0.0, SHADOW_DROP),
            },
            rim: with_alpha(WHITE, RIM_ALPHA),
            theme: glass.rows_theme(&dark),
            glass,
        }
    }

    pub fn fill(&self, state: PillState) -> Color {
        let [rest, hovered, active] = self.fills;
        match state {
            PillState::Rest => rest,
            PillState::Hovered => hovered,
            PillState::Active => active,
        }
    }

    /// The ink of a tint on a capsule in its app's color.
    pub const ON_APP_COLOR: Color = WHITE;

    /// A capsule in an app's `color`: the color, toned down until white ink
    /// reads on it, graded to a slightly darker shade at the bottom.
    pub fn app_fill(color: Color, state: PillState) -> Stops {
        let [rest, hovered, active] = APP_FILL_LIFTS;
        let lift = match state {
            PillState::Rest => rest,
            PillState::Hovered => hovered,
            PillState::Active => active,
        };
        let top = readable_under_white(color).lerp(WHITE, lift);
        Stops {
            start: top,
            end: top.lerp(BLACK, APP_FILL_SHADE),
        }
    }

    /// The ink of an activity's tint over the island; white for none.
    pub fn tint(accent: Accent) -> Color {
        chip::hue(accent).unwrap_or(WHITE)
    }
}

/// `color` with its light scaled down, keeping its hue, until it gives back
/// no more than [`APP_FILL_MAX_LUMINANCE`] also with the largest lift toward
/// white. So white ink reads in every state, and each state stays lighter
/// than the one before.
fn readable_under_white(color: Color) -> Color {
    let color = opaque(color);
    let lifted_luminance = |base: Color| relative_luminance(base.lerp(WHITE, APP_FILL_MAX_LIFT));
    if lifted_luminance(color) <= APP_FILL_MAX_LUMINANCE {
        return color;
    }
    let dimmed = |scale: f32| {
        let dim = |channel: f32| to_encoded(to_linear(channel) * scale);
        Color::new(dim(color.r), dim(color.g), dim(color.b), 1.0)
    };
    let (mut readable, mut too_light) = (0.0_f32, 1.0_f32);
    for _ in 0..DIMMING_SEARCH_STEPS {
        let middle = f32::midpoint(readable, too_light);
        if lifted_luminance(dimmed(middle)) <= APP_FILL_MAX_LUMINANCE {
            readable = middle;
        } else {
            too_light = middle;
        }
    }
    dimmed(readable)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::contrast::contrast_ratio;

    #[test]
    fn white_ink_reads_on_every_app_color_in_every_state() {
        for color in [rgb(0xFF_EB_3B), rgb(0x1D_B9_54), rgb(0xD9_77_57), WHITE] {
            let tops = [PillState::Rest, PillState::Hovered, PillState::Active]
                .map(|state| IslandLook::app_fill(color, state).start);
            for top in tops {
                assert!(contrast_ratio(WHITE, top) >= 3.5, "{color:?} {top:?}");
            }
            let [rest, hovered, active] = tops.map(relative_luminance);
            assert!(rest < hovered && hovered < active, "{color:?}");
        }
    }

    #[test]
    fn a_dark_app_color_is_kept_and_its_bottom_is_darker() {
        let navy = rgb(0x1E_3A_8A);
        let fill = IslandLook::app_fill(navy, PillState::Rest);
        assert_eq!(fill.start.to_rgba8(), navy.to_rgba8());
        assert!(relative_luminance(fill.end) < relative_luminance(fill.start));
    }
}
