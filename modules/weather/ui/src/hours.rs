//! `Hours.qml`: the widget's hours look. The temperature over the next 12
//! hours as a smooth line, a column an hour, with each hour's temperature
//! over it and its sky and time under it. The first column is now: a dot on
//! the line, the temperature now and "Now". The line is drawn between the
//! coldest and the warmest hour, at least a few degrees apart so a steady
//! day stays flat. Where the columns get narrow, every other one has its
//! labels. The control center's page draws it too, over 24 hours and
//! without the age, which it shows itself.
//!
//! QML fills the area under the line with a `LinearGradient` from `upper`
//! down to `lower + dot`. GPUI spreads a path's gradient over the path's own
//! bounds, which start at the warmest hour, so the top stop takes the color
//! QML has at that height: the same ramp.

use gpui::{
    AnyElement, Bounds, Context, IntoElement, ParentElement as _, Pixels, Render, Styled as _,
    Task, Window, canvas, div, linear_color_stop, linear_gradient, point, px,
};
use mochi_ui_kit::gradient::alpha;
use mochi_ui_kit::shapes::{Outline, Segment, Stroke};
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::theme::LINE_HEIGHT;
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, Slot, Theme, Value, ViewInit, payload};

use crate::MODULE;
use crate::age::{self, age, minutely};
use crate::measure::Room;
use crate::missing::missing;
use crate::preview::{Frame, place};
use crate::state::{Weather, js_round, now_seconds};

// design: Hours.qml's fill fades from 22% of the accent
const FILL: f32 = 0.22;

pub(crate) struct Hours {
    weather: Weather,
    slot: Slot,
    room: Room,
    _minute: Task<()>,
}

/// Where everything goes, from the room and the temperatures.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Layout {
    pub column: f32,
    pub step: usize,
    pub pixel: f32,
    pub icon: f32,
    pub dot: f32,
    pub upper: f32,
    pub lower: f32,
    pub footer: f32,
    pub span: f64,
    pub ceiling: f64,
}

impl Layout {
    pub fn new(
        width: f32,
        height: f32,
        temperatures: &[f64],
        footer: f32,
        t: &Theme,
    ) -> Self {
        let column = if temperatures.is_empty() {
            width
        } else {
            width / temperatures.len() as f32
        };
        let step = if column < 28. { 2 } else { 1 };
        let pixel = (column * 0.4)
            .min(height * 0.09)
            .min(f32::from(t.text_headline))
            .max(f32::from(t.text_caption));
        let icon = (column * 0.62).min(height * 0.15).clamp(14., 32.).round();
        // Above the line, its labels; under it, the skies and the hours.
        let above = pixel * 1.5;
        let below = icon + f32::from(t.space_tiny) + pixel * 1.4;
        let dot = (pixel * 0.8).round().max(8.);
        let upper = above + dot / 2. + f32::from(t.space_tiny);
        let lower = height - footer - below - dot / 2. - f32::from(t.space_small);
        let coldest = temperatures.iter().copied().fold(f64::INFINITY, f64::min);
        let warmest = temperatures
            .iter()
            .copied()
            .fold(f64::NEG_INFINITY, f64::max);
        let span = (warmest - coldest).max(4.);
        Self {
            column,
            step,
            pixel,
            icon,
            dot,
            upper,
            lower,
            footer,
            span,
            ceiling: (coldest + warmest) / 2. + span / 2.,
        }
    }

    pub fn x_at(&self, index: usize) -> f32 {
        self.column * (index as f32 + 0.5)
    }

    pub fn y_at(&self, value: f64) -> f32 {
        self.upper + ((self.ceiling - value) / self.span) as f32 * (self.lower - self.upper).max(0.)
    }

