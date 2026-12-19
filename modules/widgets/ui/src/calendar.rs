//! `Calendar.qml`: the calendar widget's looks. A month, with arrows to the
//! months around it, or this week on a strip. Today is a pentagon in the
//! accent color, the widget's one accent. The text grows with the widget.

use std::time::Duration;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Context, Div, Entity, FontWeight, IntoElement, ParentElement as _, Render, Styled as _, Task,
    Window, container_query, div, px,
};
use jiff::Zoned;
use jiff::civil::Date;
use mochi_ui_kit::button::icon_button;
use mochi_ui_kit::clock_time::{day_name, month_name};

use mochi_ui_kit::rolling_text::tabular;
use mochi_ui_kit::shapes::{ShapeKind, expressive_shape};
use mochi_ui_kit::small::look::Turn;
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, Theme, Value, ViewInit};

use crate::MODULE;
use crate::frame::Placed;

pub(crate) struct Calendar {
    week: bool,
    sundays: bool,
    /// Months away from this one, from the arrows.
    shift: i32,
    today: Date,
    _midnight: Task<()>,
}

fn today() -> Date {
    Zoned::now().date()
}

impl Calendar {
    fn read(&mut self, value: &Value) {
        let placed = Placed::from(value);
        self.week = placed.variant == "week";
        self.sundays = placed.text("first_day") == "sunday";
    }
}

impl MochiView for Calendar {
    fn new(value: &Value, _init: ViewInit, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Today changes at midnight; checking every minute is enough.
        let midnight = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_secs(60))
                    .await;
                let changed = this.update(cx, |view, cx| {
                    let now = today();
                    if now != view.today {
                        view.today = now;
                        cx.notify();
                    }
                });
                if changed.is_err() {
                    break;
                }
            }
        });
        let mut view = Self {
            week: false,
            sundays: false,
            shift: 0,
            today: today(),
            _midnight: midnight,
        };
        view.read(value);
        view
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.read(value);
        cx.notify();
    }
}

/// The first of the month `shift` months from `today`'s.
pub(crate) fn month(today: Date, shift: i32) -> Date {
    let index = i32::from(today.year()) * 12 + i32::from(today.month()) - 1 + shift;
    let year = index.div_euclid(12);
    let month = index.rem_euclid(12) + 1;
    Date::new(year as i16, month as i8, 1).unwrap_or(today)
}

/// `count` days from the start of the week `from` is in.
pub(crate) fn days_from(from: Date, count: usize, sundays: bool) -> Vec<Date> {
    let weekday = i64::from(from.weekday().to_sunday_zero_offset());
    let back = if sundays { weekday } else { (weekday + 6) % 7 };
    let start = from
        .checked_sub(jiff::Span::new().days(back))
        .unwrap_or(from);
    (0..count as i64)
        .map(|index| {
            start
                .checked_add(jiff::Span::new().days(index))
                .unwrap_or(start)
        })
        .collect()
}

/// The layout from the widget's size: the header's height, a day's cell
/// and the text's size.
#[derive(Debug, PartialEq)]
pub(crate) struct Sizes {
    pub header: f32,
    pub cell_width: f32,
    pub cell_height: f32,
    pub text: f32,
}

pub(crate) fn sizes(width: f32, height: f32, week: bool, space_small: f32) -> Sizes {
    let rows = if week { 1. } else { 6. };
    // The header's height, from an estimate of the text's size, since the
    // days' size depends on it.
    let header = ((width / 7.).min(height / (rows + 3.)) * 0.38).max(9.) * 1.8;
    let header = header.max(22.);
    let cell_height = (width / 7.).min((height - header - space_small) / (rows + 0.8));
    let cell_width = if week { width / 7. } else { cell_height };
    Sizes {
        header,
        cell_width,
        cell_height,
        text: (cell_height * 0.38).max(9.),
    }
}

/// A day's narrow name, as `Locale.NarrowFormat` has it in English.
fn narrow(day: u32) -> &'static str {
    &day_name(day, true)[..1]
}

/// What the calendar shows, copied into the layout pass.
#[derive(Clone, Copy)]
struct Shown {
    week: bool,
    sundays: bool,
    shift: i32,
    today: Date,
}

impl Render for Calendar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shown = Shown {
            week: self.week,
            sundays: self.sundays,
            shift: self.shift,
            today: self.today,
        };
        let entity = cx.entity();
        // The layout follows the widget's size, as the QML's bindings on
        // `width` and `height` do.
        container_query(move |size, _, cx| {
            body(
                shown,
                size.width.into(),
                size.height.into(),
                entity,
                cx.theme(),
            )
        })
    }
}

