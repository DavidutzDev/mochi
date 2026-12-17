//! Every drawn control of the kit on one layer-shell window, laid out like
//! `gallery.qml` beside it, for comparing the two renderers on headless
//! Sway: `crates/mochi-ui-kit/examples/gallery.sh` runs both and takes the
//! screenshots.
//!
//! `cargo run -p mochi-ui-kit --example gallery [OUTPUT]` opens it on the
//! output named OUTPUT (default HEADLESS-1).

use std::time::{Duration, Instant};

use gpui::layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions};
use gpui::{
    App, Bounds, Context, FontWeight, IntoElement, Render, ScrollHandle, Task, Window,
    WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, div, point,
    prelude::*, px, rgb, size,
};
use mochi_ui_kit::clock_time::{ClockTime, Parts};
use mochi_ui_kit::edge_light::edge_light;
use mochi_ui_kit::gradient::{Direction, alpha, fallback, gradient, rounded_gradient, stop};
use mochi_ui_kit::rich_text::rich_text;
use mochi_ui_kit::rolling_text::rolling_text;
use mochi_ui_kit::scroll::scroll_area;
use mochi_ui_kit::shapes::{
    BarGeometry, IslandBox, IslandGeometry, ShapeKind, SpanGeometry, bar_shape,
    expressive_shape, island_shape, span_shape,
};
use mochi_ui_kit::stacked_time::stacked_time;
use mochi_ui_kit::symbol::{self, symbol};
use mochi_ui_kit::wavy::{wavy_progress, wavy_ring};

// design: the gallery is a test page; its sizes are the QML defaults.
const GAP: f32 = 12.;

struct Gallery {
    started: Instant,
    seek: f32,
    list: ScrollHandle,
    _pulse: Task<()>,
}

impl Gallery {
    fn new(cx: &mut Context<Self>) -> Self {
        // The Ticker's pulse: 30 times a second.
        let pulse = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(33))
                    .await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        });
        let list = ScrollHandle::new();
        Self {
            started: Instant::now(),
            seek: 0.3,
            list,
            _pulse: pulse,
        }
    }
}