    /// The line through every hour as cubic curves, with the slopes of a
    /// monotone spline, so it never bulges past an hour colder or warmer
    /// than both its neighbors.
    pub fn line(&self, temperatures: &[f64]) -> Outline {
        let mut path = Outline::new();
        let count = temperatures.len();
        if count < 2 {
            return path;
        }
        let xs: Vec<f32> = (0..count).map(|index| self.x_at(index)).collect();
        let ys: Vec<f32> = temperatures.iter().map(|&value| self.y_at(value)).collect();
        let slopes: Vec<f32> = (0..count - 1)
            .map(|i| (ys[i + 1] - ys[i]) / (xs[i + 1] - xs[i]))
            .collect();
        let mut tangents = vec![slopes[0]];
        for i in 1..count - 1 {
            tangents.push(if slopes[i - 1] * slopes[i] <= 0. {
                0.
            } else {
                2. / (1. / slopes[i - 1] + 1. / slopes[i])
            });
        }
        tangents.push(slopes[count - 2]);
        path.move_to(xs[0], ys[0]);
        for i in 0..count - 1 {
            let third = (xs[i + 1] - xs[i]) / 3.;
            path.segments.push(Segment::Cubic {
                ctrl_a: point(xs[i] + third, ys[i] + tangents[i] * third),
                ctrl_b: point(xs[i + 1] - third, ys[i + 1] - tangents[i + 1] * third),
                to: point(xs[i + 1], ys[i + 1]),
            });
        }
        path
    }
}

/// The temperatures the line runs through: the running hour has the
/// temperature now rather than the hour's.
fn temperatures(w: &Weather, count: usize) -> Vec<f64> {
    let now = w.current.as_ref().and_then(|c| c.temperature);
    w.hourly
        .iter()
        .take(count)
        .enumerate()
        .map(|(index, hour)| match now {
            Some(now) if index == 0 => now,
            _ => hour.temperature,
        })
        .collect()
}

