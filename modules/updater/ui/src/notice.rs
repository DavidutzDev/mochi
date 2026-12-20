//! `Notice.qml`: a new release, said once per version. View opens the
//! Updates page in the settings, with its changelog and the update; Skip
//! closes this.

use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use mochi_ui_kit::button::{Tone, action_button};
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, Value, ViewInit, payload,
};
use serde::Deserialize;

use crate::MODULE;

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    version: String,
    current: Option<String>,
}

pub(crate) struct Notice {
    payload: Payload,
}

fn lines(payload: &Payload) -> (String, String) {
    let current = payload.current.as_deref().unwrap_or("an older one");
    (
        format!("Mochi {} is out", payload.version),
        format!(
            "You have {current}. Its page in the settings says what changed and how to update."
        ),
    )
}

impl MochiView for Notice {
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

impl Render for Notice {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (title, body) = lines(&self.payload);
        let skip = action_button("skip", window, cx)
            .text("Skip")
            .tone(Tone::Ghost)
            .on_click(|_, _, cx| cx.daemon().command("updater", "skip", Vec::<String>::new()));
        let view = action_button("view", window, cx)
            .text("View")
            .tone(Tone::Accent)
            .on_click(|_, _, cx| cx.daemon().command("updater", "view", Vec::<String>::new()));
        let t = cx.theme();
        // design: Notice.qml's 40 pixel disc
        let disc = 40.;
        div()
            // design: Notice.qml is 420 pixels wide
            .w(px(420.))
            .p(t.padding)
            .flex()
            .flex_col()
            .gap(t.space_medium)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(t.space_medium)
                    .child(
                        div()
                            .flex_none()
                            .size(px(disc))
                            .rounded(px(disc / 2.))
                            .bg(t.accent)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                symbol("system_update")
                                    .size(f32::from(t.text_headline))
                                    .color(t.on_accent),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            // design: Notice.qml's 2 pixels between the lines
                            .gap(px(2.))
                            .child(
                                t.text(title)
                                    .text_size(t.text_title)
                                    .font_weight(t.weight_title)
                                    .overflow_hidden()
                                    .text_ellipsis(),
                            )
                            .child(t.text(body).whitespace_normal().text_color(t.muted)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(t.space_small)
                    .child(skip)
                    .child(view),
            )
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Notice>(MODULE, "Notice");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The tour step's payload in `modules/updater/src/tour.rs`.
    #[test]
    fn the_tour_payload_parses() {
        let parsed: Payload = payload(&json!({"version": "0.1.0", "current": "0.0.9"}));
        assert_eq!(
            lines(&parsed),
            (
                "Mochi 0.1.0 is out".into(),
                "You have 0.0.9. Its page in the settings says what changed and how to update."
                    .into()
            )
        );
        let parsed: Payload = payload(&json!({"version": "0.1.0"}));
        assert!(lines(&parsed).1.starts_with("You have an older one."));
    }
}
