//! Keeping the bar current: service snapshots as they land, the clock as it
//! ticks, the appearance, theme and bar settings as they are edited, and the
//! wallpaper as it changes.

use std::{
    path::PathBuf,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use crownbar_config::{BarConfig, BarSettings};
use crownconfig::{Appearance, SectionWatch, ThemeOverrides};
use crownui::prelude::{Cx, Rect, Signal, Size, Store};
use tokio::sync::watch;

use crate::{
    app_config::exclusive_zone,
    frames::animate,
    island, popup,
    state::Bar,
    wallpaper::{self, Backdrop},
};
use crownbar_integrations::{Woken, caffeine};
use crownbar_widgets::{Arrangement, WidgetRegistry};

pub fn start(cx: &mut Cx, bar: Bar, woken: Woken) {
    services_changed(cx, bar);
    follow_services(cx, bar, woken);
    tick(cx, bar);
}

/// Waits for the next service snapshot, takes it, and waits again.
fn follow_services(cx: &mut Cx, bar: Bar, mut woken: Woken) {
    let next = async move {
        woken.woken().await;
        woken
    };
    cx.spawn(next, move |cx, woken| {
        services_changed(cx, bar);
        follow_services(cx, bar, woken);
    });
}

fn services_changed(cx: &mut Cx, bar: Bar) {
    let changed = bar
        .state
        .update(cx, |state| state.widgets.sync(&state.services));
    bar.touch(cx, changed);
    if changed != 0 {
        animate(cx, bar, changed);
    }
    bar.restate_stale_panel(cx);
    // The centre is drawn on a layer above the bar's, so a panel left open
    // under it can be neither seen nor clicked. It goes when the centre
    // arrives, and the panel's pill asks the centre to go the other way.
    if bar.state.update(cx, |state| state.centre_just_opened()) {
        popup::close(cx, bar);
    }
    island::alert::raise(cx, bar);
    // Caffeine's inhibitor is a Wayland object on the bar's own surface, so
    // the intent the service holds is turned into one here.
    let supported = cx
        .platform_capabilities()
        .with_untracked(cx, |capabilities| capabilities.idle_inhibit);
    let inhibit = bar.state.with(cx, |state| {
        caffeine::reconcile(&state.services.caffeine, supported)
    });
    cx.set_idle_inhibited(inhibit);
}

/// Once a second, on the second, so the clock turns over with the minute.
fn tick(cx: &mut Cx, bar: Bar) {
    let wait = until_next_second();
    cx.spawn(
        async move { tokio::time::sleep(wait).await },
        move |cx, ()| {
            bar.now.set(cx, crownbar_integrations::live::now_millis());
            let changed = bar.state.update(cx, |state| state.widgets.tick());
            bar.touch(cx, changed);
            popup::poll(cx, bar);
            tick(cx, bar);
        },
    );
}

fn until_next_second() -> Duration {
    let into_second = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(Duration::ZERO, |now| {
            Duration::from_nanos(u64::from(now.subsec_nanos()))
        });
    Duration::from_secs(1).saturating_sub(into_second)
}

/// The panels' transparency and the wallpaper's path, following
/// `appearance.ron`.
pub fn appearance(cx: &mut Cx, appearance: &Appearance) -> (Signal<f32>, Signal<String>) {
    let transparency = cx.signal(appearance.transparency as f32);
    let wallpaper = cx.signal(appearance.wallpaper.clone());
    let watch = crownconfig::watch_section(Appearance::SECTION, appearance.clone());
    follow(cx, watch, move |cx, appearance: Appearance| {
        transparency.set(cx, appearance.transparency as f32);
        if wallpaper.with_untracked(cx, |path| *path != appearance.wallpaper) {
            wallpaper.set(cx, appearance.wallpaper);
        }
    });
    (transparency, wallpaper)
}

/// A wallpaper to sample, the output it fills, and the bar's strip on it.
type SampleRequest = Option<(PathBuf, Size, Rect)>;

/// The wallpaper at `path` as it lies under the bar, sampled off the UI thread
/// again whenever it, the output or the bar's shape changes. `None` until
/// then, or for a wallpaper that is not a still image.
pub fn backdrop(
    cx: &mut Cx,
    path: Signal<String>,
    config: Signal<BarConfig>,
) -> Signal<Option<Backdrop>> {
    let backdrop = cx.signal(None);
    let output = cx.output_size();
    let (requests, receiver) = watch::channel(None);
    cx.effect(move |runtime| {
        let screen = output.get(runtime);
        let config = config.get(runtime);
        let request = path.with(runtime, |path| {
            screen.filter(|_| !path.is_empty()).map(|screen| {
                (
                    PathBuf::from(path),
                    screen,
                    wallpaper::strip(&config, screen),
                )
            })
        });
        requests.send_replace(request);
    });
    sample_next(cx, receiver, backdrop);
    backdrop
}

/// Samples the latest request, publishes it unless a newer one has already
/// come in, and waits again.
fn sample_next(
    cx: &mut Cx,
    mut requests: watch::Receiver<SampleRequest>,
    backdrop: Signal<Option<Backdrop>>,
) {
    let next = async move {
        requests.changed().await.ok()?;
        let request = requests.borrow_and_update().clone();
        let sampled = match request {
            Some((path, screen, strip)) => tokio::task::spawn_blocking(move || {
                wallpaper::sample(&path, screen, strip)
                    .inspect_err(|error| {
                        log::info!(
                            "the bar's ink follows the theme: {}: {error}",
                            path.display()
                        )
                    })
                    .ok()
            })
            .await
            .ok()
            .flatten(),
            None => None,
        };
        let superseded = requests.has_changed().unwrap_or(true);
        Some((requests, sampled, superseded))
    };
    cx.spawn(next, move |cx, next| {
        let Some((requests, sampled, superseded)) = next else {
            return;
        };
        if !superseded {
            backdrop.set(cx, sampled);
        }
        sample_next(cx, requests, backdrop);
    });
}

/// `theme.ron`'s palette edits, following the file.
pub fn theme_overrides(cx: &mut Cx) -> Signal<ThemeOverrides> {
    let overrides = crownconfig::load_theme_overrides();
    let signal = cx.signal(overrides.clone());
    let watch = crownconfig::watch_section(ThemeOverrides::SECTION, overrides);
    follow(cx, watch, move |cx, overrides| signal.set(cx, overrides));
    signal
}

/// What the bar's shape is made from, as last read from each file.
struct ShapeSources {
    settings: BarSettings,
    /// `appearance.bar_height`, for a `bar.ron` that names no height.
    fallback_height: u32,
}

/// `bar.ron` and `appearance.bar_height`, following both files. A new
/// arrangement rebuilds the strip, and a new shape resizes the bar, at once. A
/// move to the other edge is not applied here: the runner builds a new layer
/// surface for it, since the anchor is given to the compositor only when the
/// surface is made.
pub fn bar_shape(cx: &mut Cx, bar: Bar, settings: BarSettings, appearance: Appearance) {
    let sources = cx.store(ShapeSources {
        settings: settings.clone(),
        fallback_height: appearance.bar_height,
    });
    let settings_watch = crownconfig::watch_section(BarSettings::SECTION, settings);
    follow(cx, settings_watch, move |cx, settings: BarSettings| {
        let arrangement = Arrangement::from(&settings);
        let rearranged = bar.state.with(cx, |state| {
            (state.arrangement != arrangement)
                .then(|| WidgetRegistry::arranged(&arrangement, state.output.as_deref()))
        });
        if let Some(widgets) = rearranged {
            popup::dismiss(cx, bar);
            bar.rearrange(cx, widgets, arrangement);
        }
        sources.update(cx, |sources| sources.settings = settings);
        reshape(cx, bar, sources);
    });
    let appearance_watch = crownconfig::watch_section(Appearance::SECTION, appearance);
    follow(cx, appearance_watch, move |cx, appearance: Appearance| {
        sources.update(cx, |sources| {
            sources.fallback_height = appearance.bar_height
        });
        reshape(cx, bar, sources);
    });
}

/// Gives the bar the shape its sources now describe: the strip is laid out
/// again, the surface resized and the space it reserves moved. A panel that is
/// up is put away, since it hangs from the edge that moved.
fn reshape(cx: &mut Cx, bar: Bar, sources: Store<ShapeSources>) {
    let wanted = sources.with(cx, |sources| {
        BarConfig::new(&sources.settings, sources.fallback_height)
    });
    let current = bar.config.with_untracked(cx, |config| *config);
    let next = current.reshaped_to(wanted);
    if next == current {
        return;
    }
    bar.config.set(cx, next);
    popup::dismiss(cx, bar);
    cx.set_layer_exclusive_zone(exclusive_zone(&next));
}

/// Waits for the next edit of a section, applies it, and waits again.
fn follow<T>(cx: &mut Cx, mut watch: SectionWatch<T>, apply: impl Fn(&mut Cx, T) + Copy + 'static)
where
    T: Clone + Send + Sync + 'static,
{
    let next = async move {
        let value = watch.changed().await;
        (watch, value)
    };
    cx.spawn(next, move |cx, (watch, value)| {
        apply(cx, value);
        follow(cx, watch, apply);
    });
}
