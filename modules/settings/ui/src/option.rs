//! One option of the settings panel: its title, what it does, and the
//! control its kind calls for. A helper component, not a view: the panel
//! builds one [`OptionView`] per option and listens to its
//! [`OptionEvent`]s.
//!
//! An option changed here has a button that undoes it. A theme option goes
//! out as it moves, at most every 50 ms; any other waits until it stops
//! changing for 400 ms, since it restarts its module. `Popup` asks the
//! panel for a menu, the font list or the color picker, which it draws over
//! everything; the panel then reads the menu through
//! [`OptionView::choices`], [`OptionView::is_picked`], [`OptionView::pick`]
//! and the rest.
//!
//! The whole row is one stop for Tab. Enter and Space work its control or
//! open its menu, Left and Right move its value, Delete undoes its change,
//! Up and Down go to the rows beside it. What a row has more of, like the
//! remove button of a list's item, is a stop of its own.
//!
//! What the controls show and send is in `option/model.rs`, their drawing
//! in `option/controls.rs`, and a map's entries, like the launcher's search
//! engines, in `option/map.rs`.

mod controls;
mod map;
mod model;
mod pictures;
mod units;

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::OnceLock;
use std::time::Duration;

use gpui::{
    AnyElement, App, AppContext as _, Bounds, Context, Div, ElementId, Entity, EventEmitter,
    FocusHandle, FontWeight, Hsla, InteractiveElement as _, IntoElement, KeyDownEvent,
    ParentElement as _, Pixels, Render, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Task, TextRun, WeakEntity, Window,
    canvas, div, font, prelude::FluentBuilder as _, px, relative,
};
use mochi_ui_kit::button::icon_button;
use mochi_ui_kit::icons;
use mochi_ui_kit::outputs::Outputs;
use mochi_ui_kit::small::look;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::text_field::TextAlign;
use mochi_ui_kit::theme::{LINE_HEIGHT, Theme};
use mochi_ui_kit::{ActiveTheme as _, DaemonExt as _, Registry, Value, ease};
use mochi_ui_kit::{Daemon, TransitionExt as _};
use serde_json::json;

pub(crate) use crate::entry::{Entry, EntryEvent};
use crate::keys;
pub(crate) use model::{AppEntry, Choice, Control, Known, Model, Offer, Picked};

/// What an option asks of the panel.
#[derive(Clone, Debug)]
pub(crate) enum OptionEvent {
    /// `popup(kind, anchor)`: `choice`, `zones`, `font` or `color`, below
    /// `anchor` (window coordinates).
    Popup {
        kind: SharedString,
        anchor: Bounds<Pixels>,
    },
    /// `popupFrom(kind, owner, anchor)`: a nested option's popup, which the
    /// panel shows for `owner`.
    PopupFrom {
        kind: SharedString,
        owner: Entity<OptionView>,
        anchor: Bounds<Pixels>,
    },
    /// `editToml`: a table is edited as TOML.
    EditToml,
}

/// A theme option goes out at most this often while it moves.
const SENDING: Duration = Duration::from_millis(50);
/// Any other waits until it stops changing this long.
const SETTLE: Duration = Duration::from_millis(400);
/// A place search asks the weather module this long after typing stops.
const PLACE_SEARCH: Duration = Duration::from_millis(300);

/// How far inside the row its ring and its fill sit.
const INSET: f32 = 4.;

/// The installed apps, read once from their desktop entries.
fn apps() -> &'static [AppEntry] {
    static APPS: OnceLock<Vec<AppEntry>> = OnceLock::new();
    APPS.get_or_init(|| {
        icons::desktop_entries()
            .into_iter()
            .filter(|entry| !entry.no_display)
            .map(|entry| AppEntry {
                id: entry.short_id().to_owned(),
                name: entry.name.clone(),
                icon: entry.icon.clone(),
            })
            .collect()
    })
}

/// What the menus read, from the running app.
pub(crate) struct Live<'a>(pub &'a App);

