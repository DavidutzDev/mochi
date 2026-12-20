//! Drawn shapes: `ExpressiveShape`, `IslandShape`, `Span` and `Bar`, and
//! the regions (`IslandRegion`, `PillRegion`, `SpanRegion`) the shell
//! windows give the compositor for input and blur.
//!
//! The geometry is the QML's, line for line, built as an [`Outline`]: a list
//! of absolute path commands that unit tests can read, and that turns into
//! a GPUI [`Path`] to fill or stroke. [`Outline::parse_svg`] reads the SVG
//! path syntax QML's `PathSvg` takes, for the drawn symbols.
//!
//! GPUI's divs can't rotate, so `ExpressiveShape`'s `angle` turns the
//! outline itself.

use std::f32::consts::PI;

use gpui::{
    App, BoxShadow, Bounds, Hsla, IntoElement, LineCap, LineJoin, ParentElement, Path,
    PathBuilder, PathStyle, Pixels, Point, RenderOnce, StrokeOptions, Styled, Window,
    canvas, div, point, px, size,
};

use crate::gradient::fallback;
use crate::theme::ActiveTheme as _;

// ---------------------------------------------------------------------------
// Outlines

/// One command of an [`Outline`], in absolute coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Segment {
    Move(Point<f32>),
    Line(Point<f32>),
    Quad {
        ctrl: Point<f32>,
        to: Point<f32>,
    },
    Cubic {
        ctrl_a: Point<f32>,
        ctrl_b: Point<f32>,
        to: Point<f32>,
    },
    /// An SVG elliptical arc. Radii of 0 draw a line, as in SVG.
    Arc {
        radii: Point<f32>,
        rotation: f32,
        large: bool,
        sweep: bool,
        to: Point<f32>,
    },
    Close,
}

/// A path as a list of commands, in the coordinates it was made in.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outline {
    pub segments: Vec<Segment>,
}

/// How to stroke an outline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stroke {
    pub width: f32,
    pub cap: LineCap,
    pub join: LineJoin,
}

impl Stroke {
    /// QML's `FlatCap` and `RoundJoin`, what the shapes' hairlines use.
    pub fn flat(width: f32) -> Self {
        Self {
            width,
            cap: LineCap::Butt,
            join: LineJoin::Round,
        }
    }

    /// Round caps and joins, as the symbols and the progress lines use.
    pub fn round(width: f32) -> Self {
        Self {
            width,
            cap: LineCap::Round,
            join: LineJoin::Round,
        }
    }
}

impl Outline {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.segments.is_empty()
    }

    pub fn move_to(&mut self, x: f32, y: f32) -> &mut Self {
        self.segments.push(Segment::Move(point(x, y)));
        self
    }

    pub fn line_to(&mut self, x: f32, y: f32) -> &mut Self {
        self.segments.push(Segment::Line(point(x, y)));
        self
    }

    /// A circular arc of radius `r` to `(x, y)`, like SVG's `A r r 0 0 sweep`.
    pub fn arc_to(&mut self, r: f32, large: bool, sweep: bool, x: f32, y: f32) -> &mut Self {
        self.segments.push(Segment::Arc {
            radii: point(r, r),
            rotation: 0.,
            large,
            sweep,
            to: point(x, y),
        });
        self
    }

    pub fn close(&mut self) -> &mut Self {
        self.segments.push(Segment::Close);
        self
    }

    /// Appends another outline's commands.
    pub fn extend(&mut self, other: &Outline) -> &mut Self {
        self.segments.extend_from_slice(&other.segments);
        self
    }

    /// Every point moved by `f`. Arcs keep their radii, which suits
    /// rotations and moves; scale with [`Outline::scaled`].
    fn map_points(&self, f: impl Fn(Point<f32>) -> Point<f32>, turn: f32) -> Outline {
        Outline {
            segments: self
                .segments
                .iter()
                .map(|segment| match *segment {
                    Segment::Move(p) => Segment::Move(f(p)),
                    Segment::Line(p) => Segment::Line(f(p)),
                    Segment::Quad { ctrl, to } => Segment::Quad {
                        ctrl: f(ctrl),
                        to: f(to),
                    },
                    Segment::Cubic { ctrl_a, ctrl_b, to } => Segment::Cubic {
                        ctrl_a: f(ctrl_a),
                        ctrl_b: f(ctrl_b),
                        to: f(to),
                    },
                    Segment::Arc {
                        radii,
                        rotation,
                        large,
                        sweep,
                        to,
                    } => Segment::Arc {
                        radii,
                        rotation: rotation + turn,
                        large,
                        sweep,
                        to: f(to),
                    },
                    Segment::Close => Segment::Close,
                })
                .collect(),
        }
    }

    /// Turned `degrees` clockwise around `center`, as QML's `rotation`.
    pub fn rotated(&self, degrees: f32, center: Point<f32>) -> Outline {
        if degrees == 0. {
            return self.clone();
        }
        let (sin, cos) = degrees.to_radians().sin_cos();
        self.map_points(
            |p| {
                let (dx, dy) = (p.x - center.x, p.y - center.y);
                point(
                    center.x + dx * cos - dy * sin,
                    center.y + dx * sin + dy * cos,
                )
            },
            degrees,
        )
    }

    /// Scaled by `factor` from the origin, then moved by `offset`.
    pub fn scaled(&self, factor: f32, offset: Point<f32>) -> Outline {
        let mut out = self.map_points(
            |p| point(p.x * factor + offset.x, p.y * factor + offset.y),
            0.,
        );
        for segment in &mut out.segments {
            if let Segment::Arc { radii, .. } = segment {
                *radii = point(radii.x * factor, radii.y * factor);
            }
        }
        out
    }

    fn build_into(&self, mut builder: PathBuilder, origin: Point<Pixels>) -> Option<Path> {
        if self.is_empty() {
            return None;
        }
        let at = |p: Point<f32>| point(origin.x + px(p.x), origin.y + px(p.y));
        let mut current = point(0., 0.);
        let mut start = point(0., 0.);
        let mut open = false;
        let mut drawn = false;
        for segment in &self.segments {
            // After a close, SVG goes on from the subpath's start.
            if !open && !matches!(segment, Segment::Move(_) | Segment::Close) {
                builder.move_to(at(current));
                start = current;
                open = true;
            }
            match *segment {
                Segment::Move(p) => {
                    builder.move_to(at(p));
                    current = p;
                    start = p;
                    open = true;
                }
                Segment::Line(p) => {
                    builder.line_to(at(p));
                    current = p;
                    drawn = true;
                }
                Segment::Quad { ctrl, to } => {
                    builder.curve_to(at(to), at(ctrl));
                    current = to;
                    drawn = true;
                }
                Segment::Cubic { ctrl_a, ctrl_b, to } => {
                    builder.cubic_bezier_to(at(to), at(ctrl_a), at(ctrl_b));
                    current = to;
                    drawn = true;
                }
                Segment::Arc {
                    radii,
                    rotation,
                    large,
                    sweep,
                    to,
                } => {
                    if (to.x - current.x).abs() < 1e-4 && (to.y - current.y).abs() < 1e-4 {
                        continue;
                    }
                    if radii.x.abs() < 1e-3 || radii.y.abs() < 1e-3 {
                        builder.line_to(at(to));
                    } else {
                        builder.arc_to(
                            point(px(radii.x.abs()), px(radii.y.abs())),
                            px(rotation),
                            large,
                            sweep,
                            at(to),
                        );
                    }
                    current = to;
                    drawn = true;
                }
                Segment::Close => {
                    if open {
                        builder.close();
                        current = start;
                        open = false;
                    }
                }
            }
        }
        if !drawn {
            return None;
        }
        builder.build().ok()
    }

    /// The outline filled, by the even-odd rule, with `origin` at its (0, 0).
    pub fn fill(&self, origin: Point<Pixels>) -> Option<Path> {
        self.build_into(PathBuilder::fill(), origin)
    }

    /// The outline stroked.
    pub fn stroke(&self, origin: Point<Pixels>, stroke: Stroke) -> Option<Path> {
        if stroke.width <= 0. {
            return None;
        }
        let builder = PathBuilder::fill().with_style(PathStyle::Stroke(StrokeOptions {
            line_width: stroke.width,
            line_cap: stroke.cap,
            line_join: stroke.join,
            ..Default::default()
        }));
        self.build_into(builder, origin)
    }

    /// Reads SVG path data, like `PathSvg.path`: every command, relative
    /// or absolute.
    pub fn parse_svg(data: &str) -> Result<Outline, String> {
        svg::parse(data)
    }
}

