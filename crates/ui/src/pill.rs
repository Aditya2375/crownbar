//! One widget on the bar: a fully rounded capsule around its glyph and label.
//!
//! The capsule's fill fades in under the pointer and stays on while the
//! widget's panel is up; the label shifts under the pointer alone. A tinted
//! pill is a chip with a wash of its own, strengthened the same way, and a
//! live activity's capsule is its island: black, the same over any
//! wallpaper, or its app's color when it has one, deepened the same way. All of it is transitions the render
//! thread runs, so hovering costs the UI thread one signal write.

mod chip;

use crownplugin_proto::Part;
use crownui::{
    ext::{Kind, Listener, NodeId, StyleProp},
    kit::INTER_FAMILY,
    prelude::{
        AnyView, Cx, Element, Memo, Rect, Role, Runtime, Semantic, Signal, Styled, View, bind,
        canvas, keyed, show, text, vstack,
    },
};
use kurbo::{Affine, Point};

use crate::{
    frames::animate,
    icons, island, popup, remote,
    scene::{Fill, Scene},
    state::Bar,
    theme::{FONT_SIZE, FONT_WEIGHT, HIGHLIGHT_DROP, Ink, PILL_PAD_X, PillState},
    util::{capsule::capsule_crescent, pixel::snap_span},
};
use crownbar_widgets::{Icon, animation::SpringProfile, bit};

const ICON_LABEL_GAP: f32 = 6.0;
const LABEL_LINE_HEIGHT: f32 = 1.2;
/// A live activity's island keeps this much of the bar clear above and below
/// it, so it reads as a chip on the bar rather than a cut in it.
const ISLAND_INSET: f32 = 4.0;
/// An island is never shorter than this, so its marks still fit in it.
const ISLAND_MIN_HEIGHT: f32 = 24.0;

pub struct PillKind {
    bar: Bar,
    index: usize,
}

/// The pill of widget `index`, named `id` for screen readers and agents.
pub fn pill(bar: Bar, index: usize, id: String) -> Element<PillKind> {
    Element::new(PillKind { bar, index })
        .role(Role::Button)
        .label(id)
        .flex_row()
        .items_center()
        .h(bind(move |runtime| height(runtime, bar, index)))
        .shrink(0.0)
        .px(PILL_PAD_X)
        .rounded(bind(move |runtime| height(runtime, bar, index) / 2.0))
        .pointer_events_auto()
        .transition(SpringProfile::SNAPPY.curve())
}

/// The bar's full height, or less for a live activity's island.
fn height(runtime: &mut Runtime, bar: Bar, index: usize) -> f32 {
    let bar_height = bar.config.get(runtime).bar_height as f32;
    if bar.read(runtime, index, |widget| widget.island().is_some()) {
        (bar_height - 2.0 * ISLAND_INSET)
            .max(ISLAND_MIN_HEIGHT)
            .min(bar_height)
    } else {
        bar_height
    }
}

/// What a glyph needs drawn: nothing, an ordinary glyph, or the battery,
/// which prints its reading over its own cell.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Glyph {
    None,
    Plain,
    Battery,
}

impl Kind for PillKind {
    const NAME: &'static str = "pill";

