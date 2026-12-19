//! `Paused.qml`: the bubble shown while the history is paused, so nothing
//! copied is kept. A click resumes it, through the bubble's own click.

use gpui::{
    Context, IntoElement, ParentElement as _, Render, SharedString, Styled as _, Window, div, px,
};
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, Value, ViewInit};

use crate::MODULE;

/// What the pointer resting on it shows beside it (`tooltip` in QML).
pub(crate) const TOOLTIP: &str = "Clipboard history paused \u{b7} click to resume";

pub(crate) struct Paused;

impl MochiView for Paused {
    fn new(_value: &Value, _init: ViewInit, _window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self
    }

    fn set_payload(&mut self, _value: &Value, _window: &mut Window, _cx: &mut Context<Self>) {}

    fn tooltip(&self) -> Option<SharedString> {
        Some(TOOLTIP.into())
    }
}

impl Render for Paused {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        // design: Paused.qml is 26 pixels square, a 16 pixel symbol with a
        // 12 pixel badge holding an 8 pixel one
        div()
            .relative()
            .size(px(26.))
            .flex()
            .items_center()
            .justify_center()
            .child(symbol("clipboard").size(16.).color(t.muted))
            .child(
                div()
                    .absolute()
                    .right_0()
                    .bottom_0()
                    .size(px(12.)) // design: the 12 pixel badge
                    .rounded_full()
                    .bg(t.accent)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(symbol("pause").size(8.).color(t.on_accent)),
            )
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Paused>(MODULE, "Paused");
}
