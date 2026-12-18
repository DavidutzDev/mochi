//! `Progress.qml`: the bubble while an action on dropped files runs, so the
//! panel can close meanwhile. What the files are as an icon, and a ring
//! that fills as it goes. Before it can tell how far, a short arc turns. A
//! click opens the panel again, where Stop ends it: the island sends the
//! bubble's click to the module.

use gpui::{
    Context, IntoElement, ParentElement as _, Render, Styled as _, Window, canvas, div, px,
};
use mochi_ui_kit::shapes::{Outline, Stroke};
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{
    ActiveTheme as _, MochiView, Registry, Ticker, TransitionExt as _, Value, ViewInit, ease,
    payload,
};
use serde::Deserialize;

use crate::MODULE;

/// `working` in `modules/drop/src/lib.rs`.
#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    icon: Option<String>,
    doing: Option<String>,
    files: Option<String>,
    progress: f64,
}

impl Payload {
    /// What the pointer resting on it shows beside it.
    fn tooltip(&self) -> String {
        let mut parts = vec![format!(
            "{}: {}",
            self.doing.as_deref().unwrap_or("Working"),
            self.files.as_deref().unwrap_or("")
        )];
        if self.progress > 0. {
            parts.push(format!("{}%", (self.progress * 100.).round()));
        }
        parts.join(" · ") + "\nClick to see it, or stop it"
    }
}

// design: Progress.qml is 26 pixels square, its ring of radius 12 drawn 2
// wide, its icon 13, and the arc that turns before it knows 70 degrees
const SIZE: f32 = 26.;
const RADIUS: f32 = 12.;
const LINE: f32 = 2.;
const ICON: f32 = 13.;
const TURNING: f32 = 70.;

/// An arc of the circle of radius `r` around `(cx, cy)`, from `start`
/// degrees (0 at three o'clock, growing clockwise as `PathAngleArc`) over
/// `sweep` degrees, in two halves so a full turn closes.
fn arc(cx: f32, cy: f32, r: f32, start: f32, sweep: f32) -> Outline {
    let at = |degrees: f32| {
        let radians = degrees.to_radians();
        (cx + r * radians.cos(), cy + r * radians.sin())
    };
    let mut outline = Outline::new();
    if sweep <= 0. {
        return outline;
    }
    let (x, y) = at(start);
    outline.move_to(x, y);
    for step in 1..=2 {
        let (x, y) = at(start + sweep / 2. * step as f32);
        outline.arc_to(r, false, true, x, y);
    }
    outline
}

/// How far round the turning arc is at `now`, in degrees, for a turn of
/// `period` milliseconds; still when the period is 0 (reduced motion).
fn turned(now: f64, period: f64) -> f32 {
    if period <= 0. {
        return 0.;
    }
    (now.rem_euclid(period) / period * 360.) as f32
}

pub(crate) struct Progress {
    payload: Payload,
    ticker: Ticker,
}

impl Progress {
    #[allow(dead_code)] // until the kit's views can give their tooltip
    pub(crate) fn tooltip(&self) -> String {
        self.payload.tooltip()
    }
}

impl MochiView for Progress {
    fn new(value: &Value, _init: ViewInit, _window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {
            payload: payload(value),
            ticker: Ticker::new(),
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.payload = payload(value);
        cx.notify();
    }
}

impl Render for Progress {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let progress = self.payload.progress as f32;
        let period = f64::from(cx.theme().duration(1200.).as_millis() as u32);
        let knows = progress > 0.;
        self.ticker.set_running(!knows && period > 0., cx);
        let rotation = if knows {
            0.
        } else {
            turned(self.ticker.now(cx), period)
        };
        let t = cx.theme();
        let (track, fill) = (t.raised, t.accent);
        let sweep = if knows { 360. * progress } else { TURNING };
        let icon = self.payload.icon.clone().unwrap_or_else(|| "draft".into());
        div()
            .relative()
            .flex_none()
            .w(px(SIZE))
            .h(px(SIZE))
            .flex()
            .items_center()
            .justify_center()
            .child(symbol(icon).size(ICON).color(t.foreground))
            .child(div().absolute().inset_0().transition(
                "sweep",
                sweep,
                t.fast,
                ease::linear,
                move |el, sweep| {
                    el.child(
                        canvas(
                            |_, _, _| (),
                            move |bounds, (), window, _| {
                                let center = SIZE / 2.;
                                let full = arc(center, center, RADIUS, 0., 360.);
                                if let Some(path) = full.stroke(bounds.origin, Stroke::flat(LINE)) {
                                    window.paint_path(path, track);
                                }
                                let start = -90. + rotation;
                                let done = arc(center, center, RADIUS, start, sweep);
                                if let Some(path) = done.stroke(bounds.origin, Stroke::round(LINE))
                                {
                                    window.paint_path(path, fill);
                                }
                            },
                        )
                        .size_full(),
                    )
                },
            ))
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Progress>(MODULE, "Progress");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// What `run` in `modules/drop/src/lib.rs` shows, then updates.
    #[test]
    fn the_payload_parses() {
        let parsed: Payload = payload(&json!({
            "icon": "folder_zip", "doing": "Compress", "files": "3 PDFs", "progress": 0.0
        }));
        assert_eq!(parsed.icon.as_deref(), Some("folder_zip"));
        assert_eq!(
            parsed.tooltip(),
            "Compress: 3 PDFs\nClick to see it, or stop it"
        );
        let later: Payload = payload(&json!({
            "icon": "movie", "doing": "Converting to MP4", "files": "clip.mkv", "progress": 0.426
        }));
        assert_eq!(
            later.tooltip(),
            "Converting to MP4: clip.mkv · 43%\nClick to see it, or stop it"
        );
        assert_eq!(
            payload::<Payload>(&json!({})).tooltip(),
            "Working: \nClick to see it, or stop it"
        );
    }

    #[test]
    fn the_arc_turns_once_a_period() {
        assert_eq!(turned(600., 1200.), 180.);
        assert_eq!(turned(1500., 1200.), 90.);
        assert_eq!(turned(600., 0.), 0.);
    }
}
