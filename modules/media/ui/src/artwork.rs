//! `Artwork.qml`: the now playing widget's artwork look, a tall card: the
//! cover as wide as the widget, the title and the artist under it, the
//! progress, waving while the track plays unless the settings say not to,
//! and the controls, play and pause in the accent color. It reads the media
//! module's state, so it shows whatever the island would, and steps aside
//! while nothing plays.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    Context, IntoElement, ParentElement as _, Pixels, Render, Size, Styled as _, Window, div,
    prelude::FluentBuilder as _,
};
use mochi_ui_kit::button::{Tone, button, icon_button};
use mochi_ui_kit::rolling_text::tabular;
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, Ticker, Value, ViewInit, WindowInfo,
    payload,
};

use crate::MODULE;
use crate::art::{art, measure};
use crate::expanded::act;
use crate::line::{self, line};
use crate::position::{Clock, Track, seconds, time};

// design: Artwork.qml's skip buttons are 18, the play icon 22
const SKIP: f32 = 18.;
const PLAY: f32 = 22.;

pub(crate) struct Artwork {
    present: bool,
    track: Track,
    window: WindowInfo,
    clock: Clock,
    ticker: Ticker,
    /// The widget's size, and the height of the lines under the cover.
    size: Rc<Cell<Size<Pixels>>>,
    below: Rc<Cell<Size<Pixels>>>,
}

/// The line under the title: the artist and the player.
fn byline(track: &Track) -> String {
    [track.artist(), track.player()]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" \u{b7} ")
}

/// The cover's side: square, in what the lines under it leave.
fn cover_size(width: f32, height: f32, below: f32, gap: f32) -> f32 {
    width.min(height - below - gap).max(0.)
}

impl Artwork {
    fn read(&mut self, value: &Value, cx: &mut Context<Self>) {
        self.present = !value.is_null();
        self.track = payload(value);
        let playing = self.track.playing();
        self.clock
            .reset(playing, |this: &mut Self| &mut this.clock, cx);
    }
}

impl MochiView for Artwork {
    fn new(value: &Value, init: ViewInit, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut artwork = Self {
            present: false,
            track: Track::default(),
            window: init.window,
            clock: Clock::new(),
            ticker: Ticker::new(),
            size: Rc::default(),
            below: Rc::default(),
        };
        artwork.read(value, cx);
        artwork
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.read(value, cx);
        cx.notify();
    }

    fn hidden(&self) -> bool {
        !self.present
    }
}

impl Render for Artwork {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shown = self.present && cx.daemon().shows(&self.window);
        let waving = line::ticks(&self.track, shown, cx.theme());
        self.ticker.set_running(waving, cx);
        let now = self.ticker.now(cx);
        let view = cx.entity_id();
        let root = div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .child(measure(self.size.clone(), view));
        if !self.present {
            return root;
        }
        let t = cx.theme();
        let track = &self.track;
        let size = self.size.get();
        let cover = cover_size(
            size.width.into(),
            size.height.into(),
            self.below.get().height.into(),
            t.space_medium.into(),
        );
        let length = track.length();
        let position = track.position(self.clock.now());
        let caption = |text: String| {
            t.text(text)
                .text_size(t.text_caption)
                .text_color(t.muted)
                .font_features(tabular())
        };
        let byline = byline(track);
        let playing = track.playing();

        let below = div()
            .relative()
            .w_full()
            .mt(t.space_medium)
            .flex()
            .flex_col()
            .gap(t.space_tiny)
            .child(measure(self.below.clone(), view))
            .child(
                t.text(track.title().to_owned())
                    .truncate()
                    .text_size(t.text_title)
                    .font_weight(t.weight_title),
            )
            .when(!byline.is_empty(), |el| {
                el.child(t.text(byline).truncate().text_color(t.muted))
            })
            .child(div().h(t.space_tiny))
            // Seeks on a click or a drag, where the player can.
            .when(length > 0., |el| {
                el.child(
                    line("media-artwork-seek", track, track.progress(self.clock.now()), now, cx)
                        .enabled(track.can_seek)
                        .on_released(move |value, _, cx| {
                            let to = f64::from(value) * length;
                            cx.daemon().command(MODULE, "seek", [seconds(to)]);
                        }),
                )
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .child(caption(time(position)))
                        .child(caption(time(length))),
                )
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(t.space_medium)
                    .child(
                        icon_button("media-artwork-previous", "previous")
                            .size(SKIP)
                            .disabled(!track.can_previous)
                            .on_click(act("previous")),
                    )
                    .child(
                        button("media-artwork-play")
                            .icon(if playing { "pause" } else { "play" })
                            .icon_size(PLAY)
                            .tone(Tone::Accent)
                            .disabled(!track.can_play_pause)
                            .on_click(act("play-pause"))
                            .h(t.row_height)
                            .w(t.row_height)
                            .rounded(t.row_height / 2.),
                    )
                    .child(
                        icon_button("media-artwork-next", "next")
                            .size(SKIP)
                            .disabled(!track.can_next)
                            .on_click(act("next")),
                    ),
            );

        root.child(art(track.art(), cover).radius(t.radius_field.into()))
            .child(below)
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Artwork>(MODULE, "Artwork");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_byline_names_artist_and_player() {
        let track: Track = payload(&crate::position::tests::tour());
        assert_eq!(byline(&track), "Massive Attack \u{b7} Spotify");
    }

    #[test]
    fn the_cover_takes_what_the_lines_leave() {
        assert_eq!(cover_size(200., 400., 150., 10.), 200.);
        assert_eq!(cover_size(300., 300., 150., 10.), 140.);
        assert_eq!(cover_size(300., 100., 150., 10.), 0.);
    }
}
