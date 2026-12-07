//! A live activity's island as views: its compact or minimal regions in a
//! chip on the bar, and its expanded regions on the panel's black glass.
//!
//! Every region is a crownplugin tree, drawn by crownplugin-render in the
//! island's own theme, whether a plugin sent it or one of the bar's sources
//! built it.

pub mod alert;
pub mod app_color;
mod host;
pub mod images;
mod marks;

use std::sync::Arc;

use crownplugin_proto::{Node, Tree, island::Region};
use crownplugin_render::render;
use crownui::prelude::{AnyView, Cx, Size, Styled, View, component, hstack, vstack};

use crate::{
    pill::nothing,
    probe::size_probe,
    state::Bar,
    util::{signal::set_if_changed, theme::provide_derived_theme},
};
use crownbar_integrations::live::{Activity, Presentation};
use crownbar_widgets::IslandFace;

use host::{IslandHost, IslandPlace};

/// Space between a chip's leading and trailing regions.
const CHIP_GAP: f32 = 8.0;
/// Space between the panel's regions, and around them.
const PANEL_GAP: f32 = 12.0;
const PANEL_PAD_X: f32 = 16.0;
const PANEL_PAD_Y: f32 = 8.0;

fn host(cx: &mut Cx, bar: Bar, activity: &Arc<Activity>, place: IslandPlace) -> IslandHost {
    IslandHost {
        bar,
        activity: activity.clone(),
        place,
        commands: bar.state.with(cx, |state| state.services.live.sender()),
    }
}

fn region(cx: &mut Cx, host: &IslandHost, region: Region) -> Option<AnyView> {
    let node: &Node = host.activity.island.as_ref()?.regions.get(region)?;
    let tree = Tree {
        rev: 0,
        root: node.clone(),
    };
    Some(render(cx, &tree, host))
}

/// The chip's content: the leading and trailing regions, or the minimal one.
pub(crate) fn chip(bar: Bar, face: IslandFace) -> AnyView {
    component(move |cx| {
        provide_derived_theme(cx, move |runtime| bar.palette.get(runtime).island.theme);
        let host = host(cx, bar, &face.activity, IslandPlace::Chip);
        let parts: Vec<AnyView> = match face.presentation {
            Presentation::Compact => [Region::CompactLeading, Region::CompactTrailing]
                .into_iter()
                .filter_map(|each| region(cx, &host, each))
                .collect(),
            Presentation::Minimal => region(cx, &host, Region::Minimal)
                .or_else(|| region(cx, &host, Region::CompactLeading))
                .into_iter()
                .collect(),
        };
        hstack(parts)
            .gap(CHIP_GAP)
            .items_center()
            .h_full()
            .shrink(0.0)
    })
    .boxed()
}

/// The panel's content: leading, center and trailing in a row, bottom under
/// them. Its height is whatever that lays out to, which it reports so the
/// panel's shape can spring to it.
pub(crate) fn panel(bar: Bar, face: IslandFace) -> AnyView {
    component(move |cx| {
        provide_derived_theme(cx, move |runtime| bar.palette.get(runtime).island.theme);
        let host = host(cx, bar, &face.activity, IslandPlace::Panel);
        let leading = region(cx, &host, Region::ExpandedLeading);
        // The center fills the row even when empty, so trailing keeps to the
        // right edge.
        let center = vstack(region(cx, &host, Region::ExpandedCenter).unwrap_or_else(nothing))
            .flex_1()
            .min_w(0.0)
            .boxed();
        let trailing = region(cx, &host, Region::ExpandedTrailing);
        let top: Vec<AnyView> = [leading, Some(center), trailing]
            .into_iter()
            .flatten()
            .collect();
        let bottom = region(cx, &host, Region::ExpandedBottom).unwrap_or_else(nothing);

        let size = cx.signal(Size::ZERO);
        let measured = bar.popup.measured;
        cx.effect(move |runtime| {
            let height = size.get(runtime).height;
            set_if_changed(runtime, measured, height);
        });
        vstack((
            size_probe(size).absolute().inset(0.0),
            hstack(top).gap(PANEL_GAP).items_center().w_full(),
            bottom,
        ))
        .gap(PANEL_GAP)
        .w_full()
        .px(PANEL_PAD_X)
        .py(PANEL_PAD_Y)
    })
    .boxed()
}