impl Known for Live<'_> {
    fn state(&self, module: &str) -> Option<&Value> {
        self.0.daemon().state(module)
    }

    fn offered(&self, target: &str, kind: &str) -> Vec<Offer> {
        self.0
            .daemon()
            .offered(target, kind)
            .into_iter()
            .map(|offer| Offer {
                module: offer.module.clone(),
                id: offer.id.clone(),
                title: offer.title.clone(),
                icon: offer.icon.clone().unwrap_or_default(),
            })
            .collect()
    }

    fn screens(&self) -> Vec<(String, String)> {
        // Quickshell gave each screen's model; the kit has only names.
        Outputs::screens(self.0)
            .into_iter()
            .map(|name| (name.to_string(), String::new()))
            .collect()
    }

    fn apps(&self) -> Vec<AppEntry> {
        apps().to_vec()
    }
}

/// What `field` is set to, in words.
pub(crate) fn said_now(field: &Value, cx: &App) -> String {
    said(field, field.get("value").unwrap_or(&Value::Null), cx)
}

/// What undoing its change goes back to: what the files say, whose colors may
/// be no theme's.
pub(crate) fn said_before(field: &Value, cx: &App) -> String {
    if field.get("own_look_before") == Some(&Value::Bool(true)) {
        return "Your own colors".into();
    }
    said(field, field.get("saved").unwrap_or(&Value::Null), cx)
}

fn said(field: &Value, value: &Value, cx: &App) -> String {
    let known = Live(cx);
    Model {
        field,
        value,
        menu: "value",
        known: &known,
    }
    .said(value)
}

/// Where a control was drawn, for the popup under it.
type Anchor = Rc<Cell<Bounds<Pixels>>>;

/// An absolute child that records its parent's bounds into `anchor`.
fn tracked(anchor: &Anchor) -> impl IntoElement {
    let anchor = anchor.clone();
    canvas(move |bounds, _, _| anchor.set(bounds), |_, _, _, _| {})
        .absolute()
        .top_0()
        .left_0()
        .size_full()
}

/// One option.
pub(crate) struct OptionView {
    field: Value,
    /// Shown before the title in a search and among the changes, like
    /// "CPU".
    prefix: SharedString,
    note: SharedString,
    error: SharedString,
    /// What was typed wasn't understood: how to write it.
    problem: Option<String>,
    highlighted: bool,
    /// What's on the way to the daemon; `None` shows the daemon's value.
    pending: Option<Value>,
    /// Which menu the panel shows for it: `value`, `module`, `action`,
    /// `suggest`, `key`, `hour`, `minute` or `arg:<n>`.
    menu: String,
    sending: Option<Task<()>>,
    settle: Option<Task<()>>,
    place_search: Option<Task<()>>,
    /// Someone chose to write a value of their own.
    writing: bool,
    /// The field for it takes the keyboard once it's there.
    write_now: bool,
    /// Every theme shows, not only the first ones.
    unfolded: bool,
    /// The entry of a map whose options show.
    opened: Option<String>,
    focus: FocusHandle,
    /// The page it's on, to scroll to it.
    body: Option<ScrollHandle>,
    anchors: HashMap<String, Anchor>,
    entries: HashMap<String, Entity<Entry>>,
    nested: HashMap<(String, usize), Entity<OptionView>>,
    subscriptions: Vec<Subscription>,
    this: WeakEntity<Self>,
}

impl EventEmitter<OptionEvent> for OptionView {}

impl OptionView {
    pub fn new(field: Value, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Its menus read other modules' states when they open; the panel
        // hands it a new field when the settings change.
        let source = field.get("source").and_then(Value::as_str);
        if let Some(module) = source.and_then(module_behind) {
            Daemon::watch_state(module, cx);
        }
        Self {
            field,
            prefix: SharedString::default(),
            note: SharedString::default(),
            error: SharedString::default(),
            problem: None,
            highlighted: false,
            pending: None,
            menu: "value".into(),
            sending: None,
            settle: None,
            place_search: None,
            writing: false,
            write_now: false,
            unfolded: false,
            opened: None,
            focus: cx.focus_handle(),
            body: None,
            anchors: HashMap::new(),
            entries: HashMap::new(),
            nested: HashMap::new(),
            subscriptions: Vec::new(),
            this: cx.weak_entity(),
        }
    }

    /// A new field from the daemon. Its answer replaces what was on the
    /// way, unless more is still to go.
    pub fn set_field(&mut self, field: Value, cx: &mut Context<Self>) {
        if self.sending.is_none() && self.settle.is_none() && self.pending.take().is_some() {
            cx.notify();
        }
        if self.field == field {
            return;
        }
        self.field = field;
        cx.notify();
    }

