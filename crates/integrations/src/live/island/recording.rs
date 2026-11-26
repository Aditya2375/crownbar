//! Something recording or watching the screen: a beating red dot and a clock
//! on the chip, and a round stop button on the panel.

use crownplugin_proto::{
    Node,
    island::{IslandNode, Region, RoundButtonSize, TextRole},
};
use crownplugin_view::{Align, Style, Tone};

use super::{Island, parts};
use crate::live::{Activity, Control};

fn dot() -> Node {
    Node::Island(IslandNode::Dot {
        tone: Tone::Danger,
        pulse: true,
    })
}

pub fn recording(activity: &Activity) -> Island {
    let mut island = Island::new(activity);
    let clock = |role: Option<TextRole>| {
        let style = role
            .map(Style::Role)
            .into_iter()
            .chain([Style::Tinted])
            .collect();
        parts::caption(&activity.caption, style)
    };
    let regions = &mut island.regions;
    regions.set(Region::CompactLeading, Some(dot()));
    regions.set(Region::CompactTrailing, clock(None));
    regions.set(Region::Minimal, Some(dot()));
    let mut lead = vec![dot()];
    lead.extend(clock(Some(TextRole::Title)));
    regions.set(
        Region::ExpandedLeading,
        Some(parts::column(
            vec![
                parts::row(lead),
                parts::role(TextRole::Title, activity.title.as_ref()),
                parts::role(TextRole::Subtitle, activity.headline.as_ref()),
            ],
            Align::Start,
        )),
    );
    regions.set(
        Region::ExpandedTrailing,
        parts::control(
            activity,
            Control::Stop,
            "square",
            Tone::Danger,
            RoundButtonSize::Large,
        ),
    );
    island
}
