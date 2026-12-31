//! `Panel.qml`: the settings panel. The sections in a sidebar, grouped as
//! Appearance, Shell, Modules, Bento, Plugins and Mochi, and the options of
//! the open one beside it. Every change applies at once. Typing searches
//! every option, and "@modified" lists the ones changed here. Copy gives
//! everything that isn't a default as the `settings` and `theme` of
//! home-manager's programs.mochi, or as TOML.
//!
//! The panel draws the menus its rows ask for over everything: a choice
//! menu with a search, the time zones, the fonts and the color picker. A
//! row hands it a [`Popup`] whose owner answers what the menu needs
//! (`shared.rs`).
//!
//! The keyboard: the search has it from the start. Up and Down there move
//! through the sidebar, Enter opens the first match, Ctrl+F comes back to
//! it, and Escape closes what's on top: a menu, the editor, the search,
//! then the panel.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Bounds, Context, Entity, FocusHandle, Focusable as _, Hsla,
    InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton, ParentElement as _, Pixels,
    Render, ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _, Subscription,
    Task, Window, canvas, div, point, px, uniform_list,
};
use mochi_ui_kit::button::{CopyFormat, Tone, button, copy_button};
use mochi_ui_kit::daemon::EventKind;
use mochi_ui_kit::edge_light::edge_light;
use mochi_ui_kit::list_row::list_row;
use mochi_ui_kit::measure::{Measure, measured};
use mochi_ui_kit::motion::ease;
use mochi_ui_kit::outputs::Outputs;
use mochi_ui_kit::registry::build_view;
use mochi_ui_kit::scroll::scroll_area;
use mochi_ui_kit::switch::switch;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::text_field::{TextEvent, TextField};
use mochi_ui_kit::theme::Fonts;
use mochi_ui_kit::zone_picker::{ZonePicker, ZonePickerEvent};
use mochi_ui_kit::zones::{Titles, Zone};
use mochi_ui_kit::{
    ActiveTheme as _, AnyMochiView, Daemon, DaemonExt as _, MochiView, Registry, Slot, Theme,
    TransitionExt as _, Value, ViewInit, payload,
};
use serde::Deserialize;

use crate::MODULE;
use crate::about::About;
use crate::bento::{Bento, Go};
use crate::bubbles::Bubbles;
use crate::color_popover::{ColorPopover, Picked};
use crate::editor::{Editor, EditorEvent};
use crate::entry::{Entry, EntryEvent};
use crate::option::{OptionEvent, OptionView};
use crate::shared::{
    BENTO_CONSENT, Field, MenuChoice, Popup, PopupKind, PopupOwner, Section, Settings,
};
use crate::skeleton::Skeleton;

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    /// The section to open; the one open, or the first, without one.
    section: String,
    /// An option to point at, by path.
    option: String,
}

// design: Panel.qml's sizes
const WIDTH: f32 = 960.;
const SIDEBAR: f32 = 232.;
const MIN_HEIGHT: f32 = 420.;
const MAX_HEIGHT: f32 = 640.;
/// Room left on the screen above and below the panel.
const SCREEN_ROOM: f32 = 220.;
const CHOICE_WIDTH: f32 = 220.;
const SEARCH_CHOICE_WIDTH: f32 = 300.;
const CHOICE_MAX_HEIGHT: f32 = 360.;
/// A menu entry with a second line.
const DETAIL_ROW: f32 = 44.;
const ZONES_SIZE: (f32, f32) = (320., 380.);
const FONTS_SIZE: (f32, f32) = (300., 340.);
const SWATCH: f32 = 14.;
const MENU_ICON: f32 = 18.;
const DOT: f32 = 6.;
/// How long "Click again to undo them all" waits for the second click.
const DISARM: Duration = Duration::from_millis(3000);
/// How long the option pointed at stays lit.
const POINTED: Duration = Duration::from_millis(1800);

/// The sidebar's groups, in order, with their headings.
const GROUPS: [(&str, &str); 6] = [
    ("appearance", "Appearance"),
    ("shell", "Shell"),
    ("modules", "Modules"),
    ("bento", "Bento"),
    ("plugins", "Plugins"),
    ("about", "Mochi"),
];

// ---------------------------------------------------------------------------
// What the panel shows, from the settings alone.

/// One block of the content: a section and the paths of its options that
/// show.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Block {
    section: String,
    paths: Vec<String>,
}

/// A row of the sidebar.
#[derive(Clone, Debug, PartialEq, Eq)]
enum SideRow {
    Heading(&'static str),
    Section(String),
}

/// The search, as matched: trimmed and lower case.
fn needle(query: &str) -> String {
    query.trim().to_lowercase()
}

/// The open section: the one picked, or the first.
fn current<'a>(settings: &'a Settings, section: &str) -> Option<&'a Section> {
    settings
        .section(section)
        .or_else(|| settings.sections.first())
}

/// Something in it was changed here. The Modules page's list isn't counted.
fn section_modified(entry: &Section) -> bool {
    entry.id != "modules" && entry.fields.iter().any(Field::modified)
}

/// The heading a nested option sits under, like "CPU" for cpu.notice.
fn prefix(settings: &Settings, path: &str) -> String {
    let Some(at) = path.rfind('.') else {
        return String::new();
    };
    match settings.field(&path[..at]) {
        Some(parent) if parent.group() => parent.title.clone(),
        _ => String::new(),
    }
}

/// Whether a search finds `field` of `entry`.
fn hit(settings: &Settings, field: &Field, entry: &Section, needle: &str) -> bool {
    if field.group() {
        return false;
    }
    if needle == "@modified" {
        return field.modified();
    }
    let text = format!(
        "{} {} {} {} {}",
        field.title,
        field.description,
        field.path,
        prefix(settings, &field.path),
        entry.title
    )
    .to_lowercase();
    needle.split_whitespace().all(|word| text.contains(word))
}

/// What the content shows: one block for the open section, or one per
/// section with a match while searching.
fn layout(settings: &Settings, section: &str, needle: &str) -> Vec<Block> {
    if needle.is_empty() {
        let Some(entry) = current(settings, section) else {
            return Vec::new();
        };
        // The Modules, About and Bento pages draw their own content.
        let own = entry.id == "modules" || entry.id == "about" || entry.group == "bento";
        let paths = if own {
            Vec::new()
        } else {
            entry
                .fields
                .iter()
                .map(|field| field.path.clone())
                .collect()
        };
        return vec![Block {
            section: entry.id.clone(),
            paths,
        }];
    }
    let modified_only = needle == "@modified";
    settings
        .sections
        .iter()
        .filter(|entry| entry.id != "modules")
        .filter_map(|entry| {
            let titled = !modified_only && entry.title.to_lowercase().contains(needle);
            let paths: Vec<String> = entry
                .fields
                .iter()
                .filter(|field| titled || hit(settings, field, entry, needle))
                .map(|field| field.path.clone())
                .collect();
            (!paths.is_empty()).then(|| Block {
                section: entry.id.clone(),
                paths,
            })
        })
        .collect()
}

/// The sidebar: a heading per group, then its sections. While searching,
/// only the sections with a match.
fn sidebar(settings: &Settings, layout: &[Block], needle: &str) -> Vec<SideRow> {
    let mut rows = Vec::new();
    for (group, title) in GROUPS {
        let ids: Vec<&str> = settings
            .sections
            .iter()
            .filter(|entry| entry.group == group)
            .filter(|entry| needle.is_empty() || layout.iter().any(|b| b.section == entry.id))
            .map(|entry| entry.id.as_str())
            .collect();
        if ids.is_empty() {
            continue;
        }
        rows.push(SideRow::Heading(title));
        rows.extend(ids.into_iter().map(|id| SideRow::Section(id.to_owned())));
    }
    rows
}

/// The section `by` rows away in the sidebar from `at`, wrapping around.
fn step(rows: &[SideRow], at: &str, by: isize) -> Option<String> {
    let ids: Vec<&str> = rows
        .iter()
        .filter_map(|row| match row {
            SideRow::Section(id) => Some(id.as_str()),
            SideRow::Heading(_) => None,
        })
        .collect();
    if ids.is_empty() {
        return None;
    }
    let len = ids.len() as isize;
    // Not found is -1, as `indexOf`.
    let at = ids
        .iter()
        .position(|id| *id == at)
        .map_or(-1, |i| i as isize);
    let next = (at + by + len).rem_euclid(len);
    Some(ids[next as usize].to_owned())
}

/// The modules that run once `id` is turned on or off.
fn toggled(enabled: &[String], id: &str, on: bool) -> Vec<String> {
    let mut list: Vec<String> = enabled
        .iter()
        .filter(|module| *module != id)
        .cloned()
        .collect();
    if on {
        list.push(id.to_owned());
    }
    list
}

/// The menu's entries that match what's typed in its search.
fn shown_choices(all: &[MenuChoice], query: &str, filtered: bool) -> Vec<MenuChoice> {
    let words = query.trim().to_lowercase();
    if words.is_empty() || !filtered {
        return all.to_vec();
    }
    all.iter()
        .filter(|choice| {
            format!("{} {} {}", choice.label, choice.value, choice.detail)
                .to_lowercase()
                .contains(&words)
        })
        .cloned()
        .collect()
}

/// A typed value that isn't in the menu, offered as itself.
fn typed_offer(custom: bool, query: &str, all: &[MenuChoice]) -> Option<String> {
    let typed = query.trim();
    (custom && !typed.is_empty() && !all.iter().any(|choice| choice.value == typed))
        .then(|| typed.to_owned())
}

