//! `Drawer.qml`: while arranging, a panel down the left side of the screen,
//! or the right when the island sits on the left, opened from the island's
//! notice. Three tabs: Add, every look of every widget the running modules
//! offer, each with a preview, to drag onto the desktop or click into the
//! first free spot; On desktop, the widgets placed, to open their settings
//! or remove them; and Layouts, arrangements saved under a name. Copy and
//! Done at the bottom. The panel slides away while a widget is dragged out
//! of it.
//!
//! A helper of `Desktop`, not a view the daemon names: the desktop makes an
//! `Entity<Drawer>` while arranging (the QML `Loader`), hands it a [`Host`]
//! with what it needs from the desktop, and lays it over the whole screen.
//! The drawer reads the widgets module's state itself. The layout types
//! here (`Layout`, `Entry`, `Placed`, ...) are shared with `settings.rs`.

// Nothing calls these until `desktop.rs` (U18) hosts the drawer; the merge
// drops this.
#![allow(dead_code)]

use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;
use std::time::Instant;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, FocusHandle, Hsla, InteractiveElement as _,
    IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    ParentElement as _, Pixels, Point, Render, SharedString, Size, StatefulInteractiveElement as _,
    Styled as _, Subscription, Window, div, px, relative, size,
};
use mochi_ui_kit::button::{Tone, action_button, copy_button};
use mochi_ui_kit::edge_light::edge_light;
use mochi_ui_kit::list_row::list_row;
use mochi_ui_kit::scroll::scroll_area;
use mochi_ui_kit::segmented::{SegmentOption, segmented};
use mochi_ui_kit::small::{panel_header, section_label};
use mochi_ui_kit::switch::switch_row;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::text_field::{TextEvent, TextField};
use mochi_ui_kit::theme::{Area, LINE_HEIGHT};
use mochi_ui_kit::{
    ActiveTheme as _, Daemon, DaemonExt as _, Registry, Theme, TransitionExt as _, Value, ease,
    payload,
};
use serde::Deserialize;

use crate::MODULE;

// The widgets module's state, as `Desktop.qml` reads `Daemon.state("widgets")`.

/// The widgets module's state: what's placed, what may be added, the saved
/// layouts, and where arranging happens.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub(crate) struct Layout {
    /// The grid's cell in pixels; 16 when missing.
    pub(crate) grid: Option<f32>,
    pub(crate) editing: bool,
    pub(crate) drawer: bool,
    /// The monitor being arranged on.
    pub(crate) output: Option<String>,
    pub(crate) selected: Option<String>,
    pub(crate) error: Option<String>,
    pub(crate) widgets: Vec<Placed>,
    pub(crate) catalog: Vec<Entry>,
    /// "desktop" or "lock".
    pub(crate) target: Option<String>,
    /// The system's time zones while arranging, for ZonePicker.
    pub(crate) timezones: Option<Value>,
    pub(crate) layouts: Vec<Saved>,
    /// The saved layout shown on the monitor being arranged on.
    pub(crate) layout: Option<String>,
    pub(crate) here: Here,
    pub(crate) screens: Vec<ScreenEntry>,
    #[serde(rename = "layoutError")]
    pub(crate) layout_error: Option<String>,
}

impl Layout {
    pub(crate) fn cell(&self) -> f32 {
        self.grid.filter(|grid| *grid > 0.).unwrap_or(16.)
    }

    /// Whether arranging happens on `output` (`Desktop.qml`'s `editing`).
    pub(crate) fn editing_on(&self, output: &str) -> bool {
        self.editing && self.output.as_deref() == Some(output)
    }

    /// Arranging the lock screen's widgets on `output`.
    pub(crate) fn lock_screen_on(&self, output: &str) -> bool {
        self.editing_on(output) && self.target.as_deref() == Some("lock")
    }
}

/// A widget placed on a monitor.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub(crate) struct Placed {
    pub(crate) id: String,
    pub(crate) module: String,
    pub(crate) widget: String,
    pub(crate) variant: Option<String>,
    #[serde(rename = "variantTitle")]
    pub(crate) variant_title: Option<String>,
    pub(crate) output: String,
    pub(crate) anchor: Option<String>,
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) width: f64,
    pub(crate) height: f64,
    pub(crate) settings: serde_json::Map<String, Value>,
    /// None while its module isn't running.
    pub(crate) view: Option<String>,
    pub(crate) title: Option<String>,
    pub(crate) icon: Option<String>,
    pub(crate) required: bool,
}

impl Placed {
    pub(crate) fn running(&self) -> bool {
        self.view.is_some()
    }

    /// "Clock · Analog", or the title, or the widget's id.
    pub(crate) fn full_title(&self) -> String {
        let title = self.title.clone().unwrap_or_else(|| self.widget.clone());
        match self.variant_title.as_deref() {
            Some(variant) if !variant.is_empty() => format!("{title} · {variant}"),
            _ => title,
        }
    }
}

/// A widget a module offers, from the catalog.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub(crate) struct Entry {
    pub(crate) module: String,
    pub(crate) widget: String,
    pub(crate) title: String,
    pub(crate) icon: Option<String>,
    pub(crate) view: String,
    pub(crate) category: String,
    pub(crate) description: String,
    pub(crate) size: [f32; 2],
    pub(crate) frame: Option<bool>,
    pub(crate) settings: Vec<Setting>,
    pub(crate) variants: Vec<Variant>,
    pub(crate) required: bool,
}

/// One of a widget's looks.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub(crate) struct Variant {
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) description: String,
    pub(crate) view: String,
    pub(crate) size: Option<[f32; 2]>,
    pub(crate) frame: Option<bool>,
    /// The settings this look uses; all of them when None.
    pub(crate) settings: Option<Vec<String>>,
    pub(crate) defaults: serde_json::Map<String, Value>,
}

/// One of a widget's settings.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub(crate) struct Setting {
    pub(crate) name: String,
    /// "string", "int", "float", "bool" or "choice".
    pub(crate) kind: String,
    pub(crate) choices: Vec<String>,
    pub(crate) default: Value,
    pub(crate) description: Option<String>,
    /// Where its values come from, like "timezone".
    pub(crate) source: Option<String>,
}

/// A layout saved under a name.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub(crate) struct Saved {
    pub(crate) name: String,
    pub(crate) count: u32,
    /// Where `[[show]]` entries show it, in words.
    pub(crate) places: Vec<String>,
    pub(crate) rules: Vec<Rule>,
}

/// A `[[show]]` entry: a monitor, a workspace of it, or both None for
/// everywhere.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub(crate) struct Rule {
    pub(crate) output: Option<String>,
    pub(crate) workspace: Option<String>,
}

/// What the monitor being arranged on shows.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub(crate) struct Here {
    pub(crate) workspace: Option<String>,
    /// Where the saved layout shown here is shown; None for widgets.toml's own.
    pub(crate) place: Option<String>,
    pub(crate) scope: Option<String>,
}

/// A monitor with its workspaces, for Apply to.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub(crate) struct ScreenEntry {
    pub(crate) name: String,
    pub(crate) workspace: Option<String>,
    pub(crate) workspaces: Vec<String>,
}

/// Sets the desktop's `selected` widget.
pub(crate) type OnSelect = Rc<dyn Fn(SharedString, &mut Window, &mut App)>;
/// Gives the keyboard back to the desktop.
pub(crate) type OnKeys = Rc<dyn Fn(&mut Window, &mut App)>;

/// What the drawer and the settings card need from the `Desktop` that
/// hosts them: its output and size, and its `selected` widget, which both
/// change.
#[derive(Clone)]
pub(crate) struct Host {
    /// This monitor's name.
    pub(crate) output: SharedString,
    /// The desktop's size; the window's when zero.
    pub(crate) size: Size<Pixels>,
    /// The widget whose settings are open, or empty.
    pub(crate) selected: SharedString,
    /// Sets the desktop's `selected`.
    pub(crate) select: OnSelect,
    /// Gives the keyboard back to the desktop (`takeKeys`).
    pub(crate) take_keys: OnKeys,
}

