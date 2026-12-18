//! `RecordingWide.qml`: the wide recording bubble, the red dot and how long
//! it has recorded.

use gpui::{
    App, Context, IntoElement, ParentElement as _, Render, Styled as _, Task, Window, div, px,
};
use mochi_ui_kit::clock_time;
use mochi_ui_kit::rolling_text::rolling_text;
use mochi_ui_kit::ticker::now_ms;
use mochi_ui_kit::{
    ActiveTheme as _, MochiView, Registry, Ticker, Value, ViewInit, WindowInfo, payload,
};
use serde::Deserialize;

use crate::MODULE;
use crate::recording::{BUBBLE, DOT, breathe, dot};

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Payload {
    /// When the recording started, in milliseconds since the epoch.
    pub(crate) started_ms: Option<f64>,
}

/// `m:ss`, or `h:mm:ss` from an hour on, for the time since `started_ms`.
pub(crate) fn elapsed(started_ms: Option<f64>, now: f64) -> String {
    let started = started_ms.unwrap_or(now);
    let seconds = ((now - started) / 1000.).floor().max(0.) as u64;
    let minutes = seconds / 60;
    let rest = seconds % 60;
    if minutes >= 60 {
        format!("{}:{:02}:{rest:02}", minutes / 60, minutes % 60)
    } else {
        format!("{minutes}:{rest:02}")
    }
}

/// The dot and the time, shared with `Controls`.
pub(crate) fn line(started_ms: Option<f64>, ticker: &Ticker, cx: &App) -> impl IntoElement + use<> {
    let t = cx.theme();
    div()
        .flex()
        .items_center()
        .gap(t.space_small)
        .child(
            // The dot is 12 wide in a bubble-tall item.
            div()
                .flex_none()
                .w(px(DOT))
                .h(px(BUBBLE))
                .flex()
                .items_center()
                .justify_center()
                .child(dot(ticker, cx)),
        )
        .child(
            rolling_text("time", elapsed(started_ms, now_ms()))
                .color(t.foreground)
                .size(f32::from(t.text_body)),
        )
}

pub(crate) struct RecordingWide {
    payload: Payload,
    window: WindowInfo,
    ticker: Ticker,
    /// Redraws each second for the time.
    _clock: Task<()>,
}

impl MochiView for RecordingWide {
    fn new(value: &Value, init: ViewInit, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            payload: payload(value),
            window: init.window,
            ticker: Ticker::new(),
            _clock: clock_time::tick(cx, true),
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.payload = payload(value);
        cx.notify();
    }
}

impl Render for RecordingWide {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        breathe(&mut self.ticker, &self.window, cx);
        line(self.payload.started_ms, &self.ticker, cx)
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<RecordingWide>(MODULE, "RecordingWide");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The bubble's payload, as `Recorder::payload` in `modules/capture/src/lib.rs` sends it.
    #[test]
    fn the_payload_parses() {
        let parsed: Payload = payload(&json!({
            "started_ms": 1_700_000_000_000_u64,
            "output": "DP-1",
            "screens": ["DP-1", "HDMI-A-1"],
        }));
        assert_eq!(parsed.started_ms, Some(1_700_000_000_000.));
        // The tour step sends no time: it shows 0:00.
        let tour: Payload = payload(&json!({"area": "center-right"}));
        assert_eq!(elapsed(tour.started_ms, 5000.), "0:00");
    }

    #[test]
    fn the_time_reads_like_qml() {
        assert_eq!(elapsed(Some(0.), 0.), "0:00");
        assert_eq!(elapsed(Some(0.), 59_999.), "0:59");
        assert_eq!(elapsed(Some(0.), 61_000.), "1:01");
        assert_eq!(elapsed(Some(0.), 3_600_000.), "1:00:00");
        assert_eq!(elapsed(Some(0.), 3_725_000.), "1:02:05");
        // A start in the future reads 0:00.
        assert_eq!(elapsed(Some(10_000.), 0.), "0:00");
    }
}
