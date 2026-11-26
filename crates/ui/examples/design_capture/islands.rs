//! Live activities the way plugins would draw them, after the Dynamic Island:
//! an incoming call, a transfer, directions, a low battery and a handoff.
//! Each is only regions of island parts; the bar draws the rest.

use std::sync::Arc;

use crownbar_integrations::live::{
    Accent, Activity, ActivityKey, Board, Glyph, Island, LiveState, Origin, Urgency,
};
use crownplugin_proto::{
    Node, NodeId, Regions,
    island::{IslandNode, Meter, Region, RoundButtonSize},
};
use crownplugin_view::{Align, ButtonVariant, Justify, Style, Tone, island::TextRole};

fn text(role: TextRole, words: &str) -> Node {
    Node::Text {
        style: vec![Style::Role(role), Style::Truncate],
        text: words.into(),
    }
}

fn tinted(role: TextRole, words: &str) -> Node {
    Node::Text {
        style: vec![Style::Role(role), Style::Tinted],
        text: words.into(),
    }
}

fn row(children: Vec<Node>) -> Node {
    Node::HStack {
        style: vec![Style::Gap(8.0), Style::Items(Align::Center)],
        children,
    }
}

fn column(children: Vec<Node>) -> Node {
    Node::VStack {
        style: vec![Style::Justify(Justify::Center)],
        children,
    }
}

fn part(node: IslandNode) -> Node {
    Node::Island(node)
}

fn icon(name: &str, tone: Tone) -> Node {
    part(IslandNode::Mark {
        name: name.into(),
        tone,
    })
}

fn round(id: u32, icon: &str, tone: Tone, size: RoundButtonSize) -> Node {
    part(IslandNode::RoundButton {
        id: NodeId(id),
        icon: icon.into(),
        tone,
        size,
        selected: false,
    })
}

fn activity(id: &str, title: &str, tint: Accent, urgency: Urgency, regions: Regions) -> Activity {
    let key = ActivityKey {
        origin: Origin::Plugin,
        id: Arc::from(id),
    };
    let base = Activity::new(key, Glyph::Sparkles, title)
        .accent(tint)
        .urgency(urgency);
    let island = Island {
        tint,
        regions,
        alert: None,
    };
    base.island(island)
}

fn regions(slots: impl IntoIterator<Item = (Region, Node)>) -> Regions {
    let mut regions = Regions::default();
    for (region, node) in slots {
        regions.set(region, Some(node));
    }
    regions
}

/// "iPhone · Tim Cook", declined or answered from the panel. It raises no
/// alert here: the capture opens its panel itself.
pub fn incoming_call() -> Activity {
    let avatar = || {
        part(IslandNode::Avatar {
            src: None,
            initials: "TC".into(),
        })
    };
    activity(
        "call",
        "Tim Cook",
        Accent::Green,
        Urgency::Attention,
        regions([
            (Region::CompactLeading, avatar()),
            (Region::CompactTrailing, icon("call", Tone::Success)),
            (Region::Minimal, icon("call", Tone::Success)),
            (Region::ExpandedLeading, avatar()),
            (
                Region::ExpandedCenter,
                column(vec![
                    text(TextRole::Caption, "iPhone"),
                    text(TextRole::Title, "Tim Cook"),
                ]),
            ),
            (
                Region::ExpandedTrailing,
                row(vec![
                    round(0, "phone-off", Tone::Danger, RoundButtonSize::Large),
                    round(1, "phone", Tone::Success, RoundButtonSize::Large),
                ]),
            ),
        ]),
    )
}

