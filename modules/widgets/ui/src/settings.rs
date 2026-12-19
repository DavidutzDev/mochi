//! `Settings.qml`: the selected widget's settings, as a form made from what
//! it declares: its looks, when it has more than one, then a switch for an
//! on-off setting, segments for a few choices and chips for more, a field
//! otherwise, leaving out those its look doesn't use. Each change goes to
//! the module at once. With more than one monitor, a choice of monitor sends
//! the widget to another one.
//!
//! A helper of `Desktop`, not a view the daemon names: the desktop makes one
//! `Entity<Settings>` and calls [`Settings::set_target`] with the drawer's
//! [`Host`] and the selected widget's frame, in the desktop's coordinates.
//! It draws itself beside that frame, over the drawer.

// Nothing calls these until `desktop.rs` (U18) hosts the card; the merge
// drops this.
#![allow(dead_code)]

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Bounds, Context, Entity, Focusable as _,
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Window, div, px, relative,
};
use mochi_ui_kit::button::{Tone, button};
use mochi_ui_kit::edge_light::edge_light;
use mochi_ui_kit::measure::{Measure, measured};
use mochi_ui_kit::outputs::Outputs;
use mochi_ui_kit::segmented::{SegmentOption, segmented};
use mochi_ui_kit::small::panel_header;
use mochi_ui_kit::switch::switch;
use mochi_ui_kit::text_field::{TextEvent, TextField};
use mochi_ui_kit::theme::LINE_HEIGHT;
use mochi_ui_kit::zone_picker::{ZonePicker, ZonePickerEvent};
use mochi_ui_kit::zones::Zone;
use mochi_ui_kit::{ActiveTheme as _, Daemon, DaemonExt as _, Registry, Theme, Value, payload};

use crate::MODULE;
use crate::drawer::{Entry, Host, Layout, Placed, Setting, Variant, chip, factors};

/// How a JavaScript template string shows a setting's value: `${value}`.
pub(crate) fn js_text(value: &Value) -> String {
    match value {
        Value::Null => "null".into(),
        Value::Bool(on) => on.to_string(),
        Value::Number(number) => {
            if let Some(whole) = number.as_i64() {
                whole.to_string()
            } else if let Some(whole) = number.as_u64() {
                whole.to_string()
            } else {
                let float = number.as_f64().unwrap_or(0.);
                if float.fract() == 0. && float.abs() < 1e21 {
                    format!("{}", float as i64)
                } else {
                    format!("{float}")
                }
            }
        }
        Value::String(text) => text.clone(),
        Value::Array(items) => items
            .iter()
            .map(|item| {
                if item.is_null() {
                    String::new()
                } else {
                    js_text(item)
                }
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".into(),
    }
}

/// A setting's value on a widget: its own, else the setting's default.
pub(crate) fn value_of<'a>(widget: &'a Placed, setting: &'a Setting) -> &'a Value {
    widget
        .settings
        .get(&setting.name)
        .filter(|value| !value.is_null())
        .unwrap_or(&setting.default)
}

/// What a text field shows for a value: `${value ?? ""}`.
pub(crate) fn field_text(value: &Value) -> String {
    if value.is_null() {
        String::new()
    } else {
        js_text(value)
    }
}

/// The settings a widget's look uses: all of them, or those its variant
/// names.
pub(crate) fn fields<'a>(spec: &'a Entry, variant: Option<&Variant>) -> Vec<&'a Setting> {
    spec.settings
        .iter()
        .filter(|field| {
            variant
                .and_then(|variant| variant.settings.as_ref())
                .is_none_or(|names| names.contains(&field.name))
        })
        .collect()
}

/// The zones typed so far: the text split at commas, trimmed.
pub(crate) fn parts(text: &str) -> Vec<String> {
    text.split(',').map(|part| part.trim().to_owned()).collect()
}

/// Puts `zone` in place of what's typed after the last comma.
pub(crate) fn pick_zone(text: &str, zone: &str) -> String {
    let mut parts = parts(text);
    if let Some(last) = parts.last_mut() {
        *last = zone.to_owned();
    }
    parts
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}

/// What the zone menu searches for: what's typed after the last comma,
/// while the field has the keyboard, and nothing once that's a zone's whole
/// name.
pub(crate) fn zone_query(text: &str, focused: bool, zones: &[Zone]) -> String {
    let parts = parts(text);
    let typed = parts.last().cloned().unwrap_or_default();
    let whole = zones
        .iter()
        .any(|zone| zone.value.to_lowercase() == typed.to_lowercase());
    if focused && !whole {
        typed
    } else {
        String::new()
    }
}