mod svg {
    use super::{Outline, Segment};
    use gpui::{Point, point};

    struct Reader<'a> {
        bytes: &'a [u8],
        at: usize,
    }

    impl Reader<'_> {
        fn skip(&mut self) {
            while self.at < self.bytes.len()
                && (self.bytes[self.at].is_ascii_whitespace() || self.bytes[self.at] == b',')
            {
                self.at += 1;
            }
        }

        fn command(&mut self) -> Option<u8> {
            self.skip();
            let byte = *self.bytes.get(self.at)?;
            if byte.is_ascii_alphabetic() && byte != b'e' && byte != b'E' {
                self.at += 1;
                Some(byte)
            } else {
                None
            }
        }

        fn has_number(&mut self) -> bool {
            self.skip();
            matches!(self.bytes.get(self.at), Some(b) if b.is_ascii_digit() || *b == b'-' || *b == b'+' || *b == b'.')
        }

        fn number(&mut self) -> Result<f32, String> {
            self.skip();
            let start = self.at;
            let bytes = self.bytes;
            let mut i = self.at;
            if i < bytes.len() && (bytes[i] == b'-' || bytes[i] == b'+') {
                i += 1;
            }
            let mut dot = false;
            while i < bytes.len() && (bytes[i].is_ascii_digit() || (bytes[i] == b'.' && !dot)) {
                dot |= bytes[i] == b'.';
                i += 1;
            }
            if i < bytes.len() && (bytes[i] == b'e' || bytes[i] == b'E') {
                let mut j = i + 1;
                if j < bytes.len() && (bytes[j] == b'-' || bytes[j] == b'+') {
                    j += 1;
                }
                if j < bytes.len() && bytes[j].is_ascii_digit() {
                    i = j;
                    while i < bytes.len() && bytes[i].is_ascii_digit() {
                        i += 1;
                    }
                }
            }
            let text = std::str::from_utf8(&bytes[start..i]).map_err(|e| e.to_string())?;
            let value = text
                .parse::<f32>()
                .map_err(|_| format!("expected a number at {start}"))?;
            self.at = i;
            Ok(value)
        }

        /// An arc's flag: one `0` or `1`, which may touch what follows.
        fn flag(&mut self) -> Result<bool, String> {
            self.skip();
            match self.bytes.get(self.at) {
                Some(b'0') => {
                    self.at += 1;
                    Ok(false)
                }
                Some(b'1') => {
                    self.at += 1;
                    Ok(true)
                }
                _ => Err(format!("expected an arc flag at {}", self.at)),
            }
        }
    }

    pub(super) fn parse(data: &str) -> Result<Outline, String> {
        let mut reader = Reader {
            bytes: data.as_bytes(),
            at: 0,
        };
        let mut out = Outline::new();
        let mut current: Point<f32> = point(0., 0.);
        let mut start: Point<f32> = point(0., 0.);
        // The last curve's second control point, for S and T.
        let mut last_cubic: Option<Point<f32>> = None;
        let mut last_quad: Option<Point<f32>> = None;
        let mut command: Option<u8> = None;
        loop {
            let next = match reader.command() {
                Some(c) => c,
                None => {
                    reader.skip();
                    if reader.at >= reader.bytes.len() {
                        break;
                    }
                    // Numbers repeat the last command; after a move, as lines.
                    match command {
                        Some(b'M') => b'L',
                        Some(b'm') => b'l',
                        Some(c) if c != b'Z' && c != b'z' => c,
                        _ => return Err(format!("expected a command at {}", reader.at)),
                    }
                }
            };
            command = Some(next);
            let relative = next.is_ascii_lowercase();
            let base = if relative { current } else { point(0., 0.) };
            let pair = |reader: &mut Reader| -> Result<Point<f32>, String> {
                let x = reader.number()?;
                let y = reader.number()?;
                Ok(point(base.x + x, base.y + y))
            };
            let mut cubic = None;
            let mut quad = None;
            match next.to_ascii_uppercase() {
                b'M' => {
                    let p = pair(&mut reader)?;
                    out.segments.push(Segment::Move(p));
                    current = p;
                    start = p;
                }
                b'L' => {
                    let p = pair(&mut reader)?;
                    out.segments.push(Segment::Line(p));
                    current = p;
                }
                b'H' => {
                    let x = reader.number()? + if relative { current.x } else { 0. };
                    current = point(x, current.y);
                    out.segments.push(Segment::Line(current));
                }
                b'V' => {
                    let y = reader.number()? + if relative { current.y } else { 0. };
                    current = point(current.x, y);
                    out.segments.push(Segment::Line(current));
                }
                b'C' => {
                    let ctrl_a = pair(&mut reader)?;
                    let ctrl_b = pair(&mut reader)?;
                    let to = pair(&mut reader)?;
                    out.segments.push(Segment::Cubic { ctrl_a, ctrl_b, to });
                    cubic = Some(ctrl_b);
                    current = to;
                }
                b'S' => {
                    let ctrl_a = match last_cubic {
                        Some(c) => point(2. * current.x - c.x, 2. * current.y - c.y),
                        None => current,
                    };
                    let ctrl_b = pair(&mut reader)?;
                    let to = pair(&mut reader)?;
                    out.segments.push(Segment::Cubic { ctrl_a, ctrl_b, to });
                    cubic = Some(ctrl_b);
                    current = to;
                }
                b'Q' => {
                    let ctrl = pair(&mut reader)?;
                    let to = pair(&mut reader)?;
                    out.segments.push(Segment::Quad { ctrl, to });
                    quad = Some(ctrl);
                    current = to;
                }
                b'T' => {
                    let ctrl = match last_quad {
                        Some(c) => point(2. * current.x - c.x, 2. * current.y - c.y),
                        None => current,
                    };
                    let to = pair(&mut reader)?;
                    out.segments.push(Segment::Quad { ctrl, to });
                    quad = Some(ctrl);
                    current = to;
                }
                b'A' => {
                    let rx = reader.number()?;
                    let ry = reader.number()?;
                    let rotation = reader.number()?;
                    let large = reader.flag()?;
                    let sweep = reader.flag()?;
                    let to = pair(&mut reader)?;
                    out.segments.push(Segment::Arc {
                        radii: point(rx, ry),
                        rotation,
                        large,
                        sweep,
                        to,
                    });
                    current = to;
                }
                b'Z' => {
                    out.segments.push(Segment::Close);
                    current = start;
                }
                _ => return Err(format!("unknown command {}", next as char)),
            }
            last_cubic = cubic;
            last_quad = quad;
            // A close takes no numbers; anything after it needs a command.
            if next == b'Z' || next == b'z' {
                command = None;
            } else if !reader.has_number() {
                continue;
            }
        }
        Ok(out)
    }
}

// ---------------------------------------------------------------------------
// ExpressiveShape

/// The shapes `ExpressiveShape` draws.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ShapeKind {
    Circle,
    Pentagon,
    #[default]
    Cookie,
    Clover,
    Burst,
    Hexagon,
    Octagon,
    Squircle,
    Pill,
}

impl ShapeKind {
    pub const ALL: [ShapeKind; 9] = [
        ShapeKind::Circle,
        ShapeKind::Pentagon,
        ShapeKind::Cookie,
        ShapeKind::Clover,
        ShapeKind::Burst,
        ShapeKind::Hexagon,
        ShapeKind::Octagon,
        ShapeKind::Squircle,
        ShapeKind::Pill,
    ];

    /// The QML name, like `"cookie"`; unknown names are a cookie.
    pub fn parse(name: &str) -> ShapeKind {
        match name {
            "circle" => ShapeKind::Circle,
            "pentagon" => ShapeKind::Pentagon,
            "clover" => ShapeKind::Clover,
            "burst" => ShapeKind::Burst,
            "hexagon" => ShapeKind::Hexagon,
            "octagon" => ShapeKind::Octagon,
            "squircle" => ShapeKind::Squircle,
            "pill" => ShapeKind::Pill,
            _ => ShapeKind::Cookie,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            ShapeKind::Circle => "circle",
            ShapeKind::Pentagon => "pentagon",
            ShapeKind::Cookie => "cookie",
            ShapeKind::Clover => "clover",
            ShapeKind::Burst => "burst",
            ShapeKind::Hexagon => "hexagon",
            ShapeKind::Octagon => "octagon",
            ShapeKind::Squircle => "squircle",
            ShapeKind::Pill => "pill",
        }
    }

