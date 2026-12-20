//! `Dnd.qml`: the bubble while do not disturb is on.

use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, Value, ViewInit};

use crate::MODULE;

// design: Dnd.qml is a 26 pixel square with a 16 pixel moon
const SIZE: f32 = 26.;
const ICON: f32 = 16.;

pub(crate) struct Dnd;

impl MochiView for Dnd {
    fn new(_value: &Value, _init: ViewInit, _window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self
    }

    fn set_payload(&mut self, _value: &Value, _window: &mut Window, _cx: &mut Context<Self>) {}
}

impl Render for Dnd {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        div()
            .size(px(SIZE))
            .flex()
            .items_center()
            .justify_center()
            .child(symbol("moon").size(ICON).color(t.muted))
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Dnd>(MODULE, "Dnd");
}
