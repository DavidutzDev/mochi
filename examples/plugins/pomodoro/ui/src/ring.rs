//! `Ring.qml`: how much of the time is left, as a ring that empties
//! clockwise from the top over a faint track.

use mochi_sdk::gpui::{Hsla, IntoElement, ParentElement as _, Styled as _, canvas, div, px};
use mochi_sdk::ui::gradient::alpha;
use mochi_sdk::ui::shapes::{Outline, Stroke};

/// An arc of the circle of radius `r` around `(cx, cy)`, from `start`
/// degrees (0 at three o'clock, clockwise) over `sweep` degrees, in two
/// halves so a full turn closes.
fn arc(cx: f32, cy: f32, r: f32, start: f32, sweep: f32) -> Outline {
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
    for step in 1..=2 {
        let (x, y) = at(start + sweep / 2. * step as f32);
        outline.arc_to(r, false, true, x, y);
    }
    outline
}

/// A `size` square ring with a `line` wide stroke: the track in `muted` at
/// 35%, and `progress` of it from the top in `color`. Ring.qml's radius
/// leaves a whole line of room.
pub(crate) fn ring(
    size: f32,
    line: f32,
    progress: f32,
    color: Hsla,
    muted: Hsla,
) -> impl IntoElement {
    let r = size / 2. - line;
    let center = size / 2.;
    let sweep = 360. * progress.clamp(0., 1.);
    let track = alpha(muted, 0.35);
    div().flex_none().w(px(size)).h(px(size)).child(
        canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                let full = arc(center, center, r, 0., 360.);
                if let Some(path) = full.stroke(bounds.origin, Stroke::round(line)) {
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

/// How much of `total` seconds `left` is, from 0 to 1.
pub(crate) fn progress(left: i64, total: i64) -> f32 {
    (left.max(0) as f32 / total.max(1) as f32).clamp(0., 1.)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_left_draws_nothing() {
        assert!(arc(7.5, 7.5, 5.5, -90., 0.).is_empty());
        assert!(!arc(7.5, 7.5, 5.5, -90., 360.).is_empty());
    }

    #[test]
    fn progress_is_what_is_left() {
        assert_eq!(progress(300, 1200), 0.25);
        assert_eq!(progress(5, 0), 1.);
        assert_eq!(progress(-1, 60), 0.);
    }
}
