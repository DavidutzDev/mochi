//! `Overlay.qml`: the picker over one monitor. The screen frozen the moment
//! it opened, and a magnifier at the pointer with the pixels around it, the
//! one under the pointer outlined, and its hex. A click picks it; Escape or
//! a right click cancels.
//!
//! What's drawn here is scaled to logical pixels, so it isn't where the
//! colors come from. The module copied every screen as the picker opened;
//! the overlay sends the pointer's place in the screen's own pixels and gets
//! the pixels around it back, and a click picks from that copy.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use gpui::AppContext as _;
use gpui::{
    ClickEvent, Context, CursorStyle, FocusHandle, FontFeatures, InteractiveElement as _,
    IntoElement, KeyDownEvent, MouseButton, MouseMoveEvent, ParentElement as _, Pixels, Point,
    Render, Size, StatefulInteractiveElement as _, Styled as _, Task, Window, black, div, px,
    transparent_black, white,
};
use mochi_ui_kit::gradient::alpha;
use mochi_ui_kit::outputs::Outputs;
use mochi_ui_kit::screencopy::{Screencopy, Source, screencopy_view_of};
use mochi_ui_kit::{ActiveTheme as _, DaemonExt as _, MochiView, Registry, Value, ViewInit, payload};
use serde::Deserialize;

use crate::MODULE;
use crate::picked::swatch;

/// A screen's size in its own pixels.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Copied {
    width: f64,
    height: f64,
}

/// What the module sent for the pointer, from the last `hover`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Lens {
    output: String,
    /// The pixels around the pointer, row by row, `#rrggbb` or "" off the
    /// screen.
    cells: Vec<String>,
    hex: Option<String>,
    swatch: Option<String>,
}

#[derive(Debug, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    screens: HashMap<String, Copied>,
    cells: usize,
    lens: Option<Lens>,
}

impl Default for Payload {
    fn default() -> Self {
        Self {
            screens: HashMap::new(),
            cells: 11,
            lens: None,
        }
    }
}

// design: Overlay.qml's sizes
const CELL: f32 = 12.;
const GAP: f32 = 24.;
const LABEL_HEIGHT: f32 = 28.;
const LABEL_SWATCH: f32 = 14.;
/// `Timer { interval: 16 }`: at most one hover a frame.
const HOVER: Duration = Duration::from_millis(16);

/// The pixel under a logical point, in the screen's own pixels, as
/// `pixel()` finds it: scaled by the copy's size over the overlay's, and
/// kept on the copy.
fn pixel(at: Point<f32>, overlay: Size<f32>, copied: Option<Copied>) -> (i64, i64) {
    let ratio = |copied: f64, logical: f32| {
        if logical > 0. {
            copied / f64::from(logical)
        } else {
            1.
        }
    };
    let (ratio_x, ratio_y, last_x, last_y) = match copied {
        Some(copied) => (
            ratio(copied.width, overlay.width),
            ratio(copied.height, overlay.height),
            copied.width - 1.,
            copied.height - 1.,
        ),
        None => (1., 1., 0., 0.),
    };
    let x = (f64::from(at.x) * ratio_x).floor().min(last_x).max(0.);
    let y = (f64::from(at.y) * ratio_y).floor().min(last_y).max(0.);
    (x as i64, y as i64)
}

/// Where the magnifier goes: below and right of the pointer, or above and
/// left where it would run off the overlay.
fn place(pointer: Point<f32>, magnifier: Size<f32>, overlay: Size<f32>) -> Point<f32> {
    let x = if pointer.x + GAP + magnifier.width > overlay.width {
        pointer.x - GAP - magnifier.width
    } else {
        pointer.x + GAP
    };
    let y = if pointer.y + GAP + magnifier.height > overlay.height {
        pointer.y - GAP - magnifier.height
    } else {
        pointer.y + GAP
    };
    Point { x, y }
}

fn logical(size: Size<Pixels>) -> Size<f32> {
    Size {
        width: f32::from(size.width),
        height: f32::from(size.height),
    }
}

pub(crate) struct Overlay {
    payload: Payload,
    output: String,
    /// The monitor, frozen as the overlay opened.
    frozen: gpui::Entity<Screencopy>,
    has_content: bool,
    /// Whether the overlay covers the monitor, as of the last frame.
    covering: bool,
    /// The pointer, while it is over the overlay.
    pointer: Option<Point<Pixels>>,
    overlay: Size<Pixels>,
    hover: Option<Task<()>>,
    asked: Option<(i64, i64)>,
    focus: FocusHandle,
}

impl Overlay {
    fn copied(&self) -> Option<Copied> {
        self.payload.screens.get(&self.output).copied()
    }

    fn here(&self) -> (i64, i64) {
        let at = self.pointer.unwrap_or_default();
        pixel(
            Point {
                x: f32::from(at.x),
                y: f32::from(at.y),
            },
            logical(self.overlay),
            self.copied(),
        )
    }

