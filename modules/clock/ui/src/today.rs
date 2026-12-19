//! `Today.qml`: the time big inside a shape in the accent color, the one
//! accent here, a cookie unless the `shape` setting picks another or none,
//! with the seconds under the minutes if `seconds` is on; the date above,
//! with how far through the day it is on a thin line, or as a ring around
//! the shape, and a greeting under. Beside it, the weather now, its details,
//! the next hours and days; and the next reminder along the bottom, or the
//! oldest one still due. A tab of the clock panel and the Clock page, not a
//! view the daemon names.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Context, EventEmitter, IntoElement, ParentElement as _, Render, Styled as _, Task,
    Window, div, font, px,
};
use mochi_ui_kit::button::action_button;
use mochi_ui_kit::clock_time::{self, ClockTime, Parts, day_name, month_name, pad};
use mochi_ui_kit::rolling_text::{digit_metrics, rolling_text, tabular};
use mochi_ui_kit::shapes::{Expressive, ShapeKind, expressive_shape};
use mochi_ui_kit::small::progress_bar;
use mochi_ui_kit::stacked_time::{stack_layout, stacked_time};
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::theme::LINE_HEIGHT;
use mochi_ui_kit::wavy::wavy_ring;
use mochi_ui_kit::{ActiveTheme as _, DaemonExt as _, Theme};

use crate::state::{Clock, Weather};
use crate::tabs::ROOM;
use crate::time;
use crate::today_weather::today_weather;

/// What Today tells the panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TodayEvent {
    /// "Add a reminder": the panel opens the calendar on today.
    AddReminder,
}

pub(crate) struct Today {
    clock: Clock,
    weather: Option<Weather>,
    weather_on: bool,
    /// `ClockTime`'s timer: every second with seconds, otherwise every five.
    tick: Task<()>,
}

impl EventEmitter<TodayEvent> for Today {}

impl Today {
    pub(crate) fn new(
        clock: Clock,
        weather: Option<Weather>,
        weather_on: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        let tick = clock_time::tick(cx, clock.seconds);
        Self {
            clock,
            weather,
            weather_on,
            tick,
        }
    }

    /// New states from the panel; redraws only when one changed.
    pub(crate) fn update(
        &mut self,
        clock: &Clock,
        weather: Option<&Weather>,
        weather_on: bool,
        cx: &mut Context<Self>,
    ) {
        if self.clock == *clock && self.weather.as_ref() == weather && self.weather_on == weather_on
        {
            return;
        }
        if clock.seconds != self.clock.seconds {
            self.tick = clock_time::tick(cx, clock.seconds);
        }
        self.clock = clock.clone();
        self.weather = weather.cloned();
        self.weather_on = weather_on;
        cx.notify();
    }
}

fn greeting(hour: u32) -> &'static str {
    match hour {
        5..=11 => "Good morning",
        12..=17 => "Good afternoon",
        18.. => "Good evening",
        _ => "Good night",
    }
}

/// How far through the day `parts` is, from 0 to 1.
fn day_done(parts: &Parts) -> f32 {
    (parts.hours * 3600 + parts.minutes * 60 + parts.seconds) as f32 / 86_400.
}

/// A line of text `size` pixels high, as Qt sets it.
fn line(size: gpui::Pixels) -> f32 {
    f32::from(size) * LINE_HEIGHT
}

/// Under the time and the weather: the reminder's strip.
fn strip(t: &Theme) -> f32 {
    f32::from(t.row_height + t.space_large)
}

