//! `Picker.qml`: the emoji picker, a search box, a tab per group, and a grid.
//! The module publishes the whole table once, so typing filters here without
//! asking. Arrows move the selection, Tab and Shift+Tab change the tab, Enter
//! pastes the selected emoji into the window you were in, Shift+Enter copies
//! it, Escape closes. A click pastes; a right click or Shift+click copies.
//! The name of the emoji under the pointer shows at the bottom.
//!
//! The swatches by the search box set the skin tone of every emoji of a
//! person or a hand. Holding one of those for a moment opens its tones;
//! picking one pastes it, and that emoji keeps that tone from then on.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Once;
use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, ClickEvent, Context, Entity, Hsla, InteractiveElement as _,
    IntoElement, KeyBinding, MouseButton, ParentElement as _, Render, ScrollStrategy, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Task, UniformListScrollHandle,
    Window, actions, div, px, rgb, uniform_list,
};
use mochi_ui_kit::daemon::EventKind;
use mochi_ui_kit::edge_light::edge_light;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::text_field::{self, TextEvent, TextField};
use mochi_ui_kit::theme::LINE_HEIGHT;
use mochi_ui_kit::ticker::Ticker;
use mochi_ui_kit::{
    ActiveTheme as _, Daemon, DaemonExt as _, MochiView, Registry, Theme, Value, ViewInit,
};
use serde::Deserialize;

use crate::MODULE;

actions!(mochi_emoji, [NextTab, PreviousTab, Copy]);

/// The key context the picker sets, for the keys `TextField` leaves.
const CONTEXT: &str = "EmojiPicker";

/// Tab and Shift+Tab change the tab instead of the focus, and Shift+Enter
/// copies. Bound once per app.
fn bind_keys(cx: &mut App) {
    static BOUND: Once = Once::new();
    BOUND.call_once(|| {
        cx.bind_keys([
            KeyBinding::new("tab", NextTab, Some(CONTEXT)),
            KeyBinding::new("shift-tab", PreviousTab, Some(CONTEXT)),
            KeyBinding::new("shift-enter", Copy, Some(CONTEXT)),
        ]);
    });
}

// design: Picker.qml's grid, 9 columns of 44 pixel cells, 6 rows tall
const COLUMNS: usize = 9;
const CELL: f32 = 44.;
const ROWS: usize = 6;
/// design: Picker.qml's margin around the tabs and the grid
const SIDE: f32 = 12.;
/// design: an emoji sized to fill its 44 pixel tile
const GLYPH: f32 = 26.;
const WIDTH: f32 = COLUMNS as f32 * CELL + 2. * SIDE;
// design: Picker.qml's rows: the search, the line, the tabs, the grid, the name
const SEARCH: f32 = 48.;
const TABS: f32 = 44.;
const NAME: f32 = 34.;
/// How long a press waits before it opens the tones.
const HOLD: Duration = Duration::from_millis(400);

/// As the module's action takes them, in the same order.
const TONE_NAMES: [&str; 6] = [
    "none",
    "light",
    "medium-light",
    "medium",
    "medium-dark",
    "dark",
];
/// The swatches: the yellow of emoji without a tone, then the five.
// design: the colors of Unicode skin tones, not the theme
const TONE_COLORS: [u32; 6] = [0xffcc4d, 0xf7dece, 0xf3d2a2, 0xd5ab88, 0xaf7e57, 0x7c533e];

/// A group as the module publishes it.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Group {
    title: String,
    glyph: String,
    words: String,
    start: usize,
    count: usize,
}

/// An emoji, from the published `[glyph, name, group, name words, subgroup
/// words, tones]`. Tones is the five toned emoji, or none.
#[derive(Clone, Debug, PartialEq)]
struct Entry {
    glyph: String,
    name: String,
    group: Option<usize>,
    words: Vec<String>,
    subgroup: Vec<String>,
    tones: Option<Vec<String>>,
    index: usize,
}

fn split(words: &str) -> Vec<String> {
    words.split(' ').map(str::to_owned).collect()
}

impl Entry {
    fn parse(index: usize, value: &Value) -> Option<Self> {
        let row = value.as_array()?;
        let text = |at: usize| row.get(at).and_then(Value::as_str);
        let tones = row.get(5).and_then(Value::as_array).map(|tones| {
            tones
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect::<Vec<_>>()
        });
        Some(Self {
            glyph: text(0)?.to_owned(),
            name: text(1).unwrap_or_default().to_owned(),
            group: row
                .get(2)
                .and_then(Value::as_u64)
                .map(|group| group as usize),
            words: split(text(3).unwrap_or_default()),
            subgroup: split(text(4).unwrap_or_default()),
            tones,
            index,
        })
    }
}

/// The emoji state: the table, which never changes, and what does.
#[derive(Debug, Default)]
struct Table {
    groups: Vec<Group>,
    group_words: Vec<Vec<String>>,
    entries: Vec<Entry>,
    by_glyph: HashMap<String, usize>,
    /// The emoji picked last, without their tone.
    recent: Vec<String>,
    /// The default skin tone, 0 for none and 1 to 5 from light to dark.
    tone: usize,
    /// The emoji with a tone of their own, by the emoji without one.
    chosen: HashMap<String, usize>,
}

