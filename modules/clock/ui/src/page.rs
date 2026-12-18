//! `Page.qml`: the control center's Clock page: the clock panel's Today,
//! Calendar, Stopwatch and World tabs, the same views, picked on a row at
//! the top. The timer has a card of its own in the control center, so it's
//! left out. The payload is the clock module's state.

use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use mochi_ui_kit::segmented::{SegmentOption, segmented};
use mochi_ui_kit::{
    ActiveTheme as _, Daemon, DaemonExt as _, MochiView, Registry, Value, ViewInit, payload,
};

use crate::MODULE;
use crate::state::Weather;
use crate::tabs::{HostsTabs, Inputs, ROOM, Tabs};

/// The tabs, in the picker's order: id, label, icon.
const TABS: [(&str, &str, &str); 4] = [
    ("today", "Today", "light_mode"),
    ("calendar", "Calendar", "calendar_month"),
    ("stopwatch", "Stopwatch", "timer"),
    ("world", "World", "public"),
];

// design: Page.qml's picker
const PICKER_WIDTH: f32 = 520.;
const PICKER_HEIGHT: f32 = 36.;

pub(crate) struct Page {
    /// The clock module's state.
    state: Value,
    tabs: Tabs,
}

impl HostsTabs for Page {
    fn tabs(&mut self) -> &mut Tabs {
        &mut self.tabs
    }
}

impl MochiView for Page {
    fn new(value: &Value, _init: ViewInit, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        Daemon::watch_state("weather", cx);
        Daemon::watch_session(cx);
        Self {
            state: value.clone(),
            tabs: Tabs::new("today"),
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        if self.state != *value {
            self.state = value.clone();
            cx.notify();
        }
    }
}

impl Render for Page {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let daemon = cx.daemon();
        let inputs = Inputs {
            state: if self.state.is_null() {
                Value::Object(Default::default())
            } else {
                self.state.clone()
            },
            weather: daemon
                .state("weather")
                .filter(|weather| !weather.is_null())
                .map(payload::<Weather>),
            weather_on: daemon.has_module("weather"),
        };
        let ids: Vec<&str> = TABS.iter().map(|(id, _, _)| *id).collect();
        let view = self.tabs.view(&ids, &inputs, window, cx);
        let this = cx.entity();
        let options = TABS
            .iter()
            .map(|&(value, label, icon)| SegmentOption::new(value, label).icon(icon))
            .collect();
        div()
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .gap(t.space_medium)
            .child(
                div().flex_none().w_full().max_w(px(PICKER_WIDTH)).child(
                    segmented("clock-page-tabs", options, self.tabs.tab().to_owned())
                        .keyboard(true)
                        .w_full()
                        .h(px(PICKER_HEIGHT))
                        .on_pick(move |value, _, cx| {
                            this.update(cx, |page, cx| {
                                page.tabs.pick(value);
                                cx.notify();
                            });
                        }),
                ),
            )
            .child(div().flex_none().w_full().h(px(ROOM)).child(view))
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Page>(MODULE, "Page");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Clock;
    use crate::state::tests::tour_state;

    /// The control center passes the clock module's state as the payload.
    #[test]
    fn the_payload_is_the_state() {
        let clock: Clock = payload(&tour_state());
        assert_eq!(clock.world.len(), 3);
        assert!(TABS.iter().all(|(id, _, _)| *id != "timer"));
    }
}
