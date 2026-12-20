//! `Card.qml`: now playing, as a control center card and a desktop widget:
//! the cover as tall as the card, the track at the top, and progress,
//! controls and the player's own volume at the bottom. It fills the size it
//! is given. It reads the media module's state, so it shows whatever the
//! island would; with nothing playing it is hidden.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AppContext as _, Context, Entity, IntoElement, ParentElement as _, Pixels, Render, Size, Styled as _, Window,
    div, prelude::FluentBuilder as _, px,
};
use mochi_ui_kit::button::icon_button;
use mochi_ui_kit::rolling_text::tabular;
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, Ticker, Value, ViewInit, WindowInfo,
    payload,
};

use crate::MODULE;
use crate::art::{art, measure};
use crate::expanded::act;
use crate::line::{self, line};
use crate::player_volume::{PlayerVolume, caption_width};
use crate::players::players;
use crate::position::{Clock, Track, seconds, time};

// design: Card.qml's controls are 18 and 22, and the volume shows from 64
// pixels on
const SKIP: f32 = 18.;
const PLAY: f32 = 22.;
const VOLUME_MIN: f32 = 64.;

pub(crate) struct Card {
    /// Whether there is a track: the payload isn't `null`.
    present: bool,
    track: Track,
    window: WindowInfo,
    clock: Clock,
    ticker: Ticker,
    volume: Entity<PlayerVolume>,
    size: Rc<Cell<Size<Pixels>>>,
}

/// The cover's side in a card `width` by `height`: as tall as the card,
/// but no more than 40% of its width.
fn cover_size(width: f32, height: f32) -> f32 {
    height.min(width * 0.4).max(0.)
}

/// The line under the title: the artist and, with one player, its name.
fn byline(track: &Track) -> String {
    let player = if track.several() { "" } else { track.player() };
    [track.artist(), player]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" \u{b7} ")
}

impl Card {
    fn read(&mut self, value: &Value, cx: &mut Context<Self>) {
        self.present = !value.is_null();
        self.track = payload(value);
        let playing = self.track.playing();
        self.clock
            .reset(playing, |this: &mut Self| &mut this.clock, cx);
    }
}

impl MochiView for Card {
    fn new(value: &Value, init: ViewInit, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let track: Track = payload(value);
        let volume = cx.new(|_| PlayerVolume::new(&track, false, VOLUME_MIN));
        let mut card = Self {
            present: false,
            track,
            window: init.window,
            clock: Clock::new(),
            ticker: Ticker::new(),
            volume,
            size: Rc::default(),
        };
        card.read(value, cx);
        card
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.read(value, cx);
        let track = &self.track;
        self.volume.update(cx, |volume, cx| volume.set(track, cx));
        cx.notify();
    }

    fn hidden(&self) -> bool {
        !self.present
    }
}

impl Render for Card {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shown = self.present && cx.daemon().shows(&self.window);
        let waving = line::ticks(&self.track, shown, cx.theme());
        self.ticker.set_running(waving, cx);
        let now = self.ticker.now(cx);
        let root = div()
            .relative()
            .size_full()
            .flex()
            .items_center()
            .child(measure(self.size.clone(), cx.entity_id()));
        if !self.present {
            return root;
        }
        let size = self.size.get();
        let cover = cover_size(size.width.into(), size.height.into());
        let track = &self.track;
        let length = track.length();
        let position = track.position(self.clock.now());
        let side = caption_width(&time(length), window, cx);
        let volume_shows = self.volume.read(cx).available();
        let t = cx.theme();
        let caption = |text: String| {
            t.text(text)
                .flex_none()
                .text_size(t.text_caption)
                .text_color(t.muted)
                .font_features(tabular())
        };

        let top = div()
            .flex()
            .flex_col()
            .child(
                t.text(track.title().to_owned())
                    .truncate()
                    .text_size(t.text_title)
                    .font_weight(t.weight_title),
            )
            .map(|el| {
                let byline = byline(track);
                if byline.is_empty() {
                    el
                } else {
                    el.child(t.text(byline).truncate().text_color(t.muted))
                }
            });

        let progress = (length > 0.).then(|| {
            div()
                .flex()
                .items_center()
                .gap(t.space_small)
                .child(caption(time(position)).w(px(side)).flex().justify_end())
                .child(
                    div().flex_1().min_w_0().child(
                        line("media-card-seek", track, track.progress(self.clock.now()), now, cx)
                            .interactive(track.line.card_seeks.unwrap_or(false))
                            .enabled(track.can_seek)
                            .on_released(move |value, _, cx| {
                                let to = f64::from(value) * length;
                                cx.daemon().command(MODULE, "seek", [seconds(to)]);
                            }),
                    ),
                )
                .child(caption(time(length)))
        });

        let playing = track.playing();
        let controls = div()
            .flex_none()
            .flex()
            .items_center()
            .gap(t.space_small)
            .child(
                icon_button("media-card-previous", "previous")
                    .size(SKIP)
                    .disabled(!track.can_previous)
                    .on_click(act("previous")),
            )
            .child(
                icon_button("media-card-play", if playing { "pause" } else { "play" })
                    .size(PLAY)
                    .disabled(!track.can_play_pause)
                    .on_click(act("play-pause")),
            )
            .child(
                icon_button("media-card-next", "next")
                    .size(SKIP)
                    .disabled(!track.can_next)
                    .on_click(act("next")),
            );
        let several = track.several();
        let bottom_row = div()
            .flex()
            .items_center()
            .child(controls)
            // The player's own volume, in the room the controls and the
            // arrows leave; none when that's too narrow for a slider.
            .map(|el| {
                if volume_shows {
                    el.child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .ml(t.space_medium)
                            .child(self.volume.clone()),
                    )
                } else {
                    el.child(div().flex_1())
                }
            })
            .when(several, |el| {
                el.child(
                    div()
                        .min_w_0()
                        .ml(t.space_medium)
                        .child(players(track, t.text_caption, t.muted, cx)),
                )
            });

        let details = div()
            .flex_1()
            .min_w_0()
            .h(px(cover))
            .ml(t.space_large)
            .flex()
            .flex_col()
            .justify_between()
            .child(top)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(t.space_tiny)
                    .children(progress)
                    .child(bottom_row),
            );

        root.child(art(track.art(), cover)).child(details)
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Card>(MODULE, "Card");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_byline_names_the_player_unless_arrows_do() {
        let track: Track = payload(&crate::position::tests::tour());
        assert_eq!(byline(&track), "Massive Attack \u{b7} Spotify");
        let track: Track = payload(&json!({
            "artist": "Massive Attack", "player": "Spotify",
            "players": [{"name": "Spotify"}, {"name": "mpv"}]
        }));
        assert_eq!(byline(&track), "Massive Attack");
        let track: Track = payload(&json!({"artist": "", "player": ""}));
        assert_eq!(byline(&track), "");
    }

    #[test]
    fn the_cover_is_as_tall_as_the_card_up_to_two_fifths() {
        assert_eq!(cover_size(360., 96.), 96.);
        assert_eq!(cover_size(200., 96.), 80.);
        assert_eq!(cover_size(0., 0.), 0.);
    }
}
