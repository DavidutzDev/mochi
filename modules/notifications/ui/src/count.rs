//! `Count.qml`: the bubble for missed notifications, a bell with their count.

use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use mochi_ui_kit::small::badge;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{MochiView, Registry, Value, ViewInit, payload};
use serde::Deserialize;

use crate::MODULE;

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    count: u32,
}

// design: Count.qml is a 26 pixel square with an 18 pixel bell
const SIZE: f32 = 26.;
const ICON: f32 = 18.;

pub(crate) struct Count {
    payload: Payload,
}

impl MochiView for Count {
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

impl Render for Count {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .relative()
            .size(px(SIZE))
            .flex()
            .items_center()
            .justify_center()
            .child(symbol("bell").size(ICON))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .right_0()
                    .child(badge(self.payload.count, cx)),
            )
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Count>(MODULE, "Count");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The tour step's payload in `modules/notifications/src/tour.rs`.
    #[test]
    fn the_tour_payload_parses() {
        let parsed: Payload = payload(&json!({"area": "center-right", "count": 3}));
        assert_eq!(parsed, Payload { count: 3 });
    }
}
