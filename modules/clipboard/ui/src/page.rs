//! `Page.qml`: the control center page. The pins, then the history, newest
//! first, with a search box, pause and clear above them. Clicking a row
//! pastes it into the window you were in, the pin button pins or unpins it,
//! the copy button only copies it, the trash removes it. Clearing leaves
//! the pins. Shift+click or Ctrl+click selects several images. Its payload
//! is the module's published state.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    Render, StatefulInteractiveElement as _, Styled as _, Subscription, Window, div, px,
};
use mochi_ui_kit::button::{Tone, button, icon_button};
use mochi_ui_kit::list_row::list_row;
use mochi_ui_kit::scroll::scroll_area;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::text_field::{TextEvent, TextField};
use mochi_ui_kit::ticker::now_ms;
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, Value, ViewInit, payload,
};
use serde::Deserialize;

use crate::MODULE;
use crate::picker::{Entry, heading, leading, subtitle};

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    entries: Vec<Entry>,
    count: u32,
    paused: bool,
}

// design: Page.qml's rows, headings and toolbar
const ROW_HEIGHT: f32 = 60.;
const ROW_GAP: f32 = 8.;
const HEADING_HEIGHT: f32 = 24.;
const TOOLBAR_HEIGHT: f32 = 32.;
const MOST_ROWS: usize = 5;

/// The entries whose text, or "image" for a picture, holds `query`, case
/// ignored.
fn filter(entries: &[Entry], query: &str) -> Vec<Entry> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return entries.to_vec();
    }
    entries
        .iter()
        .filter(|entry| {
            let text = if entry.is_image() { "image" } else { &entry.text };
            text.to_lowercase().contains(&query)
        })
        .cloned()
        .collect()
}

/// What the empty search box says: "Paused", or how many entries.
fn placeholder(payload: &Payload) -> String {
    match payload.count {
        _ if payload.paused => "Paused".to_owned(),
        1 => "1 entry".to_owned(),
        count => format!("{count} entries"),
    }
}

/// The list's height: up to five rows, with the two headings when pins
/// lead.
fn list_height(rows: usize, has_pins: bool) -> f32 {
    rows as f32 * ROW_HEIGHT
        + rows.saturating_sub(1) as f32 * ROW_GAP
        + if has_pins { 2. * HEADING_HEIGHT } else { 0. }
}

pub(crate) struct Page {
    payload: Payload,
    search: Entity<TextField>,
    /// The selected images, by entry id; an entry gone leaves it.
    chosen: Vec<u64>,
    /// The row under the pointer, buttons included.
    hovered: Option<u64>,
    _search: Subscription,
}

impl Page {
    fn choose(&mut self, id: u64) {
        if let Some(at) = self.chosen.iter().position(|chosen| *chosen == id) {
            self.chosen.remove(at);
        } else {
            self.chosen.push(id);
        }
    }

    fn update_placeholder(&self, cx: &mut Context<Self>) {
        let text = placeholder(&self.payload);
        self.search
            .update(cx, |field, cx| field.set_placeholder(text, cx));
    }
}

impl MochiView for Page {
    fn new(value: &Value, _init: ViewInit, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(TextField::new);
        let subscription = cx.subscribe(&search, |_, _, event: &TextEvent, cx| {
            if *event == TextEvent::Changed {
                cx.notify();
            }
        });
        let page = Self {
            payload: payload(value),
            search,
            chosen: Vec::new(),
            hovered: None,
            _search: subscription,
        };
        page.update_placeholder(cx);
        page
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.payload = payload(value);
        let entries = &self.payload.entries;
        self.chosen
            .retain(|id| entries.iter().any(|entry| entry.id == *id));
        self.update_placeholder(cx);
        cx.notify();
    }
}

impl Render for Page {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let query = self.search.read(cx).text().to_owned();
        let shown = filter(&self.payload.entries, &query);
        let has_pins = shown.first().is_some_and(|entry| entry.pinned);
        let rows = shown.len().min(MOST_ROWS);
        let now = now_ms() / 1000.;