/// Stand-in for `Place.onScreen` (U18's `place.rs`): the anchor and offsets
/// for a widget sent to a screen `width` by `height`: the same anchor, and
/// the same offsets where the whole widget fits, else the nearest ones that
/// keep it on the screen.
pub(crate) fn on_screen(widget: &Placed, cell: f64, width: f64, height: f64) -> (String, i64, i64) {
    let anchor = widget.anchor.clone().unwrap_or_else(|| "top-left".into());
    let (across, down) = factors(&anchor);
    let clamp = |offset: f64, factor: f64, size: f64, length: f64| {
        let room = size - length;
        let lowest = (-factor * room / cell).ceil();
        let highest = ((1. - factor) * room / cell).floor();
        offset.min(highest).max(lowest)
    };
    let x = clamp(widget.x, across, width, widget.width * cell);
    let y = clamp(widget.y, down, height, widget.height * cell);
    (anchor, x as i64, y as i64)
}

/// Where the card goes beside a frame: right of it when it fits, else left
/// and on screen; down to the frame's top, kept 12 pixels inside.
pub(crate) fn card_origin(
    frame: Bounds<Pixels>,
    card: (f32, f32),
    desktop: (f32, f32),
) -> (f32, f32) {
    let gap = 12.; // design: Settings.qml's distance from the widget and the edges
    let (width, height) = card;
    let right = f32::from(frame.origin.x) + f32::from(frame.size.width) + gap;
    let left = f32::from(frame.origin.x) - width - gap;
    let x = if right + width <= desktop.0 {
        right
    } else {
        left.max(0.)
    };
    let y = f32::from(frame.origin.y)
        .min(desktop.1 - height - gap)
        .max(gap);
    (x, y)
}

/// A monitor as the card offers it, left to right.
#[derive(Debug, Clone, PartialEq)]
struct Screen {
    name: SharedString,
    bounds: Bounds<Pixels>,
}

/// A text field for a string or number setting, and the zone menu under it
/// for a setting whose values come from `timezone`.
struct Input {
    name: String,
    field: Entity<TextField>,
    zones: Option<Entity<ZonePicker>>,
    /// The value the field was last given, to put a new one in.
    shown: String,
    _subscriptions: Vec<Subscription>,
}

pub(crate) struct Settings {
    host: Host,
    /// The selected widget's frame, in the desktop's coordinates.
    frame: Option<Bounds<Pixels>>,
    layout: Layout,
    /// The fields of `inputs_for`, the widget they were made for.
    inputs: Vec<Input>,
    inputs_for: String,
    measure: Measure,
}

impl std::fmt::Debug for Settings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Settings")
            .field("host", &self.host)
            .field("frame", &self.frame)
            .field("inputs_for", &self.inputs_for)
            .finish_non_exhaustive()
    }
}

impl Settings {
    pub(crate) fn new(host: Host, cx: &mut Context<Self>) -> Self {
        Daemon::watch_state(MODULE, cx);
        Outputs::watch(cx);
        Self {
            host,
            frame: None,
            layout: Layout::default(),
            inputs: Vec::new(),
            inputs_for: String::new(),
            measure: Measure::default(),
        }
    }

    /// The desktop's host and the selected widget's frame, or None when no
    /// widget is selected.
    pub(crate) fn set_target(
        &mut self,
        host: Host,
        frame: Option<Bounds<Pixels>>,
        cx: &mut Context<Self>,
    ) {
        let changed = host.output != self.host.output
            || host.size != self.host.size
            || host.selected != self.host.selected
            || frame != self.frame;
        self.host = host;
        self.frame = frame;
        if changed {
            cx.notify();
        }
    }

    /// The selected widget, if it is on this monitor and its module runs.
    fn widget(&self) -> Option<&Placed> {
        if self.host.selected.is_empty() {
            return None;
        }
        self.layout.widgets.iter().find(|widget| {
            widget.id == self.host.selected.as_ref()
                && widget.output == self.host.output.as_ref()
                && widget.running()
        })
    }

    fn spec(&self, widget: &Placed) -> Option<&Entry> {
        self.layout
            .catalog
            .iter()
            .find(|entry| entry.module == widget.module && entry.widget == widget.widget)
    }

