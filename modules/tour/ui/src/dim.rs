//! `Dim.qml`: under the island on every monitor while the tour runs. The
//! screen dims, and this layer takes every click and key, so nothing behind
//! it reacts. Across the screen from the island: what the step shows and how
//! far the tour is. Space and → go on, ← goes back, Escape asks whether to
//! stop, and Enter stops.


use std::time::{Duration, Instant};

use gpui::{
    Animation, AnimationExt as _, AnyElement, App, Context, FocusHandle, InteractiveElement as _,
    IntoElement, KeyDownEvent, ParentElement as _, Render, Styled as _, Window, div, px, relative,
};
use mochi_ui_kit::button::{Tone, button};
use mochi_ui_kit::small::look::{LINE_HEIGHT, Turn};
use mochi_ui_kit::theme::Anchor;
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, Ticker, TransitionExt as _, Value,
    ViewInit, WindowInfo, ease, payload,
};
use serde::Deserialize;

use mochi_ui_kit::measure::{Measure, measured};
use crate::MODULE;
use crate::scene::Step;

#[derive(Debug, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    step: Option<Step>,
    /// The chapter's title, like "Panels".
    chapter: String,
    index: u32,
    count: u32,
    confirming: bool,
    /// How long the step shows before the tour moves on.
    seconds: f64,
}

impl Default for Payload {
    fn default() -> Self {
        Self {
            step: None,
            chapter: String::new(),
            index: 0,
            count: 1,
            confirming: false,
            seconds: 6.,
        }
    }
}

impl Payload {
    fn count(&self) -> u32 {
        self.count.max(1)
    }
}

/// What a key does: the tour action it runs, if any.
fn key_action(key: &str, confirming: bool) -> Option<&'static str> {
    if confirming {
        return match key {
            "enter" => Some("end"),
            "escape" => Some("continue"),
            _ => None,
        };
    }
    match key {
        "escape" => Some("stop"),
        "space" | "right" | "enter" => Some("next"),
        "left" | "backspace" => Some("back"),
        _ => None,
    }
}

/// How much of the bar is filled: the steps done, and the share of the
/// current one its time has used.
fn progress(index: u32, count: u32, fraction: f32) -> f32 {
    let count = count.max(1) as f32;
    ((index as f32 + fraction.clamp(0., 1.)) / count).clamp(0., 1.)
}

pub(crate) struct Dim {
    payload: Payload,
    window: WindowInfo,
    focus: FocusHandle,
    /// Each step's text slides in from the side it comes from: a counter for
    /// the animation's id, and where it starts.
    entered: Option<(u64, f32)>,
    /// When the step's time started, and where it stopped while the
    /// question whether to stop shows.
    started: Instant,
    frozen: Option<f32>,
    /// Redraws the bar while the step's time runs.
    ticker: Ticker,
    /// The text's height, which the panel eases to.
    text: Measure,
}

impl Dim {
    fn fraction(&self) -> f32 {
        if let Some(frozen) = self.frozen {
            return frozen;
        }
        let seconds = self.payload.seconds.max(0.001);
        (self.started.elapsed().as_secs_f64() / seconds).min(1.) as f32
    }

    fn run(action: &str, cx: &App) {
        cx.daemon().command(MODULE, action, Vec::<String>::new());
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        if let Some(action) = key_action(&event.keystroke.key, self.payload.confirming) {
            Self::run(action, cx);
        }
    }
}

impl MochiView for Dim {
    fn new(value: &Value, init: ViewInit, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            payload: payload(value),
            window: init.window,
            focus: cx.focus_handle(),
            entered: None,
            started: Instant::now(),
            frozen: None,
            ticker: Ticker::new(),
            text: Measure::default(),
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        let next: Payload = payload(value);
        if next == self.payload {
            return;
        }
        if next.index != self.payload.index {
            let huge = f32::from(cx.theme().space_huge);
            let from = if next.index > self.payload.index {
                huge
            } else {
                -huge
            };
            let count = self.entered.map_or(0, |(count, _)| count + 1);
            self.entered = Some((count, from));
            self.started = Instant::now();
            self.frozen = None;
        }
        if next.confirming != self.payload.confirming {
            if next.confirming {
                self.frozen = Some(self.fraction());
            } else {
                self.started = Instant::now();
                self.frozen = None;
            }
        }
        self.payload = next;
        cx.notify();
    }
}

