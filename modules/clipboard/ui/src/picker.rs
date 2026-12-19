//! `Picker.qml`: the history, a search box, the entries with the pins on
//! top, and the selected one in full on the right. Each keystroke goes to
//! the module, which answers with the matches. Arrows or Tab move the
//! selection, Enter pastes it, Shift+Enter only copies it, Ctrl+P pins or
//! unpins it, Shift+Delete removes it, Page Up and Page Down scroll the side
//! pane, Escape closes. A click on an image opens it in the preview card a
//! screenshot gets.
//!
//! The entry helpers (`Entry`, `ago`, `headline`, `heading`, `subtitle`)
//! are shared with `Page.qml`'s port.

use std::time::Instant;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, Focusable as _, InteractiveElement as _, IntoElement, KeyBinding, ObjectFit,
    ParentElement as _, Render, ScrollHandle, SharedString, StatefulInteractiveElement as _,
    Styled as _, StyledImage as _, Subscription, Window, actions, div, img, point, px,
};
use mochi_ui_kit::button::{Tone, icon_button};
use mochi_ui_kit::daemon::EventKind;
use mochi_ui_kit::edge_light::edge_light;
use mochi_ui_kit::list_row::list_row;
use mochi_ui_kit::scroll::scroll_area;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::thumbnail::thumbnail;
use mochi_ui_kit::text_field::{TextEvent, TextField};
use mochi_ui_kit::{ActiveTheme as _, DaemonExt as _, MochiView, Registry, Value, ViewInit, payload};
use serde::Deserialize;

use crate::MODULE;

/// An entry of the history, as the module sends it in `results` and in
/// its state's `entries`.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Entry {
    pub id: u64,
    /// `text` or `image`.
    pub kind: String,
    pub pinned: bool,
    /// The start of the text, for a text entry.
    pub text: String,
    pub lines: u32,
    /// Seconds since the epoch.
    pub time: f64,
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// A `file://` URL, for an image entry.
    pub image: Option<String>,
}

impl Entry {
    pub fn is_image(&self) -> bool {
        self.kind == "image"
    }

    /// The image's file, without `file://`; empty when there is none.
    pub fn file(&self) -> String {
        let image = self.image.as_deref().unwrap_or_default();
        image.strip_prefix("file://").unwrap_or(image).to_owned()
    }

    /// `ListRow`'s title: "Image", or the text's first line.
    pub fn title(&self) -> String {
        if self.is_image() {
            "Image".to_owned()
        } else {
            headline(&self.text)
        }
    }
}

/// "now", "5 min ago", "3 h ago", "2 d ago", for `time` seen at `now`, both
/// in seconds since the epoch.
pub(crate) fn ago(now: f64, time: f64) -> String {
    let seconds = (now - time).max(0.);
    if seconds < 60. {
        "now".to_owned()
    } else if seconds < 3600. {
        format!("{} min ago", (seconds / 60.).floor())
    } else if seconds < 86400. {
        format!("{} h ago", (seconds / 3600.).floor())
    } else {
        format!("{} d ago", (seconds / 86400.).floor())
    }
}

/// The first line with something on it, spaces squeezed.
pub(crate) fn headline(text: &str) -> String {
    text.split('\n')
        .find(|line| !line.trim().is_empty())
        .unwrap_or_default()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The heading above a row: "Pinned" over the first pin, "History" over
/// the first entry after them, or nothing.
pub(crate) fn heading(entries: &[Entry], index: usize) -> &'static str {
    let has_pins = entries.first().is_some_and(|entry| entry.pinned);
    let Some(entry) = entries.get(index) else {
        return "";
    };
    if !has_pins {
        ""
    } else if index == 0 {
        "Pinned"
    } else if !entry.pinned && entries[index - 1].pinned {
        "History"
    } else {
        ""
    }
}

/// The row's subtitle: the image's size or the text's lines, then how old.
pub(crate) fn subtitle(entry: &Entry, now: f64) -> String {
    let mut parts = Vec::new();
    if entry.is_image() && entry.width.unwrap_or(0) > 0 {
        parts.push(format!(
            "{} \u{d7} {}",
            entry.width.unwrap_or(0),
            entry.height.unwrap_or(0)
        ));
    }
    if !entry.is_image() && entry.lines > 1 {
        parts.push(format!("{} lines", entry.lines));
    }
    parts.push(ago(now, entry.time));
    parts.join(" \u{b7} ")
}

