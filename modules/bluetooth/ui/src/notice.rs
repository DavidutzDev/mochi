//! `Notice.qml`: a short line about a device, like "Buds connected · 70%".

use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, Value, ViewInit, payload};
use serde::Deserialize;

use crate::MODULE;

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    text: String,
}

pub(crate) struct Notice {
    payload: Payload,
}

impl MochiView for Notice {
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

impl Render for Notice {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        div()
            // design: Notice.qml is 40 pixels tall
            .h(px(40.))
            .px(t.padding)
            .flex()
            .items_center()
            .justify_center()
            .gap(t.space_small)
            .child(symbol("bluetooth").size(16.).color(t.accent))
            .child(
                t.text(self.payload.text.clone())
                    .font_weight(t.weight_title),
            )
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Notice>(MODULE, "Notice");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// What `modules/bluetooth/src/lib.rs` sends.
    #[test]
    fn the_payload_parses() {
        let parsed: Payload = payload(&json!({"text": "Buds connected \u{b7} 70%"}));
        assert_eq!(parsed.text, "Buds connected \u{b7} 70%");
    }
}