    fn send(&self, action: &str, cx: &mut Context<Self>) {
        let (x, y) = self.here();
        cx.daemon().command(
            MODULE,
            action,
            [self.output.clone(), x.to_string(), y.to_string()],
        );
    }

    fn cancel(&self, cx: &mut Context<Self>) {
        cx.daemon().command(MODULE, "cancel", Vec::<String>::new());
    }

    /// Starts the hover timer unless it runs.
    fn hovered(&mut self, cx: &mut Context<Self>) {
        if self.hover.is_some() {
            return;
        }
        self.hover = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HOVER).await;
            let _ = this.update(cx, |this, cx| {
                this.hover = None;
                if this.pointer.is_none() {
                    return;
                }
                let at = this.here();
                if this.asked == Some(at) {
                    return;
                }
                this.asked = Some(at);
                this.send("hover", cx);
            });
        }));
    }

    fn moved(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let entered = self.pointer.is_none();
        self.pointer = Some(event.position);
        self.hovered(cx);
        // The magnifier follows the pointer; it shows once the module has
        // answered.
        if entered || self.lens().is_some() {
            cx.notify();
        }
    }

    fn lens(&self) -> Option<&Lens> {
        self.pointer?;
        self.payload
            .lens
            .as_ref()
            .filter(|lens| lens.output == self.output)
    }

    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" => self.cancel(cx),
            "enter" | "kp_enter" if self.pointer.is_some() => self.send("select", cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn magnifier(&self, lens: &Lens, cx: &Context<Self>) -> impl IntoElement + use<> {
        let t = cx.theme();
        let cells = self.payload.cells;
        let side = cells as f32 * CELL + 4.;
        let size = Size {
            width: side,
            height: side + LABEL_HEIGHT + 8.,
        };
        let pointer = self.pointer.unwrap_or_default();
        let at = place(
            Point {
                x: f32::from(pointer.x),
                y: f32::from(pointer.y),
            },
            size,
            logical(self.overlay),
        );
        let faint = alpha(t.foreground, 0.1);
        let grid = div()
            .flex()
            .flex_wrap()
            .w(px(cells as f32 * CELL))
            .h(px(cells as f32 * CELL))
            .children((0..cells * cells).map(|index| {
                let fill = lens
                    .cells
                    .get(index)
                    .and_then(|cell| swatch(cell))
                    .unwrap_or(transparent_black());
                // Qt draws a border beside the fill, over what is behind it, so
                // the faint line darkens on the lens instead of lightening the cell.
                div()
                    .flex_none()
                    .size(px(CELL))
                    .border_1()
                    .border_color(faint)
                    .child(div().size_full().bg(fill))
            }));
        // The pixel picked, outlined in black and white so it shows on any
        // color.
        // Insets count from inside the lens's 2 pixel border.
        let middle = (side - (CELL + 2.)) / 2. - 2.;
        let outline = div()
            .absolute()
            .left(px(middle - 1.))
            .top(px(middle - 1.))
            .size(px(CELL + 4.))
            .border_1()
            .border_color(black())
            .child(
                div()
                    .size(px(CELL + 2.))
                    .border_1()
                    .border_color(white()),
            );
        let lens_box = div()
            .relative()
            .size(px(side))
            .rounded(t.radius_control)
            .bg(t.background)
            .border_2()
            .border_color(t.foreground)
            .flex()
            .items_center()
            .justify_center()
            .child(grid)
            .child(outline);
        let label = div()
            .h(px(LABEL_HEIGHT))
            .px(px(10.)) // design: the row's implicitWidth + 20
            .rounded_full()
            .bg(t.background)
            .flex()
            .items_center()
            .gap(t.space_small)
            .child(
                div()
                    .flex_none()
                    .size(px(LABEL_SWATCH))
                    .rounded_full()
                    .border_1()
                    .border_color(t.border)
                    .child(
                        div().size_full().rounded_full().bg(lens
                            .swatch
                            .as_deref()
                            .and_then(swatch)
                            .unwrap_or(transparent_black())),
                    ),
            )
            .child(
                t.text(lens.hex.clone().unwrap_or_default())
                    .text_size(t.text_caption)
                    .font_features(FontFeatures(Arc::new(vec![("tnum".into(), 1)]))),
            );
        div()
            .absolute()
            .left(px(at.x))
            .top(px(at.y))
            .w(px(size.width))
            .flex()
            .flex_col()
            .items_center()
            .gap(t.space_small)
            .child(lens_box)
            .child(label)
    }
}