/// `el` animated once by `animator` over `duration`, or drawn at its end at
/// once when there's no time to take.
fn once<E: IntoElement + 'static>(
    el: E,
    id: impl Into<gpui::ElementId>,
    duration: Duration,
    easing: impl Fn(f32) -> f32 + 'static,
    animator: impl Fn(E, f32) -> E + 'static,
) -> AnyElement {
    if duration.is_zero() {
        return animator(el, 1.).into_any_element();
    }
    el.with_animation(id, Animation::new(duration).with_easing(easing), animator)
        .into_any_element()
}

impl Render for Dim {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Every monitor's layer asks for the keyboard; the compositor gives
        // it to one.
        if !self.focus.is_focused(window) {
            cx.defer_in(window, |this, window, cx| window.focus(&this.focus, cx));
        }
        let confirming = self.payload.confirming;
        let fraction = self.fraction();
        let shows = cx.daemon().shows(&self.window);
        self.ticker
            .set_running(shows && !confirming && fraction < 1., cx);
        let _ = self.ticker.now(cx);

        let t = cx.theme();
        let at_bottom = t.anchor == Anchor::Bottom;
        let index = self.payload.index;
        let count = self.payload.count();
        let step = self.payload.step.clone().unwrap_or_default();
        let screen = window.viewport_size();
        let huge = f32::from(t.space_huge);
        let padding = f32::from(t.padding);
        // design: Dim.qml's panel is at most 640 pixels wide
        let width = (f32::from(screen.width) - huge * 2.).min(640.);

        let header = div()
            .flex()
            .gap(t.space_small)
            .child(
                t.text(self.payload.chapter.to_uppercase())
                    .text_size(t.text_caption)
                    .text_color(t.accent)
                    .font_weight(t.weight_title),
            )
            .child(
                t.text(format!("{} / {}", index + 1, count))
                    .text_size(t.text_caption)
                    .text_color(t.muted),
            );
        let title = t
            .text(if confirming {
                "Stop the tour?".to_owned()
            } else {
                step.title.clone()
            })
            .whitespace_normal()
            .text_size(t.text_title)
            .font_weight(t.weight_title);
        let caption = t
            .text(if confirming {
                "It starts again here next time, from Settings \u{203a} Tour or \"tour\" in the launcher."
                    .to_owned()
            } else {
                step.caption.clone()
            })
            .whitespace_normal()
            .text_color(t.muted)
            .line_height(relative(LINE_HEIGHT * 1.15));
        // design: Dim.qml's bar is 4 pixels tall
        let bar_height = 4.;
        let bar = div()
            .relative()
            .w_full()
            .h(px(bar_height))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(bar_height / 2.))
                    .bg(t.raised),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .h(px(bar_height))
                    .w(relative(progress(index, count, fraction)))
                    .rounded(px(bar_height / 2.))
                    .bg(t.accent),
            );
        let hint = if confirming {
            "Enter stops \u{b7} Esc carries on"
        } else {
            "Space next \u{b7} \u{2190} back \u{b7} Esc stop"
        };
        let buttons = if confirming {
            div()
                .flex()
                .gap(t.space_small)
                .child(
                    button("carry-on")
                        .text("Carry on")
                        .tone(Tone::Ghost)
                        .on_click(|_, _, cx| Self::run("continue", cx)),
                )
                .child(
                    button("stop")
                        .text("Stop")
                        .tone(Tone::Danger)
                        .on_click(|_, _, cx| Self::run("end", cx)),
                )
        } else {
            div()
                .flex()
                .gap(t.space_small)
                .child(
                    button("back")
                        .icon("chevron")
                        .turn(Turn::Half)
                        .disabled(index == 0)
                        .on_click(|_, _, cx| Self::run("back", cx)),
                )
                .child(
                    button("next")
                        .text(if index + 1 >= count { "Done" } else { "Next" })
                        .tone(Tone::Accent)
                        .on_click(|_, _, cx| Self::run("next", cx)),
                )
        };
        let footer = div()
            .w_full()
            .h(t.control_height)
            .flex()
            .items_center()
            .justify_between()
            .child(t.text(hint).text_size(t.text_caption).text_color(t.muted))
            .child(buttons);

        let column = div()
            .relative()
            .flex_none()
            .w(px(width - padding * 2.))
            .flex()
            .flex_col()
            .gap(t.space_small)
            .when(!confirming, |c| c.child(header))
            .child(title)
            .child(caption)
            .when(!confirming, |c| c.child(bar))
            .child(footer);
        // Each step's text slides in from the side it comes from.
        let column = match self.entered {
            Some((count, from)) => {
                let fade = once(column, ("fade", count), t.fade_in, ease::linear, |el, v| {
                    el.opacity(v)
                });
                once(
                    div().relative().child(fade),
                    ("slide", count),
                    t.move_,
                    t.overshoot(),
                    move |el, v| el.left(px(from * (1. - v))),
                )
            }
            None => column.into_any_element(),
        };
        let column = measured(column, &self.text).notify(cx.entity_id());

        let mut panel = div()
            .w(px(width))
            .p(t.padding)
            .overflow_hidden()
            .rounded(t.radius_surface)
            .relative()
            .bg(t.background)
            .child(column)
            // Over the content, as a QML border is: it moves nothing.
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(t.radius_surface)
                    .border_1()
                    .border_color(t.border),
            );
        let panel = match self.text.height() {
            Some(height) => panel
                .transition(
                    "height",
                    height + padding * 2.,
                    t.move_,
                    ease::out_cubic,
                    |el, h| el.h(px(h)),
                )
                .into_any_element(),
            None => {
                panel = panel.flex_none();
                panel.into_any_element()
            }
        };
        // It rises in when the tour starts.
        let panel = once(
            div().child(panel),
            "appear",
            t.move_,
            ease::linear,
            |el, v| el.opacity(v),
        );
        let rise = huge * 2.;
        let left = (f32::from(screen.width) - width) / 2.;
        let place = div().absolute().left(px(left)).w(px(width)).child(panel);
        let place = once(
            place,
            "rise",
            t.move_.mul_f32(1.5),
            t.overshoot(),
            move |el, v| {
                let offset = px(rise - rise * (1. - v));
                if at_bottom {
                    el.top(offset)
                } else {
                    el.bottom(offset)
                }
            },
        );

        // design: a dim layer is black at an opacity
        let black = gpui::black();
        let shade = once(
            div().absolute().inset_0(),
            "shade",
            t.move_ * 2,
            ease::out_cubic,
            move |el, v| el.bg(black.opacity(0.55 * v)),
        );

        div()
            .id("dim")
            .size_full()
            .relative()
            .occlude()
            .track_focus(&self.focus)
            .key_context("TourDim")
            .on_key_down(cx.listener(Self::key_down))
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .child(shade)
            .child(place)
    }
}

