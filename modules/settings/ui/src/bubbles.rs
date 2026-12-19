//! `Bubbles.qml`: the bubble editor at the top of the Bubbles page. Every
//! running module that shows bubbles is a chip in the area its bubbles go,
//! the five areas left to right as along the screen's edge, with the
//! island where it sits. Dragging a chip sorts it, moves it to another
//! area, or hides it in the tray under the edge; the arrow keys do the
//! same for the chip with the focus. Clicking one shows its options under
//! the edge. Every change goes to `[bubbles.<module>]` through the
//! settings' `arrange` action.
//!
//! A helper component of the settings panel, not a view the daemon names.
//! The panel (U15) builds it when the Bubbles page shows:
//!
//! ```ignore
//! let bubbles = cx.new(Bubbles::new);
//! ```
//!
//! QML's `popup(owner, anchor)` signal asked the panel for its menu of
//! choices for "Shares a pill with". This port draws that menu itself,
//! in the panel menu's look, so the panel needs nothing for it;
//! [`Bubbles::choices`] and [`Bubbles::pick`] are the owner's side of the
//! contract should the panel's menu take it over.
// Until the merge with U15, nothing in this crate builds these components:
// the panel's page view does. Drop this then.
#![allow(dead_code)]

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Anchor, AnyElement, AnyView, App, AppContext as _, Bounds, Context, Div, DragMoveEvent,
    ElementId, FocusHandle, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _,
    Pixels, Point, Render, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
    anchored, canvas, deferred, div, px,
};
use mochi_ui_kit::button::{Tone, icon_button};
use mochi_ui_kit::list_row::list_row;
use mochi_ui_kit::small::look::{self, Look, Turn};
use mochi_ui_kit::switch::switch;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::theme::Area;
use mochi_ui_kit::{ActiveTheme as _, Daemon, DaemonExt as _, Registry, Theme, Value};

use crate::MODULE;
use crate::bento::js::{items, text, truthy};

/// The five areas, left to right along the edge.
pub(crate) const AREAS: [&str; 5] = ["left", "center-left", "center", "center-right", "right"];

// design: Bubbles.qml's sizes, which have no theme role
const PILL_WIDTH: f32 = 180.;
const CHEVRON: f32 = 12.;
const CLOSE_SIZE: f32 = 14.;
const ROW_LEADING: f32 = 26.;
const MENU_WIDTH: f32 = 220.;
const MENU_MOST: f32 = 360.;
const MENU_DETAIL_ROW: f32 = 44.;
const MENU_ICON: f32 = 18.;
const DRAGGED_OPACITY: f32 = 0.3;
const RING_OUTSET: f32 = 3.;
const OPTIONS_GAP: f32 = 2.;

/// An area's name in the editor.
pub(crate) fn area_name(area: &str) -> &str {
    match area {
        "left" => "Left",
        "center-left" => "Center left",
        "center" => "Center",
        "center-right" => "Center right",
        "right" => "Right",
        other => other,
    }
}

/// The protocol's area as the settings write it.
pub(crate) fn area_key(area: Area) -> &'static str {
    match area {
        Area::Left => "left",
        Area::CenterLeft => "center-left",
        Area::Center => "center",
        Area::CenterRight => "center-right",
        Area::Right => "right",
    }
}

/// A bubble showing now, as the chips read it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Live {
    pub(crate) module: String,
    pub(crate) area: String,
    pub(crate) wide: bool,
}

/// One module's bubbles in the editor.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Chip {
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) icon: String,
    /// The module's own `[bubbles]` home: area, group, order, wide.
    pub(crate) home: Value,
    pub(crate) area: String,
    pub(crate) order: f64,
    pub(crate) shown: bool,
    pub(crate) group: Option<String>,
    pub(crate) wide: bool,
    pub(crate) has_wide: bool,
    pub(crate) merge: bool,
    pub(crate) live: bool,
}

/// `a ?? b` for the strings of two objects.
fn first_text<'a>(values: &[&'a Value]) -> Option<&'a str> {
    values.iter().find_map(|value| value.as_str())
}

/// `chips`: a chip per enabled module that has bubbles, one that says
/// where they go, one showing some now, or one the user placed. Sorted as
/// the bubbles are: by order, then by name.
pub(crate) fn chips(settings: &Value, live: &[Live]) -> Vec<Chip> {
    let placements = &settings["placements"];
    let mut out: Vec<Chip> = items(&settings["modules"])
        .iter()
        .filter(|module| truthy(&module["enabled"]))
        .filter_map(|module| {
            let id = text(&module["id"]).to_owned();
            let home = &module["bubbles"];
            let placed = &placements[id.as_str()];
            let showing = live.iter().find(|bubble| bubble.module == id);
            if !truthy(home) && !truthy(placed) && showing.is_none() {
                return None;
            }
            let area = first_text(&[&placed["area"], &home["area"]])
                .map(str::to_owned)
                .or_else(|| showing.map(|bubble| bubble.area.clone()))
                .unwrap_or_else(|| "right".into());
            let order = placed["order"]
                .as_f64()
                .or_else(|| home["order"].as_f64())
                .unwrap_or(0.);
            Some(Chip {
                title: text(&module["title"]).to_owned(),
                icon: text(&module["icon"]).to_owned(),
                home: home.clone(),
                area,
                order,
                shown: placed["show"] != false,
                group: first_text(&[&placed["group"], &home["group"]]).map(str::to_owned),
                wide: placed["wide"] == true,
                has_wide: home["wide"] == true || showing.is_some_and(|bubble| bubble.wide),
                merge: placed["merge"] != false,
                live: showing.is_some(),
                id,
            })
        })
        .collect();
    out.sort_by(|a, b| {
        a.order
            .total_cmp(&b.order)
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
            .then_with(|| a.title.cmp(&b.title))
    });
    out
}

