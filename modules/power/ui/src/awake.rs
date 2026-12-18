//! `Awake.qml`: the bubble while keep awake is on, a cup, so it isn't left on
//! by mistake. A click turns it off (the module handles the bubble's click).

use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, Value, ViewInit};

use crate::MODULE;

// design: Awake.qml is a 26 pixel square with a 16 pixel cup
const SIZE: f32 = 26.;
const ICON: f32 = 16.;

/// What the pointer resting on it shows beside it. The host has no way to
/// ask a view for it yet (see `docs/gpui-port/requests/U1.md`).
#[allow(dead_code)]
pub(crate) const TOOLTIP: &str = "Keep awake is on \u{b7} click to turn it off";

pub(crate) struct Awake;

impl MochiView for Awake {
    fn new(_value: &Value, _init: ViewInit, _window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self
    }

    fn set_payload(&mut self, _value: &Value, _window: &mut Window, _cx: &mut Context<Self>) {}
}

impl Render for Awake {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        div()
            .size(px(SIZE))
            .flex()
            .items_center()
            .justify_center()
            .child(symbol("coffee").size(ICON).filled(true).color(t.accent))
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Awake>(MODULE, "Awake");
}