    fn zones(&self) -> Option<Vec<Zone>> {
        self.layout
            .timezones
            .as_ref()
            .filter(|zones| !zones.is_null())
            .map(payload)
    }

    /// The real monitors, left to right, then top to bottom.
    fn screens(cx: &App) -> Vec<Screen> {
        let mut screens: Vec<Screen> = Daemon::screens(cx)
            .into_iter()
            .filter_map(|name| {
                let bounds = Outputs::display(&name, cx)?.bounds();
                Some(Screen { name, bounds })
            })
            .collect();
        screens.sort_by(|a, b| {
            a.bounds
                .origin
                .x
                .partial_cmp(&b.bounds.origin.x)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(
                    a.bounds
                        .origin
                        .y
                        .partial_cmp(&b.bounds.origin.y)
                        .unwrap_or(std::cmp::Ordering::Equal),
                )
        });
        screens
    }

    fn set(id: &str, name: &str, value: String, cx: &mut App) {
        cx.daemon()
            .command(MODULE, "set", [id.to_owned(), name.to_owned(), value]);
    }

    /// Sends the widget to another monitor with its anchor and offsets,
    /// moved in as far as it takes to be all on that screen; arranging
    /// follows it there with its settings open.
    fn send(&self, output: &str, cx: &mut App) {
        let Some(widget) = self.widget() else {
            return;
        };
        if output == widget.output {
            return;
        }
        let Some(screen) = Self::screens(cx)
            .into_iter()
            .find(|screen| screen.name.as_ref() == output)
        else {
            return;
        };
        let (anchor, x, y) = on_screen(
            widget,
            f64::from(self.layout.cell()),
            f64::from(screen.bounds.size.width),
            f64::from(screen.bounds.size.height),
        );
        let id = widget.id.clone();
        cx.daemon().command(
            MODULE,
            "move",
            [
                id.clone(),
                output.to_owned(),
                anchor,
                x.to_string(),
                y.to_string(),
            ],
        );
        cx.daemon()
            .command(MODULE, "edit", ["on".to_owned(), output.to_owned(), id]);
    }

