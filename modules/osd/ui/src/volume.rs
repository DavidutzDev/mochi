//! `Volume.qml`: the output volume. Later notices update the payload in
//! place, so the bar slides instead of the view reloading. Scrolling on it
//! changes the volume, through the audio module when it runs.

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
    percent: u32,
    muted: bool,
}

/// What this view reads of the audio module's state.
#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Audio {
    max_volume: Option<u32>,
}

// design: Volume.qml's bar is 160 by 6 pixels
const BAR_WIDTH: f32 = 160.;
const BAR_HEIGHT: f32 = 6.;

pub(crate) struct Volume {
    payload: Payload,
    /// What a touchpad's small steps add up to: 5% a notch.
    wheel: Notches,
}

/// The top of the bar: the audio module's `max_volume`, so 150% fills it
/// when the mixer goes that far.
fn max_volume(audio: Option<&Value>) -> u32 {
    let audio: Audio = audio.map(payload).unwrap_or_default();
    audio.max_volume.unwrap_or(100).max(100)
}

fn icon(percent: u32, muted: bool) -> &'static str {
    match percent {
        _ if muted => "volume-muted",
        0 => "volume-0",
        1..34 => "volume-1",
        34..67 => "volume-2",
        _ => "volume-3",
    }
}

impl Volume {
    fn scrolled(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        let notches = self.wheel.take(wheel_angle(&event.delta).y);
        if notches == 0 {
            return;
        }
        let sign = if notches > 0 { "+" } else { "-" };
        let step = format!("{sign}{}", notches.unsigned_abs() * 5);
        cx.daemon().command("audio", "volume", ["output", &step]);
    }
}

impl MochiView for Volume {
    fn new(value: &Value, _init: ViewInit, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        Daemon::watch_state("audio", cx);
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

impl Render for Volume {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let audio = cx.daemon().state("audio");
        let max = max_volume(audio);
        // Scrolling goes through the audio module, so only while it runs.
        let wheel = audio.is_some().then(|| cx.listener(Self::scrolled));
        let Payload { percent, muted } = self.payload;
        let t = cx.theme();
        let tone = if muted { t.muted } else { t.foreground };
        // Above 100% the bar turns to the accent color.
        let fill = match percent {
            _ if muted => t.muted,
            101.. => t.accent,
            _ => t.foreground,
        };
        let bar = div()
            .relative()
            .flex_none()
            .w(px(BAR_WIDTH))
            .h(px(BAR_HEIGHT))
            .flex()
            .items_center()
            .child(
                progress_bar("bar", percent.min(max) as f32 / max as f32)
                    .fill(fill)
                    .w(px(BAR_WIDTH))
                    .h(px(BAR_HEIGHT)),
            )
            .when(max > 100, |bar| {
                // Where 100% is, when the bar goes further.
                bar.child(
                    div()
                        .absolute()
                        .left(px(BAR_WIDTH * 100. / max as f32 - 1.))
                        // design: a 2 pixel mark, 3 pixels past the bar each side
                        .top(px(-3.))
                        .w(px(2.))
                        .h(px(BAR_HEIGHT + 6.))
                        .rounded(px(1.))
                        .bg(t.muted),
                )
            });
        div()
            // design: an OSD notice is 40 pixels tall
            .h(px(40.))
            .px(t.padding)
            .flex()
            .items_center()
            .justify_center()
            .gap(t.space_medium)
            .when_some(wheel, |el, scrolled| el.on_scroll(scrolled))
            .child(symbol(icon(percent, muted)).color(tone))
            .child(bar)
            .child(
                // The level, as wide as "100%" so the bar doesn't shift.
                rolling_text("level", format!("{percent}%"))
                    .color(tone)
                    .size(f32::from(t.text_body))
                    .weight(t.weight_label)
                    .reserve("100%"),
            )
    }
}

use gpui::prelude::FluentBuilder as _;

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Volume>(MODULE, "Volume");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The tour step's payload in `modules/osd/src/tour.rs`.
    #[test]
    fn the_payload_parses() {
        let parsed: Payload = payload(&json!({"percent": 45, "muted": false}));
        assert_eq!(
            parsed,
            Payload {
                percent: 45,
                muted: false
            }
        );
    }

    #[test]
    fn the_bar_tops_out_at_the_mixer_maximum() {
        assert_eq!(max_volume(None), 100);
        assert_eq!(max_volume(Some(&json!({"max_volume": 150}))), 150);
        assert_eq!(max_volume(Some(&json!({"max_volume": 80}))), 100);
        assert_eq!(max_volume(Some(&json!({}))), 100);
    }

    #[test]
    fn icons_follow_the_level() {
        assert_eq!(icon(0, false), "volume-0");
        assert_eq!(icon(33, false), "volume-1");
        assert_eq!(icon(34, false), "volume-2");
        assert_eq!(icon(67, false), "volume-3");
        assert_eq!(icon(80, true), "volume-muted");
    }
}