/// The line under the header.
fn about_text(current: Option<&Section>, searching: bool, nothing: bool) -> String {
    if searching {
        return if nothing {
            "Nothing matches.".into()
        } else {
            String::new()
        };
    }
    match current {
        Some(entry) if entry.off() => format!(
            "{} It's off: its options apply once it's on.",
            entry.description
        )
        .trim()
        .to_owned(),
        Some(entry) => entry.description.clone(),
        None => String::new(),
    }
}

/// The header's title.
fn header_title(current: Option<&Section>, query: &str, needle: &str) -> String {
    if needle.is_empty() {
        return current.map(|entry| entry.title.clone()).unwrap_or_default();
    }
    if needle == "@modified" {
        "Changed here".into()
    } else {
        format!("Results for “{}”", query.trim())
    }
}

/// QML's `implicitHeight`: 420 to 640, within the island's room and the
/// screen's.
fn panel_height(surface_height: f32, margin: f32, screen_height: Option<f32>) -> f32 {
    let screen = screen_height.filter(|height| *height > 0.).unwrap_or(1080.);
    MAX_HEIGHT
        .min(surface_height - margin)
        .min(screen - SCREEN_ROOM)
        .max(MIN_HEIGHT)
}

/// A menu's place: under its anchor, kept inside the panel.
fn place(at: (f32, f32), size: (f32, f32), room: (f32, f32), margin: f32) -> (f32, f32) {
    (
        at.0.min(room.0 - size.0 - margin),
        at.1.min(room.1 - size.1 - margin),
    )
}

/// The color picker's place: under its anchor, or above it when it
/// doesn't fit below.
fn place_color(at: (f32, f32), size: (f32, f32), room: (f32, f32), t: &Theme) -> (f32, f32) {
    let margin = f32::from(t.space_medium);
    let x = at.0.min(room.0 - size.0 - margin);
    let y = if at.1 + size.1 > room.1 - margin {
        margin.max(at.1 - size.1 - f32::from(t.control_height) - f32::from(t.space_small))
    } else {
        at.1
    };
    (x, y)
}

// ---------------------------------------------------------------------------
// The rows and pages other files draw: Option and ColorPopover (U16), Bento,
// About and Bubbles (U17).

/// An option row as the menus' owner: what `Panel.qml` read from
/// `popupOwner`.
struct OptionOwner(Entity<OptionView>);

impl PopupOwner for OptionOwner {
    fn choices(&self, cx: &App) -> Vec<MenuChoice> {
        self.0
            .read(cx)
            .choices(cx)
            .into_iter()
            .map(|choice| MenuChoice {
                value: choice.value,
                label: choice.label,
                detail: choice.detail,
                icon: choice.icon,
                colors: choice.colors,
            })
            .collect()
    }

    fn is_picked(&self, value: &str, cx: &App) -> bool {
        self.0.read(cx).is_picked(value, cx)
    }

    fn pick(&self, value: &str, _window: &mut Window, cx: &mut App) {
        self.0.update(cx, |option, cx| option.pick(value, cx));
    }

    fn multiple(&self, cx: &App) -> bool {
        self.0.read(cx).multiple()
    }

    fn searchable(&self, cx: &App) -> bool {
        self.0.read(cx).searchable(cx)
    }

    fn custom(&self, cx: &App) -> bool {
        self.0.read(cx).custom(cx)
    }

    fn filtered(&self, cx: &App) -> bool {
        self.0.read(cx).filtered(cx)
    }

    fn searched(&self, text: &str, _window: &mut Window, cx: &mut App) {
        self.0.update(cx, |option, cx| option.searched(text, cx));
    }

    fn value(&self, cx: &App) -> Value {
        self.0.read(cx).value().clone()
    }

    fn send_now(&self, value: Value, _window: &mut Window, cx: &mut App) {
        self.0.update(cx, |option, cx| option.send_now(value, cx));
    }

    fn send_soon(&self, value: Value, _window: &mut Window, cx: &mut App) {
        self.0.update(cx, |option, cx| option.send_soon(value, cx));
    }
}

