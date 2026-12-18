//! `Bubble.qml`: while a device is connected, the Bluetooth symbol, with the
//! device's battery when it reports one. A click opens the control center's
//! Bluetooth page, which the bubble's host does.

use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use mochi_ui_kit::rolling_text::rolling_text;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, Value, ViewInit, payload};
use serde::Deserialize;

use crate::MODULE;

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    count: Option<u32>,
    name: Option<String>,
    battery: Option<i64>,
}

/// What the pointer resting on it shows beside it. The bubble host has no
/// way to ask a view for it yet (W0-E request 1), so only the tests read it.
#[cfg_attr(not(test), allow(dead_code))]
fn tooltip(payload: &Payload) -> String {
    let count = payload.count.unwrap_or(1);
    if count > 1 {
        return format!("{count} devices connected");
    }
    let name = payload.name.as_deref().unwrap_or("A device");
    match payload.battery {
        Some(battery) => format!("{name} \u{b7} {battery}% battery"),
        None => format!("{name} connected"),
    }
}

pub(crate) struct Bubble {
    payload: Payload,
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
        let battery = self.payload.battery;
        div()
            // design: Bubble.qml is 26 pixels tall, 4 pixels each side
            .h(px(26.))
            .px(px(4.))
            .flex()
            .items_center()
            .justify_center()
            .gap(t.space_tiny)
            .child(symbol("bluetooth_connected").size(15.).color(t.accent))
            .children(battery.map(|battery| {
                rolling_text("battery", format!("{battery}%"))
                    .color(if battery <= 15 {
                        t.danger
                    } else {
                        t.foreground
                    })
                    .size(f32::from(t.text_caption))
            }))
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Bubble>(MODULE, "Bubble");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// What `model::bubble` sends.
    #[test]
    fn the_payload_parses() {
        let parsed: Payload = payload(&json!({
            "count": 1, "name": "WH-1000XM4", "icon": "audio-headphones", "battery": 72
        }));
        assert_eq!(parsed.battery, Some(72));
        assert_eq!(tooltip(&parsed), "WH-1000XM4 \u{b7} 72% battery");
        let none: Payload = payload(&json!({
            "count": 1, "name": "Mouse", "icon": null, "battery": null
        }));
        assert_eq!(none.battery, None);
        assert_eq!(tooltip(&none), "Mouse connected");
        let two: Payload = payload(&json!({"count": 2, "name": "A", "battery": 5}));
        assert_eq!(tooltip(&two), "2 devices connected");
    }
}