/// `inArea`: the chips shown in `area`, in order.
pub(crate) fn in_area<'a>(chips: &'a [Chip], area: &str) -> Vec<&'a Chip> {
    chips
        .iter()
        .filter(|chip| chip.shown && chip.area == area)
        .collect()
}

/// The placements `arrange` takes, keeping the order keys were set in,
/// as `JSON.stringify` writes them.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Placements(Vec<(String, Vec<(String, Value)>)>);

impl Placements {
    /// Sets `key` of `module`'s placement, after the keys set before.
    pub(crate) fn set(&mut self, module: &str, key: &str, value: Value) {
        let at = match self.0.iter().position(|(name, _)| name == module) {
            Some(at) => at,
            None => {
                self.0.push((module.to_owned(), Vec::new()));
                self.0.len() - 1
            }
        };
        let keys = &mut self.0[at].1;
        match keys.iter_mut().find(|(name, _)| name == key) {
            Some(entry) => entry.1 = value,
            None => keys.push((key.to_owned(), value)),
        }
    }

    /// The module's placement, replaced by one with only `key`.
    pub(crate) fn only(&mut self, module: &str, key: &str, value: Value) {
        self.0.retain(|(name, _)| name != module);
        self.set(module, key, value);
    }

    pub(crate) fn to_json(&self) -> String {
        let quote = |text: &str| Value::String(text.to_owned()).to_string();
        let modules: Vec<String> = self
            .0
            .iter()
            .map(|(module, keys)| {
                let keys: Vec<String> = keys
                    .iter()
                    .map(|(key, value)| format!("{}:{value}", quote(key)))
                    .collect();
                format!("{}:{{{}}}", quote(module), keys.join(","))
            })
            .collect();
        format!("{{{}}}", modules.join(","))
    }
}

/// `place`: puts `id` at `index` among `area`'s chips, shown, and
/// numbers the area's chips in their new order.
pub(crate) fn place(chips: &[Chip], id: &str, area: &str, index: usize) -> Placements {
    let chip = chips.iter().find(|chip| chip.id == id);
    let mut list: Vec<&str> = in_area(chips, area)
        .into_iter()
        .filter(|entry| entry.id != id)
        .map(|entry| entry.id.as_str())
        .collect();
    list.insert(index.min(list.len()), id);
    let mut placements = Placements::default();
    for (at, module) in list.iter().enumerate() {
        placements.set(module, "order", Value::from(at));
    }
    // Back home, the area needs no setting of its own.
    let home = chip.and_then(|chip| chip.home["area"].as_str());
    placements.set(
        id,
        "area",
        if home == Some(area) {
            Value::Null
        } else {
            Value::from(area)
        },
    );
    placements.set(id, "show", Value::Null);
    placements
}

/// `setHidden`.
pub(crate) fn set_hidden(id: &str, hide: bool) -> Placements {
    let mut placements = Placements::default();
    placements.set(
        id,
        "show",
        if hide {
            Value::Bool(false)
        } else {
            Value::Null
        },
    );
    placements
}

/// `set`: one key of a module's placement.
pub(crate) fn set_key(id: &str, key: &str, value: Value) -> Placements {
    let mut placements = Placements::default();
    placements.set(id, key, value);
    placements
}

/// `step`: one step left or right among its area's chips, and past the
/// ends into the next area. A hidden chip comes back at its area's end.
pub(crate) fn step(chips: &[Chip], id: &str, by: i32, across_areas: bool) -> Option<Placements> {
    let chip = chips.iter().find(|chip| chip.id == id)?;
    if !chip.shown {
        let end = in_area(chips, &chip.area).len();
        return Some(place(chips, id, &chip.area, end));
    }
    let list = in_area(chips, &chip.area);
    let at = list.iter().position(|entry| entry.id == id)? as i32;
    let next = at + by;
    if !across_areas && next >= 0 && (next as usize) < list.len() {
        return Some(place(chips, id, &chip.area, next as usize));
    }
    let here = AREAS.iter().position(|area| *area == chip.area)? as i32;
    let area = AREAS.get(usize::try_from(here + by).ok()?)?;
    let index = if by < 0 {
        in_area(chips, area).len()
    } else {
        0
    };
    Some(place(chips, id, area, index))
}

/// The "Shares a pill with" menu's choices: its own pill, or any other
/// bubble in the same area.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Choice {
    pub(crate) value: String,
    pub(crate) label: String,
    pub(crate) detail: String,
    pub(crate) icon: String,
}

/// The chips in the current one's area other than it.
fn others<'a>(chips: &'a [Chip], current: &Chip) -> Vec<&'a Chip> {
    in_area(chips, &current.area)
        .into_iter()
        .filter(|chip| chip.id != current.id)
        .collect()
}