impl std::fmt::Debug for Host {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Host")
            .field("output", &self.output)
            .field("size", &self.size)
            .field("selected", &self.selected)
            .finish_non_exhaustive()
    }
}

impl Host {
    pub(crate) fn new(output: impl Into<SharedString>) -> Self {
        Self {
            output: output.into(),
            size: Size::default(),
            selected: SharedString::default(),
            select: Rc::new(|_, _, _| {}),
            take_keys: Rc::new(|_, _| {}),
        }
    }

    /// The desktop's size, or the window's before the host says.
    pub(crate) fn size(&self, window: &Window) -> Size<Pixels> {
        if self.size.width > px(0.) && self.size.height > px(0.) {
            self.size
        } else {
            window.viewport_size()
        }
    }
}

/// JavaScript's `Math.round`: halves go up.
pub(crate) fn js_round(value: f64) -> f64 {
    (value + 0.5).floor()
}

// Stand-ins for `Place.js` (U18's `place.rs`); the merge points these at
// `crate::place`.

/// `Place.snap`: to the nearest cell.
pub(crate) fn snap(value: f64, cell: f64) -> f64 {
    js_round(value / cell) * cell
}

/// `Place.factors`: how far across and down an anchor's point is.
pub(crate) fn factors(anchor: &str) -> (f64, f64) {
    let across = if anchor.ends_with("left") {
        0.
    } else if anchor.ends_with("right") {
        1.
    } else {
        0.5
    };
    let down = if anchor.starts_with("top") {
        0.
    } else if anchor.starts_with("bottom") {
        1.
    } else {
        0.5
    };
    (across, down)
}

/// An anchor and offsets in cells, as the `add` and `move` actions take them.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Spot {
    pub(crate) anchor: String,
    pub(crate) x: i64,
    pub(crate) y: i64,
}

/// `Place.place`: the anchor and offsets for a widget whose top-left corner
/// is at `x`, `y`: the anchor of the third of the screen its middle is in.
#[allow(clippy::too_many_arguments)]
pub(crate) fn place(x: f64, y: f64, w: f64, h: f64, cell: f64, width: f64, height: f64) -> Spot {
    let middle_x = x + w / 2.;
    let middle_y = y + h / 2.;
    let across = if middle_x < width / 3. {
        "left"
    } else if middle_x > width * 2. / 3. {
        "right"
    } else {
        ""
    };
    let down = if middle_y < height / 3. {
        "top"
    } else if middle_y > height * 2. / 3. {
        "bottom"
    } else {
        ""
    };
    let anchor = match (down, across) {
        ("", "") => "center".to_owned(),
        ("", across) => across.to_owned(),
        (down, "") => down.to_owned(),
        (down, across) => format!("{down}-{across}"),
    };
    let (fx, fy) = factors(&anchor);
    Spot {
        x: js_round((x - fx * (width - w)) / cell) as i64,
        y: js_round((y - fy * (height - h)) / cell) as i64,
        anchor,
    }
}

// The drawer's own logic, as plain functions.

/// One look of one widget: a variant, or the widget itself.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Look {
    pub(crate) entry: Entry,
    pub(crate) variant: Option<Variant>,
    /// What `add` takes: `widget` or `widget:variant`.
    pub(crate) key: String,
    /// `module/widget/variant`, to count the placed ones.
    pub(crate) count: String,
    pub(crate) title: String,
    pub(crate) description: String,
    pub(crate) category: String,
}

impl Look {
    /// Its size in cells: the look's, else the widget's.
    pub(crate) fn size(&self) -> [f32; 2] {
        self.variant
            .as_ref()
            .and_then(|variant| variant.size)
            .unwrap_or(self.entry.size)
    }
}

/// Every look of every widget, in catalog order.
pub(crate) fn looks(catalog: &[Entry]) -> Vec<Look> {
    let mut all = Vec::new();
    for entry in catalog {
        let variants: Vec<Option<&Variant>> = if entry.variants.is_empty() {
            vec![None]
        } else {
            entry.variants.iter().map(Some).collect()
        };
        for variant in variants {
            // "Digital" under Clock, "Now playing · Wavy" under Media.
            let plain =
                variant.is_none() || entry.title.to_lowercase() == entry.category.to_lowercase();
            let title = match variant {
                Some(variant) if !plain => format!("{} · {}", entry.title, variant.title),
                Some(variant) => variant.title.clone(),
                None => entry.title.clone(),
            };
            let description = variant
                .map(|variant| variant.description.clone())
                .filter(|text| !text.is_empty())
                .unwrap_or_else(|| entry.description.clone());
            all.push(Look {
                entry: entry.clone(),
                variant: variant.cloned(),
                key: match variant {
                    Some(variant) => format!("{}:{}", entry.widget, variant.id),
                    None => entry.widget.clone(),
                },
                count: format!(
                    "{}/{}/{}",
                    entry.module,
                    entry.widget,
                    variant.map_or("", |variant| variant.id.as_str())
                ),
                title,
                description,
                category: entry.category.clone(),
            });
        }
    }
    all
}

/// The categories, sorted, each once.
pub(crate) fn categories(looks: &[Look]) -> Vec<String> {
    looks
        .iter()
        .map(|look| look.category.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// The search's words, lower case.
pub(crate) fn words(query: &str) -> Vec<String> {
    query
        .to_lowercase()
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}

/// Whether `text` has every word.
pub(crate) fn matches(words: &[String], text: &str) -> bool {
    let lower = text.to_lowercase();
    words.iter().all(|word| lower.contains(word.as_str()))
}

/// The looks shown, by category: those in `category` (all when empty) that
/// match the search, in groups named by sorted category.
pub(crate) fn groups(looks: &[Look], category: &str, words: &[String]) -> Vec<(String, Vec<Look>)> {
    let shown: Vec<&Look> = looks
        .iter()
        .filter(|look| {
            (category.is_empty() || look.category == category)
                && matches(
                    words,
                    &format!(
                        "{} {} {} {}",
                        look.title, look.description, look.category, look.entry.module
                    ),
                )
        })
        .collect();
    categories(looks)
        .into_iter()
        .map(|name| {
            let members: Vec<Look> = shown
                .iter()
                .filter(|look| look.category == name)
                .map(|look| (*look).clone())
                .collect();
            (name, members)
        })
        .filter(|(_, members)| !members.is_empty())
        .collect()
}

/// How many of each look are placed, on every monitor; a widget shown on
/// several counts once.
pub(crate) fn placed_counts(widgets: &[Placed]) -> HashMap<String, usize> {
    let mut counts = HashMap::new();
    let mut seen = HashSet::new();
    for widget in widgets {
        if !seen.insert(widget.id.as_str()) {
            continue;
        }
        let key = format!(
            "{}/{}/{}",
            widget.module,
            widget.widget,
            widget.variant.as_deref().unwrap_or("")
        );
        *counts.entry(key).or_default() += 1;
    }
    counts
}

/// Every widget placed that matches the search, `output`'s first.
pub(crate) fn placed<'a>(widgets: &'a [Placed], words: &[String], output: &str) -> Vec<&'a Placed> {
    let all: Vec<&Placed> = widgets
        .iter()
        .filter(|widget| {
            matches(
                words,
                &format!(
                    "{} {} {}",
                    widget.title.as_deref().unwrap_or(&widget.widget),
                    widget.variant_title.as_deref().unwrap_or(""),
                    widget.output
                ),
            )
        })
        .collect();
    let (here, there): (Vec<&Placed>, Vec<&Placed>) =
        all.into_iter().partition(|widget| widget.output == output);
    here.into_iter().chain(there).collect()
}

/// Where a placed widget is: "Top right, this screen", or the monitor's
/// name, and what it waits for when its module isn't running.
pub(crate) fn placed_subtitle(widget: &Placed, here: bool) -> String {
    let corner = widget.anchor.as_deref().unwrap_or("").replacen('-', " ", 1);
    let mut chars = corner.chars();
    let corner = match chars.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
        None => String::new(),
    };
    let screen = if here {
        "this screen"
    } else {
        widget.output.as_str()
    };
    let place = format!("{corner}, {screen}");
    if widget.running() {
        place
    } else {
        format!("{place}, waiting for the {} module", widget.module)
    }
}

