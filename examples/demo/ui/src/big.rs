//! `Big.qml`: a 520 by 520 view, to check that the island handles very large
//! content.

use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div, hsla, px};
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, Value, ViewInit};

use crate::MODULE;

// design: Big.qml is 520 pixels square, made of 3 by 3 tiles of 152 pixels
const SIDE: f32 = 520.;
const TILE: f32 = 152.;

pub(crate) struct Big;

impl MochiView for Big {
    fn new(_value: &Value, _init: ViewInit, _window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self
    }

    fn set_payload(&mut self, _value: &Value, _window: &mut Window, _cx: &mut Context<Self>) {}
}

impl Render for Big {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        div()
            .w(px(SIDE))
            .h(px(SIDE))
            .flex()
            .flex_wrap()
            .content_center()
            .justify_center()
            .gap(t.space_medium)
            .children((0..9).map(|index| {
                div()
                    .flex_none()
                    .w(px(TILE))
                    .h(px(TILE))
                    .rounded(t.radius_surface)
                    // Qt.hsla(index / 9, 0.6, 0.5, 1)
                    .bg(hsla(index as f32 / 9., 0.6, 0.5, 1.))
            }))
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Big>(MODULE, "Big");
}
