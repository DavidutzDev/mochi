//! `Volume.qml`: a volume OSD. A new level replaces the payload in place, so
//! the bar moves instead of the island morphing.

use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use mochi_ui_kit::rolling_text::rolling_text;
use mochi_ui_kit::small::progress_bar;
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, Value, ViewInit, payload};
use serde::Deserialize;

use crate::MODULE;

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    level: f32,
}

pub(crate) struct Volume {
    payload: Payload,
}

impl MochiView for Volume {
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

impl Render for Volume {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let level = self.payload.level / 100.;
        div()
            // design: Volume.qml is 260 by 40 pixels
            .w(px(260.))
            .h(px(40.))
            .flex()
            .items_center()
            .justify_center()
            .gap(t.space_medium)
            .child(t.text("Volume").text_color(t.muted))
            .child(
                // design: Volume.qml's bar is 150 by 6 pixels
                progress_bar("bar", level.clamp(0., 1.))
                    .fill(t.accent)
                    .w(px(150.))
                    .h(px(6.)),
            )
            .child(
                rolling_text("level", format!("{}%", (level * 100.).round() as i32))
                    .size(f32::from(t.text_body))
                    .weight(t.weight_label),
            )
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Volume>(MODULE, "Volume");
}
