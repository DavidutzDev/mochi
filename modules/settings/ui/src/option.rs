//! `Option.qml`: one option, its title and description, and the control its
//! kind calls for. A helper component, not a view: the panel builds one
//! [`OptionView`] per option (QML's `Option`) and listens to its
//! [`OptionEvent`]s.
//!
//! An option changed here has a dot and, on hover, a button back to what
//! the files say. A theme option goes out as it moves, at most every 50 ms;
//! any other waits until it stops changing for 400 ms, since it restarts its
//! module. `Popup` asks the panel for a menu, the font list or the color
//! picker, which it draws over everything; the panel then reads the menu
//! through [`OptionView::choices`], [`OptionView::is_picked`],
//! [`OptionView::pick`] and the rest, as `Panel.qml` reads `popupOwner`.
//!
//! A text or a list whose values come from somewhere, its `source`, picks
//! them from a menu: apps (from the desktop entries, `kit::icons`), audio
//! devices, tray apps, players, control center cards, modules, time zones.
//! A command picks a module, then one of its actions, then its arguments. A
//! file is typed or picked with the desktop's file chooser. A map has a
//! heading and its entries' options as nested `OptionView`s.

mod model;

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::OnceLock;
use std::time::Duration;

use gpui::{
    AnyElement, App, AppContext as _, Bounds, Context, Div, Entity, EventEmitter, FontWeight, Hsla,
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Task, TextRun, WeakEntity, Window,
    canvas, div, font, prelude::FluentBuilder as _, px, relative,
};
use mochi_ui_kit::button::{action_button, button, icon_button};
use mochi_ui_kit::icons;
use mochi_ui_kit::outputs::Outputs;
use mochi_ui_kit::segmented::{SegmentOption, segmented};
use mochi_ui_kit::slider::slider;
use mochi_ui_kit::switch::switch;
use mochi_ui_kit::text_field::TextAlign;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::theme::{Fonts, LINE_HEIGHT, Theme, parse_color};
use mochi_ui_kit::{ActiveTheme as _, DaemonExt as _, Registry, Value, ease};
use mochi_ui_kit::{Daemon, TransitionExt as _};
use serde_json::json;

pub(crate) use crate::entry::{Entry, EntryEvent};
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

// design: Option.qml's control widths.
const DROP_WIDTH: f32 = 180.;
const WIDE: f32 = 240.;
const LIST_WIDTH: f32 = 280.;
const SLIDER_WIDTH: f32 = 160.;
const SLIDER_ENTRY: f32 = 64.;
const NUMBER_ENTRY: f32 = 84.;
const COLOR_ENTRY: f32 = 110.;
const FILE_ENTRY: f32 = 200.;
const TIME_BUTTON: f32 = 76.;
const MODULE_BUTTON: f32 = 120.;
const ACTION_BUTTON: f32 = 128.;
const ARG_NAME: f32 = 72.;
const ARG_CONTROL: f32 = 200.;
const SEGMENT_MIN: f32 = 76.;
const CHIP_HEIGHT: f32 = 26.;
const DOT: f32 = 6.;
const CHEVRON: f32 = 12.;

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

/// One option. QML's `Option`.
pub(crate) struct OptionView {
    field: Value,
    /// Shown before the title while searching, like "CPU".
    prefix: SharedString,
    error: SharedString,
    highlighted: bool,
    /// What's on the way to the daemon; `None` shows the daemon's value.
    pending: Option<Value>,
    /// Which menu the panel shows for it: `value`, `module`, `action`,
    /// `suggest`, `key`, `hour`, `minute` or `arg:<n>`.
    menu: String,
    sending: Option<Task<()>>,
    settle: Option<Task<()>>,
    place_search: Option<Task<()>>,
    hovered: bool,
    anchors: HashMap<String, Anchor>,
    entries: HashMap<String, Entity<Entry>>,
    nested: HashMap<(String, usize), Entity<OptionView>>,
    subscriptions: Vec<Subscription>,
    this: WeakEntity<Self>,
}

impl EventEmitter<OptionEvent> for OptionView {}

