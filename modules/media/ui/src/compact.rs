//! `Compact.qml`: the cover, the title and a playing indicator. Paused, the
//! title dims and the bars stop.

use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, Ticker, TransitionExt as _, Value,
    ViewInit, WindowInfo, ease, payload,
};

use crate::MODULE;
use crate::art::art;
use crate::bars::{self, bars};
use crate::position::Track;

// design: Compact.qml is 40 pixels tall, with a 24 pixel cover and a title
// up to 220 wide
const HEIGHT: f32 = 40.;
const COVER: f32 = 24.;
const TITLE: f32 = 220.;

pub(crate) struct Compact {
    track: Track,
    window: WindowInfo,
    ticker: Ticker,
}

impl MochiView for Compact {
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

impl Render for Compact {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let playing = self.track.playing();
        let shown = cx.daemon().shows(&self.window);
        let moving = bars::ticks(playing, shown, cx.theme());
        self.ticker.set_running(moving, cx);
        let now = self.ticker.now(cx);
        let t = cx.theme();
        let ink = if playing { t.foreground } else { t.muted };
        div()
            .h(px(HEIGHT))
            .px(t.padding)
            .flex()
            .items_center()
            .justify_center()
            .gap(t.space_small)
            .child(art(self.track.art(), COVER))
            .child(
                t.text(self.track.title().to_owned())
                    .max_w(px(TITLE))
                    .truncate()
                    .font_weight(t.weight_title)
                    .transition("media-compact-title", ink, t.fast, ease::linear, |el, ink| {
                        el.text_color(ink)
                    }),
            )
            .child(bars(playing, now, cx))
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Compact>(MODULE, "Compact");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tour_payload_parses() {
        let track: Track = payload(&crate::position::tests::tour());
        assert!(track.playing());
        assert_eq!(track.title(), "Teardrop");
        assert_eq!(track.art(), "");
    }
}
