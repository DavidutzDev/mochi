//! `Clock.qml`: the clock widget's looks with the time in numerals, here or
//! in another time zone, growing with the widget, their digits rolling as
//! they change. Digital: the time big over the date. Stacked: the hour
//! over the minutes and the date under. Shape: the time inside a shape in
//! the accent color, a cookie unless the `shape` setting picks another.
//! Minimal: the time and the date on one line, without a card. Digital and
//! stacked can sit in a shape too, and start without one. The analog and
//! world looks have views of their own.
//!
//! The minimal look's soft halo (a `MultiEffect` shadow in the background's
//! color around the text) is dropped: gpui has no blur on text.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Context, FontWeight, Hsla, IntoElement, ParentElement as _, Render, SharedString,
    Styled as _, Task, Window, container_query, div, font, px,
};
use mochi_ui_kit::clock_time::{self, ClockTime, Parts, pad};
use mochi_ui_kit::rolling_text::{digit_metrics, rolling_text, tabular};
use mochi_ui_kit::shapes::{Expressive, ShapeKind, expressive_shape};
use mochi_ui_kit::stacked_time::stacked_time;
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, Theme, Value, ViewInit};

use crate::MODULE;
use crate::frame::Placed;

/// The looks this view draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Look {
    Digital,
    Stacked,
    Shape,
    Minimal,
}

impl Look {
    pub(crate) fn parse(variant: &str) -> Self {
        match variant {
            "stacked" => Self::Stacked,
            "shape" => Self::Shape,
            "minimal" => Self::Minimal,
            _ => Self::Digital,
        }
    }
}

pub(crate) struct Clock {
    placed: Placed,
    clock: ClockTime,
    look: Look,
    seconds: bool,
    _tick: Task<()>,
}

impl Clock {
    fn read(&mut self, value: &Value, cx: &mut Context<Self>) {
        self.placed = Placed::from(value);
        self.look = Look::parse(&self.placed.variant);
        self.clock = ClockTime::new(value, self.placed.text("timezone"));
        // Only the digital look has them.
        let seconds = self.look == Look::Digital && self.placed.flag("seconds") == Some(true);
        if seconds != self.seconds {
            self.seconds = seconds;
            self._tick = clock_time::tick_on_turn(cx, seconds);
        }
    }
}

impl MochiView for Clock {
    fn new(value: &Value, _init: ViewInit, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut view = Self {
            placed: Placed::default(),
            clock: ClockTime::here(),
            look: Look::Digital,
            seconds: false,
            _tick: clock_time::tick_on_turn(cx, false),
        };
        view.read(value, cx);
        view
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.read(value, cx);
        cx.notify();
    }
}

/// The date, and the zone's city when it isn't this computer's.
pub(crate) fn dated(clock: &ClockTime, parts: &Parts, short: bool) -> String {
    if clock.unknown {
        return format!("{}: no such time zone", clock.zone);
    }
    let date = parts.date(short);
    if clock.zone.is_empty() {
        date
    } else {
        format!("{date} · {}", clock.city())
    }
}

/// The digital look's numerals: as big as the widget allows, by height and
/// by width. "AM" takes about a digit and a half more, at a third of the
/// size.
pub(crate) fn digital_size(width: f32, height: f32, chars: usize, twelve: bool, date: bool) -> f32 {
    let by_height = height * if date { 0.55 } else { 0.8 };
    let by_width = width / (chars as f32 * 0.62 + if twelve { 0.75 } else { 0. });
    by_height.min(by_width).max(12.)
}

/// The minimal look's size: as big as the height allows, and smaller when
/// the line wouldn't fit across. A digit is about 0.6 of the size, and the
/// date's letters about 0.55 of a third of it. Whole pixels, as QML's
/// `int`.
pub(crate) fn minimal_size(
    width: f32,
    height: f32,
    chars: usize,
    twelve: bool,
    date_chars: usize,
    caption: f32,
) -> f32 {
    let across =
        chars as f32 * 0.6 + if twelve { 0.8 } else { 0. } + (date_chars as f32 * 0.55 + 1.) * 0.3;
    (height * 0.8).min(width / across).max(caption).trunc()
}

/// What the layout pass needs, worked out in render.
#[derive(Clone)]
struct Face {
    look: Look,
    twelve: bool,
    with_date: bool,
    /// Digital or stacked in a shape, or the shape look's shape.
    shape: Option<ShapeKind>,
    /// The time with the seconds for the digital look.
    time: String,
    short_time: String,
    half: &'static str,
    hour: String,
    minutes: String,
    date: String,
    short_date: String,
}

/// A line of text whose box is its font's ascent and descent, so its
/// baseline sits `ascent` down, as Qt's `Text` has it.
fn tight(
    text: impl Into<SharedString>,
    family: SharedString,
    weight: FontWeight,
    size: f32,
    color: Hsla,
    window: &Window,
) -> (gpui::Div, f32) {
    let mut face = font(family.clone());
    face.weight = weight;
    let metrics = digit_metrics(window, &face, px(size));
    let el = div()
        .flex_none()
        .font_family(family)
        .font_weight(weight)
        .text_size(px(size))
        .line_height(px(metrics.line()))
        .text_color(color)
        .whitespace_nowrap()
        .child(text.into());
    (el, metrics.ascent)
}

