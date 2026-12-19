//! `Panel.qml`: the drawer. Every app in the tray, with its icon and name.
//! A click activates the app, a right click opens its menu here, a middle
//! click does its second action. In a menu, entries with more open as a
//! page of their own; Escape or the back arrow goes up a level, then back
//! to the apps.
//!
//! The keyboard works too: the arrows move between the apps or the
//! entries, Enter activates an app or picks an entry, Shift+Enter or the
//! Menu key opens an app's menu, and Left goes back up from a submenu. The
//! app under the pointer or the arrows shows its tooltip under them.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    App, Context, FocusHandle, InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton,
    MouseUpEvent, ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _, Window,
    div, px,
};
use mochi_ui_kit::daemon::EventKind;
use mochi_ui_kit::edge_light::edge_light;
use mochi_ui_kit::scroll::scroll_area;
use mochi_ui_kit::small::panel_header;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{ActiveTheme as _, DaemonExt as _, MochiView, Registry, Value, ViewInit, payload};
use serde::Deserialize;

use crate::MODULE;
use crate::app_icon::app_icon;
use crate::pin::Item;

/// An entry of an app's menu, as `Entry::to_json` in
/// `modules/tray/src/menu.rs` sends it.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Entry {
    id: i64,
    label: String,
    enabled: bool,
    separator: bool,
    /// `checkmark`, `radio`, or empty.
    toggle: String,
    checked: bool,
    submenu: bool,
    icon: String,
    children: Vec<Entry>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Menu {
    key: String,
    title: String,
    entries: Vec<Entry>,
}

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    items: Vec<Item>,
    menu: Option<Menu>,
}

// design: Panel.qml's grid of four 104 by 86 pixel tiles, and the menu's
// rows, separators and most height
const COLUMNS: usize = 4;
const TILE_WIDTH: f32 = 104.;
const TILE_HEIGHT: f32 = 86.;
const ICON: f32 = 32.;
const ICON_TOP: f32 = 14.;
const ROW_HEIGHT: f32 = 38.;
const SEPARATOR_HEIGHT: f32 = 11.;
const MENU_HEIGHT: f32 = 420.;

/// The entries the submenus in `path` lead to; none when one is gone.
fn entries_at<'a>(menu: Option<&'a Menu>, path: &[i64]) -> &'a [Entry] {
    let Some(menu) = menu else {
        return &[];
    };
    let mut level = menu.entries.as_slice();
    for id in path {
        match level.iter().find(|entry| entry.id == *id) {
            Some(entry) => level = &entry.children,
            None => return &[],
        }
    }
    level
}

/// The heading: the app's name, or the label of the deepest submenu open.
fn heading_at(menu: Option<&Menu>, path: &[i64]) -> String {
    let Some(menu) = menu else {
        return String::new();
    };
    let mut level = menu.entries.as_slice();
    let mut label = menu.title.as_str();
    for id in path {
        let Some(entry) = level.iter().find(|entry| entry.id == *id) else {
            break;
        };
        label = &entry.label;
        level = &entry.children;
    }
    label.to_owned()
}

/// The part of `path` still open in `menu`: up to the first submenu that's
/// gone.
fn kept_path(menu: &Menu, path: &[i64]) -> Vec<i64> {
    let mut kept = Vec::new();
    let mut level = menu.entries.as_slice();
    for id in path {
        let Some(entry) = level.iter().find(|entry| entry.id == *id && entry.submenu) else {
            break;
        };
        kept.push(*id);
        level = &entry.children;
    }
    kept
}

fn usable(entry: Option<&Entry>) -> bool {
    entry.is_some_and(|entry| !entry.separator && entry.enabled)
}

/// The next usable entry from `current` in `direction`, or `current`.
fn step(entries: &[Entry], current: Option<usize>, direction: isize) -> Option<usize> {
    let mut index = current.map_or(-1, |current| current as isize) + direction;
    while index >= 0 && (index as usize) < entries.len() {
        if usable(entries.get(index as usize)) {
            return Some(index as usize);
        }
        index += direction;
    }
    current
}

