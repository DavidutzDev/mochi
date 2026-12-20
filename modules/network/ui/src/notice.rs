//! `Notice.qml`: a short line about the connection, like "Connected to
//! Home".

use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, Value, ViewInit, payload};
use serde::Deserialize;

use crate::MODULE;

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    icon: Option<String>,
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
        let icon = self.payload.icon.clone().unwrap_or_else(|| "wifi".into());
        div()
            // design: Notice.qml is 40 pixels tall
            .h(px(40.))
            .px(t.padding)
            .flex()
            .items_center()
            .justify_center()
            .gap(t.space_small)
            // design: Notice.qml's 16 pixel symbol
            .child(symbol(icon).size(16.))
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

    /// What `lib.rs`'s `notice` sends.
    #[test]
    fn the_payload_parses() {
        let parsed: Payload = payload(
            &json!({"icon": "wifi-off", "text": "Couldn't join Café: is the password right?"}),
        );
        assert_eq!(
            parsed,
            Payload {
                icon: Some("wifi-off".into()),
                text: "Couldn't join Café: is the password right?".into(),
            }
        );
    }
}
