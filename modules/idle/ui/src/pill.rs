//! `Pill.qml`: the resting island, a dot and the time, whose digits roll as
//! it changes.

use gpui::{
    Context, IntoElement, ParentElement as _, Render, Styled as _, Task, Window, div, px,
};
use mochi_ui_kit::clock_time::{self, ClockTime};
use mochi_ui_kit::rolling_text::rolling_text;
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, Value, ViewInit, payload};
use serde::Deserialize;

use crate::MODULE;

#[derive(Debug, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    /// A Qt time format.
    format: String,
}

impl Default for Payload {
    fn default() -> Self {
        Self {
            format: "HH:mm".into(),
        }
    }
}

pub(crate) struct Pill {
    payload: Payload,
    /// `SystemClock`: redraws on the turn of each minute, or each second
    /// when the format shows seconds.
    clock: Task<()>,
}

impl Pill {
    fn shows_seconds(&self) -> bool {
        self.payload.format.contains('s')
    }
}

impl MochiView for Pill {
    fn new(value: &Value, _init: ViewInit, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let payload: Payload = payload(value);
        let seconds = payload.format.contains('s');
        Self {
            payload,
            clock: clock_time::tick_on_turn(cx, seconds),
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        let payload: Payload = payload(value);
        if payload == self.payload {
            return;
        }
        let seconds = self.shows_seconds();
        self.payload = payload;
        if self.shows_seconds() != seconds {
            self.clock = clock_time::tick_on_turn(cx, self.shows_seconds());
        }
        cx.notify();
    }
}

impl Render for Pill {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let time = ClockTime::here().parts().format(&self.payload.format);
        div()
            .h(t.idle_height)
            .px(t.padding)
            .flex()
            .items_center()
            .justify_center()
            .gap(t.space_small)
            .child(
                // design: Pill.qml's 7 pixel dot
                div().flex_none().size(px(7.)).rounded_full().bg(t.accent),
            )
            .child(
                rolling_text("time", time)
                    .size(f32::from(t.text_body))
                    .family(t.display_family.clone())
                    .weight(t.weight_title),
            )
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Pill>(MODULE, "Pill");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The payload `modules/idle/src/lib.rs` and its tour step send.
    #[test]
    fn the_payload_parses() {
        let parsed: Payload = payload(&json!({"format": "HH:mm:ss"}));
        assert_eq!(parsed.format, "HH:mm:ss");
        let missing: Payload = payload(&json!({}));
        assert_eq!(missing.format, "HH:mm");
    }
}