/// A saved layout's subtitle: its count, and where it shows.
pub(crate) fn saved_subtitle(saved: &Saved, current: bool) -> String {
    let noun = if saved.count == 1 {
        "widget"
    } else {
        "widgets"
    };
    let count = format!("{} {noun}", saved.count);
    if !saved.places.is_empty() {
        format!("{count}, shown on {}", saved.places.join(", "))
    } else if current {
        format!("{count}, on the desktop")
    } else {
        count
    }
}

/// The line under the name field on the Layouts tab.
pub(crate) fn layouts_note(here: &Here, current: &str) -> String {
    if let Some(place) = here.place.as_deref().filter(|place| !place.is_empty()) {
        return format!(
            "Here: {current}, shown on {place}. Changes you make here are kept in it, wherever it shows."
        );
    }
    if current.is_empty() {
        "This arrangement has no name. Switching keeps it as Unsaved.".into()
    } else {
        format!("On the desktop: {current}. Changes you make are kept in it.")
    }
}

/// Whether a `[[show]]` entry shows a layout on `output` and `workspace`,
/// both None for everywhere.
pub(crate) fn shown_on(rules: &[Rule], output: Option<&str>, workspace: Option<&str>) -> bool {
    rules
        .iter()
        .any(|rule| rule.output.as_deref() == output && rule.workspace.as_deref() == workspace)
}

/// The workspaces to offer for a monitor: the compositor's, and the one
/// shown, which a compositor that lists none still says.
pub(crate) fn screen_workspaces(screen: &ScreenEntry) -> Vec<String> {
    let mut all = screen.workspaces.clone();
    if let Some(active) = &screen.workspace
        && !all.contains(active)
    {
        all.push(active.clone());
    }
    all
}

/// A name for a saved layout as typed: no slashes, at most 48 characters
/// (the QML field's validator and `maximumLength`).
pub(crate) fn layout_name(text: &str) -> String {
    text.chars()
        .filter(|c| *c != '/' && *c != '\\')
        .take(48)
        .collect()
}

/// The three tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tab {
    Add,
    Placed,
    Layouts,
}

impl Tab {
    fn value(self) -> &'static str {
        match self {
            Self::Add => "add",
            Self::Placed => "placed",
            Self::Layouts => "layouts",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "add" => Some(Self::Add),
            "placed" => Some(Self::Placed),
            "layouts" => Some(Self::Layouts),
            _ => None,
        }
    }

    /// `by` tabs on, round; the lock screen has no Layouts.
    pub(crate) fn step(self, by: isize, lock_screen: bool) -> Self {
        let order: &[Self] = if lock_screen {
            &[Self::Add, Self::Placed]
        } else {
            &[Self::Add, Self::Placed, Self::Layouts]
        };
        let at = order.iter().position(|tab| *tab == self).unwrap_or(0) as isize;
        let len = order.len() as isize;
        order[((at + by) % len + len) as usize % order.len()]
    }
}

/// A card pressed in the Add tab: a click if it stays, a drag once it moves.
#[derive(Debug, Clone)]
struct Press {
    look: Look,
    start: Point<Pixels>,
    dragged: bool,
}

/// How far the pointer goes before a press is a drag
/// (`Qt.styleHints.startDragDistance`).
const DRAG_DISTANCE: f32 = 10.; // design: Qt's default startDragDistance

pub(crate) struct Drawer {
    host: Host,
    layout: Layout,
    tab: Tab,
    /// The category the Add tab is narrowed to, or empty for all.
    category: String,
    /// The saved layout whose Delete waits for a second click.
    confirming: String,
    /// The saved layout whose Apply to is open.
    applying: String,
    query: String,
    search: Entity<TextField>,
    name: Entity<TextField>,
    press: Option<Press>,
    /// Where the pointer is while dragging, in the desktop's coordinates.
    at: Point<Pixels>,
    /// False until the first frame, so a drawer made already open slides in.
    made: bool,
    /// `open` at the last render, for its changes.
    was_open: bool,
    flashed_at: Option<Instant>,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl std::fmt::Debug for Drawer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Drawer")
            .field("tab", &self.tab)
            .field("category", &self.category)
            .field("query", &self.query)
            .finish_non_exhaustive()
    }
}

impl Drawer {
    pub(crate) fn new(host: Host, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Daemon::watch_state(MODULE, cx);
        let search = cx.new(TextField::new);
        let name = cx.new(|cx| {
            let mut field = TextField::new(cx);
            field.set_placeholder("A name for this screen's widgets", cx);
            field
        });
        let searched = cx.subscribe_in(&search, window, |this, field, event, window, cx| {
            match event {
                TextEvent::Changed => {
                    this.query = field.read(cx).text().to_owned();
                    cx.notify();
                }
                // Escape clears the search first, then closes the panel.
                TextEvent::Escape => {
                    if field.read(cx).text().is_empty() {
                        this.close(window, cx);
                    } else {
                        field.update(cx, |field, cx| field.set_text("", cx));
                    }
                }
                _ => {}
            }
        });
        let named = cx.subscribe_in(
            &name,
            window,
            |this, field, event, window, cx| match event {
                TextEvent::Changed => {
                    let text = field.read(cx).text().to_owned();
                    let clean = layout_name(&text);
                    if clean != text {
                        field.update(cx, |field, cx| field.set_text(clean, cx));
                    }
                    cx.notify();
                }
                TextEvent::Submit => this.save_layout(cx),
                TextEvent::Escape => this.close(window, cx),
                _ => {}
            },
        );
        let mut drawer = Self {
            host,
            layout: Layout::default(),
            tab: Tab::Add,
            category: String::new(),
            confirming: String::new(),
            applying: String::new(),
            query: String::new(),
            search,
            name,
            press: None,
            at: Point::default(),
            made: false,
            was_open: false,
            flashed_at: None,
            focus: cx.focus_handle(),
            _subscriptions: vec![searched, named],
        };
        drawer.read_state(cx);
        drawer.set_placeholder(cx);
        drawer
    }

    /// The desktop's output, size and selection, as they change.
    pub(crate) fn set_host(&mut self, host: Host, cx: &mut Context<Self>) {
        let changed = host.output != self.host.output
            || host.size != self.host.size
            || host.selected != self.host.selected;
        self.host = host;
        if changed {
            cx.notify();
        }
    }

    fn read_state(&mut self, cx: &App) {
        self.layout = payload(cx.daemon().state(MODULE).unwrap_or(&Value::Null));
    }

    fn lock_screen(&self) -> bool {
        self.layout.lock_screen_on(&self.host.output)
    }

    fn open(&self) -> bool {
        self.layout.editing_on(&self.host.output) && self.layout.drawer
    }

    fn dragging(&self) -> Option<&Look> {
        self.press
            .as_ref()
            .filter(|press| press.dragged)
            .map(|press| &press.look)
    }

    fn shown(&self) -> bool {
        self.made && self.open() && self.dragging().is_none()
    }

    fn on_right(cx: &App) -> bool {
        cx.theme().island_area == Area::Left
    }

    fn panel_width(&self, window: &Window) -> f32 {
        let width = f32::from(self.host.size(window).width);
        400_f32.min(width * 0.42) // design: Drawer.qml's panel width
    }

    /// How much of each side the panel covers, for the desktop's `screen`
    /// report: (left, right).
    pub(crate) fn covered(&self, window: &Window, cx: &App) -> (f32, f32) {
        if !self.shown() {
            return (0., 0.);
        }
        let covered = self.panel_width(window) + f32::from(cx.theme().space_medium);
        if Self::on_right(cx) {
            (0., covered)
        } else {
            (covered, 0.)
        }
    }

    fn close(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        cx.daemon().command(MODULE, "drawer", ["off"]);
    }

    /// Into the first free spot on this monitor, clear of the panel.
    fn add(&mut self, look: &Look, cx: &mut Context<Self>) {
        cx.daemon().command(
            MODULE,
            "add",
            [
                look.entry.module.clone(),
                look.key.clone(),
                self.host.output.to_string(),
            ],
        );
        self.flash(cx);
    }

    fn flash(&mut self, cx: &mut Context<Self>) {
        self.flashed_at = Some(Instant::now());
        cx.notify();
    }

