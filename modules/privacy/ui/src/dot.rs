//! `Dot.qml`: the bubble while an app uses the microphone or the camera, a
//! microphone in orange, a camera in green, or both. A muted microphone shows
//! crossed out, since whoever records hears nothing.

use gpui::prelude::FluentBuilder as _;
use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, Value, ViewInit, payload};
use serde::Deserialize;

use crate::MODULE;

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Payload {
    pub(crate) microphone: Vec<String>,
    pub(crate) camera: Vec<String>,
    pub(crate) muted: bool,
}

// design: Dot.qml's bubble is 26 pixels tall, its symbols 16
const HEIGHT: f32 = 26.;
const ICON: f32 = 16.;

pub(crate) struct Dot {
    payload: Payload,
}

impl Dot {
    /// What the pointer resting on it shows beside it. The host has no way
    /// to ask a view for it yet (see `docs/gpui-port/requests/U1.md`).
    #[allow(dead_code)]
    pub(crate) fn tooltip(&self) -> String {
        tooltip(&self.payload)
    }
}

fn tooltip(p: &Payload) -> String {
    let mut lines = Vec::new();
    if !p.microphone.is_empty() {
        let muted = if p.muted { " (muted)" } else { "" };
        lines.push(format!("Microphone{muted}: {}", p.microphone.join(", ")));
    }
    if !p.camera.is_empty() {
        lines.push(format!("Camera: {}", p.camera.join(", ")));
    }
    lines.join("\n")
}

impl MochiView for Dot {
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

impl Render for Dot {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let p = &self.payload;
        div()
            .h(px(HEIGHT))
            .px(t.space_small)
            .flex()
            .items_center()
            .justify_center()
            .gap(t.space_tiny)
            .when(!p.microphone.is_empty(), |row| {
                row.child(
                    symbol(if p.muted { "mic_off" } else { "mic" })
                        .size(ICON)
                        .filled(true)
                        .color(if p.muted { t.muted } else { t.accent }),
                )
            })
            .when(!p.camera.is_empty(), |row| {
                row.child(symbol("videocam").size(ICON).filled(true).color(t.success))
            })
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Dot>(MODULE, "Dot");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The tour step's payload in `modules/privacy/src/tour.rs`.
    #[test]
    fn the_tour_payload_parses() {
        let parsed: Payload = payload(&json!({
            "microphone": ["Discord"],
            "camera": ["firefox"],
            "muted": false
        }));
        assert_eq!(parsed.microphone, ["Discord"]);
        assert_eq!(parsed.camera, ["firefox"]);
        assert_eq!(tooltip(&parsed), "Microphone: Discord\nCamera: firefox");
    }

    #[test]
    fn a_muted_microphone_says_so() {
        let parsed: Payload = payload(&json!({"microphone": ["a", "b"], "muted": true}));
        assert_eq!(tooltip(&parsed), "Microphone (muted): a, b");
        assert_eq!(tooltip(&Payload::default()), "");
    }
}
