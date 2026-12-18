//! `Picker.qml`: the island while picking. The modes, the current one
//! highlighted, and what to do next; for a recording the desktop audio and
//! microphone toggles and the quality, whose buttons step through the
//! presets. A click on another mode switches to it; the overlay handles the
//! keys.

use gpui::prelude::FluentBuilder as _;
use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use mochi_ui_kit::button::{Tone, button, icon_button};
use mochi_ui_kit::edge_light::edge_light;
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, Ticker, Value, ViewInit, WindowInfo,
    payload,
};
use serde::Deserialize;
use serde_json::Value as Json;

use crate::MODULE;

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Payload {
    kind: String,
    stage: String,
    mode: String,
    modes: Vec<String>,
    /// Only whether there is one matters here.
    region: Option<Json>,
    audio: bool,
    microphone: bool,
    framerate: Option<u32>,
    resolution: Option<String>,
    codec: Option<String>,
    container: Option<String>,
}

/// A mode's label and icon.
pub(crate) fn look(mode: &str) -> Option<(&'static str, &'static str)> {
    match mode {
        "region" => Some(("Region", "region")),
        "window" => Some(("Window", "window")),
        "screen" => Some(("Screen", "display")),
        "all" => Some(("All screens", "grid")),
        _ => None,
    }
}

impl Payload {
    fn screenshot(&self) -> bool {
        self.kind == "screenshot"
    }

    fn saving(&self) -> bool {
        self.stage == "saving"
    }

    /// What to do next.
    fn hint(&self) -> String {
        if self.saving() {
            return "Saving…".into();
        }
        let verb = if self.screenshot() {
            "capture"
        } else {
            "record"
        };
        match self.mode.as_str() {
            "window" => format!("Click a window to {verb}"),
            "screen" => format!("Click a screen to {verb}"),
            "all" => format!("Click to {verb} every screen"),
            _ if self.region.as_ref().is_some_and(|region| !region.is_null()) => {
                format!("Enter to {verb}")
            }
            _ => format!("Drag to {verb}"),
        }
    }

    fn resolution_label(&self) -> String {
        match self.resolution.as_deref().unwrap_or("native") {
            "native" => "Native".into(),
            other => other.into(),
        }
    }
}

// design: Picker.qml is its 30 pixel buttons plus 4 above and below
const HEIGHT: f32 = 38.;

pub(crate) struct Picker {
    payload: Payload,
    window: WindowInfo,
    /// The edge light's sweep while saving.
    ticker: Ticker,
}

fn send(action: &'static str) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) {
    move |_, _, cx| cx.daemon().command(MODULE, action, [] as [&str; 0])
}

impl MochiView for Picker {
    fn new(value: &Value, init: ViewInit, _window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {
            payload: payload(value),
            window: init.window,
            ticker: Ticker::new(),
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.payload = payload(value);
        cx.notify();
    }
}

impl Render for Picker {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = &self.payload;
        let saving = p.saving();
        let shows = cx.daemon().shows(&self.window);
        self.ticker.set_running(saving && shows, cx);
        let now = self.ticker.now(cx);
        let t = cx.theme();
        let recording = !p.screenshot();
        let spacer = || div().flex_none().w(t.space_tiny).h(px(1.));

        let modes = p.modes.iter().map(|mode| {
            let (label, icon) = look(mode).unwrap_or(("", ""));
            let label = if label.is_empty() {
                mode.clone()
            } else {
                label.to_owned()
            };
            let current = p.mode == *mode;
            let target = mode.clone();
            button(format!("mode-{mode}"))
                .icon(icon)
                .text(label)
                .tone(if current { Tone::Accent } else { Tone::Ghost })
                .disabled(saving)
                .on_click(move |_, _, cx| {
                    if !current {
                        cx.daemon().command(MODULE, "mode", [target.as_str()]);
                    }
                })
        });

