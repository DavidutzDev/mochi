//! `Card.qml`: the control center's card. The time left in a ring, with
//! buttons to pause and stop, or the length of a focus session and a button
//! to start one.

use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use mochi_ui_kit::button::{Tone, button, icon_button};
use mochi_ui_kit::rolling_text::rolling_text;
use mochi_ui_kit::ticker::now_ms;
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, Value, ViewInit, payload,
};
use serde::Deserialize;

use crate::MODULE;
use crate::countdown::{Count, Tick};
use crate::ring::ring;

#[derive(Debug, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Payload {
    pub sessions: u32,
    pub focus_minutes: u64,
}

impl Default for Payload {
    fn default() -> Self {
        Self {
            sessions: 0,
            focus_minutes: 25,
        }
    }
}

// design: Card.qml's ring is 34 pixels with a 3 pixel line
const RING: f32 = 34.;
const LINE: f32 = 3.;

pub(crate) struct Card {
    payload: Payload,
    count: Count,
    tick: Tick,
}

/// The line under the time: what runs, or how many sessions are done.
pub(crate) fn status(count: &Count, sessions: u32, ready: &str) -> String {
    if count.running() {
        return if count.paused {
            format!("{}, paused", count.what())
        } else {
            count.what()
        };
    }
    match sessions {
        0 => ready.into(),
        1 => "1 session done".into(),
        n => format!("{n} sessions done"),
    }
}

impl MochiView for Card {
    fn new(value: &Value, _init: ViewInit, _window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {
            payload: payload(value),
            count: Count::of(value),
            tick: Tick::default(),
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.payload = payload(value);
        self.count = Count::of(value);
        cx.notify();
    }
}

impl Render for Card {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = now_ms();
        let count = &self.count;
        self.tick.set_running(count.counting(now), cx);
        let t = cx.theme();
        let tint = if count.paused {
            t.muted
        } else if count.resting() {
            t.success
        } else {
            t.accent
        };
        let progress = if count.running() {
            count.progress(now)
        } else {
            0.
        };
        let time = if count.running() {
            count.text(now)
        } else {
            format!("{}:00", self.payload.focus_minutes)
        };
        let buttons = if count.running() {
            let paused = count.paused;
            div()
                .flex()
                .items_center()
                .gap(px(2.)) // design: Card.qml's button spacing
                .child(
                    icon_button("pause", if paused { "play" } else { "pause" })
                        .size(16.)
                        .on_click(move |_, _, cx| {
                            let action = if paused { "resume" } else { "pause" };
                            cx.daemon().command("timer", action, [] as [&str; 0]);
                        }),
                )
                .child(icon_button("stop", "stop").size(16.).on_click(|_, _, cx| {
                    cx.daemon().command("timer", "stop", [] as [&str; 0]);
                }))
        } else {
            div().flex().items_center().child(
                button("start")
                    .text("Start")
                    .icon("play")
                    .tone(Tone::Accent)
                    .on_click(|_, _, cx| {
                        cx.daemon().command("timer", "start", [] as [&str; 0]);
                    }),
            )
        };
        div()
            .w_full()
            .h(t.row_height)
            .flex()
            .items_center()
            .child(ring(RING, LINE, progress, tint, t.raised))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .ml(t.space_medium)
                    .mr(t.space_small)
                    .flex()
                    .flex_col()
                    .child(
                        rolling_text("time", time)
                            .color(if count.running() {
                                t.foreground
                            } else {
                                t.muted
                            })
                            .size(f32::from(t.text_title))
                            .weight(t.weight_title),
                    )
                    .child(
                        t.text(status(count, self.payload.sessions, "Ready"))
                            .overflow_hidden()
                            .text_ellipsis()
                            .text_size(t.text_caption)
                            .text_color(t.muted),
                    ),
            )
            .child(buttons)
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Card>(MODULE, "Card");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The module's state as the card gets it, `publish` in
    /// `modules/timer/src/lib.rs`, while idle.
    #[test]
    fn the_payload_parses() {
        let value = json!({
            "phase": "idle", "sessions": 2, "focus_minutes": 50, "timers": [],
            "presets": [{"text": "5m", "label": "5 min"}], "more_label": "+1 min",
            "alarm": {"sound": true, "focus_sound": true, "volume": 80, "sound_file": "", "own_command": false},
        });
        let parsed: Payload = payload(&value);
        assert_eq!(
            parsed,
            Payload {
                sessions: 2,
                focus_minutes: 50
            }
        );
        let count = Count::of(&value);
        assert_eq!(status(&count, parsed.sessions, "Ready"), "2 sessions done");
        assert_eq!(status(&count, 1, "Ready"), "1 session done");
        assert_eq!(status(&count, 0, "Ready to focus"), "Ready to focus");
        let paused = Count::of(&json!({"phase": "focus", "paused": true}));
        assert_eq!(status(&paused, 0, "Ready"), "Focus, paused");
        assert_eq!(payload::<Payload>(&Value::Null), Payload::default());
    }
}
