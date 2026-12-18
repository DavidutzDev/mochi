//! `Bars.qml`: three bars that bounce while playing and settle low when
//! paused. They move with the owner's `Ticker`, which runs only while the
//! bars can be seen: see [`ticks`].

use std::f64::consts::PI;

use gpui::{App, IntoElement, ParentElement as _, Styled as _, div, px};
use mochi_ui_kit::{ActiveTheme as _, Theme};

// design: Bars.qml's bars are 3 pixels wide, 2 apart, up to 14 tall
const WIDTH: f32 = 3.;
const SPACING: f32 = 2.;
const TALLEST: f32 = 14.;
const RESTING: f32 = 4.;

/// Whether the bars move: playing, seen, and motion not reduced. The owner
/// runs its ticker on this.
pub(crate) fn ticks(playing: bool, shown: bool, t: &Theme) -> bool {
    playing && shown && !t.reduced_motion
}

/// How tall bar `index` is at `now` (milliseconds): each has its own
/// rhythm, up and down again from its low to its high, easing at both
/// ends, so they never line up.
pub(crate) fn height(index: usize, playing: bool, now: f64, t: &Theme) -> f32 {
    if !playing {
        return RESTING;
    }
    let low = 4. + index as f64 * 2.;
    let high = 14. - index as f64 * 3.;
    let period = (t.duration(560. + index as f32 * 160.).as_secs_f64() * 1000.).max(1.);
    let swing = 0.5 - 0.5 * (now % period / period * 2. * PI).cos();
    (low + (high - low) * swing) as f32
}

/// The three bars, `now` the owner's ticker time.
pub(crate) fn bars(playing: bool, now: f64, cx: &App) -> impl IntoElement + use<> {
    let t = cx.theme();
    let color = if playing { t.accent } else { t.muted };
    div()
        .flex_none()
        .flex()
        .items_end()
        .gap(px(SPACING))
        // The tallest bar, so the row keeps its height while the bars move.
        .h(px(TALLEST))
        .children((0..3).map(|index| {
            div()
                .flex_none()
                .w(px(WIDTH))
                .h(px(height(index, playing, now, t)))
                .rounded(px(WIDTH / 2.))
                .bg(color)
        }))
        // QML's Row puts its spacing before the zero-wide item that holds
        // the height too.
        .child(div().flex_none().w(px(0.)))
}

// Bars.qml is a helper component: nothing to register.
pub(crate) fn register(_reg: &mut mochi_ui_kit::Registry) {}