/// What the pill button says: the bubbles it shares a pill with.
pub(crate) fn pill_label(chips: &[Chip], current: &Chip) -> String {
    let together: Vec<&str> = match current.group.as_deref() {
        Some(group) if !group.is_empty() => others(chips, current)
            .into_iter()
            .filter(|chip| chip.group.as_deref() == Some(group))
            .map(|chip| chip.title.as_str())
            .collect(),
        _ => Vec::new(),
    };
    if together.is_empty() {
        "No other".into()
    } else {
        together.join(", ")
    }
}

pub(crate) fn pill_choices(chips: &[Chip], current: &Chip) -> Vec<Choice> {
    let mut out = vec![Choice {
        value: String::new(),
        label: "No other".into(),
        detail: "A pill of its own".into(),
        icon: String::new(),
    }];
    out.extend(others(chips, current).into_iter().map(|chip| Choice {
        value: chip.id.clone(),
        label: chip.title.clone(),
        detail: String::new(),
        icon: chip.icon.clone(),
    }));
    out
}

/// `pick`: joins the other's pill, which takes the other's id for a
/// group when it has none; "" for a pill of its own.
pub(crate) fn pill_pick(chips: &[Chip], current: &Chip, value: &str) -> Option<Placements> {
    let mut placements = Placements::default();
    if value.is_empty() {
        let home_group = truthy(&current.home["group"]);
        placements.set(
            &current.id,
            "group",
            if home_group {
                Value::from("")
            } else {
                Value::Null
            },
        );
        return Some(placements);
    }
    let other = chips.iter().find(|chip| chip.id == value)?;
    let group = match other.group.as_deref() {
        Some(group) if !group.is_empty() => group.to_owned(),
        _ => other.id.clone(),
    };
    placements.set(&current.id, "group", Value::from(group.as_str()));
    if other.group.as_deref() != Some(group.as_str()) {
        placements.set(&other.id, "group", Value::from(group.as_str()));
    }
    Some(placements)
}

/// Where a dragged chip would land.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Over {
    Tray,
    Zone(usize),
}

/// Where the editor's parts were drawn last, in window coordinates.
#[derive(Clone, Debug, Default)]
pub(crate) struct Layout {
    pub(crate) edge: Option<Bounds<Pixels>>,
    pub(crate) tray: Option<Bounds<Pixels>>,
    pub(crate) zones: [Option<Bounds<Pixels>>; 5],
    pub(crate) chips: HashMap<String, Bounds<Pixels>>,
    pub(crate) pill: Option<Bounds<Pixels>>,
}

/// `target`: what a point is over: the tray, the area nearest to it along
/// the edge, or nothing when it's well above or below the edge.
pub(crate) fn target(
    at: Point<Pixels>,
    layout: &Layout,
    huge: Pixels,
    small: Pixels,
) -> Option<Over> {
    if let Some(tray) = layout.tray
        && at.y >= tray.top()
        && at.y <= tray.bottom()
    {
        return Some(Over::Tray);
    }
    let edge = layout.edge?;
    if at.y < edge.top() - huge || at.y > edge.bottom() + small {
        return None;
    }
    layout
        .zones
        .iter()
        .enumerate()
        .filter_map(|(index, zone)| {
            zone.map(|zone| (index, f32::from((at.x - zone.center().x).abs())))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(index, _)| Over::Zone(index))
}

/// Where in a zone a point drops: before every chip whose middle comes
/// after it, reading left to right and row by row.
pub(crate) fn drop_index(at: Point<Pixels>, others: &[Bounds<Pixels>]) -> usize {
    others
        .iter()
        .filter(|item| {
            let middle = item.center();
            let half = item.size.height / 2.;
            let same_row = (middle.y - at.y).abs() <= half;
            middle.y < at.y - half || (same_row && middle.x < at.x)
        })
        .count()
}

/// What a drag carries: the chip's module and icon.
#[derive(Clone, Debug)]
struct ChipDrag {
    id: String,
    icon: SharedString,
}

/// What follows the pointer while a chip is dragged.
struct Ghost {
    icon: SharedString,
}

impl Render for Ghost {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        div()
            .size(t.idle_height)
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(t.highlight)
            .border_1()
            .border_color(t.accent)
            .child(
                symbol(self.icon.clone())
                    .size(f32::from(t.text_title))
                    .color(t.foreground),
            )
    }
}

/// The chip's name under the pointer, like `BubbleTip`.
struct Tip {
    text: SharedString,
}

impl Render for Tip {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        t.text(self.text.clone())
            .px(t.space_small)
            .py(t.space_tiny)
            .rounded(t.radius_control)
            .bg(t.raised)
            .text_size(t.text_caption)
    }
}

pub(crate) struct Bubbles {
    /// The chip whose options show.
    selected: String,
    /// Each chip's keyboard focus, by module.
    focus: HashMap<String, FocusHandle>,
    /// The chip being dragged, and where it would land.
    dragging: Option<String>,
    over: Option<Over>,
    layout: Rc<RefCell<Layout>>,
    /// The "Shares a pill with" menu.
    menu_open: bool,
    /// The click on the pill that closed its menu, so it doesn't reopen it.
    swallow_click: bool,
    pill_focus: FocusHandle,
}

impl Bubbles {
    pub(crate) fn new(cx: &mut Context<Self>) -> Self {
        Daemon::watch_state(MODULE, cx);
        Daemon::watch_bubbles(cx);
        Self {
            selected: String::new(),
            focus: HashMap::new(),
            dragging: None,
            over: None,
            layout: Rc::default(),
            menu_open: false,
            swallow_click: false,
            pill_focus: cx.focus_handle(),
        }
    }

