//! A countdown: a draining ring and the time left on the chip, and round
//! pause and cancel buttons beside a large tinted clock on the panel.

use crownplugin_proto::{
    Node,
    island::{Region, RoundButtonSize, TextRole},
};
use crownplugin_view::{Align, Style, Tone};

use super::{Island, parts};
use crate::live::{Activity, Control};

pub fn countdown(activity: &Activity) -> Island {
    let mut island = Island::new(activity);
    let ring = activity
        .progress
        .map(|progress| parts::ring(progress, Tone::Accent));
    let regions = &mut island.regions;
    regions.set(
        Region::CompactLeading,
        ring.clone()
            .or_else(|| Some(parts::mark(activity.glyph, Tone::Accent))),
    );
    regions.set(
        Region::CompactTrailing,
        parts::caption(&activity.caption, vec![Style::Tinted]),
    );
    regions.set(Region::Minimal, ring);

    let button = |control: Control, tone: Tone| {
        parts::control(
            activity,
            control,
            parts::control_icon(control),
            tone,
            RoundButtonSize::Large,
        )
    };
    let buttons: Vec<_> = [
        button(Control::Pause, Tone::Accent),
        button(Control::Resume, Tone::Accent),
        button(Control::Dismiss, Tone::Accent),
        button(Control::Cancel, Tone::Neutral),
    ]
    .into_iter()
    .flatten()
    .collect();
    regions.set(Region::ExpandedLeading, Some(parts::row(buttons)));
    let mut face = vec![parts::text(
        activity.title.as_ref(),
        vec![Style::Role(TextRole::Caption), Style::Tinted],
    )];
    face.extend(parts::caption(
        &activity.caption,
        vec![Style::Role(TextRole::Display), Style::Tinted],
    ));
    if !activity.headline.is_empty() {
        face.push(parts::role(TextRole::Title, activity.headline.as_ref()));
    }
    regions.set(
        Region::ExpandedTrailing,
        Some(parts::column(face, Align::End)),
    );
    regions.set(
        Region::ExpandedBottom,
        parts::control(
            activity,
            Control::Extend,
            "plus",
            Tone::Neutral,
            RoundButtonSize::Regular,
        )
        .map(|extend| parts::row(vec![Node::Spacer, extend])),
    );
    island
}
