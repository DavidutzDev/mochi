//! `Graph.qml`: the last readings as a line, 0 to `maximum` from bottom to
//! top, filled underneath. `others` is an optional second line on the same
//! scale, in `other_color`, like a disk's writes next to its reads. A
//! `floor` above 0 scales the graph to its highest reading instead, never
//! under `floor`. A helper component, not a view: its stem is in
//! `COMPONENTS`.

use gpui::{Bounds, Hsla, IntoElement, LineCap, LineJoin, Pixels, Styled, canvas};
use mochi_ui_kit::Registry;
use mochi_ui_kit::gradient::alpha;
use mochi_ui_kit::shapes::{Outline, Stroke};

/// The readings a graph spans: two minutes, one every two seconds.
const SLOTS: f32 = 59.;

/// Speeds scale to the busiest moment, but 64 KB/s at least, so a quiet
/// disk draws a flat line.
pub(crate) const SPEED_FLOOR: f64 = 64. * 1024.;

#[derive(Debug, Clone)]
pub(crate) struct Graph {
    values: Vec<f64>,
    others: Vec<f64>,
    maximum: f64,
    floor: f64,
    color: Hsla,
    other_color: Hsla,
}

pub(crate) fn graph(values: &[f64], color: Hsla, other_color: Hsla) -> Graph {
    Graph {
        values: values.to_vec(),
        others: Vec::new(),
        maximum: 100.,
        floor: 0.,
        color,
        other_color,
    }
}

impl Graph {
    pub(crate) fn others(mut self, others: &[f64]) -> Self {
        self.others = others.to_vec();
        self
    }

    pub(crate) fn floor(mut self, floor: f64) -> Self {
        self.floor = floor;
        self
    }

    /// The top of the scale: `maximum`, or with a `floor`, the highest
    /// reading and 15% more.
    fn ceiling(&self) -> f64 {
        if self.floor > 0. {
            self.values
                .iter()
                .chain(&self.others)
                .copied()
                .fold(self.floor, f64::max)
                * 1.15
        } else {
            self.maximum
        }
    }

    /// The canvas, as big as its parent makes it.
    pub(crate) fn into_canvas(self) -> impl IntoElement + Styled {
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let ceiling = self.ceiling();
                for (values, color) in
                    [(&self.values, self.color), (&self.others, self.other_color)]
                {
                    let Some((line, area)) = outlines(values, ceiling, bounds) else {
                        continue;
                    };
                    let stroke = Stroke {
                        width: 1.5,
                        cap: LineCap::Butt,
                        join: LineJoin::Miter,
                    };
                    if let Some(path) = line.stroke(bounds.origin, stroke) {
                        window.paint_path(path, color);
                    }
                    if let Some(path) = area.fill(bounds.origin) {
                        window.paint_path(path, alpha(color, 0.15));
                    }
                }
            },
        )
    }
}

/// The points of one line in a `width` by `height` box, right-aligned, a
/// slot apart.
pub(crate) fn points(values: &[f64], ceiling: f64, width: f32, height: f32) -> Vec<(f32, f32)> {
    if values.len() < 2 || ceiling <= 0. {
        return Vec::new();
    }
    let step = width / SLOTS;
    let left = width - step * (values.len() - 1) as f32;
    values
        .iter()
        .enumerate()
        .map(|(index, value)| {
            let y = height - 1. - (value.min(ceiling) / ceiling) as f32 * (height - 2.);
            (left + step * index as f32, y)
        })
        .collect()
}

/// The line, and the area under it down to the bottom.
fn outlines(values: &[f64], ceiling: f64, bounds: Bounds<Pixels>) -> Option<(Outline, Outline)> {
    let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let points = points(values, ceiling, width, height);
    let (&(left, top), rest) = points.split_first()?;
    let mut line = Outline::new();
    line.move_to(left, top);
    for &(x, y) in rest {
        line.line_to(x, y);
    }
    let mut area = line.clone();
    area.line_to(width, height).line_to(left, height).close();
    Some((line, area))
}

/// A component: nothing to register.
pub(crate) fn register(_reg: &mut Registry) {}

#[cfg(test)]
mod tests {
    use gpui::Hsla;

    use super::*;

    #[test]
    fn lines_sit_on_the_right_a_slot_apart() {
        // Graph.qml: step = width / 59, left = width - step * (n - 1),
        // y = height - 1 - value / ceiling * (height - 2).
        let points = points(&[0., 50., 100.], 100., 590., 42.);
        assert_eq!(points, vec![(570., 41.), (580., 21.), (590., 1.)]);
        assert!(super::points(&[3.], 100., 590., 42.).is_empty());
    }

    #[test]
    fn speeds_scale_to_their_busiest_moment() {
        let black = Hsla::default();
        let quiet = graph(&[0., 10.], black, black).floor(SPEED_FLOOR);
        assert!((quiet.ceiling() - SPEED_FLOOR * 1.15).abs() < 1e-9);
        let busy = graph(&[0., 1e6], black, black)
            .others(&[2e6])
            .floor(SPEED_FLOOR);
        assert!((busy.ceiling() - 2e6 * 1.15).abs() < 1e-6);
        assert_eq!(graph(&[500.], black, black).ceiling(), 100.);
    }
}