    /// How many lobes a cookie has, or points a burst, by default.
    pub fn default_lobes(self) -> u32 {
        if self == ShapeKind::Burst { 12 } else { 9 }
    }

    /// How far a lobe's edge dips between lobes, as a share of the radius.
    fn depth(self) -> f32 {
        match self {
            ShapeKind::Clover => 0.24,
            ShapeKind::Burst => 0.14,
            _ => 0.08,
        }
    }

    /// The share of the side the room inside takes, across and down.
    fn room_share(self) -> (f32, f32) {
        match self {
            ShapeKind::Circle => (0.7, 0.7),
            ShapeKind::Pentagon => (0.6, 0.52),
            ShapeKind::Cookie => (0.66, 0.66),
            ShapeKind::Clover => (0.56, 0.56),
            ShapeKind::Burst => (0.6, 0.6),
            ShapeKind::Hexagon => (0.72, 0.6),
            ShapeKind::Octagon => (0.74, 0.74),
            ShapeKind::Squircle => (0.8, 0.8),
            ShapeKind::Pill => (0.6, 0.6),
        }
    }
}

/// `|value|` from 0 to 1 with its sharp bottom rounded off, so the dip
/// between two lobes is a soft notch instead of a point.
fn soft(value: f32) -> f32 {
    let round = 0.03f32;
    let low = round.sqrt();
    ((value * value + round).sqrt() - low) / ((1. + round).sqrt() - low)
}

/// `ExpressiveShape`'s geometry in a `width` by `height` box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Expressive {
    pub kind: ShapeKind,
    pub lobes: u32,
    pub width: f32,
    pub height: f32,
}

impl Expressive {
    pub fn new(kind: ShapeKind, width: f32, height: f32) -> Self {
        Self {
            kind,
            lobes: kind.default_lobes(),
            width,
            height,
        }
    }

    pub fn side(&self) -> f32 {
        self.width.min(self.height)
    }

    /// A pill's height.
    pub fn pill_height(&self) -> f32 {
        self.height.min(self.width * 0.62)
    }

    /// The box in the middle where what's put inside fits.
    pub fn room(&self) -> (f32, f32) {
        if self.kind == ShapeKind::Pill {
            let pill = self.pill_height();
            return (self.width - pill * 0.4, pill * 0.72);
        }
        let (w, h) = self.kind.room_share();
        (self.side() * w, self.side() * h)
    }

    /// The shape's radius at an angle from the top, with 1 at the tips.
    fn radius(&self, angle: f32) -> f32 {
        let depth = self.kind.depth();
        let lobes = self.lobes as f32;
        match self.kind {
            ShapeKind::Clover => 1. - depth * (1. - soft((angle * 2.).cos())),
            ShapeKind::Burst => 1. - depth * soft((angle * lobes / 2.).sin()),
            ShapeKind::Cookie => 1. - depth * (1. - soft((angle * lobes / 2.).cos())),
            ShapeKind::Squircle => {
                (angle.sin().abs().powi(4) + angle.cos().abs().powi(4)).powf(-0.25)
            }
            _ => 1.,
        }
    }

    fn around(&self) -> Outline {
        let side = self.side();
        let r = side / 2.;
        let (cx, cy) = (self.width / 2., self.height / 2.);
        // Points about every 3 pixels of the outline, and at least 8 a lobe.
        let steps = ((PI * side / 3.).round() as u32)
            .max(self.lobes * 8)
            .clamp(3, 360);
        let mut out = Outline::new();
        for i in 0..steps {
            let angle = i as f32 / steps as f32 * 2. * PI;
            let at = r * self.radius(angle);
            let (x, y) = (cx + at * angle.sin(), cy - at * angle.cos());
            if i == 0 {
                out.move_to(x, y);
            } else {
                out.line_to(x, y);
            }
        }
        out.close();
        out
    }

    /// A regular polygon with round corners, pointing up, or with a flat
    /// side up when `flat`, scaled to fill the square.
    fn polygon(&self, sides: u32, rounding: f32, flat: bool) -> Outline {
        let n = sides as f32;
        let corners: Vec<(f32, f32)> = (0..sides)
            .map(|i| {
                let angle = -PI / 2. + if flat { PI / n } else { 0. } + i as f32 * 2. * PI / n;
                (angle.cos(), angle.sin())
            })
            .collect();
        let half = PI / 2. - PI / n;
        let along = rounding / half.tan();
        let inward = rounding / half.sin();
        let toward = |from: (f32, f32), to: (f32, f32), by: f32| {
            let (dx, dy) = (to.0 - from.0, to.1 - from.1);
            let length = dx.hypot(dy);
            (from.0 + dx / length * by, from.1 + dy / length * by)
        };
        let (mut left, mut right, mut top, mut bottom) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for &corner in &corners {
            let center = toward(corner, (0., 0.), inward);
            left = left.min(center.0 - rounding);
            right = right.max(center.0 + rounding);
            top = top.min(center.1 - rounding);
            bottom = bottom.max(center.1 + rounding);
        }
        let scale = self.side() / (right - left).max(bottom - top);
        let ox = self.width / 2. - (left + right) / 2. * scale;
        let oy = self.height / 2. - (top + bottom) / 2. * scale;
        let place = |p: (f32, f32)| (ox + p.0 * scale, oy + p.1 * scale);
        let r = rounding * scale;
        let count = corners.len();
        let mut out = Outline::new();
        for i in 0..=count {
            let corner = corners[i % count];
            let before = corners[(i + count - 1) % count];
            let after = corners[(i + 1) % count];
            if i > 0 {
                let a = place(toward(corner, before, along));
                let b = place(toward(corner, after, along));
                out.line_to(a.0, a.1);
                out.arc_to(r, false, true, b.0, b.1);
            } else {
                let b = place(toward(corner, after, along));
                out.move_to(b.0, b.1);
            }
        }
        out.close();
        out
    }

    /// The outline, upright.
    pub fn outline(&self) -> Outline {
        let (w, h) = (self.width, self.height);
        if self.side() <= 0. {
            return Outline::new();
        }
        match self.kind {
            ShapeKind::Pentagon => self.polygon(5, 0.3, false),
            ShapeKind::Hexagon => self.polygon(6, 0.24, true),
            ShapeKind::Octagon => self.polygon(8, 0.18, true),
            ShapeKind::Pill => {
                let r = self.pill_height() / 2.;
                let (top, bottom) = (h / 2. - r, h / 2. + r);
                let mut out = Outline::new();
                out.move_to(r, top)
                    .line_to(w - r, top)
                    .arc_to(r, false, true, w - r, bottom)
                    .line_to(r, bottom)
                    .arc_to(r, false, true, r, top)
                    .close();
                out
            }
            ShapeKind::Circle => {
                let r = self.side() / 2.;
                let mut out = Outline::new();
                out.move_to(w / 2. - r, h / 2.)
                    .arc_to(r, true, true, w / 2. + r, h / 2.)
                    .arc_to(r, true, true, w / 2. - r, h / 2.)
                    .close();
                out
            }
            _ => self.around(),
        }
    }
}

/// A filled shape to set one thing apart, like today's date on a calendar
/// (`ExpressiveShape.qml`). What's put inside sits centered on top, upright
/// whatever the `angle`; [`Expressive::room`] says how much fits.
#[derive(IntoElement)]
pub struct ExpressiveShape {
    kind: ShapeKind,
    lobes: Option<u32>,
    size: Option<(f32, f32)>,
    color: Option<Hsla>,
    angle: f32,
    children: Vec<gpui::AnyElement>,
}

/// An `ExpressiveShape` of `kind`, 40 px square unless sized.
pub fn expressive_shape(kind: ShapeKind) -> ExpressiveShape {
    ExpressiveShape {
        kind,
        lobes: None,
        size: Some((40., 40.)),
        color: None,
        angle: 0.,
        children: Vec::new(),
    }
}