impl OptionView {
    pub fn new(field: Value, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        Daemon::watch_state("settings", cx);
        Self {
            field,
            prefix: SharedString::default(),
            error: SharedString::default(),
            highlighted: false,
            pending: None,
            menu: "value".into(),
            sending: None,
            settle: None,
            place_search: None,
            hovered: false,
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
        if self.field == field {
            return;
        }
        self.field = field;
        if self.sending.is_none() && self.settle.is_none() {
            self.pending = None;
        }
        cx.notify();
    }

    pub fn set_prefix(&mut self, prefix: impl Into<SharedString>, cx: &mut Context<Self>) {
        let prefix = prefix.into();
        if self.prefix != prefix {
            self.prefix = prefix;
            cx.notify();
        }
    }

    pub fn set_error(&mut self, error: impl Into<SharedString>, cx: &mut Context<Self>) {
        let error = error.into();
        if self.error != error {
            self.error = error;
            cx.notify();
        }
    }

    pub fn set_highlighted(&mut self, highlighted: bool, cx: &mut Context<Self>) {
        if self.highlighted != highlighted {
            self.highlighted = highlighted;
            cx.notify();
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

    fn path(&self) -> String {
        self.field
            .get("path")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    }

    fn theme_option(&self) -> bool {
        self.path().starts_with("theme.")
    }

    // The menu the panel draws for it, as `Panel.qml` reads `popupOwner`.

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
            Picked::Send(value) => self.send_now(value, cx),
            Picked::AddKey(key) => self.add_key(&key, cx),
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
        self.send(&value, cx);
        self.pending = Some(value);
        cx.notify();
    }

    fn add_key(&mut self, key: &str, cx: &mut Context<Self>) {
        let name = key.trim();
        if name.is_empty() || self.value().get(name).is_some() {
            return;
        }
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

    fn open_menu(&mut self, menu: &str, anchor: &str, cx: &mut Context<Self>) {
        self.menu = menu.to_owned();
        // Time zones have a picker of their own, with a search.
        let timezone = self.field.get("source").and_then(Value::as_str) == Some("timezone");
        let kind = if menu == "value" && timezone {
            "zones"
        } else {
            "choice"
        };
        self.popup(kind, anchor, cx);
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
                // design: Option.qml draws only the color's hex in monospace.
                let mono = role == "color";
                // design: Option.qml's horizontalAlignment, right for the
                // slider's number and centered in the stepper.
                let align = match role {
                    "slider" => TextAlign::Right,
                    "number" => TextAlign::Center,
                    _ => TextAlign::Left,
                };
                let entry = cx.new(|cx| {
                    let mut entry = Entry::new(window, cx);
                    entry.set_mono(mono, cx);
                    entry.set_align(align, cx);
                    entry
                });
                let role_name = role.to_owned();
                self.subscriptions.push(cx.subscribe(
                    &entry,
                    move |this, entry, event: &EntryEvent, cx| {
                        if let EntryEvent::Accepted(text) = event {
                            this.accepted(&role_name, text, &entry, cx);
                        }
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
        let known = Live(cx);
        let m = self.model(&known);
        match role {
            "slider" | "number" => {
                if let Some(value) = m.typed(text) {
                    self.send_now(value, cx);
                }
            }
            "text" | "preset" => self.send_now(json!(text), cx),
            "file" | "color" => self.send_now(json!(text.trim()), cx),
            "list" => {
                let item = text.trim().to_owned();
                let added = m.list_item(&item);
                let mut list = m.value.as_array().cloned().unwrap_or_default();
                entry.update(cx, |entry, cx| entry.clear(cx));
                if item.is_empty() {
                    return;
                }
                if let Some(added) = added {
                    list.push(added);
                    self.send_now(Value::Array(list), cx);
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
        let option = cx.new(|cx| OptionView::new(field, window, cx));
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

/// QML's `Text` in the theme's family.
fn label_text(text: impl Into<SharedString>, size: Pixels, color: Hsla, t: &Theme) -> Div {
    div()
        .font_family(t.font_family.clone())
        .text_size(size)
        .line_height(relative(LINE_HEIGHT))
        .text_color(color)
        .child(text.into())
}

/// How wide `text` is in the segments' font: body size, demibold.
fn label_width(text: &str, t: &Theme, window: &Window) -> f32 {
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

/// A button that opens a menu: its text, and a chevron. `DropButton` in
/// `Option.qml`.
fn drop_button(
    id: impl Into<SharedString>,
    text: impl Into<SharedString>,
    muted: bool,
    enabled: bool,
    anchor: &Anchor,
    t: &Theme,
) -> gpui::Stateful<Div> {
    let id: SharedString = id.into();
    div()
        .id(id)
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .h(t.control_height)
        .w(px(DROP_WIDTH))
        .pl(t.space_medium)
        .pr(t.space_medium)
        .gap(t.space_small)
        .rounded(t.control_height / 2.)
        .bg(t.raised)
        .when(enabled, |d| {
            let lit = t.highlight;
            d.cursor_pointer().hover(move |s| s.bg(lit))
        })
        .when(!enabled, |d| d.opacity(0.4))
        .child(tracked(anchor))
        .child(
            label_text(
                text,
                t.text_body,
                if muted { t.muted } else { t.foreground },
                t,
            )
            .flex_1()
            .min_w_0()
            .truncate(),
        )
        .child(symbol("expand_more").size(CHEVRON).color(t.muted))
}

/// A field of `width` pixels holding `entry`.
fn sized(entry: Entity<Entry>, width: f32) -> Div {
    div().flex_none().w(px(width)).child(entry)
}

impl OptionView {
    fn control(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = cx.theme().clone();
        let known = Live(cx);
        let m = self.model(&known);
        let control = m.control();
        let value = m.value.clone();
        let path = self.path();
        let element = match control {
            Control::None => return None,
            Control::Toggle => switch("toggle", value == json!(true))
                .on_toggle(
                    self.handler(|this, checked: bool, cx| this.send_now(json!(checked), cx)),
                )
                .into_any_element(),
            Control::Segments => {
                let choices = m.choices();
                let widest = choices
                    .iter()
                    .map(|choice| label_width(&choice.label, &t, window))
                    .fold(0f32, f32::max);
                let each = SEGMENT_MIN.max(widest + f32::from(t.space_large) * 2.);
                let current = value.as_str().unwrap_or_default().to_owned();
                let options = choices
                    .into_iter()
                    .map(|choice| SegmentOption::new(choice.value, choice.label))
                    .collect::<Vec<_>>();
                let count = options.len() as f32;
                segmented("segments", options, current)
                    .w(px(count * each))
                    .h(t.control_height)
                    .on_pick({
                        let this = self.this.clone();
                        move |picked: &str, _, cx| {
                            let value = if picked.is_empty() {
                                Value::Null
                            } else {
                                json!(picked)
                            };
                            let _ = this.update(cx, |this, cx| this.send_now(value, cx));
                        }
                    })
                    .into_any_element()
            }
            Control::Dropdown => {
                let shown = model::label(value.as_str().unwrap_or_default());
                let anchor = self.anchor("value");
                drop_button("dropdown", shown, false, true, &anchor, &t)
                    .on_click(cx.listener(|this, _, _, cx| this.open_menu("value", "value", cx)))
                    .into_any_element()
            }
            Control::Font => {
                // The font's name, in that font; red when it isn't installed.
                let family = value.as_str().unwrap_or_default().to_owned();
                let missing = !family.is_empty() && !Fonts::has(&family, cx);
                let anchor = self.anchor("font");
                let shown = if family.is_empty() {
                    "Default".to_owned()
                } else {
                    family.clone()
                };
                let face = if family.is_empty() {
                    t.font_family.clone()
                } else {
                    SharedString::from(family)
                };
                let lit = t.highlight;
                div()
                    .id("font")
                    .relative()
                    .flex()
                    .flex_none()
                    .items_center()
                    .w(px(WIDE))
                    .h(t.control_height)
                    .pl(t.space_medium)
                    .pr(t.space_medium)
                    .gap(t.space_small)
                    .rounded(t.control_height / 2.)
                    .bg(t.raised)
                    .hover(move |s| s.bg(lit))
                    .cursor_pointer()
                    .child(tracked(&anchor))
                    .child(
                        label_text(
                            shown,
                            t.text_body,
                            if missing { t.danger } else { t.foreground },
                            &t,
                        )
                        .font_family(face)
                        .flex_1()
                        .min_w_0()
                        .truncate(),
                    )
                    .child(symbol("expand_more").size(CHEVRON).color(t.muted))
                    .on_click(cx.listener(|this, _, _, cx| this.popup("font", "font", cx)))
                    .into_any_element()
            }
            Control::Slider => {
                let fraction = m.fraction(&value);
                let reset = m.reset_fraction();
                let shown = if value.is_null() {
                    String::new()
                } else {
                    model::js_string(&value)
                };
                let entry = self.entry("slider", &shown, "", window, cx);
                div()
                    .flex()
                    .items_center()
                    .gap(t.space_small)
                    .child(
                        slider("slider", fraction)
                            .thickness(4.) // design: Option.qml's slider
                            .fill(t.accent)
                            .reset(reset)
                            .w(px(SLIDER_WIDTH))
                            .on_moved(self.handler(|this, at: f32, cx| {
                                let value = this.model(&Live(cx)).snap(at);
                                this.send_soon(value, cx)
                            }))
                            .on_released(self.handler(|this, at: f32, cx| {
                                let value = this.model(&Live(cx)).snap(at);
                                this.send_now(value, cx)
                            })),
                    )
                    .child(sized(entry, SLIDER_ENTRY))
                    .into_any_element()
            }
            Control::Number => {
                let shown = if value.is_null() {
                    String::new()
                } else {
                    model::js_string(&value)
                };
                let placeholder = if m.optional() { "Auto" } else { "" };
                let entry = self.entry("number", &shown, placeholder, window, cx);
                div()
                    .flex()
                    .items_center()
                    .gap(t.space_tiny)
                    .child(
                        icon_button("less", "remove")
                            .size(14.)
                            .on_click(cx.listener(|this, _, _, cx| {
                                let value = this.model(&Live(cx)).stepped(-1.);
                                this.send_soon(value, cx)
                            })),
                    )
                    .child(sized(entry, NUMBER_ENTRY))
                    .child(icon_button("more", "add").size(14.).on_click(cx.listener(
                        |this, _, _, cx| {
                            let value = this.model(&Live(cx)).stepped(1.);
                            this.send_soon(value, cx)
                        },
                    )))
                    .into_any_element()
            }
            Control::Text => {
                let shown = value.as_str().unwrap_or_default().to_owned();
                let placeholder = if m.default() == &json!("") {
                    "Default"
                } else {
                    ""
                };
                let entry = self.entry("text", &shown, placeholder, window, cx);
                sized(entry, WIDE).into_any_element()
            }
            Control::Time => {
                let [hour, minute] = m.time();
                let hour_anchor = self.anchor("hour");
                let minute_anchor = self.anchor("minute");
                div()
                    .flex()
                    .items_center()
                    .gap(t.space_tiny)
                    .child(
                        drop_button("hour", hour, false, true, &hour_anchor, &t)
                            .w(px(TIME_BUTTON))
                            .on_click(
                                cx.listener(|this, _, _, cx| this.open_menu("hour", "hour", cx)),
                            ),
                    )
                    .child(label_text(":", t.text_body, t.muted, &t))
                    .child(
                        drop_button("minute", minute, false, true, &minute_anchor, &t)
                            .w(px(TIME_BUTTON))
                            .on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.open_menu("minute", "minute", cx)
                                }),
                            ),
                    )
                    .into_any_element()
            }
            Control::Preset => {
                let shown = m.preset_label();
                let text = value.as_str().unwrap_or_default().to_owned();
                let anchor = self.anchor("suggest");
                let entry = self.entry("preset", &text, "Or type your own", window, cx);
                div()
                    .flex()
                    .flex_col()
                    .w(px(WIDE))
                    .gap(t.space_tiny)
                    .child(
                        drop_button("preset", shown, false, true, &anchor, &t)
                            .w_full()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open_menu("suggest", "suggest", cx)
                            })),
                    )
                    .child(div().w_full().child(entry))
                    .into_any_element()
            }
            Control::File => {
                let choosing = cx
                    .daemon()
                    .state("settings")
                    .and_then(|settings| settings.get("choosing"))
                    .and_then(Value::as_str)
                    == Some(path.as_str());
                let shown = value.as_str().unwrap_or_default().to_owned();
                let placeholder = if m.default() == &json!("") {
                    "Default"
                } else {
                    ""
                };
                let entry = self.entry("file", &shown, placeholder, window, cx);
                div()
                    .flex()
                    .items_center()
                    .gap(t.space_small)
                    .child(sized(entry, FILE_ENTRY))
                    .child(
                        action_button("choose", window, cx)
                            .text(if choosing { "Choosing…" } else { "Choose…" })
                            .icon("folder_open")
                            .on_click(move |_, _, cx| {
                                cx.daemon()
                                    .command("settings", "choose-file", [path.clone()])
                            }),
                    )
                    .into_any_element()
            }
            Control::Color => {
                let shown = value.as_str().unwrap_or_default().to_owned();
                let swatch = parse_color(&shown)
                    .map(Hsla::from)
                    .unwrap_or_else(gpui::transparent_black);
                let anchor = self.anchor("color");
                let entry = self.entry("color", &shown, "", window, cx);
                div()
                    .flex()
                    .items_center()
                    .gap(t.space_small)
                    .child(
                        div()
                            .id("swatch")
                            .relative()
                            .flex_none()
                            .size(t.control_height)
                            .rounded(t.radius_control)
                            .bg(swatch)
                            .border_1()
                            .border_color(t.highlight)
                            .cursor_pointer()
                            .child(tracked(&anchor))
                            .on_click(
                                cx.listener(|this, _, _, cx| this.popup("color", "color", cx)),
                            ),
                    )
                    .child(sized(entry, COLOR_ENTRY))
                    .into_any_element()
            }
            Control::Pick => {
                let (shown, muted) = m.pick_label();
                let anchor = self.anchor("value");
                drop_button("pick", shown, muted, true, &anchor, &t)
                    .w(px(WIDE))
                    .on_click(cx.listener(|this, _, _, cx| this.open_menu("value", "value", cx)))
                    .into_any_element()
            }
            Control::List => self.list_control(&t, window, cx),
            Control::Command => self.command_control(&t, window, cx),
            Control::Table => button("toml")
                .text("Edit as TOML")
                .icon("code")
                .on_click(cx.listener(|_, _, _, cx| cx.emit(OptionEvent::EditToml)))
                .into_any_element(),
        };
        Some(element)
    }

    /// A handler for a kit control that hands over a value.
    fn handler<T: 'static>(
        &self,
        f: impl Fn(&mut Self, T, &mut Context<Self>) + 'static,
    ) -> impl Fn(T, &mut Window, &mut App) + 'static {
        let this = self.this.clone();
        move |value, _, cx| {
            let _ = this.update(cx, |this, cx| f(this, value, cx));
        }
    }

    /// A list: its items as chips, and ways to add: a menu, ready-made
    /// commands, the file chooser, or typing.
    fn list_control(
        &mut self,
        t: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let known = Live(cx);
        let m = self.model(&known);
        let items: Vec<Value> = m.value.as_array().cloned().unwrap_or_default();
        let labels: Vec<String> = items.iter().map(|item| m.label_for(item)).collect();
        let source = m.source();
        let picks = m.picks();
        let suggested = !m.suggestions().is_empty();
        let folder = self.field.get("filter").and_then(Value::as_str) == Some("folder");
        let path = self.path();
        let choosing = cx
            .daemon()
            .state("settings")
            .and_then(|settings| settings.get("choosing"))
            .and_then(Value::as_str)
            == Some(path.as_str());
        let typed = !picks || source == "file";
        let placeholder = if suggested {
            "Or type a word…"
        } else {
            "Add…"
        };
        let entry = typed.then(|| self.entry("list", "", placeholder, window, cx));
        let value_anchor = self.anchor("value");
        let suggest_anchor = self.anchor("suggest");

        let chips = labels.into_iter().enumerate().map(|(index, shown)| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .h(px(CHIP_HEIGHT))
                .pl(t.space_small)
                .gap(t.space_small)
                .rounded(px(CHIP_HEIGHT / 2.))
                .bg(t.raised)
                .child(label_text(shown, t.text_caption, t.foreground, t).whitespace_nowrap())
                .child(
                    icon_button(("remove", index), "close")
                        .size(12.)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let mut list: Vec<Value> =
                                this.value().as_array().cloned().unwrap_or_default();
                            if index < list.len() {
                                list.remove(index);
                            }
                            this.send_now(Value::Array(list), cx);
                        })),
                )
        });

        div()
            .flex()
            .flex_col()
            .w(px(LIST_WIDTH))
            .gap(t.space_tiny)
            .when(!items.is_empty(), |d| {
                d.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .w_full()
                        .gap(t.space_tiny)
                        .children(chips),
                )
            })
            // Values from the menu, several at a time.
            .when(picks && source != "file", |d| {
                d.child(
                    drop_button("add", "Add…", false, true, &value_anchor, t)
                        .w_full()
                        .on_click(
                            cx.listener(|this, _, _, cx| this.open_menu("value", "value", cx)),
                        ),
                )
            })
            // Ready-made commands, the installed ones.
            .when(suggested, |d| {
                d.child(
                    drop_button(
                        "ready",
                        "Pick a ready-made one…",
                        false,
                        true,
                        &suggest_anchor,
                        t,
                    )
                    .w_full()
                    .on_click(
                        cx.listener(|this, _, _, cx| this.open_menu("suggest", "suggest", cx)),
                    ),
                )
            })
            // Paths, from the desktop's chooser: a folder, or a file.
            .when(source == "file", |d| {
                let text = if choosing {
                    "Choosing…"
                } else if folder {
                    "Add a folder…"
                } else {
                    "Add a file…"
                };
                d.child(
                    action_button("choose", window, cx)
                        .text(text)
                        .icon("folder_open")
                        .on_click(move |_, _, cx| {
                            cx.daemon()
                                .command("settings", "choose-file", [path.clone()])
                        }),
                )
            })
            .when_some(entry, |d, entry| d.child(div().w_full().child(entry)))
            .into_any_element()
    }

    /// A command: a module, one of its actions, then the action's arguments.
    fn command_control(
        &mut self,
        t: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let known = Live(cx);
        let m = self.model(&known);
        let module = m.command_module();
        let action = m.command_action();
        let set = m.value.as_array().is_some_and(|parts| !parts.is_empty());
        struct Arg {
            name: String,
            kind: String,
            menu: bool,
            value: String,
            label: String,
            help: String,
        }
        let args: Vec<Arg> = m
            .command_args()
            .iter()
            .enumerate()
            .map(|(index, arg)| {
                let kind = arg
                    .pointer("/kind/type")
                    .and_then(Value::as_str)
                    .unwrap_or("string")
                    .to_owned();
                let source = arg
                    .get("source")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let name = arg.get("name").map(model::js_string).unwrap_or_default();
                let optional = arg.get("optional").and_then(Value::as_bool) == Some(true);
                Arg {
                    name: if optional { format!("{name}?") } else { name },
                    menu: kind == "choice" || !source.is_empty(),
                    kind,
                    value: m.arg_value(index),
                    label: m.arg_label(index),
                    help: arg
                        .get("help")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                }
            })
            .collect();
        let module_anchor = self.anchor("module");
        let action_anchor = self.anchor("action");

        let mut rows = Vec::new();
        for (index, arg) in args.into_iter().enumerate() {
            let menu = format!("arg:{index}");
            let control = if arg.menu {
                let anchor = self.anchor(&menu);
                drop_button(
                    SharedString::from(format!("arg-{index}")),
                    arg.label,
                    arg.value.is_empty(),
                    true,
                    &anchor,
                    t,
                )
                .w(px(ARG_CONTROL))
                .on_click(cx.listener(move |this, _, _, cx| this.open_menu(&menu, &menu, cx)))
                .into_any_element()
            } else if arg.kind == "bool" {
                let on = ["on", "true", "yes"].contains(&arg.value.as_str());
                switch(("arg-switch", index), on)
                    .on_toggle(self.handler(move |this, checked: bool, cx| {
                        this.set_arg(index, if checked { "on" } else { "off" }, cx)
                    }))
                    .into_any_element()
            } else {
                let entry = self.entry(&menu, &arg.value, &arg.help, window, cx);
                // design: Option.qml right-aligns a number argument.
                let align = if arg.kind == "int" || arg.kind == "float" {
                    TextAlign::Right
                } else {
                    TextAlign::Left
                };
                entry.update(cx, |entry, cx| entry.set_align(align, cx));
                sized(entry, ARG_CONTROL).into_any_element()
            };
            rows.push(
                div()
                    .flex()
                    .items_center()
                    .gap(t.space_small)
                    .child(
                        label_text(arg.name, t.text_caption, t.muted, t)
                            .w(px(ARG_NAME))
                            .flex_none()
                            .truncate(),
                    )
                    .child(control),
            );
        }

        div()
            .flex()
            .flex_col()
            .w(px(LIST_WIDTH))
            .gap(t.space_tiny)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(t.space_tiny)
                    .child(
                        drop_button(
                            "module",
                            if module.is_empty() {
                                "Nothing".to_owned()
                            } else {
                                model::label(&module)
                            },
                            module.is_empty(),
                            true,
                            &module_anchor,
                            t,
                        )
                        .w(px(MODULE_BUTTON))
                        .on_click(
                            cx.listener(|this, _, _, cx| this.open_menu("module", "module", cx)),
                        ),
                    )
                    .child({
                        let enabled = !module.is_empty();
                        let button = drop_button(
                            "action",
                            if action.is_empty() {
                                "Action…".to_owned()
                            } else {
                                action.clone()
                            },
                            action.is_empty(),
                            enabled,
                            &action_anchor,
                            t,
                        )
                        .w(px(ACTION_BUTTON));
                        if enabled {
                            button.on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.open_menu("action", "action", cx)
                                }),
                            )
                        } else {
                            button
                        }
                    })
                    .when(set, |d| {
                        d.child(
                            icon_button("clear", "close").size(14.).on_click(
                                cx.listener(|this, _, _, cx| this.send_now(json!([]), cx)),
                            ),
                        )
                    }),
            )
            .children(rows)
            .into_any_element()
    }

    /// A table's or map's heading, like "CPU" over its levels.
    fn heading(&self, t: &Theme) -> Div {
        let title = self
            .field
            .get("title")
            .map(model::js_string)
            .unwrap_or_default();
        let description = self
            .field
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        div()
            .flex()
            .flex_col()
            .w_full()
            .gap(t.space_tiny)
            .child(
                label_text(title, t.text_body, t.foreground, t)
                    .font_weight(t.weight_title)
                    .whitespace_nowrap(),
            )
            .when(!description.is_empty(), |d| {
                d.child(label_text(description, t.text_caption, t.muted, t))
            })
    }

    /// A map: its heading, each entry's options as rows of their own, and a
    /// way to add one.
    fn render_map(&mut self, t: &Theme, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let known = Live(cx);
        let m = self.model(&known);
        let plain = m.plain_map();
        let keys = m.map_keys();
        let options: Vec<Value> = self
            .field
            .get("entry")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let blocks: Vec<(String, String, Vec<Value>)> = keys
            .iter()
            .map(|key| {
                let title = if m.entry_off(key) {
                    format!("{} · Off", m.key_label(key))
                } else {
                    m.key_label(key)
                };
                let fields = options
                    .iter()
                    .map(|option| m.entry_field(key, option))
                    .collect();
                (key.clone(), title, fields)
            })
            .collect();
        let has_keys = self
            .field
            .get("keys")
            .and_then(Value::as_str)
            .is_some_and(|keys| !keys.is_empty());

        // Keep the nested options of the entries shown, drop the rest.
        let wanted: Vec<(String, usize)> = blocks
            .iter()
            .flat_map(|(key, _, fields)| (0..fields.len()).map(move |i| (key.clone(), i)))
            .collect();
        self.nested.retain(|slot, _| wanted.contains(slot));

        let mut entries = Vec::new();
        for (key, title, fields) in blocks {
            let nested: Vec<Entity<OptionView>> = fields
                .into_iter()
                .enumerate()
                .map(|(index, field)| self.nested_option(&key, index, field, window, cx))
                .collect();
            let remove_key = key.clone();
            entries.push(
                div()
                    .flex()
                    .flex_col()
                    .w_full()
                    .rounded(t.radius_field)
                    .when(!plain, |d| d.bg(t.surface))
                    .when(!plain, |d| {
                        d.child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .h(t.row_height)
                                .px(t.space_medium)
                                .child(
                                    label_text(title, t.text_body, t.foreground, t)
                                        .font_weight(t.weight_title)
                                        .whitespace_nowrap(),
                                )
                                .child(
                                    icon_button(SharedString::from(format!("drop-{key}")), "close")
                                        .size(14.)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.remove_key(&remove_key, cx)
                                        })),
                                ),
                        )
                    })
                    .children(nested),
            );
        }

        let add_anchor = self.anchor("key");
        let add = (!plain).then(|| {
            let placeholder = if has_keys {
                "Or a new one, by name"
            } else {
                "Add one, by name"
            };
            let entry = self.entry("add", "", placeholder, window, cx);
            div()
                .flex()
                .items_center()
                .gap(t.space_small)
                .when(has_keys, |d| {
                    d.child(
                        drop_button("add-key", "Add…", false, true, &add_anchor, t).on_click(
                            cx.listener(|this, _, _, cx| this.open_menu("key", "key", cx)),
                        ),
                    )
                })
                .child(sized(entry, WIDE))
        });

        div()
            .flex()
            .flex_col()
            .w_full()
            .p(t.space_medium)
            .gap(t.space_small)
            .child(self.heading(t))
            .when(!plain && keys.is_empty(), |d| {
                d.child(label_text("None yet.", t.text_caption, t.muted, t))
            })
            .children(entries)
            .children(add)
    }
}