impl Today {
    /// The time, in its card.
    fn time_card(&self, parts: &Parts, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = cx.theme().clone();
        let twelve = self.clock.twelve();
        let seconds = self.clock.seconds;
        let progress = self.clock.progress();
        let done = day_done(parts);
        let large = f32::from(t.space_large);
        let medium = f32::from(t.space_medium);
        // design: Today.qml's 216 pixel card
        let width = 216.;
        let height = ROOM - strip(&t) - medium;

        // The date, with how far through the day it is on a line.
        let bar = progress == "line";
        let dates = line(t.text_title)
            + line(t.text_body)
            + if bar {
                line(t.text_caption) + f32::from(t.space_small)
            } else {
                0.
            };
        // The room between the date and the greeting, square.
        let from = large + dates + medium;
        let to = height - large - line(t.text_body) - medium;
        let slot = (width - large * 2.).min(to - from).max(0.);
        let top = from + (to - from - slot) / 2.;

        let none = self.clock.shape() == "none";
        let kind = if none {
            ShapeKind::Squircle
        } else {
            ShapeKind::parse(self.clock.shape())
        };
        let ink = if none { t.foreground } else { t.on_accent };
        let side = if progress == "ring" { slot - 20. } else { slot };
        let (room_width, room_height) = Expressive::new(kind, side, side).room();
        // A wide room, like a pill's, takes the time on one line.
        let one_line = room_width > room_height * 1.4;

        let inside = if one_line {
            let text = parts.time(twelve, seconds);
            // A digit is about 0.62 of the size wide.
            let size = f32::from(t.text_caption)
                .max((room_height * 0.7).min(room_width / (text.chars().count() as f32 * 0.62)));
            rolling_text("today-time", text)
                .color(ink)
                .family(t.display_family.clone())
                .weight(t.weight_title)
                .size(size)
                .into_any_element()
        } else {
            let stack_width = room_width * 0.78;
            let stack_height = room_height * if seconds { 0.7 } else { 0.94 };
            let hours = parts.hour(twelve);
            let minutes = pad(parts.minutes);
            // StackedTime's own size, for the seconds under it.
            let mut numerals = font(t.display_family.clone());
            numerals.weight = t.weight_title;
            numerals.features = tabular();
            let reference = digit_metrics(window, &numerals, px(100.)); // design: a reference size to measure at, never drawn
            let stacked = stack_layout(
                stack_width,
                stack_height,
                reference.digit / 100.,
                (reference.ascent - reference.digit) / 100.,
                reference.zero / 100.,
                hours.chars().count().max(minutes.chars().count()),
                |_| 0.,
                false,
                f32::from(t.text_caption),
            );
            div()
                .flex()
                .flex_col()
                .items_center()
                .child(
                    stacked_time("today-stack", hours, minutes)
                        .color(ink)
                        .size(stack_width, stack_height),
                )
                .when(seconds, |el| {
                    el.child(
                        rolling_text("today-seconds", pad(parts.seconds))
                            .color(if none {
                                t.muted
                            } else {
                                t.on_accent.opacity(0.75)
                            })
                            .family(t.display_family.clone())
                            .weight(t.weight_title)
                            .size(f32::from(t.text_caption).max(stacked.pixel_size * 0.42)),
                    )
                })
                .into_any_element()
        };

        let mut shape = expressive_shape(kind).size(side).color(if none {
            gpui::transparent_black()
        } else {
            t.accent
        });
        shape = shape.child(inside);

        let greeting = if twelve {
            format!("{} · {}", parts_half(parts), greeting(parts.hours))
        } else {
            greeting(parts.hours).to_owned()
        };

        div()
            .relative()
            .flex_none()
            .w(px(width))
            .h(px(height))
            .rounded(t.radius_surface)
            .bg(t.surface)
            .child(
                div()
                    .absolute()
                    .left(t.space_large)
                    .right(t.space_large)
                    .top(t.space_large)
                    .flex()
                    .flex_col()
                    .child(
                        t.text(day_name(parts.day, false))
                            .text_size(t.text_title)
                            .font_weight(t.weight_title)
                            .overflow_hidden()
                            .text_ellipsis(),
                    )
                    .child(
                        t.text(format!("{} {}", parts.date, month_name(parts.month, false)))
                            .text_color(t.muted)
                            .overflow_hidden()
                            .text_ellipsis(),
                    )
                    .when(bar, |el| {
                        el.child(
                            div()
                                .pt(t.space_small)
                                .flex()
                                .items_center()
                                .gap(t.space_small)
                                .child(
                                    progress_bar("today-done", done)
                                        .flex_1()
                                        .w_auto()
                                        // design: Today.qml's 3 pixel line
                                        .h(px(3.)),
                                )
                                .child(
                                    t.text(format!("{}%", (done * 100.).floor() as i32))
                                        .text_size(t.text_caption)
                                        .text_color(t.muted)
                                        .font_features(tabular()),
                                ),
                        )
                    }),
            )
            .child(
                div()
                    .absolute()
                    .left(px((width - slot) / 2.))
                    .top(px(top))
                    .w(px(slot))
                    .h(px(slot))
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(progress == "ring", |el| {
                        el.child(
                            div().absolute().inset_0().child(
                                wavy_ring("today-ring", done)
                                    .size(slot)
                                    .thickness(4.) // design: Today.qml's ring
                                    .wavy(false)
                                    .color(t.foreground),
                            ),
                        )
                    })
                    .child(shape),
            )
            .child(
                t.text(greeting)
                    .absolute()
                    .left(t.space_large)
                    .right(t.space_large)
                    .bottom(t.space_large)
                    .text_color(t.muted)
                    .font_weight(t.weight_label)
                    .overflow_hidden()
                    .text_ellipsis(),
            )
            .into_any_element()
    }