impl ExpressiveShape {
    /// A square of `side` pixels.
    pub fn size(mut self, side: f32) -> Self {
        self.size = Some((side, side));
        self
    }

    /// Its own box, for a pill or a shape that sits off-center.
    pub fn box_size(mut self, width: f32, height: f32) -> Self {
        self.size = Some((width, height));
        self
    }

    /// Fills its parent instead of having a size of its own.
    pub fn fill(mut self) -> Self {
        self.size = None;
        self
    }

    pub fn color(mut self, color: impl Into<Hsla>) -> Self {
        self.color = Some(color.into());
        self
    }

    pub fn lobes(mut self, lobes: u32) -> Self {
        self.lobes = Some(lobes);
        self
    }

    /// Degrees the shape turns clockwise.
    pub fn angle(mut self, degrees: f32) -> Self {
        self.angle = degrees;
        self
    }
}

impl std::fmt::Debug for ExpressiveShape {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExpressiveShape")
            .field("kind", &self.kind)
            .field("size", &self.size)
            .field("angle", &self.angle)
            .finish_non_exhaustive()
    }
}

impl ParentElement for ExpressiveShape {
    fn extend(&mut self, elements: impl IntoIterator<Item = gpui::AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for ExpressiveShape {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let color = self.color.unwrap_or(cx.theme().accent);
        let (kind, lobes, angle) = (self.kind, self.lobes, self.angle);
        let shape = canvas(
            move |bounds, _, _| {
                let mut geometry =
                    Expressive::new(kind, bounds.size.width.into(), bounds.size.height.into());
                if let Some(lobes) = lobes {
                    geometry.lobes = lobes.max(1);
                }
                let center = point(geometry.width / 2., geometry.height / 2.);
                geometry.outline().rotated(angle, center).fill(bounds.origin)
            },
            move |_, path, window, _| {
                if let Some(path) = path {
                    window.paint_path(path, color);
                }
            },
        )
        .absolute()
        .inset_0()
        .size_full();
        let base = div().relative().flex().items_center().justify_center();
        let base = match self.size {
            Some((w, h)) => base.w(px(w)).h(px(h)).flex_none(),
            None => base.size_full(),
        };
        base.child(shape).children(self.children)
    }
}

// ---------------------------------------------------------------------------
// IslandShape

/// Corner radii, clockwise from the top left.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Corners {
    pub top_left: f32,
    pub top_right: f32,
    pub bottom_right: f32,
    pub bottom_left: f32,
}

impl Corners {
    pub fn all(radius: f32) -> Self {
        Self {
            top_left: radius,
            top_right: radius,
            bottom_right: radius,
            bottom_left: radius,
        }
    }

    /// Every radius `by` smaller, never below 0.
    pub fn inset(self, by: f32) -> Self {
        Self {
            top_left: (self.top_left - by).max(0.),
            top_right: (self.top_right - by).max(0.),
            bottom_right: (self.bottom_right - by).max(0.),
            bottom_left: (self.bottom_left - by).max(0.),
        }
    }
}

/// An ear: a concave corner that flares into an edge, as the square it
/// fills with the circle around (`cx`, `cy`) cut out of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ear {
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub cx: f32,
    pub cy: f32,
}

impl Ear {
    /// Rectangles inside the ear, a staircase under its curve, for a blur
    /// region, moved by `offset`. Compositors take rectangles, not this
    /// curve; staying inside keeps a light line from showing past it.
    pub fn rects(&self, offset: Point<f32>, steps: u32) -> Vec<Bounds<Pixels>> {
        let steps = steps.max(1);
        let strip = self.size / steps as f32;
        let r = self.size;
        // The circle's center is at one of the square's corners.
        let center_top = (self.cy - self.y).abs() < (self.cy - (self.y + self.size)).abs();
        (0..steps)
            .filter_map(|i| {
                let x0 = self.x + strip * i as f32;
                let x1 = x0 + strip;
                // The strip's side nearest the center: the circle reaches
                // furthest there.
                let near = if (x0 - self.cx).abs() < (x1 - self.cx).abs() {
                    x0
                } else {
                    x1
                };
                let dx = (near - self.cx).abs().min(r);
                let reach = (r * r - dx * dx).sqrt();
                let (top, bottom) = if center_top {
                    (self.cy + reach, self.y + self.size)
                } else {
                    (self.y, self.cy - reach)
                };
                (bottom - top > 0.5).then(|| {
                    Bounds::new(
                        point(px(x0 + offset.x), px(top + offset.y)),
                        size(px(strip), px(bottom - top)),
                    )
                })
            })
            .collect()
    }
}

/// A rounded rectangle with one radius per corner, in window coordinates:
/// what QML's `Region` with radii is, for an input mask or a blur region.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Region {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub corners: Corners,
}

