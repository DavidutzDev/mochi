//! `Notice.qml`: the screen didn't lock, and why: no PAM service, a
//! compositor without the session lock protocol, or another locker holding
//! it. A click closes it.

use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, Value, ViewInit, payload};
use serde::Deserialize;

use crate::MODULE;

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    problem: String,
}

// design: Notice.qml's sizes
const WIDTH: f32 = 420.;
const BADGE: f32 = 40.;

/// The problem as a sentence: its first letter in capitals.
fn sentence(problem: &str) -> String {
    let mut chars = problem.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

pub(crate) struct Notice {
    payload: Payload,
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
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        div()
            .w(px(WIDTH))
            .p(t.padding)
            .flex()
            .items_center()
            .gap(t.space_medium)
            .child(
                div()
                    .flex_none()
                    .size(px(BADGE))
                    .rounded_full()
                    .bg(t.danger)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        symbol("lock_open")
                            .size(f32::from(t.text_headline))
                            .color(t.foreground),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.)) // design: Notice.qml's spacing
                    .child(
                        t.text("The screen isn't locked")
                            .text_size(t.text_title)
                            .font_weight(t.weight_title)
                            .overflow_hidden()
                            .text_ellipsis(),
                    )
                    .child(
                        t.text(sentence(&self.payload.problem))
                            .text_color(t.muted)
                            .whitespace_normal(),
                    ),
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

    /// `Locker::notify` in `modules/lock/src/lib.rs`.
    #[test]
    fn the_payload_parses() {
        let parsed: Payload = payload(&json!({
            "problem": "the compositor has no session lock protocol"
        }));
        assert_eq!(
            sentence(&parsed.problem),
            "The compositor has no session lock protocol"
        );
        let empty: Payload = payload(&json!({}));
        assert_eq!(sentence(&empty.problem), "");
    }
}