/// What leads a row: a square in `raised` with the clipboard symbol for a
/// text, the picture for an image, the square until it loads.
pub(crate) fn leading(entry: &Entry, cx: &App) -> AnyElement {
    let t = cx.theme();
    let (raised, radius) = (t.raised, t.radius_control);
    let square = move || div().size_full().rounded(radius).bg(raised).into_any_element();
    let base = div().size_full();
    if entry.is_image() {
        base.child(
            // design: Picker.qml's and Page.qml's 40 pixel leading square
            img(thumbnail(entry.file(), 40., 40.))
                .size_full()
                .object_fit(ObjectFit::Cover)
                .with_loading(square)
                .with_fallback(square),
        )
        .into_any_element()
    } else {
        base.rounded(radius)
            .bg(raised)
            .flex()
            .items_center()
            .justify_center()
            // design: Picker.qml's and Page.qml's 20 pixel symbol
            .child(symbol("clipboard").size(20.).color(t.muted))
            .into_any_element()
    }
}

actions!(
    clipboard_picker,
    [Next, Previous, CopyOnly, TogglePin, Remove, PaneDown, PaneUp]
);

const CONTEXT: &str = "ClipboardPicker";

/// The keys the text field doesn't use, bound once per app.
struct Bound;
impl gpui::Global for Bound {}

fn bind_keys(cx: &mut App) {
    if cx.has_global::<Bound>() {
        return;
    }
    cx.set_global(Bound);
    let context = Some(CONTEXT);
    cx.bind_keys([
        KeyBinding::new("tab", Next, context),
        KeyBinding::new("shift-tab", Previous, context),
        KeyBinding::new("shift-enter", CopyOnly, context),
        KeyBinding::new("ctrl-p", TogglePin, context),
        KeyBinding::new("shift-delete", Remove, context),
        KeyBinding::new("pagedown", PaneDown, context),
        KeyBinding::new("pageup", PaneUp, context),
    ]);
}

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Detail {
    id: u64,
    text: String,
}

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    query: String,
    paused: bool,
    now: Option<f64>,
    results: Vec<Entry>,
    detail: Option<Detail>,
}

// design: Picker.qml's rows, row and heading heights and width
const ROWS: usize = 7;
const ROW_HEIGHT: f32 = 56.;
const HEADING_HEIGHT: f32 = 26.;
const WIDTH: f32 = 880.;
const LIST_WIDTH: f32 = 440.;
/// The most the side pane can be across: what the list leaves.
const PANE_WIDTH: f32 = WIDTH - LIST_WIDTH;

pub(crate) struct Picker {
    payload: Payload,
    /// Only the answers for what is typed now; older ones are ignored.
    results: Vec<Entry>,
    current: usize,
    /// The entry the selection was last on, to ask for its text once.
    shown_id: Option<u64>,
    input: Entity<TextField>,
    list: ScrollHandle,
    pane: ScrollHandle,
    /// When the panel's edge last flashed: copied or pinned without closing.
    flashed_at: Option<Instant>,
    _input: Subscription,
}

impl Picker {
    fn current(&self) -> Option<&Entry> {
        self.results.get(self.current)
    }

    /// The whole text of the selected entry, once the module sent it.
    fn detail(&self) -> String {
        match (self.current(), &self.payload.detail) {
            (Some(current), Some(detail)) if detail.id == current.id => detail.text.clone(),
            (Some(current), _) => current.text.clone(),
            (None, _) => String::new(),
        }
    }

    /// `onCurrentIdChanged`: back to the top of the side pane, and the
    /// text in full asked for when it isn't here yet.
    fn current_moved(&mut self, cx: &mut Context<Self>) {
        let id = self.current().map(|entry| entry.id);
        if id == self.shown_id {
            return;
        }
        self.shown_id = id;
        self.pane.set_offset(point(px(0.), px(0.)));
        let Some(current) = self.current() else {
            return;
        };
        let known = self
            .payload
            .detail
            .as_ref()
            .is_some_and(|detail| detail.id == current.id);
        if current.kind == "text" && !known {
            let id = current.id.to_string();
            cx.daemon().command(MODULE, "preview", [id]);
        }
    }

    /// `onPayloadChanged`: takes the results if they answer what is typed
    /// now, keeping the selection on the same entry.
    fn take_results(&mut self, cx: &mut Context<Self>) {
        if self.payload.query != self.input.read(cx).text() {
            return;
        }
        let selected = self.current().map(|entry| entry.id);
        self.results = self.payload.results.clone();
        self.current = keep_selection(&self.results, selected, self.current);
        self.current_moved(cx);
    }