/// An option as the daemon sent it, for [`OptionView`], which reads the
/// JSON itself. A path the state lacks reads as a group heading.
fn raw_field(state: Option<&Value>, path: &str) -> Value {
    state
        .and_then(|state| state.get("sections"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|section| section.get("fields").and_then(Value::as_array))
        .flatten()
        .find(|field| field.get("path").and_then(Value::as_str) == Some(path))
        .cloned()
        .unwrap_or_else(|| serde_json::json!({ "path": path, "kind": "group" }))
}

/// The pages Panel.qml's Loaders build while they show.
#[derive(Default)]
struct Pages {
    bento: Option<Entity<Bento>>,
    about: Option<Entity<About>>,
    bubbles: Option<Entity<Bubbles>>,
}

// ---------------------------------------------------------------------------
// The view.

/// A section another module offers for its page: `module/id`, and the
/// view to build.
#[derive(Clone, Debug)]
struct Offer {
    key: String,
    module: String,
    view: String,
}

/// A view another module offers as a "section" of its page, built.
struct Hosted {
    view: AnyMochiView,
    given: Value,
}

pub(crate) struct Panel {
    init: ViewInit,
    /// The open section's id.
    section: String,
    /// The option pointed at, by path; lit for a moment.
    option: String,
    query: String,
    editing: bool,
    /// The editor closes once the daemon took what it saved: it saw the
    /// section's text, and then it went.
    editor_seen: bool,
    editor_was: bool,
    editor: Option<Entity<Editor>>,
    search: Entity<TextField>,
    skeleton: Entity<Skeleton>,
    focus: FocusHandle,
    focused: bool,
    /// "Click again to undo them all", for 3 s.
    armed: bool,
    disarm: Option<Task<()>>,
    lit: Option<Task<()>>,
    hovered: Option<String>,
    body: ScrollHandle,
    /// The option to scroll into view once the page is laid out.
    reveal: bool,
    /// The pointed option's index among the page's children.
    pointed_at: Option<usize>,
    offered: HashMap<String, Hosted>,
    watched: HashSet<String>,
    /// The panel's place in the window, for the menus.
    bounds: Rc<Cell<Bounds<Pixels>>>,
    // The menus.
    popup: Option<Popup>,
    menu_search: Entity<Entry>,
    menu_query: String,
    font_search: Entity<Entry>,
    font_query: String,
    fonts: Rc<Vec<SharedString>>,
    zone_picker: Option<(Entity<ZonePicker>, Subscription)>,
    /// One row per option shown, by path.
    options: HashMap<String, (Entity<OptionView>, Subscription)>,
    /// The color picker, while a color option has it open.
    color: Option<(Entity<ColorPopover>, Subscription)>,
    pages: Pages,
    color_size: Measure,
    _subscriptions: Vec<Subscription>,
}

impl Panel {
    fn go(&mut self, id: &str, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !id.is_empty() {
            self.section = id.to_owned();
        }
        self.option = path.to_owned();
        self.set_query("", cx);
        self.editing = false;
        self.editor = None;
        self.close_popup(cx);
        self.body.set_offset(point(px(0.), px(0.)));
        self.reveal = !path.is_empty();
        self.lit = (!path.is_empty()).then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(POINTED).await;
                let _ = this.update(cx, |this, cx| {
                    this.option.clear();
                    cx.notify();
                });
            })
        });
        // What had the keyboard may go with the page: Escape still closes.
        if self.focused && !self.search.focus_handle(cx).is_focused(window) {
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }

    fn set_query(&mut self, query: &str, cx: &mut Context<Self>) {
        self.query = query.to_owned();
        if self.search.read(cx).text() != query {
            let query = query.to_owned();
            self.search
                .update(cx, |search, cx| search.set_text(query, cx));
        }
    }

    /// Escape closes what's on top: a menu, the editor, the search, then
    /// the panel.
    fn back(&mut self, cx: &mut Context<Self>) {
        if self.popup.is_some() {
            self.close_popup(cx);
        } else if self.editing {
            self.editing = false;
            self.editor = None;
        } else if !self.query.is_empty() {
            self.set_query("", cx);
        } else {
            cx.daemon().event(EventKind::Dismiss);
        }
        cx.notify();
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keys = &event.keystroke;
        if keys.key == "escape" {
            self.back(cx);
            cx.stop_propagation();
        } else if keys.key == "f" && keys.modifiers.control {
            let focus = self.search.focus_handle(cx);
            window.focus(&focus, cx);
            cx.stop_propagation();
        }
    }

    fn on_search(&mut self, event: &TextEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            TextEvent::Changed => {
                self.query = self.search.read(cx).text().to_owned();
            }
            TextEvent::Up => self.step(-1, window, cx),
            TextEvent::Down => self.step(1, window, cx),
            TextEvent::Escape => self.back(cx),
            TextEvent::Submit => {
                let settings = Settings::read(cx);
                let blocks = layout(&settings, &self.section, &needle(&self.query));
                if let Some(first) = blocks.first() {
                    let path = first.paths.first().cloned().unwrap_or_default();
                    self.go(&first.section.clone(), &path, window, cx);
                }
            }
        }
        cx.notify();
    }

    /// Up and Down in the search box move through the sidebar.
    fn step(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        let settings = Settings::read(cx);
        let needle = needle(&self.query);
        let blocks = layout(&settings, &self.section, &needle);
        let rows = sidebar(&settings, &blocks, &needle);
        let at = current(&settings, &self.section)
            .map(|entry| entry.id.clone())
            .unwrap_or_default();
        let Some(next) = step(&rows, &at, by) else {
            return;
        };
        if needle.is_empty() {
            self.go(&next, "", window, cx);
        } else {
            self.section = next;
        }
    }

    fn toggle_module(id: &str, on: bool, cx: &App) {
        let settings = Settings::read(cx);
        let list = toggled(&settings.enabled, id, on);
        let json = Value::from(list).to_string();
        cx.daemon()
            .command("settings", "set", ["config.modules".to_owned(), json]);
    }

    fn edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let settings = Settings::read(cx);
        let Some(entry) = current(&settings, &self.section) else {
            return;
        };
        let path = entry.path.clone();
        self.editor_seen = false;
        self.editing = true;
        cx.daemon().command("settings", "text", [path.clone()]);
        let sent = settings.editor.clone();
        let editor = cx.new(|cx| Editor::new(path, sent.as_ref(), window, cx));
        let events = cx.subscribe(&editor, |this, _, event: &EditorEvent, cx| match event {
            EditorEvent::Closed => {
                this.editing = false;
                this.editor = None;
                cx.notify();
            }
        });
        self._subscriptions.push(events);
        self.editor = Some(editor);
        cx.notify();
    }

    /// The editor closes once the daemon took what it saved, and hears
    /// what the module sent and what's wrong meanwhile.
    fn sync_editor(&mut self, settings: &Settings, cx: &mut Context<Self>) {
        let present = settings.editor.is_some();
        if present != self.editor_was {
            self.editor_was = present;
            if present {
                self.editor_seen = true;
            } else if self.editing && self.editor_seen && settings.error.is_none() {
                self.editing = false;
                self.editor = None;
            }
        }
        if let Some(editor) = &self.editor {
            let path = current(settings, &self.section)
                .map(|entry| entry.path.clone())
                .unwrap_or_default();
            let error = settings.error_for(&path).to_owned();
            let sent = settings.editor.clone();
            editor.update(cx, |editor, cx| {
                editor.set_sent(sent.as_ref(), cx);
                editor.set_error(error, cx);
            });
        }
    }

    // The rows.

    /// The row for the option at `path`, made on first use and handed the
    /// daemon's field, the search prefix, the error and the highlight.
    #[allow(clippy::too_many_arguments)]
    fn option_row(
        &mut self,
        path: &str,
        field: Value,
        prefix: &str,
        error: &str,
        highlighted: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<OptionView> {
        let row = match self.options.get(path) {
            Some((row, _)) => {
                row.update(cx, |row, cx| row.set_field(field, cx));
                row.clone()
            }
            None => {
                let row = cx.new(|cx| OptionView::new(field, window, cx));
                let events =
                    cx.subscribe_in(&row, window, |this, row, event, window, cx| match event {
                        OptionEvent::Popup { kind, anchor } => {
                            this.popup_for(kind, row.clone(), *anchor, window, cx)
                        }
                        OptionEvent::PopupFrom {
                            kind,
                            owner,
                            anchor,
                        } => this.popup_for(kind, owner.clone(), *anchor, window, cx),
                        OptionEvent::EditToml => this.edit(window, cx),
                    });
                self.options.insert(path.to_owned(), (row.clone(), events));
                row
            }
        };
        row.update(cx, |row, cx| {
            row.set_prefix(prefix.to_owned(), cx);
            row.set_error(error.to_owned(), cx);
            row.set_highlighted(highlighted, cx);
        });
        row
    }

    /// QML's `onPopup` and `onPopupFrom`: a row asks for a menu.
    fn popup_for(
        &mut self,
        kind: &str,
        owner: Entity<OptionView>,
        anchor: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(kind) = PopupKind::parse(kind) else {
            return;
        };
        let popup = Popup {
            kind,
            owner: Rc::new(OptionOwner(owner)),
            anchor,
        };
        self.open_popup(popup, window, cx);
    }

    /// Builds Bento, About and Bubbles while their page shows and nothing
    /// is searched, as `Panel.qml`'s Loaders did, and drops them after.
    fn sync_pages(
        &mut self,
        entry: Option<&Section>,
        searching: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = entry.map(|entry| entry.id.as_str()).unwrap_or_default();
        let bento_page = !searching && entry.is_some_and(|entry| entry.group == "bento");
        match (&self.pages.bento, bento_page) {
            (Some(bento), true) => bento.update(cx, |bento, cx| bento.set_page(id, cx)),
            (None, true) => {
                let body = self.body.clone();
                let bento = cx.new(|cx| Bento::new(id, body, window, cx));
                cx.subscribe_in(&bento, window, |this, _, Go(section), window, cx| {
                    this.go(section, "", window, cx);
                })
                .detach();
                self.pages.bento = Some(bento);
            }
            (_, false) => self.pages.bento = None,
        }
        if !searching && id == "about" {
            if self.pages.about.is_none() {
                self.pages.about = Some(cx.new(About::new));
            }
        } else {
            self.pages.about = None;
        }
        if !searching && id == "bubbles" {
            if self.pages.bubbles.is_none() {
                self.pages.bubbles = Some(cx.new(Bubbles::new));
            }
        } else {
            self.pages.bubbles = None;
        }
    }

    // The menus.

    fn open_popup(&mut self, popup: Popup, window: &mut Window, cx: &mut Context<Self>) {
        self.close_popup(cx);
        match popup.kind {
            PopupKind::Choice => {
                let searchable = popup.owner.searchable(cx);
                let custom = popup.owner.custom(cx);
                self.menu_search.update(cx, |entry, cx| {
                    entry.clear(cx);
                    entry.set_placeholder(
                        if custom {
                            "Search, or type one…"
                        } else {
                            "Search…"
                        },
                        cx,
                    );
                });
                if searchable {
                    let focus = self.menu_search.focus_handle(cx);
                    window.focus(&focus, cx);
                }
            }
            PopupKind::Zones => {
                let settings = Settings::read(cx);
                let zones = zones_of(&settings.timezones);
                let picker = cx.new(|cx| {
                    let mut picker = ZonePicker::new(window, cx);
                    picker.set_zones(zones, cx);
                    picker.set_custom(true, cx);
                    picker.set_field_color(cx.theme().highlight, cx);
                    picker.set_titles(
                        Titles {
                            chosen: "Chosen".into(),
                            suggested: String::new(),
                            all: "Every zone, west to east".into(),
                        },
                        cx,
                    );
                    picker
                });
                picker.update(cx, |picker, cx| picker.focus_search(window, cx));
                let events = cx.subscribe_in(&picker, window, |this, _, event, window, cx| {
                    let Some(popup) = this.popup.clone() else {
                        return;
                    };
                    match event {
                        ZonePickerEvent::Picked(value) => {
                            popup.owner.pick(value, window, cx);
                            if !popup.owner.multiple(cx) {
                                this.close_popup(cx);
                            }
                        }
                        ZonePickerEvent::Closed => this.close_popup(cx),
                    }
                    cx.notify();
                });
                self.zone_picker = Some((picker, events));
            }
            PopupKind::Font => {
                self.font_search.update(cx, |entry, cx| entry.clear(cx));
                let focus = self.font_search.focus_handle(cx);
                window.focus(&focus, cx);
            }
            PopupKind::Color => {
                let value = color_of(&popup.owner.value(cx));
                let popover = cx.new(|cx| ColorPopover::new(&value, window, cx));
                let owner = popup.owner.clone();
                let picked =
                    cx.subscribe_in(&popover, window, move |_, _, Picked(value), window, cx| {
                        owner.send_soon(Value::String(value.clone()), window, cx);
                    });
                self.color = Some((popover, picked));
            }
        }
        self.menu_query.clear();
        self.font_query.clear();
        self.popup = Some(popup);
        cx.notify();
    }

    fn close_popup(&mut self, cx: &mut Context<Self>) {
        if self.popup.take().is_some() {
            self.zone_picker = None;
            self.color = None;
            cx.notify();
        }
    }

    fn on_menu_search(&mut self, event: &EntryEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(popup) = self.popup.clone() else {
            return;
        };
        match event {
            EntryEvent::Edited(text) => {
                self.menu_query = text.clone();
                // A search that asks someone, like the weather's places.
                popup.owner.searched(text, window, cx);
            }
            EntryEvent::Accepted(text) => {
                let all = popup.owner.choices(cx);
                let first = match typed_offer(popup.owner.custom(cx), &self.menu_query, &all) {
                    Some(_) => Some(text.trim().to_owned()),
                    None => shown_choices(&all, &self.menu_query, popup.owner.filtered(cx))
                        .first()
                        .map(|choice| choice.value.clone()),
                };
                let Some(first) = first else {
                    return;
                };
                popup.owner.pick(&first, window, cx);
                // A list picks several, maybe from the same search: the
                // menu and the search stay.
                if !popup.owner.multiple(cx) {
                    self.close_popup(cx);
                }
            }
        }
        cx.notify();
    }

    fn on_font_search(&mut self, event: &EntryEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            EntryEvent::Edited(text) => self.font_query = text.clone(),
            EntryEvent::Accepted(_) => {
                if let Some(first) = self.fonts.first().cloned() {
                    self.pick_font(first.as_ref(), window, cx);
                }
            }
        }
        cx.notify();
    }

    fn pick_font(&mut self, family: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(popup) = self.popup.clone() {
            popup
                .owner
                .send_now(Value::String(family.to_owned()), window, cx);
        }
        self.close_popup(cx);
    }

    fn pick_choice(&mut self, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(popup) = self.popup.clone() else {
            return;
        };
        popup.owner.pick(value, window, cx);
        if !popup.owner.multiple(cx) {
            self.close_popup(cx);
        }
        cx.notify();
    }

    // Offered sections.

    /// The views the open module's page offers as a "section": those with
    /// `place: "bottom"` go under its options, the others above them.
    fn offered(
        &self,
        entry: Option<&Section>,
        searching: bool,
        cx: &App,
    ) -> (Vec<Offer>, Vec<Offer>) {
        let Some(module) = entry.and_then(|entry| entry.module.as_deref()) else {
            return (Vec::new(), Vec::new());
        };
        if searching {
            return (Vec::new(), Vec::new());
        }
        let mut above = Vec::new();
        let mut below = Vec::new();
        for offer in cx.daemon().offered(MODULE, "section") {
            if offer.module != module {
                continue;
            }
            let key = format!("{}/{}", offer.module, offer.id);
            let item = Offer {
                key,
                module: offer.module.clone(),
                view: offer.view.clone(),
            };
            if offer.options.get("place").and_then(Value::as_str) == Some("bottom") {
                below.push(item);
            } else {
                above.push(item);
            }
        }
        (above, below)
    }

    /// Builds the offered views that show, hands the others their module's
    /// state when it changed, and drops what went.
    fn sync_offered(&mut self, wanted: &[Offer], window: &mut Window, cx: &mut Context<Self>) {
        self.offered
            .retain(|key, _| wanted.iter().any(|offer| offer.key == *key));
        for Offer { key, module, view } in wanted {
            if self.watched.insert(module.clone()) {
                Daemon::watch_state(module, cx);
            }
            let given = cx.daemon().state(module).cloned().unwrap_or_default();
            match self.offered.get_mut(key) {
                Some(hosted) => {
                    if hosted.given != given {
                        hosted.view.set_payload(&given, window, cx);
                        hosted.given = given;
                    }
                }
                None => {
                    let init = ViewInit {
                        module: module.clone().into(),
                        view: view.clone().into(),
                        slot: Slot::Section,
                        output: self.init.output.clone(),
                        window: self.init.window.clone(),
                    };
                    let built = build_view(module, view, &given, init, window, cx);
                    self.offered
                        .insert(key.clone(), Hosted { view: built, given });
                }
            }
        }
    }

    /// Scrolls the pointed option into view, once the page is laid out.
    fn reveal(&mut self, cx: &mut Context<Self>) {
        self.reveal = false;
        let Some(index) = self.pointed_at else {
            return;
        };
        let Some(item) = self.body.bounds_for_item(index) else {
            return;
        };
        let t = cx.theme();
        let view = self.body.bounds();
        let scrolled = -f32::from(self.body.offset().y);
        let top = f32::from(item.top() - view.top()) + scrolled;
        let bottom = top + f32::from(item.size.height);
        let height = f32::from(view.size.height);
        if top < scrolled || bottom > scrolled + height {
            let max = f32::from(self.body.max_offset().y).max(0.);
            let to = (top - f32::from(t.space_huge)).clamp(0., max);
            self.body.set_offset(point(px(0.), px(-to)));
            cx.notify();
        }
    }
}