/// The line and the fill under it.
fn curve(layout: &Layout, temperatures: &[f64], t: &Theme) -> impl IntoElement + use<> {
    let line = layout.line(temperatures);
    let base = layout.lower + layout.dot;
    let mut area = line.clone();
    area.line_to(layout.x_at(temperatures.len() - 1), base)
        .line_to(layout.x_at(0), base)
        .close();
    // QML's gradient runs from `upper` to `base`; the path's own bounds
    // start at its warmest hour, so start there with the color QML has.
    let top = temperatures
        .iter()
        .map(|&value| layout.y_at(value))
        .fold(f32::INFINITY, f32::min);
    let ramp = (base - layout.upper).max(1.);
    let top_alpha = FILL * (1. - ((top - layout.upper) / ramp).clamp(0., 1.));
    let fill = linear_gradient(
        180.,
        linear_color_stop(alpha(t.accent, top_alpha), 0.),
        linear_color_stop(alpha(t.accent, 0.), 1.),
    );
    let stroke = Stroke::round((layout.pixel * 0.22).max(2.));
    let accent = t.accent;
    canvas(
        move |bounds: Bounds<Pixels>, _, _| {
            (
                area.fill(bounds.origin),
                line.stroke(bounds.origin, stroke),
            )
        },
        move |_, (area, line), window, _| {
            if let Some(area) = area {
                window.paint_path(area, fill);
            }
            if let Some(line) = line {
                window.paint_path(line, accent);
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// The hours in `size`, `count` of them, with the age under them while it's
/// stale and `show_age`. Without a forecast, why and the fix.
pub(crate) fn hours(
    w: &Weather,
    (width, height): (f32, f32),
    count: usize,
    show_age: bool,
    t: &Theme,
    window: &Window,
) -> AnyElement {
    if w.current.is_none() {
        return div()
            .size_full()
            .flex()
            .items_center()
            .child(missing(w, height, t))
            .into_any_element();
    }
    let now = now_seconds();
    let caption = f32::from(t.text_caption);
    let aged = w.stale(now) && show_age;
    let footer = if aged {
        age::height(caption) + f32::from(t.space_tiny)
    } else {
        0.
    };
    let temperatures = temperatures(w, count);
    let layout = Layout::new(width, height, &temperatures, footer, t);
    let mut root = div().size_full().relative();
    if temperatures.len() >= 2 && width > 0. {
        let ring = layout.dot + 4.;
        let text = layout.pixel * LINE_HEIGHT;
        root = root
            .child(curve(&layout, &temperatures, t))
            // Now, on the line.
            .child(
                div()
                    .absolute()
                    .left(px(layout.x_at(0) - ring / 2.))
                    .top(px(layout.y_at(temperatures[0]) - ring / 2.))
                    .size(px(ring))
                    .rounded_full()
                    .bg(t.accent)
                    .border_2()
                    .border_color(t.background),
            )
            .children(
                w.hourly
                    .iter()
                    .take(count)
                    .enumerate()
                    .filter(|(index, _)| index % layout.step == 0)
                    .map(|(index, hour)| {
                        let now = index == 0;
                        let weight = if now { t.weight_title } else { t.weight_body };
                        let label = if now {
                            "Now".to_owned()
                        } else {
                            format!("{:02}", hour.hour)
                        };
                        div()
                            .absolute()
                            .top_0()
                            .left(px(layout.column * index as f32))
                            .w(px(layout.column))
                            .h(px(height - layout.footer))
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_between()
                            .child(
                                t.text(format!("{}°", js_round(temperatures[index])))
                                    .h(px(text))
                                    .text_size(px(layout.pixel))
                                    .font_weight(weight),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .gap(t.space_tiny)
                                    .child(symbol(hour.icon.clone()).size(layout.icon))
                                    .child(
                                        t.text(label)
                                            .h(px(text))
                                            .text_size(px(layout.pixel))
                                            .font_weight(weight)
                                            .text_color(if now { t.foreground } else { t.muted }),
                                    ),
                            )
                    }),
            );
    }
    if aged {
        root = root.child(
            div()
                .absolute()
                .bottom_0()
                .left_0()
                .w_full()
                .child(age(w, now, caption, Some(width), t, window)),
        );
    }
    root.into_any_element()
}

impl MochiView for Hours {
    fn new(value: &Value, init: ViewInit, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            weather: payload(value),
            slot: init.slot,
            room: Room::default(),
            _minute: minutely(cx),
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.weather = payload(value);
        cx.notify();
    }
}

impl Render for Hours {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let look = div()
            .relative()
            .size_full()
            .child(self.room.probe())
            // design: Hours.qml draws 12 hours unless told otherwise
            .child(hours(&self.weather, self.room.get(), 12, true, t, window))
            .into_any_element();
        // design: Hours.qml's implicit size
        place(self.slot, Frame::Bare(384., 160.), look, t)
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Hours>(MODULE, "Hours");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::tour;

    #[test]
    fn the_tour_payload_parses() {
        let weather: Weather = payload(&tour());
        // The running hour takes the temperature now.
        let temperatures = temperatures(&weather, 12);
        assert_eq!(temperatures.len(), 12);
        assert_eq!(temperatures[0], 18.4);
        assert_eq!(temperatures[1], 19.);
    }

    #[test]
    fn the_layout_matches_the_qml() {
        let t = Theme::default();
        let temperatures = [10., 11.];
        let layout = Layout::new(384., 160., &temperatures, 0., &t);
        assert_eq!(layout.column, 192.);
        assert_eq!(layout.step, 1);
        // A steady day spans 4 degrees, centered on the hours.
        assert_eq!(layout.span, 4.);
        assert_eq!(layout.ceiling, 12.5);
        assert_eq!(layout.y_at(12.5), layout.upper);
        assert_eq!(layout.y_at(8.5), layout.lower);
        let narrow = Layout::new(300., 160., &[0.; 24], 0., &t);
        assert_eq!(narrow.step, 2);
        assert_eq!(narrow.icon, 14.);
    }

    #[test]
    fn the_line_never_bulges_past_a_peak() {
        let t = Theme::default();
        let temperatures = [10., 14., 12., 12.];
        let layout = Layout::new(400., 160., &temperatures, 0., &t);
        let line = layout.line(&temperatures);
        // A move and a curve per gap.
        assert_eq!(line.segments.len(), 4);
        // The peak's tangent is flat: both its control points are at its height.
        let peak = layout.y_at(14.);
        match (line.segments[1], line.segments[2]) {
            (Segment::Cubic { ctrl_b, .. }, Segment::Cubic { ctrl_a, .. }) => {
                assert_eq!(ctrl_b.y, peak);
                assert_eq!(ctrl_a.y, peak);
            }
            other => panic!("not curves: {other:?}"),
        }
    }
}
