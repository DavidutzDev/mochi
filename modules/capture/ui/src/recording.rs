//! `Recording.qml`: the bubble while recording, a red dot that breathes.
//! Clicking it opens its controls (the island host handles the click). With
//! `wide = true` in `[bubbles.capture]`, the wide view adds the time.

use gpui::{
    App, Context, IntoElement, ParentElement as _, Render, SharedString, Styled as _, Window, div,
    px,
};
use mochi_ui_kit::ease;
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, Ticker, Value, ViewInit, WindowInfo,
};

use crate::MODULE;

// design: Recording.qml's 12 pixel dot in a 26 pixel bubble
pub(crate) const DOT: f32 = 12.;
pub(crate) const BUBBLE: f32 = 26.;
/// How faint the dot gets at the bottom of a breath.
const FAINTEST: f32 = 0.35;

/// The dot's opacity `now` milliseconds in, for a breath that takes `half`
/// milliseconds each way: 1 to 0.35 and back, easing in and out.
pub(crate) fn breath(now: f64, half: f64) -> f32 {
    let half = half.max(1.);
    let cycle = now.rem_euclid(half * 2.);
    let (t, out) = if cycle < half {
        (cycle / half, true)
    } else {
        ((cycle - half) / half, false)
    };
    let eased = ease::in_out_sine(t as f32);
    if out {
        1. - (1. - FAINTEST) * eased
    } else {
        FAINTEST + (1. - FAINTEST) * eased
    }
}

/// The breathing dot, shared with `RecordingWide` and `Controls`. The
/// owner runs `ticker` while its window shows.
pub(crate) fn dot(ticker: &Ticker, cx: &App) -> impl IntoElement + use<> {
    let t = cx.theme();
    let half = t.duration(900.).as_secs_f64() * 1000.;
    let opacity = if ticker.running() {
        breath(ticker.now(cx), half)
    } else {
        1.
    };
    div()
        .flex_none()
        .size(px(DOT))
        .rounded_full()
        .bg(t.danger)
        .opacity(opacity)
}

/// Runs `ticker` while `window` shows and motion isn't reduced, as QML's
/// `running: dot.visible && Daemon.shows(..)`.
pub(crate) fn breathe<V: 'static>(ticker: &mut Ticker, window: &WindowInfo, cx: &mut Context<V>) {
    let shows = cx.daemon().shows(window) && !cx.theme().reduced_motion;
    ticker.set_running(shows, cx);
}

/// What the pointer resting on it shows beside it (`tooltip` in QML).
fn tooltip(value: &Value) -> String {
    match value.get("output").and_then(Value::as_str) {
        Some(output) if !output.is_empty() => {
            format!("Recording {output} \u{b7} click for the controls")
        }
        _ => "Recording the screen \u{b7} click for the controls".to_owned(),
    }
}

pub(crate) struct Recording {
    window: WindowInfo,
    ticker: Ticker,
    tooltip: SharedString,
}

impl MochiView for Recording {
    fn new(value: &Value, init: ViewInit, _window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {
            window: init.window,
            ticker: Ticker::new(),
            tooltip: tooltip(value).into(),
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, _cx: &mut Context<Self>) {
        self.tooltip = tooltip(value).into();
    }

    fn tooltip(&self) -> Option<SharedString> {
        Some(self.tooltip.clone())
    }
}

impl Render for Recording {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        breathe(&mut self.ticker, &self.window, cx);
        div()
            .size(px(BUBBLE))
            .flex()
            .items_center()
            .justify_center()
            .child(dot(&self.ticker, cx))
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Recording>(MODULE, "Recording");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dot_breathes_out_and_in() {
        assert!((breath(0., 900.) - 1.).abs() < 1e-4);
        assert!((breath(900., 900.) - FAINTEST).abs() < 1e-4);
        assert!((breath(1800., 900.) - 1.).abs() < 1e-4);
        let middle = breath(450., 900.);
        assert!(middle < 1. && middle > FAINTEST);
    }

    #[test]
    fn the_tooltip_names_the_output() {
        assert_eq!(
            tooltip(&serde_json::json!({"output": "DP-1"})),
            "Recording DP-1 \u{b7} click for the controls"
        );
        assert_eq!(
            tooltip(&serde_json::json!({})),
            "Recording the screen \u{b7} click for the controls"
        );
    }
}
