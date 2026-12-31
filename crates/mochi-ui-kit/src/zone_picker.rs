//! ZonePicker (`ZonePicker.qml`).
//!
//! Picks time zones from the system's list: a search field, then the zones
//! that match, each as "Tokyo, Asia" with "UTC+9 · Japan" under it, chosen
//! ones checked. Before anything is typed it lists the chosen zones, then
//! `suggested`, then every zone west to east. Up and Down move the mark,
//! Enter picks the marked zone, Escape says [`ZonePickerEvent::Closed`]. A
//! click or Enter says [`ZonePickerEvent::Picked`] with the zone's name, and
//! the owner adds or takes it off.
//!
//! With `search_field` off, the owner's own field sets the query with
//! [`ZonePicker::set_query`] and passes the keys on with
//! [`ZonePicker::move_mark`] and [`ZonePicker::accept`]; only matches show.

use gpui::{
    AnyElement, App, AppContext, Context, Entity, EventEmitter, FocusHandle, Focusable, Hsla,
    InteractiveElement, IntoElement, ListAlignment, ListOffset, ListState, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, Subscription, Window, div, list,
    prelude::FluentBuilder, px,
};

use crate::contrast::readable;
use crate::small::look::{self, Look, Turn, symbol};
use crate::small::section_label;
use crate::text_field::{TextEvent, TextField};
use crate::zones::{self, Titles, Zone, ZoneRow};

/// What a zone picker tells its owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ZonePickerEvent {
    /// A zone was clicked or Enter picked the marked one: its name.
    Picked(String),
    /// Escape in the search field.
    Closed,
}

pub struct ZonePicker {
    zones: Option<Vec<Zone>>,
    chosen: Vec<String>,
    suggested: Vec<String>,
    titles: Titles,
    most: usize,
    custom: bool,
    search_field: bool,
    query: String,
    placeholder: SharedString,
    limit: usize,
    field_color: Option<Hsla>,
    field: Entity<TextField>,
    rows: Vec<ZoneRow>,
    /// The marked row, by index in `rows`; a heading is never marked.
    current: Option<usize>,
    /// The search `rows` were last made for.
    listed: String,
    list: ListState,
    _field_events: Subscription,
}

impl EventEmitter<ZonePickerEvent> for ZonePicker {}

impl Focusable for ZonePicker {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.field.read(cx).focus_handle(cx)
    }
}

impl std::fmt::Debug for ZonePicker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ZonePicker")
            .field("query", &self.query)
            .field("rows", &self.rows.len())
            .field("current", &self.current)
            .finish_non_exhaustive()
    }
}

