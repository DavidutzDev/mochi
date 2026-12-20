//! `Picker.qml`: the island asking what to share. The screens and the
//! windows the portal offers, each with a live thumbnail, or an area to
//! draw. Tab switches between screens and windows, arrows move, Enter
//! shares, R draws an area, Escape shares nothing. Switching a running
//! share, from its bubble, it lists Hyprland's windows, since no portal asks.

use std::collections::HashMap;
use std::time::Duration;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    App, AppContext as _, Context, Entity, FocusHandle, Global, InteractiveElement as _,
    IntoElement, KeyBinding, KeyDownEvent, ObjectFit, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, StyledImage as _, Subscription, Task, Window,
    actions, div, img, px,
};
use mochi_ui_kit::button::{Tone, button};
use mochi_ui_kit::outputs::Outputs;
use mochi_ui_kit::screencopy::{Screencopy, Source};
use mochi_ui_kit::scroll::scroll_area;
use mochi_ui_kit::segmented::{SegmentOption, segmented};
use mochi_ui_kit::small::panel_header;
use mochi_ui_kit::switch::switch;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{
    ActiveTheme as _, Daemon, DaemonExt as _, MochiView, Registry, Value, ViewInit, payload,
};
use serde::Deserialize;

use crate::MODULE;

#[path = "hypr.rs"]
pub(crate) mod hypr;

use hypr::Window as ShareWindow;

// design: Picker.qml's grid, three thumbnails of 220 by 124 a row
const COLUMNS: usize = 3;
const THUMB_WIDTH: f32 = 220.;
const THUMB_HEIGHT: f32 = 124.;
// design: Picker.qml's room under each picture for its two lines
const LABEL_ROOM: f32 = 44.;
// design: Picker.qml's picture inset in its thumbnail
const INSET: f32 = 8.;
// design: Picker.qml's segmented control and Region button are 40 tall
const ROW_HEIGHT: f32 = 40.;
// design: Picker.qml's empty-list line is 60 tall
const EMPTY_HEIGHT: f32 = 60.;
/// How often the window list is read again while switching, as QML's
/// `Hyprland.toplevels` followed it live.
const HYPR_POLL: Duration = Duration::from_secs(1);

#[derive(Debug, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    remember: bool,
    switchable: bool,
    framerate: u32,
    resolution: String,
    switching: bool,
    windows: Vec<ShareWindow>,
}

impl Default for Payload {
    fn default() -> Self {
        Self {
            remember: false,
            switchable: false,
            framerate: 60,
            resolution: "native".into(),
            switching: false,
            windows: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Screens,
    Windows,
}

impl Tab {
    fn value(self) -> &'static str {
        match self {
            Self::Screens => "screens",
            Self::Windows => "windows",
        }
    }

    fn other(self) -> Self {
        match self {
            Self::Screens => Self::Windows,
            Self::Windows => Self::Screens,
        }
    }
}

actions!(share_picker, [SwitchTab]);

/// Marks the picker's Tab binding as made, once per app.
struct KeysBound;
impl Global for KeysBound {}

/// Tab and Shift+Tab switch the tab, before the island's own Tab binding
/// moves the focus: the deeper context wins.
fn bind_keys(cx: &mut App) {
    if cx.has_global::<KeysBound>() {
        return;
    }
    cx.set_global(KeysBound);
    cx.bind_keys([
        KeyBinding::new("tab", SwitchTab, Some("SharePicker")),
        KeyBinding::new("shift-tab", SwitchTab, Some("SharePicker")),
    ]);
}

/// The index `by` away from `current`, wrapping, as `move` does.
fn moved(current: usize, by: isize, count: usize) -> usize {
    if count == 0 {
        return current;
    }
    let count = count as isize;
    ((current as isize + by) % count + count) as usize % count as usize
}

/// The scroll box's height: the grid's, at most three rows.
fn grid_height(count: usize, gap: f32) -> f32 {
    let cell = THUMB_HEIGHT + LABEL_ROOM;
    let rows = count.div_ceil(COLUMNS);
    let grid = rows as f32 * cell + rows.saturating_sub(1) as f32 * gap;
    grid.min(3. * cell + 2. * gap)
}

/// One thing to share, as a thumbnail shows it.
struct Item {
    key: String,
    source: Option<Source>,
    title: SharedString,
    subtitle: SharedString,
    icon: SharedString,
}

/// A thumbnail's live copy, and the subscription that redraws on its frames.
struct Copy {
    copy: Entity<Screencopy>,
    _frames: Subscription,
}

pub(crate) struct Picker {
    payload: Payload,
    tab: Tab,
    current: usize,
    focus: FocusHandle,
    copies: HashMap<String, Copy>,
    /// Hyprland's windows, read while switching.
    hypr_windows: Vec<ShareWindow>,
    hypr_poll: Option<Task<()>>,
}

impl Picker {
    fn windows(&self) -> &[ShareWindow] {
        if self.payload.switching {
            &self.hypr_windows
        } else {
            &self.payload.windows
        }
    }

