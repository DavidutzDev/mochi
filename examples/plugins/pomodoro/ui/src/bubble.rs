//! `Bubble.qml`: the countdown while a timer runs, a ring and the time
//! left. Muted while paused, plain during a break.

use mochi_sdk::gpui::{
    Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px,
};
use mochi_sdk::ui::rolling_text::rolling_text;
use mochi_sdk::ui::{ActiveTheme as _, MochiView, Value, ViewInit, payload};
use serde::Deserialize;

use crate::clock;
use crate::ring::{progress, ring};

/// What the backend's `bubble_payload` sends.
#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Payload {
    pub phase: String,
    pub left: i64,
    pub total: i64,
    pub paused: bool,
}

// design: Bubble.qml is 26 pixels tall, 6 a side around a 15 pixel ring
// with a 2 pixel line
const HEIGHT: f32 = 26.;
const SIDE: f32 = 6.;
const RING: f32 = 15.;
const LINE: f32 = 2.;

pub(crate) struct Bubble {
    payload: Payload,
}

impl MochiView for Bubble {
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

impl Render for Bubble {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let p = &self.payload;
        let tint = if p.paused {
            t.muted
        } else if p.phase == "break" {
            t.foreground
        } else {
            t.accent
        };
        div()
            .h(px(HEIGHT))
            .px(px(SIDE))
            .flex()
            .items_center()
            .justify_center()
            .gap(t.space_tiny)
            .child(ring(RING, LINE, progress(p.left, p.total), tint, t.muted))
            .child(
                rolling_text("left", clock::format(p.left))
                    .color(tint)
                    .size(f32::from(t.text_caption))
                    .weight(t.weight_title),
            )
    }
}

#[cfg(test)]
mod tests {
    use mochi_sdk::json;

    use super::*;

    /// `bubble_payload` in `examples/plugins/pomodoro/src/main.rs`.
    #[test]
    fn the_payload_parses() {
        let parsed: Payload = payload(&json!({
            "phase": "focus", "left": 1499, "total": 1500, "paused": false
        }));
        assert_eq!(
            parsed,
            Payload {
                phase: "focus".into(),
                left: 1499,
                total: 1500,
                paused: false
            }
        );
    }
}
