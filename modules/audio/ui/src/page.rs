//! `Page.qml`: the control center's Sound page, the mixer from the module's
//! published state.

use gpui::{
    AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, Styled as _, Window,
    div,
};
use mochi_ui_kit::{MochiView, Registry, Value, ViewInit};

use crate::MODULE;
use crate::mixer::Mixer;

// design: Page.qml shows up to 5 apps before the list scrolls
const APP_ROWS: usize = 5;

pub(crate) struct Page {
    mixer: Entity<Mixer>,
}

impl MochiView for Page {
    fn new(value: &Value, _init: ViewInit, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let value = value.clone();
        Self {
            mixer: cx.new(|cx| Mixer::new(&value, APP_ROWS, cx)),
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.mixer
            .update(cx, |mixer, cx| mixer.set_payload(value, cx));
    }
}

impl Render for Page {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().w_full().child(self.mixer.clone())
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Page>(MODULE, "Page");
}
