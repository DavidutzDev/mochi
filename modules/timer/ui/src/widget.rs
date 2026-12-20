//! `Widget.qml`: the focus timer as a desktop widget. The time left big
//! inside a ring that empties as the phase runs, what's running under it,
//! and buttons to pause or resume and to stop. The ring waves while it
//! counts down and lies flat while paused. With nothing running, the length
//! of a focus session in an empty ring and a button to start one.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    Context, IntoElement, ParentElement as _, Pixels, Render, Size, Styled as _, Window, canvas,
    div,
};
use mochi_ui_kit::button::{Tone, button};
use mochi_ui_kit::rolling_text::rolling_text;
use mochi_ui_kit::ticker::now_ms;
use mochi_ui_kit::wavy::wavy_ring;
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, Value, ViewInit, payload,
};

use crate::MODULE;
use crate::card::{Payload, status};
use crate::countdown::{Count, Tick};

// design: Button.qml's height, under the ring
const BUTTON_HEIGHT: f32 = 30.;

pub(crate) struct Widget {
    payload: Payload,
    count: Count,
    tick: Tick,
    /// The widget's box at the last paint, which the ring's size follows.
    measured: Rc<Cell<Size<Pixels>>>,
}

/// The ring's side in a `width` by `height` box: what's left over the
/// buttons and the gap above them.
fn ring_size(width: f32, height: f32, gap: f32) -> f32 {
    width.min(height - BUTTON_HEIGHT - gap).max(0.)
}

impl MochiView for Widget {
    fn new(value: &Value, _init: ViewInit, _window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {
            payload: payload(value),
            count: Count::of(value),
            tick: Tick::default(),
            measured: Rc::default(),
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.payload = payload(value);
        self.count = Count::of(value);
        cx.notify();
    }
}

impl Render for Widget {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = now_ms();
        let count = &self.count;
        self.tick.set_running(count.counting(now), cx);
        let entity = cx.entity_id();
        let measured = self.measured.clone();
        let t = cx.theme();
        let box_size = self.measured.get();
        let size = ring_size(
            f32::from(box_size.width),
            f32::from(box_size.height),
            f32::from(t.space_medium),
        );
        let running = count.running();
        let paused = count.paused;
        let color = if paused {
            t.muted
        } else if count.resting() {
            t.success
        } else {
            t.accent
        };
        let time = if running {
            count.text(now)
        } else {
            format!("{}:00", self.payload.focus_minutes)
        };
        let text_size = (size * 0.2)
            .min(f32::from(t.text_display))
            .max(f32::from(t.text_title));
        let inside = div()
            .flex()
            .flex_col()
            .items_center()
            .child(
                rolling_text("time", time)
                    .color(if running { t.foreground } else { t.muted })
                    .family(t.display_family.clone())
                    .weight(t.weight_title)
                    .size(text_size),
            )
            .child(
                t.text(status(count, self.payload.sessions, "Ready to focus"))
                    .text_size(t.text_caption)
                    .text_color(t.muted)
                    .font_weight(t.weight_label),
            );
        let buttons = if running {
            div()
                .flex()
                .gap(t.space_small)
                .child(
                    button("pause")
                        .icon(if paused { "play" } else { "pause" })
                        .tone(if paused { Tone::Accent } else { Tone::Neutral })
                        .on_click(move |_, _, cx| {
                            let action = if paused { "resume" } else { "pause" };
                            cx.daemon().command("timer", action, [] as [&str; 0]);
                        }),
                )
                .child(button("stop").icon("stop").on_click(|_, _, cx| {
                    cx.daemon().command("timer", "stop", [] as [&str; 0]);
                }))
        } else {
            div().flex().child(
                button("start")
                    .text("Start focus")
                    .icon("play")
                    .tone(Tone::Accent)
                    .on_click(|_, _, cx| {
                        cx.daemon().command("timer", "start", [] as [&str; 0]);
                    }),
            )
        };
        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .child(
                // Measures the box, for the ring's size.
                canvas(
                    move |bounds, _, cx| {
                        if measured.get() != bounds.size {
                            measured.set(bounds.size);
                            cx.notify(entity);
                        }
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .inset_0()
                .size_full(),
            )
            .child(
                wavy_ring("ring", if running { count.progress(now) } else { 0. })
                    .size(size)
                    .thickness((size * 0.06).max(4.))
                    .wavy(running && !paused)
                    .color(color)
                    .child(inside),
            )
            .child(div().mt(t.space_medium).child(buttons))
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Widget>(MODULE, "Widget");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The module's state while a break runs, `publish` in
    /// `modules/timer/src/lib.rs`.
    #[test]
    fn the_payload_parses() {
        let value = json!({
            "phase": "break", "sessions": 3, "focus_minutes": 25, "paused": false,
            "ends_ms": 300_000.0, "left_ms": 300_000.0, "total_ms": 300_000.0,
            "timers": [], "presets": [], "more_label": "+1 min", "alarm": null,
        });
        let parsed: Payload = payload(&value);
        assert_eq!(parsed.sessions, 3);
        let count = Count::of(&value);
        assert!(count.resting());
        assert_eq!(status(&count, 3, "Ready to focus"), "Break");
    }

    #[test]
    fn the_ring_takes_what_the_buttons_leave() {
        assert_eq!(ring_size(200., 200., 8.), 162.);
        assert_eq!(ring_size(100., 300., 8.), 100.);
        assert_eq!(ring_size(100., 20., 8.), 0.);
    }
}