    /// Makes the text fields for the widget's settings, keeping those it
    /// already has, and gives each the value it has now unless it's being
    /// typed in.
    fn sync_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(widget) = self.widget().cloned() else {
            self.inputs.clear();
            self.inputs_for.clear();
            return;
        };
        if widget.id != self.inputs_for {
            self.inputs.clear();
            self.inputs_for = widget.id.clone();
        }
        let Some(spec) = self.spec(&widget).cloned() else {
            self.inputs.clear();
            return;
        };
        let variant = spec
            .variants
            .iter()
            .find(|variant| Some(&variant.id) == widget.variant.as_ref());
        let texts: Vec<&Setting> = fields(&spec, variant)
            .into_iter()
            .filter(|field| matches!(field.kind.as_str(), "string" | "int" | "float"))
            .collect();
        self.inputs
            .retain(|input| texts.iter().any(|field| field.name == input.name));
        let zones = self.zones();
        for field in texts {
            let text = field_text(value_of(&widget, field));
            if !self.inputs.iter().any(|input| input.name == field.name) {
                let zoned = field.source.as_deref() == Some("timezone");
                let input = self.make_input(&field.name, zoned, window, cx);
                self.inputs.push(input);
            }
            let Some(input) = self
                .inputs
                .iter_mut()
                .find(|input| input.name == field.name)
            else {
                continue;
            };
            if let Some(picker) = &input.zones {
                let zones = zones.clone();
                picker.update(cx, |picker, cx| picker.set_zones(zones, cx));
            }
            let focused = input.field.read(cx).is_focused(window);
            if input.shown != text && !focused {
                input.shown = text.clone();
                input.field.update(cx, |field, cx| field.set_text(text, cx));
            }
        }
    }

    fn make_input(
        &mut self,
        name: &str,
        zoned: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Input {
        let field = cx.new(TextField::new);
        let zones = zoned.then(|| {
            cx.new(|cx| {
                let mut picker = ZonePicker::new(window, cx);
                picker.set_search_field(false, cx);
                picker.set_limit(5, cx);
                picker
            })
        });
        let mut subscriptions = Vec::new();
        let key = name.to_owned();
        subscriptions.push(cx.subscribe_in(&field, window, {
            let key = key.clone();
            move |this, _, event, window, cx| this.on_field(&key, *event, window, cx)
        }));
        let focus = field.read(cx).focus_handle(cx);
        subscriptions.push(cx.on_focus(&focus, window, {
            let key = key.clone();
            move |this, window, cx| this.refresh_zones(&key, window, cx)
        }));
        // Saved when leaving the field, as `editingFinished`.
        subscriptions.push(cx.on_blur(&focus, window, {
            let key = key.clone();
            move |this, window, cx| {
                this.commit(&key, cx);
                this.refresh_zones(&key, window, cx);
            }
        }));
        if let Some(picker) = &zones {
            subscriptions.push(cx.subscribe_in(picker, window, {
                let key = key.clone();
                move |this, _, event, window, cx| {
                    if let ZonePickerEvent::Picked(zone) = event {
                        this.pick(&key, zone, window, cx);
                    }
                }
            }));
        }
        Input {
            name: key,
            field,
            zones,
            shown: String::new(),
            _subscriptions: subscriptions,
        }
    }

    fn input(&self, name: &str) -> Option<&Input> {
        self.inputs.iter().find(|input| input.name == name)
    }

    fn on_field(
        &mut self,
        name: &str,
        event: TextEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(input) = self.input(name) else {
            return;
        };
        let picker = input.zones.clone();
        match event {
            TextEvent::Changed => self.refresh_zones(name, window, cx),
            // Up and Down move in the zones' menu.
            TextEvent::Down | TextEvent::Up => {
                let step = if event == TextEvent::Down { 1 } else { -1 };
                if let Some(picker) = picker {
                    picker.update(cx, |picker, cx| picker.move_mark(step, cx));
                }
            }
            // Enter takes the zone marked, or saves.
            TextEvent::Submit => {
                let taken = picker.is_some_and(|picker| {
                    picker.update(cx, |picker, cx| {
                        !picker.rows().is_empty() && picker.accept(cx)
                    })
                });
                if !taken {
                    self.commit(name, cx);
                }
            }
            TextEvent::Escape => {}
        }
    }

    /// Saves what's typed when it differs from the value.
    fn commit(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(widget) = self.widget().cloned() else {
            return;
        };
        let Some(spec) = self.spec(&widget) else {
            return;
        };
        let Some(setting) = spec.settings.iter().find(|field| field.name == name) else {
            return;
        };
        let now = field_text(value_of(&widget, setting));
        let Some(input) = self.input(name) else {
            return;
        };
        let text = input.field.read(cx).text().to_owned();
        if text != now {
            Self::set(&widget.id, name, text, cx);
        }
    }

    /// Puts a zone from the menu in place of what's typed after the last
    /// comma, and saves.
    fn pick(&mut self, name: &str, zone: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.widget().map(|widget| widget.id.clone()) else {
            return;
        };
        let Some(input) = self.input(name) else {
            return;
        };
        let field = input.field.clone();
        let text = pick_zone(field.read(cx).text(), zone);
        field.update(cx, |field, cx| field.set_text(text.clone(), cx));
        Self::set(&id, name, text, cx);
        self.refresh_zones(name, window, cx);
    }

    /// The zone menu follows what's typed, and the zones already in the
    /// field are marked.
    fn refresh_zones(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(input) = self.input(name) else {
            return;
        };
        let Some(picker) = input.zones.clone() else {
            return;
        };
        let text = input.field.read(cx).text().to_owned();
        let focused = input.field.read(cx).is_focused(window);
        let zones = self.zones().unwrap_or_default();
        let query = zone_query(&text, focused, &zones);
        let chosen: Vec<String> = parts(&text)
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect();
        picker.update(cx, |picker, cx| {
            picker.set_chosen(chosen, cx);
            picker.set_query(query, cx);
        });
        cx.notify();
    }
}

/// A setting's name, and what it does under it.
fn label(name: &str, description: &str, t: &Theme) -> impl IntoElement {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(2.)) // design: Settings.qml's label spacing
        .child(t.text(name.to_owned()).font_weight(t.weight_title))
        .when(!description.is_empty(), |el| {
            el.child(
                t.text(description.to_owned())
                    .w_full()
                    .whitespace_normal()
                    .text_size(t.text_caption)
                    .text_color(t.muted),
            )
        })
}