    fn chips(cx: &App) -> Vec<Chip> {
        let daemon = cx.daemon();
        let mut live: Vec<Live> = Vec::new();
        for bubble in daemon.bubbles() {
            if !live.iter().any(|entry| entry.module == bubble.module) {
                live.push(Live {
                    module: bubble.module.clone(),
                    area: area_key(bubble.area).to_owned(),
                    wide: bubble.wide,
                });
            }
        }
        let settings = daemon.state(MODULE).cloned().unwrap_or(Value::Null);
        chips(&settings, &live)
    }

    fn arrange(placements: &Placements, cx: &App) {
        cx.daemon()
            .command(MODULE, "arrange", [placements.to_json()]);
    }

    /// The menu's choices for "Shares a pill with", for the panel's menu.
    pub(crate) fn choices(&self, cx: &App) -> Vec<Choice> {
        let chips = Self::chips(cx);
        chips
            .iter()
            .find(|chip| chip.id == self.selected)
            .map(|current| pill_choices(&chips, current))
            .unwrap_or_default()
    }

    /// Picks a choice of the "Shares a pill with" menu.
    pub(crate) fn pick(&mut self, value: &str, cx: &mut Context<Self>) {
        let chips = Self::chips(cx);
        if let Some(current) = chips.iter().find(|chip| chip.id == self.selected)
            && let Some(placements) = pill_pick(&chips, current, value)
        {
            Self::arrange(&placements, cx);
        }
        self.menu_open = false;
        cx.notify();
    }

    fn toggle_selected(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.selected == id {
            self.selected.clear();
        } else {
            self.selected = id.to_owned();
        }
        self.menu_open = false;
        cx.notify();
    }

    fn drop_chip(&mut self, id: &str, at: Point<Pixels>, cx: &mut Context<Self>) {
        let t = cx.theme();
        let layout = self.layout.borrow().clone();
        let chips = Self::chips(cx);
        match target(at, &layout, t.space_huge, t.space_small) {
            Some(Over::Tray) => Self::arrange(&set_hidden(id, true), cx),
            Some(Over::Zone(index)) => {
                let area = AREAS[index];
                let others: Vec<Bounds<Pixels>> = in_area(&chips, area)
                    .into_iter()
                    .filter(|chip| chip.id != id)
                    .filter_map(|chip| layout.chips.get(&chip.id).copied())
                    .collect();
                let before = drop_index(at, &others);
                Self::arrange(&place(&chips, id, area, before), cx);
            }
            None => {}
        }
    }

