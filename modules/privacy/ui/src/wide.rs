//! `Wide.qml`: the privacy bubble with text, for `wide = true`: the
//! microphone and the camera, each with the apps using it.

use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, Value, ViewInit, payload};

use crate::MODULE;
use crate::dot::Payload;

// design: Wide.qml's bubble is 26 pixels tall, its symbols 14
const HEIGHT: f32 = 26.;
const ICON: f32 = 14.;

pub(crate) struct Wide {
    payload: Payload,
}

impl MochiView for Wide {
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

impl Render for Wide {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let p = &self.payload;
        let mic = if p.muted { "mic_off" } else { "mic" };
        let uses = [
            (&p.microphone, mic, t.accent),
            (&p.camera, "videocam", t.success),
        ];
        div()
            .h(px(HEIGHT))
            .px(t.space_medium)
            .flex()
            .items_center()
            .justify_center()
            .gap(t.space_medium)
            .children(
                uses.into_iter()
                    .filter(|(apps, _, _)| !apps.is_empty())
                    .map(|(apps, icon, color)| {
                        div()
                            .flex()
                            .items_center()
                            .gap(t.space_tiny)
                            .child(symbol(icon).size(ICON).color(color))
                            .child(
                                t.text(apps.join(", "))
                                    .text_size(t.text_caption)
                                    .font_weight(t.weight_label),
                            )
                    }),
            )
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Wide>(MODULE, "Wide");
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
        assert_eq!(
            parsed,
            Payload {
                microphone: vec!["Discord".into()],
                camera: vec!["firefox".into()],
                muted: false
            }
        );
    }
}
