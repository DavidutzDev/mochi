//! `Card.qml`: the control center's Today card: the time, large, and
//! beside it the weekday and the date; the stopwatch instead while it has
//! time on it, with a button to pause or resume it; or a reminder due
//! within a day. Its heading opens the Clock page. The payload is the clock
//! module's state.

use std::time::Duration;

use gpui::prelude::FluentBuilder as _;
use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Task, Window, div};
use mochi_ui_kit::button::{Tone, action_button};
use mochi_ui_kit::clock_time::{self, ClockTime, day_name, month_name, pad};
use mochi_ui_kit::rolling_text::{rolling_text, tabular};
use mochi_ui_kit::ticker::now_ms;
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, Value, ViewInit, payload,
};

use crate::MODULE;
use crate::state::{Clock, Reminder};
use crate::time;

pub(crate) struct Card {
    clock: Clock,
    /// `ClockTime`'s five second timer.
    _tick: Task<()>,
    /// Every 100 ms while the stopwatch runs.
    running: Option<Task<()>>,
}

/// The stopwatch's time as the Stopwatch tab writes it: "1:23.4", or
/// "1:02:03.45" with hundredths.
fn format(ms: f64, hundredths: bool) -> String {
    let ms = ms.max(0.);
    let fraction = if hundredths {
        pad(((ms / 10.).floor() as u64 % 100) as u32)
    } else {
        ((ms / 100.).floor() as u64 % 10).to_string()
    };
    let seconds = (ms / 1000.).floor() as u64;
    let hours = seconds / 3600;
    let minutes = (seconds / 60) % 60;
    let rest = format!("{}.{fraction}", pad((seconds % 60) as u32));
    if hours > 0 {
        format!("{hours}:{}:{rest}", pad(minutes as u32))
    } else {
        format!("{minutes}:{rest}")
    }
}

impl Card {
    fn elapsed(&self, now: f64) -> f64 {
        let watch = &self.clock.stopwatch;
        watch.banked_ms + watch.since_ms.map_or(0., |since| (now - since).max(0.))
    }

    /// The first reminder not done, as on Today, when it's due within a
    /// day or already is.
    fn next(&self, now: f64) -> Option<&Reminder> {
        self.clock
            .next()
            .filter(|first| first.due() * 1000. - now < 24. * 3600. * 1000.)
    }

    /// Redraws every 100 ms while the stopwatch runs.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let runs = self.clock.stopwatch.since_ms.is_some();
        if runs == self.running.is_some() {
            return;
        }
        self.running = runs.then(|| {
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(100))
                        .await;
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                }
            })
        });
    }
}

impl MochiView for Card {
    fn new(value: &Value, _init: ViewInit, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut card = Self {
            clock: payload(value),
            _tick: clock_time::tick(cx, false),
            running: None,
        };
        card.follow(cx);
        card
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.clock = payload(value);
        self.follow(cx);
        cx.notify();
    }
}

impl Render for Card {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let now_ms = now_ms();
        let now = time::now();
        let here = ClockTime::here().parts();
        let twelve = self.clock.twelve();
        let running = self.clock.stopwatch.since_ms.is_some();
        let elapsed = self.elapsed(now_ms);
        let timing = elapsed > 0.;
        let next = self.next(now_ms);
        let first = if timing {
            format(elapsed, self.clock.precision == "hundredths")
        } else {
            next.map_or_else(
                || day_name(here.day, false).to_owned(),
                |next| next.text.clone(),
            )
        };
        let second = if timing {
            if running {
                "Stopwatch"
            } else {
                "Stopwatch, paused"
            }
            .to_owned()
        } else if let Some(next) = next {
            let at = next.when();
            if at.timestamp() <= now.timestamp() {
                format!("Due {}", time::relative(&at, &now))
            } else {
                let clock = time::time(&at, twelve);
                if time::same_day(&at, &now) {
                    format!("{clock} · {}", time::relative(&at, &now))
                } else {
                    format!("{}, {clock}", time::short_date(&at))
                }
            }
        } else {
            format!("{} {}", here.date, month_name(here.month, false))
        };
        div()
            .w_full()
            .h(t.row_height)
            .flex()
            .items_center()
            .gap(t.space_medium)
            .child(
                rolling_text("card-time", here.time(twelve, false))
                    .size(f32::from(t.text_display))
                    .family(t.display_family.clone())
                    .weight(t.weight_title),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        t.text(first)
                            .font_weight(t.weight_label)
                            .font_features(tabular())
                            .overflow_hidden()
                            .text_ellipsis(),
                    )
                    .when(!second.is_empty(), |el| {
                        el.child(
                            t.text(second)
                                .text_color(t.muted)
                                .overflow_hidden()
                                .text_ellipsis(),
                        )
                    }),
            )
            .when(timing, |el| {
                el.child(
                    action_button("card-toggle", window, cx)
                        .icon(if running { "pause" } else { "play" })
                        .tone(Tone::Ghost)
                        .on_click(move |_, _, cx| {
                            let action = if running { "pause" } else { "start" };
                            cx.daemon().command("clock", "stopwatch", [action]);
                        }),
                )
            })
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Card>(MODULE, "Card");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::state::tests::tour_state;

    #[test]
    fn the_payload_parses() {
        let clock: Clock = payload(&tour_state());
        assert_eq!(clock.stopwatch.banked_ms, 0.);
        assert_eq!(clock.stopwatch.since_ms, None);
        let running: Clock = payload(&json!({
            "precision": "hundredths",
            "stopwatch": { "since_ms": 1_000.0, "banked_ms": 500, "laps": [] }
        }));
        assert_eq!(running.stopwatch.since_ms, Some(1000.));
        assert_eq!(running.precision, "hundredths");
    }

    #[test]
    fn stopwatch_times() {
        assert_eq!(format(0., false), "0:00.0");
        assert_eq!(format(83_450., false), "1:23.4");
        assert_eq!(format(83_456., true), "1:23.45");
        assert_eq!(format(3_723_450., false), "1:02:03.4");
    }
}
