//! `Done.qml`: a custom timer ran out. Its label, how long it ran, and
//! buttons to start it again, to give it a little more, or to close this.

use gpui::{Context, IntoElement, Render, Window};
use mochi_ui_kit::button::{Tone, action_button};
use mochi_ui_kit::daemon::EventKind;
use mochi_ui_kit::{DaemonExt as _, MochiView, Registry, Value, ViewInit, payload};
use serde::Deserialize;

use crate::MODULE;
use crate::notice::card;

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    label: String,
    length: Option<String>,
    /// What Again types.
    again: Option<String>,
    /// What +1 min types, and its button's text.
    more: Option<String>,
    more_label: Option<String>,
}

pub(crate) struct Done {
    payload: Payload,
}

/// Starts `timer` as the launcher's `:t` would, and closes this.
fn start(timer: &str, cx: &mut gpui::App) {
    let daemon = cx.daemon();
    daemon.command("timer", "add", [timer]);
    daemon.event(EventKind::Dismiss);
}

impl MochiView for Done {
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

impl Render for Done {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = &self.payload;
        let title = if p.label.is_empty() {
            "Time's up".to_owned()
        } else {
            p.label.clone()
        };
        let body = format!("Your {} timer ran out.", p.length.as_deref().unwrap_or(""));
        let more = p.more.clone().unwrap_or_else(|| "1m".into());
        let again = p.again.clone().unwrap_or_default();
        let buttons = vec![
            action_button("done", window, cx)
                .text("Done")
                .tone(Tone::Ghost)
                .on_click(|_, _, cx| cx.daemon().event(EventKind::Dismiss))
                .into_any_element(),
            action_button("more", window, cx)
                .text(p.more_label.clone().unwrap_or_else(|| "+1 min".into()))
                .tone(Tone::Ghost)
                .on_click(move |_, _, cx| start(&more, cx))
                .into_any_element(),
            action_button("again", window, cx)
                .text("Again")
                .icon("replay")
                .tone(Tone::Accent)
                .on_click(move |_, _, cx| start(&again, cx))
                .into_any_element(),
        ];
        card("alarm", title.into(), body.into(), buttons, cx)
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Done>(MODULE, "Done");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The tour step's payload in `modules/timer/src/tour.rs`.
    #[test]
    fn the_payload_parses() {
        let parsed: Payload = payload(&json!({
            "label": "Tea", "name": "Tea", "length": "15 min", "again": "15m Tea",
            "more": "1m Tea", "more_label": "+1 min"
        }));
        assert_eq!(
            parsed,
            Payload {
                label: "Tea".into(),
                length: Some("15 min".into()),
                again: Some("15m Tea".into()),
                more: Some("1m Tea".into()),
                more_label: Some("+1 min".into()),
            }
        );
    }
}