impl ZonePicker {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let placeholder = SharedString::from("Search a city, a country or UTC+9");
        let field = cx.new(|cx| {
            let mut field = TextField::new(cx);
            field.set_placeholder(placeholder.clone(), cx);
            field
        });
        let events = cx.subscribe_in(&field, window, |this, field, event, _, cx| match event {
            TextEvent::Changed => {
                let text = field.read(cx).text().to_owned();
                this.set_query(text, cx);
            }
            TextEvent::Up => this.move_mark(-1, cx),
            TextEvent::Down => this.move_mark(1, cx),
            TextEvent::Submit => {
                this.accept(cx);
            }
            TextEvent::Escape => cx.emit(ZonePickerEvent::Closed),
        });
        Self {
            zones: None,
            chosen: Vec::new(),
            suggested: Vec::new(),
            titles: Titles::default(),
            most: 0,
            custom: false,
            search_field: true,
            query: String::new(),
            placeholder,
            limit: 0,
            field_color: None,
            field,
            rows: Vec::new(),
            current: None,
            listed: String::new(),
            list: ListState::new(0, ListAlignment::Top, px(200.)),
            _field_events: events,
        }
    }

    /// The zones, `None` while they're read.
    pub fn set_zones(&mut self, zones: Option<Vec<Zone>>, cx: &mut Context<Self>) {
        self.zones = zones;
        self.refresh(cx);
    }

    /// The zones picked now, by name, like `["Asia/Tokyo"]`.
    pub fn set_chosen(&mut self, chosen: Vec<String>, cx: &mut Context<Self>) {
        self.chosen = chosen;
        self.refresh(cx);
    }

    /// Shown after the chosen ones before anything is typed.
    pub fn set_suggested(&mut self, suggested: Vec<String>, cx: &mut Context<Self>) {
        self.suggested = suggested;
        self.refresh(cx);
    }

    pub fn set_titles(&mut self, titles: Titles, cx: &mut Context<Self>) {
        self.titles = titles;
        self.refresh(cx);
    }

    /// The most zones `chosen` may hold, 0 for no limit. Once it's full the
    /// others dim and can't be picked.
    pub fn set_most(&mut self, most: usize, cx: &mut Context<Self>) {
        self.most = most;
        cx.notify();
    }

    /// Offers what's typed as itself when no zone has that name.
    pub fn set_custom(&mut self, custom: bool, cx: &mut Context<Self>) {
        self.custom = custom;
        self.refresh(cx);
    }

    /// With it off, the owner's field drives the picker.
    pub fn set_search_field(&mut self, on: bool, cx: &mut Context<Self>) {
        self.search_field = on;
        self.refresh(cx);
    }

    pub fn set_placeholder(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.placeholder = text.into();
        let placeholder = self.placeholder.clone();
        self.field
            .update(cx, |field, cx| field.set_placeholder(placeholder, cx));
    }

    /// The most rows without a search field; 0 for all.
    pub fn set_limit(&mut self, limit: usize, cx: &mut Context<Self>) {
        self.limit = limit;
        self.refresh(cx);
    }

    /// The search box's fill, `raised` by default.
    pub fn set_field_color(&mut self, color: Hsla, cx: &mut Context<Self>) {
        self.field_color = Some(color);
        cx.notify();
    }

    /// The search, from the picker's field or the owner's.
    pub fn set_query(&mut self, query: impl Into<String>, cx: &mut Context<Self>) {
        self.query = query.into();
        self.refresh(cx);
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn rows(&self) -> &[ZoneRow] {
        &self.rows
    }

    /// The marked row's index in [`ZonePicker::rows`].
    pub fn current(&self) -> Option<usize> {
        self.current
    }

    /// Puts `text` in the search field, like a search asked for from
    /// outside.
    pub fn type_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.field.update(cx, |field, cx| field.set_text(text, cx));
        self.set_query(text, cx);
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.type_text("", cx);
    }

    pub fn focus_search(&self, window: &mut Window, cx: &mut App) {
        let focus = self.field.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
    }

    /// Whether the zones are still being read.
    pub fn loading(&self) -> bool {
        self.zones.is_none()
    }

    fn full(&self) -> bool {
        self.most > 0 && self.chosen.len() >= self.most
    }

    /// Whether `row` can be picked: a zone, and room for it or already
    /// chosen.
    fn open(&self, row: Option<&ZoneRow>) -> bool {
        match row.and_then(ZoneRow::value) {
            Some(value) => !self.full() || self.chosen.iter().any(|c| c == value),
            None => false,
        }
    }

    fn picked(&self, row: &ZoneRow) -> bool {
        row.value()
            .is_some_and(|value| self.chosen.iter().any(|c| c == value))
    }

    /// Makes `rows` again and places the mark, as `onRowsChanged` did.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.rows = visible_rows(
            self.zones.as_deref(),
            &self.query,
            &self.chosen,
            &self.suggested,
            &self.titles,
            self.custom,
            self.search_field,
            self.limit,
        );
        let scroll_top = self.query != self.listed;
        self.current = place_mark(&self.rows, self.current, &self.query, &self.listed);
        self.listed = self.query.clone();
        self.list.reset(self.rows.len());
        if scroll_top {
            self.list.scroll_to(ListOffset::default());
        }
        cx.notify();
    }

    /// Moves the mark `step` zones on, skipping headings.
    pub fn move_mark(&mut self, step: isize, cx: &mut Context<Self>) {
        let to = match self.current {
            None => next(&self.rows, 0, 1),
            Some(at) => next(&self.rows, at as isize + step, step),
        };
        if let Some(to) = to {
            self.current = Some(to);
            self.list.scroll_to_reveal_item(to);
            cx.notify();
        }
    }

    /// Picks the marked zone; false when there's none to pick.
    pub fn accept(&mut self, cx: &mut Context<Self>) -> bool {
        let row = self.current.and_then(|at| self.rows.get(at));
        if !self.open(row) {
            return false;
        }
        if let Some(value) = row.and_then(ZoneRow::value) {
            cx.emit(ZonePickerEvent::Picked(value.to_owned()));
        }
        true
    }

    fn render_row(&mut self, index: usize, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = Look::get(cx);
        let Some(row) = self.rows.get(index).cloned() else {
            return div().into_any_element();
        };
        let (value, label, detail) = match &row {
            ZoneRow::Heading(label) => {
                return div()
                    .h(px(t.control_height))
                    .flex()
                    .items_end()
                    .pl(px(t.space_small))
                    .pb(px(t.space_tiny))
                    .child(section_label(label.clone(), cx))
                    .into_any_element();
            }
            ZoneRow::Zone {
                value,
                label,
                detail,
            } => (value.clone(), label.clone(), detail.clone()),
        };
        let open = self.open(Some(&row));
        let picked = self.picked(&row);
        let marked = self.current == Some(index);
        div()
            .id(("zone", index))
            .w_full()
            .h(px(t.row_height))
            .flex()
            .items_center()
            .pl(px(t.space_medium))
            .pr(px(t.space_medium))
            .gap(px(t.space_small))
            .rounded(px(t.radius_control))
            .when(marked && open, |d| d.bg(t.highlight))
            .when(open, |d| d.hover(|s| s.bg(t.highlight)).cursor_pointer())
            .when(!open, |d| d.opacity(0.4))
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.open(this.rows.get(index)) {
                    return;
                }
                this.current = Some(index);
                cx.emit(ZonePickerEvent::Picked(value.clone()));
                cx.notify();
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .font_family(t.font_family.clone())
                    .line_height(gpui::relative(look::LINE_HEIGHT))
                    .child(
                        div()
                            .text_size(px(t.text_body))
                            .font_weight(if picked {
                                t.weight_title
                            } else {
                                t.weight_body
                            })
                            .text_color(t.foreground)
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(label),
                    )
                    .when(!detail.is_empty(), |d| {
                        d.child(
                            div()
                                .text_size(px(t.text_caption))
                                .text_color(readable(t.muted, t.raised, t.foreground))
                                .whitespace_nowrap()
                                .overflow_hidden()
                                .text_ellipsis()
                                .child(detail),
                        )
                    }),
            )
            .when(picked, |d| {
                d.child(symbol("check", t.text_body, t.accent, Turn::None, &t))
            })
            .into_any_element()
    }

    /// Reading, nothing at all, or nothing that matches.
    fn empty_text(&self) -> String {
        match &self.zones {
            None => "Reading the system's time zones\u{2026}".to_owned(),
            Some(zones) if zones.is_empty() => "This system lists no time zones: its zone database (tzdata) is missing. A zone's name, like Europe/Paris, can still be typed in the settings.".to_owned(),
            Some(_) => format!(
                "No time zone matches \"{}\". Try a city, a country or an offset like UTC+9.",
                self.query.trim()
            ),
        }
    }
}

