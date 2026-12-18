//! `Bubble.qml`: while a reading stays critical, its icon and value in red,
//! breathing. A click opens the control center's Performance page; the
//! module does that on the bubble's click.

use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use mochi_ui_kit::rolling_text::rolling_text;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{
    ActiveTheme as _, Daemon, DaemonExt as _, MochiView, Registry, Ticker, Value, ViewInit,
    WindowInfo, ease, payload,
};
use serde::Deserialize;

use crate::MODULE;
use crate::widget::{Critical, list};

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    #[serde(deserialize_with = "list")]
    critical: Vec<Critical>,
}

/// What the pointer resting on it shows beside it: "CPU at 92% · GPU at
/// 88 °C". The island asks the bubble's own tooltip today; see
/// `docs/gpui-port/requests/U7.md`.
#[allow(dead_code)]
pub(crate) fn tooltip(value: &Value) -> String {
    let payload: Payload = payload(value);
    payload
        .critical
        .iter()
        .map(|reading| format!("{} at {}", reading.label, reading.value))
        .collect::<Vec<_>>()
        .join(" · ")
}

/// The bubble's opacity `ms` into its breath: down to 0.5 over `half` ms,
/// then back up, easing in and out (QML's looping `SequentialAnimation`).
fn breath(ms: f64, half: f64) -> f32 {
    if half <= 0. {
        return 1.;
    }
    let phase = ms.rem_euclid(half * 2.);
    if phase < half {
        1. - 0.5 * ease::in_out_sine((phase / half) as f32)
    } else {
        0.5 + 0.5 * ease::in_out_sine(((phase - half) / half) as f32)
    }
}

pub(crate) struct Bubble {
    payload: Payload,
    window: WindowInfo,
    ticker: Ticker,
    /// The ticker's time when it started, where the breath begins.
    since: Option<f64>,
}

impl MochiView for Bubble {
    fn new(value: &Value, init: ViewInit, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        // `covered` comes with the session.
        Daemon::watch_session(cx);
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
}

impl Render for Bubble {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let half = cx.theme().duration(900.).as_secs_f64() * 1000.;
        let shown = cx.daemon().shows(&self.window);
        self.ticker.set_running(shown && half > 0., cx);
        let now = self.ticker.now(cx);
        let opacity = if self.ticker.running() {
            let since = *self.since.get_or_insert(now);
            breath(now - since, half)
        } else {
            self.since = None;
            1.
        };
        let t = cx.theme();
        div()
            // design: Bubble.qml is 26 pixels tall, 5 pixels each side
            .h(px(26.))
            .px(px(5.))
            .flex()
            .items_center()
            .justify_center()
            .gap(t.space_small)
            .opacity(opacity)
            .children(self.payload.critical.iter().map(|reading| {
                div()
                    .flex()
                    .items_center()
                    .gap(t.space_tiny)
                    .child(symbol(reading.icon.clone()).size(14.).color(t.danger))
                    .child(
                        rolling_text(
                            gpui::SharedString::from(format!("value-{}", reading.label)),
                            reading.value.clone(),
                        )
                        .color(t.danger)
                        .size(f32::from(t.text_caption))
                        .weight(t.weight_title),
                    )
            }))
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Bubble>(MODULE, "Bubble");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// What `publish` in `modules/performance/src/lib.rs` shows in the
    /// bubble.
    fn critical() -> Value {
        json!({"critical": [
            {"icon": "chip", "label": "CPU", "value": "92%"},
            {"icon": "gpu", "label": "GPU temperature", "value": "88 °C"}
        ]})
    }

    #[test]
    fn the_payload_parses() {
        let parsed: Payload = payload(&critical());
        assert_eq!(parsed.critical.len(), 2);
        assert_eq!(parsed.critical[1].icon, "gpu");
        assert_eq!(parsed.critical[1].value, "88 °C");
    }

    #[test]
    fn the_tooltip_names_each_reading() {
        assert_eq!(
            tooltip(&critical()),
            "CPU at 92% · GPU temperature at 88 °C"
        );
        assert_eq!(tooltip(&json!({})), "");
    }

    #[test]
    fn it_breathes_down_to_half_and_back() {
        assert_eq!(breath(0., 900.), 1.);
        assert!((breath(900., 900.) - 0.5).abs() < 1e-6);
        assert!((breath(1800., 900.) - 1.).abs() < 1e-6);
        assert!((breath(450., 900.) - 0.75).abs() < 1e-6);
        // Reduced motion: still.
        assert_eq!(breath(450., 0.), 1.);
    }
}
