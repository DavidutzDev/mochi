//! `Bubble.qml`: the bubble while a timer runs. A ring that empties as it
//! goes, with the minutes left inside it, in the accent for focus, in green
//! for a break, and in the text color for a custom timer, whose last minute
//! counts in seconds. Paused, it turns grey with a pause sign. A click
//! pauses or resumes it: the island sends the bubble's click to the module.

use gpui::{Context, Hsla, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use mochi_ui_kit::rolling_text::tabular;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::ticker::now_ms;
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, Theme, Value, ViewInit, payload};
use serde::Deserialize;

use crate::MODULE;
use crate::countdown::{Count, Tick};
use crate::ring::ring;

#[derive(Debug, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    /// How many timers the one bubble stands for.
    count: u32,
}

impl Default for Payload {
    fn default() -> Self {
        Self { count: 1 }
    }
}

// design: Bubble.qml is 26 pixels square
const SIZE: f32 = 26.;

pub(crate) struct Bubble {
    payload: Payload,
    count: Count,
    tick: Tick,
}

/// The ring's color: grey paused, the text color for a custom timer, green
/// for a break, the accent for focus.
pub(crate) fn tint(count: &Count, t: &Theme) -> Hsla {
    if count.paused {
        t.muted
    } else if count.custom() {
        t.foreground
    } else if count.resting() {
        t.success
    } else {
        t.accent
    }
}

/// What's inside the ring: seconds through a custom timer's last minute,
/// hours past 99 minutes, so it fits, otherwise minutes.
fn inside(count: &Count, now: f64) -> String {
    let remaining = count.remaining(now);
    if count.custom() && remaining < 60_000. {
        return format!("{}s", (remaining / 1000.).ceil());
    }
    let minutes = count.minutes(now);
    if minutes > 99 {
        format!("{}h", minutes.div_ceil(60))
    } else {
        minutes.to_string()
    }
}

impl Bubble {
    /// What the pointer resting on it shows beside it.
    #[allow(dead_code)] // until the kit's views can give their tooltip
    pub(crate) fn tooltip(&self) -> String {
        tooltip(&self.count, self.payload.count, now_ms())
    }
}

fn tooltip(count: &Count, many: u32, now: f64) -> String {
    let more = if many > 1 {
        format!("\nand {} more, in the clock panel", many - 1)
    } else {
        String::new()
    };
    let paused = if count.paused { ", paused" } else { "" };
    let click = if count.paused { "resume" } else { "pause" };
    format!(
        "{} · {} left{paused}{more}\nClick to {click}",
        count.what(),
        count.text(now)
    )
}

impl MochiView for Bubble {
    fn new(value: &Value, _init: ViewInit, _window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {
            payload: payload(value),
            count: Count::of(value),
            tick: Tick::default(),
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.payload = payload(value);
        self.count = Count::of(value);
        cx.notify();
    }
}

impl Render for Bubble {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = now_ms();
        self.tick.set_running(self.count.counting(now), cx);
        let t = cx.theme();
        let tint = tint(&self.count, t);
        let middle = if self.count.paused {
            // design: Bubble.qml's 12 pixel pause sign
            symbol("pause").size(12.).color(tint).into_any_element()
        } else {
            t.text(inside(&self.count, now))
                .text_size(t.text_caption - px(1.))
                .font_weight(t.weight_title)
                .font_features(tabular())
                .into_any_element()
        };
        div()
            .relative()
            .flex_none()
            .w(px(SIZE))
            .h(px(SIZE))
            .flex()
            .items_center()
            .justify_center()
            .child(div().absolute().inset_0().child(ring(
                SIZE,
                2.,
                self.count.progress(now),
                tint,
                t.raised,
            )))
            .child(middle)
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Bubble>(MODULE, "Bubble");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// A custom timer's bubble with others behind it, `timer_payload` in
    /// `modules/timer/src/lib.rs` for `timer_bubbles = "soonest"`.
    #[test]
    fn the_payload_parses() {
        let value = json!({
            "phase": "timer", "id": 1, "label": "Tea", "name": "Tea", "paused": false,
            "ends_ms": 100_000.0, "left_ms": 90_000.0, "total_ms": 120_000.0, "count": 3,
        });
        let parsed: Payload = payload(&value);
        assert_eq!(parsed, Payload { count: 3 });
        let count = Count::of(&value);
        assert_eq!(
            tooltip(&count, parsed.count, 40_000.),
            "Tea · 1:00 left\nand 2 more, in the clock panel\nClick to pause"
        );
        assert_eq!(payload::<Payload>(&json!({"phase": "focus"})).count, 1);
    }

    #[test]
    fn inside_reads_minutes_seconds_or_hours() {
        let custom = Count::of(&json!({"phase": "timer", "ends_ms": 59_000.0}));
        assert_eq!(inside(&custom, 0.), "59s");
        let focus = Count::of(&json!({"phase": "focus", "ends_ms": 59_000.0}));
        assert_eq!(inside(&focus, 0.), "1");
        let long = Count::of(&json!({"phase": "focus", "ends_ms": 6_001_000.0}));
        assert_eq!(inside(&long, 0.), "2h");
        let paused = Count::of(&json!({"phase": "focus", "paused": true, "left_ms": 1_500_000.0}));
        assert_eq!(
            tooltip(&paused, 1, 0.),
            "Focus · 25:00 left, paused\nClick to resume"
        );
    }
}
