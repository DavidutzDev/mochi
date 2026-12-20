//! `Picking.qml`: the island while the picker is open, saying what to do.

use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, Value, ViewInit};

use crate::MODULE;

/// The picker's payload is the overlay's (`overlay::Payload`); this view
/// shows none of it.
pub(crate) struct Picking;

impl MochiView for Picking {
    fn new(_value: &Value, _init: ViewInit, _window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self
    }

    fn set_payload(&mut self, _value: &Value, _window: &mut Window, _cx: &mut Context<Self>) {}
}

impl Render for Picking {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        div()
            // design: Picking.qml is 34 pixels tall, 14 pixels each side of the row
            .h(px(34.))
            .px(px(14.))
            .flex()
            .items_center()
            .justify_center()
            .gap(t.space_small)
            .child(symbol("palette").size(16.).color(t.accent))
            .child(
                t.text("Click to pick a color · Esc cancels")
                    .text_size(t.text_caption),
            )
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Picking>(MODULE, "Picking");
}