    fn screens(cx: &App) -> Vec<SharedString> {
        Daemon::screens(cx)
    }

    fn count(&self, cx: &App) -> usize {
        match self.tab {
            Tab::Screens => Self::screens(cx).len(),
            Tab::Windows => self.windows().len(),
        }
    }

    fn set_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        if tab != self.tab {
            self.tab = tab;
            self.current = 0;
            cx.notify();
        }
    }

    fn share(&self, index: usize, cx: &App) {
        match self.tab {
            Tab::Screens => {
                if let Some(screen) = Self::screens(cx).get(index) {
                    cx.daemon().command(MODULE, "screen", [screen.to_string()]);
                }
            }
            Tab::Windows => {
                if let Some(window) = self.windows().get(index) {
                    cx.daemon()
                        .command(MODULE, "window", [window.handle.clone()]);
                }
            }
        }
    }

    fn move_by(&mut self, by: isize, cx: &mut Context<Self>) {
        let count = self.count(cx);
        if count > 0 {
            self.current = moved(self.current, by, count);
            cx.notify();
        }
    }

    fn on_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let columns = COLUMNS as isize;
        match event.keystroke.key.as_str() {
            "left" => self.move_by(-1, cx),
            "right" => self.move_by(1, cx),
            "up" => self.move_by(-columns, cx),
            "down" => self.move_by(columns, cx),
            "enter" => self.share(self.current, cx),
            "escape" => cx.daemon().command(MODULE, "cancel", Vec::<String>::new()),
            "r" => cx.daemon().command(MODULE, "region", Vec::<String>::new()),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// Reads Hyprland's windows now and every second while switching.
    fn follow_hyprland(&mut self, cx: &mut Context<Self>) {
        if !self.payload.switching {
            self.hypr_poll = None;
            return;
        }
        if self.hypr_poll.is_some() {
            return;
        }
        self.hypr_poll = Some(cx.spawn(async move |this, cx| {
            loop {
                let windows = cx
                    .background_executor()
                    .spawn(async { hypr::windows() })
                    .await;
                let changed = this.update(cx, |this, cx| {
                    if this.hypr_windows != windows {
                        this.hypr_windows = windows;
                        cx.notify();
                    }
                });
                if changed.is_err() {
                    return;
                }
                cx.background_executor().timer(HYPR_POLL).await;
            }
        }));
    }

    fn items(&self, cx: &App) -> Vec<Item> {
        match self.tab {
            Tab::Screens => Self::screens(cx)
                .into_iter()
                .map(|name| {
                    let size = Outputs::display(&name, cx).map(|display| display.bounds().size);
                    let subtitle = size.map_or_else(String::new, |size| {
                        format!("{} × {}", f32::from(size.width), f32::from(size.height))
                    });
                    Item {
                        key: format!("screen {name}"),
                        source: Some(Source::Output(name.to_string())),
                        title: name,
                        subtitle: subtitle.into(),
                        icon: "display".into(),
                    }
                })
                .collect(),
            Tab::Windows => self
                .windows()
                .iter()
                .map(|window| {
                    let title = if window.title.is_empty() {
                        &window.class
                    } else {
                        &window.title
                    };
                    Item {
                        key: format!("window {}", window.handle),
                        source: hypr::window_address(&window.address).map(Source::HyprlandWindow),
                        title: title.clone().into(),
                        subtitle: window.class.clone().into(),
                        icon: window.class.clone().into(),
                    }
                })
                .collect(),
        }
    }

    /// Keeps one live copy per thumbnail shown, and drops the rest, as the
    /// Repeater's delegates come and go.
    fn sync_copies(&mut self, items: &[Item], cx: &mut Context<Self>) {
        self.copies.retain(|key, _| {
            items
                .iter()
                .any(|item| &item.key == key && item.source.is_some())
        });
        // design: Picker.qml copies at twice the picture's size
        let max = (
            (2. * (THUMB_WIDTH - 2. * INSET)) as u32,
            (2. * (THUMB_HEIGHT - INSET)) as u32,
        );
        for item in items {
            let Some(source) = item.source.clone() else {
                continue;
            };
            if self.copies.contains_key(&item.key) {
                continue;
            }
            let copy = cx.new(|cx| Screencopy::with_options(source, true, false, Some(max), cx));
            let frames = cx.observe(&copy, |_, _, cx| cx.notify());
            self.copies.insert(
                item.key.clone(),
                Copy {
                    copy,
                    _frames: frames,
                },
            );
        }
    }

    fn thumb(&self, index: usize, item: &Item, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = cx.theme().clone();
        let selected = self.current == index;
        let image = self
            .copies
            .get(&item.key)
            .and_then(|copy| copy.copy.read(cx).image());
        let picture_height = THUMB_HEIGHT - INSET;
        let picture = div()
            .absolute()
            .left(px(INSET))
            .top(px(INSET))
            .w(px(THUMB_WIDTH - 2. * INSET))
            .h(px(picture_height))
            .rounded(t.radius_field)
            .bg(t.background)
            .flex()
            .items_center()
            .justify_center()
            .map(|picture| match image {
                // QML's ScreencopyView stretches the copy over the item.
                Some(image) => picture.child(
                    img(image)
                        .size_full()
                        .rounded(t.radius_field)
                        .object_fit(ObjectFit::Fill),
                ),
                None => picture.child(symbol(item.icon.clone()).size(32.).color(t.muted)),
            });
        let line = |text: SharedString| {
            t.text(text)
                .w_full()
                .overflow_hidden()
                .text_ellipsis()
                .text_size(t.text_caption)
        };
        let labels = div()
            .absolute()
            .top(px(INSET + picture_height) + t.space_small)
            // design: Picker.qml's labels sit 10 in from each side
            .left(px(10.))
            .w(px(THUMB_WIDTH - 20.))
            .flex()
            .flex_col()
            .child(line(item.title.clone()).font_weight(t.weight_title))
            .child(line(item.subtitle.clone()).text_color(t.muted));
        div()
            .id(("thumb", index))
            .relative()
            .flex_none()
            .w(px(THUMB_WIDTH))
            .h(px(THUMB_HEIGHT + LABEL_ROOM))
            .rounded(t.radius_surface)
            .bg(if selected { t.raised } else { t.surface })
            .cursor_pointer()
            .child(picture)
            .child(labels)
            .when(selected, |thumb| {
                // Drawn over, as QML's border is, so nothing inside moves.
                thumb.child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(t.radius_surface)
                        .border_2()
                        .border_color(t.accent),
                )
            })
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if *hovered && this.current != index {
                    this.current = index;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |this, _, _, cx| this.share(index, cx)))
    }

    fn header(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = cx.theme().clone();
        let Payload {
            remember,
            switchable,
            framerate,
            switching,
            ..
        } = self.payload;
        let resolution = if self.payload.resolution == "native" {
            "Native".to_owned()
        } else {
            self.payload.resolution.clone()
        };
        let label = |text: &'static str| t.text(text).text_color(t.muted).text_size(t.text_caption);
        let none = Vec::<String>::new;
        panel_header(
            "share-header",
            if switching {
                "Switch what you share"
            } else {
                "Share your screen"
            },
        )
        // A switchable share is a monitor that only exists while it's
        // shared, so the app can't remember it. Switching a running share,
        // only the quality shows.
        .when(!switching && !switchable, |header| {
            header.child(label("Remember")).child(
                switch("remember", remember)
                    .on_toggle(move |_, _, cx| cx.daemon().command(MODULE, "remember", none())),
            )
        })
        // The switchable copy's quality, which Mochi sets for its monitor;
        // each click steps to the next preset.
        .when(switchable, |header| {
            header
                .child(
                    button("framerate")
                        .tone(Tone::Ghost)
                        .text(format!("{framerate} fps"))
                        .on_click(move |_, _, cx| cx.daemon().command(MODULE, "framerate", none())),
                )
                .child(
                    button("resolution")
                        .tone(Tone::Ghost)
                        .text(resolution)
                        .on_click(move |_, _, cx| {
                            cx.daemon().command(MODULE, "resolution", none())
                        }),
                )
        })
        .when(!switching, |header| {
            header.child(label("Switchable")).child(
                switch("switchable", switchable)
                    .on_toggle(move |_, _, cx| cx.daemon().command(MODULE, "switchable", none())),
            )
        })
    }
}

