//! `Prompt.qml`: a question pairing asks. Does the device show this code,
//! may it pair, what code it expects, or a code to type on it. Escape says
//! no; Enter accepts.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _, IntoElement,
    KeyDownEvent, ParentElement as _, Render, Styled as _, Subscription, Window, div, px,
};
use mochi_ui_kit::button::{Tone, button};
use mochi_ui_kit::daemon::EventKind;
use mochi_ui_kit::edge_light::edge_light;
use mochi_ui_kit::rolling_text::tabular;
use mochi_ui_kit::small::panel_header;
use mochi_ui_kit::text_field::{TextEvent, TextField};
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, Ticker, Value, ViewInit, WindowInfo,
    payload,
};
use serde::Deserialize;

use crate::MODULE;

#[derive(Debug, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    kind: String,
    device: String,
    code: String,
}

impl Default for Payload {
    fn default() -> Self {
        Self {
            kind: "confirm".into(),
            device: "A device".into(),
            code: String::new(),
        }
    }
}

// design: Prompt.qml is 400 pixels wide, its field 40 tall, the code's
// letters 6 pixels apart
const WIDTH: f32 = 400.;
const FIELD_HEIGHT: f32 = 40.;
const LETTER_SPACING: f32 = 6.;

/// What the question says.
fn question(kind: &str) -> &'static str {
    match kind {
        "confirm" => "Does the device show this code?",
        "allow" => "It wants to pair without a code. Allow it?",
        "pin" => "Type the code the device shows, or the one it expects, like 0000.",
        _ => "Type this code on the device, then press Enter on it.",
    }
}

/// The accepting button's text.
fn accept_label(kind: &str) -> &'static str {
    match kind {
        "show" => "Done",
        "pin" => "Pair",
        _ => "Yes",
    }
}

pub(crate) struct Prompt {
    payload: Payload,
    focus: FocusHandle,
    input: Entity<TextField>,
    /// The edge light's sweep: pairing waits on the answer.
    ticker: Ticker,
    /// The window it shows in, for `Daemon.shows`.
    window: WindowInfo,
    _input_events: Subscription,
}

impl Prompt {
    fn accept(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let _ = window;
        match self.payload.kind.as_str() {
            "pin" => {
                let text = self.input.read(cx).text().to_owned();
                if !text.is_empty() {
                    cx.daemon().command("bluetooth", "pin", [text]);
                }
            }
            "show" => cx.daemon().event(EventKind::Dismiss),
            _ => cx.daemon().command("bluetooth", "answer", ["yes"]),
        }
    }

    fn refuse(cx: &mut Context<Self>) {
        cx.daemon().command("bluetooth", "answer", ["no"]);
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" => {
                cx.stop_propagation();
                Self::refuse(cx);
            }
            "enter" => {
                cx.stop_propagation();
                self.accept(window, cx);
            }
            _ => {}
        }
    }
}

impl MochiView for Prompt {
    fn new(value: &Value, init: ViewInit, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let payload: Payload = payload(value);
        let input = cx.new(TextField::new);
        let events = cx.subscribe_in(&input, window, |this, _, event, window, cx| match event {
            TextEvent::Submit => this.accept(window, cx),
            TextEvent::Escape => Self::refuse(cx),
            _ => {}
        });
        Self {
            payload,
            focus: cx.focus_handle(),
            input,
            ticker: Ticker::new(),
            window: init.window,
            _input_events: events,
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.payload = payload(value);
        cx.notify();
    }
}

impl Render for Prompt {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pin = self.payload.kind == "pin";
        // `focus: true`, and the field's `forceActiveFocus()` for a code:
        // the prompt keeps the keyboard while it shows.
        if pin {
            let input = self.input.read(cx);
            if !input.is_focused(window) {
                let handle = gpui::Focusable::focus_handle(input, cx);
                window.focus(&handle, cx);
            }
        } else if !self.focus.contains_focused(window, cx) {
            window.focus(&self.focus, cx);
        }
        let t = cx.theme().clone();
        // The sweep runs while it can be seen; under reduced motion it holds.
        let shows = cx.daemon().shows(&self.window) && !t.reduced_motion;
        self.ticker.set_running(shows, cx);
        let now = self.ticker.now(cx);
        let kind = self.payload.kind.clone();
        let shows_code = kind == "confirm" || kind == "show";

        let code = div()
            .flex()
            .justify_center()
            .font_family(t.font_family.clone())
            .font_features(tabular())
            .text_size(t.text_display)
            .line_height(gpui::relative(mochi_ui_kit::theme::LINE_HEIGHT))
            .font_weight(t.weight_title)
            .text_color(t.foreground)
            .children(
                self.payload
                    .code
                    .chars()
                    .map(|c| div().mr(px(LETTER_SPACING)).child(c.to_string())),
            );
        let field = div()
            .w_full()
            .h(px(FIELD_HEIGHT))
            .rounded(px(FIELD_HEIGHT / 2.))
            .bg(t.surface)
            .px(t.space_large)
            .flex()
            .items_center()
            .overflow_hidden()
            .child(self.input.clone());
        let buttons = div()
            .flex()
            .justify_end()
            .gap(t.space_small)
            .when(kind != "show", |d| {
                d.child(
                    button("no")
                        .text(if pin { "Cancel" } else { "No" })
                        .tone(Tone::Ghost)
                        .on_click(cx.listener(|_, _, _, cx| Self::refuse(cx))),
                )
            })
            .child(
                button("yes")
                    .text(accept_label(&kind))
                    .tone(Tone::Accent)
                    .on_click(cx.listener(|this, _, window, cx| this.accept(window, cx))),
            );

        div()
            .id("prompt")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .relative()
            .w(px(WIDTH))
            .p(t.padding)
            .flex()
            .flex_col()
            .gap(t.space_medium)
            .child(
                edge_light("edge")
                    .radius(f32::from(t.radius_surface))
                    .working(true)
                    .now(now),
            )
            .child(panel_header(
                "header",
                format!("Pair {}", self.payload.device),
            ))
            .child(
                t.text(question(&kind))
                    .whitespace_normal()
                    .text_color(t.muted),
            )
            .when(shows_code, |d| d.child(code))
            .when(pin, |d| d.child(field))
            .child(buttons)
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Prompt>(MODULE, "Prompt");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// What `modules/bluetooth/src/lib.rs` sends for each question.
    #[test]
    fn the_payloads_parse() {
        let confirm: Payload = payload(&json!({
            "kind": "confirm", "device": "WH-1000XM4", "code": "012345"
        }));
        assert_eq!(confirm.code, "012345");
        assert_eq!(question(&confirm.kind), "Does the device show this code?");
        let allow: Payload = payload(&json!({"kind": "allow", "device": "Mouse"}));
        assert_eq!(allow.code, "");
        assert_eq!(accept_label(&allow.kind), "Yes");
        let pin: Payload = payload(&json!({"kind": "pin", "device": "Keyboard"}));
        assert_eq!(accept_label(&pin.kind), "Pair");
        let show: Payload = payload(&json!({"kind": "show", "device": "Pad", "code": "4821"}));
        assert_eq!(accept_label(&show.kind), "Done");
        let empty: Payload = payload(&json!({}));
        assert_eq!(
            (empty.kind.as_str(), empty.device.as_str()),
            ("confirm", "A device")
        );
    }
}
