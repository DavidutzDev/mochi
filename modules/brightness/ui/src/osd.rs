//! `Osd.qml`: a display's brightness, or the keyboard's, like the volume's
//! OSD. Scrolling on it changes that display by the module's step.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _, Render, ScrollEvent,
    Styled as _, Window, div, px,
};
use mochi_ui_kit::rolling_text::rolling_text;
use mochi_ui_kit::scroll::{Notches, wheel_angle};
use mochi_ui_kit::small::progress_bar;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{
    ActiveTheme as _, Daemon, DaemonExt as _, MochiView, Registry, Value, ViewInit, payload,
};
use serde::Deserialize;

use crate::MODULE;

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    display: Option<String>,
    percent: i64,
}

/// What this view reads of the module's state.
#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct State {
    step: Option<i64>,
}

// design: Osd.qml's bar is 160 by 6 pixels, the notice 40 tall
const BAR_WIDTH: f32 = 160.;
const BAR_HEIGHT: f32 = 6.;
const HEIGHT: f32 = 40.;

/// The keyboard's own symbol; a screen's sun grows with the level.
fn icon(display: Option<&str>, percent: i64) -> &'static str {
    match percent {
        _ if display == Some("keyboard") => "keyboard",
        ..34 => "brightness_low",
        34..67 => "brightness_medium",
        _ => "brightness_high",
    }
}

/// The `set` argument for `notches` wheel notches of `step` percent each.
fn step_arg(notches: i32, step: i64) -> String {
    let sign = if notches > 0 { "+" } else { "-" };
    format!("{sign}{}", i64::from(notches.unsigned_abs()) * step)
}

pub(crate) struct Osd {
    payload: Payload,
    /// What a touchpad's small steps add up to: one step a notch.
    wheel: Notches,
}

impl Osd {
    fn scrolled(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        let notches = self.wheel.take(wheel_angle(&event.delta).y);
        if notches == 0 {
            return;
        }
        let state: State = cx.daemon().state(MODULE).map(payload).unwrap_or_default();
        let step = step_arg(notches, state.step.unwrap_or(5));
        let display = self.payload.display.clone().unwrap_or_else(|| "all".into());
        cx.daemon().command(MODULE, "set", [step, display]);
    }
}

impl MochiView for Osd {
    fn new(value: &Value, _init: ViewInit, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        Daemon::watch_state(MODULE, cx);
        Self {
            payload: payload(value),
            wheel: Notches::default(),
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.payload = payload(value);
        cx.notify();
    }
}

impl Render for Osd {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Scrolling goes through the module, so only while it runs.
        let wheel = cx
            .daemon()
            .state(MODULE)
            .is_some()
            .then(|| cx.listener(Self::scrolled));
        let percent = self.payload.percent;
        let t = cx.theme();
        div()
            .h(px(HEIGHT))
            .px(t.padding)
            .flex()
            .items_center()
            .justify_center()
            .gap(t.space_medium)
            .when_some(wheel, |el, scrolled| el.on_scroll(scrolled))
            .child(symbol(icon(self.payload.display.as_deref(), percent)))
            .child(
                div()
                    .flex_none()
                    .w(px(BAR_WIDTH))
                    .h(px(BAR_HEIGHT))
                    .flex()
                    .items_center()
                    .child(
                        progress_bar("bar", percent as f32 / 100.)
                            .fill(t.foreground)
                            .w(px(BAR_WIDTH))
                            .h(px(BAR_HEIGHT)),
                    ),
            )
            .child(
                // The level, as wide as "100%" so the bar doesn't shift.
                rolling_text("level", format!("{percent}%"))
                    .color(t.foreground)
                    .size(f32::from(t.text_body))
                    .weight(t.weight_label)
                    .reserve("100%"),
            )
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Osd>(MODULE, "Osd");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The tour step's payload in `modules/brightness/src/tour.rs`.
    #[test]
    fn the_tour_payload_parses() {
        let parsed: Payload = payload(&json!({
            "display": "backlight",
            "name": "Built-in",
            "icon": "light_mode",
            "percent": 60
        }));
        assert_eq!(parsed.display.as_deref(), Some("backlight"));
        assert_eq!(parsed.percent, 60);
        assert_eq!(
            icon(parsed.display.as_deref(), parsed.percent),
            "brightness_medium"
        );
    }

    #[test]
    fn icons_follow_the_level() {
        assert_eq!(icon(None, 0), "brightness_low");
        assert_eq!(icon(None, 33), "brightness_low");
        assert_eq!(icon(None, 34), "brightness_medium");
        assert_eq!(icon(None, 67), "brightness_high");
        assert_eq!(icon(Some("keyboard"), 10), "keyboard");
    }

    #[test]
    fn steps_scale_with_notches() {
        assert_eq!(step_arg(1, 5), "+5");
        assert_eq!(step_arg(-2, 10), "-20");
    }
}
