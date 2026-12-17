//! `Lock.qml`: Caps Lock or Num Lock was toggled.

use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, Value, ViewInit, payload};
use serde::Deserialize;

use crate::MODULE;

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    /// `caps` or `num`.
    key: String,
    on: bool,
}

pub(crate) struct Lock {
    payload: Payload,
}

impl MochiView for Lock {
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

impl Render for Lock {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let caps = self.payload.key == "caps";
        let on = self.payload.on;
        let state = if on { t.accent } else { t.muted };
        div()
            // design: an OSD notice is 40 pixels tall
            .h(px(40.))
            .px(t.padding)
            .flex()
            .items_center()
            .justify_center()
            .gap(t.space_small)
            .child(symbol(if caps { "caps-lock" } else { "num-lock" }).color(state))
            .child(t.text(if caps { "Caps Lock" } else { "Num Lock" }))
            .child(
                t.text(if on { "on" } else { "off" })
                    .text_color(state)
                    .font_weight(t.weight_title),
            )
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Lock>(MODULE, "Lock");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// `Notice::Lock`'s payload in `modules/osd/src/notice.rs`.
    #[test]
    fn the_payload_parses() {
        let parsed: Payload = payload(&json!({"key": "caps", "on": true}));
        assert_eq!(
            parsed,
            Payload {
                key: "caps".into(),
                on: true
            }
        );
    }
}
