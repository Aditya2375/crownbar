//! A track playing: its artwork as the logo and live audio bars on the chip,
//! and the title, a scrubber and the transport on the panel.

use std::time::Duration;

use crownplugin_proto::{
    Node,
    island::{IslandNode, Region, RoundButtonSize, TextRole},
};
use crownplugin_view::{Align, Justify, Style, Tone};

use super::{Island, parts};
use crate::live::{Activity, Control, Glyph};

/// What the panel tells of the track.
pub struct NowPlaying<'a> {
    pub title: &'a str,
    pub artist: &'a str,
    /// A local file, already checked to exist.
    pub art: Option<&'a str>,
    pub playing: bool,
    pub length: Option<Duration>,
}

pub fn media(activity: &Activity, track: &NowPlaying<'_>) -> Island {
    let mut island = Island::new(activity);
    let cover = || match track.art {
        Some(src) => Node::Island(IslandNode::Artwork {
            src: src.to_owned(),
        }),
        None => parts::mark(Glyph::Music, Tone::Accent),
    };
    let bars = || {
        track
            .playing
            .then_some(Node::Island(IslandNode::Bars { tone: Tone::Accent }))
    };
    let regions = &mut island.regions;
    regions.set(Region::CompactLeading, Some(cover()));
    regions.set(Region::CompactTrailing, bars());
    regions.set(Region::Minimal, Some(cover()));

    regions.set(Region::ExpandedLeading, Some(cover()));
    let title = match track.title.is_empty() {
        true => activity.title.as_ref(),
        false => track.title,
    };
    let mut center = vec![parts::role(TextRole::Title, title)];
    if !track.artist.is_empty() {
        center.push(parts::role(TextRole::Subtitle, track.artist));
    }
    regions.set(
        Region::ExpandedCenter,
        Some(parts::column(center, Align::Start)),
    );
    regions.set(Region::ExpandedTrailing, bars());

    let transport = |control: Control, icon: &str| {
        parts::control(
            activity,
            control,
            icon,
            Tone::Neutral,
            RoundButtonSize::Large,
        )
    };
    let buttons: Vec<Node> = [
        transport(Control::Previous, "skip-back"),
        transport(
            Control::PlayPause,
            match track.playing {
                true => "pause",
                false => "play",
            },
        ),
        transport(Control::Next, "skip-forward"),
    ]
    .into_iter()
    .flatten()
    .collect();
    let mut bottom = Vec::new();
    if let (Some(length), Some(progress)) = (track.length, activity.progress) {
        bottom.push(parts::scrubber(progress, length));
    }
    bottom.push(Node::HStack {
        style: vec![
            Style::Gap(parts::GAP * 2.0),
            Style::Items(Align::Center),
            Style::Justify(Justify::Center),
        ],
        children: buttons,
    });
    regions.set(
        Region::ExpandedBottom,
        Some(Node::VStack {
            style: vec![Style::Gap(parts::GAP)],
            children: bottom,
        }),
    );
    island
}
