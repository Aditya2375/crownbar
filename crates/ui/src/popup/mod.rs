//! The panel a pill opens: when it opens, what it shows, and how it moves.
//!
//! There is one panel for the life of the bar. A click on a pill brings it out
//! from behind that pill; a click on another pill morphs it into the other panel; a
//! click anywhere else, or an action that is done with it, puts it away. The
//! rows are the widget's own [`PopupSpec`](crownbar_widgets::PopupSpec), rebuilt
//! whenever what they show went stale.

mod host;
pub mod motion;
mod optical;
mod rows;
mod sheen;

pub use host::panel_host;

use crownbar_config::BarPosition;
use crownui::prelude::{Cx, LayerExtent, Runtime, Size};
use kurbo::{Rect, Vec2};

use crate::{
    frames::animate, icons::ICON_BOX, state::Bar, theme::PILL_PAD_X, util::signal::set_if_changed,
};
use crownbar_integrations::notifications::NotificationsCommand;
use crownbar_widgets::{AfterAction, PopupAction, bit};
use motion::{Opening, PanelMotion};

/// Every panel is this wide, whatever rows it holds.
pub const PANEL_WIDTH: f32 = 340.0;
/// Concentric with the fully rounded row highlights inset inside it.
pub const PANEL_RADIUS: f32 = rows::ROW_INSET + rows::ITEM_HEIGHT / 2.0;
/// Smallest distance the panel keeps from the screen's left/right edges.
const SCREEN_MARGIN: f64 = 8.0;
/// Every panel comes out of and goes back into a shape this wide: a pill with
/// only a glyph, such as the Wi-Fi pill. A pill with a long label does not
/// make its panel open differently.
const SOURCE_WIDTH: f64 = (ICON_BOX + 2.0 * PILL_PAD_X) as f64;

/// Open `idx`'s panel out of its `pill`, in surface px, or put it away if it
/// is the one already up.
pub fn toggle(cx: &mut Cx, bar: Bar, idx: usize, pill: Rect) {
    if bar
        .popup
        .owner
        .with_untracked(cx, |owner| *owner == Some(idx))
    {
        close(cx, bar);
    } else {
        open(cx, bar, idx, pill);
    }
}

fn open(cx: &mut Cx, bar: Bar, idx: usize, pill: Rect) {
    // The notification centre is a layer-shell surface on `Layer::Overlay` and
    // the bar is on `Layer::Top`, so a panel opened under it would be covered
    // and unclickable. Only one of the two gets the space: ask the centre to go
    // before the panel comes out.
    let covered = bar.state.with(cx, |state| {
        state.services.notifications.read().covers_panels()
    });
    if covered {
        bar.state.update(cx, |state| {
            state
                .services
                .notifications
                .send(NotificationsCommand::CloseCenter);
        });
    }
    let anchor_x = pill.center().x as f32;
    let pill = source_shape(pill);
    let popup = bar.popup;
    let previous = popup.owner.with_untracked(cx, |owner| *owner);
    if let Some(previous) = previous {
        closed(cx, bar, previous);
    }
    bar.state.update(cx, |state| {
        if let Some(widget) = state.widgets.widget_mut(idx) {
            widget.popup_opened(&state.services);
        }
    });
    let shown = popup.shown.with_untracked(cx, |shown| *shown);
    let present = popup.present.with_untracked(cx, |present| *present);
    // One panel handing over to another, rather than one being thrown out of
    // its pill: the shape travels and the rows slide across inside it.
    let replacing = previous.is_some() && present;
    let from_x = popup.anchor_x.with_untracked(cx, |anchor| *anchor);
    let slide = if replacing {
        (anchor_x - from_x).signum()
    } else {
        0.0
    };
    popup.slide.set(cx, slide);
    popup.owner.set(cx, Some(idx));
    popup.anchor_x.set(cx, anchor_x);
    let surface_height = bar
        .surface
        .with_untracked(cx, |size| f64::from(size.height));
    popup
        .source
        .set(cx, from_bar_edge(bar, pill, surface_height));
    if shown != Some(idx) || previous.is_none() {
        popup.motion.update(cx, |motion| motion.open(replacing));
    }
    if !present {
        let birth = popup.motion.update(cx, |motion| {
            motion.place(pill);
            motion.frame(opening(bar))
        });
        set_if_changed(cx, popup.frame, birth);
        popup.shown.set(cx, Some(idx));
    }
    popup.present.set(cx, true);
    grow_to_output(cx);
    animate(cx, bar, 0);
}

fn opening(bar: Bar) -> Opening {
    match bar.position {
        BarPosition::Top => Opening::Down,
        BarPosition::Bottom => Opening::Up,
    }
}

/// Put the panel away, if one is up.
pub fn close(cx: &mut Cx, bar: Bar) {
    let Some(owner) = bar.popup.owner.with_untracked(cx, |owner| *owner) else {
        return;
    };
    closed(cx, bar, owner);
    bar.popup.owner.set(cx, None);
    bar.popup.motion.update(cx, |motion| motion.close());
    animate(cx, bar, 0);
}

