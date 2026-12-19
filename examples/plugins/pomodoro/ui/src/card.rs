//! `Card.qml`: the control center's card. The time left and buttons for
//! the timer, or the length of a session and a button to start one.

use mochi_sdk::gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div};
use mochi_sdk::ui::button::{Tone, button};
use mochi_sdk::ui::rolling_text::rolling_text;
use mochi_sdk::ui::{ActiveTheme as _, DaemonExt as _, MochiView, Value, ViewInit, payload};
use serde::Deserialize;

use crate::clock;
use crate::ring::{progress, ring};

/// The plugin's published state: `publish` in `src/main.rs`.
#[derive(Debug, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Payload {
    pub phase: String,
    pub left: i64,
    pub total: i64,
    pub paused: bool,
    pub sessions: u32,
    pub focus_minutes: u32,
}

impl Default for Payload {
    fn default() -> Self {
        Self {
            phase: "idle".into(),
            left: 0,
            total: 0,
            paused: false,
            sessions: 0,
            focus_minutes: 25,
        }
    }
}

impl Payload {
    fn running(&self) -> bool {
        self.phase != "idle"
    }

    /// The line under the time.
    fn status(&self) -> String {
        let sessions = match self.sessions {
            1 => "1 session".to_owned(),
            n => format!("{n} sessions"),
        };
        if !self.running() {
            return format!("Ready · {sessions} done");
        }
        let what = if self.phase == "break" {
            "Break"
        } else {
            "Focus"
        };
        if self.paused {
            format!("{what}, paused")
        } else {
            what.to_owned()
        }
    }
}

// design: Card.qml's ring is 34 pixels with a 3 pixel line
const RING: f32 = 34.;
const LINE: f32 = 3.;

/// `mochi ipc pomodoro <action>`, as the buttons send it.
fn command(
    action: &'static str,
) -> impl Fn(&mochi_sdk::gpui::ClickEvent, &mut Window, &mut mochi_sdk::gpui::App) {
    move |_, _, cx| cx.daemon().command(crate::MODULE, action, [] as [&str; 0])
}

pub(crate) struct Card {
    payload: Payload,
}

impl MochiView for Card {
    fn new(value: &Value, _init: ViewInit, _window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {
            payload: payload(value),
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.payload = payload(value);
        cx.notify();
    }
}

impl Render for Card {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let p = &self.payload;
        let running = p.running();
        let time = if running {
            clock::format(p.left)
        } else {
            format!("{} min", p.focus_minutes)
        };
        let shown = if running {
            progress(p.left, p.total)
        } else {
            0.
        };
        let tint = if p.paused { t.muted } else { t.accent };
        let buttons = div().flex().items_center().gap(t.space_small);
        let buttons = if running {
            buttons
                .child(
                    button("pause")
                        .icon(if p.paused { "play" } else { "pause" })
                        .on_click(command("pause")),
                )
                .child(button("stop").icon("stop").on_click(command("stop")))
        } else {
            buttons.child(
                button("start")
                    .text("Start")
                    .tone(Tone::Accent)
                    .on_click(command("start")),
            )
        };
        div()
            .w_full()
            .h(t.row_height)
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(t.space_medium)
                    .child(ring(RING, LINE, shown, tint, t.muted))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                rolling_text("time", time)
                                    .size(f32::from(t.text_title))
                                    .weight(t.weight_title),
                            )
                            .child(
                                t.text(p.status())
                                    .text_size(t.text_caption)
                                    .text_color(t.muted),
                            ),
                    ),
            )
            .child(buttons)
    }
}

#[cfg(test)]
mod tests {
    use mochi_sdk::json;

    use super::*;

    /// `publish` in `src/main.rs`, idle and running.
    #[test]
    fn the_payload_parses_and_says_what_runs() {
        let idle: Payload = payload(&json!({
            "phase": "idle", "focus_minutes": 50, "sessions": 1
        }));
        assert!(!idle.running());
        assert_eq!(idle.focus_minutes, 50);
        assert_eq!(idle.status(), "Ready · 1 session done");

        let paused: Payload = payload(&json!({
            "phase": "break", "left": 120, "total": 300, "paused": true, "sessions": 2
        }));
        assert!(paused.running());
        assert_eq!(paused.status(), "Break, paused");
        assert_eq!(payload::<Payload>(&Value::Null), Payload::default());
    }
}