impl Render for ZonePicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Look::get(cx);
        let focused = self.field.read(cx).is_focused(window);
        let empty = self.search_field && self.rows.is_empty();
        let height = if self.search_field {
            320. // design: ZonePicker.qml's implicitHeight with a field
        } else {
            self.rows.len() as f32 * t.row_height
        };
        let search = self.search_field.then(|| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(t.space_small))
                .h(px(t.control_height + t.space_tiny))
                .px(px(t.space_small))
                .rounded(px(t.radius_control))
                .bg(self.field_color.unwrap_or(t.raised))
                .when(focused, |d| d.border_1().border_color(t.accent))
                .child(symbol("search", 16., t.muted, Turn::None, &t))
                .child(div().flex_1().min_w_0().child(self.field.clone()))
        });
        div()
            .flex()
            .flex_col()
            .w_full()
            .h(px(height))
            .when_some(search, |d, search| d.child(search))
            .when(empty, |d| {
                d.child(
                    div()
                        .mt(px(t.space_large))
                        .w_full()
                        .text_center()
                        .font_family(t.font_family.clone())
                        .line_height(gpui::relative(look::LINE_HEIGHT))
                        .text_size(px(t.text_body))
                        .text_color(readable(t.muted, t.raised, t.foreground))
                        .child(self.empty_text()),
                )
            })
            .when(!empty, |d| {
                d.child(
                    list(self.list.clone(), cx.processor(Self::render_row))
                        .when(self.search_field, |l| l.mt(px(t.space_small)))
                        .flex_1()
                        .w_full(),
                )
            })
    }
}

