//! `Device.qml`: the default output changed.

use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, Value, ViewInit, payload};
use serde::Deserialize;

use crate::MODULE;

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    description: String,
    /// `headset`, `display` or anything else for speakers.
    kind: String,
}

pub(crate) struct Device {
    payload: Payload,
}

impl MochiView for Device {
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

impl Render for Device {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let icon = match self.payload.kind.as_str() {
            "headset" => "headset",
            "display" => "display",
            _ => "speakers",
        };
        div()
            // design: an OSD notice is 40 pixels tall
            .h(px(40.))
            .px(t.padding)
            .flex()
            .items_center()
            .justify_center()
            .gap(t.space_small)
            .child(symbol(icon))
            .child(
                t.text(self.payload.description.clone())
                    // design: Device.qml cuts the name at 280 pixels
                    .max_w(px(280.))
                    .overflow_hidden()
                    .text_ellipsis(),
            )
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Device>(MODULE, "Device");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// `Notice::Device`'s payload in `modules/osd/src/notice.rs`.
    #[test]
    fn the_payload_parses() {
        let parsed: Payload = payload(&json!({"description": "Arctis Nova 7", "kind": "headset"}));
        assert_eq!(parsed.description, "Arctis Nova 7");
        assert_eq!(parsed.kind, "headset");
    }
}
