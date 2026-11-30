//! Island nodes, built in Rust for the bar's own sources.

use std::time::Duration;

use crownplugin_proto::{
    Node, NodeId,
    island::{ClockFace, ClockFormat, IslandNode, Meter, RoundButtonSize, TextRole},
};
use crownplugin_view::{Align, Justify, Style, Tone};

use crate::{
    live::{Activity, Caption, Control, Glyph, Progress},
    util::epoch,
};

/// Gap between the parts of a row, in logical px.
pub const GAP: f32 = 8.0;

pub fn mark(glyph: Glyph, tone: Tone) -> Node {
    Node::Island(IslandNode::Mark {
        name: glyph.mark().to_owned(),
        tone,
    })
}

/// What an activity's island leads with: its app's icon, or else `glyph`.
pub fn logo(activity: &Activity, glyph: Glyph) -> Node {
    match activity.app.icon.as_deref() {
        Some(icon) => Node::Island(IslandNode::Artwork {
            src: icon.to_owned(),
        }),
        None => mark(glyph, Tone::Accent),
    }
}

pub fn text(text: impl Into<String>, style: Vec<Style>) -> Node {
    Node::Text {
        style,
        text: text.into(),
    }
}

/// Text in `role`, cut short when it does not fit.
pub fn role(role: TextRole, words: impl Into<String>) -> Node {
    text(words, vec![Style::Role(role), Style::Truncate])
}

pub fn row(children: Vec<Node>) -> Node {
    Node::HStack {
        style: vec![Style::Gap(GAP), Style::Items(Align::Center)],
        children,
    }
}

pub fn column(children: Vec<Node>, align: Align) -> Node {
    Node::VStack {
        style: vec![Style::Items(align), Style::Justify(Justify::Center)],
        children,
    }
}

/// A clock for a running caption, or its text; `None` for no caption.
pub fn caption(caption: &Caption, style: Vec<Style>) -> Option<Node> {
    let millis = |span: Duration| u64::try_from(span.as_millis()).unwrap_or(u64::MAX);
    let face = match caption {
        Caption::None => return None,
        Caption::Text(words) => return Some(text(words.as_ref(), style)),
        Caption::Since(start) => ClockFace::Since(epoch::millis_at(*start)),
        Caption::Until(end) => ClockFace::Until(epoch::millis_at(*end)),
        Caption::Frozen(span) => ClockFace::Frozen(millis(*span)),
    };
    Some(Node::Island(IslandNode::Clock {
        style,
        face,
        format: ClockFormat::Timer,
    }))
}

pub fn meter(progress: Progress) -> Meter {
    let millis = |span: Duration| u64::try_from(span.as_millis()).unwrap_or(u64::MAX);
    match progress {
        Progress::Fixed(fraction) => Meter::Fixed(fraction),
        Progress::Filling { zero, span } => {
            let from = epoch::millis_at(zero);
            Meter::Filling {
                from,
                to: from.saturating_add(millis(span)),
            }
        }
        Progress::Draining { until, span } => {
            let to = epoch::millis_at(until);
            Meter::Draining {
                from: to.saturating_sub(millis(span)),
                to,
            }
        }
    }
}

pub fn ring(progress: Progress, tone: Tone) -> Node {
    Node::Island(IslandNode::Ring {
        meter: meter(progress),
        tone,
    })
}

/// The Lucide icon a control's round button shows.
pub const fn control_icon(control: Control) -> &'static str {
    match control {
        Control::Pause => "pause",
        Control::Resume => "play",
        Control::Reset => "rotate-ccw",
        Control::Lap => "flag",
        Control::Cancel | Control::Dismiss => "x",
        Control::Extend => "plus",
        Control::PlayPause => "pause",
        Control::Next => "skip-forward",
        Control::Previous => "skip-back",
        Control::MuteMic => "mic-off",
        Control::Stop => "square",
        Control::HangUp => "phone-off",
        Control::Action(_) => "circle",
    }
}

/// A round button for `control`, if `activity` offers it. Its node id is the
/// control's place among the activity's controls.
pub fn control(
    activity: &Activity,
    control: Control,
    icon: &str,
    tone: Tone,
    size: RoundButtonSize,
) -> Option<Node> {
    let index = activity.controls.iter().position(|held| *held == control)?;
    Some(Node::Island(IslandNode::RoundButton {
        id: NodeId(u32::try_from(index).ok()?),
        icon: icon.to_owned(),
        tone,
        size,
        selected: false,
    }))
}

/// Every control of `activity` as a button: round for a control the bar
/// names, a labelled pill for one of the activity's own.
pub fn controls(activity: &Activity) -> Vec<Node> {
    activity
        .controls
        .iter()
        .filter_map(|&held| match held {
            Control::Action(_) => {
                let index = activity.controls.iter().position(|&each| each == held)?;
                Some(Node::Button {
                    id: NodeId(u32::try_from(index).ok()?),
                    style: Vec::new(),
                    label: activity.control_label(held).to_owned(),
                    icon: None,
                    variant: crownplugin_view::ButtonVariant::Secondary,
                })
            }
            _ => control(
                activity,
                held,
                control_icon(held),
                match held {
                    Control::HangUp | Control::Stop => Tone::Danger,
                    _ => Tone::Neutral,
                },
                RoundButtonSize::Regular,
            ),
        })
        .collect()
}

/// The node ids a scrubber may take: past every control's.
pub const SCRUBBER: NodeId = NodeId(u32::MAX);

pub fn scrubber(progress: Progress, span: Duration) -> Node {
    Node::Island(IslandNode::Scrubber {
        id: SCRUBBER,
        meter: meter(progress),
        duration_ms: u64::try_from(span.as_millis()).unwrap_or(u64::MAX),
    })
}
