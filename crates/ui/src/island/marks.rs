//! The system marks: the bar's own glyph art, in the island's ink.

use crownplugin_view::Tone;
use crownui::prelude::{AnyView, Color, Styled, View, canvas};

use crate::{icons, scene::Scene, state::Bar};
use crownbar_integrations::live::{Accent, Glyph};
use crownbar_widgets::Icon;

/// How wide a mark is in the chip, and in the panel.
const COMPACT: f32 = 20.0;
const EXPANDED: f32 = 28.0;

pub fn mark(bar: Bar, glyph: Glyph, tone: Tone, tint: Color, compact: bool) -> AnyView {
    let size = match compact {
        true => COMPACT,
        false => EXPANDED,
    };
    canvas(move |runtime, bounds, list| {
        let palette = bar.palette.get(runtime);
        let theme = palette.island.theme;
        let ink = match tone {
            Tone::Neutral => theme.text.primary,
            Tone::Accent => tint,
            Tone::Success => theme.status.success,
            Tone::Warning => theme.status.warning,
            Tone::Danger => theme.status.danger,
        };
        let icon = Icon::Live {
            glyph,
            accent: Accent::Neutral,
            progress: None,
            pulse: 0.0,
        };
        let (x, y) = (bounds.width * 0.5, bounds.height * 0.5);
        icons::draw_sized(&mut Scene::new(list), icon, x, y, size, ink, &palette);
    })
    .size(size)
    .shrink(0.0)
    .boxed()
}
