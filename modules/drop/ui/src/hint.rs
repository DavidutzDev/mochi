//! `Hint.qml`: while files are dragged over the island, where to let go.

use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, Value, ViewInit};

use crate::MODULE;

// design: Hint.qml and Notice.qml are 40 pixels tall
pub(crate) const HEIGHT: f32 = 40.;

pub(crate) struct Hint;

impl MochiView for Hint {
    fn new(_value: &Value, _init: ViewInit, _window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self
    }

    fn set_payload(&mut self, _value: &Value, _window: &mut Window, _cx: &mut Context<Self>) {}
}

impl Render for Hint {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        div()
            .h(px(HEIGHT))
            .px(t.padding)
            .flex()
            .items_center()
            .justify_center()
            .gap(t.space_small)
            .child(symbol("place_item").color(t.accent))
            .child(t.text("Drop to see what to do").font_weight(t.weight_label))
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Hint>(MODULE, "Hint");
}