impl Region {
    /// Rounded as QML's regions are, `inset` pixels inside the outline.
    pub fn new(x: f32, y: f32, width: f32, height: f32, corners: Corners, inset: f32) -> Self {
        Self {
            x: x.round() + inset,
            y: y.round() + inset,
            width: (width.round() - inset * 2.).max(0.),
            height: (height.round() - inset * 2.).max(0.),
            corners: corners.inset(inset),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.width < 0.5 || self.height < 0.5
    }

    pub fn bounds(&self) -> Bounds<Pixels> {
        Bounds::new(
            point(px(self.x), px(self.y)),
            size(px(self.width), px(self.height)),
        )
    }

    /// The region as rounded rectangles with one radius each, for
    /// `Window::set_blur_region`: one square per corner with that corner's
    /// radius, the strips between them and the middle. Together they cover
    /// the rounded shape exactly while each radius is at most half a side.
    pub fn rounded_rects(&self) -> Vec<(Bounds<Pixels>, Pixels)> {
        if self.is_empty() {
            return Vec::new();
        }
        let Corners {
            top_left: tl,
            top_right: tr,
            bottom_right: br,
            bottom_left: bl,
        } = self.corners;
        let (x, y, w, h) = (self.x, self.y, self.width, self.height);
        if tl == tr && tr == br && br == bl {
            return vec![(self.bounds(), px(tl))];
        }
        let rect = |x: f32, y: f32, w: f32, h: f32, r: f32| {
            (w > 0.01 && h > 0.01).then(|| {
                (
                    Bounds::new(point(px(x), px(y)), size(px(w), px(h))),
                    px(r),
                )
            })
        };
        let left = tl.max(bl);
        let right = tr.max(br);
        let top = tl.max(tr);
        let bottom = bl.max(br);
        [
            rect(x, y, tl * 2., tl * 2., tl),
            rect(x + w - tr * 2., y, tr * 2., tr * 2., tr),
            rect(x + w - br * 2., y + h - br * 2., br * 2., br * 2., br),
            rect(x, y + h - bl * 2., bl * 2., bl * 2., bl),
            // The strips along each side, between its corners.
            rect(x + tl, y, w - tl - tr, top, 0.),
            rect(x + bl, y + h - bottom, w - bl - br, bottom, 0.),
            rect(x, y + tl, left, h - tl - bl, 0.),
            rect(x + w - right, y + tr, right, h - tr - br, 0.),
            // The middle.
            rect(x + left, y + top, w - left - right, h - top - bottom, 0.),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}

/// The island's outline (`IslandShape.qml`): one path that morphs between a
/// floating pill and a notch attached to the screen edge, worked out with
/// the edge at the top and the attached side on the left, then mirrored by
/// `flip_x` and `flip_y`. Ears sit outside the box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IslandGeometry {
    pub width: f32,
    pub height: f32,
    /// Radius of the free corners.
    pub radius: f32,
    /// 0 floating, 1 touching the edge; values between morph.
    pub attached: f32,
    /// 0 or 1: also touching the side edge, in a corner.
    pub side_attached: f32,
    pub ear_radius: f32,
    pub flip_x: bool,
    pub flip_y: bool,
}

impl IslandGeometry {
    pub fn new(width: f32, height: f32, radius: f32) -> Self {
        Self {
            width,
            height,
            radius,
            attached: 0.,
            side_attached: 0.,
            ear_radius: 0.,
            flip_x: false,
            flip_y: false,
        }
    }

    fn edge_ear(&self) -> f32 {
        self.ear_radius.min((self.height - self.radius).max(0.)) * self.attached
    }

    fn side_ear(&self) -> f32 {
        self.ear_radius.min((self.width - self.radius).max(0.)) * self.side_attached
    }

    fn top_left(&self) -> f32 {
        self.radius * (1. - self.attached)
    }
    fn top_right(&self) -> f32 {
        self.radius * (1. - self.attached)
    }
    fn bottom_right(&self) -> f32 {
        self.radius
    }
    fn bottom_left(&self) -> f32 {
        self.radius * (1. - self.side_attached)
    }
    fn left_ear(&self) -> f32 {
        self.edge_ear() * (1. - self.side_attached)
    }
    fn right_ear(&self) -> f32 {
        self.edge_ear()
    }
    fn down_ear(&self) -> f32 {
        self.side_ear()
    }

    /// Corner radii as drawn, after the flips.
    pub fn corners(&self) -> Corners {
        let at = |top: bool, left: bool| match (top, left) {
            (true, true) => self.top_left(),
            (true, false) => self.top_right(),
            (false, false) => self.bottom_right(),
            (false, true) => self.bottom_left(),
        };
        Corners {
            top_left: at(!self.flip_y, !self.flip_x),
            top_right: at(!self.flip_y, self.flip_x),
            bottom_right: at(self.flip_y, self.flip_x),
            bottom_left: at(self.flip_y, !self.flip_x),
        }
    }

    /// Each ear as the square it fills, in the island's coordinates.
    pub fn ears(&self) -> Vec<Ear> {
        let (w, h) = (self.width, self.height);
        let (le, re, de) = (self.left_ear(), self.right_ear(), self.down_ear());
        let ear = |x: f32, y: f32, size: f32, cx: f32, cy: f32| Ear {
            x: if self.flip_x { w - x - size } else { x },
            y: if self.flip_y { h - y - size } else { y },
            size,
            cx: if self.flip_x { w - cx } else { cx },
            cy: if self.flip_y { h - cy } else { cy },
        };
        [
            ear(-le, 0., le, -le, le),
            ear(w, 0., re, w + re, re),
            ear(0., h, de, de, h + de),
        ]
        .into_iter()
        .filter(|ear| ear.size > 0.5)
        .collect()
    }

    fn point(&self, x: f32, y: f32) -> (f32, f32) {
        (
            if self.flip_x { self.width - x } else { x },
            if self.flip_y { self.height - y } else { y },
        )
    }

    /// Mirroring one axis reverses the direction of every arc.
    fn arc(&self, out: &mut Outline, r: f32, convex: bool, x: f32, y: f32) {
        let sweep = convex != (self.flip_x != self.flip_y);
        let (px_, py_) = self.point(x, y);
        out.arc_to(r, false, sweep, px_, py_);
    }

    fn walk(&self, border: bool) -> Outline {
        let (w, h) = (self.width, self.height);
        let (tl, tr, br, bl) = (
            self.top_left(),
            self.top_right(),
            self.bottom_right(),
            self.bottom_left(),
        );
        let (le, re, de) = (self.left_ear(), self.right_ear(), self.down_ear());
        let along_top_gap = border && self.edge_ear() > 0.;
        let along_side_gap = border && self.side_ear() > 0.;
        let mut out = Outline::new();
        let goto = |out: &mut Outline, gap: bool, p: (f32, f32)| {
            if gap {
                out.move_to(p.0, p.1);
            } else {
                out.line_to(p.0, p.1);
            }
        };
        let start = if le > 0. {
            self.point(-le, 0.)
        } else {
            self.point(tl, 0.)
        };
        out.move_to(start.0, start.1);

        if re > 0. {
            goto(&mut out, along_top_gap, self.point(w + re, 0.));
            self.arc(&mut out, re, false, w, re);
        } else {
            goto(&mut out, false, self.point(w - tr, 0.));
            self.arc(&mut out, tr, true, w, tr);
        }

        goto(&mut out, false, self.point(w, h - br));
        self.arc(&mut out, br, true, w - br, h);

        if de > 0. {
            goto(&mut out, false, self.point(de, h));
            self.arc(&mut out, de, false, 0., h + de);
        } else {
            goto(&mut out, false, self.point(bl, h));
            self.arc(&mut out, bl, true, 0., h - bl);
        }

        if le > 0. {
            goto(&mut out, along_side_gap, self.point(0., le));
            self.arc(&mut out, le, false, -le, 0.);
        } else {
            goto(&mut out, along_side_gap, self.point(0., tl));
            self.arc(&mut out, tl, true, tl, 0.);
        }

        if !border || (self.edge_ear() <= 0. && self.side_ear() <= 0.) {
            out.close();
        }
        out
    }

    /// The outline to fill.
    pub fn outline(&self) -> Outline {
        self.walk(false)
    }

    /// The outline for the hairline, with the edges that touch the screen
    /// left out.
    pub fn border_outline(&self) -> Outline {
        self.walk(true)
    }

    /// The island's region, `inset` pixels in, at `(x, y)` in the window.
    pub fn region(&self, x: f32, y: f32, inset: f32) -> Region {
        Region::new(x, y, self.width, self.height, self.corners(), inset)
    }
}

/// Paints the island's outline (`IslandShape.qml`) over its parent's box,
/// ears included, which reach outside it.
#[derive(Debug, IntoElement)]
pub struct IslandShape {
    geometry: IslandGeometry,
    color: Hsla,
    border: Hsla,
}

/// The island's outline. Width and height come from the parent's box when
/// painted; the ones in `geometry` are ignored.
pub fn island_shape(geometry: IslandGeometry) -> IslandShape {
    IslandShape {
        geometry,
        color: fallback::background(),
        border: gpui::transparent_black(),
    }
}

impl IslandShape {
    pub fn color(mut self, color: impl Into<Hsla>) -> Self {
        self.color = color.into();
        self
    }

    /// A hairline along the outline, except where it touches the screen.
    pub fn border(mut self, color: impl Into<Hsla>) -> Self {
        self.border = color.into();
        self
    }
}

impl RenderOnce for IslandShape {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let (mut geometry, color, border) = (self.geometry, self.color, self.border);
        canvas(
            move |bounds, _, _| {
                geometry.width = bounds.size.width.into();
                geometry.height = bounds.size.height.into();
                let fill = geometry.outline().fill(bounds.origin);
                let line = (border.a > 0.)
                    .then(|| {
                        geometry
                            .border_outline()
                            .stroke(bounds.origin, Stroke::flat(1.))
                    })
                    .flatten();
                (fill, line)
            },
            move |_, (fill, line), window, _| {
                if let Some(fill) = fill {
                    window.paint_path(fill, color);
                }
                if let Some(line) = line {
                    window.paint_path(line, border);
                }
            },
        )
        .absolute()
        .inset_0()
        .size_full()
    }
}

// ---------------------------------------------------------------------------
// Span and Bar

/// The island as `Span` and `Bar` see it, in window coordinates.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct IslandBox {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub radius: f32,
    pub shown: bool,
}

/// `Span.qml`: one shape around a run of merged bubbles, and the island
/// when it joins them. A strip as tall as the idle island from `start` to
/// `end`, with the island hanging past it where it grows. Worked out with
/// the edge at the top; `flip_y` mirrors it to the bottom of a window
/// `window_height` tall.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpanGeometry {
    pub start: f32,
    pub end: f32,
    /// The strip's side toward the edge, from the edge: the margin.
    pub strip_near: f32,
    pub thickness: f32,
    pub island: Option<IslandBox>,
    pub attached: f32,
    /// 0 or 1: an end touching the screen's side, in notch mode.
    pub left_side: f32,
    pub right_side: f32,
    pub flip_y: bool,
    pub ear_radius: f32,
    pub max_radius: f32,
    pub window_height: f32,
}

impl Default for SpanGeometry {
    fn default() -> Self {
        Self {
            start: 0.,
            end: 0.,
            strip_near: 0.,
            thickness: 34.,
            island: None,
            attached: 0.,
            left_side: 0.,
            right_side: 0.,
            flip_y: false,
            ear_radius: 10.,
            max_radius: 34.,
            window_height: 0.,
        }
    }
}

