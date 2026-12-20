//! `Card.qml`: the control center card. How much the history holds and
//! where, with buttons to pause it and to clear it. Its payload is the
//! module's published state.

use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use mochi_ui_kit::button::icon_button;
use mochi_ui_kit::rolling_text::rolling_text;
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, Value, ViewInit, payload,
};
use serde::Deserialize;

use crate::MODULE;

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    count: u32,
    pins: u32,
    paused: bool,
    /// `memory` or `disk`.
    storage: String,
    warning: Option<String>,
}

/// "Paused", "1 entry" or "3 entries", then the pins when there are some.
fn summary(payload: &Payload) -> String {
    let count = match payload.count {
        _ if payload.paused => "Paused".to_owned(),
        1 => "1 entry".to_owned(),
        count => format!("{count} entries"),
    };
    if payload.pins > 0 {
        format!("{count} \u{b7} {} pinned", payload.pins)
    } else {
        count
    }
}

/// Where the history is kept, or what went wrong.
fn place(payload: &Payload) -> &str {
    match &payload.warning {
        Some(warning) => warning,
        None if payload.storage == "disk" => "Encrypted on disk",
        None => "In memory until you log out",
    }
}

pub(crate) struct Card {
    payload: Payload,
}

impl MochiView for Card {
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

impl Render for Card {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let paused = self.payload.paused;
        let text = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(
                rolling_text("summary", summary(&self.payload))
                    .size(f32::from(t.text_body))
                    .weight(t.weight_title),
            )
            .child(
                t.text(place(&self.payload).to_owned())
                    .w_full()
                    .overflow_hidden()
                    .text_ellipsis()
                    .text_size(t.text_caption)
                    .text_color(if self.payload.warning.is_some() {
                        t.danger
                    } else {
                        t.muted
                    }),
            );
        let buttons = div()
            .flex()
            .flex_none()
            .items_center()
            // design: Card.qml's 2 pixel gap between the buttons
            .gap(px(2.))
            .child(
                // design: Card.qml's 16 pixel icons
                icon_button("pause", if paused { "play" } else { "pause" })
                    .size(16.)
                    .on_click(|_, _, cx| cx.daemon().command(MODULE, "pause", ["toggle"])),
            )
            .child(
                icon_button("clear", "trash")
                    .size(16.)
                    .disabled(self.payload.count == 0)
                    .on_click(|_, _, cx| cx.daemon().command::<&str>(MODULE, "clear", [])),
            );
        div()
            .w_full()
            .h(t.row_height)
            .flex()
            .items_center()
            .gap(t.space_small)
            .child(text)
            .child(buttons)
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Card>(MODULE, "Card");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The state `publish` in `modules/clipboard/src/lib.rs` sends.
    #[test]
    fn the_state_parses() {
        let parsed: Payload = payload(&json!({
            "entries": [],
            "count": 12,
            "pins": 2,
            "paused": false,
            "storage": "disk",
            "warning": null
        }));
        assert_eq!(summary(&parsed), "12 entries \u{b7} 2 pinned");
        assert_eq!(place(&parsed), "Encrypted on disk");
    }

    #[test]
    fn the_summary_reads_as_in_qml() {
        let one = Payload {
            count: 1,
            ..Payload::default()
        };
        assert_eq!(summary(&one), "1 entry");
        assert_eq!(place(&one), "In memory until you log out");
        let paused = Payload {
            paused: true,
            pins: 1,
            warning: Some("Cannot read the history".into()),
            ..Payload::default()
        };
        assert_eq!(summary(&paused), "Paused \u{b7} 1 pinned");
        assert_eq!(place(&paused), "Cannot read the history");
    }
}