impl Settings {
    fn looks(&self, widget: &Placed, spec: &Entry, t: &Theme) -> AnyElement {
        let variant = spec
            .variants
            .iter()
            .find(|variant| Some(&variant.id) == widget.variant.as_ref());
        let description = variant
            .map(|variant| variant.description.clone())
            .unwrap_or_default();
        let chips = spec.variants.iter().map(|look| {
            let chosen = variant.is_some_and(|variant| variant.id == look.id);
            let id = widget.id.clone();
            let look_id = look.id.clone();
            chip(
                format!("widget-look-{}", look.id),
                look.title.clone(),
                chosen,
                t.control_height - t.space_tiny,
                t.space_large + t.space_tiny,
                t,
                move |_, cx| {
                    if !chosen {
                        cx.daemon()
                            .command(MODULE, "variant", [id.clone(), look_id.clone()]);
                    }
                },
            )
        });
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(t.space_small)
            .child(div().w_full().flex().child(label("look", &description, t)))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_wrap()
                    .gap(t.space_small)
                    .children(chips),
            )
            .into_any_element()
    }

    fn field(
        &self,
        widget: &Placed,
        setting: &Setting,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = cx.theme().clone();
        let value = value_of(widget, setting).clone();
        let current = js_text(&value);
        let id = widget.id.clone();
        let name = setting.name.clone();
        let setter = move |value: String, cx: &mut App| Self::set(&id, &name, value, cx);
        let bool_kind = setting.kind == "bool";
        let toggle = bool_kind.then(|| {
            let setter = setter.clone();
            switch(
                SharedString::from(format!("widget-switch-{}", setting.name)),
                value == Value::Bool(true),
            )
            .on_toggle(move |on, _, cx| setter(on.to_string(), cx))
        });
        let mut column = div()
            .flex_none()
            .w_full()
            .flex()
            .flex_col()
            .gap(t.space_small)
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(12.)) // design: Settings.qml's room beside the switch
                    .child(label(
                        &setting.name,
                        setting.description.as_deref().unwrap_or(""),
                        &t,
                    ))
                    .when_some(toggle, |el, toggle| el.child(toggle)),
            );
        let choice = setting.kind == "choice";
        if choice && setting.choices.len() <= 4 {
            let setter = setter.clone();
            let options = setting
                .choices
                .iter()
                .map(|choice| SegmentOption::new(choice.clone(), choice.clone()))
                .collect();
            column = column.child(
                segmented(
                    SharedString::from(format!("widget-choice-{}", setting.name)),
                    options,
                    current.clone(),
                )
                .keyboard(true)
                .w_full()
                .h(px(34.)) // design: Settings.qml's segment height
                .on_pick(move |value, _, cx| setter(value.to_owned(), cx)),
            );
        } else if choice {
            // More than a row of segments holds: chips that wrap, the
            // current one filled, like the looks.
            let chips = setting.choices.iter().enumerate().map(|(index, choice)| {
                let chosen = current == *choice;
                let setter = setter.clone();
                let picked = choice.clone();
                chip(
                    format!("widget-chip-{}-{index}", setting.name),
                    choice.clone(),
                    chosen,
                    t.control_height - t.space_small,
                    t.space_large,
                    &t,
                    move |_, cx| {
                        if !chosen {
                            setter(picked.clone(), cx);
                        }
                    },
                )
            });
            column = column.child(
                div()
                    .w_full()
                    .flex()
                    .flex_wrap()
                    .gap(t.space_tiny)
                    .children(chips),
            );
        }
        if let Some(input) = self.input(&setting.name) {
            let focused = input.field.read(cx).is_focused(window);
            column = column.child(
                div()
                    .w_full()
                    .h(px(34.)) // design: Settings.qml's field height
                    .rounded(t.radius_control)
                    .bg(t.raised)
                    .when(focused, |el| el.border_1().border_color(t.accent))
                    .px(t.space_small)
                    .flex()
                    .items_center()
                    .child(input.field.clone()),
            );
            if let Some(picker) = &input.zones
                && !picker.read(cx).rows().is_empty()
            {
                column = column.child(picker.clone());
            }
        }
        column.into_any_element()
    }

    fn monitors(
        &self,
        widget: &Placed,
        screens: Vec<Screen>,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let options = screens
            .iter()
            .map(|screen| SegmentOption::new(screen.name.to_string(), screen.name.to_string()))
            .collect();
        let this = cx.entity();
        div()
            .flex_none()
            .w_full()
            .flex()
            .flex_col()
            .gap(t.space_small)
            .child(div().w_full().flex().child(label(
                "monitor",
                "The screen it's on; pick another to send it there",
                t,
            )))
            .child(
                segmented("widget-monitor", options, widget.output.clone())
                    .w_full()
                    .h(px(34.)) // design: Settings.qml's segment height
                    .on_pick(move |output, _, cx| {
                        let output = output.to_owned();
                        this.update(cx, |this, cx| this.send(&output, cx));
                    }),
            )
            .into_any_element()
    }
}

