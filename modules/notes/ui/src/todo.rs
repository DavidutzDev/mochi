//! `Todo.qml`: a to-do list widget. Its title and how many are done, the
//! items, a click marks one done, and a field at the bottom adds one. Each
//! placed widget has its own list, kept by the notes module under its
//! instance id, which comes in the payload as for `Note`.

use gpui::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable as _, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _,
    Subscription, Window, div, px,
};
use mochi_ui_kit::rolling_text::rolling_text;
use mochi_ui_kit::scroll::scroll_area;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::text_field::{TextEvent, TextField};
use mochi_ui_kit::{
    ActiveTheme as _, Daemon, DaemonExt as _, MochiView, Registry, Value, ViewInit, payload,
};

use crate::MODULE;
use crate::note::{Item, Payload, heading};

// design: Todo.qml's rows are at least 26 tall with 8 pixels around the
// text, 2 apart; the check is 16 with a 1.5 ring and an 11 pixel mark, the
// remove sign 12 with 6 pixels of reach, the add row 28 with a 14 pixel plus
const ROW: f32 = 26.;
const ROW_PADDING: f32 = 4.;
const ROW_GAP: f32 = 2.;
const CHECK: f32 = 16.;
const CHECK_RING: f32 = 1.5;
const CHECK_MARK: f32 = 11.;
const REMOVE: f32 = 12.;
const REMOVE_REACH: f32 = 6.;
const ADD_ROW: f32 = 28.;
const PLUS: f32 = 14.;
const PLACEHOLDER: &str = "Add an item";

pub(crate) struct Todo {
    payload: Payload,
    field: Entity<TextField>,
    focus: FocusHandle,
    /// The row under the pointer, and whether it's on its remove sign.
    hovered: Option<(usize, bool)>,
    clear_hovered: bool,
    _subscriptions: Vec<Subscription>,
}

/// The items shown, with their place in the whole list, which the actions
/// take: all of them, or those not done with `done = "hide"`.
fn shown(items: &[Item], hide_done: bool) -> Vec<(usize, &Item)> {
    items
        .iter()
        .enumerate()
        .filter(|(_, item)| !hide_done || !item.done)
        .collect()
}

fn command(action: &str, instance: &str, index: usize, cx: &mut App) {
    cx.daemon()
        .command("notes", action, [instance.to_owned(), index.to_string()]);
}

impl Todo {
    fn typed(
        &mut self,
        _field: &Entity<TextField>,
        event: &TextEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            TextEvent::Submit => {
                let text = self.field.read(cx).text().to_owned();
                if !text.trim().is_empty() {
                    cx.daemon()
                        .command("notes", "add", [self.payload.instance.clone(), text]);
                }
                self.field.update(cx, |field, cx| field.set_text("", cx));
            }
            TextEvent::Escape => {
                self.field.update(cx, |field, cx| field.set_text("", cx));
                window.blur(cx);
            }
            _ => {}
        }
    }
}

impl MochiView for Todo {
    fn new(value: &Value, _init: ViewInit, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Daemon::watch_state("notes", cx);
        let field = cx.new(|cx| {
            let mut field = TextField::new(cx);
            field.set_placeholder(PLACEHOLDER, cx);
            field
        });
        let focus = field.read(cx).focus_handle(cx);
        let subscriptions = vec![
            cx.subscribe_in(&field, window, Self::typed),
            cx.on_focus(&focus, window, |this, _, cx| {
                this.field
                    .update(cx, |field, cx| field.set_placeholder("", cx));
            }),
            cx.on_blur(&focus, window, |this, _, cx| {
                this.field
                    .update(cx, |field, cx| field.set_placeholder(PLACEHOLDER, cx));
            }),
        ];
        Self {
            payload: payload(value),
            field,
            focus,
            hovered: None,
            clear_hovered: false,
            _subscriptions: subscriptions,
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.payload = payload(value);
        cx.notify();
    }

    /// It takes text, so the desktop gives it the keyboard on a click.
    fn wants_keyboard(&self) -> bool {
        true
    }
}

impl Render for Todo {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = self.payload.page(cx.daemon().state("notes"));
        let items = page.items;
        let hide = self.payload.settings.done.as_deref() == Some("hide");
        let done = items.iter().filter(|item| item.done).count();
        let title = self
            .payload
            .settings
            .title
            .clone()
            .unwrap_or_else(|| "To-do".into());
        let instance = self.payload.instance.clone();
        let this = cx.entity();
        let t = cx.theme();

