//! A live activity's island: a black capsule on the bar and black glass for
//! its panel, the same in light and dark mode, so every activity reads the
//! same over any wallpaper and beside any other.

use crownbar_integrations::live::wire::Accent;
use crownui::{
    kit::{Theme, ThemeMode},
    prelude::{Color, Shadow, Vector},
};

use super::{Glass, PillState, chip, rgb, with_alpha};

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

    /// The ink of an activity's tint over the island; white for none.
    pub fn tint(accent: Accent) -> Color {
        chip::hue(accent).unwrap_or(WHITE)
    }
}
