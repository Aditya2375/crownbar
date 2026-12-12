//! What every view on the bar shares.
//!
//! The widgets and the services behind them sit in one untracked store: they
//! are plain Rust objects, read and mutated in place. What makes a view notice
//! a change is a revision signal per widget, bumped only for the widgets that
//! actually moved — so a snapshot that changes the Wi-Fi pill re-runs the
//! Wi-Fi pill's bindings and nothing else.

use std::{collections::HashMap, ops::Range, sync::Arc, time::Duration};

use crownbar_config::{BarConfig, BarPosition};
use crownui::prelude::{Cx, Memo, Rect, Runtime, Signal, Size, Store};

use crate::{
    island::images::KeptImages,
    popup::motion::{Frame, PanelMotion},
    theme::Palette,
};
use crownbar_integrations::{Services, live::ActivityKey};
use crownbar_widgets::{Arrangement, BarWidget, PanelMaterial, WidgetMask, WidgetRegistry, bit};

pub struct BarState {
    pub widgets: WidgetRegistry,
    /// What `widgets` was built from.
    pub arrangement: Arrangement,
    pub services: Arc<Services>,
    /// The name of the output this bar is on.
    pub output: Option<Arc<str>>,
    /// Whether the notification centre was up at the last service snapshot.
    /// Kept so the bar can tell the centre coming up from it being up, and
    /// take its own panel down only on the way in. Written by
    /// [`BarState::centre_just_opened`] alone.
    pub(crate) centre_open: bool,
}

impl BarState {
    /// Whether the notification centre has just come up. The centre is on
    /// `Layer::Overlay` and the bar on `Layer::Top`, so it covers whatever
    /// panel is out; the panel goes away rather than sit there unclickable.
    pub fn centre_just_opened(&mut self) -> bool {
        let open = self.services.notifications.read().center_open;
        let rose = open && !self.centre_open;
        self.centre_open = open;
        rose
    }
}

/// Where each mounted pill is, so a panel can open out of it without a
/// click: a live activity's alert.
#[derive(Default)]
pub struct Pills {
    pub rects: HashMap<usize, Signal<Rect>>,
    /// The newest alert each activity raised that the bar has answered.
    pub alerts: HashMap<ActivityKey, u32>,
}

/// The popup panel's state, as signals the panel host binds to.
#[derive(Clone, Copy)]
pub struct Popup {
    /// The widget whose panel is up. `None` while it is going away, too.
    pub owner: Signal<Option<usize>>,
    /// The widget whose rows are on screen. Trails `owner` through a
    /// dismissal, which is how the closing panel keeps something to draw.
    pub shown: Signal<Option<usize>>,
    /// Centre of the pill the panel hangs from, in surface px.
    pub anchor_x: Signal<f32>,
    /// The pill the panel opens out of, in surface px measured from the
    /// screen edge the bar sits on.
    pub source: Signal<kurbo::Rect>,
    /// Which way the panel last travelled to another pill: -1 left, 1 right,
    /// 0 when it was thrown out of its pill instead.
    pub slide: Signal<f32>,
    /// Bumped when the shown panel's contents went stale; never replays the
    /// open animation the way a change of `shown` does.
    pub content: Signal<u64>,
    /// Height of the shown panel's rows, which the shape springs toward.
    pub height: Signal<f32>,
    /// Height of the rows that size themselves — a plugin's panel — as laid
    /// out.
    pub measured: Signal<f32>,
    /// This frame of the open, morph and close animation.
    pub frame: Signal<Frame>,
    /// Whether anything of the panel is on screen.
    pub present: Signal<bool>,
    /// Whether the pointer is on the surface, which keeps it at its full
    /// height so a panel can open without a resize.
    pub pointer_on_bar: Signal<bool>,
    pub motion: Store<PanelMotion>,
    /// What the shown panel is made of.
    pub material: Signal<PanelMaterial>,
}

/// Animation bookkeeping for the frame driver.
#[derive(Default)]
pub struct FrameClock {
    /// Widgets whose springs are in flight.
    pub active: WidgetMask,
    pub scheduled: bool,
    /// The time of the last frame, while frames keep coming.
    pub last: Option<Duration>,
}

/// The handle every view of the bar is built with. `Copy`, so closures take
/// it by value.
#[derive(Clone, Copy)]
pub struct Bar {
    pub state: Store<BarState>,
    revisions: Store<Vec<Signal<u64>>>,
    /// Bumped when the widgets were rearranged; the strip is rebuilt on it.
    pub layout: Signal<u64>,
    pub palette: Memo<Palette>,
    pub popup: Popup,
    pub clock: Store<FrameClock>,
    /// The surface's size, for keeping a panel on screen.
    pub surface: Signal<Size>,
    /// The bar's shape, followed live; panels hang from its lower edge.
    pub config: Signal<BarConfig>,
    /// The edge the bar sits on, which is where its panels open from. Fixed
    /// for the life of the layer surface: a move to the other edge builds a
    /// new one.
    pub position: BarPosition,
    /// Milliseconds since the epoch, set once a second: what live
    /// activities' clocks, rings and scrubbers read.
    pub now: Signal<u64>,
    pub pills: Store<Pills>,
    /// The island images this window has registered.
    pub images: Store<KeptImages>,
}

