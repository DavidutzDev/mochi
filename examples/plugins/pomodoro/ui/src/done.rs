//! `Done.qml`: the island's word when a focus session or a break ends,
//! with the edge lighting up once.

use std::time::Instant;

use mochi_sdk::gpui::{
    Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px,
};
use mochi_sdk::ui::edge_light::edge_light;
use mochi_sdk::ui::symbol::symbol;
use mochi_sdk::ui::{ActiveTheme as _, MochiView, Value, ViewInit, payload};
use serde::Deserialize;

/// What the backend's `finish` presents.
#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Payload {
    /// The phase that just ended.
    pub phase: String,
    pub text: String,
}

// design: Done.qml is 40 pixels tall, with a 16 pixel symbol
const HEIGHT: f32 = 40.;
const SYMBOL: f32 = 16.;

pub(crate) struct Done {
    payload: Payload,
    /// When it showed: the edge flashes once, as `flash()` on completion.
    shown: Instant,
}

impl MochiView for Done {
    fn new(value: &Value, _init: ViewInit, _window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {
            payload: payload(value),
            shown: Instant::now(),
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.payload = payload(value);
        cx.notify();
    }
}

impl Render for Done {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let p = &self.payload;
        let icon = if p.phase == "break" { "bolt" } else { "leaf" };
        div()
            .relative()
            .h(px(HEIGHT))
            .px(t.padding)
            .flex()
            .items_center()
            .justify_center()
            .gap(t.space_small)
            .child(
                edge_light("done")
                    .radius(HEIGHT / 2.)
                    .flashed_at(Some(self.shown)),
            )
            .child(symbol(icon).color(t.accent).size(SYMBOL))
            .child(
                t.text(p.text.clone())
                    .text_size(t.text_body)
                    .font_weight(t.weight_title),
            )
    }
}

#[cfg(test)]
mod tests {
    use mochi_sdk::json;

    use super::*;

    /// `finish` in `src/main.rs`.
    #[test]
    fn the_payload_parses() {
        let parsed: Payload = payload(&json!({ "text": "Time for a break", "phase": "focus" }));
        assert_eq!(parsed.text, "Time for a break");
        assert_eq!(parsed.phase, "focus");
    }
}