    fn mount(self, cx: &mut Cx, node: NodeId) {
        let Self { bar, index } = self;
        let hovered = cx.signal(false);
        let active = cx.memo(move |runtime| bar.popup.owner.get(runtime) == Some(index));
        let lit = cx.memo(move |runtime| hovered.get(runtime));
        let icon = cx.memo(move |runtime| bar.read(runtime, index, |widget| widget.icon()));
        let rect = cx.observe_rect(node);
        bar.pills.update(cx, |pills| {
            pills.rects.insert(index, rect);
        });
        let accent = cx.memo(move |runtime| bar.read(runtime, index, |widget| widget.accent()));
        let is_island =
            cx.memo(move |runtime| bar.read(runtime, index, |widget| widget.island().is_some()));
        let app_color = cx.memo(move |runtime| {
            bar.read(runtime, index, |widget| {
                widget
                    .island()
                    .and_then(|face| island::app_color::of(&face.activity))
            })
        });
        let ink = cx.memo(move |runtime| {
            let rect = rect.get(runtime);
            let span = bar.span_of(runtime, rect);
            bar.palette.get(runtime).pill_ink(span, accent.get(runtime))
        });
        let state = cx.memo(move |runtime| {
            if active.get(runtime) {
                PillState::Active
            } else if hovered.get(runtime) {
                PillState::Hovered
            } else {
                PillState::Rest
            }
        });

        for listener in [
            Listener::PointerEnter(Box::new(move |cx, _| hovered.set(cx, true))),
            Listener::PointerLeave(Box::new(move |cx, _| hovered.set(cx, false))),
            Listener::Click(Box::new(move |cx, event| {
                event.stop_propagation();
                press(cx, bar, index, node);
            })),
        ] {
            cx.add_listener(node, listener);
        }
        cx.bind_style(node, move |runtime| {
            let palette = bar.palette.get(runtime);
            let fill = match (is_island.get(runtime), app_color.get(runtime)) {
                (true, Some(_)) => None,
                (true, None) => Some(palette.island.fill(state.get(runtime))),
                (false, _) => Some(palette.pill_fill(state.get(runtime), accent.get(runtime))),
            };
            StyleProp::Background(fill)
        });
        cx.bind_style(node, move |runtime| {
            let palette = bar.palette.get(runtime);
            let shadow = match is_island.get(runtime) {
                true => Some(palette.island.shadow),
                false => accent
                    .get(runtime)
                    .map(|accent| palette.chips.look(accent).shadow),
            };
            StyleProp::Shadow(shadow)
        });

        let label =
            cx.memo(move |runtime| bar.read(runtime, index, |widget| widget.label().to_owned()));
        cx.set_children(
            node,
            (
                chip::wash(bar, accent, state),
                chip::app_wash(app_color, state),
                rim(bar, is_island),
                glyph(bar, icon, ink, rect),
                label_view(icon, label, lit, ink),
                plugin(bar, index, lit, ink),
                island_view(bar, index),
            ),
        );
    }
}

/// A widget with a panel opens it; one without gets the click.
fn press(cx: &mut Cx, bar: Bar, index: usize, node: NodeId) {
    let pill = cx
        .tree()
        .get(node)
        .map(|pill| {
            let rect = pill.geometry().window_rect;
            kurbo::Rect::new(
                f64::from(rect.min_x()),
                f64::from(rect.min_y()),
                f64::from(rect.max_x()),
                f64::from(rect.max_y()),
            )
        })
        .unwrap_or_default();
    let open_here = bar
        .popup
        .owner
        .with_untracked(cx, |owner| *owner == Some(index));
    let has_panel = open_here
        || bar
            .state
            .update(cx, |state| state.widgets.has_popup(index, &state.services));
    if has_panel {
        popup::toggle(cx, bar, index, pill);
        return;
    }
    if bar
        .state
        .update(cx, |state| state.widgets.click(index, &state.services))
    {
        bar.touch(cx, bit(index));
        animate(cx, bar, bit(index));
    }
}

fn glyph(bar: Bar, icon: Memo<Icon>, ink: Memo<Ink>, rect: Signal<Rect>) -> impl View {
    keyed(
        move |runtime| match icon.get(runtime) {
            Icon::None => Glyph::None,
            Icon::Battery(_) => Glyph::Battery,
            _ => Glyph::Plain,
        },
        move |cx, kind| match kind {
            Glyph::None => nothing(),
            Glyph::Plain => canvas(move |runtime, size, list| {
                let (icon, ink) = (icon.get(runtime), ink.get(runtime));
                let palette = bar.palette.get(runtime);
                let (x, y) = (size.width * 0.5, size.height * 0.5);
                icons::draw(&mut Scene::new(list), icon, x, y, ink.fg, &palette);
            })
            .w(icons::ICON_BOX)
            .h_full()
            .boxed(),
            Glyph::Battery => battery(bar, icon, ink, rect, cx.scale_factor()),
        },
    )
    .h_full()
}

