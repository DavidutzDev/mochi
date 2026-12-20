//! `Screen.qml`: the switchable screen the app shares. A live copy of the
//! chosen screen, window or area, as large as fits, centered on black. The
//! pointer shows in it. Picking another source in the picker changes it
//! here.

use std::time::Duration;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AppContext as _, Bounds, Context, Entity, IntoElement, ObjectFit, ParentElement as _, Render,
    Styled as _, StyledImage as _, Subscription, Task, Window, div, img, point, px, rgb, size,
};
use mochi_ui_kit::outputs::Outputs;
use mochi_ui_kit::screencopy::{Screencopy, Source};
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, Value, ViewInit, payload};
use serde::Deserialize;

use crate::MODULE;
use crate::picker::hypr;

/// What the copy shows, as `switch.rs`'s `Source::to_json` writes it.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Shared {
    kind: String,
    output: String,
    address: String,
    title: String,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

/// The share module's state, `Session::payload`; `null` while nothing is
/// shared.
#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    output: String,
    source: Option<Shared>,
}

/// What to copy for `shared`, when it can be copied.
fn capture(shared: &Shared) -> Option<Source> {
    match shared.kind.as_str() {
        "window" => hypr::window_address(&shared.address).map(Source::HyprlandWindow),
        "screen" | "area" if !shared.output.is_empty() => {
            Some(Source::Output(shared.output.clone()))
        }
        _ => None,
    }
}

/// Where the whole capture goes in a `room` sized screen, so `part` of it
/// (in the capture's logical pixels) fills as much as fits, centered.
fn placement(room: (f32, f32), part: Bounds<f32>, whole: (f32, f32)) -> Bounds<f32> {
    let scale = (room.0 / part.size.width.max(1.)).min(room.1 / part.size.height.max(1.));
    Bounds {
        origin: point(
            (room.0 - part.size.width * scale) / 2. - part.origin.x * scale,
            (room.1 - part.size.height * scale) / 2. - part.origin.y * scale,
        ),
        size: size(whole.0 * scale, whole.1 * scale),
    }
}

/// How often the corner under the copy changes color while a share runs.
const TICK: Duration = Duration::from_millis(100);

struct Copy {
    source: Source,
    copy: Entity<Screencopy>,
    _frames: Subscription,
}

pub(crate) struct Screen {
    payload: Payload,
    copy: Option<Copy>,
    /// The corner's color: `#010101` or black.
    lit: bool,
    tick: Option<Task<()>>,
}

impl Screen {
    /// Starts, changes or stops the copy and the tick for the payload.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let wanted = self.payload.source.as_ref().and_then(capture);
        match (wanted, &self.copy) {
            (None, _) => self.copy = None,
            (Some(source), Some(have)) if have.source == source => {}
            (Some(source), _) => {
                let copy =
                    cx.new(|cx| Screencopy::with_options(source.clone(), true, true, None, cx));
                let frames = cx.observe(&copy, |_, _, cx| cx.notify());
                self.copy = Some(Copy {
                    source,
                    copy,
                    _frames: frames,
                });
            }
        }
        self.follow_tick(cx);
    }

    /// Hyprland reports a capture as stopped once half a second passes
    /// without a frame, and this monitor renders only when something on it
    /// changes. A still source would make the app's capture look stopped,
    /// and the share would end under it (#7). While a share runs, a corner
    /// under the copy changes color ten times a second, so the monitor
    /// renders and the app's capture gets a frame each time.
    fn follow_tick(&mut self, cx: &mut Context<Self>) {
        if self.payload.source.is_none() {
            self.tick = None;
            return;
        }
        if self.tick.is_some() {
            return;
        }
        self.tick = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                let flipped = this.update(cx, |this, cx| {
                    this.lit = !this.lit;
                    cx.notify();
                });
                if flipped.is_err() {
                    return;
                }
            }
        }));
    }
}

impl MochiView for Screen {
    fn new(value: &Value, _init: ViewInit, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        Outputs::watch(cx);
        let mut this = Self {
            payload: payload(value),
            copy: None,
            lit: false,
            tick: None,
        };
        this.follow(cx);
        this
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.payload = payload(value);
        self.follow(cx);
        cx.notify();
    }
}

