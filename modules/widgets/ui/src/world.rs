//! `World.qml`: the clock widget's world look. A line for each zone in
//! `zones`, up to four, with the city, how far ahead or behind this
//! computer it is, and its time. The widgets module reads each zone's
//! offset from the system, as for the other looks. A day that isn't today
//! here stands out in the text's color and weight: it's what's easiest to
//! get wrong.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Context, IntoElement, ParentElement as _, Render, Styled as _, Task, Window,
    container_query, div, font, px,
};
use jiff::civil::Date;
use jiff::{Timestamp, Zoned};
use mochi_ui_kit::clock_time::{self, ClockTime, Parts};
use mochi_ui_kit::rolling_text::{digit_metrics, rolling_text, tabular};
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, Theme, Value, ViewInit};

use crate::MODULE;
use crate::frame::Placed;
use crate::place::js_round;

/// The most zones the look shows.
const MOST: usize = 4;

pub(crate) struct World {
    /// The module's state, for the zones' offsets.
    state: Value,
    twelve: bool,
    zones: Vec<String>,
    _tick: Task<()>,
}

/// The `zones` setting read like the module reads it: commas or spaces
/// between, or a list.
pub(crate) fn zones(value: Option<&Value>) -> Vec<String> {
    let list: Vec<String> = match value {
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| match item {
                Value::String(text) => text.clone(),
                other => other.to_string(),
            })
            .collect(),
        Some(Value::String(text)) => text
            .split(|c: char| c == ',' || c.is_whitespace())
            .map(str::to_owned)
            .collect(),
        Some(Value::Null) | None => Vec::new(),
        Some(other) => vec![other.to_string()],
    };
    list.into_iter()
        .map(|zone| zone.trim().to_owned())
        .filter(|zone| !zone.is_empty())
        .take(MOST)
        .collect()
}

/// Days from here's date to the zone's: -1, 0 or 1.
pub(crate) fn days(here: &Parts, there: &Parts) -> i64 {
    let date = |parts: &Parts| {
        Date::new(parts.year as i16, (parts.month + 1) as i8, parts.date as i8).ok()
    };
    match (date(here), date(there)) {
        (Some(ours), Some(theirs)) => (theirs - ours).get_days().into(),
        _ => 0,
    }
}

/// Hours and minutes ahead of here, like "+9 h" or "−4 h 30", from the
/// offsets in seconds.
pub(crate) fn ahead(local: i64, offset: Option<i64>) -> String {
    let difference = js_round((offset.unwrap_or(local) - local) as f32 / 60.) as i64;
    if difference == 0 {
        return "Same time".into();
    }
    let hours = difference.abs() / 60;
    let minutes = difference.abs() % 60;
    let sign = if difference > 0 { "+" } else { "\u{2212}" };
    if minutes > 0 {
        format!("{sign}{hours} h {minutes}")
    } else {
        format!("{sign}{hours} h")
    }
}

fn day_word(days: i64) -> &'static str {
    if days > 0 {
        "Tomorrow"
    } else if days < 0 {
        "Yesterday"
    } else {
        "Today"
    }
}

impl World {
    fn read(&mut self, value: &Value) {
        let placed = Placed::from(value);
        self.twelve = placed.text("hours") == "12";
        self.zones = zones(placed.get("zones"));
        self.state = value.clone();
    }
}

impl MochiView for World {
    fn new(value: &Value, _init: ViewInit, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut view = Self {
            state: Value::Null,
            twelve: false,
            zones: Vec::new(),
            _tick: clock_time::tick_on_turn(cx, false),
        };
        view.read(value);
        view
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.read(value);
        cx.notify();
    }
}

/// One zone's line, worked out in render.
#[derive(Clone)]
struct Line {
    city: String,
    known: bool,
    days: i64,
    note: String,
    time: String,
    half: &'static str,
}

fn line(state: &Value, zone: &str, now: &Zoned, twelve: bool) -> Line {
    let here = ClockTime::here().parts_at(now.timestamp());
    let clock = ClockTime::new(state, zone);
    let there = clock.parts_at(now.timestamp());
    let days = days(&here, &there);
    let local = i64::from(now.offset().seconds());
    let note = if clock.unknown {
        "No such time zone".to_owned()
    } else if !clock.known() {
        "Reading the time zone".to_owned()
    } else {
        format!("· {}", ahead(local, clock.offset))
    };
    Line {
        city: clock.city(),
        known: clock.known(),
        days,
        note,
        time: there.time(twelve, false),
        half: there.half(),
    }
}