use gpui::prelude::FluentBuilder as _;

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Dim>(MODULE, "Dim");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// A run's payload, as `Run::payload` in `modules/tour/src/lib.rs`
    /// sends it.
    #[test]
    fn the_payload_parses() {
        let parsed: Payload = payload(&json!({
            "step": {
                "id": "osd/volume",
                "module": "osd",
                "view": "Volume",
                "title": "Volume",
                "icon": "volume_up",
                "caption": "Volume and brightness show here when they change.",
                "chapter": "notices",
                "place": "island",
                "payload": {"percent": 45, "muted": false},
                "size": null,
                "properties": null
            },
            "chapter": "Notices",
            "index": 4,
            "count": 38,
            "news": false,
            "confirming": false,
            "seconds": 6.0
        }));
        assert_eq!(parsed.chapter, "Notices");
        assert_eq!(parsed.index, 4);
        assert_eq!(parsed.count(), 38);
        assert!(!parsed.confirming);
        assert_eq!(parsed.seconds, 6.);
        assert_eq!(
            parsed.step.map(|step| step.title),
            Some("Volume".to_owned())
        );
    }

    #[test]
    fn an_empty_payload_counts_one_step_of_six_seconds() {
        let parsed: Payload = payload(&json!({}));
        assert_eq!(parsed.count(), 1);
        assert_eq!(parsed.seconds, 6.);
        let parsed: Payload = payload(&json!({"count": 0}));
        assert_eq!(parsed.count(), 1);
    }

    #[test]
    fn keys_run_the_tour_as_in_qml() {
        assert_eq!(key_action("space", false), Some("next"));
        assert_eq!(key_action("right", false), Some("next"));
        assert_eq!(key_action("enter", false), Some("next"));
        assert_eq!(key_action("left", false), Some("back"));
        assert_eq!(key_action("backspace", false), Some("back"));
        assert_eq!(key_action("escape", false), Some("stop"));
        assert_eq!(key_action("a", false), None);
        assert_eq!(key_action("enter", true), Some("end"));
        assert_eq!(key_action("escape", true), Some("continue"));
        assert_eq!(key_action("space", true), None);
    }

    #[test]
    fn the_bar_fills_by_step_and_time() {
        assert_eq!(progress(0, 4, 0.), 0.);
        assert_eq!(progress(1, 4, 0.5), 0.375);
        assert_eq!(progress(3, 4, 1.), 1.);
        assert_eq!(progress(0, 0, 2.), 1.);
    }
}