    fn save_layout(&mut self, cx: &mut Context<Self>) {
        let name = self.name.read(cx).text().trim().to_owned();
        if name.is_empty() {
            return;
        }
        cx.daemon().command(MODULE, "save-layout", [name]);
        self.name.update(cx, |field, cx| field.set_text("", cx));
    }

    fn set_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.tab = tab;
        self.set_placeholder(cx);
        cx.notify();
    }

    fn set_placeholder(&mut self, cx: &mut Context<Self>) {
        let text = if self.tab == Tab::Add {
            "Search widgets"
        } else {
            "Search the widgets placed"
        };
        self.search
            .update(cx, |field, cx| field.set_placeholder(text, cx));
    }

    /// The ghost's size in pixels for the look being dragged.
    fn ghost_size(&self) -> (f64, f64) {
        let cell = f64::from(self.layout.cell());
        self.dragging().map_or((0., 0.), |look| {
            let [w, h] = look.size();
            (f64::from(w) * cell, f64::from(h) * cell)
        })
    }

    /// The ghost's top-left corner, snapped to the grid.
    fn ghost_at(&self) -> (f64, f64) {
        let cell = f64::from(self.layout.cell());
        let (w, h) = self.ghost_size();
        (
            snap(f64::from(self.at.x) - w / 2., cell),
            snap(f64::from(self.at.y) - h / 2., cell),
        )
    }

    fn pointer_moved(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(press) = &mut self.press else {
            return;
        };
        let moved = event.position - press.start;
        let distance = f32::from(moved.x).hypot(f32::from(moved.y));
        if !press.dragged && distance > DRAG_DISTANCE {
            press.dragged = true;
            window.blur(cx);
            (self.host.select)(SharedString::default(), window, cx);
        }
        if press.dragged {
            self.at = event.position;
            cx.notify();
        }
    }

    /// A click adds the look; a drag puts it where it was let go.
    fn released(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(press) = self.press.take() else {
            return;
        };
        if press.dragged {
            self.press = Some(press.clone());
            self.drop_look(press.look, window, cx);
            self.press = None;
        } else {
            self.add(&press.look, cx);
        }
        cx.notify();
    }

    /// Placed where it was let go; the panel slid away as the drag began,
    /// and comes back now.
    fn drop_look(&mut self, look: Look, window: &mut Window, cx: &mut Context<Self>) {
        let cell = f64::from(self.layout.cell());
        let size = self.host.size(window);
        let (width, height) = (f64::from(size.width), f64::from(size.height));
        let (w, h) = self.ghost_size();
        let (gx, gy) = self.ghost_at();
        let x = gx.min(width - w).max(0.);
        let y = gy.min(height - h).max(0.);
        let spot = place(x, y, w, h, cell, width, height);
        cx.daemon().command(
            MODULE,
            "add",
            [
                look.entry.module.clone(),
                look.key.clone(),
                self.host.output.to_string(),
                spot.anchor,
                spot.x.to_string(),
                spot.y.to_string(),
            ],
        );
    }
}

/// A pill that is on or off, like the category chips and the workspaces
/// in Apply to: filled with the foreground when on.
pub(crate) fn chip(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    chosen: bool,
    height: Pixels,
    pad: Pixels,
    t: &Theme,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let id: SharedString = id.into();
    div()
        .id(id)
        .flex_none()
        .h(height)
        .px(pad / 2.)
        .flex()
        .items_center()
        .justify_center()
        .rounded(height / 2.)
        .bg(if chosen { t.foreground } else { t.raised })
        .when(!chosen, |el| el.hover(|style| style.bg(t.highlight)))
        .cursor_pointer()
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            on_click(window, cx);
        })
        .child(
            t.text(label.into())
                .text_size(t.text_caption)
                .font_weight(t.weight_title)
                .text_color(if chosen { t.background } else { t.foreground }),
        )
}

/// Stand-in for U18's `Preview`: the widget's card at its size on the grid,
/// scaled down to fit `room`, with the widget's icon in place of its live
/// view. The merge swaps in `crate::preview`.
pub(crate) fn preview(look: &Look, cell: f32, room: Size<Pixels>, t: &Theme) -> impl IntoElement {
    let [w, h] = look.size();
    let full = size(px(w * cell), px(h * cell));
    let ratio = 1_f32
        .min(f32::from(room.width) / f32::from(full.width).max(1.))
        .min(f32::from(room.height) / f32::from(full.height).max(1.));
    let framed = look
        .variant
        .as_ref()
        .and_then(|variant| variant.frame)
        .or(look.entry.frame)
        .unwrap_or(true);
    let icon = look.entry.icon.clone().unwrap_or_else(|| "widgets".into());
    let width = full.width * ratio;
    let height = full.height * ratio;
    div()
        .w(room.width)
        .h(room.height)
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .w(width)
                .h(height)
                .flex()
                .items_center()
                .justify_center()
                .when(framed, |el| {
                    el.rounded(t.radius_surface * ratio)
                        .bg(t.background)
                        .border_1()
                        .border_color(t.border)
                })
                .child(
                    symbol(icon)
                        .size(f32::from(width.min(height)) * 0.4)
                        .color(t.muted),
                ),
        )
}