    fn key(&mut self, id: &str, event: &gpui::KeyDownEvent, cx: &mut Context<Self>) {
        let chips = Self::chips(cx);
        let across = event.keystroke.modifiers.shift;
        let shown = chips
            .iter()
            .find(|chip| chip.id == id)
            .map(|chip| chip.shown);
        match event.keystroke.key.as_str() {
            "left" | "right" => {
                let by = if event.keystroke.key == "left" { -1 } else { 1 };
                if let Some(placements) = step(&chips, id, by, across) {
                    Self::arrange(&placements, cx);
                }
            }
            "delete" | "backspace" => {
                if let Some(shown) = shown {
                    Self::arrange(&set_hidden(id, shown), cx);
                }
            }
            "enter" | "space" => self.toggle_selected(id, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn focus_of(&mut self, id: &str, cx: &mut Context<Self>) -> FocusHandle {
        self.focus
            .entry(id.to_owned())
            .or_insert_with(|| cx.focus_handle())
            .clone()
    }

    /// A chip, round like a bubble.
    fn chip(
        &mut self,
        chip: &Chip,
        area: Option<&str>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = cx.theme().clone();
        let focus = self.focus_of(&chip.id, cx);
        let focused = focus.is_focused(window);
        let dragged = cx.has_active_drag() && self.dragging.as_deref() == Some(chip.id.as_str());
        let selected = self.selected == chip.id;
        let layout = self.layout.clone();
        let key = chip.id.clone();
        let this = cx.entity().downgrade();
        let drag = ChipDrag {
            id: chip.id.clone(),
            icon: chip.icon.clone().into(),
        };
        let title: SharedString = chip.title.clone().into();
        let label = format!(
            "{}, {}",
            chip.title,
            if chip.shown {
                area_name(area.unwrap_or(&chip.area))
            } else {
                "hidden"
            }
        );
        let click = chip.id.clone();
        let keys = chip.id.clone();
        let press_focus = focus.clone();
        div()
            .id(ElementId::Name(format!("bubbles-chip-{}", chip.id).into()))
            .debug_selector(move || label.clone())
            .relative()
            .flex_none()
            .size(t.idle_height)
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(if focused { t.highlight } else { t.raised })
            .hover(|style| style.bg(t.highlight))
            .when(selected, |d| d.border_1().border_color(t.accent))
            .when(dragged, |d| d.opacity(DRAGGED_OPACITY))
            .cursor_grab()
            .track_focus(&focus.tab_stop(true))
            .child(
                symbol(chip.icon.clone())
                    .size(f32::from(t.text_title))
                    .color(if chip.shown { t.foreground } else { t.muted }),
            )
            // The keyboard's focus: a ring in the text color, apart from
            // the accent outline of the chip whose options show.
            .when(focused, |d| {
                d.child(
                    div()
                        .absolute()
                        .top(px(-RING_OUTSET))
                        .left(px(-RING_OUTSET))
                        .right(px(-RING_OUTSET))
                        .bottom(px(-RING_OUTSET))
                        .rounded_full()
                        .border_2()
                        .border_color(t.foreground),
                )
            })
            // Showing a bubble now; the options say so in words.
            .when(chip.live, |d| {
                d.child(
                    div()
                        .absolute()
                        .right_0()
                        .bottom_0()
                        .size(t.space_small)
                        .rounded_full()
                        .bg(t.accent)
                        .border_1()
                        .border_color(t.surface),
                )
            })
            .child(
                canvas(
                    move |bounds, _, _| {
                        layout.borrow_mut().chips.insert(key.clone(), bounds);
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .when(!cx.has_active_drag(), |d| {
                d.tooltip(move |_, cx| -> AnyView {
                    let text = title.clone();
                    cx.new(|_| Tip { text }).into()
                })
            })
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                window.focus(&press_focus, cx);
            })
            .on_drag(drag, move |drag, _, _, cx| {
                let id = drag.id.clone();
                this.update(cx, |bubbles, _| bubbles.dragging = Some(id))
                    .ok();
                let icon = drag.icon.clone();
                cx.new(|_| Ghost { icon })
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_selected(&click, cx);
            }))
            .on_key_down(cx.listener(move |this, event, _, cx| this.key(&keys, event, cx)))
            .into_any_element()
    }

    /// The island, which bubbles sit beside but can't move.
    fn island_mark(t: &Theme) -> Div {
        div()
            .flex_none()
            .h(t.idle_height)
            .px(t.space_medium)
            .flex()
            .items_center()
            .rounded_full()
            .border_1()
            .border_color(t.muted)
            .child(
                t.text("Island")
                    .text_size(t.text_caption)
                    .text_color(t.muted)
                    .font_weight(t.weight_label),
            )
    }

    fn zone(
        &mut self,
        index: usize,
        chips: &[Chip],
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let t = cx.theme().clone();
        let area = AREAS[index];
        let hosts_island = area_key(t.island_area) == area;
        // The island sits at the screen's edge in the side areas and next
        // to the center otherwise, as in BubbleArea.
        let island_at_end = area == "center-left" || area == "right";
        let dropping = cx.has_active_drag() && self.over == Some(Over::Zone(index));
        let layout = self.layout.clone();
        let mut flow = div().w_full().flex().flex_wrap().gap(t.space_tiny);
        if hosts_island && !island_at_end {
            flow = flow.child(Self::island_mark(&t));
        }
        for chip in in_area(chips, area) {
            let element = self.chip(chip, Some(area), window, cx);
            flow = flow.child(element);
        }
        if hosts_island && island_at_end {
            flow = flow.child(Self::island_mark(&t));
        }
        div()
            .relative()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(t.space_small)
            .p(t.space_small)
            .rounded(t.radius_control)
            .bg(t.surface)
            .when(dropping, |d| d.border_2().border_color(t.foreground))
            .child(
                canvas(
                    move |bounds, _, _| layout.borrow_mut().zones[index] = Some(bounds),
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(
                t.text(area_name(area).to_owned())
                    .w_full()
                    .overflow_hidden()
                    .text_ellipsis()
                    .text_size(t.text_caption)
                    .text_color(t.muted)
                    .font_weight(t.weight_label),
            )
            .child(flow)
    }

    /// The tray: what's hidden, to drag back.
    fn tray(&mut self, chips: &[Chip], window: &Window, cx: &mut Context<Self>) -> Div {
        let t = cx.theme().clone();
        let dropping = cx.has_active_drag() && self.over == Some(Over::Tray);
        let hidden: Vec<&Chip> = chips.iter().filter(|chip| !chip.shown).collect();
        let layout = self.layout.clone();
        let mut column = div()
            .relative()
            .w_full()
            .flex()
            .flex_col()
            .gap(t.space_small)
            .p(t.space_small)
            .rounded(t.radius_control)
            .map(|d| {
                if dropping {
                    d.border_2().border_color(t.foreground)
                } else {
                    d.border_1().border_color(t.muted)
                }
            })
            .child(
                canvas(
                    move |bounds, _, _| layout.borrow_mut().tray = Some(bounds),
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(
                t.text(if hidden.is_empty() {
                    "Hidden. Drag a bubble here to stop it showing."
                } else {
                    "Hidden. Drag one back to an area to show it again."
                })
                .w_full()
                .whitespace_normal()
                .text_size(t.text_caption)
                .text_color(t.muted)
                .font_weight(t.weight_label),
            );
        if !hidden.is_empty() {
            let mut flow = div().w_full().flex().flex_wrap().gap(t.space_tiny);
            for chip in hidden {
                let element = self.chip(chip, None, window, cx);
                flow = flow.child(element);
            }
            column = column.child(flow);
        }
        column
    }

    /// The options of the chip clicked.
    fn options(
        &mut self,
        chips: &[Chip],
        current: &Chip,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let t = cx.theme().clone();
        let id = current.id.clone();
        let close = icon_button("bubbles-close", "close")
            .size(CLOSE_SIZE)
            .tone(Tone::Neutral)
            .on_click(cx.listener(|this, _, _, cx| {
                this.selected.clear();
                this.menu_open = false;
                cx.notify();
            }));
        let switch_to = |key: &'static str, checked: bool| {
            let id = id.clone();
            switch(ElementId::Name(format!("bubbles-{key}").into()), checked).on_toggle(
                move |checked, _, cx| {
                    let placements = match key {
                        "show" => set_hidden(&id, !checked),
                        "wide" => set_key(
                            &id,
                            "wide",
                            if checked {
                                Value::Bool(true)
                            } else {
                                Value::Null
                            },
                        ),
                        _ => set_key(
                            &id,
                            "merge",
                            if checked {
                                Value::Null
                            } else {
                                Value::Bool(false)
                            },
                        ),
                    };
                    Self::arrange(&placements, cx);
                },
            )
        };
        let row = |name: &'static str, title: &'static str, subtitle: &'static str| {
            list_row(ElementId::Name(format!("bubbles-row-{name}").into()))
                .w_full()
                .h(t.row_height)
                .flat(true)
                .title(title)
                .subtitle(subtitle)
        };
        let label = pill_label(chips, current);
        let pill_focused = self.pill_focus.is_focused(window);
        let layout = self.layout.clone();
        let pill = div()
            .id("bubbles-pill")
            .relative()
            .child(
                canvas(
                    move |bounds, _, _| layout.borrow_mut().pill = Some(bounds),
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .w(px(PILL_WIDTH))
            .h(t.control_height)
            .flex()
            .items_center()
            .pl(t.space_medium)
            .pr(t.space_medium)
            .gap(t.space_small)
            .rounded_full()
            .bg(if pill_focused || self.menu_open {
                t.highlight
            } else {
                t.raised
            })
            .hover(|style| style.bg(t.highlight))
            .when(pill_focused, |d| d.border_2().border_color(t.foreground))
            .track_focus(&self.pill_focus.clone().tab_stop(true))
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                if std::mem::take(&mut this.swallow_click) {
                    return;
                }
                this.menu_open = true;
                cx.notify();
            }))
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, _, cx| {
                if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                    cx.stop_propagation();
                    this.menu_open = true;
                    cx.notify();
                }
            }))
            .child(
                t.text(label)
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis(),
            )
            .child(look::symbol(
                "chevron",
                CHEVRON,
                t.muted,
                Turn::Quarter,
                &Look::get(cx),
            ))
            .when(self.menu_open, |d| d.child(self.menu(chips, current, cx)));
        let mut column = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(OPTIONS_GAP))
            .child(
                list_row("bubbles-current")
                    .w_full()
                    .h(t.row_height)
                    .flat(true)
                    .leading_size(ROW_LEADING)
                    .icon(current.icon.clone())
                    .title(current.title.clone())
                    .subtitle(if current.live {
                        "Showing a bubble now"
                    } else {
                        "No bubble right now; it shows one when it has something to show"
                    })
                    .trailing(close),
            )
            .child(
                row(
                    "show",
                    "Show",
                    "Off keeps its bubbles from showing, wherever they are.",
                )
                .trailing(switch_to("show", current.shown)),
            );
        if current.has_wide {
            column = column.child(
                row(
                    "wide",
                    "With text",
                    "A wider pill that says what the bubble is about.",
                )
                .trailing(switch_to("wide", current.wide)),
            );
        }
        column
            .child(
                row(
                    "merge",
                    "Merge",
                    "In an area that merges its bubbles, off keeps a pill of its own beside the shape.",
                )
                .trailing(switch_to("merge", current.merge)),
            )
            .child(
                row(
                    "group",
                    "Shares a pill with",
                    "Bubbles in one pill sit together, in an area that lays them apart.",
                )
                .trailing(pill),
            )
    }