impl Bar {
    pub fn new(
        cx: &mut Cx,
        state: BarState,
        palette: Memo<Palette>,
        config: Signal<BarConfig>,
    ) -> Self {
        let position = config.with_untracked(cx, |config| config.position);
        let revisions = (0..state.widgets.len()).map(|_| cx.signal(0_u64)).collect();
        let popup = Popup {
            owner: cx.signal(None),
            shown: cx.signal(None),
            anchor_x: cx.signal(0.0),
            source: cx.signal(kurbo::Rect::ZERO),
            slide: cx.signal(0.0),
            content: cx.signal(0),
            height: cx.signal(0.0),
            measured: cx.signal(0.0),
            frame: cx.signal(Frame::default()),
            present: cx.signal(false),
            pointer_on_bar: cx.signal(false),
            motion: cx.store(PanelMotion::new()),
            material: cx.signal(PanelMaterial::Glass),
        };
        Self {
            state: cx.store(state),
            revisions: cx.store(revisions),
            layout: cx.signal(0),
            palette,
            popup,
            clock: cx.store(FrameClock::default()),
            surface: cx.signal(Size::ZERO),
            config,
            position,
            now: cx.signal(crownbar_integrations::live::now_millis()),
            pills: cx.store(Pills::default()),
            images: cx.store(KeptImages::default()),
        }
    }

    /// Reads widget `index`, re-running the caller whenever that widget changes.
    /// A widget a rearrangement has since taken away reads as `R::default()`.
    pub fn read<R: Default>(
        self,
        runtime: &mut Runtime,
        index: usize,
        read: impl FnOnce(&dyn BarWidget) -> R,
    ) -> R {
        if let Some(revision) = self
            .revisions
            .with(runtime, |revisions| revisions.get(index).copied())
        {
            revision.get(runtime);
        }
        self.state.with(runtime, |state| {
            state.widgets.widget(index).map_or_else(R::default, read)
        })
    }

    /// Replaces the widgets with `widgets`, built from `arrangement`, and
    /// rebuilds the strip around them. The services stay as they are.
    pub fn rearrange(self, cx: &mut Cx, mut widgets: WidgetRegistry, arrangement: Arrangement) {
        let count = self.state.update(cx, |state| {
            widgets.sync(&state.services);
            state.widgets = widgets;
            state.arrangement = arrangement;
            state.widgets.len()
        });
        let missing = count.saturating_sub(self.revisions.with(cx, Vec::len));
        let added: Vec<_> = (0..missing).map(|_| cx.signal(0_u64)).collect();
        self.revisions
            .update(cx, |revisions| revisions.extend(added));
        self.layout
            .update(cx, |layout| *layout = layout.wrapping_add(1));
    }

    /// Where `rect` lies along the bar, from 0 at its left end to 1 at its right.
    pub fn span_of(self, runtime: &mut Runtime, rect: Rect) -> Range<f32> {
        let margin = self.config.get(runtime).margin as f32;
        let width = self.surface.get(runtime).width - 2.0 * margin;
        if width <= 0.0 {
            return 0.0..1.0;
        }
        (rect.min_x() - margin) / width..(rect.max_x() - margin) / width
    }

    /// Tells the views of every widget in `changed` to look again.
    pub fn touch(self, runtime: &mut Runtime, changed: WidgetMask) {
        if changed == 0 {
            return;
        }
        let revisions = self.revisions.with(runtime, Clone::clone);
        for (index, revision) in revisions.into_iter().enumerate() {
            if changed & bit(index) != 0 {
                revision.update(runtime, |revision| *revision = revision.wrapping_add(1));
            }
        }
    }

    /// Restate the shown panel if what its widget would show has changed.
    pub fn restate_stale_panel(self, runtime: &mut Runtime) {
        let Some(index) = self.popup.shown.with_untracked(runtime, |shown| *shown) else {
            return;
        };
        if self
            .state
            .with(runtime, |state| state.widgets.panel_stale(index))
        {
            self.restate_panel(runtime);
        }
    }

    /// The shown panel's rows went stale.
    pub fn restate_panel(self, runtime: &mut Runtime) {
        if self.popup.shown.with_untracked(runtime, Option::is_some) {
            self.popup
                .content
                .update(runtime, |content| *content = content.wrapping_add(1));
        }
    }
}
