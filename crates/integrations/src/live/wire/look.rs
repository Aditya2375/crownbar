use serde::{Deserialize, Serialize};

/// The mark drawn at the head of a chip.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "cli", derive(clap::ValueEnum))]
pub enum Glyph {
    #[default]
    Sparkles,
    Stopwatch,
    Timer,
    Music,
    Terminal,
    Download,
    Check,
    Cross,
    Alert,
    Hand,
    Microphone,
    Camera,
    Screen,
    Coffee,
    Call,
    Webcam,
    Mirror,
    ExternalDisplay,
    /// Something ongoing on a linked phone.
    Phone,
    /// Claude's own logo, for Claude Code at work.
    Claude,
}

impl Glyph {
    const ALL: [Self; 20] = [
        Self::Sparkles,
        Self::Stopwatch,
        Self::Timer,
        Self::Music,
        Self::Terminal,
        Self::Download,
        Self::Check,
        Self::Cross,
        Self::Alert,
        Self::Hand,
        Self::Microphone,
        Self::Camera,
        Self::Screen,
        Self::Coffee,
        Self::Call,
        Self::Webcam,
        Self::Mirror,
        Self::ExternalDisplay,
        Self::Phone,
        Self::Claude,
    ];

    /// The name an island's mark calls this glyph by: one of
    /// `crownplugin_view::island::SYSTEM_MARKS`.
    pub const fn mark(self) -> &'static str {
        match self {
            Self::Sparkles => "sparkles",
            Self::Stopwatch => "stopwatch",
            Self::Timer => "timer",
            Self::Music => "music",
            Self::Terminal => "terminal",
            Self::Download => "download",
            Self::Check => "check",
            Self::Cross => "cross",
            Self::Alert => "alert",
            Self::Hand => "hand",
            Self::Microphone => "microphone",
            Self::Camera => "camera",
            Self::Screen => "screen",
            Self::Coffee => "coffee",
            Self::Call => "call",
            Self::Webcam => "webcam",
            Self::Mirror => "mirror",
            Self::ExternalDisplay => "external-display",
            Self::Phone => "phone",
            Self::Claude => "claude",
        }
    }

    pub fn from_mark(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|glyph| glyph.mark() == name)
    }
}

/// The hue a chip is tinted with. The bar resolves it against its palette.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "cli", derive(clap::ValueEnum))]
pub enum Accent {
    #[default]
    Neutral,
    Coral,
    Blue,
    Green,
    Amber,
    Red,
    Violet,
}

impl From<crownplugin_proto::Tint> for Accent {
    fn from(tint: crownplugin_proto::Tint) -> Self {
        use crownplugin_proto::Tint;
        match tint {
            Tint::Neutral => Self::Neutral,
            Tint::Coral => Self::Coral,
            Tint::Blue => Self::Blue,
            Tint::Green => Self::Green,
            Tint::Amber => Self::Amber,
            Tint::Red => Self::Red,
            Tint::Violet => Self::Violet,
        }
    }
}

impl From<crownplugin_proto::Urgency> for Urgency {
    fn from(urgency: crownplugin_proto::Urgency) -> Self {
        match urgency {
            crownplugin_proto::Urgency::Ambient => Self::Ambient,
            crownplugin_proto::Urgency::Active => Self::Active,
            crownplugin_proto::Urgency::Attention => Self::Attention,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_glyph_is_a_system_mark() {
        let marks = crownplugin_proto::island::SYSTEM_MARKS;
        assert_eq!(marks.len(), Glyph::ALL.len());
        for glyph in Glyph::ALL {
            assert!(marks.contains(&glyph.mark()), "{glyph:?}");
            assert_eq!(Glyph::from_mark(glyph.mark()), Some(glyph));
        }
    }
}

/// How much a chip asks for attention. Ordered, so the most urgent wins.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[cfg_attr(feature = "cli", derive(clap::ValueEnum))]
pub enum Urgency {
    Ambient,
    #[default]
    Active,
    Attention,
}
