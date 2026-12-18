//! `Bars.qml`: three bars that bounce while playing and settle low when
//! paused. They move with the owner's `Ticker`, which runs only while the
//! bars can be seen: see [`ticks`].

use std::f64::consts::PI;

use gpui::{App, IntoElement, ParentElement as _, Styled as _, div, px};
use mochi_ui_kit::{ActiveTheme as _, Theme};

// design: Bars.qml's bars are 3 pixels wide, 2 apart, 4 tall at rest
const WIDTH: f32 = 3.;
const SPACING: f32 = 2.;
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
    let heights: Vec<f32> = (0..3).map(|index| height(index, playing, now, t)).collect();
    let tallest = heights.iter().copied().fold(0., f32::max);
    div()
        .flex_none()
        .flex()
        .items_end()
        .gap(px(SPACING))
        // QML gives the row a zero-wide item 14 tall to keep its height,
        // but positioners skip items with no width: the row is as tall as
        // its tallest bar, which the owner centers.
        .h(px(tallest))
        .children(heights.into_iter().map(|height| {
            div()
                .flex_none()
                .w(px(WIDTH))
                .h(px(height))
                .rounded(px(WIDTH / 2.))
                .bg(color)
        }))
}

// Bars.qml is a helper component: nothing to register.
pub(crate) fn register(_reg: &mut mochi_ui_kit::Registry) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bars_rest_low_and_swing_between_their_lows_and_highs() {
        let t = Theme::default();
        assert_eq!(height(0, false, 1234., &t), 4.);
        // At the start of a period each bar is at its low.
        assert_eq!(height(0, true, 0., &t), 4.);
        assert_eq!(height(1, true, 0., &t), 6.);
        assert_eq!(height(2, true, 0., &t), 8.);
        // Half a period in, at its high.
        assert!((height(0, true, 280., &t) - 14.).abs() < 1e-3);
        assert!((height(1, true, 360., &t) - 11.).abs() < 1e-3);
        assert!(!ticks(false, true, &t));
        assert!(ticks(true, true, &t));
        assert!(!ticks(true, false, &t));
    }
}
