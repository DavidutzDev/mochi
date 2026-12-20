//! `PlayerVolume.qml`: the player's own volume, apart from the app's volume
//! in the mixer: an icon, a thin slider and the percent. Players that don't
//! report a volume, or take no commands, get none, so it hides. `side` is
//! the width the icon and the percent each take, to line the slider up with
//! a progress bar above it; `percent` off leaves the number out where room
//! is short.
//!
//! It keeps state of its own (the drag, the throttle), so it is a small
//! entity the view that shows it holds and hands the payload on to.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    App, Context, IntoElement, ParentElement as _, Render, SharedString, Styled as _, Task,
    TextRun, Window, canvas, div, prelude::FluentBuilder as _, px,
};
use mochi_ui_kit::rolling_text::{rolling_text, tabular};
use mochi_ui_kit::slider::slider;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{ActiveTheme as _, DaemonExt as _};

use crate::MODULE;
use crate::position::Track;

// design: PlayerVolume.qml is 20 pixels tall, with a 16 pixel icon, a 4
// pixel track, and a slider that sends at most every 50 ms while dragged
const HEIGHT: f32 = 20.;
const ICON: f32 = 16.;
const THICKNESS: f32 = 4.;
const THROTTLE: Duration = Duration::from_millis(50);

pub(crate) struct PlayerVolume {
    available: bool,
    volume: u32,
    side: f32,
    percent: bool,
    /// Under this width it draws nothing, like the card's `width >= 64`.
    min_width: f32,
    /// The width it was laid out at, for `min_width`.
    width: Rc<Cell<f32>>,
    /// The level the drag is at, which the icon and the percent show.
    dragged: Option<u32>,
    /// The level waiting for the throttle, sent when it fires.
    pending: Option<u32>,
    throttle: Option<Task<()>>,
}

/// The icon for a level in percent.
pub(crate) fn icon(percent: u32) -> &'static str {
    match percent {
        0 => "volume-muted",
        1..34 => "volume-1",
        34..67 => "volume-2",
        _ => "volume-3",
    }
}

/// How wide `text` is in the caption size, with tabular digits: QML's
/// `TextMetrics.advanceWidth` for the percent's font.
pub(crate) fn caption_width(text: &str, window: &Window, cx: &App) -> f32 {
    let t = cx.theme();
    let mut font = gpui::font(t.font_family.clone());
    font.features = tabular();
    let run = TextRun {
        len: text.len(),
        font,
        color: t.muted,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window.text_system().shape_line(
        SharedString::from(text.to_owned()),
        t.text_caption,
        &[run],
        None,
    );
    f32::from(line.width)
}

/// How wide "100%" is, for a `side` that fits it.
pub(crate) fn percent_width(window: &Window, cx: &App) -> f32 {
    caption_width("100%", window, cx)
}

fn send(level: u32, cx: &App) {
    cx.daemon().command(MODULE, "volume", [level.to_string()]);
}

impl PlayerVolume {
    pub fn new(track: &Track, percent: bool, min_width: f32) -> Self {
        Self {
            available: track.can_volume,
            volume: track.volume(),
            side: 0.,
            percent,
            min_width,
            width: Rc::new(Cell::new(0.)),
            dragged: None,
            pending: None,
            throttle: None,
        }
    }

    /// Whether the player has a volume to show.
    pub fn available(&self) -> bool {
        self.available
    }

    pub fn set(&mut self, track: &Track, cx: &mut Context<Self>) {
        self.available = track.can_volume;
        self.volume = track.volume();
        cx.notify();
    }

    pub fn set_side(&mut self, side: f32, cx: &mut Context<Self>) {
        if (self.side - side).abs() > f32::EPSILON {
            self.side = side;
            cx.notify();
        }
    }

    fn moved(&mut self, value: f32, cx: &mut Context<Self>) {
        let level = (value * 100.).round() as u32;
        self.dragged = Some(level);
        self.pending = Some(level);
        if self.throttle.is_none() {
            self.throttle = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(THROTTLE).await;
                this.update(cx, |this, cx| {
                    if let Some(level) = this.pending.take() {
                        send(level, cx);
                    }
                    this.throttle = None;
                })
                .ok();
            }));
        }
        cx.notify();
    }

    fn released(&mut self, value: f32, cx: &mut Context<Self>) {
        self.throttle = None;
        self.pending = None;
        self.dragged = None;
        send((value * 100.).round() as u32, cx);
        cx.notify();
    }
}

impl Render for PlayerVolume {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.available {
            return div();
        }
        let t = cx.theme();
        let widest = percent_width(window, cx);
        let shown = self.dragged.unwrap_or(self.volume);
        let width = self.width.clone();
        let this = cx.entity();
        let id = cx.entity_id();
        let measure = canvas(
            move |bounds, _, cx| {
                let now = f32::from(bounds.size.width);
                if (width.get() - now).abs() > 0.5 {
                    width.set(now);
                    cx.notify(id);
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        let roomy = self.width.get() >= self.min_width;
        let (moved, released) = (this.clone(), this);
        div()
            .relative()
            .flex_1()
            .min_w_0()
            .h(px(HEIGHT))
            .flex()
            .items_center()
            .child(measure)
            .when(roomy, |el| {
                el.child(
                    div()
                        .flex_none()
                        .w(px(self.side.max(ICON)))
                        .flex()
                        .justify_end()
                        .child(symbol(icon(shown)).size(ICON).color(t.muted)),
                )
                .child(
                    slider("media-volume", self.volume as f32 / 100.)
                        .thickness(THICKNESS)
                        .reset(1.)
                        .flex_1()
                        .min_w_0()
                        .ml(t.space_small)
                        .when(self.percent, |s| s.mr(t.space_small))
                        .on_moved(move |value, _, cx| {
                            moved.update(cx, |this, cx| this.moved(value, cx));
                        })
                        .on_released(move |value, _, cx| {
                            released.update(cx, |this, cx| this.released(value, cx));
                        }),
                )
                .when(self.percent, |el| {
                    el.child(
                        div().flex_none().w(px(self.side.max(widest))).child(
                            rolling_text("media-volume-percent", format!("{shown}%"))
                                .color(t.muted)
                                .size(f32::from(t.text_caption)),
                        ),
                    )
                })
            })
    }
}

// PlayerVolume.qml is a helper component: nothing to register.
pub(crate) fn register(_reg: &mut mochi_ui_kit::Registry) {}

#[cfg(test)]
mod tests {
    use mochi_ui_kit::payload;

    use super::*;

    #[test]
    fn icons_follow_the_level() {
        assert_eq!(icon(0), "volume-muted");
        assert_eq!(icon(1), "volume-1");
        assert_eq!(icon(33), "volume-1");
        assert_eq!(icon(34), "volume-2");
        assert_eq!(icon(66), "volume-2");
        assert_eq!(icon(67), "volume-3");
        assert_eq!(icon(100), "volume-3");
    }

    #[test]
    fn it_reads_the_tour_payload() {
        let track: Track = payload(&crate::position::tests::tour());
        let volume = PlayerVolume::new(&track, true, 0.);
        assert!(volume.available());
        assert_eq!(volume.volume, 70);
    }
}