    fn send(&mut self, action: &str, index: usize, cx: &mut Context<Self>) {
        let Some(entry) = self.results.get(index) else {
            return;
        };
        cx.daemon().command(MODULE, action, [entry.id.to_string()]);
        // Copied or pinned without closing: the panel's edge says it's done.
        if action == "copy" || action == "pin" {
            self.flashed_at = Some(Instant::now());
            cx.notify();
        }
    }

    fn toggle_pin(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(entry) = self.results.get(index) {
            let action = if entry.pinned { "unpin" } else { "pin" };
            self.send(action, index, cx);
        }
    }

    fn move_by(&mut self, by: isize, cx: &mut Context<Self>) {
        let count = self.results.len() as isize;
        if count == 0 {
            return;
        }
        self.current = (self.current as isize + by).rem_euclid(count) as usize;
        self.list.scroll_to_item(self.current);
        self.current_moved(cx);
        cx.notify();
    }

    fn scroll_pane(&mut self, by: f32, cx: &mut Context<Self>) {
        let most = f32::from(self.pane.max_offset().y).max(0.);
        let now = -f32::from(self.pane.offset().y);
        let to = (now + by).clamp(0., most);
        self.pane.set_offset(point(self.pane.offset().x, px(-to)));
        cx.notify();
    }

    fn page(&self) -> f32 {
        f32::from(self.pane.bounds().size.height) - 40.
    }

    fn typed(&mut self, _: Entity<TextField>, event: &TextEvent, cx: &mut Context<Self>) {
        match event {
            TextEvent::Changed => {
                let text = self.input.read(cx).text().to_owned();
                let args: Vec<String> = if text.is_empty() { vec![] } else { vec![text] };
                cx.daemon().command(MODULE, "search", args);
                cx.notify();
            }
            TextEvent::Up => self.move_by(-1, cx),
            TextEvent::Down => self.move_by(1, cx),
            TextEvent::Submit => self.send("pick", self.current, cx),
            TextEvent::Escape => cx.daemon().event(EventKind::Dismiss),
        }
    }
}

/// Where the selection goes in a new list: on the entry it was on, or as
/// near its old place as the list allows.
fn keep_selection(results: &[Entry], selected: Option<u64>, current: usize) -> usize {
    if let Some(index) = results
        .iter()
        .position(|entry| Some(entry.id) == selected)
    {
        return index;
    }
    current.min(results.len().saturating_sub(1))
}

impl MochiView for Picker {
    fn new(value: &Value, _init: ViewInit, window: &mut Window, cx: &mut Context<Self>) -> Self {
        bind_keys(cx);
        let payload: Payload = payload(value);
        let size = f32::from(cx.theme().text_title);
        let input = cx.new(|cx| {
            let mut field = TextField::new(cx);
            field.set_text_size(size, cx);
            field.set_placeholder("Search the clipboard\u{2026}", cx);
            field
        });
        let subscription = cx.subscribe(&input, Self::typed);
        let focus = input.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        let mut picker = Self {
            results: payload.results.clone(),
            payload,
            current: 0,
            shown_id: None,
            input,
            list: ScrollHandle::new(),
            pane: ScrollHandle::new(),
            flashed_at: None,
            _input: subscription,
        };
        picker.current_moved(cx);
        picker
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.payload = payload(value);
        self.take_results(cx);
        cx.notify();
    }
}

impl Render for Picker {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let now = self.payload.now;
        let typed = !self.input.read(cx).text().is_empty();
        let has_pins = self.results.first().is_some_and(|entry| entry.pinned);
        let indent = t.padding + px(4.); // design: Picker.qml indents rows 4 past the padding

        let search = div()
            .flex_none()
            .w_full()
            // design: Picker.qml's 48 pixel search row
            .h(px(48.))
            .flex()
            .items_center()
            .pl(indent)
            .pr(indent)
            .child(
                // design: Picker.qml's 18 pixel magnifier
                symbol("search").size(18.).color(t.muted),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .ml(t.space_medium)
                    .mr(t.padding)
                    .child(self.input.clone()),
            )
            .when(self.payload.paused, |row| {
                row.child(
                    t.text("Paused")
                        .flex_none()
                        .text_size(t.text_caption)
                        .text_color(t.muted),
                )
            });

        let divider = div().flex_none().w_full().h(px(1.)).bg(t.raised);

        let mut column = div()
            .flex()
            .flex_col()
            .w_full()
            .py(t.space_small)
            .child(search)
            .child(divider);