        let row = div()
            .flex()
            .items_center()
            .gap(t.space_tiny)
            .children(modes)
            // design: Picker.qml's 1 by 18 pixel divider
            .child(div().flex_none().w(px(1.)).h(px(18.)).bg(t.raised))
            .child(spacer())
            .child(
                t.text(p.hint())
                    .text_color(t.muted)
                    .text_size(t.text_caption),
            )
            .child(spacer())
            .when(recording, |row| {
                row.child(
                    icon_button("audio", if p.audio { "volume" } else { "volume-muted" })
                        .tone(if p.audio { Tone::Accent } else { Tone::Ghost })
                        .size(15.)
                        .on_click(send("audio")),
                )
                .child(
                    icon_button("microphone", if p.microphone { "mic" } else { "mic-muted" })
                        .tone(if p.microphone {
                            Tone::Accent
                        } else {
                            Tone::Ghost
                        })
                        .size(15.)
                        .on_click(send("microphone")),
                )
                .child(
                    button("framerate")
                        .tone(Tone::Ghost)
                        .text(format!("{} fps", p.framerate.unwrap_or(60)))
                        .on_click(send("framerate")),
                )
                .child(
                    button("resolution")
                        .tone(Tone::Ghost)
                        .text(p.resolution_label())
                        .on_click(send("resolution")),
                )
                // The encoder, and the file it writes: a click steps to the next.
                .child(
                    button("codec")
                        .tone(Tone::Ghost)
                        .text(p.codec.clone().unwrap_or_else(|| "Auto".into()))
                        .on_click(send("codec")),
                )
                .child(
                    button("container")
                        .tone(Tone::Ghost)
                        .text(p.container.as_deref().unwrap_or("mp4").to_uppercase())
                        .on_click(send("container")),
                )
            });

        div()
            .relative()
            .h(px(HEIGHT))
            // design: Picker.qml pads its row by 6 pixels a side
            .px(px(6.))
            .flex()
            .items_center()
            .justify_center()
            // Sweeps while the capture is being saved.
            .child(
                edge_light("saving")
                    .radius(HEIGHT / 2.)
                    .working(saving)
                    .now(now),
            )
            .child(row)
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Picker>(MODULE, "Picker");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// `Session::payload` in `modules/capture/src/lib.rs`.
    fn sample() -> Value {
        json!({
            "session": 3,
            "stage": "select",
            "picked": null,
            "kind": "recording",
            "mode": "region",
            "modes": ["region", "window", "screen"],
            "audio": true,
            "microphone": false,
            "framerate": 30,
            "resolution": "1080p",
            "codec": "H.264",
            "container": "mkv",
            "output": null,
            "frames": "/run/mochi/capture",
            "windows": null,
            "region": null,
        })
    }

    #[test]
    fn the_payload_parses() {
        let parsed: Payload = payload(&sample());
        assert_eq!(parsed.modes, ["region", "window", "screen"]);
        assert!(parsed.audio && !parsed.microphone);
        assert_eq!(parsed.framerate, Some(30));
        assert_eq!(parsed.resolution_label(), "1080p");
        assert_eq!(parsed.hint(), "Drag to record");
    }

    #[test]
    fn the_hint_follows_the_mode() {
        let mut p: Payload = payload(&json!({"kind": "screenshot", "mode": "region"}));
        assert_eq!(p.hint(), "Drag to capture");
        p.region = Some(json!({"x": 0, "y": 0, "width": 10, "height": 10}));
        assert_eq!(p.hint(), "Enter to capture");
        p.mode = "window".into();
        assert_eq!(p.hint(), "Click a window to capture");
        p.mode = "screen".into();
        assert_eq!(p.hint(), "Click a screen to capture");
        p.mode = "all".into();
        assert_eq!(p.hint(), "Click to capture every screen");
        p.stage = "saving".into();
        assert_eq!(p.hint(), "Saving…");
        let native: Payload = payload(&json!({}));
        assert_eq!(native.resolution_label(), "Native");
    }
}