/// Take the panel down at once, skipping its exit: the widgets it belonged
/// to are being replaced.
pub fn dismiss(cx: &mut Cx, bar: Bar) {
    if let Some(owner) = bar.popup.owner.with_untracked(cx, |owner| *owner) {
        closed(cx, bar, owner);
    }
    let popup = bar.popup;
    popup.owner.set(cx, None);
    popup.shown.set(cx, None);
    popup.present.set(cx, false);
    popup
        .motion
        .update(cx, |motion| *motion = PanelMotion::new());
    shrink_to_strip(cx, bar);
}

/// The pointer came onto the surface, which with no panel up is the strip.
/// A pointer that only passes over the bar, or presses without opening a
/// panel, leaves the surface the size of the strip: a resize to the whole
/// output and back costs a full redraw each way. Only [`open`] grows it. The
/// pointer is still tracked, for the alert policy.
pub fn pointer_entered_bar(cx: &mut Cx, bar: Bar) {
    set_if_changed(cx, bar.popup.pointer_on_bar, true);
}

/// The pointer left the surface: with no panel up, it goes back to the strip.
pub fn pointer_left_bar(cx: &mut Cx, bar: Bar) {
    set_if_changed(cx, bar.popup.pointer_on_bar, false);
    if !bar.popup.present.with_untracked(cx, |present| *present) {
        shrink_to_strip(cx, bar);
    }
}

fn grow_to_output(cx: &mut Cx) {
    cx.set_layer_height(LayerExtent::Output);
}

/// Every pixel of the surface is GPU memory, drawn on or not, so it gives the
/// room beside the bar back once no panel is up and the pointer is elsewhere.
fn shrink_to_strip(cx: &mut Cx, bar: Bar) {
    let reach = bar.config.with_untracked(cx, |config| config.reach());
    cx.set_layer_height(LayerExtent::Fixed(reach));
}

/// Whether the surface has grown past the strip, so a panel has somewhere to
/// be drawn. Its springs wait for that: a bar on the bottom edge moves down
/// the surface as it grows, and a spring already under way would chase it.
fn has_room(runtime: &mut Runtime, bar: Bar, surface: Size) -> bool {
    surface.height > bar.config.with_untracked(runtime, |config| config.reach()) as f32
}

/// Whether a panel is up, has rows with a height and has room to be drawn.
fn ready(runtime: &mut Runtime, bar: Bar) -> bool {
    let popup = bar.popup;
    let surface = bar.surface.with_untracked(runtime, |size| *size);
    popup.present.with_untracked(runtime, |present| *present)
        && popup.height.with_untracked(runtime, |height| *height > 0.0)
        && has_room(runtime, bar, surface)
}

/// `rect`, in surface px, measured from the screen edge the bar sits on. A bar
/// on the bottom edge moves down the surface as the surface grows to hold a
/// panel, and its pills move with it.
fn from_bar_edge(bar: Bar, rect: Rect, surface_height: f64) -> Rect {
    match bar.position {
        BarPosition::Top => rect,
        BarPosition::Bottom => rect - Vec2::new(0.0, surface_height),
    }
}

/// The inverse of [`from_bar_edge`].
fn from_surface_top(bar: Bar, rect: Rect, surface_height: f64) -> Rect {
    match bar.position {
        BarPosition::Top => rect,
        BarPosition::Bottom => rect + Vec2::new(0.0, surface_height),
    }
}

/// A widget that started a poll loop when its panel opened stops it here.
fn closed(cx: &mut Cx, bar: Bar, idx: usize) {
    bar.state.update(cx, |state| {
        if let Some(widget) = state.widgets.widget_mut(idx) {
            widget.popup_closed(&state.services);
        }
    });
}

/// Hand an action to the widget that owns the panel.
pub fn dispatch(cx: &mut Cx, bar: Bar, action: PopupAction) {
    let Some(idx) = bar.popup.owner.with_untracked(cx, |owner| *owner) else {
        return;
    };
    let after = bar.state.update(cx, |state| {
        state
            .widgets
            .widget_mut(idx)
            .map_or(AfterAction::Close, |widget| {
                widget.on_popup(action, &state.services)
            })
    });
    bar.touch(cx, bit(idx));
    animate(cx, bar, bit(idx));
    // A slider mid-drag has already moved under the pointer; restating the
    // rows at pointer rate would rebuild the panel for no visible gain.
    let mid_drag = matches!(action, PopupAction::Slide { commit: false, .. });
    if after == AfterAction::Close {
        close(cx, bar);
    } else if !mid_drag {
        bar.restate_panel(cx);
    }
}

