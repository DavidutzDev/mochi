//! `CardExpanded.qml`: the card after a click, wider, with the full text and
//! buttons. Its timeout is paused while it is open.

use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use mochi_ui_kit::button::button;
use mochi_ui_kit::edge_light::edge_light;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, Value, ViewInit, payload};
use serde::Deserialize;

use crate::MODULE;

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    text: String,
}

pub(crate) struct CardExpanded {
    payload: Payload,
}

impl MochiView for CardExpanded {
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

impl Render for CardExpanded {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let text = if self.payload.text.is_empty() {
            crate::card::DEFAULT_TEXT.to_owned()
        } else {
            self.payload.text.clone()
        };
        div()
            .relative()
            // design: CardExpanded.qml is 460 pixels wide
            .w(px(460.))
            .p(t.padding)
            .flex()
            .flex_col()
            .gap(t.space_medium)
            .child(edge_light("light").radius(f32::from(t.radius_surface)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(t.space_small)
                    .child(
                        // design: CardExpanded.qml's 36 pixel icon square
                        div()
                            .flex_none()
                            .size(px(36.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(t.radius_control)
                            .bg(t.accent)
                            .child(symbol("chat").color(t.on_accent)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(t.space_tiny / 2.)
                            .child(
                                t.text("Mochi")
                                    .text_size(t.text_title)
                                    .font_weight(t.weight_title),
                            )
                            .child(
                                t.text("Messages \u{b7} click to collapse, right click to close")
                                    .text_size(t.text_caption)
                                    .text_color(t.muted),
                            ),
                    ),
            )
            .child(t.text(text).whitespace_normal())
            .child(
                div()
                    .flex()
                    .gap(t.space_small)
                    .children(["Reply", "Mark as read"].map(|label| button(label).text(label))),
            )
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<CardExpanded>(MODULE, "CardExpanded");
}
