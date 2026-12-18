//! `Bubble.qml`: the music while the island shows something else: the cover
//! in a circle, with the track's progress as a ring around it. Paused, the
//! cover dims.

use std::f32::consts::PI;

use gpui::{
    Context, IntoElement, ObjectFit, ParentElement as _, Render, SharedString, Styled as _,
    StyledImage as _, Window, canvas, div, img, prelude::FluentBuilder as _, px,
};
use mochi_ui_kit::shapes::{Outline, Stroke};
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{
    ActiveTheme as _, MochiView, Registry, TransitionExt as _, Value, ViewInit, ease, payload,
};

use crate::MODULE;
use crate::art::source;
use crate::position::{Clock, Track};

// design: Bubble.qml is 26 pixels square: a 20 pixel cover with a 12 pixel
// note, in a ring 12 pixels from the middle, 2 wide
const SIZE: f32 = 26.;
const COVER: f32 = 20.;
const NOTE: f32 = 12.;
const RING: f32 = 12.;
const STROKE: f32 = 2.;

pub(crate) struct Bubble {
    track: Track,
    clock: Clock,
}

/// What the pointer resting on it shows beside it (`tooltip` in QML).
fn tooltip(track: &Track) -> String {
    let mut parts: Vec<&str> = [track.title(), track.artist()]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect();
    if track.paused() {
        parts.push("paused");
    }
    parts.join(" \u{b7} ")
}

/// A circle of radius `r` around `(c, c)`, from the top clockwise over
/// `sweep` of a turn, from 0 to 1.
pub(crate) fn arc(c: f32, r: f32, sweep: f32) -> Outline {
    let at = |turn: f32| {
        let angle = turn * 2. * PI;
        (c + r * angle.sin(), c - r * angle.cos())
    };
    let mut outline = Outline::new();
    let sweep = sweep.clamp(0., 1.);
    if sweep <= 0. {
        return outline;
    }
    let (x0, y0) = at(0.);
    outline.move_to(x0, y0);
    if sweep >= 1. {
        let (x1, y1) = at(0.5);
        outline
            .arc_to(r, true, true, x1, y1)
            .arc_to(r, true, true, x0, y0);
    } else {
        let (x1, y1) = at(sweep);
        outline.arc_to(r, sweep > 0.5, true, x1, y1);
    }
    outline
}

impl MochiView for Bubble {
    fn new(value: &Value, _init: ViewInit, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let track: Track = payload(value);
        let mut clock = Clock::new();
        clock.reset(track.playing(), |this: &mut Self| &mut this.clock, cx);
        Self { track, clock }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.track = payload(value);
        let playing = self.track.playing();
        self.clock
            .reset(playing, |this: &mut Self| &mut this.clock, cx);
        cx.notify();
    }

    fn tooltip(&self) -> Option<SharedString> {
        Some(tooltip(&self.track).into())
    }
}

impl Render for Bubble {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let playing = self.track.playing();
        let progress = self.track.progress(self.clock.now()) as f32;
        let (track_color, ring_color) = (t.raised, if playing { t.accent } else { t.muted });
        let ring = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let c = SIZE / 2.;
                if let Some(path) = arc(c, RING, 1.).stroke(bounds.origin, Stroke::flat(STROKE)) {
                    window.paint_path(path, track_color);
                }
                if let Some(path) =
                    arc(c, RING, progress).stroke(bounds.origin, Stroke::round(STROKE))
                {
                    window.paint_path(path, ring_color);
                }
            },
        )
        .absolute()
        .size_full();
        let muted = t.muted;
        let note = move || {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(symbol("note").size(NOTE).color(muted))
        };
        let cover = div()
            .flex_none()
            .size(px(COVER))
            .rounded_full()
            .overflow_hidden()
            .bg(t.raised)
            .map(|el| match source(self.track.art()) {
                Some(cover) => el.child(
                    img(cover)
                        .size_full()
                        .rounded_full()
                        .object_fit(ObjectFit::Cover)
                        .with_loading(move || note().into_any_element())
                        .with_fallback(move || note().into_any_element()),
                ),
                None => el.child(note()),
            })
            .transition(
                "media-bubble-cover",
                if playing { 1. } else { 0.5 },
                t.fast,
                ease::linear,
                |el, opacity: f32| el.opacity(opacity),
            );
        div()
            .relative()
            .size(px(SIZE))
            .flex()
            .items_center()
            .justify_center()
            .child(cover)
            .child(ring)
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Bubble>(MODULE, "Bubble");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_tooltip_names_the_track() {
        let track: Track = payload(&crate::position::tests::tour());
        assert_eq!(tooltip(&track), "Teardrop \u{b7} Massive Attack");
        let track: Track = payload(&json!({"title": "Song", "artist": "", "status": "paused"}));
        assert_eq!(tooltip(&track), "Song \u{b7} paused");
    }

    #[test]
    fn the_ring_starts_at_the_top() {
        assert!(arc(13., 12., 0.).is_empty());
        let half = arc(13., 12., 0.5);
        assert_eq!(half.segments.len(), 2);
        assert_eq!(arc(13., 12., 1.).segments.len(), 3);
    }
}
