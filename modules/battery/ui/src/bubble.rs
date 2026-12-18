//! `Bubble.qml`: the warning while the battery is low, its level, red when
//! critical. A click opens the control center, which the bubble host does.
//! While critical it pulses, hard to miss.

use gpui::{
    Context, IntoElement, ParentElement as _, Render, SharedString, Styled as _, Window, div, px,
};
use mochi_ui_kit::rolling_text::rolling_text;
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, Ticker, Value, ViewInit, WindowInfo,
    ease, payload,
};
use serde::Deserialize;

use crate::MODULE;
use crate::gauge::{gauge, percent};

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    level: f64,
    critical: bool,
    /// How long until empty, like "1 h 20 min", when UPower knows.
    left: Option<String>,
}

pub(crate) struct Bubble {
    payload: Payload,
    window: WindowInfo,
    /// The pulse's clock, running only while critical and shown.
    ticker: Ticker,
    /// When the pulse started, on the ticker's clock.
    since: Option<f64>,
}

/// What the pointer resting on it shows beside it.
pub(crate) fn tooltip(level: f64, left: Option<&str>) -> String {
    let mut parts = vec![format!("Battery at {}", percent(level))];
    if let Some(left) = left.filter(|left| !left.is_empty()) {
        parts.push(format!("{left} left"));
    }
    parts.join(" \u{b7} ")
}

/// The pulse's opacity `ms` into it: down to 0.45 over `half` milliseconds,
/// then back up, eased in and out.
fn pulse(ms: f64, half: f64) -> f32 {
    if half <= 0. {
        return 1.;
    }
    let at = ms.rem_euclid(half * 2.);
    let progress = if at < half { at / half } else { 2. - at / half };
    1. - 0.55 * ease::in_out_sine(progress as f32)
}

impl MochiView for Bubble {
    fn new(value: &Value, init: ViewInit, _window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {
            payload: payload(value),
            window: init.window,
            ticker: Ticker::new(),
            since: None,
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.payload = payload(value);
        cx.notify();
    }

    fn tooltip(&self) -> Option<SharedString> {
        Some(tooltip(self.payload.level, self.payload.left.as_deref()).into())
    }
}

impl Render for Bubble {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let half = f64::from(cx.theme().duration(800.).as_millis() as u32);
        let pulsing = self.payload.critical && half > 0. && cx.daemon().shows(&self.window);
        self.ticker.set_running(pulsing, cx);
        let now = self.ticker.now(cx);
        let opacity = if pulsing {
            pulse(now - *self.since.get_or_insert(now), half)
        } else {
            self.since = None;
            1.
        };
        let t = cx.theme();
        let tint = if self.payload.critical {
            t.danger
        } else {
            t.accent
        };
        let level = self.payload.level;
        div()
            // design: Bubble.qml is 26 pixels tall, 10 wider than its row
            .h(px(26.))
            .px(px(5.))
            .flex()
            .items_center()
            .justify_center()
            .gap(t.space_tiny)
            .opacity(opacity)
            // design: Bubble.qml's size 13 gauge
            .child(gauge(level, false, tint, 13.))
            .child(
                rolling_text("level", percent(level))
                    .color(tint)
                    .size(f32::from(t.text_caption))
                    .weight(t.weight_title),
            )
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Bubble>(MODULE, "Bubble");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// What `model::bubble` sends.
    #[test]
    fn the_payload_parses() {
        let parsed: Payload = payload(&json!({"level": 8, "critical": true, "left": "25 min"}));
        assert_eq!(
            parsed,
            Payload {
                level: 8.,
                critical: true,
                left: Some("25 min".into()),
            }
        );
        let parsed: Payload = payload(&json!({"level": 30, "critical": false, "left": null}));
        assert_eq!(parsed.left, None);
    }

    #[test]
    fn the_tooltip_says_the_time_left_when_known() {
        assert_eq!(
            tooltip(8., Some("25 min")),
            "Battery at 8% \u{b7} 25 min left"
        );
        assert_eq!(tooltip(30., None), "Battery at 30%");
    }

    #[test]
    fn the_pulse_dips_and_comes_back() {
        assert_eq!(pulse(0., 800.), 1.);
        assert!((pulse(800., 800.) - 0.45).abs() < 1e-5);
        assert!((pulse(1600., 800.) - 1.).abs() < 1e-5);
        assert_eq!(pulse(400., 0.), 1.);
    }
}
