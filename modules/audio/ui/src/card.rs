//! `Card.qml`: the control center's home card, the output's volume as a
//! slider, the icon muting it. Without the audio server, it steps aside.

use std::time::Duration;

use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Task, Window, div};
use mochi_ui_kit::slider::slider_row;
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, Value, ViewInit, payload,
};

use crate::MODULE;
use crate::mixer::model::Mixer as Payload;

pub(crate) struct Card {
    payload: Payload,
    /// Dragging sends a level at most every 50 ms; letting go sends the last.
    pending: Option<i64>,
    throttle: Option<Task<()>>,
}

fn send(level: i64, cx: &gpui::App) {
    cx.daemon()
        .command("audio", "volume", ["output", &level.to_string()]);
}

/// The slider's place: the volume, at most the maximum, over the maximum.
fn value(payload: &Payload) -> f32 {
    let max = payload.max_volume();
    let volume = payload.output.as_ref().map_or(0., |o| o.volume);
    (volume.min(max) / max) as f32
}

impl Card {
    fn moved(&mut self, value: f32, cx: &mut Context<Self>) {
        self.pending = Some((f64::from(value) * self.payload.max_volume()).round() as i64);
        if self.throttle.is_none() {
            self.throttle = Some(cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
                let _ = this.update(cx, |card, cx| {
                    card.throttle = None;
                    if let Some(level) = card.pending.take() {
                        send(level, cx);
                    }
                });
            }));
        }
    }

    fn released(&mut self, value: f32, cx: &mut Context<Self>) {
        self.throttle = None;
        self.pending = None;
        send(
            (f64::from(value) * self.payload.max_volume()).round() as i64,
            cx,
        );
    }
}

impl MochiView for Card {
    fn new(value: &Value, _init: ViewInit, _window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {
            payload: payload(value),
            pending: None,
            throttle: None,
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.payload = payload(value);
        cx.notify();
    }

    fn hidden(&self) -> bool {
        !self.payload.connected || self.payload.output.is_none()
    }
}

impl Render for Card {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let muted = self.payload.output.as_ref().is_some_and(|o| o.muted);
        let this = cx.entity();
        let moved = {
            let this = this.clone();
            move |v: f32, _: &mut Window, cx: &mut gpui::App| {
                this.update(cx, |card, cx| card.moved(v, cx));
            }
        };
        let released = move |v: f32, _: &mut Window, cx: &mut gpui::App| {
            this.update(cx, |card, cx| card.released(v, cx));
        };
        div().w_full().h(t.row_height).flex().items_center().child(
            slider_row(
                "volume",
                if muted { "volume-muted" } else { "volume" },
                value(&self.payload),
            )
            .w_full()
            .maximum(self.payload.max_volume() as f32)
            .on_moved(moved)
            .on_released(released)
            .on_icon(|_, _, cx| cx.daemon().command("audio", "mute", ["output"])),
        )
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Card>(MODULE, "Card");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The control center card gets the module's state, the mixer payload.
    #[test]
    fn the_payload_parses_and_hides_without_an_output() {
        let parsed: Payload = payload(&json!({
            "connected": true, "max_volume": 150,
            "output": {"name": "out", "description": "Arctis Nova 7", "volume": 180,
                       "muted": false, "icon": "headset", "default": true}
        }));
        assert_eq!(value(&parsed), 1.);
        let none: Payload = payload(&json!({"connected": true, "output": null}));
        assert!(none.output.is_none());
        assert_eq!(value(&none), 0.);
    }
}