impl MochiView for Picker {
    fn new(value: &Value, _init: ViewInit, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        bind_keys(cx);
        Outputs::watch(cx);
        let mut this = Self {
            payload: payload(value),
            tab: Tab::Screens,
            current: 0,
            focus: cx.focus_handle(),
            copies: HashMap::new(),
            hypr_windows: Vec::new(),
            hypr_poll: None,
        };
        this.follow_hyprland(cx);
        this
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.payload = payload(value);
        self.follow_hyprland(cx);
        cx.notify();
    }
}

impl Render for Picker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The keys come here while it shows, as `forceActiveFocus` gave them:
        // the island takes the focus back for itself when a view had none
        // in its last frame, as when the picker returns from drawing.
        if !self.focus.contains_focused(window, cx) {
            window.focus(&self.focus, cx);
        }
        let items = self.items(cx);
        self.sync_copies(&items, cx);
        let count = items.len();
        let t = cx.theme().clone();
        let gap = f32::from(t.space_small);
        let width = COLUMNS as f32 * THUMB_WIDTH + (COLUMNS - 1) as f32 * gap;

        let this = cx.entity();
        let tabs = segmented(
            "share-tabs",
            vec![
                SegmentOption::new("screens", "Screens").icon("display"),
                SegmentOption::new("windows", format!("Windows ({})", self.windows().len()))
                    .icon("window"),
            ],
            self.tab.value(),
        )
        .flex_1()
        .h(px(ROW_HEIGHT))
        .rounded(px(ROW_HEIGHT / 2.))
        .on_pick(move |value, _, cx| {
            let tab = if value == "windows" {
                Tab::Windows
            } else {
                Tab::Screens
            };
            this.update(cx, |this, cx| this.set_tab(tab, cx));
        });
        let region = button("share-region")
            .icon("region")
            .text("Region")
            .h(px(ROW_HEIGHT))
            .rounded(px(ROW_HEIGHT / 2.))
            .on_click(|_, _, cx| cx.daemon().command(MODULE, "region", Vec::<String>::new()));

        let thumbs: Vec<_> = items
            .iter()
            .enumerate()
            .map(|(index, item)| self.thumb(index, item, cx))
            .collect();
        let mut rows = Vec::new();
        let mut thumbs = thumbs.into_iter();
        loop {
            let row: Vec<_> = thumbs.by_ref().take(COLUMNS).collect();
            if row.is_empty() {
                break;
            }
            rows.push(div().flex_none().flex().gap(t.space_small).children(row));
        }

        div()
            .id("share-picker")
            .key_context("SharePicker")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .on_action(cx.listener(|this, _: &SwitchTab, _, cx| {
                let tab = this.tab.other();
                this.set_tab(tab, cx);
            }))
            .p(t.padding)
            .flex()
            .flex_col()
            .gap(t.space_medium)
            .w(px(width) + t.padding * 2.)
            .child(self.header(cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(t.space_small)
                    .child(tabs)
                    .child(region),
            )
            .when(count == 0, |column| {
                column.child(
                    t.text("No windows to share")
                        .h(px(EMPTY_HEIGHT))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(t.muted),
                )
            })
            // At most three rows; more scroll.
            .child(
                scroll_area("share-thumbs")
                    .w(px(width))
                    .h(px(grid_height(count, gap)))
                    .content(move |content| content.flex().flex_col().gap(px(gap)))
                    .children(rows),
            )
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Picker>(MODULE, "Picker");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The tour step's payload in `modules/share/src/tour.rs`.
    #[test]
    fn the_tour_payload_parses() {
        let parsed: Payload = payload(&json!({
            "remember": false,
            "switchable": true,
            "framerate": 60,
            "resolution": "native",
            "switching": false,
            "windows": [
                {"handle": "94", "class": "firefox", "title": "Docs", "address": ""},
                {"handle": "95", "class": "kitty", "title": "Terminal", "address": ""}
            ],
            "drawing": false
        }));
        assert!(parsed.switchable && !parsed.remember && !parsed.switching);
        assert_eq!(parsed.framerate, 60);
        assert_eq!(parsed.resolution, "native");
        assert_eq!(parsed.windows.len(), 2);
        assert_eq!(parsed.windows[1].handle, "95");
        assert_eq!(parsed.windows[1].class, "kitty");
        assert_eq!(parsed.windows[0].title, "Docs");
    }

    /// What `Pick::payload` in `modules/share/src/lib.rs` sends, with the
    /// output, and a missing quality falling back as QML's `??` does.
    #[test]
    fn the_backend_payload_parses() {
        let parsed: Payload = payload(&json!({
            "remember": true,
            "switchable": false,
            "switching": true,
            "windows": [],
            "output": "DP-1",
            "drawing": false
        }));
        assert!(parsed.remember && parsed.switching);
        assert_eq!(parsed.framerate, 60);
        assert_eq!(parsed.resolution, "native");
    }

    #[test]
    fn moving_wraps_around() {
        assert_eq!(moved(0, -1, 5), 4);
        assert_eq!(moved(4, 1, 5), 0);
        assert_eq!(moved(1, 3, 5), 4);
        assert_eq!(moved(1, -3, 5), 3);
        assert_eq!(moved(0, 3, 2), 1);
        assert_eq!(moved(2, 1, 0), 2);
    }

    #[test]
    fn the_grid_shows_at_most_three_rows() {
        let cell = THUMB_HEIGHT + LABEL_ROOM;
        assert_eq!(grid_height(0, 8.), 0.);
        assert_eq!(grid_height(3, 8.), cell);
        assert_eq!(grid_height(4, 8.), 2. * cell + 8.);
        assert_eq!(grid_height(20, 8.), 3. * cell + 16.);
    }
}