    pub fn set_prefix(&mut self, prefix: impl Into<SharedString>, cx: &mut Context<Self>) {
        let prefix = prefix.into();
        if self.prefix != prefix {
            self.prefix = prefix;
            cx.notify();
        }
    }

    /// What it waits for, when it doesn't count now.
    pub fn set_note(&mut self, note: impl Into<SharedString>, cx: &mut Context<Self>) {
        let note = note.into();
        if self.note != note {
            self.note = note;
            cx.notify();
        }
    }

    pub fn set_error(&mut self, error: impl Into<SharedString>, cx: &mut Context<Self>) {
        let error = error.into();
        if self.error != error {
            self.error = error;
            // The daemon refused what was on the way: back to what it has.
            if !self.error.is_empty() && self.sending.is_none() && self.settle.is_none() {
                self.pending = None;
            }
            cx.notify();
        }
    }

    pub fn set_highlighted(&mut self, highlighted: bool, cx: &mut Context<Self>) {
        if self.highlighted != highlighted {
            self.highlighted = highlighted;
            cx.notify();
        }
    }

    /// The page it's on, which it scrolls to show itself when the keyboard
    /// reaches it or a link points at it.
    pub fn set_body(&mut self, body: &ScrollHandle) {
        if self.body.is_none() {
            self.body = Some(body.clone());
        }
    }