impl Render for Screen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let viewport = window.viewport_size();
        let room = (f32::from(viewport.width), f32::from(viewport.height));
        let shared = self.payload.source.clone();
        let copy = self.copy.as_ref().map(|copy| copy.copy.read(cx));
        // A closed window ends its copy with an error: nothing to show then.
        let errored = copy.is_some_and(|copy| copy.error().is_some());
        let image = copy.filter(|_| !errored).and_then(|copy| copy.image());
        // The screen's logical size, for a screen or an area of one.
        let screen = shared
            .as_ref()
            .filter(|shared| shared.kind != "window")
            .and_then(|shared| Outputs::display(&shared.output, cx))
            .map(|display| {
                let size = display.bounds().size;
                (f32::from(size.width), f32::from(size.height))
            });
        // The window's size is its copy's, in pixels.
        let copied = image.as_ref().map(|image| {
            let size = image.size(0);
            (size.width.0 as f32, size.height.0 as f32)
        });
        // QML's `captureSource === null`: what's shared is gone.
        let missing = shared.as_ref().is_some_and(|shared| {
            self.copy.is_none() || errored || (shared.kind != "window" && screen.is_none())
        });
        let shown = match &shared {
            Some(shared) if shared.kind == "window" => image.is_some(),
            Some(_) => image.is_some() && screen.is_some(),
            None => false,
        };
        let placed = shared.as_ref().filter(|_| shown).and_then(|shared| {
            let whole = if shared.kind == "window" {
                copied.unwrap_or((1., 1.))
            } else {
                screen?
            };
            let part = match shared.kind.as_str() {
                "area" => Bounds {
                    origin: point(shared.x, shared.y),
                    size: size(shared.width, shared.height),
                },
                "screen" => Bounds {
                    origin: point(0., 0.),
                    size: size(whole.0, whole.1),
                },
                _ => {
                    let (w, h) = copied.unwrap_or((1., 1.));
                    Bounds {
                        origin: point(0., 0.),
                        size: size(w.max(1.), h.max(1.)),
                    }
                }
            };
            Some(placement(room, part, whole))
        });
        let t = cx.theme();
        div()
            .size_full()
            .relative()
            .overflow_hidden()
            // The corner, under the copy.
            .child(
                div()
                    .absolute()
                    .right_0()
                    .bottom_0()
                    // design: Screen.qml's 2 pixel corner
                    .size(px(2.))
                    // design: under the copy, or on its black edge
                    .bg(if self.lit {
                        rgb(0x010101)
                    } else {
                        rgb(0x000000) // design: black, as in Screen.qml
                    }),
            )
            .when_some(placed.zip(image), |el, (at, image)| {
                el.child(
                    img(image)
                        .absolute()
                        .left(px(at.origin.x))
                        .top(px(at.origin.y))
                        .w(px(at.size.width))
                        .h(px(at.size.height))
                        .object_fit(ObjectFit::Fill),
                )
            })
            // What's shared went away, like a closed window.
            .when(missing, |el| {
                el.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            t.text(
                                "Nothing to show: pick something else from Mochi's sharing bubble",
                            )
                            // design: drawn into the shared video, always on black
                            .text_color(rgb(0x8a8a8a))
                            // design: read from a whole screen shared in a call
                            .text_size(px(28.)),
                        ),
                )
            })
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Screen>(MODULE, "Screen");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// `Session::payload` in `modules/share/src/switch.rs`, for each source.
    #[test]
    fn the_session_payload_parses() {
        let screen: Payload = payload(&json!({
            "output": "MOCHI-SHARE",
            "source": {"kind": "screen", "output": "DP-3"}
        }));
        assert_eq!(screen.output, "MOCHI-SHARE");
        let shared = screen.source.unwrap_or_default();
        assert_eq!(shared.kind, "screen");
        assert_eq!(capture(&shared), Some(Source::Output("DP-3".into())));

        let area: Payload = payload(&json!({
            "output": "MOCHI-SHARE",
            "source": {"kind": "area", "output": "DP-3", "x": 10, "y": 20, "width": 300, "height": 200}
        }));
        let shared = area.source.unwrap_or_default();
        assert_eq!(
            (shared.x, shared.y, shared.width, shared.height),
            (10., 20., 300., 200.)
        );

        let window: Payload = payload(&json!({
            "output": "MOCHI-SHARE",
            "source": {"kind": "window", "address": "0x64764aeb6e70", "title": "Docs"}
        }));
        assert_eq!(window.source.unwrap_or_default().title, "Docs");

        let none: Payload = payload(&Value::Null);
        assert_eq!(none.source, None);
    }

    #[test]
    fn the_part_fills_as_much_as_fits_centered() {
        // A whole 2560x1440 screen on a 1920x1080 monitor.
        let whole = Bounds {
            origin: point(0., 0.),
            size: size(2560., 1440.),
        };
        let at = placement((1920., 1080.), whole, (2560., 1440.));
        assert_eq!(at.origin, point(0., 0.));
        assert_eq!(at.size, size(1920., 1080.));
        // An area 640x720 at (100, 0): scaled 1.5, its left edge centered.
        let part = Bounds {
            origin: point(100., 0.),
            size: size(640., 720.),
        };
        let at = placement((1920., 1080.), part, (2560., 1440.));
        assert_eq!(at.size, size(3840., 2160.));
        assert_eq!(at.origin, point((1920. - 960.) / 2. - 150., 0.));
    }
}
