//! `Compact.qml`: a popup, laid out like the top of the media player: a large
//! icon or picture, then the app, the summary and the start of the body.
//! Clicking it shows the whole notification with the app's buttons (the
//! island host sends that click).

use gpui::prelude::FluentBuilder as _;
use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, Value, ViewInit, payload};

use crate::MODULE;
use crate::app_icon::{Note, app_icon, markup};

// design: Compact.qml is 380 pixels wide with a 64 pixel icon and 2 pixels
// between its lines
const WIDTH: f32 = 380.;
const ICON: f32 = 64.;
const LINE_GAP: f32 = 2.;

pub(crate) struct Compact {
    payload: Note,
}

impl MochiView for Compact {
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

impl Render for Compact {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let note = &self.payload;
        let app = note.app();
        let text = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(px(LINE_GAP))
            .when(!app.is_empty(), |col| {
                col.child(
                    t.text(app.to_owned())
                        .text_size(t.text_caption)
                        .text_color(t.muted)
                        .overflow_hidden()
                        .text_ellipsis(),
                )
            })
            .child(
                t.text(note.title().to_owned())
                    .text_size(t.text_title)
                    .font_weight(t.weight_title)
                    .text_color(if note.critical() {
                        t.accent
                    } else {
                        t.foreground
                    })
                    .overflow_hidden()
                    .text_ellipsis(),
            )
            .when(!note.body().is_empty(), |col| {
                col.child(
                    div()
                        .font_family(t.font_family.clone())
                        .line_height(gpui::relative(mochi_ui_kit::theme::LINE_HEIGHT))
                        .text_size(t.text_body)
                        .text_color(t.muted)
                        .line_clamp(2)
                        .text_ellipsis()
                        .child(markup("body", note.body(), note, cx)),
                )
            });
        div()
            .w(px(WIDTH))
            .p(t.padding)
            .flex()
            .items_center()
            .gap(t.space_medium)
            .child(app_icon(note, ICON, cx))
            .child(text)
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Compact>(MODULE, "Compact");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The first tour step's payload in `modules/notifications/src/tour.rs`.
    #[test]
    fn the_tour_payload_parses() {
        let parsed: Note = payload(&json!({
            "id": 12,
            "app": "Discord",
            "icon": "discord",
            "image": null,
            "summary": "Alex",
            "body": "Are we still on for tonight?",
            "line": "Are we still on for tonight?",
            "actions": [{"key": "default", "label": "View"}],
            "default": true,
            "reply": null,
            "urgency": "normal",
            "received_ms": 1_760_000_000_000_i64
        }));
        assert_eq!(parsed.title(), "Alex");
        assert_eq!(parsed.body(), "Are we still on for tonight?");
        assert!(parsed.default && !parsed.critical());
        assert_eq!(parsed.received_ms, Some(1_760_000_000_000.));
    }
}
