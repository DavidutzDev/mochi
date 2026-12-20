//! `Notice.qml`: how an action on dropped files went, when its panel was
//! closed before it finished.

use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, Value, ViewInit, payload};
use serde::Deserialize;

use crate::MODULE;
use crate::hint::HEIGHT;

/// `finish` in `modules/drop/src/lib.rs`.
#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    icon: Option<String>,
    text: String,
    failed: bool,
}

// design: Notice.qml's text is at most 420 wide
const TEXT_WIDTH: f32 = 420.;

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
        let icon = p.icon.clone().unwrap_or_else(|| "check_circle".into());
        div()
            .h(px(HEIGHT))
            .px(t.padding)
            .flex()
            .items_center()
            .justify_center()
            .gap(t.space_small)
            .child(symbol(icon).color(if p.failed { t.danger } else { t.success }))
            .child(
                t.text(p.text.clone())
                    .max_w(px(TEXT_WIDTH))
                    .overflow_hidden()
                    .text_ellipsis()
                    .font_weight(t.weight_label),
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

    #[test]
    fn the_payload_parses() {
        let parsed: Payload = payload(&json!({
            "icon": "folder_zip", "text": "Compressed 3 files", "failed": false
        }));
        assert_eq!(
            parsed,
            Payload {
                icon: Some("folder_zip".into()),
                text: "Compressed 3 files".into(),
                failed: false
            }
        );
    }
}