    /// The next reminder, and adding one.
    fn reminder(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = cx.theme().clone();
        let twelve = self.clock.twelve();
        let now = time::now();
        let next = self.clock.next().cloned();
        let due = next
            .as_ref()
            .is_some_and(|next| next.when().timestamp() <= now.timestamp());
        let subtitle = next.as_ref().map(|next| {
            let at = next.at();
            let clock = time::time(&at, twelve);
            let today = time::same_day(&at, &now);
            let day = if today {
                clock.clone()
            } else {
                format!("{}, {clock}", time::short_date(&at))
            };
            if due {
                format!("Due {} · {day}", time::relative(&at, &now))
            } else if next.snoozed.is_some() {
                format!(
                    "{day} · snoozed, back {}",
                    time::relative(&next.when(), &now)
                )
            } else {
                let day = if today {
                    format!("Today, {clock}")
                } else {
                    day
                };
                format!("{day} · {}", time::relative(&at, &now))
            }
        });
        let id = next.as_ref().map(|next| next.id_arg()).unwrap_or_default();
        div()
            .flex_none()
            .w_full()
            .h(px(strip(&t)))
            .rounded(t.radius_surface)
            .bg(t.surface)
            .flex()
            .items_center()
            .px(t.space_medium)
            .gap(t.space_medium)
            .child(
                div()
                    .flex_none()
                    .size(t.control_height)
                    .rounded_full()
                    .bg(t.raised)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        // design: Today.qml's 18 pixel bell
                        symbol("notifications")
                            .size(18.)
                            .color(if due { t.foreground } else { t.muted })
                            .filled(due),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        t.text(
                            next.as_ref()
                                .map_or("No reminders coming up".to_owned(), |next| {
                                    next.text.clone()
                                }),
                        )
                        .text_color(if next.is_some() {
                            t.foreground
                        } else {
                            t.muted
                        })
                        .font_weight(if next.is_some() {
                            t.weight_label
                        } else {
                            t.weight_body
                        })
                        .overflow_hidden()
                        .text_ellipsis(),
                    )
                    .when_some(subtitle, |el, subtitle| {
                        el.child(
                            t.text(subtitle)
                                .text_size(t.text_caption)
                                .text_color(t.muted)
                                .overflow_hidden()
                                .text_ellipsis(),
                        )
                    }),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(t.space_small)
                    .when(due, |el| {
                        el.child(
                            action_button("today-done", window, cx)
                                .text("Done")
                                .icon("check")
                                .on_click(move |_, _, cx| {
                                    cx.daemon().command("clock", "done", [id.clone()]);
                                }),
                        )
                    })
                    .child(
                        action_button("today-add", window, cx)
                            .text("Add a reminder")
                            .icon("add")
                            .on_click(cx.listener(|_, _, _, cx| {
                                cx.emit(TodayEvent::AddReminder);
                            })),
                    ),
            )
            .into_any_element()
    }
}

fn parts_half(parts: &Parts) -> &'static str {
    if parts.hours < 12 { "AM" } else { "PM" }
}

impl Render for Today {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let parts = ClockTime::here().parts();
        let height = ROOM - strip(&t) - f32::from(t.space_medium);
        let time_card = self.time_card(&parts, window, cx);
        let weather = today_weather(
            self.weather.as_ref(),
            self.weather_on,
            self.clock.twelve(),
            window,
            cx,
        );
        let reminder = self.reminder(window, cx);
        div()
            .size_full()
            .flex()
            .flex_col()
            .justify_between()
            .child(
                div()
                    .flex_none()
                    .w_full()
                    .h(px(height))
                    .flex()
                    .gap(t.space_medium)
                    .child(time_card)
                    .child(div().flex_1().min_w_0().h_full().child(weather)),
            )
            .child(reminder)
    }
}

/// A helper component, not a view the daemon names: nothing to register.
pub(crate) fn register(_reg: &mut mochi_ui_kit::Registry) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn greetings_follow_the_hour() {
        assert_eq!(greeting(4), "Good night");
        assert_eq!(greeting(5), "Good morning");
        assert_eq!(greeting(11), "Good morning");
        assert_eq!(greeting(12), "Good afternoon");
        assert_eq!(greeting(17), "Good afternoon");
        assert_eq!(greeting(18), "Good evening");
        assert_eq!(greeting(23), "Good evening");
        assert_eq!(greeting(0), "Good night");
    }

    #[test]
    fn the_day_runs_from_zero_to_one() {
        let noon = Parts {
            hours: 12,
            ..Parts::default()
        };
        assert_eq!(day_done(&noon), 0.5);
        assert_eq!(day_done(&Parts::default()), 0.);
    }
}
