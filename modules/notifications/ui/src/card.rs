//! `Card.qml`: the control center card, the latest missed notification and
//! how many there are.

use gpui::prelude::FluentBuilder as _;
use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div};
use mochi_ui_kit::rolling_text::rolling_text;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, Value, ViewInit, payload};

use crate::MODULE;
use crate::app_icon::{History, app_icon, markup};

pub(crate) struct Card {
    payload: History,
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
        let root = div().w_full().h(t.control_height).flex().items_center();
        let Some(latest) = self.payload.notes.first() else {
            let dnd = self.payload.dnd;
            return root.gap(t.space_small).child(
                div()
                    .flex()
                    .items_center()
                    .gap(t.space_small)
                    .child(
                        symbol(if dnd {
                            "do_not_disturb_on"
                        } else {
                            "notifications_off"
                        })
                        .size(f32::from(t.text_title))
                        .color(t.muted),
                    )
                    .child(
                        t.text(if dnd {
                            "Nothing missed, do not disturb"
                        } else {
                            "Nothing missed"
                        })
                        .text_color(t.muted),
                    ),
            );
        };
        let count = self.payload.notes.len();
        // design: the count's pill is twice the caption tall
        let pill = t.text_caption * 2.;
        root.gap(t.space_small)
            .child(app_icon(latest, f32::from(t.control_height), cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        t.text(latest.title().to_owned())
                            .font_weight(t.weight_label)
                            .overflow_hidden()
                            .text_ellipsis(),
                    )
                    .when(!latest.line().is_empty(), |col| {
                        col.child(
                            div()
                                .font_family(t.font_family.clone())
                                .line_height(gpui::relative(mochi_ui_kit::theme::LINE_HEIGHT))
                                .text_size(t.text_caption)
                                .text_color(t.muted)
                                .whitespace_nowrap()
                                .overflow_hidden()
                                .text_ellipsis()
                                .child(markup("line", latest.line(), latest, cx)),
                        )
                    }),
            )
            // How many in all, when there's more than this one.
            .when(count > 1, |row| {
                row.child(
                    div()
                        .flex_none()
                        .h(pill)
                        .min_w(pill)
                        .px(t.space_small)
                        .rounded(pill / 2.)
                        .bg(t.raised)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            rolling_text("count", count.to_string())
                                .color(t.foreground)
                                .size(f32::from(t.text_caption))
                                .weight(t.weight_title),
                        ),
                )
            })
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Card>(MODULE, "Card");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The module's state, as `history_payload` in
    /// `modules/notifications/src/lib.rs` builds it.
    #[test]
    fn the_state_parses() {
        let parsed: History = payload(&json!({
            "dnd": true,
            "notes": [{
                "id": 12, "app": "Discord", "icon": "discord", "image": null,
                "summary": "Alex", "body": "Are we still on for tonight?",
                "line": "Are we still on for tonight?",
                "actions": [{"key": "view", "label": "View"}],
                "default": true, "reply": null, "urgency": "normal",
                "received_ms": 1_760_000_000_000_i64
            }]
        }));
        assert!(parsed.dnd);
        assert_eq!(parsed.notes.len(), 1);
        assert_eq!(parsed.notes[0].id(), "12");
        assert_eq!(parsed.notes[0].actions[0].label, "View");
        assert_eq!(parsed.notes[0].reply(), "");
    }
}
