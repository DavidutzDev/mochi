//! Gradients with more than two stops, and the color helpers the drawn
//! controls share.
//!
//! GPUI's `linear_gradient` has two stops. QML's `Gradient` has any number
//! (the hue strip in `colors/Page.qml`). [`gradient`] lays one segment per
//! pair of stops side by side, and [`paint_path_gradient`] fills a path
//! with one, through one rectangular content mask per segment. Both run
//! along one axis only, which covers every gradient in the QML.

use gpui::{
    Background, Bounds, ContentMask, Div, Hsla, ParentElement, Path, Pixels, Styled, Window, div,
    linear_color_stop, linear_gradient, point, relative, size,
};

/// `Qt.alpha(color, a)`: the color with its alpha set to `a`.
pub fn alpha(color: Hsla, a: f32) -> Hsla {
    Hsla {
        a: a.clamp(0., 1.),
        ..color
    }
}

/// A gradient's color at a point from 0 to 1 along it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stop {
    pub at: f32,
    pub color: Hsla,
}

pub fn stop(at: f32, color: impl Into<Hsla>) -> Stop {
    Stop {
        at,
        color: color.into(),
    }
}

/// Which way a gradient runs: left to right, or top to bottom.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Direction {
    #[default]
    Horizontal,
    Vertical,
}

impl Direction {
    /// The CSS angle GPUI's `linear_gradient` takes: 0 points up, and it
    /// turns clockwise.
    fn angle(self) -> f32 {
        match self {
            Direction::Horizontal => 90.,
            Direction::Vertical => 180.,
        }
    }
}

/// The stops sorted, clamped to 0..1, and padded so the first is at 0 and
/// the last at 1, as QML extends the end colors.
fn normalized(stops: &[Stop]) -> Vec<Stop> {
    let mut stops: Vec<Stop> = stops
        .iter()
        .map(|s| Stop {
            at: s.at.clamp(0., 1.),
            color: s.color,
        })
        .collect();
    stops.sort_by(|a, b| a.at.total_cmp(&b.at));
    if let Some(first) = stops.first().copied()
        && first.at > 0.
    {
        stops.insert(0, Stop { at: 0., ..first });
    }
    if let Some(last) = stops.last().copied()
        && last.at < 1.
    {
        stops.push(Stop { at: 1., ..last });
    }
    stops
}

/// Consecutive stops with room between them.
fn pairs(stops: &[Stop]) -> Vec<(Stop, Stop)> {
    normalized(stops)
        .windows(2)
        .filter(|pair| pair[1].at > pair[0].at)
        .map(|pair| (pair[0], pair[1]))
        .collect()
}

/// The segments between consecutive stops: where each starts and ends
/// along the gradient, and its two-stop background.
pub fn segments(direction: Direction, stops: &[Stop]) -> Vec<(f32, f32, Background)> {
    pairs(stops)
        .into_iter()
        .map(|(first, second)| {
            (
                first.at,
                second.at,
                linear_gradient(
                    direction.angle(),
                    linear_color_stop(first.color, 0.),
                    linear_color_stop(second.color, 1.),
                ),
            )
        })
        .collect()
}

/// A box filled with a gradient of any number of stops. It fills its
/// parent; size it with the usual styles.
pub fn gradient(direction: Direction, stops: &[Stop]) -> Div {
    rounded_gradient(direction, stops, Pixels::ZERO)
}

