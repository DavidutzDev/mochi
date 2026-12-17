//! `BubbleWide.qml`: the wide bubble, a dot and the name. Bubble views size
//! to their content; the pill around them adds the padding and the
//! background.

use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, Value, ViewInit, payload};
use serde::Deserialize;

use crate::MODULE;

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    text: String,
}

pub(crate) struct BubbleWide {
    payload: Payload,
}

impl MochiView for BubbleWide {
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

impl Render for BubbleWide {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        div()
            .flex()
            .items_center()
            .gap(t.space_small)
            .child(
                // design: BubbleWide.qml's 8 pixel dot
                div().flex_none().size(px(8.)).rounded_full().bg(t.accent),
            )
            .child(t.text(self.payload.text.clone()))
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<BubbleWide>(MODULE, "BubbleWide");
}