/// What changes in the state after the table: the recents and the tones.
#[derive(Clone, Debug, Default, PartialEq)]
struct Picks {
    recent: Vec<String>,
    tone: usize,
    chosen: Vec<(String, usize)>,
}

fn picks(state: &Value) -> Picks {
    let recent = state
        .get("recent")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let tone = state.get("tone").and_then(Value::as_u64).unwrap_or(0) as usize;
    let mut chosen: Vec<(String, usize)> = state
        .get("tones")
        .and_then(Value::as_object)
        .map(|map| {
            map.iter()
                .filter_map(|(glyph, tone)| Some((glyph.clone(), tone.as_u64()? as usize)))
                .collect()
        })
        .unwrap_or_default();
    chosen.sort();
    Picks {
        recent,
        tone,
        chosen,
    }
}

impl Table {
    fn parse(state: &Value) -> Self {
        let groups: Vec<Group> = state
            .get("groups")
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .map(|group| serde_json::from_value(group.clone()).unwrap_or_default())
                    .collect()
            })
            .unwrap_or_default();
        let entries: Vec<Entry> = state
            .get("emoji")
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(|row| row.as_array().map(|_| row))
                    .enumerate()
                    .filter_map(|(index, row)| Entry::parse(index, row))
                    .collect()
            })
            .unwrap_or_default();
        let mut table = Self {
            group_words: groups.iter().map(|group| split(&group.words)).collect(),
            by_glyph: entries
                .iter()
                .enumerate()
                .map(|(at, entry)| (entry.glyph.clone(), at))
                .collect(),
            groups,
            entries,
            ..Self::default()
        };
        table.set_picks(&picks(state));
        table
    }

    fn set_picks(&mut self, picks: &Picks) {
        self.recent = picks.recent.clone();
        self.tone = picks.tone;
        self.chosen = picks.chosen.iter().cloned().collect();
    }

    /// The tone an emoji shows in: its own, or the default.
    fn tone_of(&self, entry: &Entry) -> usize {
        self.chosen.get(&entry.glyph).copied().unwrap_or(self.tone)
    }

    /// The emoji in its tone.
    fn toned<'a>(&self, entry: &'a Entry) -> &'a str {
        let tone = if entry.tones.is_some() {
            self.tone_of(entry)
        } else {
            0
        };
        toned_in(entry, tone)
    }

    /// The emoji the grid shows: what the search finds, the recents, or a
    /// group's.
    fn shown(&self, query: &[String], tab: i32) -> Vec<usize> {
        if !query.is_empty() {
            return search(self, query);
        }
        if tab < 0 {
            return self
                .recent
                .iter()
                .filter_map(|glyph| self.by_glyph.get(glyph).copied())
                .collect();
        }
        match self.groups.get(tab as usize) {
            Some(group) => {
                let end = (group.start + group.count).min(self.entries.len());
                (group.start.min(end)..end).collect()
            }
            None => Vec::new(),
        }
    }
}

/// The emoji in `tone`, 0 for none.
fn toned_in(entry: &Entry, tone: usize) -> &str {
    match &entry.tones {
        Some(tones) if tone > 0 => tones.get(tone - 1).map_or(&entry.glyph, String::as_str),
        _ => &entry.glyph,
    }
}

// The search, the same as the module's in search.rs: every word must start
// a word of the name, the subgroup or the group, or be the emoji.

/// 2 is an exact word, 1 a prefix, 0 no match.
fn match_word(query: &str, word: &str) -> u8 {
    if word == query {
        return 2;
    }
    if word.starts_with(query) {
        return 1;
    }
    // "smile" finds "smiling".
    if let Some(stem) = query.strip_suffix('e')
        && word.starts_with(stem)
        && word[stem.len()..].starts_with("ing")
    {
        return 1;
    }
    0
}

fn best(query: &str, words: &[String]) -> u8 {
    words
        .iter()
        .map(|word| match_word(query, word))
        .max()
        .unwrap_or(0)
}

/// Higher is better; `None` when a word matches nothing.
fn score(entry: &Entry, query: &[String], group_words: &[Vec<String>]) -> Option<i32> {
    let mut total = 0;
    for word in query {
        let bare = entry.glyph.trim_end_matches('\u{fe0f}');
        let a_tone = entry
            .tones
            .as_ref()
            .is_some_and(|tones| tones.iter().any(|tone| tone == word));
        if entry.glyph == *word || bare == word || a_tone {
            total += 6;
            continue;
        }
        let found = best(word, &entry.words);
        if found > 0 {
            total += if found == 2 { 6 } else { 4 };
            continue;
        }
        let found = best(word, &entry.subgroup);
        if found > 0 {
            total += if found == 2 { 3 } else { 2 };
            continue;
        }
        let group = entry
            .group
            .and_then(|group| group_words.get(group))
            .map_or(&[][..], Vec::as_slice);
        let found = best(word, group);
        if found > 0 {
            total += if found == 2 { 2 } else { 1 };
            continue;
        }
        return None;
    }
    let first = entry.words.first().map_or("", String::as_str);
    if query.iter().any(|word| match_word(word, first) > 0) {
        total += 3;
    }
    if entry.words.len() == query.len() && entry.words.iter().zip(query).all(|(a, b)| a == b) {
        total += 10;
    }
    Some(total)
}

