//! `Controls.qml`: a recording's controls, from a click on its bubble: how
//! long it has recorded, the screens a whole-screen recording can go on to,
//! the one it records highlighted, and Stop.

use gpui::prelude::FluentBuilder as _;
use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Task, Window, div, px};
use mochi_ui_kit::button::{Tone, button};
use mochi_ui_kit::clock_time;
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, Ticker, Value, ViewInit, WindowInfo,
    payload,
};
use serde::Deserialize;

use crate::MODULE;
use crate::recording::breathe;
use crate::recording_wide::line;

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    started_ms: Option<f64>,
    /// The screen a whole-screen recording records.
    output: Option<String>,
    /// The screens it can go on to: none for a region or a window.
    screens: Vec<String>,
}

pub(crate) struct Controls {
    payload: Payload,
    window: WindowInfo,
    ticker: Ticker,
    _clock: Task<()>,
}

impl MochiView for Controls {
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

impl Render for Controls {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        breathe(&mut self.ticker, &self.window, cx);
        let t = cx.theme();
        let switchable = self.payload.screens.len() > 1;
        let current = self.payload.output.clone();
        let screens = if switchable {
            self.payload.screens.clone()
        } else {
            Vec::new()
        };
        let row = div()
            .flex()
            .items_center()
            .gap(t.space_tiny)
            .child(div().flex_none().w(t.space_tiny).h(px(1.)))
            .child(line(self.payload.started_ms, &self.ticker, cx))
            .child(div().flex_none().w(t.space_small).h(px(1.)))
            .when(switchable, |row| {
                // design: Controls.qml's 1 by 18 pixel divider
                row.child(div().flex_none().w(px(1.)).h(px(18.)).bg(t.raised))
            })
            .children(screens.into_iter().map(|screen| {
                let here = current.as_deref() == Some(screen.as_str());
                let target = screen.clone();
                button(format!("screen-{screen}"))
                    .icon("display")
                    .text(screen)
                    .tone(if here { Tone::Accent } else { Tone::Ghost })
                    .on_click(move |_, _, cx| {
                        if !here {
                            cx.daemon().command(MODULE, "switch", [target.as_str()]);
                        }
                    })
            }))
            .child(
                button("stop")
                    .icon("stop")
                    .text("Stop")
                    .tone(Tone::Danger)
                    .on_click(|_, _, cx| cx.daemon().command(MODULE, "stop", [] as [&str; 0])),
            );
        // design: Controls.qml pads its row by 6 pixels a side and 4 above and below
        div()
            .px(px(6.))
            .py(px(4.))
            .flex()
            .justify_center()
            .child(row)
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Controls>(MODULE, "Controls");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// `Recorder::payload` in `modules/capture/src/lib.rs`.
    #[test]
    fn the_payload_parses() {
        let parsed: Payload = payload(&json!({
            "started_ms": 1_700_000_000_000_u64,
            "output": "DP-1",
            "screens": ["DP-1", "HDMI-A-1"],
        }));
        assert_eq!(
            parsed,
            Payload {
                started_ms: Some(1_700_000_000_000.),
                output: Some("DP-1".into()),
                screens: vec!["DP-1".into(), "HDMI-A-1".into()],
            }
        );
        // A region recording has no output.
        let region: Payload = payload(&json!({"started_ms": 1, "output": null, "screens": []}));
        assert_eq!(region.output, None);
    }
}