/// A plugin's pill: its tree, rebuilt only when a new revision of it lands.
fn plugin(bar: Bar, index: usize, lit: Memo<bool>, ink: Memo<Ink>) -> impl View {
    keyed(
        move |runtime| {
            bar.read(runtime, index, |widget| {
                widget
                    .plugin_surface()
                    .and_then(|surface| surface.version(Part::Main))
            })
        },
        move |cx, version| {
            let surface = version.and_then(|_| {
                bar.state.with(cx, |state| {
                    state
                        .widgets
                        .widget(index)
                        .and_then(|widget| widget.plugin_surface().cloned())
                })
            });
            surface.map_or_else(nothing, |surface| remote::pill(cx, bar, &surface, lit, ink))
        },
    )
    .h_full()
}

/// The light along an island's top inside edge.
fn rim(bar: Bar, is_island: Memo<bool>) -> impl View {
    show(
        bind(move |runtime| is_island.get(runtime)),
        move || {
            canvas(move |runtime, size, list| {
                let color = bar.palette.get(runtime).island.rim;
                let bounds =
                    kurbo::Rect::new(0.0, 0.0, f64::from(size.width), f64::from(size.height));
                let crescent = capsule_crescent(bounds, HIGHLIGHT_DROP);
                Scene::new(list).fill(Fill::NonZero, Affine::IDENTITY, color, None, &crescent);
            })
            .absolute()
            .inset(0.0)
            .pointer_events_none()
            .boxed()
        },
        nothing,
    )
}

/// A live activity's chip: its island, rebuilt only when the island or how
/// it is shown changes.
fn island_view(bar: Bar, index: usize) -> impl View {
    keyed(
        move |runtime| {
            bar.read(runtime, index, |widget| {
                widget.island().map(|face| face.version())
            })
        },
        move |cx, version| {
            let face = version.and_then(|_| {
                bar.state.with(cx, |state| {
                    state
                        .widgets
                        .widget(index)
                        .and_then(|widget| widget.island())
                })
            });
            face.map_or_else(nothing, |face| island::chip(bar, face))
        },
    )
    .h_full()
}

/// The battery cell, its reading drawn into it, as wide as its accessory has
/// grown. The cell sits on whole device pixels, `pill` being where the canvas
/// starts on the surface, so its top and bottom edges are equally sharp.
fn battery(
    bar: Bar,
    icon: Memo<Icon>,
    ink: Memo<Ink>,
    pill: Signal<Rect>,
    scale: Signal<f32>,
) -> AnyView {
    canvas(move |runtime, size, list| {
        let Icon::Battery(battery) = icon.get(runtime) else {
            return;
        };
        let (palette, ink) = (bar.palette.get(runtime), ink.get(runtime));
        let (center_y, height) = snap_span(
            f64::from(size.height) * 0.5,
            icons::BATTERY_HEIGHT,
            f64::from(pill.get(runtime).min_y()),
            f64::from(scale.get(runtime)),
        );
        let left = f64::from(size.width) * (1.0 - height / icons::BATTERY_HEIGHT) * 0.5;
        icons::draw_battery(
            &mut Scene::new(list),
            Point::new(left, center_y),
            height,
            battery,
            ink.fg,
            &palette,
        );
    })
    .h_full()
    .w(bind(move |runtime| icons::advance(icon.get(runtime))))
    .boxed()
}

fn label_view(icon: Memo<Icon>, label: Memo<String>, lit: Memo<bool>, ink: Memo<Ink>) -> impl View {
    show(
        bind(move |runtime| label.with(runtime, |label| !label.is_empty())),
        move || {
            label_text(label)
                .text_color(bind(move |runtime| {
                    let ink = ink.get(runtime);
                    if lit.get(runtime) {
                        ink.fg_hover
                    } else {
                        ink.fg
                    }
                }))
                .ml(bind(move |runtime| {
                    if matches!(icon.get(runtime), Icon::None) {
                        0.0
                    } else {
                        ICON_LABEL_GAP
                    }
                }))
        },
        nothing,
    )
}

fn label_text(label: Memo<String>) -> Element<impl Kind> {
    text(label)
        .font_family(INTER_FAMILY)
        .text_size(FONT_SIZE)
        .font_weight(FONT_WEIGHT)
        .leading(LABEL_LINE_HEIGHT)
}

/// A branch that takes no space.
pub fn nothing() -> AnyView {
    vstack(()).display_none().boxed()
}