pub(crate) struct Panel {
    payload: Payload,
    /// The submenus opened, by entry id, from the top.
    path: Vec<i64>,
    /// The app or the entry the arrows are on; none yet.
    current: Option<usize>,
    /// The menu shown, by its app's key.
    shown_key: String,
    /// The app under the pointer, by key.
    hovered: Option<String>,
    focus: FocusHandle,
}

impl Panel {
    fn menu(&self) -> Option<&Menu> {
        self.payload.menu.as_ref()
    }

    fn entries(&self) -> &[Entry] {
        entries_at(self.menu(), &self.path)
    }

    fn set_path(&mut self, path: Vec<i64>) {
        if path != self.path {
            self.path = path;
            self.current = None;
        }
    }

    /// `onMenuChanged`: a new menu starts at its top. The same menu,
    /// changed by its app while it's open, stays on the submenu shown, or
    /// the nearest one above it that's still there.
    fn menu_changed(&mut self) {
        match self.payload.menu.clone() {
            Some(menu) if menu.key == self.shown_key => {
                let kept = kept_path(&menu, &self.path);
                if kept.len() != self.path.len() {
                    self.set_path(kept);
                } else if self.current.is_some_and(|current| current >= self.entries().len()) {
                    self.current = None;
                }
            }
            _ => {
                self.set_path(Vec::new());
                self.current = None;
            }
        }
        self.shown_key = self.menu().map(|menu| menu.key.clone()).unwrap_or_default();
    }

    /// The tooltip of the app under the pointer, or else the arrows'.
    fn tooltip(&self) -> String {
        let items = &self.payload.items;
        let hovered = self
            .hovered
            .as_ref()
            .and_then(|key| items.iter().find(|item| &item.key == key));
        let current = match self.menu() {
            None => self.current.and_then(|current| items.get(current)),
            Some(_) => None,
        };
        hovered
            .or(current)
            .map(|item| item.tooltip.trim().to_owned())
            .unwrap_or_default()
    }

    fn back(&mut self, cx: &mut Context<Self>) {
        if !self.path.is_empty() {
            let mut path = self.path.clone();
            path.pop();
            self.set_path(path);
        } else if self.menu().is_some() {
            cx.daemon().command::<&str>(MODULE, "open", []);
        } else {
            cx.daemon().event(EventKind::Dismiss);
        }
        cx.notify();
    }

    fn choose(&mut self, entry: &Entry, cx: &mut Context<Self>) {
        if !entry.enabled || entry.separator {
            return;
        }
        let Some(key) = self.menu().map(|menu| menu.key.clone()) else {
            return;
        };
        let id = entry.id.to_string();
        if entry.submenu {
            let mut path = self.path.clone();
            path.push(entry.id);
            self.set_path(path);
            cx.daemon().command(MODULE, "submenu", [key, id]);
        } else {
            cx.daemon().command(MODULE, "click", [key, id]);
        }
        cx.notify();
    }

    /// The arrows over the grid of apps. Whether the key was used.
    fn app_key(&mut self, key: &str, shift: bool, cx: &mut Context<Self>) -> bool {
        let count = self.payload.items.len();
        if count == 0 {
            return false;
        }
        let step = match key {
            "left" => Some(-1),
            "right" => Some(1),
            "up" => Some(-(COLUMNS as isize)),
            "down" => Some(COLUMNS as isize),
            _ => None,
        };
        let target = self
            .current
            .and_then(|current| self.payload.items.get(current))
            .map(|item| item.key.clone());
        if let Some(step) = step {
            self.current = Some(match self.current {
                None => 0,
                Some(current) => (current as isize + step).clamp(0, count as isize - 1) as usize,
            });
        } else if let (Some(target), "enter") = (target.clone(), key) {
            let action = if shift { "menu" } else { "activate" };
            cx.daemon().command(MODULE, action, [target]);
        } else if let (Some(target), "menu") = (target, key) {
            cx.daemon().command(MODULE, "menu", [target]);
        } else {
            return false;
        }
        true
    }

