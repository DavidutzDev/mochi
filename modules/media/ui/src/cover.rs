//! `Cover.qml`: the now playing widget's cover look: only the cover, without
//! a card, rounded like one and lifted by the same shadow, with a button in
//! its corner to play or pause. It steps aside while nothing plays.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    BoxShadow, Context, IntoElement, ParentElement as _, Pixels, Render, Size, Styled as _,
    Window, div, point, px,
};
use mochi_ui_kit::button::{Tone, button};
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, Value, ViewInit, payload};

use crate::MODULE;
use crate::art::{art, measure};
use crate::expanded::act;
use crate::position::Track;

// design: Cover.qml's RectangularShadow, blur 20 and 3 pixels down
const SHADOW_BLUR: f32 = 20.;
const SHADOW_DOWN: f32 = 3.;

pub(crate) struct Cover {
    present: bool,
    track: Track,
    size: Rc<Cell<Size<Pixels>>>,
}

/// The play button's height on a cover `side` pixels square: a fifth or so
/// of it, between a control's and a row's height.
fn button_height(side: f32, control: f32, row: f32) -> f32 {
    control.max(row.min(side * 0.22))
}

impl MochiView for Cover {
    fn new(value: &Value, _init: ViewInit, _window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {
            present: !value.is_null(),
            track: payload(value),
            size: Rc::default(),
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.present = !value.is_null();
        self.track = payload(value);
        cx.notify();
    }

    fn hidden(&self) -> bool {
        !self.present
    }
}

impl Render for Cover {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = div()
            .relative()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(measure(self.size.clone(), cx.entity_id()));
        if !self.present {
            return root;
        }
        let t = cx.theme();
        let size = self.size.get();
        let side = f32::from(size.width.min(size.height)).max(0.);
        let radius = f32::from(t.radius_surface);
        let height = button_height(side, t.control_height.into(), t.row_height.into());
        let playing = self.track.playing();
        let shadow = (t.shadow.a > 0.).then(|| BoxShadow {
            color: t.shadow,
            offset: point(px(0.), px(SHADOW_DOWN)),
            blur_radius: px(SHADOW_BLUR),
            spread_radius: px(0.),
            inset: false,
        });
        root.child(
            div()
                .relative()
                .flex_none()
                .size(px(side))
                .rounded(px(radius.min(side / 2.)))
                .shadow(shadow.into_iter().collect())
                .child(art(self.track.art(), side).radius(radius))
                .child(
                    button("media-cover-play")
                        .icon(if playing { "pause" } else { "play" })
                        .icon_size(height * 0.5)
                        .tone(Tone::Accent)
                        .disabled(!self.track.can_play_pause)
                        .on_click(act("play-pause"))
                        .absolute()
                        .right(t.space_medium)
                        .bottom(t.space_medium)
                        .h(px(height))
                        .w(px(height))
                        .rounded(px(height / 2.)),
                ),
        )
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Cover>(MODULE, "Cover");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_button_grows_with_the_cover_within_bounds() {
        assert_eq!(button_height(100., 32., 44.), 32.);
        assert!((button_height(180., 32., 44.) - 39.6).abs() < 1e-4);
        assert_eq!(button_height(400., 32., 44.), 44.);
        let track: Track = payload(&crate::position::tests::tour());
        assert!(track.can_play_pause);
    }
}
