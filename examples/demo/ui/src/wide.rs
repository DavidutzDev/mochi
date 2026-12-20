//! `Wide.qml`: a wide, short layout, like a media player.

use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use mochi_ui_kit::gradient::{Direction, rounded_gradient, stop};
use mochi_ui_kit::small::progress_bar;
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, Value, ViewInit, payload};
use serde::Deserialize;

use crate::MODULE;

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    text: String,
}

pub(crate) struct Wide {
    payload: Payload,
}

impl MochiView for Wide {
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

impl Render for Wide {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let text = if self.payload.text.is_empty() {
            "Some song - Some artist".to_owned()
        } else {
            self.payload.text.clone()
        };
        div()
            // design: Wide.qml is 400 by 64 pixels
            .w(px(400.))
            .h(px(64.))
            .px(t.padding)
            .flex()
            .items_center()
            .gap(t.space_medium)
            .child(
                // design: Wide.qml's 40 pixel cover
                rounded_gradient(
                    Direction::Vertical,
                    &[stop(0., t.accent), stop(1., t.highlight)],
                    t.radius_control,
                )
                .flex_none()
                .size(px(40.)), // design: Wide.qml's 40 pixel art square
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(t.space_small)
                    .child(t.text(text).overflow_hidden().text_ellipsis())
                    .child(progress_bar("progress", 0.4).w_full()),
            )
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Wide>(MODULE, "Wide");
}