    /// The arrows over a menu's entries, skipping separators and what's
    /// off. Whether the key was used.
    fn menu_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let entries = self.entries().to_vec();
        match key {
            "down" => self.current = step(&entries, self.current, 1),
            "up" => {
                self.current = match self.current {
                    None => step(&entries, None, 1),
                    Some(_) => step(&entries, self.current, -1),
                }
            }
            "enter" | "right" => {
                let entry = self.current.and_then(|current| entries.get(current));
                if let Some(entry) = entry
                    && usable(Some(entry))
                    && (key != "right" || entry.submenu)
                {
                    self.choose(entry, cx);
                }
            }
            "left" => self.back(cx),
            _ => return false,
        }
        true
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let used = if key == "escape" {
            self.back(cx);
            true
        } else if self.menu().is_none() {
            self.app_key(key, event.keystroke.modifiers.shift, cx)
        } else {
            self.menu_key(key, cx)
        };
        if used {
            cx.stop_propagation();
            cx.notify();
        }
    }

    fn tile(&self, index: usize, item: &Item, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = cx.theme();
        let lit = self.current == Some(index) || self.hovered.as_ref() == Some(&item.key);
        let key = item.key.clone();
        let up = |action: &'static str| {
            let key = key.clone();
            move |_: &MouseUpEvent, _: &mut Window, cx: &mut App| {
                cx.daemon().command(MODULE, action, [key.clone()]);
            }
        };
        let activate = key.clone();
        let hover_key = key.clone();
        div()
            .id(("tile", index))
            .relative()
            .flex_none()
            .w(px(TILE_WIDTH))
            .h(px(TILE_HEIGHT))
            .rounded(t.radius_field)
            .bg(if lit { t.raised } else { t.surface })
            // Unimportant for now, its app says.
            .opacity(if item.passive { 0.6 } else { 1. })
            .cursor_pointer()
            .flex()
            .flex_col()
            .items_center()
            .pt(px(ICON_TOP))
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if *hovered {
                    this.hovered = Some(hover_key.clone());
                } else if this.hovered.as_ref() == Some(&hover_key) {
                    this.hovered = None;
                }
                cx.notify();
            }))
            .on_click(move |_, _, cx| {
                cx.daemon().command(MODULE, "activate", [activate.clone()]);
            })
            .on_mouse_up(MouseButton::Right, up("menu"))
            .on_mouse_up(MouseButton::Middle, up("secondary"))
            .child(app_icon(&item.icon, ICON, cx))
            .when(item.attention, |tile| {
                // An app asking for attention: a dot on the icon's corner,
                // 3 pixels out.
                tile.child(
                    div()
                        .absolute()
                        // design: Panel.qml's 9 pixel dot
                        .left(px(TILE_WIDTH / 2. + ICON / 2. + 3. - 9.))
                        .top(px(ICON_TOP - 3.))
                        .size(px(9.))
                        .rounded_full()
                        .bg(t.accent),
                )
            })
            .child(
                t.text(item.title.clone())
                    .mt(t.space_small)
                    // design: Panel.qml's title, 6 pixels in from each side
                    .w(px(TILE_WIDTH - 12.))
                    .overflow_hidden()
                    .text_ellipsis()
                    .text_center()
                    .text_size(t.text_caption),
            )
    }

    fn row(&self, index: usize, entry: &Entry, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = cx.theme();
        if entry.separator {
            return div()
                .id(("entry", index))
                .flex_none()
                .w_full()
                .h(px(SEPARATOR_HEIGHT))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    // design: Panel.qml's separator, 8 pixels short of each side
                    div()
                        .w_full()
                        .mx(px(8.))
                        .h(px(1.))
                        .bg(t.raised),
                );
        }
        let enabled = entry.enabled;
        let lit = enabled && self.current == Some(index);
        let raised = t.raised;
        let mark = !entry.toggle.is_empty() && entry.checked;
        let label_left = if entry.icon.is_empty() { 34. } else { 58. };
        let chosen = entry.clone();
        // design: Panel.qml's mark at 10 pixels, icon at 34, 14 and 16
        // pixels, and the 12 pixel chevron
        div()
            .id(("entry", index))
            .relative()
            .flex_none()
            .w_full()
            .h(px(ROW_HEIGHT))
            .rounded(t.radius_control)
            .when(lit, |row| row.bg(raised))
            .when(enabled, |row| {
                row.cursor_pointer().hover(move |style| style.bg(raised))
            })
            .opacity(if enabled { 1. } else { 0.45 })
            .on_click(cx.listener(move |this, _, _, cx| this.choose(&chosen, cx)))
            .when(mark, |row| {
                row.child(
                    div()
                        .absolute()
                        .left(px(10.)) // design: Panel.qml puts the mark at x 10
                        .top(px((ROW_HEIGHT - 14.) / 2.))
                        .child(
                            symbol(if entry.toggle == "radio" { "dot" } else { "check" })
                                .size(14.)
                                .color(t.accent),
                        ),
                )
            })
            .when(!entry.icon.is_empty(), |row| {
                row.child(
                    div()
                        .absolute()
                        .left(px(34.)) // design: Panel.qml puts the icon at x 34
                        .top(px((ROW_HEIGHT - 16.) / 2.))
                        .child(app_icon(&entry.icon, 16., cx)),
                )
            })
            .child(
                div()
                    .absolute()
                    .left(px(label_left))
                    .right(t.space_small * 2. + px(12.)) // design: the 12 pixel chevron, as in Panel.qml
                    .top_0()
                    .bottom_0()
                    .flex()
                    .items_center()
                    .child(
                        t.text(entry.label.clone())
                            .w_full()
                            .overflow_hidden()
                            .text_ellipsis(),
                    ),
            )
            .when(entry.submenu, |row| {
                row.child(
                    div()
                        .absolute()
                        .right(t.space_small)
                        .top_0()
                        .bottom_0()
                        .flex()
                        .items_center()
                        .child(symbol("chevron").size(12.).color(t.muted)),
                )
            })
    }
}

