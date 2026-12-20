//! `Expanded.qml`: the cover, title, artist and player, a progress line that
//! waves while the track plays and seeks on click or drag, the controls, and
//! the player's own volume when it has one.

use gpui::{
    App, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, Styled as _, Window, div,
    prelude::FluentBuilder as _, px,
};
use mochi_ui_kit::button::icon_button;
use mochi_ui_kit::edge_light::edge_light;
use mochi_ui_kit::rolling_text::tabular;
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, Ticker, Value, ViewInit, WindowInfo,
    payload,
};

use crate::MODULE;
use crate::art::art;
use crate::line::{self, line};
use crate::player_volume::{PlayerVolume, caption_width, percent_width};
use crate::players::players;
use crate::position::{Clock, Track, seconds, time};

// design: Expanded.qml is 380 wide, with a 64 pixel cover, the lines beside
// it 2 apart, and controls of 20 and 26
const WIDTH: f32 = 380.;
const COVER: f32 = 64.;
const LINES: f32 = 2.;
const SKIP: f32 = 20.;
const PLAY: f32 = 26.;

pub(crate) struct Expanded {
    track: Track,
    window: WindowInfo,
    clock: Clock,
    ticker: Ticker,
    volume: Entity<PlayerVolume>,
    /// Where the pointer seeks to, in milliseconds. It holds until the
    /// player reports the new position.
    seeking: Option<f64>,
    dragging: bool,
}

/// A click on a control sends `action` to the media module.
pub(crate) fn act(action: &'static str) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) {
    move |_, _, cx| cx.daemon().command(MODULE, action, [] as [&str; 0])
}

impl Expanded {
    fn moved(&mut self, value: f32, cx: &mut Context<Self>) {
        self.dragging = true;
        self.seeking = Some(f64::from(value) * self.track.length());
        cx.notify();
    }

    fn released(&mut self, value: f32, cx: &mut Context<Self>) {
        self.dragging = false;
        let to = f64::from(value) * self.track.length();
        self.seeking = Some(to);
        cx.daemon().command(MODULE, "seek", [seconds(to)]);
        cx.notify();
    }
}

impl MochiView for Expanded {
    fn new(value: &Value, init: ViewInit, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let track: Track = payload(value);
        let mut clock = Clock::new();
        clock.reset(track.playing(), |this: &mut Self| &mut this.clock, cx);
        let volume = cx.new(|_| PlayerVolume::new(&track, true, 0.));
        Self {
            track,
            window: init.window,
            clock,
            ticker: Ticker::new(),
            volume,
            seeking: None,
            dragging: false,
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.track = payload(value);
        if !self.dragging {
            self.seeking = None;
        }
        let playing = self.track.playing();
        self.clock
            .reset(playing, |this: &mut Self| &mut this.clock, cx);
        let track = &self.track;
        self.volume.update(cx, |volume, cx| volume.set(track, cx));
        cx.notify();
    }
}

impl Render for Expanded {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shown = cx.daemon().shows(&self.window);
        let waving = line::ticks(&self.track, shown, cx.theme());
        self.ticker.set_running(waving, cx);
        let now = self.ticker.now(cx);
        let track = &self.track;
        let length = track.length();
        let position = self
            .seeking
            .unwrap_or_else(|| track.position(self.clock.now()));
        // The width of the times beside the progress bar, and of the
        // volume's icon and percent, so both bars line up.
        let volume_shows = self.volume.read(cx).available();
        let side = caption_width(&time(length), window, cx).max(if volume_shows {
            percent_width(window, cx)
        } else {
            0.
        });
        self.volume
            .update(cx, |volume, cx| volume.set_side(side, cx));
        let this = cx.entity();
        let t = cx.theme();
        let caption = |text: String| {
            t.text(text)
                .flex_none()
                .w(px(side))
                .text_size(t.text_caption)
                .text_color(t.muted)
                .font_features(tabular())
        };

        let heading = div()
            .flex()
            .items_center()
            .gap(t.space_medium)
            .child(art(track.art(), COVER))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(LINES))
                    .child(players(track, t.text_caption, t.muted, cx))
                    .child(
                        t.text(track.title().to_owned())
                            .truncate()
                            .text_size(t.text_title)
                            .font_weight(t.weight_title),
                    )
                    .when(!track.artist().is_empty(), |el| {
                        el.child(
                            t.text(track.artist().to_owned())
                                .truncate()
                                .text_color(t.muted),
                        )
                    }),
            );

        let progress = (length > 0.).then(|| {
            let (moved, released) = (this.clone(), this.clone());
            div()
                .flex()
                .items_center()
                .gap(t.space_small)
                .child(caption(time(position)).flex().justify_end())
                .child(
                    div().flex_1().min_w_0().child(
                        line("media-expanded-seek", track, position / length, now, cx)
                            .enabled(track.can_seek)
                            .on_moved(move |value, _, cx| {
                                moved.update(cx, |this, cx| this.moved(value, cx));
                            })
                            .on_released(move |value, _, cx| {
                                released.update(cx, |this, cx| this.released(value, cx));
                            }),
                    ),
                )
                .child(caption(time(length)))
        });

        let playing = track.playing();
        let controls = div()
            .flex()
            .items_center()
            .justify_center()
            .gap(t.space_large)
            .child(
                icon_button("media-expanded-previous", "previous")
                    .size(SKIP)
                    .disabled(!track.can_previous)
                    .on_click(act("previous")),
            )
            .child(
                icon_button("media-expanded-play", if playing { "pause" } else { "play" })
                    .size(PLAY)
                    .disabled(!track.can_play_pause)
                    .on_click(act("play-pause")),
            )
            .child(
                icon_button("media-expanded-next", "next")
                    .size(SKIP)
                    .disabled(!track.can_next)
                    .on_click(act("next")),
            );

        div()
            .relative()
            .w(px(WIDTH))
            .p(t.padding)
            .flex()
            .flex_col()
            .gap(t.space_medium)
            .child(edge_light("media-expanded-light").radius(f32::from(t.radius_surface)))
            .child(heading)
            .children(progress)
            .child(controls)
            .when(volume_shows, |el| {
                el.child(div().flex().child(self.volume.clone()))
            })
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Expanded>(MODULE, "Expanded");
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tour step's payload in `modules/media/src/tour.rs`.
    #[test]
    fn the_tour_payload_parses() {
        let track: Track = payload(&crate::position::tests::tour());
        assert_eq!(time(track.position(0.)), "1:01");
        assert_eq!(time(track.length()), "5:30");
        assert!(track.can_previous && track.can_play_pause && track.can_next);
        assert_eq!(seconds(0.5 * track.length()), "165.00");
    }
}
