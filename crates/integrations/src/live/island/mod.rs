//! An activity as an island, after Apple's Dynamic Island: a chip in the bar
//! (compact, or minimal when the bar is crowded) and a panel behind it
//! (expanded), each made of regions drawn from crownplugin's island parts.
//!
//! Plugins send their own regions. The bar's own sources build theirs here,
//! from the same parts, so every chip keeps one look. An activity that brings
//! no island gets one [`derive`]d from its glyph, caption and controls.
//!
//! A button's node id is its control's place in [`Activity::controls`], so a
//! press is that control. A scrubber's change is a seek.

mod derive;
mod media;
pub mod parts;
mod recording;
mod timer;

use crownplugin_proto::{Alert, Regions};

pub use derive::derive;
pub use media::{NowPlaying, media};
pub use recording::recording;
pub use timer::countdown;

use crate::live::{Accent, Activity};

#[derive(Clone, Debug, PartialEq)]
pub struct Island {
    pub tint: Accent,
    pub regions: Regions,
    /// A request to open the panel by itself; see
    /// [`crownplugin_proto::Alert`].
    pub alert: Option<Alert>,
}

impl Island {
    pub fn new(activity: &Activity) -> Self {
        Self {
            tint: activity.accent,
            regions: Regions::default(),
            alert: None,
        }
    }

    pub fn has_panel(&self) -> bool {
        self.regions.has_panel()
    }
}

/// How a chip shows its activity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Presentation {
    Compact,
    /// One mark, when the bar is crowded.
    Minimal,
}

#[cfg(test)]
mod tests {
    use std::{
        sync::Arc,
        time::{Duration, Instant},
    };

    use crownplugin_proto::island::validate;

    use super::*;
    use crate::live::{ActivityKey, Caption, Control, Glyph, Origin, Progress};

    fn activity(origin: Origin, glyph: Glyph, controls: &[Control]) -> Activity {
        let key = ActivityKey {
            origin,
            id: Arc::from("x"),
        };
        let now = Instant::now();
        Activity::new(key, glyph, "Title")
            .headline("Headline")
            .caption(Caption::Until(now + Duration::from_secs(22)))
            .progress(Some(Progress::Draining {
                until: now + Duration::from_secs(22),
                span: Duration::from_secs(60),
            }))
            .controls(controls.iter().copied())
    }

    fn keeps_to_the_language(island: &Island) {
        for (region, node) in island.regions.iter() {
            assert_eq!(validate(region, node), Ok(()), "{region:?}");
        }
    }

    #[test]
    fn the_bar_s_own_islands_keep_to_the_design_language() {
        let timer = activity(
            Origin::Timer,
            Glyph::Timer,
            &[Control::Pause, Control::Extend, Control::Cancel],
        );
        keeps_to_the_language(&countdown(&timer));
        let cast = activity(Origin::Screencast, Glyph::Screen, &[Control::Stop]);
        keeps_to_the_language(&recording(&cast));
        let track = activity(
            Origin::Media,
            Glyph::Music,
            &[Control::Previous, Control::PlayPause, Control::Next],
        );
        let playing = NowPlaying {
            title: "The Move",
            artist: "Space Rangers",
            art: None,
            playing: true,
            length: Some(Duration::from_secs(188)),
        };
        let island = media(&track, &playing);
        keeps_to_the_language(&island);
        assert!(island.has_panel());
    }
}
