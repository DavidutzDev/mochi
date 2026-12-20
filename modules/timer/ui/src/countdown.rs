//! `Countdown.qml`: what's left of the phase or of a custom timer right now.
//! The daemon sends when it runs out, `ends_ms`; this counts down from there
//! while it runs, and holds `left_ms` while paused. Seconds round up, as in
//! the daemon's status, so the last one reads 0:01.
//!
//! In QML it is an invisible item the other views read. Here the reading is
//! [`Count`], which the views in this crate share, and [`Tick`], which
//! redraws a view every 250 ms while it counts. The registered `Countdown`
//! view, which the clock panel builds through the registry, draws the time
//! left as rolling digits, since a registry view can't hand values back to
//! its host.

use std::time::Duration;

use gpui::{Context, IntoElement, Render, Task, Window};
use mochi_ui_kit::rolling_text::rolling_text;
use mochi_ui_kit::ticker::now_ms;
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, Value, ViewInit, payload};
use serde::Deserialize;

use crate::MODULE;

/// The fields of a timer payload a countdown reads: the focus session's
/// (`focus_payload` in `modules/timer/src/lib.rs`) or a custom timer's
/// (`timer_payload`).
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Count {
    pub phase: String,
    pub paused: bool,
    pub total_ms: f64,
    pub ends_ms: Option<f64>,
    pub left_ms: Option<f64>,
    pub name: Option<String>,
}

impl Default for Count {
    fn default() -> Self {
        Self {
            phase: "idle".into(),
            paused: false,
            total_ms: 0.,
            ends_ms: None,
            left_ms: None,
            name: None,
        }
    }
}

impl Count {
    /// The count in a payload; a missing or null payload is idle.
    pub fn of(value: &Value) -> Self {
        payload(value)
    }

    pub fn running(&self) -> bool {
        self.phase != "idle"
    }

    pub fn resting(&self) -> bool {
        self.phase == "break"
    }

    /// One of the custom timers, rather than the focus session.
    pub fn custom(&self) -> bool {
        self.phase == "timer"
    }

    /// Milliseconds left at `now`, a time in milliseconds since the epoch.
    pub fn remaining(&self, now: f64) -> f64 {
        if !self.running() {
            return 0.;
        }
        match self.ends_ms {
            Some(ends) if !self.paused => (ends - now).max(0.),
            _ => self.left_ms.unwrap_or(0.),
        }
    }

    /// From 1 when it starts to 0 when it runs out.
    pub fn progress(&self, now: f64) -> f32 {
        if self.total_ms > 0. {
            (self.remaining(now) / self.total_ms) as f32
        } else {
            0.
        }
    }

    /// Whole minutes left, rounded up: 1 through the last minute.
    pub fn minutes(&self, now: f64) -> u64 {
        (self.remaining(now) / 60_000.).ceil() as u64
    }

    /// m:ss, or h:mm:ss from an hour.
    pub fn text(&self, now: f64) -> String {
        let seconds = (self.remaining(now) / 1000.).ceil() as u64;
        let hours = seconds / 3600;
        let minutes = seconds / 60 % 60;
        let rest = seconds % 60;
        if hours > 0 {
            format!("{hours}:{minutes:02}:{rest:02}")
        } else {
            format!("{minutes}:{rest:02}")
        }
    }

    /// What runs: a custom timer's name, or the phase.
    pub fn what(&self) -> String {
        if self.custom() {
            self.name.clone().unwrap_or_else(|| "Timer".into())
        } else if self.resting() {
            "Break".into()
        } else {
            "Focus".into()
        }
    }

    /// Whether it still counts down, so a view needs redrawing.
    pub fn counting(&self, now: f64) -> bool {
        self.running() && !self.paused && self.remaining(now) > 0.
    }
}

/// How often a counting view redraws: `Countdown.qml`'s timer.
const EVERY: Duration = Duration::from_millis(250);

/// Redraws its view every 250 ms while on. Cheap to set on every render.
#[derive(Default)]
pub(crate) struct Tick {
    task: Option<Task<()>>,
}

impl Tick {
    pub fn set_running<V: 'static>(&mut self, running: bool, cx: &mut Context<V>) {
        if running == self.task.is_some() {
            return;
        }
        self.task = running.then(|| {
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(EVERY).await;
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                }
            })
        });
    }
}

/// The registered view: the time left, in the text color, or muted while
/// paused, as the clock panel's rows show it.
pub(crate) struct Countdown {
    count: Count,
    tick: Tick,
}

impl MochiView for Countdown {
    fn new(value: &Value, _init: ViewInit, _window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {
            count: Count::of(value),
            tick: Tick::default(),
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.count = Count::of(value);
        cx.notify();
    }
}

impl Render for Countdown {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = now_ms();
        self.tick.set_running(self.count.counting(now), cx);
        let t = cx.theme();
        rolling_text("countdown", self.count.text(now))
            .color(if self.count.paused {
                t.muted
            } else {
                t.foreground
            })
            .size(f32::from(t.text_title))
            .weight(t.weight_title)
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Countdown>(MODULE, "Countdown");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_running_focus_session_counts_from_ends_ms() {
        let count = Count::of(&json!({
            "phase": "focus", "sessions": 0, "focus_minutes": 25, "paused": false,
            "ends_ms": 1_000_000.0, "left_ms": 1_500_000.0, "total_ms": 1_500_000.0,
        }));
        assert!(count.running() && !count.resting() && !count.custom());
        let now = 1_000_000. - 61_500.;
        assert_eq!(count.remaining(now), 61_500.);
        assert_eq!(count.text(now), "1:02");
        assert_eq!(count.minutes(now), 2);
        assert_eq!(count.what(), "Focus");
        assert!(count.counting(now));
        assert_eq!(count.remaining(2_000_000.), 0.);
        assert_eq!(count.text(2_000_000.), "0:00");
    }

    #[test]
    fn paused_holds_left_ms() {
        let count = Count::of(&json!({
            "phase": "break", "paused": true, "ends_ms": 5.0, "left_ms": 3_600_000.0,
            "total_ms": 7_200_000.0,
        }));
        assert_eq!(count.remaining(1e12), 3_600_000.);
        assert_eq!(count.text(0.), "1:00:00");
        assert_eq!(count.progress(0.), 0.5);
        assert_eq!(count.what(), "Break");
        assert!(!count.counting(0.));
    }

    #[test]
    fn the_last_second_reads_one() {
        let count = Count::of(&json!({"phase": "timer", "ends_ms": 1000.0, "total_ms": 60_000.0}));
        assert_eq!(count.text(1.), "0:01");
        assert_eq!(count.what(), "Timer");
    }

    /// A custom timer's payload, `timer_payload` in `modules/timer/src/lib.rs`.
    #[test]
    fn a_custom_timer_parses() {
        let count = Count::of(&json!({
            "phase": "timer", "id": 3, "label": "Tea", "name": "Tea", "paused": false,
            "ends_ms": 900_000.0, "left_ms": 900_000.0, "total_ms": 900_000.0, "count": 1,
        }));
        assert!(count.custom());
        assert_eq!(count.what(), "Tea");
        assert_eq!(count.progress(0.), 1.);
    }

    #[test]
    fn idle_and_null_are_idle() {
        assert!(!Count::of(&json!(null)).running());
        let idle = Count::of(&json!({"phase": "idle", "sessions": 2, "focus_minutes": 25}));
        assert!(!idle.running());
        assert_eq!(idle.remaining(0.), 0.);
        assert_eq!(idle.progress(0.), 0.);
    }
}
