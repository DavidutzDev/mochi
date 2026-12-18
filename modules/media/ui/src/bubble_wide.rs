//! `BubbleWide.qml`: the wide bubble, when the user asks for it: the cover,
//! the title and the bars. Paused, the title dims and the bars settle.

use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, Ticker, TransitionExt as _, Value,
    ViewInit, WindowInfo, ease, payload,
};

use crate::MODULE;
use crate::art::art;
use crate::bars::{self, bars};
use crate::position::Track;

// design: BubbleWide.qml's 20 pixel cover and a title up to 160 wide
const COVER: f32 = 20.;
const TITLE: f32 = 160.;

pub(crate) struct BubbleWide {
    track: Track,
    window: WindowInfo,
    ticker: Ticker,
}

impl MochiView for BubbleWide {
    fn new(value: &Value, init: ViewInit, _window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {
            track: payload(value),
            window: init.window,
            ticker: Ticker::new(),
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.track = payload(value);
        cx.notify();
    }
}

impl Render for BubbleWide {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let playing = self.track.playing();
        let shown = cx.daemon().shows(&self.window);
        let moving = bars::ticks(playing, shown, cx.theme());
        self.ticker.set_running(moving, cx);
        let now = self.ticker.now(cx);
        let t = cx.theme();
        let ink = if playing { t.foreground } else { t.muted };
        div()
            .flex()
            .items_center()
            .gap(t.space_small)
            .child(art(self.track.art(), COVER))
            .child(
                t.text(self.track.title().to_owned())
                    .max_w(px(TITLE))
                    .truncate()
                    .font_weight(t.weight_title)
                    .transition("media-wide-title", ink, t.fast, ease::linear, |el, ink| {
                        el.text_color(ink)
                    }),
            )
            .child(bars(playing, now, cx))
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<BubbleWide>(MODULE, "BubbleWide");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The bubble tour step's payload in `modules/media/src/tour.rs`.
    #[test]
    fn the_tour_payload_parses() {
        let track: Track = payload(&json!({
            "player": "Spotify",
            "status": "playing",
            "title": "Teardrop",
            "artist": "Massive Attack",
            "album": "Mezzanine",
            "art": "",
            "length_ms": 330000,
            "position_ms": 61000,
            "read_at_ms": 0,
            "rate": 0.0,
            "can_previous": true,
            "can_next": true,
            "can_play_pause": true,
            "can_seek": true,
            "players": [{"name": "Spotify", "shown": true, "playing": true}],
            "area": "center-left"
        }));
        assert!(track.playing());
        assert_eq!(track.title(), "Teardrop");
        assert!(!track.can_volume);
    }
}