/// A color option's value for the picker: black when it has none yet.
fn color_of(value: &Value) -> String {
    match value {
        Value::String(value) => value.clone(),
        _ => "#000000".to_owned(), // design: a value to edit, not a color to draw
    }
}

/// The settings' time zones for the picker, `None` while they're read.
fn zones_of(value: &Value) -> Option<Vec<Zone>> {
    match value {
        Value::Array(_) => Some(payload(value)),
        _ => None,
    }
}

impl MochiView for Panel {
    fn new(value: &Value, init: ViewInit, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Daemon::watch_state(MODULE, cx);
        Daemon::watch_session(cx);
        let payload: Payload = payload(value);
        let search = cx.new(|cx| {
            let mut field = TextField::new(cx);
            field.set_placeholder("Search settings", cx);
            field
        });
        let search_events = cx.subscribe_in(&search, window, |this, _, event, window, cx| {
            this.on_search(event, window, cx)
        });
        let menu_search = cx.new(|cx| {
            let mut entry = Entry::new(window, cx);
            entry.set_live(true);
            entry
        });
        let menu_events = cx.subscribe_in(&menu_search, window, |this, _, event, window, cx| {
            this.on_menu_search(event, window, cx)
        });
        let font_search = cx.new(|cx| {
            let mut entry = Entry::new(window, cx);
            entry.set_live(true);
            entry.set_color(cx.theme().highlight, cx);
            entry
        });
        let font_events = cx.subscribe_in(&font_search, window, |this, _, event, window, cx| {
            this.on_font_search(event, window, cx)
        });
        let mut panel = Self {
            init,
            section: String::new(),
            option: String::new(),
            query: String::new(),
            editing: false,
            editor_seen: false,
            editor_was: false,
            editor: None,
            search,
            skeleton: cx.new(Skeleton::new),
            focus: cx.focus_handle(),
            focused: false,
            armed: false,
            disarm: None,
            lit: None,
            hovered: None,
            body: ScrollHandle::new(),
            reveal: false,
            pointed_at: None,
            offered: HashMap::new(),
            watched: HashSet::new(),
            bounds: Rc::new(Cell::new(Bounds::default())),
            popup: None,
            menu_search,
            menu_query: String::new(),
            font_search,
            font_query: String::new(),
            fonts: Rc::new(Vec::new()),
            zone_picker: None,
            options: HashMap::new(),
            color: None,
            pages: Pages::default(),
            color_size: Measure::default(),
            _subscriptions: vec![search_events, menu_events, font_events],
        };
        panel.go(&payload.section, &payload.option, window, cx);
        panel
    }

    fn set_payload(&mut self, value: &Value, window: &mut Window, cx: &mut Context<Self>) {
        let payload: Payload = payload(value);
        self.go(&payload.section, &payload.option, window, cx);
    }
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Once it is in the island, so the keys reach the search.
        if !self.focused {
            self.focused = true;
            let focus = self.search.focus_handle(cx);
            window.focus(&focus, cx);
        }
        let t = cx.theme().clone();
        let settings = Settings::read(cx);
        self.sync_editor(&settings, cx);
        let loading = settings.sections.is_empty();
        self.skeleton
            .update(cx, |skeleton, cx| skeleton.set_loading(loading, cx));

        let needle = needle(&self.query);
        let searching = !needle.is_empty();
        let blocks = layout(&settings, &self.section, &needle);
        let rows = sidebar(&settings, &blocks, &needle);
        let entry = current(&settings, &self.section).cloned();
        let (above, below) = self.offered(entry.as_ref(), searching, cx);
        let wanted: Vec<_> = above.iter().chain(&below).cloned().collect();
        self.sync_offered(&wanted, window, cx);

        let screen = self
            .init
            .output
            .as_ref()
            .and_then(|output| Outputs::display(output, cx))
            .map(|display| f32::from(display.bounds().size.height));
        let height = panel_height(f32::from(t.surface_height), f32::from(t.margin), screen);

        let side = self.side(&settings, &rows, entry.as_ref(), window, cx);
        let content = self.content(
            &settings,
            &blocks,
            entry.as_ref(),
            searching,
            &above,
            &below,
            window,
            cx,
        );

        if self.reveal {
            cx.on_next_frame(window, |this, _, cx| this.reveal(cx));
        }

        let bounds = self.bounds.clone();
        let mut root = div()
            .id("settings-panel")
            .key_context("SettingsPanel")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .relative()
            .w(px(WIDTH))
            .h(px(height))
            .flex()
            .child(
                canvas(move |at, _, _| bounds.set(at), |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            )
            .child(edge_light("settings-edge").radius(f32::from(t.radius_surface)))
            .child(side)
            .child(div().flex_none().w(px(1.)).my(t.space_medium).bg(t.raised))
            .child(content);
        if settings.previewing {
            root = root.child(self.tried(&t, cx));
        }
        if let Some(popup) = self.popup.clone() {
            root = root.children(self.menus(&popup, height, window, cx));
        }
        root
    }
}

