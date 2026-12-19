//! `Place.js`: where widgets go. A widget's anchor point, like its
//! bottom-right corner, sits at the same point of the screen, moved by x and
//! y grid cells. Pixels are `f32`, as the views lay out in; the rounding is
//! JavaScript's `Math.round`, so halves go up.

/// A rectangle in pixels on the desktop.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub(crate) fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }
}

/// Where a widget is saved: its anchor and its offsets in cells.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Spot {
    pub anchor: String,
    pub x: i64,
    pub y: i64,
}

/// A placed widget as the layout has it: an anchor, offsets and a size in
/// cells.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Cells<'a> {
    pub anchor: &'a str,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// An alignment guide: a line from `x`, `y`, `length` long, down
/// (`axis` 0, a vertical line) or across (`axis` 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Guide {
    pub x: f32,
    pub y: f32,
    pub length: f32,
    pub axis: usize,
}

/// JavaScript's `Math.round`.
pub(crate) fn js_round(value: f32) -> f32 {
    (value + 0.5).floor()
}

/// How far across and down an anchor's point is: 0, 0.5 or 1.
pub(crate) fn factors(anchor: &str) -> (f32, f32) {
    let across = if anchor.ends_with("left") {
        0.
    } else if anchor.ends_with("right") {
        1.
    } else {
        0.5
    };
    let down = if anchor.starts_with("top") {
        0.
    } else if anchor.starts_with("bottom") {
        1.
    } else {
        0.5
    };
    (across, down)
}

/// A placed widget's rectangle in pixels on a screen `width` by `height`.
pub(crate) fn rect(widget: &Cells, cell: f32, width: f32, height: f32) -> Rect {
    let (across, down) = factors(widget.anchor);
    let w = widget.width * cell;
    let h = widget.height * cell;
    Rect {
        x: across * (width - w) + widget.x * cell,
        y: down * (height - h) + widget.y * cell,
        width: w,
        height: h,
    }
}

/// The anchor and offsets for a widget whose top-left corner is at x, y:
/// the anchor of the third of the screen its middle is in, so it keeps to
/// that side when the screen changes size.
pub(crate) fn place(at: Rect, cell: f32, width: f32, height: f32) -> Spot {
    let middle_x = at.x + at.width / 2.;
    let middle_y = at.y + at.height / 2.;
    let across = if middle_x < width / 3. {
        "left"
    } else if middle_x > width * 2. / 3. {
        "right"
    } else {
        ""
    };
    let down = if middle_y < height / 3. {
        "top"
    } else if middle_y > height * 2. / 3. {
        "bottom"
    } else {
        ""
    };
    let anchor = match (down, across) {
        ("", "") => "center".to_owned(),
        (down, "") => down.to_owned(),
        ("", across) => across.to_owned(),
        (down, across) => format!("{down}-{across}"),
    };
    let (fx, fy) = factors(&anchor);
    Spot {
        x: js_round((at.x - fx * (width - at.width)) / cell) as i64,
        y: js_round((at.y - fy * (height - at.height)) / cell) as i64,
        anchor,
    }
}

/// The anchor and offsets for a widget sent to a screen `width` by
/// `height`: the same anchor, and the same offsets where the whole widget
/// fits, else the nearest ones that keep it on the screen. One bigger than
/// the screen starts at its left or top edge.
pub(crate) fn on_screen(widget: &Cells, cell: f32, width: f32, height: f32) -> Spot {
    let (across, down) = factors(widget.anchor);
    let clamp = |offset: f32, factor: f32, size: f32, length: f32| {
        let room = size - length;
        let lowest = (-factor * room / cell).ceil();
        let highest = ((1. - factor) * room / cell).floor();
        lowest.max(highest.min(offset))
    };
    Spot {
        anchor: widget.anchor.to_owned(),
        x: clamp(widget.x, across, width, widget.width * cell) as i64,
        y: clamp(widget.y, down, height, widget.height * cell) as i64,
    }
}

/// To the nearest cell.
pub(crate) fn snap(value: f32, cell: f32) -> f32 {
    js_round(value / cell) * cell
}

/// Where a widget whose top-left corner is near `at` ends up once saved: on
/// the grid of whole cells counted from its anchor. That is the screen's
/// grid on the left and top, but counts from the far edge on the right and
/// bottom, and from the middle in between, when the screen isn't a whole
/// number of cells.
pub(crate) fn saved(at: Rect, cell: f32, width: f32, height: f32) -> Rect {
    let spot = place(at, cell, width, height);
    rect(
        &Cells {
            anchor: &spot.anchor,
            x: spot.x as f32,
            y: spot.y as f32,
            width: at.width / cell,
            height: at.height / cell,
        },
        cell,
        width,
        height,
    )
}