/// Best first; then shorter names; then the table's order.
fn search(table: &Table, query: &[String]) -> Vec<usize> {
    let mut found: Vec<(usize, i32)> = table
        .entries
        .iter()
        .enumerate()
        .filter_map(|(at, entry)| {
            let mut points = score(entry, query, &table.group_words)?;
            if table.recent.contains(&entry.glyph) {
                points += 2;
            }
            Some((at, points))
        })
        .collect();
    found.sort_by(|(a, a_points), (b, b_points)| {
        let (a, b) = (&table.entries[*a], &table.entries[*b]);
        b_points
            .cmp(a_points)
            .then(a.words.len().cmp(&b.words.len()))
            .then(a.index.cmp(&b.index))
    });
    found.into_iter().map(|(at, _)| at).collect()
}

/// The search's words: lowercase, split on spaces.
fn query_words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}

/// The tab `by` steps from `tab`, around the ends; -1 is Recent.
fn change_tab(tab: i32, by: i32, groups: usize) -> i32 {
    let count = groups as i32 + 1;
    (tab + 1 + by + count).rem_euclid(count) - 1
}

/// What the line at the bottom says on the right.
fn hint(choosing: bool, hovered_has_tones: bool) -> &'static str {
    if choosing {
        "It keeps the tone you pick"
    } else if hovered_has_tones {
        "Hold for skin tones"
    } else {
        "Enter pastes · Shift+Enter copies"
    }
}

/// A swatch's words while the pointer is on it.
fn swatch_title(index: usize) -> String {
    if index == 0 {
        "No skin tone".to_owned()
    } else {
        format!("Skin tone: {}", TONE_NAMES[index])
    }
}

/// Where the tones' popup goes for a tile whose top middle is at `(x, y)`
/// in the picker: over it, or under it when there's no room above.
fn popup_at(x: f32, y: f32, width: f32, height: f32) -> (f32, f32) {
    let left = (x - width / 2.).min(WIDTH - width - 4.).max(4.);
    let top = if y - height - 4. < 0. {
        y + CELL + 4.
    } else {
        y - height - 4.
    };
    (left, top)
}

pub(crate) struct Picker {
    input: Entity<TextField>,
    table: Table,
    /// How many rows the table had when parsed, to parse it again only when
    /// it changes.
    table_len: usize,
    picks: Picks,
    /// The tab: -1 for Recent, otherwise a group's index.
    tab: i32,
    /// What the grid shows, by index in the table, and what it was made
    /// for.
    shown: Vec<usize>,
    shown_for: Option<(Vec<String>, i32, Picks)>,
    current: usize,
    /// The emoji under the pointer.
    hovered: Option<usize>,
    /// The tab or the swatch under the pointer, for its title.
    pointer_tab: Option<usize>,
    pointer_swatch: Option<usize>,
    /// The emoji whose tones show in the popup after a long press, and
    /// where the popup points, in the picker's coordinates.
    choosing: Option<usize>,
    choosing_at: (f32, f32),
    /// The long press under way, and whether it opened the tones, so the
    /// release doesn't paste too.
    press: Option<Task<()>>,
    held: bool,
    grid: UniformListScrollHandle,
    flashed_at: Option<Instant>,
    ticker: Ticker,
    want_focus: bool,
    _input_events: Subscription,
}

impl Picker {
    fn read_state(&mut self, cx: &App) {
        let Some(state) = cx.daemon().state(MODULE) else {
            return;
        };
        let len = state
            .get("emoji")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        if len != self.table_len {
            self.table = Table::parse(state);
            self.table_len = len;
            self.picks = picks(state);
            return;
        }
        let now = picks(state);
        if now != self.picks {
            self.table.set_picks(&now);
            self.picks = now;
        }
    }

    /// Makes what the grid shows again when the query, the tab or the
    /// state changed, and starts at its beginning.
    fn update_shown(&mut self, cx: &App) {
        let query = query_words(self.input.read(cx).text());
        let key = (query, self.tab, self.picks.clone());
        if self.shown_for.as_ref() == Some(&key) {
            return;
        }
        self.shown = self.table.shown(&key.0, key.1);
        self.shown_for = Some(key);
        self.hovered = None;
        self.choosing = None;
        self.current = 0;
        self.grid.scroll_to_item(0, ScrollStrategy::Top);
    }

    fn move_by(&mut self, by: isize, cx: &mut Context<Self>) {
        let next = self.current as isize + by;
        if next < 0 || next as usize >= self.shown.len() {
            return;
        }
        self.current = next as usize;
        self.grid
            .scroll_to_item(self.current / COLUMNS, ScrollStrategy::Nearest);
        cx.notify();
    }

    fn change_tab(&mut self, by: i32, cx: &mut Context<Self>) {
        self.tab = change_tab(self.tab, by, self.table.groups.len());
        self.input.update(cx, |field, cx| field.set_text("", cx));
        cx.notify();
    }

    /// Pastes the emoji into the window you were in, or only copies it.
    fn send(&mut self, at: Option<usize>, copy: bool, cx: &mut Context<Self>) {
        let Some(entry) = at.and_then(|at| self.table.entries.get(at)) else {
            return;
        };
        let glyph = self.table.toned(entry).to_owned();
        cx.daemon()
            .command(MODULE, if copy { "copy" } else { "paste" }, [glyph]);
        // Copying leaves the picker open: its edge says it's done.
        if copy {
            self.flash(cx);
        }
    }

