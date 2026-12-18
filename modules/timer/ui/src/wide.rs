//! `Wide.qml`: the timer's bubble with text, for `wide = true` in
//! `[bubbles.timer]`. A small ring and the time left to the second, after a
//! custom timer's label, and "+N" for the other timers it stands for.

use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use mochi_ui_kit::rolling_text::rolling_text;
use mochi_ui_kit::ticker::now_ms;
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, Value, ViewInit, payload};
use serde::Deserialize;

use crate::MODULE;
use crate::bubble::tint;
use crate::countdown::{Count, Tick};
use crate::ring::ring;

#[derive(Debug, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    count: u32,
    label: String,
}

impl Default for Payload {
    fn default() -> Self {
        Self {
            count: 1,
            label: String::new(),
        }
    }
}

// design: Wide.qml is 26 pixels tall, its ring 14, its label at most 96 wide
const HEIGHT: f32 = 26.;
const RING: f32 = 14.;
const LABEL_WIDTH: f32 = 96.;

pub(crate) struct Wide {
    payload: Payload,
    count: Count,
    tick: Tick,
}

/// What the pointer resting on it shows beside it.
fn tooltip(count: &Count) -> String {
    let paused = if count.paused { ", paused" } else { "" };
    let click = if count.paused { "resume" } else { "pause" };
    format!("{}{paused}\nClick to {click}", count.what())
}

impl Wide {
    #[allow(dead_code)] // until the kit's views can give their tooltip
    pub(crate) fn tooltip(&self) -> String {
        tooltip(&self.count)
    }
}

impl MochiView for Wide {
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

impl Render for Wide {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = now_ms();
        self.tick.set_running(self.count.counting(now), cx);
        let t = cx.theme();
        let tint = tint(&self.count, t);
        let label = if self.count.custom() {
            self.payload.label.clone()
        } else {
            String::new()
        };
        div()
            .flex_none()
            .h(px(HEIGHT))
            .px(t.space_medium)
            .flex()
            .items_center()
            .justify_center()
            .gap(t.space_small)
            .child(ring(RING, 2., self.count.progress(now), tint, t.raised))
            .when(!label.is_empty(), |row| {
                row.child(
                    t.text(label)
                        .max_w(px(LABEL_WIDTH))
                        .overflow_hidden()
                        .text_ellipsis()
                        .text_size(t.text_caption)
                        .text_color(t.muted),
                )
            })
            .child(
                rolling_text("left", self.count.text(now))
                    .color(if self.count.paused {
                        t.muted
                    } else {
                        t.foreground
                    })
                    .size(f32::from(t.text_caption))
                    .weight(t.weight_title),
            )
            .when(self.payload.count > 1, |row| {
                row.child(
                    t.text(format!("+{}", self.payload.count - 1))
                        .text_size(t.text_caption)
                        .text_color(t.muted),
                )
            })
    }
}

use gpui::prelude::FluentBuilder as _;

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Wide>(MODULE, "Wide");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The focus session's bubble payload, `focus_payload` in
    /// `modules/timer/src/lib.rs`, and a custom timer's.
    #[test]
    fn the_payload_parses() {
        let focus = json!({
            "phase": "focus", "sessions": 1, "focus_minutes": 25, "paused": true,
            "ends_ms": 10.0, "left_ms": 600_000.0, "total_ms": 1_500_000.0,
        });
        assert_eq!(payload::<Payload>(&focus), Payload::default());
        assert_eq!(
            tooltip(&Count::of(&focus)),
            "Focus, paused\nClick to resume"
        );
        let custom = json!({
            "phase": "timer", "id": 2, "label": "Pasta", "name": "Pasta", "paused": false,
            "ends_ms": 10.0, "left_ms": 10.0, "total_ms": 600_000.0, "count": 2,
        });
        assert_eq!(
            payload::<Payload>(&custom),
            Payload {
                count: 2,
                label: "Pasta".into()
            }
        );
        assert_eq!(tooltip(&Count::of(&custom)), "Pasta\nClick to pause");
    }
}