impl Render for OptionView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let kind = self
            .field
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let root = div()
            .id("option")
            .w_full()
            .font_family(t.font_family.clone());
        if kind == "map" {
            return root.child(self.render_map(&t, window, cx));
        }
        if kind == "group" {
            return root.child(
                div()
                    .pt(t.space_medium)
                    .px(t.space_medium)
                    .child(self.heading(&t)),
            );
        }

        let modified = self.field.get("changed").and_then(Value::as_bool) == Some(true);
        let title = self
            .field
            .get("title")
            .map(model::js_string)
            .unwrap_or_default();
        let title = if self.prefix.is_empty() {
            title
        } else {
            format!("{} › {title}", self.prefix)
        };
        let description = self
            .field
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let fill = if self.highlighted {
            t.raised
        } else if self.hovered {
            t.surface
        } else {
            gpui::transparent_black()
        };
        let control = self.control(window, cx);
        let path = self.path();

        let texts = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(px(2.)) // design: Option.qml's spacing under the title
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(t.space_small)
                    .when(modified, |d| {
                        d.child(div().size(px(DOT)).rounded_full().bg(t.accent))
                    })
                    .child(
                        label_text(title, t.text_body, t.foreground, &t)
                            .font_weight(t.weight_label)
                            .whitespace_nowrap(),
                    ),
            )
            .when(!description.is_empty(), |d| {
                d.child(label_text(description, t.text_caption, t.muted, &t).line_clamp(4))
            })
            .when(!self.error.is_empty(), |d| {
                d.child(label_text(self.error.clone(), t.text_caption, t.danger, &t))
            });

        let controls = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(t.space_small)
            .when(modified, |d| {
                d.child(
                    div().opacity(if self.hovered { 1. } else { 0. }).child(
                        icon_button("reset", "restart_alt")
                            .size(16.)
                            .on_click(move |_, _, cx| {
                                cx.daemon().command("settings", "reset", [path.clone()])
                            }),
                    ),
                )
            })
            .children(control);

        root.relative()
            .flex()
            .items_center()
            .p(t.space_medium)
            .gap(t.space_medium)
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                this.hovered = *hovered;
                cx.notify();
            }))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .rounded(t.radius_field)
                    .transition("fill", fill, t.fast, ease::linear, |el, fill| el.bg(fill)),
            )
            .child(texts)
            .child(controls)
    }
}

/// A helper component: nothing to register.
pub(crate) fn register(_reg: &mut Registry) {}