    fn flash(&mut self, cx: &mut Context<Self>) {
        self.flashed_at = Some(Instant::now());
        cx.notify();
    }

    /// Gives the emoji being chosen a tone of its own, and pastes or
    /// copies it in that tone.
    fn pick_tone(&mut self, tone: usize, copy: bool, cx: &mut Context<Self>) {
        let Some(entry) = self
            .choosing
            .take()
            .and_then(|at| self.table.entries.get(at))
        else {
            return;
        };
        let glyph = toned_in(entry, tone).to_owned();
        let daemon = cx.daemon();
        daemon.command(MODULE, "tone", [TONE_NAMES[tone], entry.glyph.as_str()]);
        daemon.command(MODULE, if copy { "copy" } else { "paste" }, [glyph]);
        if copy {
            self.flash(cx);
        }
        cx.notify();
    }

    fn on_input(&mut self, _: Entity<TextField>, event: &TextEvent, cx: &mut Context<Self>) {
        match event {
            TextEvent::Changed => cx.notify(),
            // The arrows move in the grid, not in the text.
            TextEvent::Up => self.move_by(-(COLUMNS as isize), cx),
            TextEvent::Down => self.move_by(COLUMNS as isize, cx),
            TextEvent::Submit => {
                let at = self.shown.get(self.current).copied();
                self.send(at, false, cx);
            }
            TextEvent::Escape => {
                if self.choosing.is_some() {
                    self.choosing = None;
                    cx.notify();
                } else {
                    cx.daemon().event(EventKind::Dismiss);
                }
            }
        }
    }

