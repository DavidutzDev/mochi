//! `Drawing.qml`: the island while an area to share is drawn: a way back to
//! the list, and what to do.

use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use mochi_ui_kit::button::{Tone, button};
use mochi_ui_kit::{ActiveTheme as _, DaemonExt as _, MochiView, Registry, Value, ViewInit};

use crate::MODULE;

pub(crate) struct Drawing;

impl MochiView for Drawing {
    fn new(_value: &Value, _init: ViewInit, _window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self
    }

    fn set_payload(&mut self, _value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
    }
}

impl Render for Drawing {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        div()
            // design: Drawing.qml's 6 and 4 pixels around the row
            .px(px(6.))
            .py(px(4.))
            .flex()
            .items_center()
            .gap(t.space_small)
            .child(
                button("share-back")
                    .tone(Tone::Ghost)
                    .icon("arrow_back")
                    .text("Back")
                    .on_click(|_, _, cx| cx.daemon().command(MODULE, "back", Vec::<String>::new())),
            )
            .child(
                div()
                    .flex_none()
                    // design: Drawing.qml's 1 by 18 divider
                    .w(px(1.))
                    .h(px(18.))
                    .bg(t.raised),
            )
            .child(
                t.text("Drag the area to share")
                    // design: Drawing.qml's 8 pixels after the text
                    .pr(px(8.))
                    .text_size(t.text_caption)
                    .text_color(t.muted),
            )
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Drawing>(MODULE, "Drawing");
}