    /// Its menu closed: the row gets the keyboard back, or the field for a
    /// value of one's own.
    pub fn menu_closed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.write_now {
            window.focus(&self.focus, cx);
        }
    }

    /// The value the control shows: what's on the way, or the daemon's.
    pub fn value(&self) -> &Value {
        self.pending
            .as_ref()
            .unwrap_or_else(|| self.field.get("value").unwrap_or(&Value::Null))
    }

    fn model<'a>(&'a self, known: &'a Live<'a>) -> Model<'a> {
        Model {
            field: &self.field,
            value: self.value(),
            menu: &self.menu,
            known,
        }
    }

    fn text(&self, key: &str) -> &str {
        self.field
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
    }

    fn path(&self) -> String {
        self.text("path").to_owned()
    }

    fn theme_option(&self) -> bool {
        self.path().starts_with("theme.")
    }

    fn changed(&self) -> bool {
        self.field.get("changed").and_then(Value::as_bool) == Some(true)
    }

    // The menu the panel draws for it.

    pub fn choices(&self, cx: &App) -> Vec<Choice> {
        self.model(&Live(cx)).choices()
    }

    pub fn multiple(&self) -> bool {
        self.menu == "value" && self.field.get("kind").and_then(Value::as_str) == Some("list")
    }

    pub fn searchable(&self, cx: &App) -> bool {
        self.model(&Live(cx)).searchable()
    }

    pub fn custom(&self, cx: &App) -> bool {
        self.model(&Live(cx)).custom()
    }

    pub fn filtered(&self, cx: &App) -> bool {
        self.model(&Live(cx)).filtered()
    }

    pub fn is_picked(&self, choice: &str, cx: &App) -> bool {
        self.model(&Live(cx)).is_picked(choice)
    }

    /// A menu's choice: a list gains or loses it and the menu stays; the
    /// rest set it.
    pub fn pick(&mut self, choice: &str, cx: &mut Context<Self>) {
        let picked = self.model(&Live(cx)).pick(choice);
        match picked {
            Picked::Send(value) => {
                if self.menu == "suggest" {
                    self.writing = false;
                }
                self.send_now(value, cx);
            }
            Picked::AddKey(key) => self.add_key(&key, cx),
            Picked::Own => {
                self.writing = true;
                // A command's parts are menus: the row keeps the keyboard.
                self.write_now = self.text("source") != "command";
                cx.notify();
            }
        }
    }

    /// A place search asks the weather module, a moment after typing stops.
    pub fn searched(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.model(&Live(cx)).menu_source() != "place" {
            return;
        }
        let query = text.to_owned();
        self.place_search = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PLACE_SEARCH).await;
            let _ = this.update(cx, |this, cx| {
                this.place_search = None;
                cx.daemon().command("weather", "places", [query]);
            });
        }));
    }

    // Sending.

    fn send(&mut self, value: &Value, cx: &mut Context<Self>) {
        self.sending = None;
        self.settle = None;
        cx.daemon()
            .command("settings", "set", [self.path(), model::stringify(value)]);
    }

    fn send_pending(&mut self, cx: &mut Context<Self>) {
        let value = self.pending.clone().unwrap_or(Value::Null);
        self.send(&value, cx);
    }

    /// For values that move, like a slider being dragged.
    pub fn send_soon(&mut self, value: Value, cx: &mut Context<Self>) {
        self.pending = Some(value);
        self.problem = None;
        cx.notify();
        if self.theme_option() {
            if self.sending.is_none() {
                self.sending = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(SENDING).await;
                    let _ = this.update(cx, |this, cx| this.send_pending(cx));
                }));
            }
        } else {
            self.settle = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(SETTLE).await;
                let _ = this.update(cx, |this, cx| this.send_pending(cx));
            }));
        }
    }

    pub fn send_now(&mut self, value: Value, cx: &mut Context<Self>) {
        self.problem = None;
        self.send(&value, cx);
        self.pending = Some(value);
        cx.notify();
    }

    /// Back to what the files say.
    fn undo(&mut self, cx: &mut Context<Self>) {
        self.writing = false;
        self.problem = None;
        self.sending = None;
        self.settle = None;
        self.pending = None;
        cx.daemon().command("settings", "reset", [self.path()]);
        cx.notify();
    }

    fn add_key(&mut self, key: &str, cx: &mut Context<Self>) {
        let name = key.trim();
        if name.is_empty() {
            return;
        }
        if self.value().get(name).is_some() {
            self.problem = Some(format!("There is one called {name} already."));
            cx.notify();
            return;
        }
        // Its options, to fill in.
        self.opened = Some(name.to_owned());
        cx.daemon().command(
            "settings",
            "set",
            [format!("{}.{name}", self.path()), "{}".to_owned()],
        );
    }

    fn remove_key(&mut self, key: &str, cx: &mut Context<Self>) {
        cx.daemon().command(
            "settings",
            "set",
            [format!("{}.{key}", self.path()), "null".to_owned()],
        );
    }

    fn set_arg(&mut self, index: usize, text: &str, cx: &mut Context<Self>) {
        let value = self.model(&Live(cx)).with_arg(index, text);
        self.send_now(value, cx);
    }

    // Popups.

    fn anchor(&mut self, name: &str) -> Anchor {
        self.anchors.entry(name.to_owned()).or_default().clone()
    }

    fn popup(&mut self, kind: &str, anchor: &str, cx: &mut Context<Self>) {
        let anchor = self.anchor(anchor).get();
        cx.emit(OptionEvent::Popup {
            kind: SharedString::from(kind.to_owned()),
            anchor,
        });
    }

    fn open_menu(&mut self, menu: &str, cx: &mut Context<Self>) {
        self.menu = menu.to_owned();
        // Time zones have a picker of their own, with a search.
        let timezone = self.text("source") == "timezone";
        let kind = if menu == "value" && timezone {
            "zones"
        } else {
            "choice"
        };
        self.popup(kind, menu, cx);
    }

    // The keyboard, while the row itself has it.

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keys = &event.keystroke;
        if !self.focus.is_focused(window) || keys.modifiers.control || keys.modifiers.alt {
            return;
        }
        let taken = match keys.key.as_str() {
            "up" => {
                window.focus_prev(cx);
                true
            }
            "down" => {
                window.focus_next(cx);
                true
            }
            "delete" | "backspace" if self.changed() => {
                self.undo(cx);
                true
            }
            "left" => self.nudge(-1, cx),
            "right" => self.nudge(1, cx),
            "enter" | "space" => self.act(window, cx),
            _ => false,
        };
        if taken {
            cx.stop_propagation();
        }
    }

    /// Left and Right: the value before or after.
    fn nudge(&mut self, by: isize, cx: &mut Context<Self>) -> bool {
        let known = Live(cx);
        let m = self.model(&known);
        match m.control() {
            Control::Toggle => {
                let on = by > 0;
                if m.value != &json!(on) {
                    self.send_now(json!(on), cx);
                }
            }
            Control::Slider | Control::Number => {
                let value = m.stepped(by as f64);
                self.send_soon(value, cx);
            }
            Control::Segments | Control::Dropdown | Control::Themes | Control::Pictures => {
                if let Some(value) = m.beside(by) {
                    self.send_now(value, cx);
                }
            }
            _ => return false,
        }
        true
    }

    /// Enter and Space: what a click on the control does. A switch takes
    /// them as clicks already.
    fn act(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let known = Live(cx);
        let m = self.model(&known);
        let picks = m.picks() && m.source() != "file";
        match m.control() {
            Control::Dropdown | Control::Pick => self.open_menu("value", cx),
            Control::List if picks => self.open_menu("value", cx),
            Control::Preset | Control::Command => self.open_menu("suggest", cx),
            Control::Time => self.open_menu("hour", cx),
            Control::Font => self.popup("font", "font", cx),
            Control::Color => self.popup("color", "color", cx),
            Control::Slider => self.edit_entry("slider", window, cx),
            Control::Number => self.edit_entry("number", window, cx),
            Control::Text => self.edit_entry("text", window, cx),
            Control::File => self.edit_entry("file", window, cx),
            Control::List => self.edit_entry("list", window, cx),
            Control::Table => cx.emit(OptionEvent::EditToml),
            Control::Themes => {
                self.unfolded = !self.unfolded;
                cx.notify();
            }
            Control::Toggle
            | Control::Segments
            | Control::Pictures
            | Control::Chips
            | Control::None => return false,
        }
        true
    }

    fn edit_entry(&mut self, role: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(entry) = self.entries.get(role) {
            entry.update(cx, |entry, cx| entry.focus(window, cx));
        }
    }

    // Text fields.

    /// The field for `role`, made on first use, showing `text`.
    fn entry(
        &mut self,
        role: &str,
        text: &str,
        placeholder: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<Entry> {
        let entry = match self.entries.get(role) {
            Some(entry) => entry.clone(),
            None => {
                // Colors and commands line up in monospace.
                let mono = role == "color" || (role == "own" && self.text("kind") == "list");
                let align = match role {
                    "slider" => TextAlign::Right,
                    "number" => TextAlign::Center,
                    _ => TextAlign::Left,
                };
                let value = ["slider", "number", "color"].contains(&role);
                let entry = cx.new(|cx| {
                    let mut entry = Entry::new(window, cx);
                    entry.set_mono(mono, cx);
                    entry.set_align(align, cx);
                    entry.set_selects_on_click(value, cx);
                    entry
                });
                let role_name = role.to_owned();
                self.subscriptions.push(cx.subscribe_in(
                    &entry,
                    window,
                    move |this, entry, event: &EntryEvent, window, cx| match event {
                        EntryEvent::Accepted(text) => {
                            this.accepted(&role_name, text, entry, cx);
                        }
                        EntryEvent::Done => window.focus(&this.focus, cx),
                        EntryEvent::Edited(_) | EntryEvent::Up | EntryEvent::Down => {}
                    },
                ));
                self.entries.insert(role.to_owned(), entry.clone());
                entry
            }
        };
        entry.update(cx, |entry, cx| {
            entry.set_text(text, window, cx);
            entry.set_placeholder(placeholder.to_owned(), cx);
        });
        entry
    }

    /// What a field said on Enter or on losing focus.
    fn accepted(&mut self, role: &str, text: &str, entry: &Entity<Entry>, cx: &mut Context<Self>) {
        cx.notify();
        let known = Live(cx);
        let m = self.model(&known);
        match role {
            "slider" | "number" => match m.typed(text) {
                Some(value) => self.send_now(value, cx),
                None => self.problem = Some(m.number_example()),
            },
            "own" => {
                let value = m.own_written(text);
                self.send_now(value, cx);
            }
            "text" => self.send_now(json!(text), cx),
            "file" => {
                let value = m.text_written(text.trim());
                self.send_now(value, cx);
            }
            "color" => {
                let typed = text.trim();
                // The hash may be left out.
                let color = if typed.starts_with('#') {
                    typed.to_owned()
                } else {
                    format!("#{typed}")
                };
                if mochi_ui_kit::theme::parse_color(&color).is_some() {
                    self.send_now(json!(color), cx);
                } else {
                    self.problem = Some("Write a color like #30d158, or pick one.".into());
                }
            }
            "list" => {
                let item = text.trim().to_owned();
                let added = m.list_item(&item);
                let example = m.number_example();
                let mut list = m.value.as_array().cloned().unwrap_or_default();
                entry.update(cx, |entry, cx| entry.clear(cx));
                if item.is_empty() {
                    return;
                }
                match added {
                    Some(added) => {
                        list.push(added);
                        self.send_now(Value::Array(list), cx);
                    }
                    None => self.problem = Some(example),
                }
            }
            "add" => {
                self.add_key(text, cx);
                entry.update(cx, |entry, cx| entry.clear(cx));
            }
            _ => {
                let Some(index) = role.strip_prefix("arg:").and_then(|i| i.parse().ok()) else {
                    return;
                };
                let trimmed = text.trim();
                let kind = m
                    .arg_at(index)
                    .and_then(|arg| arg.pointer("/kind/type"))
                    .and_then(Value::as_str)
                    .unwrap_or("string");
                let numeric = kind == "int" || kind == "float";
                let number = trimmed.strip_prefix('+').unwrap_or(trimmed);
                if numeric && !trimmed.is_empty() && model::js_parse_number(number).is_none() {
                    self.problem = Some("Write a number.".into());
                    return;
                }
                self.set_arg(index, trimmed, cx);
            }
        }
    }

    /// The nested options of a map's entries, kept in step with its value.
    fn nested_option(
        &mut self,
        key: &str,
        index: usize,
        field: Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<OptionView> {
        let slot = (key.to_owned(), index);
        if let Some(option) = self.nested.get(&slot) {
            let option = option.clone();
            option.update(cx, |option, cx| option.set_field(field, cx));
            return option;
        }
        let body = self.body.clone();
        let option = cx.new(|cx| {
            let mut option = OptionView::new(field, window, cx);
            option.body = body;
            option
        });
        self.subscriptions
            .push(
                cx.subscribe(&option, |_, owner, event: &OptionEvent, cx| match event {
                    OptionEvent::Popup { kind, anchor } => cx.emit(OptionEvent::PopupFrom {
                        kind: kind.clone(),
                        owner,
                        anchor: *anchor,
                    }),
                    OptionEvent::PopupFrom { .. } => cx.emit(event.clone()),
                    OptionEvent::EditToml => {}
                }),
            );
        self.nested.insert(slot, option.clone());
        option
    }
}

/// The module whose state a source's menu lists.
fn module_behind(source: &str) -> Option<&'static str> {
    Some(match source {
        "place" => "weather",
        "audio-output" | "audio-input" | "audio-app" | "audio-target" | "audio-device" => "audio",
        "bluetooth-device" => "bluetooth",
        "brightness-display" => "brightness",
        "power-profile" => "power",
        "wifi-network" | "vpn" => "network",
        "tray-app" => "tray",
        "sound-theme" => "notifications",
        "pam-service" => "lock",
        "player" => "media",
        _ => return None,
    })
}