impl SpanGeometry {
    pub fn width(&self) -> f32 {
        self.end - self.start
    }
    pub fn is_empty(&self) -> bool {
        self.width() < 0.5
    }
    pub fn strip_far(&self) -> f32 {
        self.strip_near + self.thickness
    }
    pub fn r(&self) -> f32 {
        (self.thickness / 2.).min(self.max_radius)
    }
    fn island(&self) -> Option<IslandBox> {
        self.island.filter(|island| island.shown)
    }
    fn island_start(&self) -> f32 {
        self.island().map_or(0., |i| i.x)
    }
    fn island_end(&self) -> f32 {
        self.island().map_or(0., |i| i.x + i.width)
    }
    fn island_far(&self) -> f32 {
        match self.island() {
            None => self.strip_far(),
            Some(i) if self.flip_y => self.window_height - i.y,
            Some(i) => i.y + i.height,
        }
    }
    /// How far the island hangs past the strip.
    pub fn hang(&self) -> f32 {
        if self.island().is_some() {
            (self.island_far() - self.strip_far()).max(0.)
        } else {
            0.
        }
    }
    pub fn hanging(&self) -> bool {
        self.hang() > 0.5
    }
    fn island_at_start(&self) -> bool {
        self.island().is_some() && self.island_start() <= self.start + 0.5
    }
    fn island_at_end(&self) -> bool {
        self.island().is_some() && self.island_end() >= self.end - 0.5
    }
    fn island_radius(&self) -> f32 {
        self.island().map_or(0., |i| i.radius)
    }
    fn edge_ear(&self) -> f32 {
        self.ear_radius
            .min((self.thickness - self.r()).max(0.))
            * self.attached
    }
    /// The radius of the strip's corners along the edge.
    pub fn edge_corner(&self) -> f32 {
        self.r() * (1. - self.attached)
    }
    fn left_ear(&self) -> f32 {
        self.edge_ear() * (1. - self.left_side)
    }
    fn right_ear(&self) -> f32 {
        self.edge_ear() * (1. - self.right_side)
    }
    fn left_down(&self) -> f32 {
        self.ear_radius * self.left_side
    }
    fn right_down(&self) -> f32 {
        self.ear_radius * self.right_side
    }
    fn left_far(&self) -> f32 {
        if self.island_at_start() {
            self.strip_far().max(self.island_far())
        } else {
            self.strip_far()
        }
    }
    fn right_far(&self) -> f32 {
        if self.island_at_end() {
            self.strip_far().max(self.island_far())
        } else {
            self.strip_far()
        }
    }
    fn left_corner(&self) -> f32 {
        let r = if self.island_at_start() {
            self.island_radius()
        } else {
            self.r()
        };
        r * (1. - self.left_side)
    }
    fn right_corner(&self) -> f32 {
        let r = if self.island_at_end() {
            self.island_radius()
        } else {
            self.r()
        };
        r * (1. - self.right_side)
    }
    fn corner(&self) -> f32 {
        if self.island().is_some() {
            self.island_radius().min(self.hang())
        } else {
            0.
        }
    }
    fn ear(&self) -> f32 {
        let at_start = if self.island_at_start() {
            self.ear_radius
        } else {
            self.island_start() - self.start - self.left_corner()
        };
        let at_end = if self.island_at_end() {
            self.ear_radius
        } else {
            self.end - self.right_corner() - self.island_end()
        };
        self.ear_radius
            .min(self.hang() - self.corner())
            .min(at_start)
            .min(at_end)
            .max(0.)
    }

    fn point(&self, x: f32, y: f32) -> (f32, f32) {
        (
            x,
            if self.flip_y {
                self.window_height - y
            } else {
                y
            },
        )
    }

    fn arc(&self, out: &mut Outline, radius: f32, convex: bool, x: f32, y: f32) {
        let sweep = convex != self.flip_y;
        let p = self.point(x, y);
        out.arc_to(radius, false, sweep, p.0, p.1);
    }

    fn to(&self, out: &mut Outline, gap: bool, x: f32, y: f32) {
        let p = self.point(x, y);
        if gap {
            out.move_to(p.0, p.1);
        } else {
            out.line_to(p.0, p.1);
        }
    }

    /// Clockwise from the top left. The border skips what touches the
    /// screen: the edge, and a side in notch mode.
    pub fn outline(&self, border: bool) -> Outline {
        let mut out = Outline::new();
        if self.is_empty() {
            return out;
        }
        let (start, end, near) = (self.start, self.end, self.strip_near);
        let (le, re, ld, rd) = (
            self.left_ear(),
            self.right_ear(),
            self.left_down(),
            self.right_down(),
        );
        let edge_corner = self.edge_corner();
        let along_edge = border && self.edge_ear() > 0.;
        let p = if le > 0. {
            self.point(start - le, near)
        } else {
            self.point(start + edge_corner, near)
        };
        out.move_to(p.0, p.1);

        if re > 0. {
            self.to(&mut out, along_edge, end + re, near);
            self.arc(&mut out, re, false, end, near + re);
        } else {
            self.to(&mut out, along_edge, end - edge_corner, near);
            self.arc(&mut out, edge_corner, true, end, near + edge_corner);
        }

        let (right_far, right_corner) = (self.right_far(), self.right_corner());
        if rd > 0. {
            self.to(&mut out, border, end, right_far + rd);
            self.arc(&mut out, rd, false, end - rd, right_far);
        } else {
            self.to(&mut out, false, end, right_far - right_corner);
            self.arc(&mut out, right_corner, true, end - right_corner, right_far);
        }

        // Around the island where it hangs past the strip.
        let (ear, corner, far, island_far) = (
            self.ear(),
            self.corner(),
            self.strip_far(),
            self.island_far(),
        );
        let (island_start, island_end) = (self.island_start(), self.island_end());
        if self.hanging() && !self.island_at_end() {
            self.to(&mut out, false, island_end + ear, far);
            self.arc(&mut out, ear, false, island_end, far + ear);
            self.to(&mut out, false, island_end, island_far - corner);
            self.arc(&mut out, corner, true, island_end - corner, island_far);
        }
        if self.hanging() && !self.island_at_start() {
            self.to(&mut out, false, island_start + corner, island_far);
            self.arc(&mut out, corner, true, island_start, island_far - corner);
            self.to(&mut out, false, island_start, far + ear);
            self.arc(&mut out, ear, false, island_start - ear, far);
        }

        let (left_far, left_corner) = (self.left_far(), self.left_corner());
        if ld > 0. {
            self.to(&mut out, false, start + ld, left_far);
            self.arc(&mut out, ld, false, start, left_far + ld);
        } else {
            self.to(&mut out, false, start + left_corner, left_far);
            self.arc(&mut out, left_corner, true, start, left_far - left_corner);
        }

        let along_side = border && ld > 0.;
        if le > 0. {
            self.to(&mut out, along_side, start, near + le);
            self.arc(&mut out, le, false, start - le, near);
        } else {
            self.to(&mut out, along_side, start, near + edge_corner);
            self.arc(&mut out, edge_corner, true, start + edge_corner, near);
        }

        if !(border && (self.edge_ear() > 0. || ld > 0. || rd > 0.)) {
            out.close();
        }
        out
    }

    /// The strip's region (`SpanRegion.qml`); the island has its own.
    pub fn strip_region(&self, inset: f32) -> Region {
        let edge = self.edge_corner();
        let far = self.r();
        let y = if self.flip_y {
            self.window_height - self.strip_far()
        } else {
            self.strip_near
        };
        let corners = if self.flip_y {
            Corners {
                top_left: far,
                top_right: far,
                bottom_right: edge,
                bottom_left: edge,
            }
        } else {
            Corners {
                top_left: edge,
                top_right: edge,
                bottom_right: far,
                bottom_left: far,
            }
        };
        Region::new(
            self.start,
            y,
            self.width(),
            self.thickness,
            corners,
            inset,
        )
    }

    /// The soft shadows under the strip, and under the island where it
    /// hangs: (bounds in window coordinates, corner radius).
    pub fn shadows(&self) -> Vec<(Bounds<Pixels>, f32)> {
        let mut out = Vec::new();
        if self.is_empty() {
            return out;
        }
        let y = if self.flip_y {
            self.window_height - self.strip_far()
        } else {
            self.strip_near
        };
        out.push((
            Bounds::new(
                point(px(self.start), px(y)),
                size(px(self.width()), px(self.thickness)),
            ),
            self.r() * (1. - self.attached),
        ));
        if let Some(island) = self.island()
            && self.hanging()
        {
            out.push((
                Bounds::new(
                    point(px(island.x), px(island.y)),
                    size(px(island.width), px(island.height)),
                ),
                self.corner(),
            ));
        }
        out
    }
}

