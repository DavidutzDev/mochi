//! `Notice.qml`: a phase ran out. Focus offers the break, or says it started
//! by itself with `auto_break`; a break offers the next focus session. Done
//! closes this.

use gpui::{
    AnyElement, App, Context, IntoElement, ParentElement as _, Render, SharedString, Styled as _,
    Window, div, px,
};
use mochi_ui_kit::button::{Tone, action_button};
use mochi_ui_kit::daemon::EventKind;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, Value, ViewInit, payload,
};
use serde::Deserialize;

use crate::MODULE;

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    finished: String,
    started: bool,
    minutes: u64,
    long: bool,
    sessions: u64,
}

impl Payload {
    fn focused(&self) -> bool {
        self.finished == "focus"
    }

    fn sessions(&self) -> String {
        if self.sessions == 1 {
            "1 session done".into()
        } else {
            format!("{} sessions done", self.sessions)
        }
    }

    fn pause(&self) -> String {
        if self.long {
            format!("a long break of {} minutes", self.minutes)
        } else {
            format!("a {}-minute break", self.minutes)
        }
    }

    fn title(&self) -> &'static str {
        if self.focused() {
            "Focus done"
        } else {
            "Break over"
        }
    }

    fn body(&self) -> String {
        if !self.focused() {
            format!("Ready for another {} minutes of focus?", self.minutes)
        } else if self.started {
            format!("{}, and {} has started.", self.sessions(), self.pause())
        } else {
            format!("{}. Take {}?", self.sessions(), self.pause())
        }
    }
}

// design: Notice.qml and Done.qml are 420 wide, with a 40 pixel round icon
pub(crate) const WIDTH: f32 = 420.;
const BADGE: f32 = 40.;

pub(crate) struct Notice {
    payload: Payload,
}

/// The layout Notice and Done share: a round accent icon, a title and a
/// line under it, then the buttons on the right.
pub(crate) fn card(
    icon: &str,
    title: SharedString,
    body: SharedString,
    buttons: Vec<AnyElement>,
    cx: &App,
) -> impl IntoElement + use<> {
    let t = cx.theme();
    div()
        .w(px(WIDTH))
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
                        .size(px(BADGE))
                        .rounded_full()
                        .bg(t.accent)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            symbol(SharedString::from(icon.to_owned()))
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
                        .gap(px(2.)) // design: Notice.qml's spacing
                        .child(
                            t.text(title)
                                .overflow_hidden()
                                .text_ellipsis()
                                .text_size(t.text_title)
                                .font_weight(t.weight_title),
                        )
                        .child(t.text(body).whitespace_normal().text_color(t.muted)),
                ),
        )
        .child(
            div()
                .flex()
                .justify_end()
                .gap(t.space_small)
                .children(buttons),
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
        let p = &self.payload;
        let focused = p.focused();
        let mut buttons = Vec::new();
        if focused && p.started {
            buttons.push(
                action_button("skip", window, cx)
                    .text("Skip the break")
                    .tone(Tone::Ghost)
                    .on_click(|_, _, cx| cx.daemon().command("timer", "start", [] as [&str; 0]))
                    .into_any_element(),
            );
        }
        buttons.push(
            action_button("done", window, cx)
                .text("Done")
                .tone(if focused && p.started {
                    Tone::Accent
                } else {
                    Tone::Ghost
                })
                .on_click(|_, _, cx| cx.daemon().event(EventKind::Dismiss))
                .into_any_element(),
        );
        if !p.started {
            buttons.push(
                action_button("next", window, cx)
                    .text(if focused {
                        "Start the break"
                    } else {
                        "Start focus"
                    })
                    .icon(if focused { "coffee" } else { "play" })
                    .tone(Tone::Accent)
                    .on_click(move |_, _, cx| {
                        let action = if focused { "break" } else { "start" };
                        cx.daemon().command("timer", action, [] as [&str; 0]);
                    })
                    .into_any_element(),
            );
        }
        card(
            if focused { "coffee" } else { "timer" },
            p.title().into(),
            p.body().into(),
            buttons,
            cx,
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

    /// The tour step's payload in `modules/timer/src/tour.rs`.
    #[test]
    fn the_payload_parses() {
        let parsed: Payload = payload(&json!({
            "finished": "focus", "next": "break", "minutes": 5, "long": false,
            "started": false, "sessions": 2
        }));
        assert_eq!(
            parsed,
            Payload {
                finished: "focus".into(),
                started: false,
                minutes: 5,
                long: false,
                sessions: 2
            }
        );
        assert_eq!(parsed.title(), "Focus done");
        assert_eq!(parsed.body(), "2 sessions done. Take a 5-minute break?");
    }

    #[test]
    fn the_text_follows_the_phase() {
        let started: Payload = payload(&json!({
            "finished": "focus", "minutes": 15, "long": true, "started": true, "sessions": 1
        }));
        assert_eq!(
            started.body(),
            "1 session done, and a long break of 15 minutes has started."
        );
        let over: Payload = payload(&json!({"finished": "break", "minutes": 25}));
        assert_eq!(over.title(), "Break over");
        assert_eq!(over.body(), "Ready for another 25 minutes of focus?");
    }
}