/// A file arriving from a phone, its ring filling, with a stop button.
pub fn transfer() -> Activity {
    let ring = || {
        part(IslandNode::Ring {
            meter: Meter::Fixed(0.62),
            tone: Tone::Accent,
        })
    };
    activity(
        "airdrop",
        "Transfer",
        Accent::Blue,
        Urgency::Active,
        regions([
            (Region::CompactLeading, icon("download", Tone::Accent)),
            (Region::CompactTrailing, ring()),
            (Region::Minimal, ring()),
            (Region::ExpandedLeading, icon("download", Tone::Accent)),
            (
                Region::ExpandedCenter,
                column(vec![
                    text(TextRole::Title, "Photo from Chi"),
                    text(TextRole::Subtitle, "1 photo · 4.2 MB"),
                ]),
            ),
            (
                Region::ExpandedTrailing,
                Node::ZStack {
                    style: Vec::new(),
                    children: vec![
                        ring(),
                        Node::HStack {
                            style: vec![
                                Style::Items(Align::Center),
                                Style::Justify(Justify::Center),
                            ],
                            children: vec![round(
                                0,
                                "square",
                                Tone::Accent,
                                RoundButtonSize::Regular,
                            )],
                        },
                    ],
                },
            ),
        ]),
    )
}

/// The next turn: its arrow, how far, and the road.
pub fn directions() -> Activity {
    let turn = || icon("corner-up-right", Tone::Neutral);
    activity(
        "directions",
        "Directions",
        Accent::Blue,
        Urgency::Active,
        regions([
            (Region::CompactLeading, turn()),
            (Region::CompactTrailing, tinted(TextRole::Subtitle, "90 ft")),
            (Region::Minimal, turn()),
            (Region::ExpandedLeading, turn()),
            (
                Region::ExpandedCenter,
                column(vec![
                    text(TextRole::Title, "North"),
                    text(TextRole::Subtitle, "San Francisco"),
                ]),
            ),
            (Region::ExpandedTrailing, tinted(TextRole::Display, "90 ft")),
        ]),
    )
}

/// A battery running low, in the danger tint.
pub fn low_battery() -> Activity {
    activity(
        "battery",
        "Low Battery",
        Accent::Red,
        Urgency::Attention,
        regions([
            (
                Region::CompactLeading,
                text(TextRole::Subtitle, "Low Battery"),
            ),
            (Region::CompactTrailing, tinted(TextRole::Subtitle, "20%")),
            (Region::Minimal, icon("battery-low", Tone::Danger)),
            (Region::ExpandedLeading, icon("battery-low", Tone::Danger)),
            (
                Region::ExpandedCenter,
                column(vec![
                    text(TextRole::Title, "Low Battery"),
                    text(TextRole::Subtitle, "Plug in soon"),
                ]),
            ),
            (Region::ExpandedTrailing, tinted(TextRole::Display, "20%")),
        ]),
    )
}

/// Headphones moved to another device, with a way back.
pub fn handoff() -> Activity {
    activity(
        "handoff",
        "Moved to iPhone",
        Accent::Neutral,
        Urgency::Ambient,
        regions([
            (Region::CompactLeading, icon("headphones", Tone::Neutral)),
            (
                Region::CompactTrailing,
                text(TextRole::Caption, "Moved to iPhone"),
            ),
            (Region::Minimal, icon("headphones", Tone::Neutral)),
            (Region::ExpandedLeading, icon("headphones", Tone::Neutral)),
            (
                Region::ExpandedCenter,
                text(TextRole::Subtitle, "Moved to iPhone"),
            ),
            (
                Region::ExpandedTrailing,
                Node::Button {
                    id: NodeId(0),
                    style: Vec::new(),
                    label: "Undo".into(),
                    icon: Some("undo-2".into()),
                    variant: ButtonVariant::Secondary,
                },
            ),
        ]),
    )
}

fn board(activities: impl IntoIterator<Item = Activity>) -> LiveState {
    let mut board = Board::default();
    for activity in activities {
        board.show(activity);
    }
    board.seat();
    LiveState { board }
}

/// Two islands side by side, as most bars show them.
pub fn pair(first: Activity, second: Activity) -> LiveState {
    board([first, second])
}

/// Four islands: the two most urgent stay compact, the others go minimal.
pub fn crowded() -> LiveState {
    board([handoff(), transfer(), directions(), incoming_call()])
}