        if self.results.is_empty() {
            column = column.child(
                t.text(if typed { "No matches" } else { "Nothing copied yet" })
                    .flex_none()
                    .h(px(ROW_HEIGHT))
                    .pl(indent)
                    .flex()
                    .items_center()
                    .text_color(t.muted),
            );
        } else {
            let shown = self.results.len().min(ROWS) as f32;
            let height = shown * ROW_HEIGHT + if has_pins { 2. * HEADING_HEIGHT } else { 0. } + 8.;
            let rows = self.results.iter().enumerate().map(|(index, entry)| {
                let heading = heading(&self.results, index);
                let selected = index == self.current;
                let image = entry.is_image();
                let pinned = entry.pinned;
                let row = list_row(("row", entry.id))
                    .w_full()
                    .h(px(ROW_HEIGHT))
                    .flat(true)
                    .marker(true)
                    .selected(selected)
                    // design: Picker.qml's 40 pixel leading square
                    .leading_size(40.)
                    .leading(leading(entry, cx))
                    .title(entry.title())
                    .subtitle(subtitle(entry, now.unwrap_or(entry.time)))
                    // An image opens in the preview card; Enter still pastes it.
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.send(if image { "show" } else { "pick" }, index, cx);
                    }))
                    .when(selected || pinned, |row| {
                        row.trailing(
                            icon_button(("pin", entry.id), "pin")
                                .size(14.)
                                .tone(if pinned { Tone::Accent } else { Tone::Ghost })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.toggle_pin(index, cx);
                                })),
                        )
                    })
                    .when(selected, |row| {
                        row.trailing(
                            icon_button(("trash", entry.id), "trash")
                                .size(14.)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.send("delete", index, cx);
                                })),
                        )
                    });
                div()
                    .id(("item", entry.id))
                    .flex_none()
                    .w_full()
                    .flex()
                    .flex_col()
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        if *hovered && this.current != index {
                            this.current = index;
                            this.current_moved(cx);
                            cx.notify();
                        }
                    }))
                    .when(!heading.is_empty(), |item| {
                        item.child(
                            t.text(heading)
                                .h(px(HEADING_HEIGHT))
                                // design: Picker.qml's heading, 14 pixels in like the rows' content
                                .pl(px(14.))
                                .flex()
                                .items_center()
                                .text_size(t.text_caption)
                                .text_color(t.muted)
                                .font_weight(t.weight_title),
                        )
                    })
                    .child(row)
            });
            let space_small = t.space_small;
            let list = scroll_area("list")
                .track(&self.list)
                .flex_none()
                .w(px(LIST_WIDTH))
                .h_full()
                // QML's ListView keeps its delegates at x 0, so the rows end 16
                // pixels short of the pane instead of being inset on both sides.
                .content(move |content| content.pt(space_small).pr(space_small * 2.))
                .children(rows);

            let current = self.current().cloned();
            let pane_content: AnyElement = match current {
                Some(entry) if entry.is_image() => {
                    img(thumbnail(entry.file(), PANE_WIDTH, height).contain())
                        .size_full()
                        .object_fit(ObjectFit::Contain)
                        .into_any_element()
                }
                Some(_) => scroll_area("pane")
                    .track(&self.pane)
                    .size_full()
                    .fade_color(t.surface)
                    .fade_size(f32::from(t.space_medium))
                    .child(
                        div().flex_none().w_full().child(
                            t.text(SharedString::from(self.detail()))
                                .whitespace_normal()
                                .w_full(),
                        ),
                    )
                    .into_any_element(),
                None => div().into_any_element(),
            };
            let pane = div()
                .flex_1()
                .min_w_0()
                .mr(t.space_small)
                .mt(t.space_small)
                .rounded(t.radius_field)
                .bg(t.surface)
                .p(t.space_medium)
                .overflow_hidden()
                .child(pane_content);

            column = column
                .child(
                    div()
                        .flex_none()
                        .w_full()
                        .h(px(height))
                        .flex()
                        .child(list)
                        .child(pane),
                )
                .child(
                    t.text("Enter pastes \u{b7} Shift+Enter copies \u{b7} Ctrl+P pins \u{b7} Shift+Delete removes")
                        .flex_none()
                        // design: Picker.qml's 6 pixel gap above the hint
                        .pt(px(6.))
                        .pl(indent)
                        .text_size(t.text_caption)
                        .text_color(t.muted),
                );
        }

        div()
            .relative()
            .w(px(WIDTH))
            .key_context(CONTEXT)
            .on_action(cx.listener(|this, _: &Next, _, cx| this.move_by(1, cx)))
            .on_action(cx.listener(|this, _: &Previous, _, cx| this.move_by(-1, cx)))
            .on_action(cx.listener(|this, _: &CopyOnly, _, cx| this.send("copy", this.current, cx)))
            .on_action(cx.listener(|this, _: &TogglePin, _, cx| this.toggle_pin(this.current, cx)))
            .on_action(cx.listener(|this, _: &Remove, _, cx| this.send("delete", this.current, cx)))
            .on_action(cx.listener(|this, _: &PaneDown, _, cx| {
                let by = this.page();
                this.scroll_pane(by, cx);
            }))
            .on_action(cx.listener(|this, _: &PaneUp, _, cx| {
                let by = this.page();
                this.scroll_pane(-by, cx);
            }))
            .child(
                edge_light("light")
                    .radius(f32::from(t.radius_surface))
                    .flashed_at(self.flashed_at),
            )
            .child(column)
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Picker>(MODULE, "Picker");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn entry(id: u64, pinned: bool) -> Entry {
        Entry {
            id,
            kind: "text".into(),
            pinned,
            ..Entry::default()
        }
    }

    /// The tour step's payload in `modules/clipboard/src/tour.rs`.
    #[test]
    fn the_tour_payload_parses() {
        let parsed: Payload = payload(&json!({
            "query": "",
            "paused": false,
            "now": 1760000060,
            "results": [
                {"id": 3, "kind": "text", "pinned": true, "text": "ssh deploy@mochi.example",
                 "lines": 1, "size": "24 B", "time": 1760000000, "width": null, "height": null, "image": null},
                {"id": 2, "kind": "text", "pinned": false, "text": "https://github.com/DavidutzDev/mochi",
                 "lines": 1, "size": "36 B", "time": 1760000000, "width": null, "height": null, "image": null},
                {"id": 1, "kind": "image", "pinned": false, "text": "",
                 "lines": 0, "size": "3 KB", "time": 1760000000, "width": 640, "height": 480,
                 "image": "file:///tmp/1.png"}
            ],
            "detail": {"id": 3, "text": "ssh deploy@mochi.example"}
        }));
        assert_eq!(parsed.now, Some(1_760_000_060.));
        assert_eq!(parsed.results.len(), 3);
        assert!(parsed.results[0].pinned);
        assert_eq!(parsed.results[1].text, "https://github.com/DavidutzDev/mochi");
        assert_eq!(parsed.results[2].file(), "/tmp/1.png");
        assert_eq!(
            parsed.detail,
            Some(Detail {
                id: 3,
                text: "ssh deploy@mochi.example".into()
            })
        );
        assert_eq!(subtitle(&parsed.results[2], 1_760_000_060.), "640 \u{d7} 480 \u{b7} 1 min ago");
    }

    #[test]
    fn a_null_detail_parses() {
        let parsed: Payload = payload(&json!({"query": "x", "results": [], "detail": null}));
        assert_eq!(parsed.query, "x");
        assert_eq!(parsed.detail, None);
    }

    #[test]
    fn ages_read_as_in_qml() {
        assert_eq!(ago(100., 100.), "now");
        assert_eq!(ago(100., 200.), "now");
        assert_eq!(ago(359., 0.), "5 min ago");
        assert_eq!(ago(3. * 3600. + 5., 0.), "3 h ago");
        assert_eq!(ago(2. * 86400. + 5., 0.), "2 d ago");
    }

    #[test]
    fn headlines_squeeze_spaces() {
        assert_eq!(headline("\n  \n  hello   big\tworld \nnext"), "hello big world");
        assert_eq!(headline(""), "");
    }

    #[test]
    fn headings_mark_pins_and_history() {
        let entries = [entry(3, true), entry(4, true), entry(2, false), entry(1, false)];
        assert_eq!(heading(&entries, 0), "Pinned");
        assert_eq!(heading(&entries, 1), "");
        assert_eq!(heading(&entries, 2), "History");
        assert_eq!(heading(&entries, 3), "");
        let plain = [entry(2, false), entry(1, false)];
        assert_eq!(heading(&plain, 0), "");
    }

    #[test]
    fn subtitles_count_lines() {
        let mut text = entry(1, false);
        text.lines = 3;
        text.time = 0.;
        assert_eq!(subtitle(&text, 120.), "3 lines \u{b7} 2 min ago");
    }

    #[test]
    fn the_selection_stays_on_its_entry() {
        let results = [entry(5, false), entry(3, false), entry(1, false)];
        assert_eq!(keep_selection(&results, Some(3), 0), 1);
        assert_eq!(keep_selection(&results, Some(9), 7), 2);
        assert_eq!(keep_selection(&[], Some(9), 2), 0);
    }
}
