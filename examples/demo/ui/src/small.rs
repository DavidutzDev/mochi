//! `Small.qml`: a compact status, like "headphones connected".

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

pub(crate) struct Small {
    payload: Payload,
}

impl MochiView for Small {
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

impl Render for Small {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let text = if self.payload.text.is_empty() {
            "Headphones connected".to_owned()
        } else {
            self.payload.text.clone()
        };
        div()
            // design: Small.qml is 40 pixels tall
            .h(px(40.))
            .px(t.padding)
            .flex()
            .items_center()
            .gap(t.space_small)
            .child(symbol("headphones").color(t.success))
            .child(t.text(text))
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Small>(MODULE, "Small");
}