    /// The panel's menu of choices, under the pill button: its own pill,
    /// or any other bubble in the same area.
    fn menu(
        &self,
        chips: &[Chip],
        current: &Chip,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let t = cx.theme().clone();
        let rows: Vec<AnyElement> = pill_choices(chips, current)
            .into_iter()
            .enumerate()
            .map(|(index, choice)| {
                let value = choice.value.clone();
                let has_detail = !choice.detail.is_empty();
                div()
                    .id(("bubbles-choice", index))
                    .w_full()
                    .h(if has_detail {
                        px(MENU_DETAIL_ROW)
                    } else {
                        t.control_height
                    })
                    .flex()
                    .items_center()
                    .gap(t.space_small)
                    .pl(t.space_medium)
                    .pr(t.space_huge)
                    .rounded(t.radius_control)
                    .hover(|style| style.bg(t.highlight))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.pick(&value, cx);
                    }))
                    .when(!choice.icon.is_empty(), |d| {
                        d.child(symbol(choice.icon.clone()).size(MENU_ICON).color(t.muted))
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                t.text(choice.label.clone())
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .font_weight(t.weight_body),
                            )
                            .when(has_detail, |d| {
                                d.child(
                                    t.text(choice.detail.clone())
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .text_size(t.text_caption)
                                        .text_color(t.muted),
                                )
                            }),
                    )
                    .into_any_element()
            })
            .collect();
        // QML's menu sits under the pill, kept inside the panel: the pill
        // is at the row's right end, so the menu's right edge meets the
        // pill's.
        div()
            .absolute()
            .right_0()
            .top(t.control_height + t.space_tiny)
            .child(
                deferred(
                    anchored()
                        .anchor(Anchor::TopRight)
                        .snap_to_window_with_margin(t.space_medium)
                        .child(
                            div()
                                .id("bubbles-menu")
                                .w(px(MENU_WIDTH))
                                .max_h(px(MENU_MOST))
                                .overflow_y_scroll()
                                .p(t.space_tiny)
                                .rounded(t.radius_field)
                                .bg(t.raised)
                                .occlude()
                                .on_mouse_down_out(cx.listener(
                                    |this, event: &gpui::MouseDownEvent, _, cx| {
                                        // A click beside the menu closes it; on the
                                        // pill, that click is spent.
                                        let pill = this.layout.borrow().pill;
                                        this.swallow_click =
                                            pill.is_some_and(|pill| pill.contains(&event.position));
                                        this.menu_open = false;
                                        cx.notify();
                                    },
                                ))
                                .children(rows),
                        ),
                )
                .with_priority(10),
            )
    }
}