/// Whether a widget at `at` is saved at exactly that spot, across and down.
/// Offsets are whole cells from the anchor, so a spot only fits when it is
/// a whole number of cells from where its anchor puts the widget.
pub(crate) fn fits(at: Rect, cell: f32, width: f32, height: f32) -> [bool; 2] {
    let back = saved(at, cell, width, height);
    [(back.x - at.x).abs() < 0.5, (back.y - at.y).abs() < 0.5]
}

/// A rectangle's start, middle and end across (`axis` 0) or down (1).
pub(crate) fn lines(r: &Rect, axis: usize) -> [f32; 3] {
    if axis == 0 {
        [r.x, r.x + r.width / 2., r.x + r.width]
    } else {
        [r.y, r.y + r.height / 2., r.y + r.height]
    }
}

/// What a widget lines up with on one axis: the other widgets' edges and
/// middles, and the screen's middle.
fn targets(others: &[Rect], axis: usize, size: f32) -> Vec<f32> {
    let mut all = vec![size / 2.];
    for other in others {
        all.extend(lines(other, axis));
    }
    all
}

/// For a widget being moved: how far to shift it along `axis` so one of its
/// lines meets a target, the nearest within `reach` pixels that `ok` takes,
/// or `None`.
pub(crate) fn guide_shift(
    r: &Rect,
    axis: usize,
    others: &[Rect],
    size: f32,
    reach: f32,
    mut ok: impl FnMut(f32) -> bool,
) -> Option<f32> {
    let mut best: Option<f32> = None;
    for target in targets(others, axis, size) {
        for line in lines(r, axis) {
            let shift = target - line;
            if shift.abs() > reach || best.is_some_and(|best| shift.abs() >= best.abs()) {
                continue;
            }
            if ok(shift) {
                best = Some(shift);
            }
        }
    }
    best
}

/// For a widget being resized from its far corner, which keeps its start:
/// the length in whole cells that puts its end or middle on a target within
/// `reach` pixels of where the pointer has it, and that `ok` takes, or
/// `None`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn guide_length(
    start: f32,
    length: f32,
    others: &[Rect],
    axis: usize,
    size: f32,
    cell: f32,
    reach: f32,
    mut ok: impl FnMut(f32) -> bool,
) -> Option<f32> {
    let mut best = None;
    let mut distance = reach;
    for target in targets(others, axis, size) {
        // The end on the target, then the middle.
        let options = [
            (target - start, start + length - target),
            (2. * (target - start), start + length / 2. - target),
        ];
        for (candidate, off) in options {
            if off.abs() > distance
                || candidate <= 0.
                || (candidate / cell - js_round(candidate / cell)).abs() > 0.001
            {
                continue;
            }
            let whole = js_round(candidate / cell) * cell;
            if ok(whole) {
                best = Some(whole);
                distance = off.abs();
            }
        }
    }
    best
}

/// The guides to draw for a widget at `r`: a line for each of its edges and
/// middles that meets another widget's, from one to the other, and one
/// across the whole screen for its middle lines.
pub(crate) fn guides(r: &Rect, others: &[Rect], width: f32, height: f32) -> Vec<Guide> {
    let mut found = Vec::new();
    let meets = |a: f32, b: f32| (a - b).abs() < 0.5;
    for axis in [0, 1] {
        let size = if axis == 0 { width } else { height };
        for line in lines(r, axis) {
            if meets(line, size / 2.) {
                found.push(if axis == 0 {
                    Guide {
                        x: line,
                        y: 0.,
                        length: height,
                        axis,
                    }
                } else {
                    Guide {
                        x: 0.,
                        y: line,
                        length: width,
                        axis,
                    }
                });
            }
            for other in others {
                if !lines(other, axis).iter().any(|&theirs| meets(theirs, line)) {
                    continue;
                }
                if axis == 0 {
                    let top = r.y.min(other.y);
                    found.push(Guide {
                        x: line,
                        y: top,
                        length: (r.y + r.height).max(other.y + other.height) - top,
                        axis,
                    });
                } else {
                    let left = r.x.min(other.x);
                    found.push(Guide {
                        x: left,
                        y: line,
                        length: (r.x + r.width).max(other.x + other.width) - left,
                        axis,
                    });
                }
            }
        }
    }
    found
}