impl Panel {
    /// The sidebar: the search, the sections, and "Undo all changes".
    fn side(
        &mut self,
        settings: &Settings,
        rows: &[SideRow],
        entry: Option<&Section>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = cx.theme().clone();
        let focused = self.search.focus_handle(cx).is_focused(window);
        let search = div()
            .flex_none()
            .mx(t.space_medium)
            .mt(t.space_medium)
            .h(t.control_height + t.space_tiny)
            .rounded_full()
            .bg(t.surface)
            .when(focused, |el| el.border_1().border_color(t.raised))
            .flex()
            .items_center()
            .child(
                div().flex_none().ml(t.space_medium).child(
                    symbol("search")
                        .size(f32::from(t.text_title))
                        .color(t.muted),
                ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .ml(t.space_small)
                    .mr(t.space_medium)
                    .overflow_hidden()
                    .child(self.search.clone()),
            );

        let selected = entry.map(|entry| entry.id.clone()).unwrap_or_default();
        let list_rows: Vec<AnyElement> = rows
            .iter()
            .map(|row| match row {
                SideRow::Heading(title) => t
                    .text(*title)
                    .flex_none()
                    .h(t.text_caption + t.space_medium * 2.)
                    .flex()
                    .items_end()
                    .pb(t.space_tiny)
                    .pl(t.space_small)
                    .text_size(t.text_caption)
                    .text_color(t.muted)
                    .font_weight(t.weight_label)
                    .into_any_element(),
                SideRow::Section(id) => {
                    let Some(section) = settings.section(id) else {
                        return div().into_any_element();
                    };
                    self.side_row(section, *id == selected, cx)
                }
            })
            .collect();
        let list = scroll_area("settings-sidebar")
            .flex_1()
            .min_h_0()
            .mx(t.space_small)
            .mt(t.space_small)
            .fade_color(t.background)
            .children(list_rows);

        let undo = settings.changes.then(|| {
            let armed = self.armed;
            div()
                .flex_none()
                .mx(t.space_medium)
                .mt(t.space_small)
                .mb(t.space_medium)
                .child(
                    button("settings-undo")
                        .w_full()
                        .text(if armed {
                            "Click again to undo them all"
                        } else {
                            "Undo all changes"
                        })
                        .icon("undo")
                        .tone(if armed { Tone::Danger } else { Tone::Ghost })
                        .on_click(cx.listener(|this, _, _, cx| {
                            if this.armed {
                                this.armed = false;
                                this.disarm = None;
                                cx.daemon()
                                    .command("settings", "discard", Vec::<String>::new());
                            } else {
                                this.armed = true;
                                this.disarm = Some(cx.spawn(async move |this, cx| {
                                    cx.background_executor().timer(DISARM).await;
                                    let _ = this.update(cx, |this, cx| {
                                        this.armed = false;
                                        cx.notify();
                                    });
                                }));
                            }
                            cx.notify();
                        })),
                )
        });

        div()
            .flex_none()
            .w(px(SIDEBAR))
            .h_full()
            .flex()
            .flex_col()
            .child(search)
            .child(list)
            .when_some(undo, |el, undo| el.child(undo))
            .when(!settings.changes, |el| {
                el.child(div().flex_none().h(t.space_small))
            })
            .into_any_element()
    }

    fn side_row(&self, section: &Section, selected: bool, cx: &mut Context<Self>) -> AnyElement {
        let t = cx.theme().clone();
        let id = section.id.clone();
        let hovered = self.hovered.as_deref() == Some(id.as_str());
        let off = section.off();
        let fill: Hsla = if selected {
            t.raised
        } else if hovered {
            t.surface
        } else {
            t.surface.opacity(0.)
        };
        let row_id = SharedString::from(format!("settings-side-{id}"));
        div()
            .id(row_id.clone())
            .flex_none()
            .w_full()
            .h(t.control_height + t.space_tiny)
            .rounded(t.radius_field)
            .flex()
            .items_center()
            .cursor_pointer()
            .on_hover(cx.listener({
                let id = id.clone();
                move |this, hovered: &bool, _, cx| {
                    if *hovered {
                        this.hovered = Some(id.clone());
                    } else if this.hovered.as_deref() == Some(id.as_str()) {
                        this.hovered = None;
                    }
                    cx.notify();
                }
            }))
            .on_click(cx.listener({
                let id = id.clone();
                move |this, _, window, cx| this.go(&id, "", window, cx)
            }))
            .child(
                div()
                    .flex_none()
                    .ml(t.space_small)
                    .opacity(if off { 0.5 } else { 1. })
                    .child(
                        symbol(section.icon.clone())
                            .size(f32::from(t.text_title) + 2.) // design: Panel.qml's icon, a little over the title size
                            .color(if selected { t.foreground } else { t.muted }),
                    ),
            )
            .child(
                t.text(section.title.clone())
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis()
                    .mx(t.space_small)
                    .text_color(if off { t.muted } else { t.foreground })
                    .font_weight(if selected {
                        t.weight_label
                    } else {
                        t.weight_body
                    }),
            )
            // Something in it was changed here.
            .when(section_modified(section), |el| {
                el.child(
                    div()
                        .flex_none()
                        .mr(t.space_medium)
                        .size(px(DOT))
                        .rounded_full()
                        .bg(t.accent),
                )
            })
            .transition(
                SharedString::from(format!("settings-side-fill-{id}")),
                fill,
                t.fast,
                ease::linear,
                |el, fill| el.bg(fill),
            )
            .into_any_element()
    }

    /// The open section, or what a search found.
    #[allow(clippy::too_many_arguments)]
    fn content(
        &mut self,
        settings: &Settings,
        blocks: &[Block],
        entry: Option<&Section>,
        searching: bool,
        above: &[Offer],
        below: &[Offer],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = cx.theme().clone();
        let header = self.header(settings, entry, searching, cx);
        let about = about_text(entry, searching, blocks.is_empty());
        let bottom = if settings.previewing {
            t.control_height + t.space_small * 2. + t.space_medium * 2.
        } else {
            t.space_medium
        };
        let editing = self.editing && !searching && entry.is_some();
        let main = div()
            .relative()
            .flex_1()
            .min_h_0()
            .mt(t.space_medium)
            .mb(bottom)
            .mx(t.space_small);
        let main = match (&self.editor, editing) {
            (Some(editor), true) => {
                main.child(div().size_full().px(t.space_small).child(editor.clone()))
            }
            _ => {
                let page = self.page(settings, blocks, entry, searching, above, below, window, cx);
                main.child(
                    scroll_area("settings-body")
                        .track(&self.body)
                        .size_full()
                        .fade_color(t.background)
                        .children(page),
                )
                .child(div().absolute().inset_0().child(self.skeleton.clone()))
            }
        };
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .child(header)
            .when(!about.is_empty(), |el| {
                el.child(
                    t.text(about)
                        .flex_none()
                        .mx(t.space_large)
                        .mt(t.space_small)
                        .whitespace_normal()
                        .text_size(t.text_caption)
                        .text_color(t.muted),
                )
            })
            .child(main)
            .into_any_element()
    }

    /// The section's icon and title, its switches, and its buttons.
    fn header(
        &self,
        settings: &Settings,
        entry: Option<&Section>,
        searching: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = cx.theme().clone();
        let needle = needle(&self.query);
        let bento_page = entry.is_some_and(|entry| entry.group == "bento");
        let about_page = entry.is_some_and(|entry| entry.id == "about");
        let module = entry.and_then(|entry| entry.module.clone());
        let icon = if searching {
            "search".to_owned()
        } else {
            entry.map(|entry| entry.icon.clone()).unwrap_or_default()
        };
        let mut title_row = div()
            .flex()
            .items_center()
            .gap(t.space_small)
            .child(
                symbol(icon)
                    .size(f32::from(t.text_headline))
                    .color(t.foreground),
            )
            .child(
                t.text(header_title(entry, &self.query, &needle))
                    .text_size(t.text_headline)
                    .font_weight(t.weight_title),
            );
        // A module's own switch.
        if let (false, Some(module)) = (searching, module.clone()) {
            let on = entry.is_some_and(|entry| entry.enabled == Some(true));
            title_row = title_row.child(
                switch("settings-module-switch", on)
                    .disabled(settings.fixed_modules)
                    .on_toggle(move |checked, _, cx| Self::toggle_module(&module, checked, cx)),
            );
        }
        // Whether Bento is on, on its pages.
        if !searching && bento_page {
            let on = settings
                .field(BENTO_CONSENT)
                .is_some_and(|field| field.value == Value::Bool(true));
            title_row = title_row.child(switch("settings-bento-switch", on).on_toggle(
                |checked, _, cx| {
                    cx.daemon().command(
                        "settings",
                        "set",
                        [BENTO_CONSENT, if checked { "true" } else { "false" }],
                    );
                },
            ));
        }

        let mut buttons = div().flex().items_center().gap(t.space_small);
        if !searching && module.as_deref() == Some("tour") {
            buttons = buttons.child(
                button("settings-tour")
                    .text("Take the tour")
                    .icon("tour")
                    .tone(Tone::Accent)
                    .on_click(|_, _, cx| {
                        cx.daemon().command("tour", "start", Vec::<String>::new());
                    }),
            );
        }
        // The editor of the desktop's widgets, or the lock screen's, which
        // takes the screen: the settings close.
        let target = match module.as_deref() {
            Some("widgets") => "edit",
            Some("lock") => "edit-lock",
            _ => "",
        };
        if !searching && !target.is_empty() {
            let enabled = entry.is_some_and(|entry| entry.enabled == Some(true))
                && cx.daemon().has_module("widgets");
            buttons = buttons.child(
                button("settings-arrange")
                    .text(if target == "edit-lock" {
                        "Arrange the lock screen"
                    } else {
                        "Arrange widgets"
                    })
                    .icon("dashboard_customize")
                    .tone(Tone::Accent)
                    .disabled(!enabled)
                    .on_click(move |_, _, cx| {
                        cx.daemon()
                            .command("settings", "close", Vec::<String>::new());
                        cx.daemon().command("widgets", target, ["on"]);
                    }),
            );
        }
        if let Some(entry) =
            entry.filter(|entry| !searching && !bento_page && section_modified(entry))
        {
            let path = entry.path.clone();
            buttons = buttons.child(
                button("settings-reset")
                    .text("Reset")
                    .icon("restart_alt")
                    .tone(Tone::Ghost)
                    .on_click(move |_, _, cx| {
                        cx.daemon().command("settings", "reset", [path.clone()]);
                    }),
            );
        }
        if entry.is_some_and(|entry| entry.id != "modules")
            && !searching
            && !bento_page
            && !about_page
        {
            let editing = self.editing;
            buttons = buttons.child(
                button("settings-toml")
                    .text(if editing { "Options" } else { "TOML" })
                    .icon(if editing { "tune" } else { "code" })
                    .tone(if editing { Tone::Neutral } else { Tone::Ghost })
                    .on_click(cx.listener(|this, _, window, cx| {
                        if this.editing {
                            this.editing = false;
                            this.editor = None;
                            cx.notify();
                        } else {
                            this.edit(window, cx);
                        }
                    })),
            );
        }
        if !bento_page && !about_page {
            buttons = buttons.child(
                copy_button("settings-copy")
                    .formats(vec![
                        CopyFormat::new("Copy as Nix", "nix"),
                        CopyFormat::new("Copy as TOML", "toml"),
                    ])
                    .down(true)
                    .on_copy(|format, _, cx| {
                        cx.daemon().command(MODULE, "copy", [format]);
                    }),
            );
        }

        div()
            .flex_none()
            .mx(t.space_large)
            .mt(t.space_medium)
            .h(t.control_height + t.space_tiny)
            .flex()
            .items_center()
            .justify_between()
            .child(title_row)
            .child(buttons)
            .into_any_element()
    }

    /// The page: every part a direct child of the scroll area, so the
    /// option pointed at can be scrolled to by index.
    #[allow(clippy::too_many_arguments)]
    fn page(
        &mut self,
        settings: &Settings,
        blocks: &[Block],
        entry: Option<&Section>,
        searching: bool,
        above: &[Offer],
        below: &[Offer],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let t = cx.theme().clone();
        let bento_page = entry.is_some_and(|entry| entry.group == "bento");
        let about_page = entry.is_some_and(|entry| entry.id == "about");
        let id = entry.map(|entry| entry.id.as_str()).unwrap_or_default();
        // Parts spaced `space_large`, each a run of rows spaced 2.
        let mut parts: Vec<Vec<AnyElement>> = Vec::new();
        let mut pointed: Option<(usize, usize)> = None;

        self.sync_pages(entry, searching, window, cx);
        if let Some(bento) = self.pages.bento.clone() {
            parts.push(vec![div().w_full().child(bento).into_any_element()]);
        }
        if let Some(about) = self.pages.about.clone() {
            parts.push(vec![div().w_full().child(about).into_any_element()]);
        }
        if let Some(bubbles) = self.pages.bubbles.clone() {
            parts.push(vec![div().w_full().child(bubbles).into_any_element()]);
        }
        for Offer { key, .. } in above {
            if let Some(hosted) = self.offered.get(key) {
                parts.push(vec![
                    div().w_full().child(hosted.view.view()).into_any_element(),
                ]);
            }
        }

        // The Modules page: a switch per module.
        if !searching && id == "modules" {
            let mut rows = Vec::new();
            if settings.fixed_modules {
                rows.push(
                    t.text("mochid runs with --modules, which decides what runs.")
                        .pl(t.space_medium)
                        .whitespace_normal()
                        .text_size(t.text_caption)
                        .text_color(t.muted)
                        .into_any_element(),
                );
            }
            let error = settings.error_for("config.modules");
            if !error.is_empty() {
                rows.push(
                    t.text(error.to_owned())
                        .pl(t.space_medium)
                        .whitespace_normal()
                        .text_size(t.text_caption)
                        .text_color(t.danger)
                        .into_any_element(),
                );
            }
            for module in &settings.modules {
                let id = module.id.clone();
                let title = if module.title.is_empty() {
                    module.id.clone()
                } else {
                    module.title.clone()
                };
                rows.push(
                    list_row(SharedString::from(format!("settings-module-{id}")))
                        .w_full()
                        .h(t.row_height)
                        .flat(true)
                        .leading_size(26.) // design: Panel.qml's module icon
                        .icon(module.icon.clone())
                        .title(title)
                        .when(module.plugin, |row| row.subtitle("Plugin"))
                        .on_click(cx.listener({
                            let id = id.clone();
                            move |this, _, window, cx| this.go(&id, "", window, cx)
                        }))
                        .trailing(
                            switch(
                                SharedString::from(format!("settings-module-on-{id}")),
                                module.enabled,
                            )
                            .disabled(settings.fixed_modules)
                            .on_toggle(move |checked, _, cx| Self::toggle_module(&id, checked, cx)),
                        )
                        .into_any_element(),
                );
            }
            parts.push(rows);
        }

        if let Some(entry) = entry.filter(|entry| {
            !searching
                && entry.id != "modules"
                && entry.fields.is_empty()
                && !bento_page
                && !about_page
        }) {
            let _ = entry;
            parts.push(vec![
                t.text("Nothing to set here.")
                    .pl(t.space_medium)
                    .text_color(t.muted)
                    .into_any_element(),
            ]);
        }

        let state = cx.daemon().state(MODULE).cloned();
        let mut shown = HashSet::new();
        for block in blocks {
            if block.paths.is_empty() {
                continue;
            }
            let section = settings.section(&block.section);
            let mut rows = Vec::new();
            // While searching, which section the options are in.
            if searching {
                let target = block.section.clone();
                rows.push(
                    div()
                        .id(SharedString::from(format!(
                            "settings-found-{}",
                            block.section
                        )))
                        .w_full()
                        .h(t.control_height)
                        .flex()
                        .items_center()
                        .gap(t.space_small)
                        .pl(t.space_medium)
                        .cursor_pointer()
                        .on_click(
                            cx.listener(move |this, _, window, cx| {
                                this.go(&target, "", window, cx)
                            }),
                        )
                        .child(
                            symbol(section.map(|s| s.icon.clone()).unwrap_or_default())
                                .size(f32::from(t.text_body))
                                .color(t.muted),
                        )
                        .child(
                            t.text(section.map(|s| s.title.clone()).unwrap_or_default())
                                .text_size(t.text_caption)
                                .text_color(t.muted)
                                .font_weight(t.weight_label),
                        )
                        .into_any_element(),
                );
            }
            for path in &block.paths {
                let field = raw_field(state.as_ref(), path);
                shown.insert(path.clone());
                let highlighted = !self.option.is_empty() && self.option == *path;
                if highlighted {
                    pointed = Some((parts.len(), rows.len()));
                }
                let prefix = if searching {
                    prefix(settings, path)
                } else {
                    String::new()
                };
                rows.push(
                    div()
                        .w_full()
                        .child(self.option_row(
                            path,
                            field,
                            &prefix,
                            settings.error_for(path),
                            highlighted,
                            window,
                            cx,
                        ))
                        .into_any_element(),
                );
            }
            parts.push(rows);
        }
        // Rows that went with the page or the search let go of their state.
        self.options.retain(|path, _| shown.contains(path));

        // A module's credit and other sections offered with
        // `place: "bottom"`, under its options.
        for Offer { key, .. } in below {
            if let Some(hosted) = self.offered.get(key) {
                parts.push(vec![
                    div().w_full().child(hosted.view.view()).into_any_element(),
                ]);
            }
        }

        let mut children = Vec::new();
        self.pointed_at = None;
        for (index, part) in parts.into_iter().enumerate() {
            for (row, element) in part.into_iter().enumerate() {
                if pointed == Some((index, row)) {
                    self.pointed_at = Some(children.len());
                }
                let gap = if row > 0 {
                    px(2.) // design: Panel.qml's spacing between rows
                } else if index > 0 {
                    t.space_large
                } else {
                    px(0.)
                };
                children.push(
                    div()
                        .flex_none()
                        .w_full()
                        .pt(gap)
                        .child(element)
                        .into_any_element(),
                );
            }
        }
        children
    }

    /// What something else is trying, like `mochi ipc settings preview`:
    /// kept as changes, or dropped.
    fn tried(&self, t: &Theme, _cx: &mut Context<Self>) -> AnyElement {
        div()
            .absolute()
            .left(px(SIDEBAR + 1.) + t.space_large)
            .right(t.space_large)
            .bottom(t.space_medium)
            .h(t.control_height + t.space_small * 2.)
            .rounded(t.radius_field)
            .bg(t.surface)
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .ml(t.space_medium)
                    .flex()
                    .items_center()
                    .gap(t.space_small)
                    .child(
                        symbol("visibility")
                            .size(f32::from(t.text_title))
                            .color(t.accent),
                    )
                    .child(t.text("Trying changes. They apply, but aren't kept.")),
            )
            .child(
                div()
                    .mr(t.space_small)
                    .flex()
                    .items_center()
                    .gap(t.space_small)
                    .child(
                        button("settings-drop")
                            .text("Drop")
                            .tone(Tone::Ghost)
                            .on_click(|_, _, cx| {
                                cx.daemon()
                                    .command("settings", "drop", Vec::<String>::new())
                            }),
                    )
                    .child(
                        button("settings-keep")
                            .text("Keep")
                            .icon("check")
                            .tone(Tone::Accent)
                            .on_click(|_, _, cx| {
                                cx.daemon()
                                    .command("settings", "keep", Vec::<String>::new())
                            }),
                    ),
            )
            .into_any_element()
    }