    /// A press on a tile: after a moment, the tones of an emoji that has
    /// them open over the tile.
    fn pressed(&mut self, slot: usize, cx: &mut Context<Self>) {
        self.held = false;
        self.press = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HOLD).await;
            this.update(cx, |this, cx| {
                this.press = None;
                let Some(&at) = this.shown.get(slot) else {
                    return;
                };
                if this.table.entries[at].tones.is_none() {
                    return;
                }
                let offset = -f32::from(this.grid.0.borrow().base_handle.offset().y);
                let t = cx.theme();
                let grid_top = f32::from(t.space_small) + SEARCH + 1. + TABS;
                let x = SIDE + (slot % COLUMNS) as f32 * CELL + CELL / 2.;
                let y = grid_top + (slot / COLUMNS) as f32 * CELL - offset;
                this.choosing = Some(at);
                this.choosing_at = (x, y);
                this.held = true;
                cx.notify();
            })
            .ok();
        }));
    }

    fn released(&mut self) {
        self.press = None;
    }

    fn clicked(&mut self, slot: usize, event: &ClickEvent, cx: &mut Context<Self>) {
        // A long press opens the tones instead of pasting.
        if std::mem::take(&mut self.held) {
            return;
        }
        let at = self.shown.get(slot).copied();
        self.send(at, event.modifiers().shift, cx);
    }

    fn tile(&self, slot: usize, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let Some(&at) = self.shown.get(slot) else {
            return div().size(px(CELL)).into_any_element();
        };
        let entry = &self.table.entries[at];
        let current = slot == self.current;
        let hovered = self.hovered == Some(at);
        let fill = if current {
            t.raised
        } else if hovered {
            t.surface
        } else {
            gpui::transparent_black()
        };
        div()
            .id(("tile", slot))
            .relative()
            .flex_none()
            .size(px(CELL))
            .cursor_pointer()
            .child(
                div()
                    .absolute()
                    .inset(px(2.)) // design: a hairline gap between tiles
                    .rounded(t.radius_control)
                    .bg(fill)
                    .when(current, |el| el.border_1().border_color(t.accent)),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .font_family(EMOJI_FAMILY)
                    // Until GPUI falls back to color emoji before DejaVu Sans, the
                    // monochrome ones it draws take the text color (requests/U9.md).
                    .text_color(t.foreground)
                    .text_size(px(GLYPH))
                    .whitespace_nowrap()
                    .child(SharedString::from(self.table.toned(entry).to_owned())),
            )
            // A dot in the corner of emoji that come in tones.
            .when(entry.tones.is_some() && (hovered || current), |el| {
                el.child(
                    div()
                        .absolute()
                        .right(t.space_small)
                        .bottom(t.space_small)
                        .size(px(4.)) // design: Picker.qml's tone dot
                        .rounded_full()
                        .bg(t.muted),
                )
            })
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if *hovered {
                    this.hovered = Some(at);
                } else if this.hovered == Some(at) {
                    this.hovered = None;
                }
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| this.pressed(slot, cx)),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.released()),
            )
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                this.clicked(slot, event, cx);
            }))
            .on_aux_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                if event.is_right_click() {
                    let at = this.shown.get(slot).copied();
                    this.send(at, true, cx);
                }
            }))
            .into_any_element()
    }

    fn grid_rows(&mut self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = cx.theme().clone();
        range
            .map(|row| {
                div()
                    .flex()
                    .w(px(COLUMNS as f32 * CELL))
                    .h(px(CELL))
                    .children(
                        (row * COLUMNS..((row + 1) * COLUMNS).min(self.shown.len()))
                            .map(|slot| self.tile(slot, &t, cx)),
                    )
                    .into_any_element()
            })
            .collect()
    }

    fn header(&self, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let swatches = TONE_COLORS.iter().enumerate().map(|(index, &color)| {
            let current = self.table.tone == index;
            let hovered = self.pointer_swatch == Some(index);
            div()
                .id(("swatch", index))
                .relative()
                .flex_none()
                .size(px(22.)) // design: Picker.qml's swatch
                .cursor_pointer()
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded_full()
                        .when(current, |el| el.border_2().border_color(t.accent))
                        .when(!current && hovered, |el| {
                            el.border_1().border_color(t.muted)
                        }),
                )
                .child(
                    div()
                        .absolute()
                        .inset(px(4.)) // design: a 14 pixel dot in the 22 pixel ring
                        .rounded_full()
                        .bg(rgb(color)),
                )
                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                    this.pointer_swatch = hovered
                        .then_some(index)
                        .or_else(|| this.pointer_swatch.filter(|&other| other != index));
                    cx.notify();
                }))
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.daemon().command(MODULE, "tone", [TONE_NAMES[index]]);
                }))
        });
        div()
            .flex_none()
            .w_full()
            .h(px(SEARCH))
            .flex()
            .items_center()
            .child(
                div()
                    .flex_none()
                    .pl(t.padding + px(4.)) // design: Picker.qml's magnifier x
                    .child(symbol("search").size(18.).color(t.muted)), // design: Picker.qml's magnifier
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .ml(t.space_medium)
                    .mr(t.space_medium)
                    .overflow_hidden()
                    .child(self.input.clone()),
            )
            .child(
                div()
                    .flex_none()
                    .mr(t.padding)
                    .flex()
                    .items_center()
                    .gap(px(2.)) // design: Picker.qml's swatch spacing
                    .children(swatches),
            )
            .into_any_element()
    }

    fn tabs(&self, t: &Theme, query_empty: bool, cx: &mut Context<Self>) -> AnyElement {
        let count = self.table.groups.len() + 1;
        let width = (WIDTH - 2. * SIDE) / count as f32;
        let tabs = (0..count).map(|index| {
            let value = index as i32 - 1;
            let current = query_empty && self.tab == value;
            let hovered = self.pointer_tab == Some(index);
            let fill = if current {
                t.raised
            } else if hovered {
                t.surface
            } else {
                gpui::transparent_black()
            };
            let face: AnyElement = if index == 0 {
                symbol("clock")
                    .size(18.) // design: Picker.qml's Recent symbol
                    .color(if current { t.foreground } else { t.muted })
                    .into_any_element()
            } else {
                let glyph = self
                    .table
                    .groups
                    .get(index - 1)
                    .map(|group| group.glyph.clone())
                    .unwrap_or_default();
                div()
                    .font_family(EMOJI_FAMILY)
                    // Until GPUI falls back to color emoji before DejaVu Sans, the
                    // monochrome ones it draws take the text color (requests/U9.md).
                    .text_color(t.foreground)
                    .text_size(t.text_headline)
                    .whitespace_nowrap()
                    .opacity(if current { 1. } else { 0.7 })
                    .child(SharedString::from(glyph))
                    .into_any_element()
            };
            div()
                .id(("tab", index))
                .relative()
                .flex_none()
                .w(px(width))
                .h(px(36.)) // design: Picker.qml's tab
                .rounded(t.radius_control)
                .bg(fill)
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .child(face)
                // The accent bar under the current tab.
                .when(current, |el| {
                    el.child(
                        div()
                            .absolute()
                            .bottom_0()
                            .left_0()
                            .right_0()
                            .flex()
                            .justify_center()
                            .child(
                                div()
                                    .w(px(14.)) // design: Picker.qml's tab bar
                                    .h(px(2.))
                                    .rounded(px(1.))
                                    .bg(t.accent),
                            ),
                    )
                })
                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                    this.pointer_tab = hovered
                        .then_some(index)
                        .or_else(|| this.pointer_tab.filter(|&other| other != index));
                    cx.notify();
                }))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.tab = value;
                    this.input.update(cx, |field, cx| field.set_text("", cx));
                    cx.notify();
                }))
        });
        div()
            .flex_none()
            .h(px(TABS))
            .pl(px(SIDE))
            .pt(px(4.)) // design: Picker.qml's tabs topPadding
            .flex()
            .children(tabs)
            .into_any_element()
    }

    /// The tab's or the swatch's title while the pointer is on it.
    fn hovered_tab(&self) -> Option<String> {
        if let Some(index) = self.pointer_swatch {
            return Some(swatch_title(index));
        }
        let index = self.pointer_tab?;
        if index == 0 {
            return Some("Recent".to_owned());
        }
        self.table
            .groups
            .get(index - 1)
            .map(|group| group.title.clone())
    }

    /// An emoji's tones after a long press, over its tile, or under it on
    /// the top row. A click pastes one; a right click or Shift+click copies.
    fn tones_popup(&self, at: usize, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let entry = &self.table.entries[at];
        let own = self.table.tone_of(entry);
        let width = TONE_NAMES.len() as f32 * CELL + 8.;
        let height = CELL + 8.;
        let (left, top) = popup_at(self.choosing_at.0, self.choosing_at.1, width, height);
        let choices = (0..TONE_NAMES.len()).map(|tone| {
            div()
                .id(("tone", tone))
                .relative()
                .flex_none()
                .size(px(CELL))
                .cursor_pointer()
                .child(
                    div()
                        .absolute()
                        .inset(px(2.)) // design: a hairline gap between tiles
                        .rounded(t.radius_control)
                        .hover(|el| el.bg(t.highlight))
                        .when(own == tone, |el| el.border_1().border_color(t.accent)),
                )
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .font_family(EMOJI_FAMILY)
                        // Until GPUI falls back to color emoji before DejaVu Sans, the
                        // monochrome ones it draws take the text color (requests/U9.md).
                        .text_color(t.foreground)
                        .text_size(px(GLYPH))
                        .whitespace_nowrap()
                        .child(SharedString::from(toned_in(entry, tone).to_owned())),
                )
                .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                    this.pick_tone(tone, event.modifiers().shift, cx);
                }))
                .on_aux_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                    if event.is_right_click() {
                        this.pick_tone(tone, true, cx);
                    }
                }))
        });
        div()
            .id("tones")
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(width))
            .h(px(height))
            .rounded(t.radius_field)
            .bg(t.raised)
            .border_1()
            .border_color(t.border)
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .children(choices)
            .into_any_element()
    }
}