/// What the picker lists: every row with its own field; under an owner's
/// field, only matches, and at most `limit`.
#[allow(clippy::too_many_arguments)]
fn visible_rows(
    zones: Option<&[Zone]>,
    query: &str,
    chosen: &[String],
    suggested: &[String],
    titles: &Titles,
    custom: bool,
    search_field: bool,
    limit: usize,
) -> Vec<ZoneRow> {
    let Some(zones) = zones else {
        return Vec::new();
    };
    let mut all = zones::rows(zones, query, chosen, suggested, titles, custom);
    if search_field {
        return all;
    }
    if query.trim().is_empty() {
        return Vec::new();
    }
    if limit > 0 {
        all.truncate(limit);
    }
    all
}

/// The next zone row from `from`, `step` at a time.
fn next(rows: &[ZoneRow], from: isize, step: isize) -> Option<usize> {
    let mut at = from;
    while at >= 0 && (at as usize) < rows.len() {
        if rows[at as usize].is_zone() {
            return Some(at as usize);
        }
        at += step;
    }
    None
}

/// Where the mark goes when `rows` change. A new search, or the zones
/// coming after it, marks its first match (nothing before a search, so
/// Enter can't take a zone off); a pick that moves rows about keeps the
/// mark on a zone near where it was.
fn place_mark(
    rows: &[ZoneRow],
    current: Option<usize>,
    query: &str,
    listed: &str,
) -> Option<usize> {
    let Some(at) = current.filter(|_| query == listed) else {
        return if query.trim().is_empty() {
            None
        } else {
            next(rows, 0, 1)
        };
    };
    if at < rows.len() && rows[at].is_zone() {
        return Some(at);
    }
    let from = at.min(rows.len().saturating_sub(1)) as isize;
    next(rows, from, -1).or_else(|| next(rows, 0, 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zone(value: &str) -> ZoneRow {
        ZoneRow::Zone {
            value: value.into(),
            label: value.into(),
            detail: String::new(),
        }
    }

    #[test]
    fn next_skips_headings() {
        let rows = vec![
            ZoneRow::Heading("Chosen".into()),
            zone("a"),
            ZoneRow::Heading("Every zone".into()),
            zone("b"),
        ];
        assert_eq!(next(&rows, 0, 1), Some(1));
        assert_eq!(next(&rows, 2, 1), Some(3));
        assert_eq!(next(&rows, 2, -1), Some(1));
        assert_eq!(next(&rows, 0, -1), None);
        assert_eq!(next(&rows, 4, 1), None);
    }

    #[test]
    fn the_mark_follows_on_rows_changed() {
        let rows = vec![ZoneRow::Heading("x".into()), zone("a"), zone("b")];
        // No search: nothing marked.
        assert_eq!(place_mark(&rows, Some(2), "", "tok"), None);
        // A new search marks its first match.
        assert_eq!(place_mark(&rows, Some(2), "t", ""), Some(1));
        // Same search: the mark stays.
        assert_eq!(place_mark(&rows, Some(2), "t", "t"), Some(2));
        // Rows shrank under the mark: the zone before it.
        assert_eq!(place_mark(&rows[..2], Some(2), "t", "t"), Some(1));
        // A heading under the mark: the zone before, else the first.
        assert_eq!(place_mark(&rows, Some(0), "t", "t"), Some(1));
    }

    #[test]
    fn under_an_owners_field_only_matches_show() {
        let zones = vec![
            Zone::new("Asia/Tokyo", "Tokyo, Asia", "UTC+9 · Japan"),
            Zone::new("Asia/Seoul", "Seoul, Asia", "UTC+9 · South Korea"),
        ];
        let titles = Titles::default();
        assert!(visible_rows(Some(&zones), " ", &[], &[], &titles, false, false, 0).is_empty());
        assert_eq!(
            visible_rows(Some(&zones), "utc+9", &[], &[], &titles, false, false, 1).len(),
            1
        );
        assert_eq!(
            visible_rows(Some(&zones), "", &[], &[], &titles, false, true, 0).len(),
            3
        );
        assert!(visible_rows(None, "tok", &[], &[], &titles, false, true, 0).is_empty());
    }
}