impl Render for Bubbles {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let chips = Self::chips(cx);
        if !cx.has_active_drag() {
            self.dragging = None;
            self.over = None;
        }
        self.layout.borrow_mut().chips.clear();
        let current = chips.iter().find(|chip| chip.id == self.selected).cloned();
        if current.is_none() {
            self.menu_open = false;
        }
        let layout = self.layout.clone();
        let mut edge = div().relative().w_full().flex().gap(t.space_small).child(
            canvas(
                move |bounds, _, _| layout.borrow_mut().edge = Some(bounds),
                |_, _, _, _| {},
            )
            .absolute()
            .size_full(),
        );
        for index in 0..AREAS.len() {
            let zone = self.zone(index, &chips, window, cx);
            edge = edge.child(zone);
        }
        let tray = self.tray(&chips, window, cx);
        let mut body = div()
            .id("bubbles")
            .w_full()
            .flex()
            .flex_col()
            .gap(t.space_medium)
            .child(edge)
            .child(tray)
            .on_drag_move(cx.listener(|this, event: &DragMoveEvent<ChipDrag>, _, cx| {
                let t = cx.theme();
                let over = target(
                    event.event.position,
                    &this.layout.borrow(),
                    t.space_huge,
                    t.space_small,
                );
                if over != this.over {
                    this.over = over;
                    cx.notify();
                }
            }))
            .on_drop(cx.listener(|this, drag: &ChipDrag, window, cx| {
                let at = window.mouse_position();
                this.drop_chip(&drag.id, at, cx);
                this.dragging = None;
                this.over = None;
                cx.notify();
            }));
        if chips.is_empty() {
            body = body.child(
                t.text("None of the running modules shows bubbles.")
                    .w_full()
                    .whitespace_normal()
                    .text_color(t.muted),
            );
        }
        match &current {
            Some(current) => {
                let options = self.options(&chips, current, window, cx);
                body = body.child(options);
            }
            None if !chips.is_empty() => {
                body = body.child(
                    t.text("Drag a bubble to sort it or move it to another area. Click one for its options. With the keyboard, Tab to a bubble, then use the arrows to sort it, Shift and an arrow to change its area, and Delete to hide it.")
                        .w_full()
                        .whitespace_normal()
                        .text_size(t.text_caption)
                        .text_color(t.muted),
                );
            }
            None => {}
        }
        body
    }
}

/// A helper component: the settings panel builds it (`Bubbles.qml`).
pub(crate) fn register(_reg: &mut Registry) {}

#[cfg(test)]
mod tests {
    use gpui::{point, size};
    use serde_json::json;

    use super::*;

    /// The settings' state as `crates/mochid/src/settings.rs` writes it.
    fn settings() -> Value {
        json!({
            "modules": [
                { "id": "network", "title": "Network", "icon": "wifi", "enabled": true,
                  "bubbles": { "area": "right", "group": "status", "order": 2, "wide": false } },
                { "id": "battery", "title": "Battery", "icon": "battery", "enabled": true,
                  "bubbles": { "area": "right", "group": "status", "order": 1, "wide": true } },
                { "id": "media", "title": "Media", "icon": "music", "enabled": true,
                  "bubbles": { "area": "center-left", "group": null, "order": 0, "wide": true } },
                { "id": "clock", "title": "Clock", "icon": "clock", "enabled": true, "bubbles": null },
                { "id": "notes", "title": "Notes", "icon": "note", "enabled": false,
                  "bubbles": { "area": "left", "group": null, "order": 0, "wide": false } },
                { "id": "timer", "title": "Timer", "icon": "timer", "enabled": true, "bubbles": null },
            ],
            "placements": { "battery": { "show": false }, "network": { "area": "left", "order": 0 } },
        })
    }

    fn live() -> Vec<Live> {
        vec![Live {
            module: "timer".into(),
            area: "center-right".into(),
            wide: true,
        }]
    }

    #[test]
    fn chips_come_from_homes_placements_and_live_bubbles() {
        let chips = chips(&settings(), &live());
        let ids: Vec<&str> = chips.iter().map(|chip| chip.id.as_str()).collect();
        // By order, then by name; clock has no bubbles, notes is off.
        assert_eq!(ids, ["media", "network", "timer", "battery"]);
        let network = &chips[1];
        assert_eq!(network.area, "left");
        assert_eq!(network.group.as_deref(), Some("status"));
        assert!(network.shown && network.merge && !network.wide && !network.has_wide);
        let timer = &chips[2];
        assert_eq!(timer.area, "center-right");
        assert!(timer.live && timer.has_wide);
        let battery = &chips[3];
        assert!(!battery.shown);
        assert_eq!(battery.area, "right");
    }