/// Brings a list of `(key, item)` rows in line with `keys`, keeping the rows
/// that stay, so their views keep running instead of being built again.
/// `make` builds a row for a new key.
pub(crate) fn sync<T>(
    rows: &mut Vec<(String, T)>,
    keys: &[String],
    mut make: impl FnMut(&str) -> T,
) {
    rows.retain(|(key, _)| keys.contains(key));
    for (index, key) in keys.iter().enumerate() {
        match rows[index..].iter().position(|(row, _)| row == key) {
            None => rows.insert(index, (key.clone(), make(key))),
            Some(0) => {}
            Some(found) => {
                let row = rows.remove(index + found);
                rows.insert(index, row);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Values worked out from Place.js by hand, on a 1600 by 1000 screen
    // with 16 pixel cells, the backend's place.rs fixture.
    const W: f32 = 1600.;
    const H: f32 = 1000.;
    const CELL: f32 = 16.;

    fn cells(anchor: &str, x: f32, y: f32, width: f32, height: f32) -> Cells<'_> {
        Cells {
            anchor,
            x,
            y,
            width,
            height,
        }
    }

    fn spot(anchor: &str, x: i64, y: i64) -> Spot {
        Spot {
            anchor: anchor.into(),
            x,
            y,
        }
    }

    #[test]
    fn factors_follow_the_anchor_name() {
        assert_eq!(factors("top-left"), (0., 0.));
        assert_eq!(factors("bottom-right"), (1., 1.));
        assert_eq!(factors("center"), (0.5, 0.5));
        assert_eq!(factors("top"), (0.5, 0.));
        assert_eq!(factors("right"), (1., 0.5));
    }

    #[test]
    fn rect_counts_from_the_anchor() {
        // 10 by 5 cells, two cells in from the bottom-right corner.
        let r = rect(&cells("bottom-right", -2., -2., 10., 5.), CELL, W, H);
        assert_eq!(r, Rect::new(1408., 888., 160., 80.));
        let r = rect(&cells("center", 1., -1., 14., 7.), CELL, W, H);
        // 0.5 * (1600 - 224) + 16 = 704; 0.5 * (1000 - 112) - 16 = 428.
        assert_eq!(r, Rect::new(704., 428., 224., 112.));
    }

    #[test]
    fn place_takes_the_third_the_middle_is_in() {
        let at = |x, y| Rect::new(x, y, 160., 80.);
        assert_eq!(place(at(32., 32.), CELL, W, H), spot("top-left", 2, 2));
        assert_eq!(
            place(at(1408., 888.), CELL, W, H),
            spot("bottom-right", -2, -2)
        );
        assert_eq!(place(at(720., 460.), CELL, W, H), spot("center", 0, 0));
        // Middle at 800, 120: the top third, the middle column.
        assert_eq!(place(at(720., 80.), CELL, W, H), spot("top", 0, 5));
        // Middle at 100, 500: the left, the middle row. (500 - 0.5 * 920)
        // / 16 = 2.5, which JavaScript rounds up.
        assert_eq!(place(at(20., 500.), CELL, W, H), spot("left", 1, 3));
    }

    #[test]
    fn halves_round_up_as_in_javascript() {
        assert_eq!(js_round(-2.5), -2.);
        assert_eq!(js_round(2.5), 3.);
        assert_eq!(js_round(-2.6), -3.);
        // (1400 - 1440) / 16 = -2.5 from the right: -2, not -3.
        assert_eq!(
            place(Rect::new(1400., 32., 160., 80.), CELL, W, H),
            spot("top-right", -2, 2)
        );
    }

    #[test]
    fn on_screen_keeps_what_fits() {
        // Fits on a smaller screen: unchanged.
        let w = cells("top-left", 2., 2., 14., 7.);
        assert_eq!(on_screen(&w, CELL, 1280., 720.), spot("top-left", 2, 2));
        // 80 cells from the left on a 1280 screen: at most (1280 - 224) / 16
        // = 66.
        let w = cells("top-left", 80., 2., 14., 7.);
        assert_eq!(on_screen(&w, CELL, 1280., 720.), spot("top-left", 66, 2));
        // From the right, too far left: at least ceil(-(1280 - 224) / 16) =
        // -66.
        let w = cells("bottom-right", -90., -2., 14., 7.);
        assert_eq!(
            on_screen(&w, CELL, 1280., 720.),
            spot("bottom-right", -66, -2)
        );
        // Centered, too far right: (0.5 * 1056) / 16 = 33.
        let w = cells("center", 40., 0., 14., 7.);
        assert_eq!(on_screen(&w, CELL, 1280., 720.), spot("center", 33, 0));
        // Wider than the screen: its left edge.
        let w = cells("top-left", 5., 0., 100., 7.);
        assert_eq!(on_screen(&w, CELL, 1280., 720.), spot("top-left", 0, 0));
    }

    #[test]
    fn snap_rounds_to_cells() {
        assert_eq!(snap(23., CELL), 16.);
        assert_eq!(snap(24., CELL), 32.);
        assert_eq!(snap(-8., CELL), 0.);
    }

    #[test]
    fn saved_lands_on_the_anchor_grid() {
        // A screen 1000 wide is 62.5 cells: from the right, the grid is
        // offset by half a cell. 1000 - 160 - 16 * 2 = 808.
        let at = Rect::new(805., 30., 160., 80.);
        let back = saved(at, CELL, 1000., H);
        assert_eq!(back, Rect::new(808., 32., 160., 80.));
        assert_eq!(fits(at, CELL, 1000., H), [false, false]);
        assert_eq!(fits(back, CELL, 1000., H), [true, true]);
    }

    #[test]
    fn lines_are_start_middle_end() {
        let r = Rect::new(10., 20., 100., 50.);
        assert_eq!(lines(&r, 0), [10., 60., 110.]);
        assert_eq!(lines(&r, 1), [20., 45., 70.]);
    }

    #[test]
    fn guide_shift_takes_the_nearest_line() {
        let other = Rect::new(100., 100., 100., 100.);
        // Its left edge 3 px right of the other's: shift -3.
        let r = Rect::new(103., 300., 50., 50.);
        assert_eq!(guide_shift(&r, 0, &[other], W, 6., |_| true), Some(-3.));
        // Refused: nothing else in reach.
        assert_eq!(guide_shift(&r, 0, &[other], W, 6., |_| false), None);
        // The screen's middle, 800: the middle line at 798 shifts by 2.
        let r = Rect::new(773., 300., 50., 50.);
        assert_eq!(guide_shift(&r, 0, &[], W, 6., |_| true), Some(2.));
        // Out of reach.
        let r = Rect::new(500., 300., 50., 50.);
        assert_eq!(guide_shift(&r, 0, &[other], W, 6., |_| true), None);
    }

    #[test]
    fn guide_length_snaps_ends_in_whole_cells() {
        // Another widget's right edge at 320; this one starts at 160 and the
        // pointer has it 158 long: the end on 320 is 160, ten cells.
        let other = Rect::new(0., 0., 320., 100.);
        let got = guide_length(160., 158., &[other], 0, W, CELL, 6., |_| true);
        assert_eq!(got, Some(160.));
        // The middle on the screen's middle, 800: from 480, 640 long.
        let got = guide_length(480., 642., &[], 0, W, CELL, 6., |_| true);
        assert_eq!(got, Some(640.));
        // Not a whole number of cells: none.
        let got = guide_length(100., 218., &[], 0, W, CELL, 6., |_| true);
        assert_eq!(got, None);
    }

    #[test]
    fn guides_join_matching_lines() {
        let other = Rect::new(100., 100., 100., 100.);
        let r = Rect::new(100., 300., 60., 50.);
        let found = guides(&r, &[other], W, H);
        // The left edges meet: one line down from 100 to 350.
        assert_eq!(
            found,
            vec![Guide {
                x: 100.,
                y: 100.,
                length: 250.,
                axis: 0
            }]
        );
        // On the screen's middle across: a line across the whole screen.
        let r = Rect::new(775., 600., 50., 50.);
        let found = guides(&r, &[], W, H);
        assert_eq!(
            found,
            vec![Guide {
                x: 800.,
                y: 0.,
                length: H,
                axis: 0
            }]
        );
    }

    #[test]
    fn sync_keeps_rows_and_follows_the_order() {
        let mut rows: Vec<(String, u32)> = Vec::new();
        let mut made = 0;
        let keys = |list: &[&str]| list.iter().map(|&key| key.to_owned()).collect::<Vec<_>>();
        sync(&mut rows, &keys(&["a", "b", "c"]), |_| {
            made += 1;
            made
        });
        assert_eq!(
            rows,
            vec![("a".into(), 1), ("b".into(), 2), ("c".into(), 3)]
        );
        sync(&mut rows, &keys(&["c", "a", "d"]), |_| {
            made += 1;
            made
        });
        assert_eq!(
            rows,
            vec![("c".into(), 3), ("a".into(), 1), ("d".into(), 4)]
        );
        sync(&mut rows, &[], |_| 0);
        assert!(rows.is_empty());
    }

    // The drawer's values (U19), worked from Place.js by hand on a
    // 1600x900 screen with JavaScript rounding.
    #[test]
    fn the_drawers_drops_match_place_js() {
        // Place.snap(23, 16) = 16; Place.snap(24, 16) = 32; Place.snap(-8, 16) = -0
        assert_eq!(snap(23., 16.), 16.);
        assert_eq!(snap(24., 16.), 32.);
        assert_eq!(snap(-8., 16.), 0.);
        let at = |x, y, w, h| place(Rect::new(x, y, w, h), 16., 1600., 900.);
        assert_eq!(at(10., 10., 100., 50.), spot("top-left", 1, 1));
        // Math.round(-2.5) is -2.
        assert_eq!(at(1400., 800., 160., 80.), spot("bottom-right", -2, -1));
        assert_eq!(at(720., 400., 160., 96.), spot("center", 0, 0));
        assert_eq!(at(700., 20., 160., 96.), spot("top", -1, 1));
    }
}