/// A gradient box with round ends: GPUI clips to rectangles only, so the
/// first and last segments round their own outer corners.
pub fn rounded_gradient(direction: Direction, stops: &[Stop], radius: Pixels) -> Div {
    let normalized = normalized(stops);
    let single = match normalized.as_slice() {
        [] => Some(gpui::transparent_black()),
        [only] => Some(only.color),
        _ => None,
    };
    let base = match direction {
        Direction::Horizontal => div().flex().flex_row(),
        Direction::Vertical => div().flex().flex_col(),
    }
    .size_full()
    .overflow_hidden();
    if let Some(color) = single {
        return base.bg(color).rounded(radius);
    }
    let segments = segments(direction, stops);
    let last = segments.len().saturating_sub(1);
    base.children(
        segments
            .into_iter()
            .enumerate()
            .map(move |(i, (from, to, background))| {
                let share = relative(to - from);
                let segment = div().flex_none().bg(background);
                let segment = match direction {
                    Direction::Horizontal => segment.h_full().w(share),
                    Direction::Vertical => segment.w_full().h(share),
                };
                match (direction, i == 0, i == last) {
                    (_, true, true) => segment.rounded(radius),
                    (Direction::Horizontal, true, _) => segment.rounded_l(radius),
                    (Direction::Horizontal, _, true) => segment.rounded_r(radius),
                    (Direction::Vertical, true, _) => segment.rounded_t(radius),
                    (Direction::Vertical, _, true) => segment.rounded_b(radius),
                    _ => segment,
                }
            }),
    )
}

/// Fills `path` with a gradient across `bounds`, in window coordinates,
/// during paint. GPUI spreads a path's gradient over the path's own
/// bounds, so the path should span `bounds` along the gradient, as an
/// area chart does. Each band keeps the whole gradient's stops at their
/// places and is clipped to its own part.
pub fn paint_path_gradient(
    window: &mut Window,
    path: &Path,
    bounds: Bounds<Pixels>,
    direction: Direction,
    stops: &[Stop],
) {
    for (first, second) in pairs(stops) {
        let (from, to) = (first.at, second.at);
        let background = linear_gradient(
            direction.angle(),
            linear_color_stop(first.color, from),
            linear_color_stop(second.color, to),
        );
        let band = match direction {
            Direction::Horizontal => Bounds::new(
                point(bounds.origin.x + bounds.size.width * from, bounds.origin.y),
                size(bounds.size.width * (to - from), bounds.size.height),
            ),
            Direction::Vertical => Bounds::new(
                point(bounds.origin.x, bounds.origin.y + bounds.size.height * from),
                size(bounds.size.width, bounds.size.height * (to - from)),
            ),
        };
        window.with_content_mask(Some(ContentMask { bounds: band }), |window| {
            window.paint_path(path.clone(), background);
        });
    }
}

/// The colors `Theme.qml` falls back to before the daemon sends a theme.
/// Controls use them as defaults, so a control looks right in the gallery;
/// views pass the theme's roles.
pub mod fallback {
    use gpui::{Hsla, rgb, rgba};

    pub fn background() -> Hsla {
        rgba(0x000000f5).into()
    }
    pub fn surface() -> Hsla {
        rgb(0x1c1c1e).into()
    }
    pub fn raised() -> Hsla {
        rgb(0x2c2c2e).into()
    }
    pub fn highlight() -> Hsla {
        rgb(0x3a3a3c).into()
    }
    pub fn foreground() -> Hsla {
        rgb(0xffffff).into()
    }
    pub fn muted() -> Hsla {
        rgb(0x8e8e93).into()
    }
    pub fn accent() -> Hsla {
        rgb(0xff9f0a).into()
    }
    pub fn border() -> Hsla {
        rgba(0xffffff0d).into()
    }
    pub fn shadow() -> Hsla {
        rgba(0x00000059).into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{black, white};

    #[test]
    fn stops_are_padded_and_sorted() {
        let stops = normalized(&[stop(0.8, white()), stop(0.2, black())]);
        let at: Vec<f32> = stops.iter().map(|s| s.at).collect();
        assert_eq!(at, vec![0., 0.2, 0.8, 1.]);
        assert_eq!(stops[0].color, black());
        assert_eq!(stops[3].color, white());
    }

    #[test]
    fn hues_make_six_segments() {
        let hues: Vec<Stop> = (0..7).map(|i| stop(i as f32 / 6., white())).collect();
        assert_eq!(segments(Direction::Horizontal, &hues).len(), 6);
    }

    #[test]
    fn alpha_sets_not_scales() {
        assert_eq!(alpha(fallback::shadow(), 1.).a, 1.);
        assert_eq!(alpha(white(), 0.25).a, 0.25);
    }
}