/// Text in the theme's family.
fn label_text(text: impl Into<SharedString>, size: Pixels, color: Hsla, t: &Theme) -> Div {
    div()
        .font_family(t.font_family.clone())
        .text_size(size)
        .line_height(relative(LINE_HEIGHT))
        .text_color(color)
        .child(text.into())
}

/// How wide `text` is in the segments' font: body size, demibold.
pub(crate) fn label_width(text: &str, t: &Theme, window: &Window) -> f32 {
    let mut face = font(t.font_family.clone());
    face.weight = FontWeight::SEMIBOLD;
    let run = TextRun {
        len: text.len(),
        font: face,
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window.text_system().shape_line(
        SharedString::from(text.to_owned()),
        t.text_body,
        &[run],
        None,
    );
    f32::from(line.width)
}

impl OptionView {
    /// The title, what the option does, what the value picked does, and
    /// what went wrong.
    fn texts(&self, t: &Theme, cx: &App) -> Div {
        let known = Live(cx);
        let m = self.model(&known);
        let caption = |text: String| label_text(text, t.text_caption, t.muted, t);
        let choice = m.choice_help();
        let wrong = if self.error.is_empty() {
            self.problem.clone().map(SharedString::from)
        } else {
            Some(self.error.clone())
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(t.space_tiny)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .when(!self.prefix.is_empty(), |d| {
                        d.child(
                            label_text(format!("{} › ", self.prefix), t.text_body, t.muted, t)
                                .whitespace_nowrap(),
                        )
                    })
                    .child(
                        label_text(self.text("title").to_owned(), t.text_body, t.foreground, t)
                            .font_weight(t.weight_label),
                    ),
            )
            .when(!self.text("description").is_empty(), |d| {
                d.child(caption(self.text("description").to_owned()))
            })
            .when(!choice.is_empty(), |d| d.child(caption(choice)))
            .when(!self.note.is_empty(), |d| {
                d.child(caption(self.note.to_string()))
            })
            .when_some(wrong, |d, wrong| {
                d.child(
                    div()
                        .flex()
                        .gap(t.space_tiny)
                        .child(symbol("error").size(14.).color(t.danger))
                        .child(
                            label_text(wrong, t.text_caption, t.danger, t)
                                .flex_1()
                                .min_w_0(),
                        ),
                )
            })
    }

    /// The button on an option changed here.
    fn undo_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let was = said_before(&self.field, cx);
        div()
            .id("undo-tip")
            .flex_none()
            .tooltip(keys::tip(format!("Undo your change, back to {was}")))
            .child(
                icon_button("undo", "undo")
                    .size(16.)
                    .on_click(cx.listener(|this, _, _, cx| this.undo(cx))),
            )
            .into_any_element()
    }
}