impl MochiView for Picker {
    fn new(_value: &Value, _init: ViewInit, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        bind_keys(cx);
        Daemon::watch_state(MODULE, cx);
        let title = f32::from(cx.theme().text_title);
        let input = cx.new(|cx| {
            let mut field = TextField::new(cx);
            field.set_placeholder("Search emoji…", cx);
            field.set_text_size(title, cx);
            field
        });
        let events = cx.subscribe(&input, Self::on_input);
        let mut picker = Self {
            input,
            table: Table::default(),
            table_len: 0,
            picks: Picks::default(),
            tab: 0,
            shown: Vec::new(),
            shown_for: None,
            current: 0,
            hovered: None,
            pointer_tab: None,
            pointer_swatch: None,
            choosing: None,
            choosing_at: (0., 0.),
            press: None,
            held: false,
            grid: UniformListScrollHandle::new(),
            flashed_at: None,
            ticker: Ticker::new(),
            want_focus: true,
            _input_events: events,
        };
        picker.read_state(cx);
        picker.tab = if picker.table.recent.is_empty() {
            0
        } else {
            -1
        };
        picker
    }

    fn set_payload(&mut self, _value: &Value, _window: &mut Window, _cx: &mut Context<Self>) {}
}

impl Render for Picker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.want_focus {
            self.want_focus = false;
            cx.on_next_frame(window, |this, window, cx| {
                let input = this.input.clone();
                input.update(cx, |field, cx| field.focus(window, cx));
            });
        }
        self.read_state(cx);
        self.update_shown(cx);
        let flashing = self
            .flashed_at
            .is_some_and(|at| at.elapsed().as_millis() < 1500);
        self.ticker.set_running(flashing, cx);
        let ticks = self.ticker.now(cx);
        let t = cx.theme().clone();
        let query_empty = self
            .input
            .read(cx)
            .text()
            .split_whitespace()
            .next()
            .is_none();

        let rows = self.shown.len().div_ceil(COLUMNS);
        let empty_text = if !query_empty {
            "No matches"
        } else if self.tab < 0 {
            "The emoji you pick show here"
        } else {
            ""
        };
        let grid = div()
            .relative()
            .flex_none()
            .ml(px(SIDE))
            .w(px(COLUMNS as f32 * CELL))
            .h(px(ROWS as f32 * CELL))
            .when(self.shown.is_empty(), |el| {
                el.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .font_family(t.font_family.clone())
                        .line_height(gpui::relative(LINE_HEIGHT))
                        .text_size(t.text_body)
                        .text_color(t.muted)
                        .child(empty_text),
                )
            })
            .child(
                uniform_list(
                    "grid",
                    rows,
                    cx.processor(|this, range, _window, cx| this.grid_rows(range, cx)),
                )
                .track_scroll(&self.grid)
                .size_full(),
            )
            .child(grid_fades(&self.grid, rows, t.background));

        // The name of the emoji under the pointer, or the selected one.
        let named = self
            .choosing
            .or(self.hovered)
            .or_else(|| self.shown.get(self.current).copied())
            .and_then(|at| self.table.entries.get(at));
        // The emoji in the color emoji font, then its name in the theme's.
        let (glyph, name) = match self.hovered_tab() {
            Some(title) => (String::new(), title),
            None => named
                .map(|entry| (self.table.toned(entry).to_owned(), entry.name.clone()))
                .unwrap_or_default(),
        };
        let hovered_has_tones = self
            .hovered
            .and_then(|at| self.table.entries.get(at))
            .is_some_and(|entry| entry.tones.is_some());
        let footer = div()
            .flex_none()
            .w_full()
            .h(px(NAME))
            .px(t.padding + px(2.)) // design: Picker.qml's name and hint margins
            .flex()
            .items_center()
            .gap(t.space_medium)
            .font_family(t.font_family.clone())
            .line_height(gpui::relative(LINE_HEIGHT))
            .text_size(t.text_caption)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .text_color(t.foreground)
                    .when(!glyph.is_empty(), |el| {
                        el.child(
                            div()
                                .flex_none()
                                .font_family(EMOJI_FAMILY)
                                // Until GPUI falls back to color emoji before DejaVu Sans, the
                                // monochrome ones it draws take the text color (requests/U9.md).
                                .text_color(t.foreground)
                                .child(SharedString::from(glyph)),
                        )
                        // design: the two spaces between the emoji and its name
                        .child(div().flex_none().child("  "))
                    })
                    .child(
                        div()
                            .min_w_0()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(name),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .whitespace_nowrap()
                    .text_color(t.muted)
                    .child(hint(self.choosing.is_some(), hovered_has_tones)),
            );

        let column = div()
            .w_full()
            .py(t.space_small)
            .flex()
            .flex_col()
            .child(self.header(&t, cx))
            .child(div().flex_none().w_full().h(px(1.)).bg(t.raised))
            .child(self.tabs(&t, query_empty, cx))
            .child(grid)
            .child(footer);

        let popup = self.choosing.map(|at| self.tones_popup(at, &t, cx));
        div()
            .id("picker")
            .relative()
            .key_context(CONTEXT)
            // A click inside leaves the keyboard in the field, as QML's mouse
            // areas did: the island doesn't take the focus back.
            .on_any_mouse_down(|_, window, _| window.prevent_default())
            .on_action(cx.listener(|this, _: &NextTab, _, cx| this.change_tab(1, cx)))
            .on_action(cx.listener(|this, _: &PreviousTab, _, cx| this.change_tab(-1, cx)))
            .on_action(cx.listener(|this, _: &Copy, _, cx| {
                let at = this.shown.get(this.current).copied();
                this.send(at, true, cx);
            }))
            // The arrows move in the grid, not in the text.
            .capture_action(cx.listener(|this, _: &text_field::Left, _, cx| {
                cx.stop_propagation();
                this.move_by(-1, cx);
            }))
            .capture_action(cx.listener(|this, _: &text_field::Right, _, cx| {
                cx.stop_propagation();
                this.move_by(1, cx);
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.released()),
            )
            .w(px(WIDTH))
            .h(px(f32::from(t.space_small) * 2.
                + SEARCH
                + 1.
                + TABS
                + ROWS as f32 * CELL
                + NAME))
            .child(
                edge_light("light")
                    .radius(f32::from(t.radius_surface))
                    .now(ticks)
                    .flashed_at(self.flashed_at),
            )
            .child(column)
            // While the tones show, a click anywhere else closes them.
            .when_some(popup, |el, popup| {
                el.child(
                    div()
                        .id("outside")
                        .absolute()
                        .inset_0()
                        .occlude()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.choosing = None;
                            cx.notify();
                        }))
                        .on_aux_click(cx.listener(|this, _, _, cx| {
                            this.choosing = None;
                            cx.notify();
                        })),
                )
                .child(popup)
            })
    }
}

