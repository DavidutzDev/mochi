//! `Forecast.qml`: the widget's forecast look. A row a day, from today, as
//! many as fit, each with its weekday, its sky, the chance of rain or snow
//! when it's likely, and its low and high on either side of a bar. The bars
//! share one scale, from the week's lowest to its highest, so a cold day
//! sits to the left and a warm one to the right; today's has a dot at the
//! temperature now. The control center's page shows it too, without the
//! age, which it shows itself.

use gpui::{
    AnyElement, Context, IntoElement, ParentElement as _, Render, Styled as _, Task, Window, div,
    px, relative,
};
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, Slot, Theme, Value, ViewInit, payload};

use crate::MODULE;
use crate::age::{self, age, minutely};
use crate::measure::{Room, text_width};
use crate::missing::missing;
use crate::preview::{Frame, place};
use crate::state::{Weather, day_name, degrees, now_seconds};

// design: Forecast.qml's rows are at least 22 pixels high
const LEAST: f32 = 22.;
// design: Forecast.qml's chance is likely from 20%
const LIKELY: f64 = 20.;

pub(crate) struct Forecast {
    weather: Weather,
    slot: Slot,
    room: Room,
    _minute: Task<()>,
}

/// The rows that fit in `height`, less one for the age while it shows.
fn rows(days: usize, height: f32, aged: bool) -> usize {
    let fit = (height / LEAST).floor() as i64 - i64::from(aged);
    fit.min(days as i64).max(1) as usize
}

/// Where `value` is along a bar from `low` to `high`, from 0 to 1.
fn along(value: f64, low: f64, high: f64) -> f32 {
    if high > low {
        ((value - low) / (high - low)) as f32
    } else {
        0.5
    }
}

/// The days in `size`, with the age under them while it's stale and
/// `show_age`. Without a forecast, why and the fix.
pub(crate) fn forecast(
    w: &Weather,
    (width, height): (f32, f32),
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
    let aged = w.stale(now) && show_age;
    let rows = rows(w.daily.len(), height, aged);
    let shown = &w.daily[..rows.min(w.daily.len())];
    let caption = f32::from(t.text_caption);
    let small = f32::from(t.space_small);
    let row = (height - if aged { age::height(caption) + small } else { 0. }) / rows as f32;
    let pixel = (row * 0.42)
        .min(f32::from(t.text_headline))
        .max(f32::from(t.text_body));
    // The week's range, with the temperature now in it.
    let current = w.current.as_ref().and_then(|c| c.temperature);
    let low = shown
        .iter()
        .map(|day| day.min)
        .chain(current)
        .fold(f64::INFINITY, f64::min);
    let high = shown
        .iter()
        .map(|day| day.max)
        .chain(current)
        .fold(f64::NEG_INFINITY, f64::max);
    // The columns are as wide as what they hold, so the bars get the rest.
    let measure = |text: &str| text_width(text, &t.font_family, pixel, t.weight_title, window);
    let names = shown
        .iter()
        .enumerate()
        .map(|(index, day)| measure(day_name(day, index)))
        .fold(0., f32::max);
    let figure = measure("-10°");
    let wet = shown
        .iter()
        .any(|day| day.precipitation.unwrap_or(0.) >= LIKELY);
    let bar = (pixel * 0.36).round().max(4.);

    let days = shown.iter().enumerate().map(|(index, day)| {
        let likely = day.precipitation.unwrap_or(0.) >= LIKELY;
        let from = along(day.min, low, high);
        let to = along(day.max, low, high);
        let mut track = div()
            .flex_1()
            .mx(t.space_small)
            .h(px(bar))
            .relative()
            .rounded_full()
            .bg(t.highlight)
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left(relative(from))
                    .w(relative(to - from))
                    .min_w(px(bar))
                    .h_full()
                    .rounded_full()
                    .bg(t.accent),
            );
        if index == 0
            && let Some(now) = current
        {
            // design: Forecast.qml's dot is 4 pixels over the bar, with a 2 pixel ring
            let side = bar + 4.;
            track = track.child(
                div()
                    .absolute()
                    .top(px(-2.))
                    .left(relative(along(now, low, high)))
                    .ml(px(-side / 2.))
                    .size(px(side))
                    .rounded_full()
                    .bg(t.foreground)
                    .border_2()
                    .border_color(t.background),
            );
        }
        div()
            .w_full()
            .h(px(row))
            .flex()
            .items_center()
            .child(
                t.text(day_name(day, index))
                    .flex_none()
                    .w(px(names + small))
                    .overflow_hidden()
                    .text_ellipsis()
                    .text_size(px(pixel))
                    .font_weight(if index == 0 {
                        t.weight_title
                    } else {
                        t.weight_label
                    }),
            )
            .child(symbol(day.icon.clone()).size((pixel * 1.45).round()))
            .child(
                t.text(if likely {
                    format!("{}%", crate::state::js_round(day.precipitation.unwrap_or(0.)))
                } else {
                    String::new()
                })
                .flex_none()
                .overflow_hidden()
                .ml(if wet { t.space_tiny } else { px(0.) })
                .w(px(if wet { pixel * 2.4 } else { 0. }))
                .text_size(px(caption.max(pixel * 0.8)))
                .text_color(t.muted),
            )
            .child(
                t.text(degrees(day.min))
                    .flex_none()
                    .w(px(figure + small))
                    .text_right()
                    .text_size(px(pixel))
                    .text_color(t.muted),
            )
            .child(track)
            .child(
                t.text(degrees(day.max))
                    .flex_none()
                    .w(px(figure))
                    .text_right()
                    .text_size(px(pixel))
                    .font_weight(t.weight_label),
            )
    });
    div()
        .size_full()
        .relative()
        .child(div().w_full().flex().flex_col().children(days))
        .when(aged, |el| {
            el.child(
                div()
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .w_full()
                    .child(age(w, now, caption, Some(width), t, window)),
            )
        })
        .into_any_element()
}

impl MochiView for Forecast {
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

impl Render for Forecast {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let look = div()
            .relative()
            .size_full()
            .child(self.room.probe())
            .child(forecast(&self.weather, self.room.get(), true, t, window))
            .into_any_element();
        // design: Forecast.qml's implicit size
        place(self.slot, Frame::Bare(256., 224.), look, t)
    }
}

use gpui::prelude::FluentBuilder as _;

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Forecast>(MODULE, "Forecast");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::tour;

    #[test]
    fn the_tour_payload_parses() {
        let weather: Weather = payload(&tour());
        assert_eq!(weather.daily.len(), 7);
        assert_eq!(weather.daily[0].precipitation, Some(60.));
    }

    #[test]
    fn rows_fit_the_height() {
        assert_eq!(rows(7, 224., false), 7);
        assert_eq!(rows(7, 100., false), 4);
        assert_eq!(rows(7, 100., true), 3);
        assert_eq!(rows(7, 10., true), 1);
        assert_eq!(rows(0, 224., false), 1);
    }

    #[test]
    fn bars_share_the_week_scale() {
        assert_eq!(along(8., 8., 21.), 0.);
        assert_eq!(along(21., 8., 21.), 1.);
        assert_eq!(along(10., 10., 10.), 0.5);
    }
}
