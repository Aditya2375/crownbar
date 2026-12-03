//! A live activity's alert: its panel opens by itself, as the Dynamic Island
//! expands for an incoming call. A plain alert closes again after a few
//! seconds unless the pointer is on the bar; one that holds stays until the
//! user puts it away or the activity ends. Do Not Disturb keeps every
//! alert shut.

use std::time::Duration;

use crownbar_integrations::live::ActivityKey;
use crownui::prelude::Cx;

use crate::{popup, state::Bar};

/// How long a plain alert keeps the panel open.
const SHOWN_FOR: Duration = Duration::from_secs(4);

/// Answer every alert raised since the last snapshot.
pub fn raise(cx: &mut Cx, bar: Bar) {
    let (quiet, raised) = bar.state.with(cx, |state| {
        let raised: Vec<_> = (0..state.widgets.len())
            .filter_map(|index| {
                let face = state.widgets.widget(index)?.island()?;
                let alert = face.activity.island.as_ref()?.alert?;
                Some((index, face.activity.key.clone(), alert))
            })
            .collect();
        (state.services.notifications.read().do_not_disturb, raised)
    });
    for (index, key, alert) in raised {
        let fresh = bar.pills.update(cx, |pills| {
            pills.alerts.insert(key.clone(), alert.token) != Some(alert.token)
        });
        if !fresh || quiet {
            continue;
        }
        // A chip that just arrived is laid out with the next frame. The bar
        // can move its widgets before that frame, so the alert opens only the
        // panel of its own activity.
        cx.request_animation_frame(move |cx, _| {
            if !shows(cx, bar, index, &key) {
                return;
            }
            open(cx, bar, index);
            if !alert.hold {
                close_later(cx, bar, index, key, alert.token);
            }
        });
    }
}

/// Whether the widget at `index` still shows the activity `key`.
fn shows(cx: &mut Cx, bar: Bar, index: usize, key: &ActivityKey) -> bool {
    bar.state.with(cx, |state| {
        state
            .widgets
            .widget(index)
            .and_then(|widget| widget.island())
            .is_some_and(|face| face.activity.key == *key)
    })
}

fn open(cx: &mut Cx, bar: Bar, index: usize) {
    let Some(rect) = bar.pills.with(cx, |pills| pills.rects.get(&index).copied()) else {
        return;
    };
    if bar
        .popup
        .owner
        .with_untracked(cx, |owner| *owner == Some(index))
    {
        return;
    }
    let rect = rect.get(cx);
    let pill = kurbo::Rect::new(
        f64::from(rect.min_x()),
        f64::from(rect.min_y()),
        f64::from(rect.max_x()),
        f64::from(rect.max_y()),
    );
    popup::toggle(cx, bar, index, pill);
}

/// Closes the panel after [`SHOWN_FOR`], when the alert `token` is still the
/// newest one of activity `key`: a newer alert of the activity, such as one
/// that holds, keeps the panel.
fn close_later(cx: &mut Cx, bar: Bar, index: usize, key: ActivityKey, token: u32) {
    cx.spawn(
        async move { tokio::time::sleep(SHOWN_FOR).await },
        move |cx, ()| {
            let newest = bar
                .pills
                .with(cx, |pills| pills.alerts.get(&key) == Some(&token));
            let still_ours = newest
                && shows(cx, bar, index, &key)
                && bar
                    .popup
                    .owner
                    .with_untracked(cx, |owner| *owner == Some(index));
            let pointed_at = bar.popup.pointer_on_bar.with_untracked(cx, |on| *on);
            if still_ours && !pointed_at {
                popup::close(cx, bar);
            }
        },
    );
}
