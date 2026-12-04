//! How the bar meets the desktop.
//!
//! A bar docked to a screen edge has no background: the widgets sit directly
//! on the desktop. A floating bar is held off the screen edge and is drawn as
//! a rounded body of its own.

use crownui::{
    ext::{DrawList, Paint},
    prelude::{Color, CornerRadii, Point, Rect, Size},
};

use crownbar_config::BarConfig;

/// What the bar's background is drawn as.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ground {
    /// Docked to a screen edge, with no background.
    Docked,
    /// Clear of every edge, with corners of this radius.
    Floating { radius: f32 },
}

impl Ground {
    pub fn of(config: &BarConfig) -> Self {
        config
            .radius
            .map_or(Self::Docked, |radius| Self::Floating { radius })
    }

    /// How much of the ground's color lies under the middle of the bar, where
    /// its glyphs are.
    pub fn strength_at_glyphs(self) -> f32 {
        match self {
            Self::Floating { .. } => 1.0,
            Self::Docked => 0.0,
        }
    }
}

/// The bar's background: a floating body filling `size`, or nothing when the
/// bar is docked.
pub fn paint(list: &mut DrawList, size: Size, color: Color, ground: Ground) {
    let Ground::Floating { radius } = ground else {
        return;
    };
    if color.a <= 0.0 || size.width <= 0.0 || size.height <= 0.0 {
        return;
    }
    list.fill(
        Rect::new(Point::new(0.0, 0.0), size),
        CornerRadii::uniform(radius.min(size.height / 2.0)),
        Paint::solid(color),
    );
}