impl Drawer {
    fn header(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = cx.theme().clone();
        let lock = self.lock_screen();
        let caption = match self.tab {
            Tab::Add if lock => "Drag one onto the lock screen, or click it to add it.",
            Tab::Add => "Drag one onto the desktop, or click it to add it.",
            Tab::Placed => "Every widget placed, on every monitor.",
            Tab::Layouts => {
                "Arrangements kept under a name, to show on a workspace, a screen or every screen."
            }
        };
        let mut options = vec![
            SegmentOption::new("add", "Add").icon("plus"),
            SegmentOption::new("placed", if lock { "Placed" } else { "On desktop" })
                .icon("display"),
        ];
        // Saved layouts are the desktop's: not for the lock screen.
        if !lock {
            options.push(SegmentOption::new("layouts", "Layouts").icon("bookmarks"));
        }
        let this = cx.entity();
        let tabs = segmented("drawer-tabs", options, self.tab.value())
            .keyboard(true)
            .w_full()
            .h(t.row_height - t.space_small)
            .on_pick(move |value, _, cx| {
                if let Some(tab) = Tab::parse(value) {
                    this.update(cx, |this, cx| this.set_tab(tab, cx));
                }
            });
        let close = action_button("drawer-close", window, cx)
            .icon("close")
            .tone(Tone::Ghost)
            .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)));
        let focused = self.search.read(cx).is_focused(window);
        let search = (self.tab != Tab::Layouts).then(|| {
            div()
                .flex_none()
                .w_full()
                .h(t.control_height + t.space_tiny)
                .rounded((t.control_height + t.space_tiny) / 2.)
                .bg(t.raised)
                .when(focused, |el| el.border_1().border_color(t.accent))
                .px(t.space_medium)
                .flex()
                .items_center()
                .gap(t.space_small)
                .child(symbol("search").size(14.).color(t.muted)) // design: Drawer.qml's magnifier
                .child(div().flex_1().min_w_0().child(self.search.clone()))
        });
        let chips = (self.tab == Tab::Add).then(|| {
            let names: Vec<String> = std::iter::once(String::new())
                .chain(categories(&looks(&self.layout.catalog)))
                .collect();
            div()
                .flex_none()
                .w_full()
                .flex()
                .flex_wrap()
                .gap(t.space_small)
                .children(names.into_iter().enumerate().map(|(index, name)| {
                    let label = if name.is_empty() {
                        "All".to_owned()
                    } else {
                        name.clone()
                    };
                    let this = cx.entity();
                    chip(
                        format!("drawer-category-{index}"),
                        label,
                        self.category == name,
                        t.control_height - t.space_tiny,
                        t.space_large + t.space_tiny,
                        &t,
                        move |_, cx| {
                            let name = name.clone();
                            this.update(cx, |this, cx| {
                                this.category = name;
                                cx.notify();
                            });
                        },
                    )
                }))
        });
        div()
            .flex_none()
            .w_full()
            .flex()
            .flex_col()
            .gap(t.space_medium)
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(t.space_tiny)
                    .child(
                        panel_header("drawer-title", if lock { "Lock screen" } else { "Widgets" })
                            .icon("dashboard_customize")
                            .child(close),
                    )
                    .child(
                        t.text(caption)
                            .w_full()
                            .whitespace_normal()
                            .text_size(t.text_caption)
                            .text_color(t.muted),
                    ),
            )
            .child(tabs)
            .when_some(search, |el, search| el.child(search))
            .when_some(chips, |el, chips| el.child(chips))
            .into_any_element()
    }

    fn add_tab(&mut self, inner: f32, cx: &mut Context<Self>) -> AnyElement {
        let t = cx.theme().clone();
        let all = looks(&self.layout.catalog);
        let shown = groups(&all, &self.category, &words(&self.query));
        if shown.is_empty() {
            let text = if all.is_empty() {
                "No widgets yet: the running modules offer none. Turn on a module that has some, like media or notes."
            } else {
                "No widgets match"
            };
            return div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    t.text(text)
                        .w_full()
                        .whitespace_normal()
                        .text_center()
                        .text_color(t.muted),
                )
                .into_any_element();
        }
        let counts = placed_counts(&self.layout.widgets);
        let lock = self.lock_screen();
        let cell = self.layout.cell();
        let card_width = (inner - f32::from(t.space_small)) / 2.;
        let room = size(px(card_width) - t.space_small * 2., t.tile_height);
        let groups: Vec<AnyElement> = shown
            .into_iter()
            .map(|(name, members)| {
                let rows: Vec<AnyElement> = members
                    .chunks(2)
                    .map(|pair| {
                        let mut row = div().w_full().flex().gap(t.space_small);
                        for look in pair {
                            let count = counts.get(&look.count).copied().unwrap_or(0);
                            row = row.child(self.card(look, count, lock, cell, room, cx));
                        }
                        if pair.len() < 2 {
                            row = row.child(div().flex_1());
                        }
                        row.into_any_element()
                    })
                    .collect();
                div()
                    .flex_none()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(t.space_small)
                    .child(section_label(name, cx))
                    .children(rows)
                    .into_any_element()
            })
            .collect();
        scroll_area("drawer-cards")
            .size_full()
            .content(move |el| el.gap(t.space_large))
            .children(groups)
            .into_any_element()
    }

    fn card(
        &self,
        look: &Look,
        count: usize,
        lock: bool,
        cell: f32,
        room: Size<Pixels>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = cx.theme().clone();
        // Two lines, kept even for a short one, so cards side by side line up.
        let two_lines = t.text_caption * LINE_HEIGHT * 2.;
        let pressed = look.clone();
        let badge = (count > 0).then(|| {
            let place = if lock { "lock screen" } else { "desktop" };
            div()
                .absolute()
                .top(t.space_tiny)
                .right(t.space_tiny)
                .px(t.space_medium / 2.)
                .py(t.space_tiny / 2.)
                .rounded(t.text_caption)
                .bg(t.background)
                .border_1()
                .border_color(t.border)
                .child(
                    t.text(format!("{count} on the {place}"))
                        .text_size(t.text_caption)
                        .font_weight(t.weight_label),
                )
        });
        div()
            .id(SharedString::from(format!("drawer-card-{}", look.count)))
            .relative()
            .flex_1()
            .min_w_0()
            .rounded(t.radius_field)
            .bg(t.surface)
            .hover(|style| style.bg(t.raised))
            .cursor_pointer()
            .p(t.space_small)
            .flex()
            .flex_col()
            .gap(t.space_tiny)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.press = Some(Press {
                        look: pressed.clone(),
                        start: event.position,
                        dragged: false,
                    });
                    cx.notify();
                }),
            )
            .child(preview(look, cell, room, &t))
            .child(div().h(t.space_tiny))
            .child(
                t.text(look.title.clone())
                    .w_full()
                    .font_weight(t.weight_title)
                    .overflow_hidden()
                    .text_ellipsis(),
            )
            .child(
                t.text(look.description.clone())
                    .w_full()
                    .h(two_lines)
                    .whitespace_normal()
                    .line_clamp(2)
                    .text_ellipsis()
                    .text_size(t.text_caption)
                    .text_color(t.muted),
            )
            .when_some(badge, |el, badge| el.child(badge))
            .into_any_element()
    }

    fn placed_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = cx.theme().clone();
        let words = words(&self.query);
        let widgets = self.layout.widgets.clone();
        let rows: Vec<AnyElement> = placed(&widgets, &words, &self.host.output)
            .into_iter()
            .map(|widget| self.placed_row(widget, window, cx))
            .collect();
        if rows.is_empty() {
            let text = if !self.query.is_empty() {
                "No widgets placed match"
            } else if self.lock_screen() {
                "Nothing on the lock screen yet. Add a widget, and it shows up here."
            } else {
                "Nothing on the desktop yet. Add a widget, and it shows up here."
            };
            let add = self.query.is_empty().then(|| {
                action_button("drawer-add-first", window, cx)
                    .text("Add a widget")
                    .icon("plus")
                    .on_click(cx.listener(|this, _, _, cx| this.set_tab(Tab::Add, cx)))
            });
            return div()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(t.space_medium)
                .child(
                    t.text(text)
                        .w_full()
                        .whitespace_normal()
                        .text_center()
                        .text_color(t.muted),
                )
                .when_some(add, |el, add| el.child(add))
                .into_any_element();
        }
        scroll_area("drawer-placed")
            .size_full()
            .content(move |el| el.gap(t.space_tiny))
            .children(rows)
            .into_any_element()
    }

    fn placed_row(
        &self,
        widget: &Placed,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let here = widget.output == self.host.output.as_ref();
        let running = widget.running();
        let id = widget.id.clone();
        let output = widget.output.clone();
        let host = self.host.clone();
        let settings = Rc::new(move |window: &mut Window, cx: &mut App| {
            if !running {
                return;
            }
            if here {
                (host.select)(id.clone().into(), window, cx);
            } else {
                cx.daemon().command(
                    MODULE,
                    "edit",
                    ["on".to_owned(), output.clone(), id.clone()],
                );
            }
        });
        let open = settings.clone();
        let mut row = list_row(SharedString::from(format!("drawer-placed-{}", widget.id)))
            .flex_none()
            .w_full()
            .icon(widget.icon.clone().unwrap_or_else(|| "widgets".into()))
            .leading_size(28.) // design: Drawer.qml's leadingSize
            .selected(self.host.selected.as_ref() == widget.id)
            .title(widget.full_title())
            .subtitle(placed_subtitle(widget, here))
            .on_click(move |_, window, cx| open(window, cx));
        if running {
            let edit = settings.clone();
            row = row.trailing(
                action_button(
                    SharedString::from(format!("drawer-edit-{}", widget.id)),
                    window,
                    cx,
                )
                .icon("edit")
                .tone(Tone::Ghost)
                .on_click(move |_, window, cx| edit(window, cx)),
            );
        }
        if !widget.required {
            let id = widget.id.clone();
            row = row.trailing(
                action_button(
                    SharedString::from(format!("drawer-remove-{}", widget.id)),
                    window,
                    cx,
                )
                .icon("trash")
                .tone(Tone::Ghost)
                .on_click(move |_, _, cx| {
                    cx.daemon().command(MODULE, "remove", [id.clone()]);
                }),
            );
        }
        row.into_any_element()
    }

    fn layouts_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = cx.theme().clone();
        let typed = self.name.read(cx).text().trim().to_owned();
        let focused = self.name.read(cx).is_focused(window);
        let current = self.layout.layout.clone().unwrap_or_default();
        let replace = self.layout.layouts.iter().any(|saved| saved.name == typed);
        let save = action_button("drawer-save", window, cx)
            .h(t.control_height)
            .text(if replace { "Replace" } else { "Save" })
            .icon("bookmark_add")
            .disabled(typed.is_empty())
            .on_click(cx.listener(|this, _, _, cx| this.save_layout(cx)));
        let field = div()
            .flex_1()
            .min_w_0()
            .h(t.control_height)
            .rounded(t.radius_field)
            .bg(t.raised)
            .when(focused, |el| el.border_1().border_color(t.accent))
            .px(t.space_medium)
            .flex()
            .items_center()
            .child(self.name.clone());
        let place = self
            .layout
            .here
            .place
            .clone()
            .filter(|place| !place.is_empty());
        let stop = place.as_ref().map(|place| {
            action_button("drawer-stop", window, cx)
                .h(t.control_height)
                .text(format!("Stop showing it on {place}"))
                .icon("close")
                .tone(Tone::Ghost)
                .on_click(|_, _, cx| {
                    cx.daemon()
                        .command(MODULE, "hide-layout", Vec::<String>::new());
                })
        });
        let error = self
            .layout
            .layout_error
            .clone()
            .filter(|error| !error.is_empty());
        let saved = self.layout.layouts.clone();
        let list: AnyElement = if saved.is_empty() {
            t.text("No saved layouts. Name what this screen shows and save it, then apply it to other screens or workspaces.")
                .mt(t.space_large)
                .w_full()
                .whitespace_normal()
                .text_center()
                .text_color(t.muted)
                .into_any_element()
        } else {
            let entries: Vec<AnyElement> = saved
                .iter()
                .map(|saved| self.saved_entry(saved, &current, window, cx))
                .collect();
            scroll_area("drawer-layouts")
                .flex_1()
                .min_h_0()
                .w_full()
                .content(move |el| el.gap(t.space_tiny))
                .children(entries)
                .into_any_element()
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(t.space_medium)
            .child(
                div()
                    .flex_none()
                    .w_full()
                    .flex()
                    .gap(t.space_small)
                    .child(field)
                    .child(save),
            )
            .child(
                t.text(layouts_note(&self.layout.here, &current))
                    .flex_none()
                    .w_full()
                    .whitespace_normal()
                    .text_size(t.text_caption)
                    .text_color(t.muted),
            )
            .when_some(stop, |el, stop| {
                el.child(div().flex_none().flex().child(stop))
            })
            .when_some(error, |el, error| {
                el.child(
                    t.text(error)
                        .flex_none()
                        .w_full()
                        .whitespace_normal()
                        .text_size(t.text_caption)
                        .text_color(t.danger),
                )
            })
            .child(list)
            .into_any_element()
    }

    fn saved_entry(
        &self,
        saved: &Saved,
        current: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = cx.theme().clone();
        let name = saved.name.clone();
        let is_current = saved.name == current;
        let confirming = self.confirming == saved.name;
        let applying = self.applying == saved.name;
        let key = |part: &str| SharedString::from(format!("drawer-saved-{part}-{name}"));
        let entity = cx.entity();
        let toggle_apply = |_: &mut Context<Self>| {
            let name = name.clone();
            let entity = entity.clone();
            move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
                entity.update(cx, |this, cx| {
                    this.applying = if this.applying == name {
                        String::new()
                    } else {
                        name.clone()
                    };
                    cx.notify();
                });
            }
        };
        let mut row = list_row(key("row"))
            .flex_none()
            .w_full()
            .icon(if is_current { "check" } else { "bookmarks" })
            .leading_size(28.) // design: Drawer.qml's leadingSize
            .selected(is_current)
            .title(saved.name.clone())
            .subtitle(saved_subtitle(saved, is_current))
            .on_click(toggle_apply(cx));
        if confirming {
            let deleted = name.clone();
            row = row
                .trailing(
                    action_button(key("keep"), window, cx)
                        .text("Keep")
                        .tone(Tone::Ghost)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.confirming.clear();
                            cx.notify();
                        })),
                )
                .trailing(
                    action_button(key("delete"), window, cx)
                        .text("Delete")
                        .tone(Tone::Danger)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.confirming.clear();
                            cx.daemon()
                                .command(MODULE, "delete-layout", [deleted.clone()]);
                            cx.notify();
                        })),
                );
        } else {
            let confirm = name.clone();
            row = row
                .trailing(
                    action_button(key("apply"), window, cx)
                        .text("Apply to")
                        .icon(if applying {
                            "expand_less"
                        } else {
                            "expand_more"
                        })
                        .on_click(toggle_apply(cx)),
                )
                .trailing(
                    action_button(key("trash"), window, cx)
                        .icon("trash")
                        .tone(Tone::Ghost)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.confirming = confirm.clone();
                            cx.notify();
                        })),
                );
        }
        let places = applying.then(|| self.apply_to(saved, &t, cx));
        div()
            .flex_none()
            .w_full()
            .flex()
            .flex_col()
            .gap(t.space_tiny)
            .child(row)
            .when_some(places, |el, places| el.child(places))
            .into_any_element()
    }

    /// Where a saved layout shows: every screen, each screen, each
    /// workspace of each screen. The closest one wins where several are on.
    fn apply_to(&self, saved: &Saved, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let name = saved.name.clone();
        // Shows it on a place, or stops: `everywhere`, a monitor, or a
        // monitor and a workspace as `DP-3/2`.
        let toggle = move |place: String, shown: bool| {
            let name = name.clone();
            move |_: bool, _: &mut Window, cx: &mut App| {
                if shown {
                    cx.daemon().command(MODULE, "hide-layout", [place.clone()]);
                } else {
                    cx.daemon()
                        .command(MODULE, "show-layout", [place.clone(), name.clone()]);
                }
            }
        };
        let everywhere = shown_on(&saved.rules, None, None);
        let mut column = div()
            .w_full()
            .pl(t.space_medium)
            .flex()
            .flex_col()
            .gap(t.space_tiny)
            .child(
                switch_row(
                    SharedString::from(format!("drawer-every-{}", saved.name)),
                    "Every screen",
                    everywhere,
                )
                .w_full()
                .icon("select_all")
                .subtitle("Unless something closer is on")
                .on_toggle(toggle("everywhere".into(), everywhere)),
            );
        for screen in &self.layout.screens {
            let shown = shown_on(&saved.rules, Some(&screen.name), None);
            let title = if screen.name == self.host.output.as_ref() {
                format!("{}, this screen", screen.name)
            } else {
                screen.name.clone()
            };
            let workspaces = screen_workspaces(screen);
            let chips = (!workspaces.is_empty()).then(|| {
                div()
                    .w_full()
                    .pl(t.space_medium)
                    .flex()
                    .flex_wrap()
                    .gap(t.space_small)
                    .children(workspaces.iter().map(|workspace| {
                        let on = shown_on(&saved.rules, Some(&screen.name), Some(workspace));
                        let flip = toggle(format!("{}/{workspace}", screen.name), on);
                        chip(
                            format!("drawer-ws-{}-{}-{workspace}", saved.name, screen.name),
                            format!("Workspace {workspace}"),
                            on,
                            t.control_height - t.space_tiny,
                            t.space_large + t.space_tiny,
                            t,
                            move |window, cx| flip(true, window, cx),
                        )
                    }))
            });
            column = column.child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(t.space_tiny)
                    .child(
                        switch_row(
                            SharedString::from(format!(
                                "drawer-screen-{}-{}",
                                saved.name, screen.name
                            )),
                            title,
                            shown,
                        )
                        .w_full()
                        .icon("display")
                        .subtitle("All its workspaces")
                        .on_toggle(toggle(screen.name.clone(), shown)),
                    )
                    .when_some(chips, |el, chips| el.child(chips)),
            );
        }
        if self.layout.screens.is_empty() {
            column = column.child(
                t.text("The compositor doesn't say which screens there are, so only Every screen is offered.")
                    .w_full()
                    .whitespace_normal()
                    .text_size(t.text_caption)
                    .text_color(t.muted),
            );
        }
        let _ = cx;
        column.into_any_element()
    }

    fn footer(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = cx.theme().clone();
        let error = self.layout.error.clone().filter(|error| !error.is_empty());
        let this = cx.entity();
        // Copy the layout as widgets.toml; the arrow has the other formats.
        let copy = copy_button("drawer-copy").on_copy(move |format, _, cx| {
            cx.daemon().command(MODULE, "copy", [format.to_owned()]);
            this.update(cx, |this, cx| this.flash(cx));
        });
        // The one accent: arranging ends here.
        let done = action_button("drawer-done", window, cx)
            .w_full()
            .text("Done")
            .icon("check")
            .tone(Tone::Accent)
            .on_click(|_, _, cx| cx.daemon().command(MODULE, "edit", ["off"]));
        div()
            .flex_none()
            .w_full()
            .flex()
            .flex_col()
            .gap(t.space_small)
            .when_some(error, |el, error| {
                el.child(
                    t.text(error)
                        .w_full()
                        .whitespace_normal()
                        .text_size(t.text_caption)
                        .text_color(t.danger),
                )
            })
            .child(
                div()
                    .w_full()
                    .flex()
                    .gap(t.space_small)
                    .child(div().flex_1().min_w_0().flex().flex_col().child(copy))
                    .child(div().flex_1().min_w_0().child(done)),
            )
            .into_any_element()
    }

    /// The widget being dragged out, at its size on the grid.
    fn ghost(&self, t: &Theme) -> Option<AnyElement> {
        let look = self.dragging()?;
        let (w, h) = self.ghost_size();
        let (x, y) = self.ghost_at();
        let room = size(px(w as f32), px(h as f32));
        Some(
            div()
                .absolute()
                .left(px(x as f32))
                .top(px(y as f32))
                .w(room.width)
                .h(room.height)
                .rounded(t.radius_surface)
                .border_2()
                .border_color(t.accent)
                .child(
                    div()
                        .opacity(0.85)
                        .child(preview(look, self.layout.cell(), room, t)),
                )
                .into_any_element(),
        )
    }
}