fn label(text: &'static str) -> impl IntoElement {
    div()
        .text_size(px(11.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(fallback::muted())
        .child(text)
}

fn card() -> gpui::Div {
    div()
        .relative()
        .bg(fallback::surface())
        .rounded(px(20.))
        .p(px(16.))
        .flex()
        .flex_col()
        .gap(px(GAP))
}

impl Render for Gallery {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = self.started.elapsed().as_secs_f64() * 1000.;
        let names: Vec<&str> = symbol::drawn_names().collect();
        let row = || div().flex().flex_row().flex_wrap().gap(px(6.));

        let symbols = card()
            .w(px(600.))
            .child(label("Symbols: font, filled, drawn"))
            .child(row().children(names.iter().map(|n| symbol(n.to_string()).size(22.).filled(false))))
            .child(
                row().children(
                    names
                        .iter()
                        .map(|n| symbol(n.to_string()).size(22.).filled(true)),
                ),
            )
            .child(
                row().children(
                    names
                        .iter()
                        .map(|n| symbol(n.to_string()).size(22.).drawn(true)),
                ),
            )
            .child(label("Material names and theme icons"))
            .child(
                row().children(
                    [
                        "timer",
                        "wb_sunny",
                        "rocket_launch",
                        "firefox",
                        "utilities-terminal",
                        "org.gnome.Nautilus",
                    ]
                    .map(|n| symbol(n).size(32.)),
                ),
            );

        let shapes = card()
            .w(px(600.))
            .child(label("Expressive shapes"))
            .child(row().gap(px(GAP)).children(ShapeKind::ALL.map(|kind| {
                expressive_shape(kind).size(48.).child(
                    div()
                        .text_size(px(15.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(gpui::black())
                        .child("17"),
                )
            })))
            .child(
                row()
                    .gap(px(GAP))
                    .child(expressive_shape(ShapeKind::Cookie).size(52.).angle(20.))
                    .child(expressive_shape(ShapeKind::Burst).size(52.).lobes(8))
                    .child(
                        expressive_shape(ShapeKind::Pill)
                            .box_size(120., 52.)
                            .color(fallback::raised()),
                    ),
            );

        let island = |attached: f32, side: f32, flip_y: bool| {
            let mut geometry = IslandGeometry::new(110., 34., 17.);
            geometry.attached = attached;
            geometry.side_attached = side;
            geometry.ear_radius = 10.;
            geometry.flip_y = flip_y;
            div()
                .relative()
                .w(px(110.))
                .h(px(34.))
                .child(island_shape(geometry).color(gpui::black()).border(alpha(
                    fallback::foreground(),
                    0.3,
                )))
        };
        let islands = card()
            .w(px(600.))
            .child(label("Island shapes: floating, notch, corner, bottom"))
            .child(
                div()
                    .flex()
                    .gap(px(20.))
                    .px(px(10.))
                    .child(island(0., 0., false))
                    .child(island(1., 0., false))
                    .child(island(1., 1., false))
                    .child(island(1., 0., true)),
            );

        let hanging = IslandBox {
            x: 140.,
            y: 0.,
            width: 120.,
            height: 70.,
            radius: 20.,
            shown: true,
        };
        let strips = card()
            .w(px(420.))
            .child(label("Bar and Span"))
            .child(
                div()
                    .relative()
                    .w(px(388.))
                    .h(px(80.))
                    .bg(rgb(0x303446))
                    .child(bar_shape(BarGeometry {
                        width: 0.,
                        height: 0.,
                        thickness: 34.,
                        island: hanging,
                        flip_y: false,
                        ear_radius: 10.,
                    })),
            )
            .child(
                div()
                    .relative()
                    .w(px(388.))
                    .h(px(90.))
                    .bg(rgb(0x303446))
                    .child(span_shape(SpanGeometry {
                        start: 40.,
                        end: 350.,
                        strip_near: 6.,
                        thickness: 34.,
                        island: Some(IslandBox { y: 6., ..hanging }),
                        attached: 0.,
                        ..Default::default()
                    })),
            );

        let entity = cx.entity();
        let progress = card()
            .w(px(420.))
            .child(label("WavyProgress: playing, paused, still"))
            .child(
                wavy_progress("seek", self.seek)
                    .playing(true)
                    .now(now)
                    .on_moved({
                        let entity = entity.clone();
                        move |value, _, cx| entity.update(cx, |g, cx| {
                            g.seek = value;
                            cx.notify();
                        })
                    }),
            )
            .child(wavy_progress("paused", 0.6).now(now))
            .child(
                wavy_progress("still", 0.45)
                    .playing(true)
                    .interactive(false)
                    .thickness(6.)
                    .fill(fallback::accent())
                    .now(now),
            )
            .child(label("WavyRing"))
            .child(
                row()
                    .gap(px(GAP))
                    .child(wavy_ring("r0", 0.))
                    .child(wavy_ring("r1", 0.35))
                    .child(
                        wavy_ring("r2", 0.75).size(64.).child(
                            div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child("75%"),
                        ),
                    )
                    .child(wavy_ring("r3", 1.))
                    .child(wavy_ring("r4", 0.6).wavy(false).color(fallback::foreground())),
            );

        let edges = card()
            .w(px(420.))
            .child(edge_light("working").working(true).now(now))
            .child(label("EdgeLight: working, and a flash below"))
            .child(
                card()
                    .bg(fallback::raised())
                    .h(px(40.))
                    .child(edge_light("flash").flashed_at(Some(
                        self.started + Duration::from_millis((now as u64 / 2000) * 2000),
                    ))),
            );

        let list = card()
            .w(px(260.))
            .child(label("Scroll area with soft edges"))
            .child(
                scroll_area("list")
                    .track(&self.list)
                    .h(px(150.))
                    .fade_color(fallback::surface())
                    .content(|el| el.gap(px(4.)))
                    .children((1..=20).map(|i| {
                        div()
                            .flex_none()
                            .h(px(28.))
                            .px(px(10.))
                            .rounded(px(8.))
                            .bg(fallback::raised())
                            .flex()
                            .items_center()
                            .text_size(px(13.))
                            .child(format!("Row {i}"))
                    })),
            );

        let parts = Parts {
            hours: 9,
            minutes: 41,
            seconds: 7,
            day: 3,
            date: 7,
            month: 9,
            year: 2026,
        };
        let tokyo = ClockTime::new(
            &serde_json::json!({"zones": {"Asia/Tokyo": 32400}}),
            "Asia/Tokyo",
        );
        let times = card()
            .child(label("RollingText, StackedTime, ClockTime"))
            .child(
                row()
                    .gap(px(GAP))
                    .items_center()
                    .child(rolling_text("percent", "42%").size(20.))
                    .child(rolling_text("clock", parts.time(false, false)).size(20.)),
            )
            .child(
                row()
                    .gap(px(GAP))
                    .child(
                        div().bg(fallback::raised()).child(
                            stacked_time("small", parts.hour(false), "41")
                                .date(parts.date(true))
                                .size(64., 96.),
                        ),
                    )
                    .child(
                        div().bg(fallback::raised()).child(
                            stacked_time("big", "09", "41")
                                .size(140., 200.)
                                .color(fallback::accent()),
                        ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .text_size(px(13.))
                            .child(parts.date(false))
                            .child(format!("{} {}", parts.time(true, true), parts.half()))
                            .child(format!("{} is known: {}", tokyo.city(), tokyo.known())),
                    ),
            );

        let texts = card()
            .w(px(420.))
            .child(label("Rich text"))
            .child(
                div().text_size(px(13.)).text_color(fallback::muted()).child(rich_text(
                    "rich",
                    "<b>Ada</b> sent <i>the notes</i> &amp; a <a href=\"https://example.org\">link</a>.<br>Second line, <s>struck</s> and <u>underlined</u>.",
                )),
            )
            .child(label("Gradients: hues, and a fade"))
            .child(
                div().h(px(16.)).child(rounded_gradient(
                    Direction::Horizontal,
                    &[
                        stop(0., rgb(0xff0000)),
                        stop(0.167, rgb(0xffff00)),
                        stop(0.333, rgb(0x00ff00)),
                        stop(0.5, rgb(0x00ffff)),
                        stop(0.667, rgb(0x0000ff)),
                        stop(0.833, rgb(0xff00ff)),
                        stop(1., rgb(0xff0000)),
                    ],
                    px(8.),
                )),
            )
            .child(div().h(px(16.)).child(gradient(
                Direction::Horizontal,
                &[stop(0., fallback::accent()), stop(1., alpha(fallback::accent(), 0.))],
            )));

        div()
            .size_full()
            .bg(rgb(0x101012))
            .p(px(16.))
            .flex()
            .gap(px(GAP))
            .font_family("Inter")
            .text_color(fallback::foreground())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(GAP))
                    .child(symbols)
                    .child(shapes)
                    .child(islands),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(GAP))
                    .child(progress)
                    .child(edges)
                    .child(texts)
                    .child(strips),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(GAP))
                    .child(list)
                    .child(times),
            )
    }
}

