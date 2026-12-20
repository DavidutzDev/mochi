//! `Panel.qml`: the clock panel, one tab at a time over a navbar, like the
//! control center's. Every tab takes the same room, so the island keeps its
//! size from tab to tab. The tabs read the clock module's state, and Today
//! the weather module's; the tour passes made-up ones as `payload.state` and
//! `payload.weather`.
//!
//! The keyboard: Tab goes through the controls and the navbar, 1 to 5 pick
//! a tab, Left and Right on the navbar move along it, and Escape closes the
//! panel.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Context, FocusHandle, Hsla, InteractiveElement as _, IntoElement, KeyDownEvent,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _,
    TextRun, Window, div, font, px,
};
use mochi_ui_kit::button::{Tone, action_button};
use mochi_ui_kit::daemon::EventKind;
use mochi_ui_kit::motion::ease;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{
    ActiveTheme as _, Daemon, DaemonExt as _, MochiView, Registry, TransitionExt as _, Value,
    ViewInit, payload,
};
use serde::Deserialize;

use crate::MODULE;
use crate::state::Weather;
use crate::tabs::{HostsTabs, Inputs, ROOM, Tabs};

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    /// The tab to show; Today without one.
    tab: Option<String>,
    /// Made-up clock state, from the tour.
    state: Option<Value>,
}

/// The tabs, in the navbar's order: id, title, icon.
const TABS: [(&str, &str, &str); 5] = [
    ("today", "Today", "light_mode"),
    ("calendar", "Calendar", "calendar_month"),
    ("timer", "Timer", "hourglass_top"),
    ("stopwatch", "Stopwatch", "timer"),
    ("world", "World", "public"),
];

// design: Panel.qml's sizes
const WIDTH: f32 = 720.;
const NAVBAR: f32 = 52.;
const TAB_HEIGHT: f32 = 34.;
const TAB_ICON: f32 = 18.;

pub(crate) struct Panel {
    /// The payload as it came, for `weather`, which may be null.
    value: Value,
    payload: Payload,
    tabs: Tabs,
    focus: FocusHandle,
    /// One per navbar tab, each a tab stop.
    tab_focus: Vec<FocusHandle>,
    hovered: Option<usize>,
    /// Whether it took the keyboard yet, as `Qt.callLater(forceActiveFocus)`.
    focused: bool,
}

impl HostsTabs for Panel {
    fn tabs(&mut self) -> &mut Tabs {
        &mut self.tabs
    }
}

impl Panel {
    /// The clock module's state: the tour's, or the module's.
    fn inputs(&self, cx: &gpui::App) -> Inputs {
        let daemon = cx.daemon();
        let state = self
            .payload
            .state
            .clone()
            .filter(|state| !state.is_null())
            .or_else(|| daemon.state("clock").cloned())
            .unwrap_or_else(|| Value::Object(Default::default()));
        let given = self.value.get("weather");
        let weather = given
            .filter(|weather| !weather.is_null())
            .or_else(|| daemon.state("weather"))
            .filter(|weather| !weather.is_null())
            .map(payload::<Weather>);
        Inputs {
            state,
            weather,
            weather_on: given.is_some() || daemon.has_module("weather"),
        }
    }

    fn pick(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some((id, _, _)) = TABS.get(index) {
            self.tabs.pick(id);
            cx.notify();
        }
    }

