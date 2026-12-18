//! `Ring.qml`: how much of the phase is left, as a ring that empties
//! clockwise from the top, over a faint track. A component the timer's
//! views draw, not a view of its own.

use gpui::{Hsla, IntoElement, ParentElement as _, Styled as _, canvas, div, px};
use mochi_ui_kit::Registry;
use mochi_ui_kit::shapes::{Outline, Stroke};

/// An arc of the circle of radius `r` around `(cx, cy)`, from `start`
/// degrees (0 at three o'clock, growing clockwise as `PathAngleArc`) over
/// `sweep` degrees. Drawn as two halves so a full turn closes.
pub(crate) fn arc(cx: f32, cy: f32, r: f32, start: f32, sweep: f32) -> Outline {
    let at = |degrees: f32| {
        let radians = degrees.to_radians();
        (cx + r * radians.cos(), cy + r * radians.sin())
    };
    let mut outline = Outline::new();
    if sweep <= 0. || r <= 0. {
        return outline;
    }
    let (x, y) = at(start);
    outline.move_to(x, y);
    let half = sweep / 2.;
    for step in 1..=2 {
        let (x, y) = at(start + half * step as f32);
        outline.arc_to(r, false, true, x, y);
    }
    outline
}

/// A `size` square ring with a `line` wide stroke: the track in `track`, and
/// `progress` of it from the top in `color`.
pub(crate) fn ring(
    size: f32,
    line: f32,
    progress: f32,
    color: Hsla,
    track: Hsla,
) -> impl IntoElement {
    let r = size / 2. - line / 2.;
    let center = size / 2.;
    let sweep = 360. * progress.clamp(0., 1.);
    div().flex_none().w(px(size)).h(px(size)).child(
        canvas(
            move |_, _, _| (),
            move |bounds, (), window, _| {
                let full = arc(center, center, r, 0., 360.);
                if let Some(path) = full.stroke(bounds.origin, Stroke::flat(line)) {
                    window.paint_path(path, track);
                }
                let left = arc(center, center, r, -90., sweep);
                if let Some(path) = left.stroke(bounds.origin, Stroke::round(line)) {
                    window.paint_path(path, color);
                }
            },
        )
        .size_full(),
    )
}

/// A component: nothing to register.
pub(crate) fn register(_reg: &mut Registry) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_left_draws_nothing() {
        assert!(arc(13., 13., 12., -90., 0.).is_empty());
        assert!(!arc(13., 13., 12., -90., 360.).is_empty());
    }
}
