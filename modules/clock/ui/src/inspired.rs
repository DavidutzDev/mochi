//! `Inspired.qml`: at the bottom of the clock's page in the settings, the
//! credit to mochi-clock, the plugin some of the clock's features come
//! from.

use gpui::{Context, IntoElement, Render, Window};
use mochi_ui_kit::small::credit;
use mochi_ui_kit::{DaemonExt as _, MochiView, Registry, Value, ViewInit};

use crate::MODULE;

pub(crate) struct Inspired;

impl MochiView for Inspired {
    fn new(_value: &Value, _init: ViewInit, _window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self
    }

    fn set_payload(&mut self, _value: &Value, _window: &mut Window, _cx: &mut Context<Self>) {}
}

impl Render for Inspired {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        credit("clock-credit", "Xonex5").on_open(|_, _, cx| {
            cx.daemon()
                .command("settings", "open-link", ["mochi-clock"]);
        })
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Inspired>(MODULE, "Inspired");
}
