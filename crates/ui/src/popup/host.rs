//! Where the panel is drawn: the whole surface, above the bar's ground and
//! below its pills, so a panel comes out from behind the pill it belongs to.
//!
//! The panel is one rounded body whose bounds, corners and tilt are sprung
//! (see [`super::motion`]). Everything that has to agree with it follows the
//! same frame: the body laid out at the shape, turned in perspective on the
//! GPU, the rows stretched onto it from its corner, and the material the
//! compositor renders *under* it — the blur, its vibrancy and the refractive
//! rim, which a translucent surface cannot do for itself because what sits
//! behind it belongs to other clients. The body is opaque until the glass
//! comes in, and stays opaque on a compositor that will not blur: a
//! translucent panel over an unblurred wallpaper is not readable.

use crownui::{
    ext::{Modifier, StyleProp},
    kit::INTER_FAMILY,
    prelude::{
        Listeners, Material, MaterialBlur, PointerEvents, Runtime, Styled, TRANSPARENT, Vector,
        View, bind, component, for_each, keyed, show, vstack, zstack,
    },
};

use super::{PANEL_WIDTH, close, motion::Frame, ready, rows, sheen::sheen};
use crate::{
    frames::animate,
    pill::nothing,
    state::Bar,
    theme,
    util::{signal::set_if_changed, theme::provide_derived_theme},
};
use crownbar_widgets::animation::SpringProfile;

/// Backdrop blur asked of the compositor, in logical px: deep enough that
/// what is behind the panel is only its colors.
const BLUR_RADIUS: f32 = 56.0;
/// Chroma multiplier on the blurred backdrop: above 1 is the vibrancy that
/// makes a wallpaper's color glow through the smoked glass rather than grey out.
const BLUR_VIBRANCY: f32 = 1.8;
/// Width of the refractive rim just inside the panel's edge, and of the
/// specular line drawn over it.
const RIM: f32 = 1.5;
/// How far rows slide when the panel moves to another pill, in logical px.
const SLIDE: f32 = PANEL_WIDTH / 3.0;

pub fn panel_host(bar: Bar) -> impl View {
    let present = bar.popup.present;
    let open = move || {
        zstack((wakeup(bar), backdrop(bar), body(bar)))
            .absolute()
            .inset(0.0)
            .pointer_events_none()
    };
    zstack(show(present, open, nothing).absolute().inset(0.0))
        .absolute()
        .inset(0.0)
        .pointer_events_none()
}

/// An invisible view that is built again for each distinct pair of panel height
/// and surface size. Its build wakes the frame clock when the panel has both a
/// height and room, which is what a panel that waited for them needs.
fn wakeup(bar: Bar) -> impl View {
    keyed(
        move |runtime| {
            let height = bar.popup.height.get(runtime);
            let surface = bar.surface.get(runtime);
            (
                height.to_bits(),
                surface.width.to_bits(),
                surface.height.to_bits(),
            )
        },
        move |cx, _| {
            if ready(cx, bar) {
                animate(cx, bar, 0);
            }
            nothing()
        },
    )
    .display_none()
}

/// While a panel is up the whole area takes the pointer, so a click outside
/// the panel is a dismissal rather than a click through to what is behind.
fn backdrop(bar: Bar) -> impl View {
    vstack(())
        .absolute()
        .inset(0.0)
        .modifier(panel_input(bar))
        .on_click(move |cx, _| close(cx, bar))
}

fn panel_input(bar: Bar) -> Modifier {
    Modifier::Bound(Box::new(move |runtime| {
        pointer_events(bar.popup.owner.get(runtime).is_some())
    }))
}

fn pointer_events(active: bool) -> StyleProp {
    StyleProp::PointerEvents(if active {
        PointerEvents::Auto
    } else {
        PointerEvents::None
    })
}

fn body(bar: Bar) -> impl View {
    let frame = bar.popup.frame;
    component(move |cx| {
        let capabilities = cx.platform_capabilities();
        let blurred = cx.memo(move |runtime| capabilities.get(runtime).materials);
        let read = move |runtime: &mut Runtime, field: fn(&Frame) -> f64| {
            frame.with(runtime, |frame| field(frame) as f32)
        };
        // Whole px: the compositor cuts the blur from the body's shape in
        // whole px, and a body between them would leave a sliver of either
        // along its far edges while it moves.
        let shape = move |runtime: &mut Runtime| frame.with(runtime, |frame| frame.bounds.round());
        let made_of = bar.popup.material;
        provide_derived_theme(cx, move |runtime| {
            bar.palette.get(runtime).panel(made_of.get(runtime)).1
        });
        let radius = cx.memo(move |runtime| read(runtime, |frame| frame.radius));
        zstack((sheen(bar, RIM, radius), rows_layer(bar)))
            .absolute()
            .left(bind(move |runtime| shape(runtime).x0 as f32))
            .top(bind(move |runtime| shape(runtime).y0 as f32))
            .w(bind(move |runtime| shape(runtime).width() as f32))
            .h(bind(move |runtime| shape(runtime).height() as f32))
            .rounded(bind(move |runtime| radius.get(runtime)))
            .overflow_hidden()
            .modifier(Modifier::Bound(Box::new(move |runtime| {
                StyleProp::Origin(Vector::new(read(runtime, |frame| frame.vanishing_x), 0.5))
            })))
            .rotate_x(bind(move |runtime| read(runtime, |frame| frame.pitch)))
            .perspective(bind(move |runtime| {
                read(runtime, |frame| frame.perspective)
            }))
            .bg(bind(move |runtime| {
                let (glass, _) = bar.palette.get(runtime).panel(made_of.get(runtime));
                let body = glass.body;
                let solid = theme::opaque(body);
                if blurred.get(runtime) {
                    solid.lerp(body, frame.with(runtime, |frame| frame.glass))
                } else {
                    solid
                }
            }))
            .opacity(bind(move |runtime| {
                frame.with(runtime, |frame| frame.alpha)
            }))
            .modifier(Modifier::Bound(Box::new(move |runtime| {
                StyleProp::Material(if blurred.get(runtime) {
                    frame.with(runtime, |frame| material(frame.glass, frame.alpha))
                } else {
                    None
                })
            })))
            .modifier(panel_input(bar))
    })
}