impl Render for Settings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.layout = payload(cx.daemon().state(MODULE).unwrap_or(&Value::Null));
        self.sync_inputs(window, cx);
        let t = cx.theme().clone();
        let editing = self.layout.editing_on(&self.host.output);
        let (Some(frame), Some(widget), true) = (self.frame, self.widget().cloned(), editing)
        else {
            return div().into_any_element();
        };
        let spec = self.spec(&widget).cloned().unwrap_or_default();
        let variant = spec
            .variants
            .iter()
            .find(|variant| Some(&variant.id) == widget.variant.as_ref())
            .cloned();
        let fields: Vec<Setting> = fields(&spec, variant.as_ref())
            .into_iter()
            .cloned()
            .collect();
        let screens = Self::screens(cx);
        let width = 300.; // design: Settings.qml's width
        let mut column = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(t.space_medium)
            .child(panel_header("widget-settings-title", spec.title.clone()));
        if spec.variants.len() > 1 {
            column = column.child(self.looks(&widget, &spec, &t));
        }
        if fields.is_empty() {
            column = column.child(
                t.text("It has no settings.")
                    .w_full()
                    .whitespace_normal()
                    .text_color(t.muted),
            );
        }
        for setting in &fields {
            column = column.child(self.field(&widget, setting, window, cx));
        }
        if screens.len() > 1 {
            column = column.child(self.monitors(&widget, screens, &t, cx));
        }
        if !widget.required {
            let id = widget.id.clone();
            let select = self.host.select.clone();
            column = column.child(
                div().flex().child(
                    button("widget-remove")
                        .text("Remove")
                        .icon("trash")
                        .tone(Tone::Danger)
                        .on_click(move |_, window, cx| {
                            cx.daemon().command(MODULE, "remove", [id.clone()]);
                            select(SharedString::default(), window, cx);
                        }),
                ),
            );
        }
        let card = div()
            .id("widget-settings")
            .relative()
            .flex_none()
            .w(px(width))
            .rounded(t.radius_surface)
            .bg(t.background)
            .border_1()
            .border_color(t.border)
            // Clicks here stay here.
            .occlude()
            .on_click(|_, _, cx| cx.stop_propagation())
            .text_size(t.text_body)
            .line_height(relative(LINE_HEIGHT))
            .child(edge_light("widget-settings-light").radius(f32::from(t.radius_surface)))
            .child(div().p(t.padding).child(column));
        let size = self.host.size(window);
        let height = self.measure.height().unwrap_or(0.);
        let (x, y) = card_origin(
            frame,
            (width, height),
            (f32::from(size.width), f32::from(size.height)),
        );
        div()
            .absolute()
            .left(px(x))
            .top(px(y))
            .child(measured(card, &self.measure).notify(cx.entity_id()))
            .into_any_element()
    }
}

