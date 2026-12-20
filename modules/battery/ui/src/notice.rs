//! `Notice.qml`: a short line about the battery, like "Battery at 50% · 2 h
//! left", or about a peripheral's, with its symbol, like "MX Master 3
//! battery low · 12%".

use gpui::{
    Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div,
    prelude::FluentBuilder as _, px,
};
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, Value, ViewInit, payload};
use serde::Deserialize;

use crate::MODULE;
use crate::gauge::gauge;

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    text: String,
    level: f64,
    charging: bool,
    critical: bool,
    /// A peripheral's symbol; `null` for the laptop's battery.
    icon: Option<String>,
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
        let t = cx.theme();
        let p = &self.payload;
        let tint = if p.critical {
            t.danger
        } else if p.charging {
            t.accent
        } else {
            t.foreground
        };
        let icon = p.icon.clone().filter(|icon| !icon.is_empty());
        div()
            // design: Notice.qml is 40 pixels tall
            .h(px(40.))
            .px(t.padding)
            .flex()
            .items_center()
            .justify_center()
            .gap(t.space_small)
            // design: Notice.qml's 18 pixel peripheral symbol
            .when_some(icon, |el, icon| {
                el.child(symbol(icon).size(18.).color(tint))
            })
            // design: Notice.qml's size 15 gauge
            .child(gauge(p.level, p.charging, tint, 15.))
            .child(
                t.text(p.text.clone())
                    .font_weight(t.weight_title)
                    .text_color(if p.critical { t.danger } else { t.foreground }),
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

    /// The tour step's payload in `modules/battery/src/tour.rs`.
    #[test]
    fn the_tour_payload_parses() {
        let parsed: Payload = payload(&json!({
            "text": "Battery at 20%",
            "level": 20,
            "charging": false,
            "critical": false
        }));
        assert_eq!(
            parsed,
            Payload {
                text: "Battery at 20%".into(),
                level: 20.,
                charging: false,
                critical: false,
                icon: None,
            }
        );
    }

    /// What `lib.rs`'s `show` sends for a peripheral, and for the laptop.
    #[test]
    fn the_module_payload_parses() {
        let parsed: Payload = payload(&json!({
            "text": "MX Master 3 battery low · 12%",
            "level": 12,
            "charging": false,
            "critical": true,
            "icon": "mouse"
        }));
        assert_eq!(parsed.icon.as_deref(), Some("mouse"));
        assert!(parsed.critical);
        let parsed: Payload = payload(&json!({"text": "x", "level": 5, "icon": null}));
        assert_eq!(parsed.icon, None);
    }
}