fn body(shown: Shown, width: f32, height: f32, entity: Entity<Calendar>, t: &Theme) -> Div {
    let Shown {
        week,
        sundays,
        shift: months,
        today,
    } = shown;
    let s = sizes(width, height, week, t.space_small.into());
    let shown = month(today, months);
    let days = if week {
        days_from(today, 7, sundays)
    } else {
        days_from(shown, 42, sundays)
    };
    let title = format!(
        "{} {}",
        month_name((shown.month() - 1) as u32, false),
        shown.year()
    );
    let shift = |by: Option<i32>| {
        let entity = entity.clone();
        move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut gpui::App| {
            entity.update(cx, |view, cx| {
                view.shift = by.map_or(0, |by| view.shift + by);
                cx.notify();
            });
        }
    };
    let header = div()
        .flex_none()
        .w_full()
        .h(px(s.header))
        .flex()
        .items_center()
        .justify_between()
        .child(
            t.text(title)
                .text_size(px(s.text * 1.1))
                .font_weight(t.weight_title),
        )
        .when(!week, |header| {
            header.child(
                div()
                    .flex()
                    .items_center()
                    .child(
                        icon_button("back", "chevron")
                            .turn(Turn::Half)
                            .size(12.)
                            .on_click(shift(Some(-1))),
                    )
                    .when(months != 0, |row| {
                        row.child(icon_button("now", "dot").size(10.).on_click(shift(None)))
                    })
                    .child(
                        icon_button("next", "chevron")
                            .size(12.)
                            .on_click(shift(Some(1))),
                    ),
            )
        });
    let names = (0..7).map(|index| {
        let day = (index + if sundays { 0 } else { 1 }) % 7;
        div()
            .flex_none()
            .w(px(s.cell_width))
            .h(px(s.cell_height * 0.8))
            .flex()
            .items_center()
            .justify_center()
            .child(
                t.text(narrow(day))
                    .text_size(px(s.text * 0.9))
                    .text_color(t.muted)
                    .font_weight(t.weight_title),
            )
    });
    let side = s.cell_width.min(s.cell_height) * 0.9;
    let cells: Vec<gpui::Div> = days
        .iter()
        .map(|day| {
            // On the strip, every day is this week's.
            let in_month = week || day.month() == shown.month();
            let is_today = *day == today;
            let color = if is_today {
                t.on_accent
            } else if in_month {
                t.foreground
            } else {
                t.muted
            };
            div()
                .flex_none()
                .relative()
                .w(px(s.cell_width))
                .h(px(s.cell_height))
                .flex()
                .items_center()
                .justify_center()
                .when(is_today, |cell| {
                    cell.child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                expressive_shape(ShapeKind::Pentagon)
                                    .size(side.max(0.))
                                    .color(t.accent),
                            ),
                    )
                })
                .child(
                    t.text(day.day().to_string())
                        .text_size(px(s.text))
                        .text_color(color)
                        .font_features(tabular())
                        .font_weight(if is_today {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::NORMAL
                        })
                        .when(!(in_month || is_today), |text| text.opacity(0.5)),
                )
        })
        .collect();
    // Seven to a row: a wrapping row would break early on rounding.
    let mut rows = vec![div().flex().children(names)];
    let mut cells = cells.into_iter().peekable();
    while cells.peek().is_some() {
        rows.push(div().flex().children(cells.by_ref().take(7)));
    }
    let grid = div()
        .flex_none()
        .mt(t.space_small)
        .flex()
        .flex_col()
        .children(rows);
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .child(header)
        .child(grid)
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Calendar>(MODULE, "Calendar");
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;
    use serde_json::json;

    #[test]
    fn months_roll_over_years() {
        let today = date(2026, 12, 19);
        assert_eq!(month(today, 0), date(2026, 12, 1));
        assert_eq!(month(today, 1), date(2027, 1, 1));
        assert_eq!(month(today, -12), date(2025, 12, 1));
        assert_eq!(month(today, -24), date(2024, 12, 1));
    }

    #[test]
    fn weeks_start_on_monday_or_sunday() {
        // 1 December 2026 is a Tuesday.
        let first = date(2026, 12, 1);
        let monday = days_from(first, 42, false);
        assert_eq!(monday[0], date(2026, 11, 30));
        assert_eq!(monday.len(), 42);
        assert_eq!(monday[41], date(2027, 1, 10));
        let sunday = days_from(first, 7, true);
        assert_eq!(sunday[0], date(2026, 11, 29));
        assert_eq!(sunday[6], date(2026, 12, 5));
        // A Sunday is the end of a Monday week.
        assert_eq!(
            days_from(date(2026, 12, 20), 7, false)[0],
            date(2026, 12, 14)
        );
    }

    #[test]
    fn sizes_follow_the_widget() {
        // 16 by 15 cells of 16 pixels, less the card's padding of 12 a side.
        let s = sizes(232., 216., false, 8.);
        // min(232 / 7, 216 / 9) * 0.38 = 9.12; * 1.8 = 16.4: 22 at least.
        assert_eq!(s.header, 22.);
        // min(33.14, (216 - 22 - 8) / 6.8 = 27.35).
        assert!((s.cell_height - 27.352_94).abs() < 1e-3);
        assert_eq!(s.cell_width, s.cell_height);
        assert!((s.text - 10.394_12).abs() < 1e-3);
        let s = sizes(232., 88., true, 8.);
        assert!((s.cell_width - 33.142_86).abs() < 1e-3);
    }

    #[test]
    fn reads_the_variant_and_first_day() {
        let value = json!({ "variant": "week", "settings": { "first_day": "sunday" } });
        let placed = Placed::from(&value);
        assert_eq!(placed.variant, "week");
        assert_eq!(placed.text("first_day"), "sunday");
        assert_eq!(narrow(1), "M");
        assert_eq!(narrow(0), "S");
    }
}