fn row(
    index: usize,
    line: &Line,
    width: f32,
    height: f32,
    twelve: bool,
    t: &Theme,
    window: &Window,
) -> AnyElement {
    // The time's size, from the row's height, and narrower rows.
    let size = (height * 0.62)
        .min(t.text_display.into())
        .min(width * 0.16)
        .max(t.text_body.into())
        .trunc();
    let city = t
        .text(line.city.clone())
        .w_full()
        .overflow_hidden()
        .text_ellipsis()
        .font_weight(t.weight_title)
        .text_size(px((size * 0.42)
            .min(t.text_headline.into())
            .max(t.text_body.into())));
    let caption = div()
        .w_full()
        .flex()
        .gap(t.space_tiny)
        .when(line.known, |caption| {
            caption.child(
                t.text(day_word(line.days))
                    .flex_none()
                    .text_size(t.text_caption)
                    .text_color(if line.days != 0 {
                        t.foreground
                    } else {
                        t.muted
                    })
                    .font_weight(if line.days != 0 {
                        t.weight_title
                    } else {
                        t.weight_body
                    }),
            )
        })
        .child(
            t.text(line.note.clone())
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .text_size(t.text_caption)
                .text_color(t.muted),
        );
    let clock = line.known.then(|| {
        let mut numerals = font(t.display_family.clone());
        numerals.weight = t.weight_title;
        numerals.features = tabular();
        let ascent = digit_metrics(window, &numerals, px(size)).ascent;
        let half_size = (size * 0.3).max(t.text_caption.into());
        let mut small = font(t.font_family.clone());
        small.weight = t.weight_title;
        let small = digit_metrics(window, &small, px(half_size));
        div()
            .flex_none()
            .flex()
            .items_start()
            .gap(t.space_tiny)
            .child(
                rolling_text(("zone", index), line.time.clone())
                    .size(size)
                    .family(t.display_family.clone())
                    .weight(t.weight_title),
            )
            .when(twelve, |el| {
                el.child(
                    t.text(line.half)
                        .mt(px(ascent - small.ascent))
                        .line_height(px(small.line()))
                        .text_size(px(half_size))
                        .text_color(t.muted)
                        .font_weight(t.weight_title),
                )
            })
    });
    div()
        .flex_none()
        .w_full()
        .h(px(height))
        .flex()
        .items_center()
        .gap(t.space_small)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(city)
                .child(caption),
        )
        .children(clock)
        .into_any_element()
}

impl Render for World {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let now = Timestamp::now().to_zoned(jiff::tz::TimeZone::system());
        let twelve = self.twelve;
        let lines: Vec<Line> = self
            .zones
            .iter()
            .map(|zone| line(&self.state, zone, &now, twelve))
            .collect();
        container_query(move |size, window, cx| {
            let t = cx.theme();
            let (width, height) = (f32::from(size.width), f32::from(size.height));
            if lines.is_empty() {
                return div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        t.text("Add time zones, like Europe/London, in its settings")
                            .whitespace_normal()
                            .text_center()
                            .text_color(t.muted),
                    )
                    .into_any_element();
            }
            let count = lines.len() as f32;
            let row_height = (height - f32::from(t.space_small) * (count - 1.)) / count;
            div()
                .size_full()
                .flex()
                .flex_col()
                .gap(t.space_small)
                .children(
                    lines.iter().enumerate().map(|(index, line)| {
                        row(index, line, width, row_height, twelve, t, window)
                    }),
                )
                .into_any_element()
        })
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<World>(MODULE, "World");
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn zones_from_text_or_a_list() {
        assert_eq!(
            zones(Some(&json!("Europe/London, Asia/Tokyo  America/New_York"))),
            vec!["Europe/London", "Asia/Tokyo", "America/New_York"]
        );
        assert_eq!(
            zones(Some(&json!(["UTC", " A/B ", "", "C/D", "E/F", "G/H"]))),
            vec!["UTC", "A/B", "C/D", "E/F"]
        );
        assert!(zones(None).is_empty());
        assert!(zones(Some(&json!(""))).is_empty());
    }

    #[test]
    fn ahead_in_hours_and_minutes() {
        assert_eq!(ahead(3600, Some(3600)), "Same time");
        assert_eq!(ahead(3600, None), "Same time");
        assert_eq!(ahead(3600, Some(32400 + 3600)), "+9 h");
        assert_eq!(ahead(3600, Some(-12600 - 3600 + 3600)), "\u{2212}4 h 30");
        assert_eq!(ahead(0, Some(19800)), "+5 h 30");
    }

    #[test]
    fn days_across_midnight() {
        let at = |year, month, date| Parts {
            year,
            month,
            date,
            ..Parts::default()
        };
        assert_eq!(days(&at(2026, 11, 31), &at(2027, 0, 1)), 1);
        assert_eq!(days(&at(2026, 11, 19), &at(2026, 11, 18)), -1);
        assert_eq!(days(&at(2026, 11, 19), &at(2026, 11, 19)), 0);
    }

    #[test]
    fn reads_the_widget_payload() {
        let value = json!({
            "zones": { "Asia/Tokyo": 32400 },
            "settings": { "zones": "Asia/Tokyo, Europe/Paris", "hours": "12" },
            "instance": "w4",
            "variant": "world"
        });
        let now = Timestamp::from_second(1_800_000_000)
            .unwrap_or(Timestamp::UNIX_EPOCH)
            .to_zoned(jiff::tz::TimeZone::UTC);
        let tokyo = line(&value, "Asia/Tokyo", &now, true);
        assert_eq!(tokyo.city, "Tokyo");
        assert!(tokyo.known);
        let paris = line(&value, "Europe/Paris", &now, true);
        assert!(!paris.known);
        assert_eq!(paris.note, "Reading the time zone");
    }
}
