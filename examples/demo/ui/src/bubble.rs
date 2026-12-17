//! `Bubble.qml`: the small bubble, the name's first letter in a circle. Small
//! views fit in about 26 pixels; the round bubble around them adds the
//! background.

use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, Value, ViewInit, payload};
use serde::Deserialize;

use crate::MODULE;

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    text: Option<String>,
}

pub(crate) struct Bubble {
    payload: Payload,
}

/// The first letter in capitals, or "?" without a name.
fn initial(text: Option<&str>) -> String {
    text.and_then(|text| text.chars().next())
        .map_or_else(|| "?".to_owned(), |c| c.to_uppercase().collect())
}

impl MochiView for Bubble {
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

impl Render for Bubble {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        // design: Bubble.qml is a 22 pixel circle
        div()
            .size(px(22.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(t.accent)
            .child(
                t.text(initial(self.payload.text.as_deref()))
                    .text_size(t.text_caption)
                    .text_color(t.on_accent)
                    .font_weight(t.weight_title),
            )
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Bubble>(MODULE, "Bubble");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_initial_is_upper_case_or_a_question_mark() {
        assert_eq!(initial(Some("mochi")), "M");
        assert_eq!(initial(Some("")), "?");
        assert_eq!(initial(None), "?");
        let parsed: Payload = payload(&json!({"text": "demo"}));
        assert_eq!(initial(parsed.text.as_deref()), "D");
    }
}