    /// The open menu, over a layer that closes it on a click beside it.
    fn menus(
        &mut self,
        popup: &Popup,
        height: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let t = cx.theme().clone();
        let origin = self.bounds.get().origin;
        let at = (
            f32::from(popup.anchor.left() - origin.x),
            f32::from(popup.anchor.bottom() - origin.y) + f32::from(t.space_tiny),
        );
        let room = (WIDTH, height);
        let margin = f32::from(t.space_medium);
        let catcher = div()
            .id("settings-menu-catcher")
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.close_popup(cx)),
            )
            .into_any_element();
        let menu = match popup.kind {
            PopupKind::Choice => self.choice_menu(popup, at, room, margin, cx),
            PopupKind::Zones => {
                let (x, y) = place(at, ZONES_SIZE, room, margin);
                let chosen = chosen_zones(popup, cx);
                let picker = self.zone_picker.as_ref().map(|(picker, _)| picker.clone());
                if let Some(picker) = &picker {
                    picker.update(cx, |picker, cx| picker.set_chosen(chosen, cx));
                }
                div()
                    .id("settings-zones")
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .w(px(ZONES_SIZE.0))
                    .h(px(ZONES_SIZE.1))
                    .p(t.space_tiny)
                    .rounded(t.radius_field)
                    .bg(t.raised)
                    .occlude()
                    .when_some(picker, |el, picker| el.child(picker))
                    .into_any_element()
            }
            PopupKind::Font => self.font_menu(popup, at, room, margin, cx),
            PopupKind::Color => {
                let size = self.color_size.get().map_or((0., 0.), |size| {
                    (f32::from(size.width), f32::from(size.height))
                });
                let (x, y) = place_color(at, size, room, &t);
                let value = color_of(&popup.owner.value(cx));
                let popover = self.color.as_ref().map(|(popover, _)| popover.clone());
                if let Some(popover) = &popover {
                    popover.update(cx, |popover, cx| popover.set_value(&value, window, cx));
                }
                div()
                    .id("settings-color")
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .occlude()
                    .child(measured(
                        div()
                            .flex_none()
                            .when_some(popover, |el, popover| el.child(popover)),
                        &self.color_size,
                    ))
                    .into_any_element()
            }
        };
        vec![catcher, menu]
    }

    fn choice_menu(
        &mut self,
        popup: &Popup,
        at: (f32, f32),
        room: (f32, f32),
        margin: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = cx.theme().clone();
        let owner = popup.owner.clone();
        let searching = owner.searchable(cx);
        let all = owner.choices(cx);
        let shown = shown_choices(&all, &self.menu_query, owner.filtered(cx));
        let typed = typed_offer(owner.custom(cx), &self.menu_query, &all);
        let mut items: Vec<MenuChoice> = Vec::new();
        if let Some(typed) = &typed {
            items.push(MenuChoice {
                icon: "add".into(),
                ..MenuChoice::new(typed.clone(), format!("Use “{typed}”"))
            });
        }
        items.extend(shown.iter().cloned());

        let control = f32::from(t.control_height);
        let tiny = f32::from(t.space_tiny);
        let rows_height: f32 = if items.is_empty() {
            control
        } else {
            items
                .iter()
                .map(|item| {
                    if item.detail.is_empty() {
                        control
                    } else {
                        DETAIL_ROW
                    }
                })
                .sum()
        };
        let width = if searching {
            SEARCH_CHOICE_WIDTH
        } else {
            CHOICE_WIDTH
        };
        let search_height = if searching { control + tiny } else { 0. };
        let height = (rows_height + search_height + tiny * 2.).min(CHOICE_MAX_HEIGHT);
        let (x, y) = place(at, (width, height), room, margin);

        let rows: Vec<AnyElement> = items
            .iter()
            .enumerate()
            .map(|(index, item)| {
                let picked = owner.is_picked(&item.value, cx);
                let value = item.value.clone();
                div()
                    .id(("settings-choice", index))
                    .flex_none()
                    .relative()
                    .w_full()
                    .h(px(if item.detail.is_empty() {
                        control
                    } else {
                        DETAIL_ROW
                    }))
                    .rounded(t.radius_control)
                    .hover(|style| style.bg(t.highlight))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.pick_choice(&value, window, cx);
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .ml(t.space_medium)
                            .mr(t.space_huge)
                            .flex()
                            .items_center()
                            .gap(t.space_small)
                            // A preset's colors, overlapping a little.
                            .when(!item.colors.is_empty(), |el| {
                                el.child(div().flex_none().flex().children(
                                    item.colors.iter().enumerate().map(|(i, color)| {
                                        let fill = mochi_ui_kit::theme::parse_color(color)
                                            .map(Hsla::from)
                                            .unwrap_or(t.muted);
                                        div()
                                            .when(i > 0, |el| el.ml(px(-4.))) // design: Panel.qml's swatch overlap
                                            .size(px(SWATCH))
                                            .rounded_full()
                                            .bg(fill)
                                            .border_1()
                                            .border_color(t.highlight)
                                    }),
                                ))
                            })
                            .when(!item.icon.is_empty(), |el| {
                                el.child(symbol(item.icon.clone()).size(MENU_ICON).color(t.muted))
                            })
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        t.text(item.label.clone())
                                            .overflow_hidden()
                                            .text_ellipsis()
                                            .font_weight(if picked {
                                                t.weight_title
                                            } else {
                                                t.weight_body
                                            }),
                                    )
                                    .when(!item.detail.is_empty(), |el| {
                                        el.child(
                                            t.text(item.detail.clone())
                                                .overflow_hidden()
                                                .text_ellipsis()
                                                .text_size(t.text_caption)
                                                .text_color(t.muted),
                                        )
                                    }),
                            ),
                    )
                    .when(picked, |el| {
                        el.child(
                            div()
                                .absolute()
                                .right(t.space_small)
                                .top_0()
                                .bottom_0()
                                .flex()
                                .items_center()
                                .child(
                                    symbol("check").size(f32::from(t.text_body)).color(t.accent),
                                ),
                        )
                    })
                    .into_any_element()
            })
            .collect();
        let empty = items.is_empty().then(|| {
            t.text(if all.is_empty() {
                "Nothing to pick from right now"
            } else {
                "No match"
            })
            .flex_none()
            .w_full()
            .h(t.control_height)
            .flex()
            .items_center()
            .justify_center()
            .text_size(t.text_caption)
            .text_color(t.muted)
        });

        div()
            .id("settings-choices")
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(width))
            .h(px(height))
            .p(t.space_tiny)
            .rounded(t.radius_field)
            .bg(t.raised)
            .occlude()
            .flex()
            .flex_col()
            .gap(t.space_tiny)
            .when(searching, |el| {
                el.child(div().flex_none().w_full().child(self.menu_search.clone()))
            })
            .child(
                scroll_area("settings-choice-list")
                    .flex_1()
                    .min_h_0()
                    .fade_color(t.raised)
                    .children(rows)
                    .when_some(empty, |el, empty| el.child(empty)),
            )
            .into_any_element()
    }

    fn font_menu(
        &mut self,
        popup: &Popup,
        at: (f32, f32),
        room: (f32, f32),
        margin: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = cx.theme().clone();
        let found = Fonts::search(&self.font_query, cx);
        let count = Fonts::families(cx).len();
        let found_any = !found.is_empty();
        // The default first, while nothing is typed.
        let mut list: Vec<SharedString> = Vec::new();
        if self.font_query.is_empty() {
            list.push(SharedString::default());
        }
        list.extend(found);
        self.fonts = Rc::new(list.clone());
        self.font_search.update(cx, |entry, cx| {
            entry.set_placeholder(format!("Search {count} fonts"), cx)
        });
        let picked = match popup.owner.value(cx) {
            Value::String(value) => value,
            _ => String::new(),
        };
        let (x, y) = place(at, FONTS_SIZE, room, margin);
        let rows = uniform_list(
            "settings-fonts",
            list.len(),
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                let t = cx.theme().clone();
                range
                    .filter_map(|index| {
                        let family = this.fonts.get(index)?.clone();
                        let shown = if family.is_empty() {
                            SharedString::from("Default")
                        } else {
                            family.clone()
                        };
                        let face = if family.is_empty() {
                            t.font_family.clone()
                        } else {
                            family.clone()
                        };
                        let is_picked = picked == family.as_ref();
                        Some(
                            div()
                                .id(("settings-font", index))
                                .relative()
                                .w_full()
                                .h(t.control_height)
                                .rounded(t.radius_control)
                                .hover(|style| style.bg(t.highlight))
                                .cursor_pointer()
                                .flex()
                                .items_center()
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.pick_font(family.as_ref(), window, cx);
                                }))
                                .child(
                                    t.text(shown)
                                        .flex_1()
                                        .min_w_0()
                                        .ml(t.space_medium)
                                        .mr(t.space_huge)
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .font_family(face),
                                )
                                .when(is_picked, |el| {
                                    el.child(
                                        div()
                                            .absolute()
                                            .right(t.space_small)
                                            .top_0()
                                            .bottom_0()
                                            .flex()
                                            .items_center()
                                            .child(
                                                symbol("check")
                                                    .size(f32::from(t.text_body))
                                                    .color(t.accent),
                                            ),
                                    )
                                })
                                .into_any_element(),
                        )
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .flex_1()
        .min_h_0();
        div()
            .id("settings-font-menu")
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(FONTS_SIZE.0))
            .h(px(FONTS_SIZE.1))
            .p(t.space_tiny)
            .rounded(t.radius_field)
            .bg(t.raised)
            .occlude()
            .flex()
            .flex_col()
            .gap(t.space_tiny)
            .child(div().flex_none().w_full().child(self.font_search.clone()))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(rows)
                    .when(!found_any, |el| {
                        el.child(
                            div()
                                .absolute()
                                .inset_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(t.text("No font by that name").text_color(t.muted)),
                        )
                    }),
            )
            .into_any_element()
    }
}