    /// Where the panel's own keys go: Escape closes it, and 1 to 5 pick a
    /// tab unless a text field has the keyboard.
    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        if key == "escape" {
            cx.daemon().event(EventKind::Dismiss);
            cx.stop_propagation();
            return;
        }
        let typing = window
            .context_stack()
            .iter()
            .any(|context| context.contains(mochi_ui_kit::text_field::CONTEXT));
        if typing || event.keystroke.modifiers.modified() {
            return;
        }
        if let Some(index) = key
            .parse::<usize>()
            .ok()
            .and_then(|digit| digit.checked_sub(1))
            .filter(|&index| index < TABS.len())
        {
            self.pick(index, cx);
            cx.stop_propagation();
        }
    }

    /// The width of a tab's title, as the picked tab's pill shows it.
    fn title_width(title: &str, window: &mut Window, cx: &gpui::App) -> f32 {
        let t = cx.theme();
        let mut face = font(t.font_family.clone());
        face.weight = t.weight_title;
        let run = TextRun {
            len: title.len(),
            font: face,
            color: t.background,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line = window.text_system().shape_line(
            SharedString::from(title.to_owned()),
            t.text_body,
            &[run],
            None,
        );
        f32::from(line.width)
    }

    /// Like the control center's: icons in circles, the current tab
    /// stretched into a pill with its name. Each one takes the keyboard
    /// too.
    fn navbar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = cx.theme().clone();
        let current = self.tabs.tab().to_owned();
        let count = TABS.len();
        let items: Vec<AnyElement> = TABS
            .iter()
            .enumerate()
            .map(|(index, &(id, title, icon))| {
                let selected = current == id;
                let focus = self.tab_focus[index].clone();
                let focused = focus.is_focused(window);
                let width = if selected {
                    TAB_ICON + f32::from(t.space_small) + Self::title_width(title, window, cx) + 28. // design: Panel.qml's padding around the pill's content
                } else {
                    TAB_HEIGHT
                };
                let fill: Hsla = if selected {
                    t.foreground
                } else if self.hovered == Some(index) {
                    t.raised
                } else {
                    t.raised.opacity(0.)
                };
                let previous = self.tab_focus[(index + count - 1) % count].clone();
                let next = self.tab_focus[(index + 1) % count].clone();
                let content = div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(t.space_small)
                    .child(symbol(icon).size(TAB_ICON).color(if selected {
                        t.background
                    } else {
                        t.muted
                    }))
                    .when(selected, |el| {
                        el.child(
                            t.text(title)
                                .text_color(t.background)
                                .font_weight(t.weight_title),
                        )
                    });
                div()
                    .id(("clock-tab", index))
                    .relative()
                    .flex_none()
                    .h(px(TAB_HEIGHT))
                    .track_focus(&focus.tab_stop(true))
                    .cursor_pointer()
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        if *hovered {
                            this.hovered = Some(index);
                        } else if this.hovered == Some(index) {
                            this.hovered = None;
                        }
                        cx.notify();
                    }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.pick(index, cx);
                    }))
                    .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                        match event.keystroke.key.as_str() {
                            "enter" | "space" => this.pick(index, cx),
                            "left" => window.focus(&previous, cx),
                            "right" => window.focus(&next, cx),
                            _ => return,
                        }
                        cx.stop_propagation();
                    }))
                    .child(
                        div()
                            .size_full()
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(content)
                            .transition(
                                ("clock-tab-fill", index),
                                fill,
                                t.fast,
                                ease::linear,
                                |el, fill| el.bg(fill),
                            ),
                    )
                    .when(focused, |el| {
                        el.child(
                            div()
                                .absolute()
                                // design: Panel.qml's focus ring, 3 pixels out
                                .top(px(-3.))
                                .bottom(px(-3.))
                                .left(px(-3.))
                                .right(px(-3.))
                                .rounded_full()
                                .border_2()
                                .border_color(t.accent),
                        )
                    })
                    .transition(
                        ("clock-tab-width", index),
                        width,
                        t.move_,
                        t.overshoot(),
                        |el, width| el.w(px(width)),
                    )
                    .into_any_element()
            })
            .collect();
        div()
            .relative()
            .flex_none()
            .w_full()
            .h(px(NAVBAR))
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(t.space_small)
                    .children(items),
            )
            .when(cx.daemon().has_module("settings"), |el| {
                // The clock's settings.
                el.child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .right(t.space_large)
                        .flex()
                        .items_center()
                        .child(
                            action_button("clock-settings", window, cx)
                                .icon("settings")
                                .tone(Tone::Ghost)
                                .on_click(|_, _, cx| {
                                    cx.daemon().command("settings", "open", ["clock"]);
                                }),
                        ),
                )
            })
            .into_any_element()
    }
}

impl MochiView for Panel {
    fn new(value: &Value, _init: ViewInit, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        Daemon::watch_state("clock", cx);
        Daemon::watch_state("weather", cx);
        Daemon::watch_session(cx);
        let payload: Payload = payload(value);
        let focus = cx.focus_handle();
        Self {
            value: value.clone(),
            tabs: Tabs::new(payload.tab.clone().unwrap_or_else(|| "today".into())),
            payload,
            focus,
            tab_focus: TABS.iter().map(|_| cx.focus_handle()).collect(),
            hovered: None,
            focused: false,
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        let payload: Payload = payload(value);
        // `mochi ipc clock open <tab>` while it's open switches tabs.
        self.tabs.pick(payload.tab.as_deref().unwrap_or("today"));
        self.value = value.clone();
        self.payload = payload;
        cx.notify();
    }
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Once it is in the island, so the keys reach it.
        if !self.focused {
            self.focused = true;
            window.focus(&self.focus, cx);
        }
        let t = cx.theme().clone();
        let inputs = self.inputs(cx);
        let ids: Vec<&str> = TABS.iter().map(|(id, _, _)| *id).collect();
        let page = self.tabs.view(&ids, &inputs, window, cx);
        let navbar = self.navbar(window, cx);
        let margin = t.space_large;
        div()
            .id("clock-panel")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .w(px(WIDTH))
            .h(margin + px(ROOM) + t.space_medium + px(1.) + px(NAVBAR))
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_none()
                    .mt(margin)
                    .mx(margin)
                    .h(px(ROOM))
                    .child(page),
            )
            .child(
                div()
                    .flex_none()
                    .mt(t.space_medium)
                    .mx(margin)
                    .h(px(1.))
                    .bg(t.raised),
            )
            .child(navbar)
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Panel>(MODULE, "Panel");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::state::tests::{tour_state, tour_weather};

    /// The payload the tour's Panel step sends (`modules/clock/src/tour.rs`)
    /// and the one `mochi ipc clock open` sends (`modules/clock/src/lib.rs`).
    #[test]
    fn the_payload_parses() {
        let tour = json!({ "tab": "today", "state": tour_state(), "weather": tour_weather() });
        let parsed: Payload = payload(&tour);
        assert_eq!(parsed.tab.as_deref(), Some("today"));
        assert!(parsed.state.is_some_and(|state| state["world"].is_array()));
        let opened: Payload = payload(&json!({ "output": "DP-1", "tab": "world" }));
        assert_eq!(opened.tab.as_deref(), Some("world"));
        assert_eq!(opened.state, None);
    }
}