/// The numerals' ascent at `size`, as `RollingText` sets them.
fn numerals_ascent(t: &Theme, weight: FontWeight, size: f32, window: &Window) -> f32 {
    let mut face = font(t.display_family.clone());
    face.weight = weight;
    face.features = tabular();
    digit_metrics(window, &face, px(size)).ascent
}

fn body(face: &Face, width: f32, height: f32, t: &Theme, window: &Window) -> AnyElement {
    match face.look {
        Look::Digital | Look::Stacked => numerals(face, width, height, t, window),
        Look::Shape => shaped(face, width, height, t, window),
        Look::Minimal => minimal(face, width, height, t, window),
    }
}

/// Digital and stacked, on the card or in a shape.
fn numerals(face: &Face, width: f32, height: f32, t: &Theme, window: &Window) -> AnyElement {
    let shaped = face.shape.is_some();
    let ink = if shaped { t.on_accent } else { t.foreground };
    let faint = if shaped {
        t.on_accent.opacity(0.75)
    } else {
        t.muted
    };
    // Where they draw: the widget, or the shape's room.
    let (area_w, area_h) = match face.shape {
        Some(kind) => Expressive::new(kind, width, height).room(),
        None => (width, height),
    };
    let inner: AnyElement = if face.look == Look::Stacked {
        stacked_time("stacked", face.hour.clone(), face.minutes.clone())
            .date(if face.with_date {
                face.short_date.clone()
            } else {
                String::new()
            })
            .color(ink)
            .date_color(faint)
            .into_any_element()
    } else {
        let size = digital_size(
            area_w,
            area_h,
            face.time.chars().count(),
            face.twelve,
            face.with_date,
        );
        let ascent = numerals_ascent(t, t.weight_title, size, window);
        let half = face.twelve.then(|| {
            let (half, half_ascent) = tight(
                face.half,
                t.font_family.clone(),
                t.weight_title,
                (size * 0.3).max(10.),
                faint,
                window,
            );
            half.mt(px(ascent - half_ascent))
        });
        let row = div()
            .flex()
            .items_start()
            .gap(t.space_small)
            .when(shaped, |row| row.justify_center())
            .child(
                rolling_text("time", face.time.clone())
                    .size(size)
                    .color(ink)
                    .family(t.display_family.clone())
                    .weight(t.weight_title),
            )
            .children(half);
        let date = face.with_date.then(|| {
            t.text(face.date.clone())
                .w_full()
                .overflow_hidden()
                .text_ellipsis()
                .text_size(px((size * 0.24).max(t.text_caption.into())))
                .text_color(faint)
                .when(shaped, |date| date.text_center())
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .justify_center()
            .gap(px(2.)) // design: Clock.qml's column spacing
            .child(row)
            .children(date)
            .into_any_element()
    };
    div()
        .size_full()
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .when_some(face.shape, |el, kind| {
            el.child(
                div()
                    .absolute()
                    .inset_0()
                    .child(expressive_shape(kind).fill().color(t.accent)),
            )
        })
        .child(div().flex_none().w(px(area_w)).h(px(area_h)).child(inner))
        .into_any_element()
}

/// The shape look: the accent is the shape; the time sits in it in the
/// accent's ink. Without a shape, the time is in the text's color, as big
/// as a squircle's room.
fn shaped(face: &Face, width: f32, height: f32, t: &Theme, window: &Window) -> AnyElement {
    let kind = face.shape.unwrap_or(ShapeKind::Squircle);
    let ink = if face.shape.is_some() {
        t.on_accent
    } else {
        t.foreground
    };
    let (room_w, room_h) = Expressive::new(kind, width, height).room();
    let caption = f32::from(t.text_caption);
    // Across the shape's room, and up to half its height, leaving room
    // for AM or PM.
    let size = (room_h * 0.5)
        .min(room_w / (face.short_time.chars().count() as f32 * 0.62))
        .max(caption);
    let half = face.twelve.then(|| {
        tight(
            face.half,
            t.font_family.clone(),
            t.weight_title,
            (room_h * 0.14).max(caption),
            ink,
            window,
        )
        .0
    });
    let column = div()
        .flex()
        .flex_col()
        .items_center()
        .child(
            rolling_text("time", face.short_time.clone())
                .size(size)
                .color(ink)
                .family(t.display_family.clone())
                .weight(t.weight_title),
        )
        .children(half);
    div()
        .size_full()
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .when(face.shape.is_some(), |el| {
            el.child(
                div()
                    .absolute()
                    .inset_0()
                    .child(expressive_shape(kind).fill().color(t.accent)),
            )
        })
        .child(column)
        .into_any_element()
}

/// The minimal look: the time and the date on one line, on the wallpaper.
fn minimal(face: &Face, width: f32, height: f32, t: &Theme, window: &Window) -> AnyElement {
    let date = if face.with_date {
        face.date.as_str()
    } else {
        ""
    };
    let size = minimal_size(
        width,
        height,
        face.short_time.chars().count(),
        face.twelve,
        date.chars().count(),
        t.text_caption.into(),
    );
    let rest: Vec<&str> = [if face.twelve { face.half } else { "" }, date]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect();
    let rest = rest.join("  ");
    let ascent = numerals_ascent(t, t.weight_body, size, window);
    let tail = (!rest.is_empty()).then(|| {
        let (text, small_ascent) = tight(
            rest,
            t.font_family.clone(),
            t.weight_label,
            (size * 0.3).max(t.text_caption.into()),
            t.foreground,
            window,
        );
        // The rest on the time's baseline.
        text.min_w_0()
            .overflow_hidden()
            .text_ellipsis()
            .mt(px(ascent - small_ascent))
    });
    div()
        .size_full()
        .flex()
        .items_center()
        .child(
            div()
                .w_full()
                .flex()
                .items_start()
                .gap(px(size * 0.3))
                .child(
                    rolling_text("time", face.short_time.clone())
                        .size(size)
                        .family(t.display_family.clone())
                        .weight(t.weight_body),
                )
                .children(tail),
        )
        .into_any_element()
}

impl Render for Clock {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let parts = self.clock.parts();
        let twelve = self.placed.text("hours") == "12";
        // Off only when set to false.
        let with_date = self.placed.flag("date") != Some(false);
        let named = self.placed.text("shape");
        let setting = (!named.is_empty()).then_some(named);
        let shape = match self.look {
            Look::Digital | Look::Stacked => {
                setting.filter(|name| *name != "none").map(ShapeKind::parse)
            }
            Look::Shape => match setting {
                Some("none") => None,
                Some(name) => Some(ShapeKind::parse(name)),
                None => Some(ShapeKind::Cookie),
            },
            Look::Minimal => None,
        };
        let face = Face {
            look: self.look,
            twelve,
            with_date,
            shape,
            time: parts.time(twelve, self.seconds),
            short_time: parts.time(twelve, false),
            half: parts.half(),
            hour: parts.hour(twelve),
            minutes: pad(parts.minutes),
            date: dated(&self.clock, &parts, false),
            short_date: dated(&self.clock, &parts, true),
        };
        container_query(move |size, window, cx| {
            body(
                &face,
                size.width.into(),
                size.height.into(),
                cx.theme(),
                window,
            )
        })
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Clock>(MODULE, "Clock");
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn looks_from_the_variant() {
        assert_eq!(Look::parse(""), Look::Digital);
        assert_eq!(Look::parse("digital"), Look::Digital);
        assert_eq!(Look::parse("stacked"), Look::Stacked);
        assert_eq!(Look::parse("shape"), Look::Shape);
        assert_eq!(Look::parse("minimal"), Look::Minimal);
    }

    #[test]
    fn the_date_names_another_zone() {
        let parts = Parts {
            hours: 9,
            minutes: 5,
            seconds: 0,
            day: 3,
            date: 7,
            month: 9,
            year: 2026,
        };
        let here = ClockTime::here();
        assert_eq!(dated(&here, &parts, false), "Wednesday, 7 October");
        let state = json!({ "zones": { "America/New_York": -14400 } });
        let there = ClockTime::new(&state, "America/New_York");
        assert_eq!(dated(&there, &parts, true), "Wed 7 Oct · New York");
        let state = json!({ "unknownZones": ["Mars/Base"] });
        let nowhere = ClockTime::new(&state, "Mars/Base");
        assert_eq!(
            dated(&nowhere, &parts, false),
            "Mars/Base: no such time zone"
        );
    }

    #[test]
    fn sizes_from_the_widget() {
        // 14 by 7 cells less padding: 200 by 88. "09:05": 5 characters.
        assert!((digital_size(200., 88., 5, false, true) - 48.4).abs() < 1e-4);
        // Narrow: 100 / (5 * 0.62 + 0.75) = 25.97.
        assert!((digital_size(100., 88., 5, true, true) - 25.974).abs() < 1e-3);
        assert_eq!(digital_size(10., 10., 5, false, true), 12.);
        // Minimal, 20 by 5 cells, no padding: 320 by 80. "09:05" and the
        // 20-character date: 320 / (3 + (11 + 1) * 0.3 = 6.6) = 48.48.
        assert_eq!(minimal_size(320., 80., 5, false, 20, 12.), 48.);
        assert_eq!(minimal_size(320., 20., 5, false, 20, 12.), 16.);
    }

    #[test]
    fn reads_the_tour_payload() {
        let value = json!({
            "zones": {},
            "settings": { "timezone": "", "hours": "24", "seconds": true, "date": true },
            "instance": "tour"
        });
        let placed = Placed::from(&value);
        assert_eq!(Look::parse(&placed.variant), Look::Digital);
        assert_eq!(placed.text("hours"), "24");
        assert_eq!(placed.flag("date"), Some(true));
    }
}
