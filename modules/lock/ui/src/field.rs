//! `Field.qml`: the lock screen's password field, a widget only the lock
//! screen has. It never holds the password: the payload is the lock's state
//! from mochi-lock, how many characters are typed and what went wrong, and
//! while arranging, the module's state, which has none of that, so it shows
//! its hint.
//!
//! The lock face's own layout (`crates/mochi-ui/src/lock_face.rs`) builds
//! this view too, so both draw the same field.

use gpui::{
    Context, IntoElement, ParentElement as _, Render, SharedString, Styled as _, Window, div,
    prelude::FluentBuilder as _, px,
};
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, Value, ViewInit, payload};
use serde::Deserialize;

use crate::MODULE;

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Payload {
    /// How many characters mochi-lock holds.
    typed: u32,
    /// "typing", "checking" or "waiting".
    phase: String,
    /// Seconds left while "waiting".
    wait: u64,
    /// What went wrong, like "Wrong password".
    message: Option<String>,
    user: Option<String>,
    #[serde(rename = "capsLock")]
    caps_lock: bool,
}

// design: Field.qml's dots
const DOT: f32 = 9.;
/// The most dots drawn, however much is typed.
const MOST_DOTS: u32 = 18;

impl Payload {
    /// The line above the field.
    fn title(&self) -> String {
        match self.user.as_deref() {
            Some(user) if !user.is_empty() => format!("Locked · {user}"),
            _ => "Locked".into(),
        }
    }

    /// The field turns red when the last try failed and nothing's typed
    /// since.
    fn failed(&self) -> bool {
        self.message.is_some() && self.typed == 0
    }

    /// How many dots, or `None` for the hint in their place.
    fn dots(&self) -> Option<u32> {
        (self.typed > 0 && self.phase != "checking").then(|| self.typed.min(MOST_DOTS))
    }

    /// What the field says while it shows no dots.
    fn hint(&self) -> String {
        match self.phase.as_str() {
            "checking" => "Checking…".into(),
            "waiting" => format!("Try again in {} s", self.wait),
            _ => "Type your password".into(),
        }
    }

    /// "Caps Lock is on", unless there's a message to show instead.
    fn caps_warning(&self) -> bool {
        self.caps_lock && self.message.is_none()
    }
}

pub(crate) struct Field {
    payload: Payload,
}

impl MochiView for Field {
    fn new(value: &Value, _init: ViewInit, _window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {
            payload: payload(value),
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        let next: Payload = payload(value);
        if next != self.payload {
            self.payload = next;
            cx.notify();
        }
    }
}

impl Render for Field {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let p = &self.payload;
        let height = t.control_height + t.space_large + t.space_tiny;
        let message: Option<SharedString> = p
            .message
            .as_ref()
            .filter(|message| !message.is_empty())
            .map(|message| message.clone().into());

        let pill = div()
            .relative()
            .w_full()
            .h(height)
            .flex_none()
            .rounded(height / 2.)
            .bg(t.raised)
            .when(p.failed(), |el| el.border_1().border_color(t.danger))
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .absolute()
                    .left(t.space_large)
                    .top_0()
                    .bottom_0()
                    .flex()
                    .items_center()
                    .child(
                        symbol("lock")
                            .size(f32::from(t.text_title))
                            .color(t.muted),
                    ),
            )
            .map(|el| match p.dots() {
                Some(count) => el.child(div().flex().gap(t.space_small).children(
                    (0..count).map(|_| div().size(px(DOT)).rounded_full().bg(t.foreground)),
                )),
                None => el.child(t.text(p.hint()).text_color(t.muted)),
            });

        div()
            .size_full()
            .flex()
            .flex_col()
            .justify_center()
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(t.space_small)
                    .child(
                        t.text(p.title())
                            .text_size(t.text_caption)
                            .font_weight(t.weight_label)
                            .text_color(t.muted),
                    )
                    .child(pill)
                    .when_some(message, |el, message| {
                        el.child(
                            t.text(message)
                                .w_full()
                                .text_size(t.text_caption)
                                .text_color(t.danger)
                                .whitespace_normal(),
                        )
                    })
                    .when(p.caps_warning(), |el| {
                        el.child(
                            t.text("Caps Lock is on")
                                .text_size(t.text_caption)
                                .font_weight(t.weight_label)
                                .text_color(t.accent),
                        )
                    }),
            )
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Field>(MODULE, "Field");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The state `Lock::push` in `crates/mochi-lock/src/lock.rs` sends.
    fn pushed() -> Value {
        json!({
            "typed": 4,
            "phase": "typing",
            "wait": 0,
            "message": null,
            "capsLock": true,
            "failures": 0,
            "user": "mochi",
            "hours": "24",
            "background": "/tmp/blurred.png",
            "backgrounds": { "HEADLESS-1": "/tmp/shot-HEADLESS-1.png" },
        })
    }

    #[test]
    fn the_lock_state_parses() {
        let parsed: Payload = payload(&pushed());
        assert_eq!(
            parsed,
            Payload {
                typed: 4,
                phase: "typing".into(),
                wait: 0,
                message: None,
                user: Some("mochi".into()),
                caps_lock: true,
            }
        );
        assert_eq!(parsed.title(), "Locked · mochi");
        assert_eq!(parsed.dots(), Some(4));
        assert!(parsed.caps_warning());
        assert!(!parsed.failed());
    }

    /// While arranging, the payload is the lock module's own state, which
    /// has none of the lock's fields.
    #[test]
    fn the_module_state_shows_the_hint() {
        let parsed: Payload = payload(&json!({
            "locked": false,
            "status": "unlocked",
            "problem": null,
            "services": [],
            "background": null,
        }));
        assert_eq!(parsed.title(), "Locked");
        assert_eq!(parsed.dots(), None);
        assert_eq!(parsed.hint(), "Type your password");
        assert!(!parsed.failed());
        assert!(!parsed.caps_warning());
    }

    #[test]
    fn a_failure_turns_it_red_until_typing() {
        let mut parsed: Payload = payload(&json!({
            "typed": 0,
            "phase": "waiting",
            "wait": 3,
            "message": "Wrong password",
            "capsLock": true,
        }));
        assert!(parsed.failed());
        assert_eq!(parsed.hint(), "Try again in 3 s");
        assert!(!parsed.caps_warning());
        parsed.typed = 2;
        assert!(!parsed.failed());
    }

    #[test]
    fn checking_hides_the_dots_and_many_keys_stop_at_eighteen() {
        let checking: Payload = payload(&json!({ "typed": 7, "phase": "checking" }));
        assert_eq!(checking.dots(), None);
        assert_eq!(checking.hint(), "Checking…");
        let long: Payload = payload(&json!({ "typed": 40, "phase": "typing" }));
        assert_eq!(long.dots(), Some(18));
    }
}
