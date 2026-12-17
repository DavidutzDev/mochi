//! `Layout.qml`: the keyboard layout switched.

use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, Value, ViewInit, payload};
use serde::Deserialize;

use crate::MODULE;

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    name: String,
}

pub(crate) struct Layout {
    payload: Payload,
}

impl MochiView for Layout {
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

impl Render for Layout {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        div()
            // design: an OSD notice is 40 pixels tall
            .h(px(40.))
            .px(t.padding)
            .flex()
            .items_center()
            .justify_center()
            .gap(t.space_small)
            .child(symbol("keyboard"))
            .child(
                t.text(self.payload.name.clone())
                    // design: Layout.qml cuts the name at 280 pixels
                    .max_w(px(280.))
                    .overflow_hidden()
                    .text_ellipsis(),
            )
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Layout>(MODULE, "Layout");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// `Notice::Layout`'s payload in `modules/osd/src/notice.rs`.
    #[test]
    fn the_payload_parses() {
        let parsed: Payload = payload(&json!({"name": "German"}));
        assert_eq!(parsed.name, "German");
    }
}