/// Fits the rows for the target size and scales them from the body's corner.
/// A panel switch slides the next rows in as the preceding rows slide out.
fn rows_layer(bar: Bar) -> impl View {
    let popup = bar.popup;
    let frame = popup.frame;
    keyed(
        move |runtime| popup.shown.get(runtime),
        move |cx, shown| {
            let arrival = Vector::new(popup.slide.with_untracked(cx, |slide| *slide) * SLIDE, 0.0);
            let rows = cx.signal(Vec::new());
            let declared = cx.signal((0.0, false));
            set_if_changed(cx, bar.popup.measured, 0.0);
            if let Some(index) = shown {
                cx.effect(move |runtime| {
                    bar.popup.content.get(runtime);
                    if popup.owner.get(runtime) != Some(index) {
                        return;
                    }
                    let spec = bar
                        .state
                        .update(runtime, |state| state.widgets.popup(index, &state.services))
                        .unwrap_or_default();
                    let shape = (rows::height(&spec), rows::sizes_itself(&spec));
                    set_if_changed(runtime, declared, shape);
                    set_if_changed(runtime, bar.popup.material, spec.material);
                    set_if_changed(runtime, rows, rows::keyed(spec));
                });
                cx.effect(move |runtime| {
                    let (height, sizes_itself) = declared.get(runtime);
                    let measured = bar.popup.measured.get(runtime);
                    // Nothing to spring toward until the self-sized rows have
                    // been laid out once.
                    let height = match (sizes_itself, measured > 0.0) {
                        (false, _) => height,
                        (true, true) => height + measured,
                        (true, false) => 0.0,
                    };
                    set_if_changed(runtime, bar.popup.height, height);
                });
            }
            vstack(
                for_each(rows, |row| row.key, move |cx, row| rows::view(cx, bar, row))
                    .flex_col()
                    .gap(rows::ROW_GAP),
            )
            .absolute()
            .top(0.0)
            .left(0.0)
            .w(PANEL_WIDTH)
            .py(rows::PAD_Y)
            .font_family(INTER_FAMILY)
            .translate(bind(move |runtime| {
                let owner = popup.owner.get(runtime);
                let leaving = owner.is_some() && owner != shown;
                let offset = if leaving {
                    -popup.slide.get(runtime) * SLIDE
                } else {
                    0.0
                };
                Vector::new(offset, 0.0)
            }))
            .enter(move |style| style.opacity(0.0).translate(arrival))
            .exit(|style| style.opacity(0.0))
            .transition(SpringProfile::SNAPPY.curve())
        },
    )
    .absolute()
    .top(0.0)
    .left(0.0)
    .w(PANEL_WIDTH)
    .h(bind(move |runtime| popup.height.get(runtime)))
    .origin(0.0, 0.0)
    .scale_x(bind(move |runtime| {
        frame.with(runtime, |frame| frame.scale().0 as f32)
    }))
    .scale_y(bind(move |runtime| {
        frame.with(runtime, |frame| frame.scale().1 as f32)
    }))
    .opacity(bind(move |runtime| frame.with(runtime, |frame| frame.rows)))
    .modifier(Modifier::Bound(Box::new(move |runtime| {
        let owner = popup.owner.get(runtime);
        let active = owner.is_some()
            && owner == popup.shown.get(runtime)
            && frame.with(runtime, |frame| frame.rows == 1.0);
        pointer_events(active)
    })))
}

/// What the compositor renders under the panel. The blur comes up with the
/// glass — a radius that tracks it keeps the wallpaper from going frosted
/// before the panel is flat on it — and squaring it lets the blur, and the
/// rim with it, reach zero while the rows are still just visible.
///
/// The blur takes its corners from the body's own shape. A corner radius here
/// would round the whole layer surface — the bar included — so there is none.
///
/// The blur also follows the body's opacity, so it never shows behind a body
/// that has faded out. At a radius of zero there is no material at all.
fn material(glass: f32, alpha: f32) -> Option<Material> {
    let strength = glass.clamp(0.0, 1.0);
    let radius = BLUR_RADIUS * strength * strength * alpha.clamp(0.0, 1.0);
    (radius > 0.0).then_some(Material {
        corner_radius: 0.0,
        border_width: RIM,
        blur: Some(MaterialBlur {
            radius,
            tint: TRANSPARENT,
            saturation: 1.0 + (BLUR_VIBRANCY - 1.0) * strength,
        }),
        shadow: None,
    })
}