        let field = div()
            .flex_1()
            .min_w_0()
            .h(px(TOOLBAR_HEIGHT))
            .rounded_full()
            .bg(t.surface)
            .flex()
            .items_center()
            // design: Page.qml's magnifier, 12 pixels in
            .pl(px(12.))
            .pr(t.space_medium)
            .gap(t.space_small)
            // design: Page.qml's 14 pixel magnifier
            .child(symbol("search").size(14.).color(t.muted))
            .child(div().flex_1().min_w_0().child(self.search.clone()));
        let paused = self.payload.paused;
        let toolbar = div()
            .flex_none()
            .w_full()
            .h(px(TOOLBAR_HEIGHT))
            .flex()
            .items_center()
            .gap(t.space_medium)
            .child(field)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(t.space_small)
                    .child(
                        button("pause")
                            .text(if paused { "Resume" } else { "Pause" })
                            .on_click(|_, _, cx| cx.daemon().command(MODULE, "pause", ["toggle"])),
                    )
                    .when(self.payload.count > 0, |buttons| {
                        buttons.child(button("clear").text("Clear all").on_click(|_, _, cx| {
                            cx.daemon().command::<&str>(MODULE, "clear", [])
                        }))
                    }),
            );

        let body = if shown.is_empty() {
            // Centered on the empty list's top edge, as in QML.
            div()
                .flex_none()
                .w_full()
                .h(px(ROW_HEIGHT))
                .child(
                    div().w_full().h_0().flex().items_center().justify_center().child(
                        t.text(if query.is_empty() {
                            "Nothing copied yet"
                        } else {
                            "No matches"
                        })
                        .text_color(t.muted),
                    ),
                )
                .into_any_element()
        } else {
            let items = shown.iter().enumerate().map(|(index, entry)| {
                let id = entry.id;
                let entry_id = id.to_string();
                let image = entry.is_image();
                let pinned = entry.pinned;
                let heading = heading(&shown, index);
                let hover = self.hovered == Some(id);
                let pin = {
                    let entry_id = entry_id.clone();
                    let visible = pinned || hover;
                    let pin = icon_button(("pin", id), "pin")
                        .size(14.)
                        .tone(if pinned { Tone::Accent } else { Tone::Neutral });
                    // Always on a pin; on hover elsewhere.
                    div().opacity(if visible { 1. } else { 0. }).child(if visible {
                        pin.on_click(move |_, _, cx| {
                            let action = if pinned { "unpin" } else { "pin" };
                            cx.daemon().command(MODULE, action, [entry_id.clone()]);
                        })
                    } else {
                        pin
                    })
                };
                let copy_id = entry_id.clone();
                let delete_id = entry_id.clone();
                let row = list_row(("row", id))
                    .w_full()
                    .h(px(ROW_HEIGHT))
                    // design: Page.qml's 40 pixel leading square
                    .leading_size(40.)
                    .leading(leading(entry, cx))
                    .title(entry.title())
                    .subtitle(subtitle(entry, now))
                    .selectable(image)
                    .selected(self.chosen.contains(&id))
                    // An image opens in the preview card, with copy, edit and delete.
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.chosen.clear();
                        let action = if image { "show" } else { "pick" };
                        cx.daemon().command(MODULE, action, [entry_id.clone()]);
                        cx.notify();
                    }))
                    .on_selection_toggle(cx.listener(move |this, _, _, cx| {
                        this.choose(id);
                        cx.notify();
                    }))
                    .trailing(pin)
                    .trailing(
                        icon_button(("copy", id), "copy")
                            .size(14.)
                            .tone(Tone::Neutral)
                            .on_click(move |_, _, cx| {
                                cx.daemon().command(MODULE, "copy", [copy_id.clone()]);
                            }),
                    )
                    .trailing(
                        icon_button(("trash", id), "trash")
                            .size(14.)
                            .tone(Tone::Neutral)
                            .on_click(move |_, _, cx| {
                                cx.daemon().command(MODULE, "delete", [delete_id.clone()]);
                            }),
                    );
                div()
                    .id(("item", id))
                    .flex_none()
                    .w_full()
                    .flex()
                    .flex_col()
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        if *hovered {
                            this.hovered = Some(id);
                        } else if this.hovered == Some(id) {
                            this.hovered = None;
                        }
                        cx.notify();
                    }))
                    .when(!heading.is_empty(), |item| {
                        item.child(
                            t.text(heading)
                                .h(px(HEADING_HEIGHT))
                                // design: Page.qml's heading, 4 pixels in
                                .pl(px(4.))
                                .flex()
                                .items_center()
                                .text_size(t.text_caption)
                                .text_color(t.muted)
                                .font_weight(t.weight_title),
                        )
                    })
                    .child(row)
            });
            let gap = t.space_small;
            scroll_area("list")
                .flex_none()
                .w_full()
                .h(px(list_height(rows, has_pins)))
                .content(move |content| content.gap(gap))
                .children(items)
                .into_any_element()
        };

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(t.space_medium)
            .child(toolbar)
            .child(body)
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Page>(MODULE, "Page");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn state() -> Payload {
        payload(&json!({
            "entries": [
                {"id": 3, "kind": "text", "pinned": true, "text": "ssh deploy@mochi.example",
                 "lines": 1, "size": "24 B", "time": 1760000000, "width": null, "height": null, "image": null},
                {"id": 2, "kind": "image", "pinned": false, "text": "",
                 "lines": 0, "size": "3 KB", "time": 1760000000, "width": 64, "height": 48,
                 "image": "file:///tmp/2.png"},
                {"id": 1, "kind": "text", "pinned": false, "text": "Meeting moved to 3 pm",
                 "lines": 1, "size": "21 B", "time": 1760000000, "width": null, "height": null, "image": null}
            ],
            "count": 2,
            "pins": 1,
            "paused": false,
            "storage": "memory",
            "warning": null
        }))
    }

    /// The state `publish` in `modules/clipboard/src/lib.rs` sends.
    #[test]
    fn the_state_parses() {
        let parsed = state();
        assert_eq!(parsed.entries.len(), 3);
        assert_eq!(parsed.count, 2);
        assert_eq!(placeholder(&parsed), "2 entries");
    }

    #[test]
    fn the_search_filters_here() {
        let parsed = state();
        let ids = |query| -> Vec<u64> {
            filter(&parsed.entries, query)
                .iter()
                .map(|entry| entry.id)
                .collect()
        };
        assert_eq!(ids(""), vec![3, 2, 1]);
        assert_eq!(ids("  MEETING "), vec![1]);
        assert_eq!(ids("image"), vec![2]);
        assert_eq!(ids("nothing"), Vec::<u64>::new());
    }

    #[test]
    fn the_list_fits_five_rows() {
        assert_eq!(list_height(0, false), 0.);
        assert_eq!(list_height(1, false), 60.);
        assert_eq!(list_height(5, true), 5. * 60. + 4. * 8. + 48.);
    }
}