/// Not a view the daemon names: `Desktop` hosts it.
pub(crate) fn register(_reg: &mut Registry) {}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, size};
    use serde_json::json;

    fn widget() -> Placed {
        payload(&json!({
            "id": "clock-1", "module": "widgets", "widget": "clock", "variant": "analog",
            "output": "HEADLESS-1", "anchor": "bottom-right", "x": -2, "y": -1,
            "width": 10, "height": 10,
            "settings": { "seconds": true, "zones": null, "scale": 1.5 },
            "view": "Analog", "title": "Clock", "required": false
        }))
    }

    fn spec() -> Entry {
        payload(&json!({
            "module": "widgets", "widget": "clock", "title": "Clock", "category": "Clock",
            "size": [14, 7], "frame": true,
            "settings": [
                { "name": "hours", "kind": "choice", "choices": ["12", "24"], "default": "24" },
                { "name": "seconds", "kind": "bool", "default": false },
                { "name": "zones", "kind": "string", "default": "", "source": "timezone" },
                { "name": "scale", "kind": "float", "default": 1.0 }
            ],
            "variants": [
                { "id": "digital", "title": "Digital", "size": [14, 7], "settings": null },
                { "id": "analog", "title": "Analog", "size": [10, 10], "settings": ["seconds", "zones", "scale"] }
            ]
        }))
    }

    #[test]
    fn values_show_as_javascript_would() {
        assert_eq!(js_text(&json!(true)), "true");
        assert_eq!(js_text(&json!(3)), "3");
        assert_eq!(js_text(&json!(2.0)), "2");
        assert_eq!(js_text(&json!(1.5)), "1.5");
        assert_eq!(js_text(&json!("24")), "24");
        assert_eq!(js_text(&Value::Null), "null");
        assert_eq!(js_text(&json!(["a", null, 2])), "a,,2");
        assert_eq!(field_text(&Value::Null), "");
    }

    #[test]
    fn a_look_keeps_only_its_settings() {
        let spec = spec();
        let names = |fields: Vec<&Setting>| -> Vec<String> {
            fields.into_iter().map(|field| field.name.clone()).collect()
        };
        assert_eq!(
            names(fields(&spec, None)),
            ["hours", "seconds", "zones", "scale"]
        );
        assert_eq!(names(fields(&spec, Some(&spec.variants[0]))).len(), 4);
        assert_eq!(
            names(fields(&spec, Some(&spec.variants[1]))),
            ["seconds", "zones", "scale"]
        );
    }

    #[test]
    fn values_fall_back_to_the_default() {
        let spec = spec();
        let widget = widget();
        assert_eq!(value_of(&widget, &spec.settings[0]), &json!("24"));
        assert_eq!(value_of(&widget, &spec.settings[1]), &json!(true));
        // A null of its own counts as unset, as `??` does.
        assert_eq!(value_of(&widget, &spec.settings[2]), &json!(""));
        assert_eq!(field_text(value_of(&widget, &spec.settings[3])), "1.5");
    }

    #[test]
    fn zones_go_after_the_last_comma() {
        assert_eq!(
            pick_zone("Europe/Paris, tok", "Asia/Tokyo"),
            "Europe/Paris, Asia/Tokyo"
        );
        assert_eq!(pick_zone("", "Asia/Tokyo"), "Asia/Tokyo");
        assert_eq!(
            pick_zone("Europe/Paris,", "Asia/Tokyo"),
            "Europe/Paris, Asia/Tokyo"
        );
        let zones = vec![Zone::new("Asia/Tokyo", "Tokyo", "Japan")];
        assert_eq!(zone_query("Europe/Paris, tok", true, &zones), "tok");
        assert_eq!(zone_query("Europe/Paris, tok", false, &zones), "");
        assert_eq!(zone_query("asia/tokyo", true, &zones), "");
    }

    // Values worked from Place.onScreen by hand.
    #[test]
    fn on_screen_matches_place_js() {
        // A 160 px widget at bottom-right -2, -1 fits a 1280x720 screen as is.
        assert_eq!(
            on_screen(&widget(), 16., 1280., 720.),
            ("bottom-right".into(), -2, -1)
        );
        // Far off to the left on a 1280 wide screen: room is 1120, lowest is
        // ceil(-1120 / 16) = -70.
        let mut far = widget();
        far.x = -100.;
        assert_eq!(on_screen(&far, 16., 1280., 720.).1, -70);
        // Bigger than the screen: starts at the left or top edge.
        let mut big = widget();
        big.anchor = Some("top-left".into());
        big.width = 100.;
        big.x = 5.;
        assert_eq!(on_screen(&big, 16., 1280., 720.).1, 0);
    }

    #[test]
    fn the_card_sits_beside_its_widget() {
        let frame = Bounds::new(point(px(100.), px(5.)), size(px(200.), px(100.)));
        // Room on the right; the top kept 12 in.
        assert_eq!(card_origin(frame, (300., 400.), (1600., 900.)), (312., 12.));
        // No room on the right: on the left, kept on screen.
        let frame = Bounds::new(point(px(1400.), px(800.)), size(px(160.), px(80.)));
        assert_eq!(
            card_origin(frame, (300., 400.), (1600., 900.)),
            (1088., 488.)
        );
    }
}