/// `Bar.qml`: bar mode's strip along the whole edge, as tall as the idle
/// island, with the island in it, hanging past it as it grows. Worked out
/// with the bar at the top; `flip_y` mirrors it to the bottom edge of a
/// `width` by `height` window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BarGeometry {
    pub width: f32,
    pub height: f32,
    pub thickness: f32,
    pub island: IslandBox,
    pub flip_y: bool,
    pub ear_radius: f32,
}

impl BarGeometry {
    fn start(&self) -> f32 {
        self.island.x
    }
    fn end(&self) -> f32 {
        self.island.x + self.island.width
    }
    fn far(&self) -> f32 {
        if self.flip_y {
            self.height - self.island.y
        } else {
            self.island.y + self.island.height
        }
    }
    pub fn hang(&self) -> f32 {
        if self.island.shown {
            (self.far() - self.thickness).max(0.)
        } else {
            0.
        }
    }
    fn corner(&self) -> f32 {
        self.island.radius.min(self.hang())
    }
    fn ear(&self) -> f32 {
        self.ear_radius
            .min((self.hang() - self.corner()).max(0.))
            .min(self.start().max(0.))
            .min((self.width - self.end()).max(0.))
    }
    pub fn hanging(&self) -> bool {
        self.hang() > 0.5
    }

    fn point(&self, x: f32, y: f32) -> (f32, f32) {
        (x, if self.flip_y { self.height - y } else { y })
    }

    fn arc(&self, out: &mut Outline, r: f32, convex: bool, x: f32, y: f32) {
        let sweep = convex != self.flip_y;
        let p = self.point(x, y);
        out.arc_to(r, false, sweep, p.0, p.1);
    }

    fn line(&self, out: &mut Outline, x: f32, y: f32) {
        let p = self.point(x, y);
        out.line_to(p.0, p.1);
    }

    /// The side away from the edge, from the right end: the strip's edge,
    /// and around the island where it hangs past it. This is the hairline.
    pub fn inner(&self) -> Outline {
        let (w, h) = (self.width, self.thickness);
        let (start, end, far) = (self.start(), self.end(), self.far());
        let (ear, corner) = (self.ear(), self.corner());
        let mut out = Outline::new();
        let p = self.point(w, h);
        out.move_to(p.0, p.1);
        if self.hanging() {
            self.line(&mut out, end + ear, h);
            self.arc(&mut out, ear, false, end, h + ear);
            self.line(&mut out, end, far - corner);
            self.arc(&mut out, corner, true, end - corner, far);
            self.line(&mut out, start + corner, far);
            self.arc(&mut out, corner, true, start, far - corner);
            self.line(&mut out, start, h + ear);
            self.arc(&mut out, ear, false, start - ear, h);
        }
        self.line(&mut out, 0., h);
        out
    }

    /// The whole shape to fill.
    pub fn outline(&self) -> Outline {
        let mut out = self.inner();
        self.line(&mut out, 0., 0.);
        self.line(&mut out, self.width, 0.);
        out.close();
        out
    }

    /// The soft shadows: under the strip, and under the island where it
    /// hangs.
    pub fn shadows(&self) -> Vec<(Bounds<Pixels>, f32)> {
        let y = if self.flip_y {
            self.height - self.thickness
        } else {
            0.
        };
        let mut out = vec![(
            Bounds::new(
                point(px(0.), px(y)),
                size(px(self.width), px(self.thickness)),
            ),
            0.,
        )];
        if self.hanging() {
            out.push((
                Bounds::new(
                    point(px(self.island.x), px(self.island.y)),
                    size(px(self.island.width), px(self.island.height)),
                ),
                self.corner(),
            ));
        }
        out
    }
}

/// What a `Span` or a `Bar` paints: a filled outline, its hairline, and
/// soft shadows under it.
#[derive(Clone, Debug, Default)]
struct Strip {
    fill: Outline,
    border: Outline,
    shadows: Vec<(Bounds<Pixels>, f32)>,
}

/// Paints a [`SpanGeometry`] or a [`BarGeometry`]. Place it over the whole
/// window: the geometry is in window coordinates. The window height in the
/// geometry comes from the painted box.
#[derive(Debug, IntoElement)]
pub struct StripShape {
    geometry: StripGeometry,
    color: Hsla,
    border: Hsla,
    shadow: Hsla,
}

#[derive(Clone, Copy, Debug)]
enum StripGeometry {
    Span(SpanGeometry),
    Bar(BarGeometry),
}

/// `Span.qml`'s drawing.
pub fn span_shape(geometry: SpanGeometry) -> StripShape {
    StripShape::new(StripGeometry::Span(geometry))
}

/// `Bar.qml`'s drawing.
pub fn bar_shape(geometry: BarGeometry) -> StripShape {
    StripShape::new(StripGeometry::Bar(geometry))
}

impl StripShape {
    fn new(geometry: StripGeometry) -> Self {
        Self {
            geometry,
            color: fallback::background(),
            border: fallback::border(),
            shadow: fallback::shadow(),
        }
    }

    pub fn color(mut self, color: impl Into<Hsla>) -> Self {
        self.color = color.into();
        self
    }

    pub fn border(mut self, color: impl Into<Hsla>) -> Self {
        self.border = color.into();
        self
    }

    /// The shadow's color; transparent turns it off.
    pub fn shadow(mut self, color: impl Into<Hsla>) -> Self {
        self.shadow = color.into();
        self
    }
}

impl StripGeometry {
    fn strip(self, width: f32, height: f32) -> Strip {
        match self {
            StripGeometry::Span(mut span) => {
                span.window_height = height;
                Strip {
                    fill: span.outline(false),
                    border: span.outline(true),
                    shadows: span.shadows(),
                }
            }
            StripGeometry::Bar(mut bar) => {
                bar.width = width;
                bar.height = height;
                Strip {
                    fill: bar.outline(),
                    border: bar.inner(),
                    shadows: bar.shadows(),
                }
            }
        }
    }

    fn flip_y(self) -> bool {
        match self {
            StripGeometry::Span(span) => span.flip_y,
            StripGeometry::Bar(bar) => bar.flip_y,
        }
    }
}