impl Render for Drawer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.read_state(cx);
        let t = cx.theme().clone();
        let open = self.open();
        if open != self.was_open || !self.made {
            if open != self.was_open {
                self.confirming.clear();
            }
            if open {
                let search = self.search.clone();
                window.defer(cx, move |window, cx| {
                    search.update(cx, |field, cx| field.focus(window, cx));
                });
            } else if self.was_open && self.layout.editing_on(&self.host.output) {
                let take = self.host.take_keys.clone();
                window.defer(cx, move |window, cx| take(window, cx));
            }
            self.was_open = open;
        }
        if !self.made {
            // Made already open: the first frame has it hidden, so it slides in.
            let this = cx.entity();
            window.on_next_frame(move |_, cx| {
                this.update(cx, |this, cx| {
                    this.made = true;
                    cx.notify();
                });
            });
        }
        if self.tab == Tab::Layouts && self.lock_screen() {
            self.tab = Tab::Add;
        }

        let area = self.host.size(window);
        let gap = t.space_medium;
        let width = px(self.panel_width(window));
        let on_right = Self::on_right(cx);
        let hidden_x = if on_right {
            area.width + gap
        } else {
            -width - gap
        };
        let shown_x = if on_right {
            area.width - width - gap
        } else {
            gap
        };
        let x = if self.shown() { shown_x } else { hidden_x };
        let inner = f32::from(width) - f32::from(t.padding) * 2.;

        let header = self.header(window, cx);
        let body = match self.tab {
            Tab::Add => self.add_tab(inner, cx),
            Tab::Placed => self.placed_tab(window, cx),
            Tab::Layouts => self.layouts_tab(window, cx),
        };
        let footer = self.footer(window, cx);
        let panel = div()
            .id("drawer-panel")
            .track_focus(&self.focus)
            .absolute()
            .top(gap)
            .w(width)
            .h(area.height - gap * 2.)
            .rounded(t.radius_surface)
            // Opaque: the widgets under it would show through the island's
            // see-through background, with no blur behind the panel.
            .bg(Hsla {
                a: 1.,
                ..t.background
            })
            .border_1()
            .border_color(t.border)
            .overflow_hidden()
            // Clicks and hovers here stay here, away from the widgets under it.
            .occlude()
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.close(window, cx);
                }
            }))
            .child(
                edge_light("drawer-light")
                    .radius(f32::from(t.radius_surface))
                    .flashed_at(self.flashed_at),
            )
            .child(
                div()
                    .size_full()
                    .p(t.padding)
                    .flex()
                    .flex_col()
                    .gap(t.space_medium)
                    .child(header)
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .flex()
                            .flex_col()
                            .child(body),
                    )
                    .child(footer),
            )
            .transition(
                "drawer-x",
                f32::from(x),
                t.move_,
                ease::out_cubic,
                |el, x| el.left(px(x)),
            );

        let ghost = self.ghost(&t);
        // While a card is pressed, the whole screen follows the pointer.
        let catcher = self.press.is_some().then(|| {
            div()
                .id("drawer-catcher")
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .occlude()
                .cursor_grabbing()
                .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                    this.pointer_moved(event, window, cx);
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, _: &MouseUpEvent, window, cx| this.released(window, cx)),
                )
        });
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(panel)
            .when_some(ghost, |el, ghost| el.child(ghost))
            .when_some(catcher, |el, catcher| el.child(catcher))
            .text_size(t.text_body)
            .line_height(relative(LINE_HEIGHT))
    }
}