impl Render for OptionView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().legible();
        let control = self.model(&Live(cx)).control();
        let key = ElementId::from("option");
        let focused = look::keyboard_focused(&key, &self.focus, window, cx);
        let show = focused || self.highlighted;
        let reveal = self
            .body
            .clone()
            .and_then(|body| keys::reveal(&key, show, &body, window, cx));

        let drawn = match control {
            Control::None => Some(self.map_control(&t, window, cx)),
            _ => self.control(control, &t, window, cx),
        };
        // These take the width of the row, under its title.
        let wide = matches!(
            control,
            Control::Themes | Control::Pictures | Control::Chips | Control::None
        );
        let (beside, under) = if wide { (None, drawn) } else { (drawn, None) };
        let toggle = control == Control::Toggle;
        let fill = if self.highlighted {
            // Fields stay visible on it.
            t.raised.opacity(0.5)
        } else {
            t.raised.opacity(0.)
        };

        // A control taller than a line lines up with the title.
        let tall = match control {
            Control::List => true,
            Control::Command | Control::Preset => self.writing || self.model(&Live(cx)).own_value(),
            _ => false,
        };
        let head = div()
            .flex()
            .map(|d| {
                if tall {
                    d.items_start()
                } else {
                    d.items_center()
                }
            })
            .w_full()
            .min_h(t.control_height)
            .gap(t.space_large)
            .child(self.texts(&t, cx).min_h(t.control_height).justify_center())
            .child(
                div()
                    .flex()
                    .flex_none()
                    .map(|d| {
                        if tall {
                            d.items_start()
                        } else {
                            d.items_center()
                        }
                    })
                    .gap(t.space_small)
                    .when(self.changed(), |d| d.child(self.undo_button(cx)))
                    .children(beside),
            );

        let row = div()
            .id(key)
            .relative()
            .w_full()
            .flex()
            .flex_col()
            .gap(t.space_medium)
            .px(t.space_large)
            .py(t.space_medium)
            .track_focus(&self.focus.clone().tab_stop(true))
            .on_key_down(cx.listener(Self::on_key))
            .children(reveal)
            // What a link pointed at is lit for a moment.
            .child(
                div()
                    .absolute()
                    .top(px(INSET))
                    .left(px(INSET))
                    .right(px(INSET))
                    .bottom(px(INSET))
                    .rounded(t.radius_field)
                    .transition("fill", fill, t.fast, ease::linear, |el, fill| el.bg(fill)),
            )
            // The whole row flips its switch.
            .when(toggle, |d| {
                d.cursor_pointer().on_click(cx.listener(|this, _, _, cx| {
                    let on = this.value() == &json!(true);
                    this.send_now(json!(!on), cx);
                }))
            })
            .child(head)
            .children(under.map(|under| div().w_full().child(under)));
        row.when(focused, |d| d.child(keys::ring(t.radius_field, -INSET, &t)))
    }
}

/// A helper component: nothing to register.
pub(crate) fn register(_reg: &mut Registry) {}