/// The once-a-second tick, which is when the shown panel kicks off a fresh
/// reading.
pub fn poll(cx: &mut Cx, bar: Bar) {
    let Some(idx) = bar.popup.owner.with_untracked(cx, |owner| *owner) else {
        return;
    };
    let (changed, busy) = bar.state.update(cx, |state| {
        state
            .widgets
            .widget_mut(idx)
            .map_or((false, false), |widget| {
                (widget.popup_poll(true), widget.popup_busy())
            })
    });
    if changed {
        bar.restate_panel(cx);
    }
    if busy {
        animate(cx, bar, 0);
    }
}

/// One frame of the panel. Returns whether it still owes another.
pub fn step(cx: &mut Cx, bar: Bar, dt: f32) -> bool {
    let popup = bar.popup;
    if !popup.present.with_untracked(cx, |present| *present) {
        return false;
    }
    // A frame behind `owner`, so the outgoing rows have already been sent the
    // way they slide out before they are taken away.
    let owner = popup.owner.with_untracked(cx, |owner| *owner);
    if owner.is_some() && popup.shown.with_untracked(cx, |shown| *shown != owner) {
        popup.shown.set(cx, owner);
    }
    if owner.is_none() && popup.motion.with(cx, PanelMotion::invisible) {
        take_down(cx, bar);
        return false;
    }
    let surface = bar.surface.with_untracked(cx, |size| *size);
    let height = popup.height.with_untracked(cx, |height| f64::from(*height));
    // Nothing to draw yet: the panel's host wakes the clock once its rows
    // have a height and the surface has grown. A panel that is closing has
    // nothing to close with, so it goes at once.
    if height <= 0.0 || !has_room(cx, bar, surface) {
        if owner.is_none() {
            popup
                .motion
                .update(cx, |motion| *motion = PanelMotion::new());
            take_down(cx, bar);
        }
        return false;
    }
    let anchor_x = popup
        .anchor_x
        .with_untracked(cx, |anchor| f64::from(*anchor));
    let surface_height = f64::from(surface.height);
    let reach = f64::from(bar.config.with_untracked(cx, |config| config.reach()));
    let top = match bar.position {
        BarPosition::Top => reach,
        BarPosition::Bottom => surface_height - reach - height,
    };
    let pill = from_surface_top(
        bar,
        popup.source.with_untracked(cx, |source| *source),
        surface_height,
    );
    let opening = opening(bar);
    let target = target_bounds(anchor_x, top, height, f64::from(surface.width));
    let (moving, frame, gone) = popup.motion.update(cx, |motion| {
        motion.aim(pill, target);
        let moving = motion.step(dt);
        (moving, motion.frame(opening), motion.invisible())
    });
    set_if_changed(cx, popup.frame, frame);

    if owner.is_none() && gone {
        take_down(cx, bar);
        return false;
    }
    let polling = owner.is_some_and(|idx| {
        let (changed, busy) = bar.state.update(cx, |state| {
            state
                .widgets
                .widget_mut(idx)
                .map_or((false, false), |widget| {
                    (widget.popup_poll(false), widget.popup_busy())
                })
        });
        if changed {
            bar.restate_panel(cx);
        }
        busy
    });
    moving || polling
}

/// The panel has gone back behind its pill, or never got to show: nothing of
/// it is left on screen.
fn take_down(cx: &mut Cx, bar: Bar) {
    bar.popup.shown.set(cx, None);
    bar.popup.present.set(cx, false);
    shrink_to_strip(cx, bar);
}

/// The shape [`SOURCE_WIDTH`] wide, centred on `pill`, that the panel grows
/// out of.
fn source_shape(pill: Rect) -> Rect {
    let x0 = pill.center().x - SOURCE_WIDTH / 2.0;
    Rect::new(x0, pill.y0, x0 + SOURCE_WIDTH, pill.y1)
}

/// Where the panel wants to be: centred on its pill with its top edge at
/// `top`, then kept on screen. What the shape springs toward rather than where
/// it is drawn.
fn target_bounds(anchor_x: f64, top: f64, height: f64, surface_width: f64) -> Rect {
    let width = f64::from(PANEL_WIDTH);
    let x = (anchor_x - width * 0.5)
        .clamp(
            SCREEN_MARGIN,
            (surface_width - width - SCREEN_MARGIN).max(SCREEN_MARGIN),
        )
        .round();
    Rect::new(x, top, x + width, top + height)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panel_hangs_centred_under_its_pill() {
        assert_eq!(
            target_bounds(1000.0, 40.0, 200.0, 2560.0),
            Rect::new(830.0, 40.0, 1170.0, 240.0)
        );
    }

    #[test]
    fn every_panel_grows_out_of_a_shape_as_wide_as_the_wifi_pill() {
        let clock = Rect::new(900.0, 4.0, 1100.0, 36.0);
        assert_eq!(source_shape(clock), Rect::new(979.0, 4.0, 1021.0, 36.0));
    }

    #[test]
    fn a_panel_near_an_edge_stays_on_screen() {
        assert_eq!(target_bounds(2550.0, 40.0, 100.0, 2560.0).x1, 2552.0);
        assert_eq!(target_bounds(10.0, 40.0, 100.0, 2560.0).x0, SCREEN_MARGIN);
    }
}