        let header = div()
            .flex_none()
            .w_full()
            .flex()
            .items_center()
            .gap(t.space_small)
            .child(heading(&title, t))
            .when(!items.is_empty(), |row| {
                row.child(
                    rolling_text("count", format!("{done} of {} done", items.len()))
                        .color(t.muted)
                        .size(f32::from(t.text_caption)),
                )
            })
            .child(div().flex_1())
            .when(done > 0, |row| {
                let instance = instance.clone();
                let this = this.clone();
                row.child(
                    t.text("Clear done")
                        .id("clear")
                        .text_size(t.text_caption)
                        .text_color(if self.clear_hovered {
                            t.foreground
                        } else {
                            t.muted
                        })
                        .cursor_pointer()
                        .on_hover(move |over, _, cx| {
                            this.update(cx, |this, cx| {
                                this.clear_hovered = *over;
                                cx.notify();
                            });
                        })
                        .on_click(move |_, _, cx| {
                            cx.daemon().command("notes", "clear", [instance.as_str()]);
                        }),
                )
            });

        let rows = shown(&items, hide).into_iter().map(|(index, item)| {
            let over_row = self.hovered.is_some_and(|(row, _)| row == index);
            let over_remove = self.hovered == Some((index, true));
            let check = div()
                .flex_none()
                .size(px(CHECK))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .when(item.done, |check| {
                    check
                        .bg(t.accent)
                        .child(symbol("check").size(CHECK_MARK).color(t.on_accent))
                })
                .when(!item.done, |check| {
                    check.border(px(CHECK_RING)).border_color(t.muted)
                });
            let label = t
                .text(item.text.clone())
                .flex_1()
                .min_w_0()
                .whitespace_normal()
                .text_color(if item.done { t.muted } else { t.foreground })
                .when(item.done, |label| label.line_through());
            let remove = {
                let this = this.clone();
                let instance = instance.clone();
                div()
                    .id(("remove", index))
                    .flex_none()
                    .p(px(REMOVE_REACH))
                    .m(px(-REMOVE_REACH))
                    .cursor_pointer()
                    .opacity(if over_row { 1. } else { 0. })
                    .on_hover(move |over, _, cx| {
                        this.update(cx, |this, cx| {
                            let row = this.hovered.filter(|(row, _)| *row == index);
                            if *over {
                                this.hovered = Some((index, true));
                            } else if row.is_some() {
                                this.hovered = Some((index, false));
                            }
                            cx.notify();
                        });
                    })
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        command("delete", &instance, index, cx);
                    })
                    .child(symbol("close").size(REMOVE).color(if over_remove {
                        t.danger
                    } else {
                        t.muted
                    }))
            };
            let this = this.clone();
            let instance = instance.clone();
            div()
                .id(("item", index))
                .flex_none()
                .w_full()
                .min_h(px(ROW))
                .py(px(ROW_PADDING))
                .flex()
                .items_center()
                .gap(t.space_small)
                .cursor_pointer()
                .on_hover(move |over, _, cx| {
                    this.update(cx, |this, cx| {
                        if *over {
                            if this.hovered.is_none_or(|(row, _)| row != index) {
                                this.hovered = Some((index, false));
                            }
                        } else if this.hovered.is_some_and(|(row, _)| row == index) {
                            this.hovered = None;
                        }
                        cx.notify();
                    });
                })
                .on_click(move |_, _, cx| command("toggle", &instance, index, cx))
                .child(check)
                .child(label)
                .child(remove)
        });

        let focus = self.focus.clone();
        let add = div()
            .id("add")
            .flex_none()
            .w_full()
            .h(px(ADD_ROW))
            .flex()
            .items_center()
            .gap(t.space_small)
            .on_click(move |_, window, cx| window.focus(&focus, cx))
            .child(symbol("plus").size(PLUS).color(t.muted))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .child(self.field.clone()),
            );

        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(t.space_small)
            .child(header)
            .child(
                scroll_area("items")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .content(|content| content.flex().flex_col().gap(px(ROW_GAP)))
                    .children(rows),
            )
            .child(add)
    }
}

use gpui::prelude::FluentBuilder as _;

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Todo>(MODULE, "Todo");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The tour step's payload and properties in `modules/notes/src/tour.rs`,
    /// the properties merged in as the host passes them.
    #[test]
    fn the_payload_parses() {
        let parsed: Payload = payload(&json!({
            "pages": {
                "tour": {
                    "items": [
                        { "text": "Take the tour", "done": true },
                        { "text": "Pick an accent color", "done": false },
                        { "text": "Bind the launcher to a key", "done": false }
                    ]
                }
            },
            "settings": { "title": "To-do" },
            "instance": "tour"
        }));
        assert_eq!(parsed.instance, "tour");
        assert_eq!(parsed.settings.title.as_deref(), Some("To-do"));
        let items = parsed.page(None).items;
        assert_eq!(items.len(), 3);
        assert!(items[0].done);
        let all = shown(&items, false);
        assert_eq!(all.len(), 3);
        // Hidden done items keep the others' places in the whole list.
        let open = shown(&items, true);
        assert_eq!(
            open.iter().map(|(index, _)| *index).collect::<Vec<_>>(),
            [1, 2]
        );
    }
}
