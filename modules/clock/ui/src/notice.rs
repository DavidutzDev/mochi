//! `Notice.qml`: a reminder came due: what, and when it was set for, with
//! how long ago when that's a while, like after a suspend. Snooze brings it
//! up again in 10 minutes; Done closes it for good. Left alone, it goes
//! after a minute and stays due on the clock panel.

use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use jiff::Zoned;
use mochi_ui_kit::button::{Tone, action_button};
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, Value, ViewInit, payload,
};
use serde::Deserialize;

use crate::MODULE;
use crate::state::id_arg;
use crate::time;

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    id: Value,
    text: String,
    /// Epoch seconds it was set for; the tour's has none.
    at: Option<f64>,
    /// "12" or "24".
    hours: String,
}

// design: Notice.qml's sizes
const WIDTH: f32 = 420.;
const BELL: f32 = 40.;

pub(crate) struct Notice {
    payload: Payload,
    /// When it showed, as QML's `readonly property date now`.
    now: Zoned,
}

/// "Reminder for 19:30", with how late when that's more than a few
/// minutes; "Due now" without a time.
fn subtitle(at: Option<f64>, now: &Zoned, twelve: bool) -> String {
    let Some(at) = at else {
        return "Due now".into();
    };
    let at = time::local(at);
    let clock = time::time(&at, twelve);
    let day = if time::same_day(&at, now) {
        clock
    } else {
        format!("{}, {clock}", time::short_date(&at))
    };
    let late = now.timestamp().as_millisecond() - at.timestamp().as_millisecond();
    if late > 5 * 60_000 {
        format!("Reminder for {day}, {}", time::relative(&at, now))
    } else {
        format!("Reminder for {day}")
    }
}

impl MochiView for Notice {
    fn new(value: &Value, _init: ViewInit, _window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {
            payload: payload(value),
            now: time::now(),
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.payload = payload(value);
        cx.notify();
    }
}

impl Render for Notice {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let twelve = self.payload.hours == "12";
        let id = id_arg(&self.payload.id);
        let snooze = id.clone();
        div()
            .w(px(WIDTH))
            .p(t.padding)
            .flex()
            .flex_col()
            .gap(t.space_medium)
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(t.space_medium)
                    .child(
                        div()
                            .flex_none()
                            .size(px(BELL))
                            .rounded_full()
                            .bg(t.accent)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                symbol("notifications")
                                    .size(f32::from(t.text_headline))
                                    .color(t.on_accent)
                                    .filled(true),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.)) // design: Notice.qml's spacing
                            .child(
                                t.text(self.payload.text.clone())
                                    .text_size(t.text_title)
                                    .font_weight(t.weight_title)
                                    .whitespace_normal()
                                    .line_clamp(3),
                            )
                            .child(
                                t.text(subtitle(self.payload.at, &self.now, twelve))
                                    .text_color(t.muted)
                                    .overflow_hidden()
                                    .text_ellipsis(),
                            ),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .justify_end()
                    .gap(t.space_small)
                    .child(
                        action_button("notice-snooze", window, cx)
                            .text("Snooze 10 min")
                            .icon("snooze")
                            .tone(Tone::Ghost)
                            .on_click(move |_, _, cx| {
                                cx.daemon().command("clock", "snooze", [snooze.clone()]);
                            }),
                    )
                    .child(
                        action_button("notice-done", window, cx)
                            .text("Done")
                            .icon("check")
                            .tone(Tone::Accent)
                            .on_click(move |_, _, cx| {
                                cx.daemon().command("clock", "done", [id.clone()]);
                            }),
                    ),
            )
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Notice>(MODULE, "Notice");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The tour's step (`modules/clock/src/tour.rs`) and the module's own
    /// (`modules/clock/src/lib.rs`), which has a time.
    #[test]
    fn the_payload_parses() {
        let tour: Payload = payload(&json!({ "id": 1, "text": "Water the plants", "hours": "24" }));
        assert_eq!(tour.text, "Water the plants");
        assert_eq!(tour.at, None);
        assert_eq!(id_arg(&tour.id), "1");
        assert_eq!(subtitle(tour.at, &time::now(), false), "Due now");
        let due: Payload = payload(&json!({
            "id": 7, "text": "Call", "at": 1_792_571_400, "hours": "12"
        }));
        assert_eq!(due.at, Some(1_792_571_400.));
        assert_eq!(due.hours, "12");
    }

    #[test]
    fn late_reminders_say_how_late() {
        let now = time::local(1_792_571_400.);
        let on_time = subtitle(Some(1_792_571_400. - 60.), &now, false);
        assert!(on_time.starts_with("Reminder for ") && !on_time.contains("ago"));
        let late = subtitle(Some(1_792_571_400. - 3. * 3600.), &now, false);
        assert!(late.ends_with(", 3 h ago"), "{late}");
    }
}