    #[test]
    fn placing_numbers_the_area_and_clears_a_home_area() {
        let chips = chips(&settings(), &live());
        // Media goes left, before network.
        assert_eq!(
            place(&chips, "media", "left", 0).to_json(),
            r#"{"media":{"order":0,"area":"left","show":null},"network":{"order":1}}"#
        );
        // Network goes back home to the right, at the end.
        assert_eq!(
            place(&chips, "network", "right", 9).to_json(),
            r#"{"network":{"order":0,"area":null,"show":null}}"#
        );
        assert_eq!(
            set_hidden("media", true).to_json(),
            r#"{"media":{"show":false}}"#
        );
        assert_eq!(
            set_hidden("media", false).to_json(),
            r#"{"media":{"show":null}}"#
        );
        assert_eq!(
            set_key("media", "wide", Value::Bool(true)).to_json(),
            r#"{"media":{"wide":true}}"#
        );
    }

    #[test]
    fn arrows_step_within_an_area_then_across() {
        let chips = chips(&settings(), &live());
        // Network is alone on the left: right moves it into center-left,
        // first; left has nowhere to go.
        assert_eq!(
            step(&chips, "network", 1, false).map(|p| p.to_json()),
            Some(
                r#"{"network":{"order":0,"area":"center-left","show":null},"media":{"order":1}}"#
                    .into()
            )
        );
        assert_eq!(step(&chips, "network", -1, false), None);
        // Shift moves media left into the left area, at its end.
        assert_eq!(
            step(&chips, "media", -1, true).map(|p| p.to_json()),
            Some(r#"{"network":{"order":0},"media":{"order":1,"area":"left","show":null}}"#.into())
        );
        // A hidden chip comes back at its area's end.
        assert_eq!(
            step(&chips, "battery", 1, false).map(|p| p.to_json()),
            Some(r#"{"battery":{"order":0,"area":null,"show":null}}"#.into())
        );
    }

    #[test]
    fn sharing_a_pill_takes_a_group() {
        let mut state = settings();
        state["placements"] = json!({});
        let chips = chips(&state, &live());
        let network = chips.iter().find(|chip| chip.id == "network").cloned();
        let Some(network) = network else {
            panic!("network has a chip");
        };
        assert_eq!(pill_label(&chips, &network), "Battery");
        let choices = pill_choices(&chips, &network);
        let choices: Vec<&str> = choices.iter().map(|choice| choice.value.as_str()).collect();
        assert_eq!(choices, ["", "battery"]);
        assert_eq!(
            pill_pick(&chips, &network, "").map(|p| p.to_json()),
            Some(r#"{"network":{"group":""}}"#.into())
        );
        let media = chips.iter().find(|chip| chip.id == "media").cloned();
        let Some(media) = media else {
            panic!("media has a chip");
        };
        assert_eq!(pill_label(&chips, &media), "No other");
        assert_eq!(
            pill_pick(&chips, &media, "").map(|p| p.to_json()),
            Some(r#"{"media":{"group":null}}"#.into())
        );
        // Joining one with no group gives both its id.
        let timer = chips.iter().find(|chip| chip.id == "timer").cloned();
        let Some(timer) = timer else {
            panic!("timer has a chip");
        };
        let mut moved = chips.clone();
        for chip in &mut moved {
            if chip.id == "media" {
                chip.area = "center-right".into();
            }
        }
        assert_eq!(
            pill_pick(&moved, &timer, "media").map(|p| p.to_json()),
            Some(r#"{"timer":{"group":"media"},"media":{"group":"media"}}"#.into())
        );
    }

    fn bounds(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
    }

    #[test]
    fn a_drop_lands_in_the_nearest_area_or_the_tray() {
        let mut layout = Layout {
            edge: Some(bounds(0., 100., 500., 80.)),
            tray: Some(bounds(0., 200., 500., 40.)),
            ..Layout::default()
        };
        for index in 0..5 {
            layout.zones[index] = Some(bounds(index as f32 * 100., 100., 92., 80.));
        }
        let (huge, small) = (px(28.), px(8.));
        let at = |x: f32, y: f32| point(px(x), px(y));
        assert_eq!(
            target(at(10., 210.), &layout, huge, small),
            Some(Over::Tray)
        );
        assert_eq!(
            target(at(260., 120.), &layout, huge, small),
            Some(Over::Zone(2))
        );
        assert_eq!(
            target(at(260., 80.), &layout, huge, small),
            Some(Over::Zone(2))
        );
        assert_eq!(target(at(260., 60.), &layout, huge, small), None);
        assert_eq!(
            target(at(490., 185.), &layout, huge, small),
            Some(Over::Zone(4))
        );
        let row = [
            bounds(0., 0., 34., 34.),
            bounds(38., 0., 34., 34.),
            bounds(0., 38., 34., 34.),
        ];
        assert_eq!(drop_index(at(20., 17.), &row), 1);
        assert_eq!(drop_index(at(80., 17.), &row), 2);
        assert_eq!(drop_index(at(0., 55.), &row), 2);
        assert_eq!(drop_index(at(40., 55.), &row), 3);
    }
}