/// The color emoji font fontconfig gave Quickshell on most systems. GPUI's
/// cosmic text system turns it down as a primary font (it has no "m"), and
/// its own fallback tries DejaVu Sans first, whose emoticons are
/// monochrome; see `docs/gpui-port/requests/U9.md`.
const EMOJI_FAMILY: &str = "Noto Color Emoji";

/// `ScrollFade` for the grid: the edges with more emoji past them fade into
/// the background.
fn grid_fades(handle: &UniformListScrollHandle, rows: usize, color: Hsla) -> AnyElement {
    use mochi_ui_kit::gradient::{Direction, alpha, gradient, stop};
    let offset = -f32::from(handle.0.borrow().base_handle.offset().y);
    let max = (rows as f32 * CELL - ROWS as f32 * CELL).max(0.);
    let depth = 16.; // design: ScrollFade.qml's default depth
    let fade = |start: bool| {
        let (from, to) = if start { (1., 0.) } else { (0., 1.) };
        let edge = div()
            .absolute()
            .left_0()
            .right_0()
            .h(px(depth))
            .child(gradient(
                Direction::Vertical,
                &[stop(0., alpha(color, from)), stop(1., alpha(color, to))],
            ));
        if start { edge.top_0() } else { edge.bottom_0() }
    };
    div()
        .absolute()
        .inset_0()
        .when(offset > 0.5, |el| el.child(fade(true)))
        .when(offset < max - 0.5, |el| el.child(fade(false)))
        .into_any_element()
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Picker>(MODULE, "Picker");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// A few rows as `table_state` in `modules/emoji/src/lib.rs` writes them.
    fn state() -> Value {
        json!({
            "groups": [
                {"title": "Smileys & Emotion", "glyph": "😀", "words": "smileys emotion", "start": 0, "count": 3},
                {"title": "People & Body", "glyph": "👋", "words": "people body", "start": 3, "count": 2}
            ],
            "emoji": [
                ["😀", "grinning face", 0, "grinning face", "face smiling", null],
                ["😄", "grinning face with smiling eyes", 0, "grinning face with smiling eyes", "face smiling", null],
                ["☺️", "smiling face", 0, "smiling face", "face affection", null],
                ["👋", "waving hand", 1, "waving hand", "hand fingers open",
                    ["👋🏻", "👋🏼", "👋🏽", "👋🏾", "👋🏿"]],
                ["👍", "thumbs up", 1, "thumbs up", "hand fingers closed",
                    ["👍🏻", "👍🏼", "👍🏽", "👍🏾", "👍🏿"]]
            ],
            "recent": ["👍", "🫠"],
            "tone": 2,
            "tones": {"👋": 5}
        })
    }

    fn glyphs(table: &Table, found: &[usize]) -> Vec<String> {
        found
            .iter()
            .map(|&at| table.entries[at].glyph.clone())
            .collect()
    }

    /// The tour step's payload is empty: the picker reads the state.
    #[test]
    fn the_tour_payload_and_the_state_parse() {
        let _: Value = mochi_ui_kit::payload(&json!({}));
        let table = Table::parse(&state());
        assert_eq!(table.groups.len(), 2);
        assert_eq!(table.groups[1].start, 3);
        assert_eq!(table.entries.len(), 5);
        assert_eq!(table.entries[3].tones.as_ref().map(Vec::len), Some(5));
        assert_eq!(table.entries[0].group, Some(0));
        assert_eq!(table.recent, vec!["👍", "🫠"]);
        assert_eq!(table.tone, 2);
        assert_eq!(table.chosen.get("👋"), Some(&5));
    }

    #[test]
    fn emoji_show_in_their_tone() {
        let table = Table::parse(&state());
        // Its own tone, then the default, then none for emoji without.
        assert_eq!(table.toned(&table.entries[3]), "👋🏿");
        assert_eq!(table.toned(&table.entries[4]), "👍🏼");
        assert_eq!(table.toned(&table.entries[0]), "😀");
        assert_eq!(toned_in(&table.entries[4], 0), "👍");
    }

    #[test]
    fn tabs_show_recents_and_groups() {
        let table = Table::parse(&state());
        // An unknown recent is skipped.
        assert_eq!(glyphs(&table, &table.shown(&[], -1)), vec!["👍"]);
        assert_eq!(glyphs(&table, &table.shown(&[], 1)), vec!["👋", "👍"]);
        assert!(table.shown(&[], 7).is_empty());
    }

    #[test]
    fn the_search_ranks_as_picker_qml() {
        let table = Table::parse(&state());
        // "smile" finds "smiling" through the stem; the one-word name with
        // "smiling" first ranks over the subgroup's.
        assert_eq!(
            glyphs(&table, &search(&table, &query_words("smile"))),
            vec!["☺️", "😄", "😀"]
        );
        // An exact name gets the most.
        assert_eq!(
            glyphs(&table, &search(&table, &query_words("Grinning Face"))),
            vec!["😀", "😄"]
        );
        // The emoji itself, without its variation selector, and a tone.
        assert_eq!(
            glyphs(&table, &search(&table, &query_words("☺"))),
            vec!["☺️"]
        );
        assert_eq!(
            glyphs(&table, &search(&table, &query_words("👍🏽"))),
            vec!["👍"]
        );
        // A group's word; a recent comes first among equals.
        assert_eq!(
            glyphs(&table, &search(&table, &query_words("people"))),
            vec!["👍", "👋"]
        );
        assert!(search(&table, &query_words("zebra")).is_empty());
    }

    #[test]
    fn words_score_as_in_qml() {
        assert_eq!(match_word("face", "face"), 2);
        assert_eq!(match_word("fa", "face"), 1);
        assert_eq!(match_word("smile", "smiling"), 1);
        assert_eq!(match_word("smile", "smirk"), 0);
        let table = Table::parse(&state());
        // grinning (6) + face (6) + first word (3) + the whole name (10).
        assert_eq!(
            score(
                &table.entries[0],
                &query_words("grinning face"),
                &table.group_words
            ),
            Some(25)
        );
        // Subgroup prefix (2) only.
        assert_eq!(
            score(&table.entries[3], &query_words("fing"), &table.group_words),
            Some(2)
        );
    }

    #[test]
    fn tabs_go_around() {
        assert_eq!(change_tab(-1, 1, 9), 0);
        assert_eq!(change_tab(-1, -1, 9), 8);
        assert_eq!(change_tab(8, 1, 9), -1);
        assert_eq!(change_tab(3, -1, 9), 2);
    }

    #[test]
    fn the_popup_stays_inside() {
        // Over a tile in the middle, under one on the top row.
        assert_eq!(popup_at(210., 200., 272., 52.), (74., 144.));
        assert_eq!(popup_at(34., 40., 272., 52.), (4., 88.));
        assert_eq!(popup_at(400., 200., 272., 52.), (WIDTH - 276., 144.));
    }

    #[test]
    fn hints_and_titles() {
        assert_eq!(hint(true, true), "It keeps the tone you pick");
        assert_eq!(hint(false, true), "Hold for skin tones");
        assert_eq!(hint(false, false), "Enter pastes · Shift+Enter copies");
        assert_eq!(swatch_title(0), "No skin tone");
        assert_eq!(swatch_title(3), "Skin tone: medium");
    }
}