impl MochiView for Overlay {
    fn new(value: &Value, init: ViewInit, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let output = init
            .output
            .as_ref()
            .map(|output| output.to_string())
            .unwrap_or_else(|| init.window.output.to_string());
        let frozen = cx.new(|cx| Screencopy::new(Source::Output(output.clone()), cx));
        cx.observe(&frozen, |this: &mut Self, frozen, cx| {
            this.has_content = frozen.read(cx).image().is_some();
            cx.notify();
        })
        .detach();
        // Every monitor's overlay asks for the keyboard; the compositor
        // gives it to one, and whatever takes it here gives it back.
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        cx.on_blur(&focus, window, |this: &mut Self, window, cx| {
            let focus = this.focus.clone();
            window.defer(cx, move |window, cx| window.focus(&focus, cx));
        })
        .detach();
        Self {
            payload: payload(value),
            output,
            frozen,
            has_content: false,
            covering: false,
            pointer: None,
            overlay: Size::default(),
            hover: None,
            asked: None,
            focus,
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.payload = payload(value);
        cx.notify();
    }

    fn ready(&self) -> bool {
        self.covering && self.has_content
    }
}

impl Render for Overlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.overlay = window.viewport_size();
        let screen = Outputs::display(&self.output, cx).map(|display| display.bounds().size);
        let covering = screen.is_none_or(|screen| self.overlay.height >= screen.height);
        if covering != self.covering {
            self.covering = covering;
            // The island asks `ready` before this view draws: once more.
            cx.on_next_frame(window, |_, _, cx| cx.notify());
        }
        let frozen = (covering && self.has_content).then(|| {
            let view = screencopy_view_of(self.frozen.clone()).absolute().top_0().left_0();
            match screen {
                Some(screen) => view.w(screen.width).h(screen.height),
                None => view.size_full(),
            }
        });
        let magnifier = self.lens().map(|lens| self.magnifier(lens, cx));
        div()
            .id("colors-overlay")
            .key_context("ColorsOverlay")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .cursor(CursorStyle::Crosshair)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_move(cx.listener(Self::moved))
            .on_hover(cx.listener(|this, hover: &bool, _, cx| {
                if *hover {
                    this.hovered(cx);
                } else {
                    this.pointer = None;
                }
                cx.notify();
            }))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.send("select", cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, _, cx| this.cancel(cx)),
            )
            .children(frozen)
            .children(magnifier)
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Overlay>(MODULE, "Overlay");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// What `Picker::payload` and `lens` in `modules/colors/src/lib.rs` send.
    #[test]
    fn the_payload_parses() {
        let parsed: Payload = payload(&json!({
            "screens": { "DP-1": { "width": 3840, "height": 2160 } },
            "cells": 11,
            "lens": {
                "output": "DP-1", "x": 0, "y": 9,
                "cells": ["", "#1e1e2e"],
                "hex": "#1E1E2E", "swatch": "#1e1e2e"
            }
        }));
        assert_eq!(
            parsed.screens.get("DP-1"),
            Some(&Copied {
                width: 3840.,
                height: 2160.
            })
        );
        assert_eq!(parsed.cells, 11);
        let lens = parsed.lens.unwrap_or_default();
        assert_eq!(lens.output, "DP-1");
        assert_eq!(lens.cells, ["", "#1e1e2e"]);
        assert_eq!(lens.hex.as_deref(), Some("#1E1E2E"));
    }

    #[test]
    fn a_lens_off_the_screen_has_no_hex() {
        let parsed: Payload = payload(&json!({
            "screens": {}, "cells": 11,
            "lens": { "output": "DP-1", "cells": [], "hex": null, "swatch": null }
        }));
        assert_eq!(parsed.lens.and_then(|lens| lens.hex), None);
        let parsed: Payload = payload(&json!({ "screens": {}, "cells": 11, "lens": null }));
        assert_eq!(parsed.lens, None);
    }

    #[test]
    fn the_pointer_maps_to_the_copy() {
        let overlay = Size {
            width: 1600.,
            height: 900.,
        };
        let copied = Some(Copied {
            width: 3200.,
            height: 1800.,
        });
        assert_eq!(pixel(Point { x: 10.4, y: 20.6 }, overlay, copied), (20, 41));
        assert_eq!(pixel(Point { x: 1600., y: 900. }, overlay, copied), (3199, 1799));
        assert_eq!(pixel(Point { x: -3., y: 5. }, overlay, copied), (0, 10));
        assert_eq!(pixel(Point { x: 50., y: 60. }, overlay, None), (0, 0));
    }

    #[test]
    fn the_magnifier_stays_on_screen() {
        let overlay = Size {
            width: 1600.,
            height: 900.,
        };
        let size = Size {
            width: 136.,
            height: 172.,
        };
        assert_eq!(
            place(Point { x: 100., y: 100. }, size, overlay),
            Point { x: 124., y: 124. }
        );
        assert_eq!(
            place(Point { x: 1500., y: 800. }, size, overlay),
            Point {
                x: 1340.,
                y: 604.
            }
        );
    }
}
