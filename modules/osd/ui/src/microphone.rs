//! `Microphone.qml`: the default input was muted or unmuted.

use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, Value, ViewInit, payload};
use serde::Deserialize;

use crate::MODULE;

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    muted: bool,
}

pub(crate) struct Microphone {
    payload: Payload,
}

impl MochiView for Microphone {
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

impl Render for Microphone {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let muted = self.payload.muted;
        div()
            // design: an OSD notice is 40 pixels tall
            .h(px(40.))
            .px(t.padding)
            .flex()
            .items_center()
            .justify_center()
            .gap(t.space_small)
            .child(symbol(if muted { "mic-muted" } else { "mic" }).color(if muted {
                t.accent
            } else {
                t.foreground
            }))
            .child(t.text(if muted {
                "Microphone muted"
            } else {
                "Microphone on"
            }))
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Microphone>(MODULE, "Microphone");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// `Notice::Microphone`'s payload in `modules/osd/src/notice.rs`.
    #[test]
    fn the_payload_parses() {
        let parsed: Payload = payload(&json!({"muted": true}));
        assert!(parsed.muted);
    }
}
