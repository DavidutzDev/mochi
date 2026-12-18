//! `History.qml`: the missed notifications, newest first, with do not
//! disturb and clear. Clicking one runs its default action; the cross closes
//! it.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use mochi_ui_kit::button::{Tone, button};
use mochi_ui_kit::edge_light::edge_light;
use mochi_ui_kit::small::panel_header;
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, Value, ViewInit, payload,
};

use crate::MODULE;
use crate::app_icon::{History as Payload, app_icon, markup};

// design: History.qml is 400 pixels wide and shows five rows
const WIDTH: f32 = 400.;
const SHOWN: usize = 5;

pub(crate) struct History {
    payload: Payload,
}

impl MochiView for History {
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

impl Render for History {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let notes = &self.payload.notes;
        let dnd = self.payload.dnd;
        let header = panel_header("header", "Notifications")
            .child(
                button("dnd")
                    .text(if dnd {
                        "Do not disturb: on"
                    } else {
                        "Do not disturb: off"
                    })
                    .tone(if dnd { Tone::Accent } else { Tone::Neutral })
                    .on_click(|_, _, cx| cx.daemon().command(MODULE, "dnd", ["toggle"])),
            )
            .when(!notes.is_empty(), |h| {
                h.child(button("clear").text("Clear").on_click(|_, _, cx| {
                    cx.daemon().command(MODULE, "clear", Vec::<String>::new())
                }))
            });
        let rows = notes.iter().take(SHOWN).enumerate().map(|(index, note)| {
            let id = note.id();
            let default = note.default;
            let invoke = id.clone();
            div()
                .id(("note", index))
                .w_full()
                .h(t.row_height)
                .flex()
                .items_center()
                .gap(t.space_small)
                .when(default, |row| {
                    row.cursor_pointer().on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        cx.daemon()
                            .command(MODULE, "invoke", [invoke.clone(), "default".into()]);
                    })
                })
                .child(app_icon(note, f32::from(t.control_height), cx))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(
                            t.text(note.title().to_owned())
                                .font_weight(t.weight_title)
                                .overflow_hidden()
                                .text_ellipsis(),
                        )
                        .when(!note.line().is_empty(), |col| {
                            col.child(
                                div()
                                    .font_family(t.font_family.clone())
                                    .line_height(gpui::relative(mochi_ui_kit::theme::LINE_HEIGHT))
                                    .text_size(t.text_caption)
                                    .text_color(t.muted)
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .child(markup(("line", index), note.line(), note, cx)),
                            )
                        }),
                )
                .child(
                    button(("close", index))
                        .icon("close")
                        .on_click(move |_, _, cx| {
                            cx.daemon().command(MODULE, "dismiss", [id.clone()])
                        }),
                )
        });
        div()
            .relative()
            .w(px(WIDTH))
            .p(t.padding)
            .flex()
            .flex_col()
            .gap(t.space_small)
            .child(edge_light("edge").radius(f32::from(t.radius_surface)))
            .child(header)
            .when(notes.is_empty(), |col| {
                col.child(t.text("Nothing missed").text_color(t.muted))
            })
            .children(rows)
            .when(notes.len() > SHOWN, |col| {
                col.child(
                    t.text(format!("{} more", notes.len() - SHOWN))
                        .text_size(t.text_caption)
                        .text_color(t.muted),
                )
            })
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<History>(MODULE, "History");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_history_parses() {
        let parsed: Payload = payload(&json!({
            "dnd": false,
            "notes": [
                {"id": 1, "app": "Mail", "summary": "", "line": "<b>Hi</b>", "default": false},
                {"id": 2, "app": "Chat", "summary": "Ada", "line": "", "default": true}
            ]
        }));
        assert_eq!(parsed.notes.len(), 2);
        assert_eq!(parsed.notes[0].title(), "Mail");
        assert_eq!(parsed.notes[1].id(), "2");
        assert!(parsed.notes[1].default);
    }
}
