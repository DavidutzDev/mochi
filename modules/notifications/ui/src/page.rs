//! `Page.qml`: the control center page, the missed notifications as rows,
//! newest first, with do not disturb and clear above them. Clicking a row
//! runs its default action; the cross closes it.

use gpui::prelude::FluentBuilder as _;
use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use mochi_ui_kit::button::{Tone, button, icon_button};
use mochi_ui_kit::list_row::list_row;
use mochi_ui_kit::scroll::scroll_area;
use mochi_ui_kit::small::panel_header;
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, Value, ViewInit, payload,
};

use crate::MODULE;
use crate::app_icon::{History, Note, app_icon, markup};

// design: Page.qml's rows are 60 pixels tall, 8 apart, five in sight; the
// empty list keeps one row's height. Its icons are 34 pixels, the cross 14.
const ROW: f32 = 60.;
const ROW_GAP: f32 = 8.;
const ROWS: usize = 5;
const ICON: f32 = 34.;
const CROSS: f32 = 14.;

pub(crate) struct Page {
    payload: History,
}

/// "1 missed", "3 missed".
fn title(count: usize) -> String {
    format!("{count} missed")
}

/// The list's height: up to five rows, then it scrolls.
fn list_height(count: usize) -> f32 {
    let rows = count.min(ROWS);
    if rows == 0 {
        ROW
    } else {
        rows as f32 * ROW + (rows - 1) as f32 * ROW_GAP
    }
}

/// The subtitle as StyledText: the app's name, escaped like the body was,
/// then the first line.
fn subtitle(note: &Note) -> String {
    let app = note.app().replace('&', "&amp;").replace('<', "&lt;");
    [app.as_str(), note.line()]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" \u{b7} ")
}

impl MochiView for Page {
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

impl Render for Page {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let notes = &self.payload.notes;
        let dnd = self.payload.dnd;
        let header = panel_header("toolbar", title(notes.len()))
            .child(
                button("dnd")
                    .text(if dnd {
                        "Do not disturb is on"
                    } else {
                        "Do not disturb"
                    })
                    .when(dnd, |b| b.icon("do_not_disturb_on"))
                    .tone(if dnd { Tone::Accent } else { Tone::Neutral })
                    .on_click(|_, _, cx| cx.daemon().command(MODULE, "dnd", ["toggle"])),
            )
            .when(!notes.is_empty(), |h| {
                h.child(button("clear").text("Clear all").on_click(|_, _, cx| {
                    cx.daemon().command(MODULE, "clear", Vec::<String>::new())
                }))
            });
        let height = px(list_height(notes.len()));
        let list = if notes.is_empty() {
            // QML centers it on the empty list, which is 0 pixels tall:
            // the text sits across the list's top edge, and the page
            // keeps a row's height below.
            let half_line = t.text_body * mochi_ui_kit::theme::LINE_HEIGHT / 2.;
            div()
                .w_full()
                .h(height)
                .flex()
                .justify_center()
                .child(t.text("Nothing missed").text_color(t.muted).mt(-half_line))
                .into_any_element()
        } else {
            scroll_area("list")
                .w_full()
                .h(height)
                .content(|c| c.gap(px(ROW_GAP)))
                .children(notes.iter().enumerate().map(|(index, note)| {
                    let id = note.id();
                    let invoke = id.clone();
                    let default = note.default;
                    let line = subtitle(note);
                    list_row(("note", index))
                        .w_full()
                        .h(px(ROW))
                        .flex_none()
                        .title(note.title().to_owned())
                        .leading(app_icon(note, ICON, cx))
                        .when(!line.is_empty(), |row| {
                            row.subtitle_element(
                                div()
                                    .text_size(t.text_caption)
                                    .text_color(t.muted)
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .child(markup(("line", index), &line, note, cx)),
                            )
                        })
                        .trailing(
                            icon_button(("close", index), "close")
                                .size(CROSS)
                                .tone(Tone::Neutral)
                                .on_click(move |_, _, cx| {
                                    cx.daemon().command(MODULE, "dismiss", [id.clone()])
                                }),
                        )
                        // The row takes the click, with a default action or not, as
                        // ListRow.qml's MouseArea does.
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            if default {
                                cx.daemon().command(
                                    MODULE,
                                    "invoke",
                                    [invoke.clone(), "default".into()],
                                );
                            }
                        })
                }))
                .into_any_element()
        };
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(t.space_medium)
            .child(header)
            .child(list)
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Page>(MODULE, "Page");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_state_parses_and_reads_like_qml() {
        let parsed: History = payload(&json!({
            "dnd": true,
            "notes": [
                {"id": 3, "app": "R&D <bot>", "summary": "Build", "line": "<b>green</b>"},
                {"id": 4, "app": "Mail", "summary": "", "line": ""}
            ]
        }));
        assert!(parsed.dnd);
        assert_eq!(
            subtitle(&parsed.notes[0]),
            "R&amp;D &lt;bot> \u{b7} <b>green</b>"
        );
        assert_eq!(subtitle(&parsed.notes[1]), "Mail");
        assert_eq!(title(1), "1 missed");
    }

    #[test]
    fn five_rows_show() {
        assert_eq!(list_height(0), 60.);
        assert_eq!(list_height(1), 60.);
        assert_eq!(list_height(3), 196.);
        assert_eq!(list_height(9), 332.);
    }
}