impl MochiView for Panel {
    fn new(value: &Value, _init: ViewInit, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let mut panel = Self {
            payload: payload(value),
            path: Vec::new(),
            current: None,
            shown_key: String::new(),
            hovered: None,
            focus,
        };
        panel.menu_changed();
        panel
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        let had_menu = self.payload.menu.is_some();
        self.payload = payload(value);
        // QML's `menu` changes with every payload that has one; null to
        // null is no change.
        if had_menu || self.payload.menu.is_some() {
            self.menu_changed();
        }
        cx.notify();
    }
}

impl Render for Panel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let in_menu = self.menu().is_some();
        let width = COLUMNS as f32 * TILE_WIDTH
            + (COLUMNS - 1) as f32 * f32::from(t.space_small)
            + 2. * f32::from(t.padding);

        let mut header = panel_header(
            "header",
            if in_menu {
                heading_at(self.menu(), &self.path)
            } else {
                "Tray".to_owned()
            },
        );
        if in_menu {
            header = header.on_back({
                let this = cx.entity();
                move |_, _, cx| this.update(cx, |this, cx| this.back(cx))
            });
        }

        let mut column = div()
            .flex()
            .flex_col()
            .w_full()
            .gap(t.space_small)
            .child(header);

        if !in_menu {
            if self.payload.items.is_empty() {
                column = column.child(
                    t.text("No app has a tray icon")
                        .flex_none()
                        // design: Panel.qml's 50 pixel empty line
                        .h(px(50.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(t.muted),
                );
            }
            let items = self.payload.items.clone();
            let tiles: Vec<_> = items
                .iter()
                .enumerate()
                .map(|(index, item)| self.tile(index, item, cx).into_any_element())
                .collect();
            column = column.child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(t.space_small)
                    .children(tiles),
            );
            let tooltip = self.tooltip();
            if !tooltip.is_empty() {
                // What the app says about itself, like Discord's unread count.
                column = column.child(
                    t.text(tooltip)
                        .w_full()
                        .whitespace_normal()
                        .line_clamp(3)
                        .text_ellipsis()
                        .text_size(t.text_caption)
                        .text_color(t.muted),
                );
            }
        } else {
            let entries = self.entries().to_vec();
            if entries.is_empty() {
                column = column.child(
                    t.text("Nothing in this menu")
                        .flex_none()
                        // design: Panel.qml's 40 pixel empty line
                        .h(px(40.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(t.muted),
                );
            }
            let height: f32 = entries
                .iter()
                .map(|entry| {
                    if entry.separator {
                        SEPARATOR_HEIGHT
                    } else {
                        ROW_HEIGHT
                    }
                })
                .sum::<f32>()
                // design: Panel.qml's 2 pixel gap between entries
                + entries.len().saturating_sub(1) as f32 * 2.;
            let rows: Vec<_> = entries
                .iter()
                .enumerate()
                .map(|(index, entry)| self.row(index, entry, cx).into_any_element())
                .collect();
            column = column.child(
                scroll_area(("menu", self.path.len()))
                    .flex_none()
                    .w_full()
                    .h(px(height.min(MENU_HEIGHT)))
                    .content(|content| content.gap(px(2.)))
                    .children(rows),
            );
        }

        div()
            .id("panel")
            .relative()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .w(px(width))
            .p(t.padding)
            .child(edge_light("light").radius(f32::from(t.radius_surface)))
            .child(column)
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Panel>(MODULE, "Panel");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn entry(id: i64, label: &str) -> Value {
        json!({
            "id": id, "label": label, "enabled": true, "separator": false, "toggle": "",
            "checked": false, "submenu": false, "icon": "", "children": []
        })
    }

    fn sample() -> Payload {
        let mut sub = entry(2, "Status");
        sub["submenu"] = json!(true);
        sub["children"] = json!([entry(20, "Online"), entry(21, "Away")]);
        let mut off = entry(4, "Off");
        off["enabled"] = json!(false);
        let mut line = entry(3, "");
        line["separator"] = json!(true);
        payload(&json!({
            "items": [{
                "key": ":1.42/StatusNotifierItem", "id": "discord", "title": "Discord",
                "icon": "discord-tray", "tooltip": " 3 unread ", "attention": false,
                "passive": false, "menu": true
            }],
            "menu": {
                "key": ":1.42/StatusNotifierItem",
                "title": "Discord",
                "entries": [entry(1, "Open"), sub, line, off, entry(5, "Quit")]
            }
        }))
    }

    /// What `payload` in `modules/tray/src/lib.rs` sends, with and without
    /// a menu.
    #[test]
    fn the_payload_parses() {
        let parsed = sample();
        assert_eq!(parsed.items.len(), 1);
        let menu = parsed.menu.as_ref().map(|menu| menu.entries.len());
        assert_eq!(menu, Some(5));
        let none: Payload = payload(&json!({"items": [], "menu": null}));
        assert_eq!(none.menu, None);
    }

    #[test]
    fn submenus_open_by_path() {
        let parsed = sample();
        let menu = parsed.menu.as_ref();
        assert_eq!(entries_at(menu, &[]).len(), 5);
        assert_eq!(entries_at(menu, &[2]).len(), 2);
        assert!(entries_at(menu, &[9]).is_empty());
        assert_eq!(heading_at(menu, &[]), "Discord");
        assert_eq!(heading_at(menu, &[2]), "Status");
        let Some(menu) = menu else { return };
        assert_eq!(kept_path(menu, &[2, 20]), vec![2]);
        assert_eq!(kept_path(menu, &[1]), Vec::<i64>::new());
    }

    #[test]
    fn arrows_skip_separators_and_what_is_off() {
        let parsed = sample();
        let entries = entries_at(parsed.menu.as_ref(), &[]);
        assert_eq!(step(entries, None, 1), Some(0));
        assert_eq!(step(entries, Some(1), 1), Some(4));
        assert_eq!(step(entries, Some(4), -1), Some(1));
        assert_eq!(step(entries, Some(4), 1), Some(4));
        assert_eq!(step(entries, Some(0), -1), Some(0));
    }
}