/// The zones checked in the picker: a list's values, or the one value.
fn chosen_zones(popup: &Popup, cx: &App) -> Vec<String> {
    let value = popup.owner.value(cx);
    let text = |value: &Value| match value {
        Value::String(text) => text.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    };
    if popup.owner.multiple(cx) {
        value
            .as_array()
            .map(|values| values.iter().map(text).collect())
            .unwrap_or_default()
    } else {
        vec![text(&value)]
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Panel>(MODULE, "Panel");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::shared::tests::state;

    fn settings() -> Settings {
        payload(&state())
    }

    /// The tour's Settings step (`modules/settings/src/tour.rs`) and what
    /// `settings open` sends (`modules/settings/src/lib.rs`, `payload`).
    #[test]
    fn the_payload_parses() {
        let tour: Payload = payload(&json!({ "section": "themes", "option": "" }));
        assert_eq!(tour.section, "themes");
        assert_eq!(tour.option, "");
        let opened: Payload = payload(&json!({
            "output": "DP-1",
            "section": "osd",
            "option": "config.module.osd.timeout_ms"
        }));
        assert_eq!(opened.section, "osd");
        assert_eq!(opened.option, "config.module.osd.timeout_ms");
        assert_eq!(payload::<Payload>(&Value::Null), Payload::default());
    }

    #[test]
    fn the_open_section_falls_back_to_the_first() {
        let settings = settings();
        assert_eq!(
            current(&settings, "osd").map(|s| s.id.as_str()),
            Some("osd")
        );
        assert_eq!(
            current(&settings, "nope").map(|s| s.id.as_str()),
            Some("themes")
        );
        assert_eq!(
            current(&settings, "").map(|s| s.id.as_str()),
            Some("themes")
        );
        assert!(current(&Settings::default(), "osd").is_none());
    }

    #[test]
    fn a_section_is_modified_by_its_own_changes_but_not_the_modules_list() {
        let settings = settings();
        assert!(section_modified(
            settings.section("themes").expect("themes")
        ));
        assert!(section_modified(settings.section("osd").expect("osd")));
        assert!(!section_modified(
            settings.section("modules").expect("modules")
        ));
        assert!(!section_modified(settings.section("about").expect("about")));
    }

    #[test]
    fn a_nested_option_has_its_groups_title_as_prefix() {
        let settings = settings();
        assert_eq!(prefix(&settings, "config.module.osd.show.volume"), "Show");
        assert_eq!(prefix(&settings, "config.module.osd.timeout_ms"), "");
        assert_eq!(prefix(&settings, "nodots"), "");
    }

    #[test]
    fn without_a_search_the_layout_is_the_open_section() {
        let settings = settings();
        assert_eq!(
            layout(&settings, "osd", ""),
            vec![Block {
                section: "osd".into(),
                paths: vec![
                    "config.module.osd.timeout_ms".into(),
                    "config.module.osd.show".into(),
                    "config.module.osd.show.volume".into(),
                ],
            }]
        );
        // The pages that draw their own content list no options.
        for own in ["modules", "about", "bento"] {
            assert_eq!(layout(&settings, own, "")[0].paths, Vec::<String>::new());
        }
        assert!(layout(&Settings::default(), "", "").is_empty());
    }

    #[test]
    fn a_search_finds_options_by_every_word() {
        let settings = settings();
        // The words may come from the title, the description, the path,
        // the group's title or the section's title.
        assert_eq!(
            layout(&settings, "themes", &needle("  Notice  STAYS ")),
            vec![Block {
                section: "osd".into(),
                paths: vec!["config.module.osd.timeout_ms".into()],
            }]
        );
        assert_eq!(
            layout(&settings, "themes", "show volume")[0].paths,
            ["config.module.osd.show.volume"]
        );
        // A section's title lists all its options, groups too.
        assert_eq!(layout(&settings, "themes", "osd")[0].paths.len(), 3);
        // Never the Modules section.
        assert!(layout(&settings, "themes", "modules").is_empty());
        assert!(layout(&settings, "themes", "zzz").is_empty());
    }

    #[test]
    fn modified_lists_what_was_changed_here() {
        let settings = settings();
        let blocks = layout(&settings, "themes", "@modified");
        assert_eq!(
            blocks,
            vec![
                Block {
                    section: "themes".into(),
                    paths: vec!["theme.colors.accent".into()],
                },
                Block {
                    section: "osd".into(),
                    paths: vec!["config.module.osd.timeout_ms".into()],
                },
            ]
        );
    }

    #[test]
    fn the_sidebar_groups_sections_under_headings() {
        let settings = settings();
        let blocks = layout(&settings, "themes", "");
        let section = |id: &str| SideRow::Section(id.into());
        assert_eq!(
            sidebar(&settings, &blocks, ""),
            vec![
                SideRow::Heading("Appearance"),
                section("themes"),
                SideRow::Heading("Shell"),
                section("modules"),
                SideRow::Heading("Modules"),
                section("osd"),
                section("weather"),
                SideRow::Heading("Bento"),
                section("bento"),
                SideRow::Heading("Mochi"),
                section("about"),
            ]
        );
        // While searching, only the sections with a match.
        let blocks = layout(&settings, "themes", "@modified");
        assert_eq!(
            sidebar(&settings, &blocks, "@modified"),
            vec![
                SideRow::Heading("Appearance"),
                section("themes"),
                SideRow::Heading("Modules"),
                section("osd"),
            ]
        );
    }

    #[test]
    fn up_and_down_wrap_around_the_sidebar() {
        let settings = settings();
        let rows = sidebar(&settings, &layout(&settings, "themes", ""), "");
        assert_eq!(step(&rows, "themes", 1).as_deref(), Some("modules"));
        assert_eq!(step(&rows, "themes", -1).as_deref(), Some("about"));
        assert_eq!(step(&rows, "about", 1).as_deref(), Some("themes"));
        // Not in the sidebar: from before the first, as `indexOf` gives -1.
        assert_eq!(step(&rows, "gone", 1).as_deref(), Some("themes"));
        assert_eq!(step(&[], "themes", 1), None);
    }

    #[test]
    fn turning_a_module_on_or_off_rewrites_the_list() {
        let enabled = vec!["osd".to_owned(), "media".to_owned()];
        assert_eq!(toggled(&enabled, "osd", false), ["media"]);
        assert_eq!(toggled(&enabled, "osd", true), ["media", "osd"]);
        assert_eq!(toggled(&enabled, "clock", true), ["osd", "media", "clock"]);
        assert_eq!(
            Value::from(toggled(&enabled, "media", false)).to_string(),
            r#"["osd"]"#
        );
    }

    #[test]
    fn a_menu_narrows_to_its_search_and_offers_what_is_typed() {
        let all = vec![
            MenuChoice::new("firefox", "Firefox"),
            MenuChoice {
                detail: "Terminal".into(),
                ..MenuChoice::new("foot", "Foot")
            },
        ];
        assert_eq!(shown_choices(&all, "", true).len(), 2);
        assert_eq!(shown_choices(&all, " FIRE ", true)[0].value, "firefox");
        assert_eq!(shown_choices(&all, "terminal", true)[0].value, "foot");
        assert!(shown_choices(&all, "zzz", true).is_empty());
        // A place search isn't narrowed: Open-Meteo answers it.
        assert_eq!(shown_choices(&all, "zzz", false).len(), 2);
        assert_eq!(typed_offer(true, " kitty ", &all).as_deref(), Some("kitty"));
        assert_eq!(typed_offer(true, "foot", &all), None);
        assert_eq!(typed_offer(true, "  ", &all), None);
        assert_eq!(typed_offer(false, "kitty", &all), None);
    }

    #[test]
    fn the_header_and_the_line_under_it() {
        let settings = settings();
        let osd = settings.section("osd");
        let weather = settings.section("weather");
        assert_eq!(header_title(osd, "", ""), "OSD");
        assert_eq!(
            header_title(osd, " volume ", "volume"),
            "Results for “volume”"
        );
        assert_eq!(header_title(osd, "@modified", "@modified"), "Changed here");
        assert_eq!(about_text(osd, false, false), "Shows volume.");
        assert_eq!(
            about_text(weather, false, false),
            "Forecasts. It's off: its options apply once it's on."
        );
        assert_eq!(about_text(osd, true, true), "Nothing matches.");
        assert_eq!(about_text(osd, true, false), "");
    }

    #[test]
    fn the_panel_fits_the_island_and_the_screen() {
        // A 720 pixel screen leaves 500.
        assert_eq!(panel_height(900., 6., Some(720.)), 500.);
        // Never over 640, nor under 420.
        assert_eq!(panel_height(900., 6., Some(1440.)), 640.);
        assert_eq!(panel_height(900., 6., Some(480.)), 420.);
        // The island's room.
        assert_eq!(panel_height(560., 6., Some(1440.)), 554.);
        // An unknown screen counts as 1080.
        assert_eq!(panel_height(900., 6., None), 640.);
    }

    #[test]
    fn menus_stay_inside_the_panel() {
        assert_eq!(
            place((100., 50.), (220., 200.), (960., 500.), 12.),
            (100., 50.)
        );
        assert_eq!(
            place((900., 400.), (220., 200.), (960., 500.), 12.),
            (728., 288.)
        );
    }

    #[test]
    fn time_zones_wait_for_the_module() {
        assert_eq!(zones_of(&Value::Null), None);
        assert_eq!(
            zones_of(
                &json!([{ "value": "Asia/Tokyo", "label": "Tokyo, Asia", "detail": "UTC+9" }])
            ),
            Some(vec![Zone::new("Asia/Tokyo", "Tokyo, Asia", "UTC+9")])
        );
    }

    #[test]
    fn an_option_row_gets_its_field_as_the_daemon_sent_it() {
        let state = state();
        let field = raw_field(Some(&state), "config.module.osd.timeout_ms");
        assert_eq!(field["value"], json!(2500));
        assert_eq!(field["kind"], json!("int"));
        assert_eq!(
            raw_field(Some(&state), "config.module.osd.gone"),
            json!({ "path": "config.module.osd.gone", "kind": "group" })
        );
        assert_eq!(raw_field(None, "a")["kind"], json!("group"));
    }
}
