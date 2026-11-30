//! The island of an activity that brings none: its app's icon or its glyph
//! as the logo, its headline and running caption on the chip, and its title,
//! details and controls on the panel.

use crownplugin_proto::{Node, island::Region, island::TextRole};
use crownplugin_view::{Align, Style, Tone};

use super::{Island, parts};
use crate::live::Activity;

pub fn derive(activity: &Activity) -> Island {
    let mut island = Island::new(activity);
    let regions = &mut island.regions;
    let mark = || parts::logo(activity, activity.glyph);
    let ring = || {
        activity
            .progress
            .map(|progress| parts::ring(progress, Tone::Accent))
    };
    let clock = |style: Vec<Style>| parts::caption(&activity.caption, style);

    regions.set(Region::CompactLeading, Some(mark()));
    let trailing: Vec<Node> = [
        (!activity.headline.is_empty())
            .then(|| parts::text(activity.headline.as_ref(), Vec::new())),
        clock(vec![Style::Tinted]),
        ring().filter(|_| activity.caption.is_empty()),
    ]
    .into_iter()
    .flatten()
    .collect();
    if !trailing.is_empty() {
        regions.set(Region::CompactTrailing, Some(parts::row(trailing)));
    }
    regions.set(Region::Minimal, Some(ring().unwrap_or_else(mark)));

    regions.set(Region::ExpandedLeading, Some(mark()));
    let mut center = vec![parts::role(TextRole::Title, activity.title.as_ref())];
    if !activity.headline.is_empty() && activity.headline != activity.title {
        center.push(parts::role(TextRole::Subtitle, activity.headline.as_ref()));
    }
    regions.set(
        Region::ExpandedCenter,
        Some(parts::column(center, Align::Start)),
    );
    let trailing = clock(vec![Style::Role(TextRole::Display), Style::Tinted]).or_else(ring);
    regions.set(Region::ExpandedTrailing, trailing);
    regions.set(Region::ExpandedBottom, bottom(activity));
    island
}

/// The details as label–value lines, then the controls in a row.
fn bottom(activity: &Activity) -> Option<Node> {
    let mut lines: Vec<Node> = activity
        .details
        .iter()
        .map(|detail| {
            parts::row(vec![
                parts::role(TextRole::Caption, detail.label.as_ref()),
                Node::Spacer,
                parts::role(TextRole::Subtitle, detail.value.as_ref()),
            ])
        })
        .collect();
    if let (true, Some(progress)) = (activity.seekable, activity.progress)
        && let crate::live::Progress::Filling { span, .. } = progress
    {
        lines.push(parts::scrubber(progress, span));
    }
    let buttons = parts::controls(activity);
    if !buttons.is_empty() {
        lines.push(Node::HStack {
            style: vec![
                Style::Gap(parts::GAP),
                Style::Items(Align::Center),
                Style::Justify(crownplugin_view::Justify::Center),
            ],
            children: buttons,
        });
    }
    (!lines.is_empty()).then(|| Node::VStack {
        style: vec![Style::Gap(parts::GAP)],
        children: lines,
    })
}

#[cfg(test)]
mod tests {
    use std::{sync::Arc, time::Instant};

    use crownplugin_proto::{
        NodeId,
        island::{IslandNode, validate},
    };

    use super::*;
    use crate::live::{ActivityKey, Caption, Control, Glyph, Origin};

    fn stopwatch() -> Activity {
        let key = ActivityKey {
            origin: Origin::Stopwatch,
            id: Arc::from("stopwatch"),
        };
        Activity::new(key, Glyph::Stopwatch, "Stopwatch")
            .caption(Caption::Since(Instant::now()))
            .detail("Lap 1", "0:30")
            .controls([Control::Pause, Control::Lap, Control::Reset])
    }

    #[test]
    fn a_derived_island_keeps_to_the_design_language() {
        let island = derive(&stopwatch());
        for (region, node) in island.regions.iter() {
            assert_eq!(validate(region, node), Ok(()), "{region:?}");
        }
        assert!(island.has_panel());
    }

    #[test]
    fn a_button_is_its_control_s_place() {
        let island = derive(&stopwatch());
        let mut ids = Vec::new();
        if let Some(bottom) = island.regions.get(Region::ExpandedBottom) {
            collect(bottom, &mut ids);
        }
        assert_eq!(ids, [NodeId(0), NodeId(1), NodeId(2)]);
    }

    #[test]
    fn deriving_twice_gives_the_same_island() {
        let activity = stopwatch();
        assert_eq!(derive(&activity), derive(&activity));
    }

    fn collect(node: &Node, ids: &mut Vec<NodeId>) {
        if let Node::Island(IslandNode::RoundButton { id, .. }) = node {
            ids.push(*id);
        }
        node.children().iter().for_each(|child| collect(child, ids));
    }
}
