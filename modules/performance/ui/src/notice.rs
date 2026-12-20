//! `Notice.qml`: a short line about a reading that stays high, like
//! "CPU at 92% · firefox".

use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, Value, ViewInit, payload};
use serde::Deserialize;

use crate::MODULE;
use crate::widget::text;

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    icon: Option<String>,
    #[serde(deserialize_with = "text")]
    text: String,
    critical: Option<bool>,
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
        let critical = self.payload.critical.unwrap_or(false);
        let icon = self.payload.icon.clone().unwrap_or_else(|| "chip".into());
        div()
            // design: Notice.qml is 40 pixels tall
            .h(px(40.))
            .px(t.padding)
            .flex()
            .items_center()
            .justify_center()
            .gap(t.space_small)
            .child(
                symbol(icon)
                    .size(16.)
                    .color(if critical { t.danger } else { t.accent }),
            )
            .child(
                t.text(self.payload.text.clone())
                    .text_color(if critical { t.danger } else { t.foreground })
                    .font_weight(t.weight_title),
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

    /// What `notice` in `modules/performance/src/lib.rs` sends.
    #[test]
    fn the_payload_parses() {
        let parsed: Payload = payload(&json!({
            "icon": "memory", "text": "Memory critical · 95% · firefox", "critical": true
        }));
        assert_eq!(parsed.icon.as_deref(), Some("memory"));
        assert_eq!(parsed.text, "Memory critical · 95% · firefox");
        assert_eq!(parsed.critical, Some(true));
        let empty: Payload = payload(&json!({}));
        assert_eq!(empty, Payload::default());
    }
}