fn main() {
    let wanted = std::env::args().nth(1).unwrap_or_else(|| "HEADLESS-1".to_owned());
    gpui_platform::application().run(move |cx: &mut App| {
        symbol::load_fonts(cx, None);
        let display = cx
            .displays()
            .into_iter()
            .find(|d| d.name().as_deref() == Some(wanted.as_str()))
            .map(|d| d.id());
        let options = WindowOptions {
            titlebar: None,
            display_id: display,
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(0.), px(0.)),
                size: size(px(1560.), px(860.)),
            })),
            window_background: WindowBackgroundAppearance::Opaque,
            kind: WindowKind::LayerShell(LayerShellOptions {
                namespace: "mochi-gallery".into(),
                anchor: Anchor::TOP | Anchor::LEFT,
                layer: Layer::Top,
                margin: Some((px(20.), px(0.), px(0.), px(20.))),
                keyboard_interactivity: KeyboardInteractivity::None,
                ..Default::default()
            }),
            ..Default::default()
        };
        let window = cx.open_window(options, |_, cx| cx.new(Gallery::new));
        cx.spawn(async move |cx| {
            match window.await {
                Ok(window) => {
                    // Scroll the list halfway, so both fades show.
                    let _ = window.update(cx, |gallery, _, cx| {
                        gallery.list.set_offset(point(px(0.), px(-110.)));
                        cx.notify();
                    });
                }
                Err(error) => {
                    log::error!("could not open the gallery: {error}");
                    cx.update(|cx| cx.quit());
                }
            }
        })
        .detach();
    });
}