impl RenderOnce for StripShape {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let (geometry, color, border, shadow) =
            (self.geometry, self.color, self.border, self.shadow);
        let offset_y = if geometry.flip_y() { -2. } else { 2. };
        // The window's size comes first, for the flip, then the shadows as
        // box shadows on empty divs, which the shape covers where they
        // overlap, then the shape.
        gpui::container_query(move |area, _, _| {
            let strip = geometry.strip(area.width.into(), area.height.into());
            let shadows = if shadow.a > 0. {
                strip.shadows.clone()
            } else {
                Vec::new()
            };
            div()
                .relative()
                .size_full()
                .children(shadows.into_iter().map(move |(rect, radius)| {
                    div()
                        .absolute()
                        .left(rect.origin.x)
                        .top(rect.origin.y)
                        .w(rect.size.width)
                        .h(rect.size.height)
                        .rounded(px(radius))
                        .shadow(vec![BoxShadow {
                            color: shadow,
                            offset: point(px(0.), px(offset_y)),
                            // design: RectangularShadow's blur of 16
                            blur_radius: px(16.),
                            spread_radius: px(0.),
                            inset: false,
                        }])
                }))
                .child(
                    canvas(
                        move |bounds, _, _| {
                            let fill = strip.fill.fill(bounds.origin);
                            let line = (border.a > 0.)
                                .then(|| strip.border.stroke(bounds.origin, Stroke::flat(1.)))
                                .flatten();
                            (fill, line)
                        },
                        move |_, (fill, line), window, _| {
                            if let Some(path) = fill {
                                window.paint_path(path, color);
                            }
                            if let Some(path) = line {
                                window.paint_path(path, border);
                            }
                        },
                    )
                    .absolute()
                    .inset_0()
                    .size_full(),
                )
        })
        .absolute()
        .inset_0()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn points(outline: &Outline) -> Vec<(f32, f32)> {
        outline
            .segments
            .iter()
            .filter_map(|s| match s {
                Segment::Move(p) | Segment::Line(p) => Some((p.x, p.y)),
                Segment::Arc { to, .. } => Some((to.x, to.y)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn parses_relative_paths_with_packed_flags() {
        // From Symbol.qml's "moon".
        let outline =
            Outline::parse_svg("M20.5 14.2A8.5 8.5 0 0 1 9.8 3.5a.6.6 0 0 0-.8-.7z").unwrap();
        assert_eq!(outline.segments.len(), 4);
        match outline.segments[2] {
            Segment::Arc {
                radii, large, sweep, to, ..
            } => {
                assert_eq!(radii, point(0.6, 0.6));
                assert!(!large && !sweep);
                assert!((to.x - 9.0).abs() < 1e-5 && (to.y - 2.8).abs() < 1e-5);
            }
            other => panic!("expected an arc, got {other:?}"),
        }
        assert_eq!(outline.segments[3], Segment::Close);
    }

    #[test]
    fn parses_implicit_lines_and_h_v() {
        let outline = Outline::parse_svg("M4 4h7v7H4zM13 4 20 4").unwrap();
        assert_eq!(
            points(&outline),
            vec![(4., 4.), (11., 4.), (11., 11.), (4., 11.), (13., 4.), (20., 4.)]
        );
    }

    #[test]
    fn parses_smooth_cubics() {
        let outline = Outline::parse_svg("M0 0C1 1 2 1 3 0S5 -1 6 0").unwrap();
        match outline.segments[2] {
            Segment::Cubic { ctrl_a, .. } => assert_eq!(ctrl_a, point(4., -1.)),
            other => panic!("expected a cubic, got {other:?}"),
        }
    }

    #[test]
    fn every_drawn_symbol_parses() {
        for (name, fill, stroke) in crate::symbol::drawn_paths() {
            Outline::parse_svg(fill).unwrap_or_else(|e| panic!("{name} fill: {e}"));
            Outline::parse_svg(stroke).unwrap_or_else(|e| panic!("{name} stroke: {e}"));
        }
    }

    #[test]
    fn rejects_garbage() {
        assert!(Outline::parse_svg("M 1 x").is_err());
    }

    #[test]
    fn soft_matches_qml() {
        assert!((soft(0.) - 0.).abs() < 1e-6);
        assert!((soft(1.) - 1.).abs() < 1e-6);
        assert!((soft(-1.) - 1.).abs() < 1e-6);
    }

    #[test]
    fn room_matches_qml() {
        assert_eq!(Expressive::new(ShapeKind::Cookie, 100., 100.).room(), (66., 66.));
        let pill = Expressive::new(ShapeKind::Pill, 100., 100.);
        assert!((pill.pill_height() - 62.).abs() < 1e-4);
        let (w, h) = pill.room();
        assert!((w - (100. - 62. * 0.4)).abs() < 1e-4 && (h - 62. * 0.72).abs() < 1e-4);
    }

    #[test]
    fn cookie_outline_stays_in_its_square() {
        for kind in ShapeKind::ALL {
            let outline = Expressive::new(kind, 80., 60.).outline();
            assert!(!outline.is_empty(), "{kind:?}");
            for (x, y) in points(&outline) {
                assert!((-0.01..=80.01).contains(&x), "{kind:?} x {x}");
                assert!((-0.01..=60.01).contains(&y), "{kind:?} y {y}");
            }
        }
    }

    #[test]
    fn polygon_touches_the_square() {
        // The octagon's flat top touches the 60 px square.
        let pts = points(&Expressive::new(ShapeKind::Octagon, 60., 60.).outline());
        let top = pts.iter().map(|p| p.1).fold(f32::MAX, f32::min);
        assert!(top.abs() < 0.5, "top {top}");
    }

    #[test]
    fn rotation_keeps_the_center() {
        let mut outline = Outline::new();
        outline.move_to(10., 0.);
        let turned = outline.rotated(90., point(0., 0.));
        match turned.segments[0] {
            Segment::Move(p) => assert!((p.x).abs() < 1e-4 && (p.y - 10.).abs() < 1e-4),
            _ => unreachable!(),
        }
    }

    #[test]
    fn floating_island_is_a_rounded_rect() {
        let island = IslandGeometry::new(200., 34., 17.);
        assert_eq!(island.corners(), Corners::all(17.));
        assert!(island.ears().is_empty());
        assert_eq!(points(&island.outline())[0], (17., 0.));
    }

    #[test]
    fn notch_island_has_ears_and_square_top() {
        let mut island = IslandGeometry::new(200., 34., 17.);
        island.attached = 1.;
        island.ear_radius = 10.;
        let corners = island.corners();
        assert_eq!((corners.top_left, corners.top_right), (0., 0.));
        assert_eq!((corners.bottom_left, corners.bottom_right), (17., 17.));
        let ears = island.ears();
        assert_eq!(ears.len(), 2);
        assert_eq!(ears[0].x, -10.);
        assert_eq!(ears[1].x, 200.);
        // The border leaves the screen's edge out: it starts with a move
        // and doesn't close.
        let border = island.border_outline();
        assert!(matches!(border.segments[1], Segment::Move(_)));
        assert_ne!(border.segments.last(), Some(&Segment::Close));
    }

    #[test]
    fn bottom_anchor_flips_corners() {
        let mut island = IslandGeometry::new(200., 34., 17.);
        island.attached = 1.;
        island.flip_y = true;
        let corners = island.corners();
        assert_eq!((corners.bottom_left, corners.bottom_right), (0., 0.));
        assert_eq!((corners.top_left, corners.top_right), (17., 17.));
    }

    #[test]
    fn region_rects_cover_mixed_corners() {
        let region = Region::new(
            0.,
            0.,
            100.,
            40.,
            Corners {
                top_left: 0.,
                top_right: 0.,
                bottom_right: 17.,
                bottom_left: 17.,
            },
            0.,
        );
        let rects = region.rounded_rects();
        let covers = |x: f32, y: f32| {
            rects.iter().any(|(b, _)| {
                x >= b.origin.x.as_f32()
                    && x <= (b.origin.x + b.size.width).as_f32()
                    && y >= b.origin.y.as_f32()
                    && y <= (b.origin.y + b.size.height).as_f32()
            })
        };
        assert!(covers(0.5, 0.5), "square top-left corner");
        assert!(covers(50., 39.), "bottom middle");
        assert!(covers(99.5, 20.), "right side");
        // Every rect stays inside the region.
        for (b, _) in &rects {
            assert!(b.origin.x.as_f32() >= -0.01 && (b.origin.x + b.size.width).as_f32() <= 100.01);
        }
    }

    #[test]
    fn ear_rects_stay_outside_the_circle() {
        let ear = Ear {
            x: -10.,
            y: 0.,
            size: 10.,
            cx: -10.,
            cy: 10.,
        };
        for rect in ear.rects(point(0., 0.), 4) {
            // Every corner of every rect is outside the circle (or on it).
            for (x, y) in [
                (rect.origin.x.as_f32(), rect.origin.y.as_f32()),
                ((rect.origin.x + rect.size.width).as_f32(), rect.origin.y.as_f32()),
            ] {
                let d = (x + 10.).hypot(y - 10.);
                assert!(d >= 9.99, "({x}, {y}) is {d} from the center");
            }
        }
    }

    #[test]
    fn span_hangs_with_the_island() {
        let span = SpanGeometry {
            start: 100.,
            end: 500.,
            strip_near: 6.,
            thickness: 34.,
            island: Some(IslandBox {
                x: 250.,
                y: 6.,
                width: 100.,
                height: 100.,
                radius: 20.,
                shown: true,
            }),
            window_height: 640.,
            ..Default::default()
        };
        assert_eq!(span.hang(), 66.);
        assert!(span.hanging());
        let fill = span.outline(false);
        assert_eq!(fill.segments.last(), Some(&Segment::Close));
        // The island's far side is on the outline.
        assert!(points(&fill).iter().any(|p| (p.1 - 106.).abs() < 1e-4));
        assert_eq!(span.shadows().len(), 2);
    }

    #[test]
    fn bar_without_island_is_a_strip() {
        let bar = BarGeometry {
            width: 1600.,
            height: 640.,
            thickness: 34.,
            island: IslandBox::default(),
            flip_y: false,
            ear_radius: 10.,
        };
        assert_eq!(
            points(&bar.outline()),
            vec![(1600., 34.), (0., 34.), (0., 0.), (1600., 0.)]
        );
    }
}