/// Not a view the daemon names: `Desktop` hosts it.
pub(crate) fn register(_reg: &mut Registry) {}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The widgets module's state as `publish` sends it while arranging.
    fn state() -> Value {
        json!({
            "grid": 16,
            "editing": true,
            "drawer": true,
            "output": "HEADLESS-1",
            "selected": null,
            "file": "/tmp/widgets.toml",
            "error": null,
            "widgets": [
                {
                    "id": "clock-1", "module": "widgets", "widget": "clock",
                    "variant": "digital", "variantTitle": "Digital",
                    "output": "HEADLESS-1", "anchor": "top-right", "x": -2, "y": 3,
                    "width": 14, "height": 7, "z": 0,
                    "settings": { "hours": "24", "seconds": true },
                    "view": "Clock", "frame": true, "title": "Clock", "icon": "schedule",
                    "min": [8, 4], "max": [40, 20], "required": false
                },
                {
                    "id": "media-1", "module": "media", "widget": "player",
                    "variant": null, "variantTitle": null,
                    "output": "HEADLESS-2", "anchor": "center", "x": 0, "y": 0,
                    "width": 20, "height": 8, "z": 1, "settings": {},
                    "view": null, "frame": true, "title": "Now playing", "icon": null,
                    "min": null, "max": null, "required": false
                }
            ],
            "catalog": [
                {
                    "module": "widgets", "widget": "clock", "title": "Clock", "icon": "schedule",
                    "view": "Clock", "category": "Clock", "description": "The time",
                    "size": [14, 7], "min": [8, 4], "max": [40, 20], "frame": true,
                    "settings": [
                        { "name": "hours", "kind": "choice", "choices": ["12", "24"], "default": "24", "description": "Clock style", "source": null },
                        { "name": "seconds", "kind": "bool", "choices": [], "default": false, "description": null, "source": null }
                    ],
                    "variants": [
                        { "id": "digital", "title": "Digital", "description": "Time over the date", "view": "Clock", "size": [14, 7], "min": [8, 4], "max": [40, 20], "frame": true, "settings": null, "defaults": {} },
                        { "id": "analog", "title": "Analog", "description": "", "view": "Analog", "size": [10, 10], "min": [8, 8], "max": [30, 30], "frame": false, "settings": ["seconds"], "defaults": { "seconds": true } }
                    ],
                    "places": ["desktop", "lock"], "required": false
                },
                {
                    "module": "media", "widget": "player", "title": "Now playing", "icon": "music_note",
                    "view": "Widget", "category": "Media", "description": "What plays",
                    "size": [20, 8], "min": [10, 4], "max": [40, 16], "frame": true,
                    "settings": [], "variants": [
                        { "id": "wavy", "title": "Wavy", "description": "", "view": "Widget", "size": [20, 8], "min": [10, 4], "max": [40, 16], "frame": true, "settings": null, "defaults": {} }
                    ],
                    "places": ["desktop"], "required": false
                },
                {
                    "module": "notes", "widget": "note", "title": "Note", "icon": null,
                    "view": "Widget", "category": "Notes", "description": "A sticky note",
                    "size": [12, 12], "min": [6, 6], "max": [30, 30], "frame": true,
                    "settings": [], "variants": [], "places": ["desktop"], "required": false
                }
            ],
            "target": "desktop",
            "lockWidgets": [],
            "zones": {},
            "unknownZones": [],
            "timezones": null,
            "layouts": [
                { "name": "work", "count": 1, "places": ["HEADLESS-2"], "rules": [{ "output": "HEADLESS-2", "workspace": null }] },
                { "name": "home", "count": 3, "places": [], "rules": [] }
            ],
            "layout": "home",
            "here": { "workspace": "1", "place": null, "scope": null },
            "screens": [
                { "name": "HEADLESS-1", "workspace": "1", "workspaces": ["1", "2"] },
                { "name": "HEADLESS-2", "workspace": "3", "workspaces": [] }
            ],
            "layoutError": null
        })
    }

    fn layout() -> Layout {
        payload(&state())
    }

    #[test]
    fn parses_the_published_state() {
        let layout = layout();
        assert!(layout.editing_on("HEADLESS-1"));
        assert!(!layout.editing_on("HEADLESS-2"));
        assert!(!layout.lock_screen_on("HEADLESS-1"));
        assert_eq!(layout.cell(), 16.);
        assert_eq!(layout.widgets.len(), 2);
        assert_eq!(layout.widgets[0].x, -2.);
        assert!(!layout.widgets[1].running());
        assert_eq!(
            layout.catalog[0].variants[1].settings.as_deref(),
            Some(&["seconds".to_owned()][..])
        );
        assert_eq!(
            layout.layouts[0].rules[0].output.as_deref(),
            Some("HEADLESS-2")
        );
        assert_eq!(layout.screens[0].workspaces, ["1", "2"]);
        assert_eq!(layout.here.workspace.as_deref(), Some("1"));
    }

    #[test]
    fn junk_state_falls_back_to_defaults() {
        let layout: Layout = payload(&json!({ "widgets": 3, "grid": "big" }));
        assert!(layout.widgets.is_empty());
        let layout: Layout = payload(&Value::Null);
        assert_eq!(layout.cell(), 16.);
    }

    #[test]
    fn looks_name_variants_as_the_qml_does() {
        let all = looks(&layout().catalog);
        let titles: Vec<&str> = all.iter().map(|look| look.title.as_str()).collect();
        // Clock's title is its category: the variant's own title.
        assert_eq!(titles, ["Digital", "Analog", "Now playing · Wavy", "Note"]);
        assert_eq!(all[0].key, "clock:digital");
        assert_eq!(all[3].key, "note");
        assert_eq!(all[0].count, "widgets/clock/digital");
        assert_eq!(all[3].count, "notes/note/");
        // An empty description falls back to the widget's.
        assert_eq!(all[1].description, "The time");
        assert_eq!(all[1].size(), [10., 10.]);
        assert_eq!(categories(&all), ["Clock", "Media", "Notes"]);
    }

    #[test]
    fn groups_filter_by_category_and_words() {
        let all = looks(&layout().catalog);
        let every = groups(&all, "", &[]);
        assert_eq!(every.len(), 3);
        let media = groups(&all, "Media", &[]);
        assert_eq!(media.len(), 1);
        assert_eq!(media[0].0, "Media");
        let found = groups(&all, "", &words("  STICKY  notes "));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].1[0].key, "note");
        assert!(groups(&all, "", &words("nothing")).is_empty());
    }

    #[test]
    fn counts_each_placed_widget_once() {
        let mut widgets = layout().widgets;
        widgets.push(widgets[0].clone());
        let counts = placed_counts(&widgets);
        assert_eq!(counts.get("widgets/clock/digital"), Some(&1));
        assert_eq!(counts.get("media/player/"), Some(&1));
    }

    #[test]
    fn placed_lists_this_monitor_first() {
        let mut widgets = layout().widgets;
        widgets.reverse();
        let list = placed(&widgets, &[], "HEADLESS-1");
        assert_eq!(list[0].id, "clock-1");
        let list = placed(&widgets, &words("headless-2"), "HEADLESS-1");
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, "media-1");
    }

    #[test]
    fn subtitles_read_as_in_qml() {
        let layout = layout();
        assert_eq!(
            placed_subtitle(&layout.widgets[0], true),
            "Top right, this screen"
        );
        assert_eq!(
            placed_subtitle(&layout.widgets[1], false),
            "Center, HEADLESS-2, waiting for the media module"
        );
        assert_eq!(layout.widgets[0].full_title(), "Clock · Digital");
        assert_eq!(layout.widgets[1].full_title(), "Now playing");
        assert_eq!(
            saved_subtitle(&layout.layouts[0], false),
            "1 widget, shown on HEADLESS-2"
        );
        assert_eq!(
            saved_subtitle(&layout.layouts[1], true),
            "3 widgets, on the desktop"
        );
        assert_eq!(saved_subtitle(&layout.layouts[1], false), "3 widgets");
        assert_eq!(
            layouts_note(&Here::default(), "home"),
            "On the desktop: home. Changes you make are kept in it."
        );
        assert_eq!(
            layouts_note(&Here::default(), ""),
            "This arrangement has no name. Switching keeps it as Unsaved."
        );
        let here = Here {
            place: Some("HEADLESS-1".into()),
            ..Here::default()
        };
        assert_eq!(
            layouts_note(&here, "work"),
            "Here: work, shown on HEADLESS-1. Changes you make here are kept in it, wherever it shows."
        );
    }

    #[test]
    fn rules_and_workspaces() {
        let layout = layout();
        let rules = &layout.layouts[0].rules;
        assert!(shown_on(rules, Some("HEADLESS-2"), None));
        assert!(!shown_on(rules, None, None));
        assert!(!shown_on(rules, Some("HEADLESS-2"), Some("1")));
        assert_eq!(screen_workspaces(&layout.screens[0]), ["1", "2"]);
        // A compositor that lists none still says the one shown.
        assert_eq!(screen_workspaces(&layout.screens[1]), ["3"]);
    }

    #[test]
    fn tabs_step_round() {
        assert_eq!(Tab::Add.step(-1, false), Tab::Layouts);
        assert_eq!(Tab::Layouts.step(1, false), Tab::Add);
        assert_eq!(Tab::Placed.step(1, true), Tab::Add);
        assert_eq!(Tab::Add.step(-1, true), Tab::Placed);
    }

    #[test]
    fn layout_names_have_no_slashes() {
        assert_eq!(layout_name("a/b\\c"), "abc");
        assert_eq!(layout_name(&"x".repeat(60)).len(), 48);
    }

    // Values worked from Place.js by hand, with JavaScript rounding.
    #[test]
    fn place_matches_place_js() {
        // Place.snap(23, 16) = 16; Place.snap(24, 16) = 32; Place.snap(-8, 16) = -0
        assert_eq!(snap(23., 16.), 16.);
        assert_eq!(snap(24., 16.), 32.);
        assert_eq!(snap(-8., 16.), 0.);
        // Place.place(10, 10, 100, 50, 16, 1600, 900)
        //   = { anchor: "top-left", x: 1, y: 1 }
        assert_eq!(
            place(10., 10., 100., 50., 16., 1600., 900.),
            Spot {
                anchor: "top-left".into(),
                x: 1,
                y: 1
            }
        );
        // Place.place(1400, 800, 160, 80, 16, 1600, 900)
        //   = { anchor: "bottom-right", x: -2, y: -1 }: Math.round(-2.5) is -2
        assert_eq!(
            place(1400., 800., 160., 80., 16., 1600., 900.),
            Spot {
                anchor: "bottom-right".into(),
                x: -2,
                y: -1
            }
        );
        // Place.place(720, 400, 160, 96, 16, 1600, 900)
        //   = { anchor: "center", x: 0, y: 0 }
        assert_eq!(
            place(720., 400., 160., 96., 16., 1600., 900.),
            Spot {
                anchor: "center".into(),
                x: 0,
                y: -0
            }
        );
        // Place.place(700, 20, 160, 96, 16, 1600, 900) = { anchor: "top", x: -1, y: 1 }
        assert_eq!(
            place(700., 20., 160., 96., 16., 1600., 900.),
            Spot {
                anchor: "top".into(),
                x: -1,
                y: 1
            }
        );
    }
}
