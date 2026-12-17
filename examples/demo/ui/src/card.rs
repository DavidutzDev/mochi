//! `Card.qml`: a notification-like card. Its height comes from the text.
//! Click it for the expanded view, which the island host does.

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

pub(crate) struct Card {
    payload: Payload,
}

pub(crate) const DEFAULT_TEXT: &str =
    "The island grows to fit this text. A longer text makes a taller card.";

impl MochiView for Card {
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

impl Render for Card {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let text = if self.payload.text.is_empty() {
            DEFAULT_TEXT.to_owned()
        } else {
            self.payload.text.clone()
        };
        div()
            // design: Card.qml is 380 pixels wide
            .w(px(380.))
            .p(t.padding)
            .flex()
            .flex_col()
            .gap(t.space_small)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(t.space_small)
                    .child(
                        // design: Card.qml's 20 pixel icon square
                        div()
                            .flex_none()
                            .size(px(20.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(t.radius_control)
                            .bg(t.accent)
                            .child(symbol("chat").size(14.).color(t.on_accent)),
                    )
                    .child(
                        t.text("Messages \u{b7} click to expand")
                            .text_size(t.text_caption)
                            .text_color(t.muted),
                    ),
            )
            .child(
                t.text(text)
                    .whitespace_normal()
                    .line_clamp(3)
                    .text_ellipsis(),
            )
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Card>(MODULE, "Card");
}
