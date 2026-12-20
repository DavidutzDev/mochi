//! `Calendar.qml`: the Calendar tab. A month on the left, today in an
//! accent pentagon as on the calendar widgets, the one accent here, and a
//! dot under each day with reminders; the picked day's reminders on the
//! right, with a field to add one. The arrows move the picked day while the
//! month has the keyboard, Page Up and Page Down turn the month, Home goes
//! back to today, and Enter goes to the time field.
//!
//! A tab of the clock panel and the Clock page: built with
//! [`Calendar::new`] and fed the clock module's state with
//! [`Calendar::update`]. Registered too, as `clock/Calendar` with
//! `{"state": ..., "adding": bool}`, so it shows alone.

use std::collections::HashMap;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _,
    IntoElement, KeyDownEvent, ParentElement as _, Render, StatefulInteractiveElement as _,
    StrikethroughStyle, Styled as _, Subscription, Task, Window, div, px,
};
use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{ToSpan as _, Zoned};
use mochi_ui_kit::button::{Tone, action_button};
use mochi_ui_kit::clock_time::{self, day_name, month_name};
use mochi_ui_kit::rolling_text::tabular;
use mochi_ui_kit::scroll::scroll_area;
use mochi_ui_kit::shapes::{ShapeKind, expressive_shape};
use mochi_ui_kit::theme::LINE_HEIGHT;
use mochi_ui_kit::{
    ActiveTheme as _, Daemon, DaemonExt as _, MochiView, Registry, Theme, Value, ViewInit, payload,
};
use serde::Deserialize;

use crate::MODULE;
use crate::field::{Field, FieldEvent};
use crate::state::Reminder;
use crate::tabs::ROOM;
use crate::time;

/// The month's width; the day takes the rest.
const MONTH_WIDTH: f32 = 300.; // design: Calendar.qml's monthView
/// The picked day's circle, today's pentagon and the reminder dot.
const PICKED: f32 = 34.; // design: Calendar.qml's picked day
const TODAY: f32 = 28.; // design: Calendar.qml's pentagon
const DOT: f32 = 4.; // design: Calendar.qml's dot
/// How far the dot sits under the middle, and the number over it.
const DOT_OFFSET: f32 = 9.; // design: Calendar.qml's verticalCenterOffset
const LIFT: f32 = 2.; // design: Calendar.qml's number offset

/// What this tab reads of the clock module's state.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Clock {
    /// "12" or "24".
    hours: String,
    /// "monday" or "sunday".
    first_day: String,
    reminders: Vec<Reminder>,
}

impl Clock {
    fn twelve(&self) -> bool {
        self.hours == "12"
    }

    fn sunday_first(&self) -> bool {
        self.first_day == "sunday"
    }

    /// The reminders by day, as "2026-10-21".
    fn by_day(&self) -> HashMap<String, Vec<&Reminder>> {
        let mut days: HashMap<String, Vec<&Reminder>> = HashMap::new();
        for reminder in &self.reminders {
            days.entry(time::iso_date(&reminder.at()))
                .or_default()
                .push(reminder);
        }
        days
    }
}

/// The registered view's payload: what Panel.qml gives the tab.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Payload {
    state: Option<Value>,
    adding: bool,
}

/// `date` at midnight here, for the helpers that take a time.
fn zoned(date: Date) -> Zoned {
    date.to_zoned(TimeZone::system())
        .unwrap_or_else(|_| time::now())
}

/// "2026-10-21".
fn iso(date: Date) -> String {
    format!("{}-{:02}-{:02}", date.year(), date.month(), date.day())
}

/// The first day on the grid: the start of the week the month starts in.
fn first_cell(year: i16, month: i8, sunday_first: bool) -> Date {
    let start = Date::new(year, month, 1).unwrap_or_default();
    let weekday = i64::from(start.weekday().to_sunday_zero_offset());
    let back = (weekday - if sunday_first { 0 } else { 1 } + 7) % 7;
    start.checked_sub(back.days()).unwrap_or(start)
}

/// The same day `months` away, or that month's last day when it's shorter.
fn turn(date: Date, months: i64) -> Date {
    date.checked_add(months.months()).unwrap_or(date)
}

/// `date` moved by `days`.
fn shift(date: Date, days: i64) -> Date {
    date.checked_add(days.days()).unwrap_or(date)
}

/// The weekday initials, from the first day of the week.
fn initials(sunday_first: bool) -> [String; 7] {
    std::array::from_fn(|index| {
        let day = (index as u32 + if sunday_first { 0 } else { 1 }) % 7;
        day_name(day, false).chars().take(1).collect()
    })
}

/// "Today · 1 reminder", "In 3 days · No reminders".
fn summary(count: usize, days: i64) -> String {
    let reminders = match count {
        0 => "No reminders".to_owned(),
        1 => "1 reminder".to_owned(),
        _ => format!("{count} reminders"),
    };
    let when = match days {
        0 => "Today".to_owned(),
        1 => "Tomorrow".to_owned(),
        -1 => "Yesterday".to_owned(),
        _ if days > 0 => format!("In {days} days"),
        _ => format!("{} days ago", -days),
    };
    format!("{when} · {reminders}")
}

/// What the time field starts with: the next hour today, nine in the
/// morning another day.
fn suggested(picked: Date, now: &Zoned, twelve: bool) -> String {
    let hour = if picked == now.date() {
        (i64::from(now.hour()) + 1).min(23)
    } else {
        9
    };
    let at = Date::new(2000, 1, 1)
        .unwrap_or_default()
        .at(hour as i8, 0, 0, 0)
        .to_zoned(TimeZone::UTC)
        .unwrap_or_else(|_| now.clone());
    time::time(&at, twelve)
}

/// A reminder's state under its text: done, due, or snoozed.
fn reminder_note(reminder: &Reminder, now_s: f64, twelve: bool) -> Option<String> {
    if reminder.done {
        return Some("Done".into());
    }
    if reminder.due() <= now_s {
        return Some("Due".into());
    }
    reminder.snoozed.map(|snoozed| {
        format!(
            "Snoozed until {}",
            time::time(&time::local(snoozed), twelve)
        )
    })
}

/// What adding found wrong, or the reminder's `remind` arguments.
fn check(
    picked: Date,
    typed_time: &str,
    what: &str,
    now: &Zoned,
    twelve: bool,
) -> Result<[String; 3], (&'static str, Wrong)> {
    let Some((hours, minutes)) = time::parse_time(typed_time) else {
        let problem = if twelve {
            "A time like 6:30 PM"
        } else {
            "A time like 18:30"
        };
        return Err((problem, Wrong::Time));
    };
    let at = picked
        .at(hours as i8, minutes as i8, 0, 0)
        .to_zoned(TimeZone::system())
        .map(|at| at.timestamp().as_millisecond())
        .unwrap_or(0);
    if at < now.timestamp().as_millisecond() - 60_000 {
        return Err(("That time has passed", Wrong::Time));
    }
    let what = what.trim();
    if what.is_empty() {
        return Err(("Write what to remind you of", Wrong::What));
    }
    Ok([
        iso(picked),
        format!("{hours:02}:{minutes:02}"),
        what.to_owned(),
    ])
}

/// Which field to go back to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wrong {
    Time,
    What,
}

pub(crate) struct Calendar {
    /// The state the registered view was given; `None` reads the module's.
    given: Option<Value>,
    /// Registered and shown alone, rather than a tab the panel feeds.
    standalone: bool,
    clock: Clock,
    picked: Date,
    problem: String,
    time_field: Entity<Field>,
    what_field: Entity<Field>,
    /// The month, one tab stop that the arrows move inside.
    grid: FocusHandle,
    /// `ClockTime`: today moves on at midnight.
    _tick: Task<()>,
    _fields: [Subscription; 2],
}

impl Calendar {
    /// The tab, with Today's "Add a reminder" (`adding`) giving the what
    /// field the keyboard.
    pub(crate) fn new(
        state: &Value,
        adding: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let clock: Clock = payload(state);
        let time_field = cx.new(|cx| {
            let mut field =
                Field::new(if clock.twelve() { "6:30 PM" } else { "18:30" }, window, cx);
            field.set_maximum_length(Some(8), cx);
            field
        });
        let what_field = cx.new(|cx| {
            let mut field = Field::new("What to remind you of", window, cx);
            field.set_maximum_length(Some(200), cx);
            field
        });
        let on_time = cx.subscribe_in(&time_field, window, |this, _, event, window, cx| {
            if *event == FieldEvent::Accepted {
                focus(&this.what_field, window, cx);
            }
        });
        let on_what = cx.subscribe_in(&what_field, window, |this, _, event, window, cx| {
            if *event == FieldEvent::Accepted {
                this.add(window, cx);
            }
        });
        let mut calendar = Self {
            given: None,
            standalone: false,
            clock,
            picked: time::now().date(),
            problem: String::new(),
            time_field,
            what_field,
            grid: cx.focus_handle(),
            _tick: clock_time::tick(cx, false),
            _fields: [on_time, on_what],
        };
        calendar.picked_changed(cx);
        if adding {
            let what = calendar.what_field.clone();
            window.defer(cx, move |window, cx| {
                focus(&what, window, cx);
            });
        }
        calendar
    }

    /// A new clock state from the panel; redraws only when it changed.
    pub(crate) fn update(&mut self, state: &Value, cx: &mut Context<Self>) {
        let clock: Clock = payload(state);
        self.set_clock(clock, cx);
    }

    fn set_clock(&mut self, clock: Clock, cx: &mut Context<Self>) {
        if clock == self.clock {
            return;
        }
        if clock.twelve() != self.clock.twelve() {
            let placeholder = if clock.twelve() { "6:30 PM" } else { "18:30" };
            self.time_field
                .update(cx, |field, cx| field.set_placeholder(placeholder, cx));
        }
        self.clock = clock;
        cx.notify();
    }

    fn pick(&mut self, date: Date, cx: &mut Context<Self>) {
        if date == self.picked {
            return;
        }
        self.picked = date;
        self.picked_changed(cx);
    }

    /// `onPickedChanged`: a fresh suggested time, and no problem.
    fn picked_changed(&mut self, cx: &mut Context<Self>) {
        let text = suggested(self.picked, &time::now(), self.clock.twelve());
        self.time_field
            .update(cx, |field, cx| field.set_text(text, cx));
        self.problem.clear();
        cx.notify();
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.time_field.read(cx).text(cx);
        let what = self.what_field.read(cx).text(cx);
        match check(
            self.picked,
            &typed,
            &what,
            &time::now(),
            self.clock.twelve(),
        ) {
            Err((problem, wrong)) => {
                self.problem = problem.to_owned();
                let field = match wrong {
                    Wrong::Time => &self.time_field,
                    Wrong::What => &self.what_field,
                };
                focus(field, window, cx);
            }
            Ok(args) => {
                cx.daemon().command("clock", "remind", args);
                self.what_field
                    .update(cx, |field, cx| field.set_text("", cx));
                self.problem.clear();
            }
        }
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let picked = self.picked;
        let next = match event.keystroke.key.as_str() {
            "left" => shift(picked, -1),
            "right" => shift(picked, 1),
            "up" => shift(picked, -7),
            "down" => shift(picked, 7),
            "pageup" => turn(picked, -1),
            "pagedown" => turn(picked, 1),
            "home" => time::now().date(),
            "enter" => {
                cx.stop_propagation();
                focus(&self.time_field, window, cx);
                return;
            }
            _ => return,
        };
        cx.stop_propagation();
        self.pick(next, cx);
    }

    fn month(&self, today: Date, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (year, month) = (self.picked.year(), self.picked.month());
        let other_month = year != today.year() || month != today.month();
        let back = other_month.then(|| {
            action_button("calendar-today", window, cx)
                .text("Today")
                .tone(Tone::Ghost)
                .on_click(cx.listener(move |this, _, _, cx| this.pick(today, cx)))
        });
        let previous = action_button("calendar-previous", window, cx)
            .icon("chevron_left")
            .tone(Tone::Ghost)
            .on_click(cx.listener(|this, _, _, cx| this.pick(turn(this.picked, -1), cx)));
        let next = action_button("calendar-next", window, cx)
            .icon("chevron_right")
            .tone(Tone::Ghost)
            .on_click(cx.listener(|this, _, _, cx| this.pick(turn(this.picked, 1), cx)));
        let t = cx.theme().clone();
        let sunday_first = self.clock.sunday_first();
        let header = div()
            .flex_none()
            .h(t.control_height)
            .flex()
            .items_center()
            .justify_between()
            .child(
                t.text(format!("{} {year}", month_name(month as u32 - 1, false)))
                    .text_size(t.text_title)
                    .font_weight(t.weight_title),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(t.space_tiny)
                    .children(back)
                    .child(previous)
                    .child(next),
            );
        let weekdays = div().flex_none().mt(t.space_medium).flex().children(
            initials(sunday_first).into_iter().map(|initial| {
                t.text(initial)
                    .flex_1()
                    .text_center()
                    .text_size(t.text_caption)
                    .text_color(t.muted)
                    .font_weight(t.weight_label)
            }),
        );
        let first = first_cell(year, month, sunday_first);
        let by_day = self.clock.by_day();
        let focused = self.grid.is_focused(window);
        // Six weeks fill what the room leaves under the weekdays, in whole
        // pixels as Calendar.qml rounds them down.
        let grid_y = f32::from(t.control_height + t.space_medium + t.space_small)
            + f32::from(t.text_caption) * LINE_HEIGHT;
        let cell = ((ROOM - grid_y) / 6.).floor();
        let mut weeks = Vec::with_capacity(6);
        for week in 0..6 {
            let days: Vec<AnyElement> = (0..7)
                .map(|day| {
                    let date = shift(first, week * 7 + day);
                    self.cell(date, today, month, focused, &by_day, &t, cx)
                })
                .collect();
            weeks.push(div().flex_none().h(px(cell)).flex().children(days));
        }
        let grid = div()
            .id("calendar-grid")
            .flex_1()
            .mt(t.space_small)
            .flex()
            .flex_col()
            .track_focus(&self.grid.clone().tab_stop(true))
            .on_key_down(cx.listener(Self::key))
            .children(weeks);
        div()
            .w(px(MONTH_WIDTH))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .child(header)
            .child(weekdays)
            .child(grid)
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)] // design: one cell reads the whole month's state
    fn cell(
        &self,
        date: Date,
        today: Date,
        month: i8,
        focused: bool,
        by_day: &HashMap<String, Vec<&Reminder>>,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let in_month = date.month() == month;
        let is_today = date == today;
        let is_picked = date == self.picked;
        let reminders = by_day.get(&iso(date)).map_or(&[][..], Vec::as_slice);
        let open = reminders.iter().any(|reminder| !reminder.done);
        let centered = || {
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
        };
        div()
            .id((
                "calendar-day",
                (date.year() as usize) * 10_000 + date.month() as usize * 100 + date.day() as usize,
            ))
            .relative()
            .flex_1()
            .h_full()
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| this.pick(date, cx)))
            .when(is_picked, |el| {
                el.child(
                    centered().child(div().size(px(PICKED)).rounded_full().bg(t.raised).when(
                        focused,
                        |el| {
                            el.border(px(2.)) // design: Calendar.qml's ring
                                .border_color(t.accent)
                        },
                    )),
                )
            })
            .when(is_today, |el| {
                el.child(
                    centered().child(
                        expressive_shape(ShapeKind::Pentagon)
                            .size(TODAY)
                            .color(t.accent),
                    ),
                )
            })
            .child(
                centered().child(
                    t.text(date.day().to_string())
                        .relative()
                        .top(px(if reminders.is_empty() { 0. } else { -LIFT }))
                        .font_features(tabular())
                        .font_weight(if is_today || is_picked {
                            t.weight_title
                        } else {
                            t.weight_body
                        })
                        .text_color(if is_today {
                            t.on_accent
                        } else if in_month {
                            t.foreground
                        } else {
                            t.muted
                        })
                        .when(!in_month && !is_today, |el| el.opacity(0.6)),
                ),
            )
            .when(!reminders.is_empty(), |el| {
                el.child(
                    centered().child(
                        div()
                            .relative()
                            .top(px(DOT_OFFSET))
                            .size(px(DOT))
                            .rounded_full()
                            .bg(if is_today {
                                t.on_accent
                            } else if open {
                                t.foreground
                            } else {
                                t.muted
                            }),
                    ),
                )
            })
            .into_any_element()
    }

    fn day(&self, today: Date, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let twelve = self.clock.twelve();
        let past = self.picked < today;
        let key = iso(self.picked);
        let mut reminders: Vec<Reminder> = self
            .clock
            .reminders
            .iter()
            .filter(|reminder| time::iso_date(&reminder.at()) == key)
            .cloned()
            .collect();
        reminders.sort_by(|a, b| a.at.total_cmp(&b.at));
        let now_s = mochi_ui_kit::ticker::now_ms() / 1000.;
        let rows: Vec<AnyElement> = reminders
            .iter()
            .enumerate()
            .map(|(index, reminder)| self.row(index, reminder, now_s, twelve, window, cx))
            .collect();
        let add = action_button("calendar-add", window, cx)
            .text("Add")
            .icon("add")
            .on_click(cx.listener(|this, _, window, cx| this.add(window, cx)));
        let t = cx.theme().clone();
        let picked = zoned(self.picked);
        let days = (self.picked - today).get_days() as i64;
        let heading = div()
            .flex_none()
            .px(t.space_large)
            .pt(t.space_large)
            .flex()
            .flex_col()
            .child(
                t.text(time::long_date(&picked))
                    .text_size(t.text_title)
                    .font_weight(t.weight_title)
                    .overflow_hidden()
                    .text_ellipsis(),
            )
            .child(
                t.text(summary(reminders.len(), days))
                    .text_size(t.text_caption)
                    .text_color(t.muted)
                    .overflow_hidden()
                    .text_ellipsis(),
            );
        let list = if rows.is_empty() {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .px(t.space_large)
                .child(
                    t.text(if past {
                        "Nothing was set for this day."
                    } else {
                        "Nothing on this day yet. Add a reminder below."
                    })
                    .text_color(t.muted)
                    .whitespace_normal()
                    .text_center(),
                )
                .into_any_element()
        } else {
            scroll_area("calendar-reminders")
                .size_full()
                .fade_color(t.surface)
                .content(|el| el.gap(px(2.))) // design: Calendar.qml's list spacing
                .children(rows)
                .into_any_element()
        };
        let form_row = (!past).then(|| {
            div()
                .flex()
                .items_center()
                .gap(t.space_small)
                .child(
                    div()
                        .flex_none()
                        // design: Calendar.qml's time field
                        .w(px(if twelve { 92. } else { 64. }))
                        .child(self.time_field.clone()),
                )
                .child(div().flex_1().min_w_0().child(self.what_field.clone()))
                .child(add)
        });
        let note = (past || !self.problem.is_empty()).then(|| {
            t.text(if past {
                "This day has gone by.".to_owned()
            } else {
                self.problem.clone()
            })
            .text_size(t.text_caption)
            .text_color(if past { t.muted } else { t.danger })
        });
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .ml(t.space_large)
            .flex()
            .flex_col()
            .rounded(t.radius_surface)
            .bg(t.surface)
            .child(heading)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .my(t.space_medium)
                    .px(t.space_small)
                    .child(list),
            )
            .child(
                div()
                    .flex_none()
                    .px(t.space_large)
                    .pb(t.space_large)
                    .flex()
                    .flex_col()
                    .gap(t.space_small)
                    .children(form_row)
                    .children(note),
            )
            .into_any_element()
    }

    fn row(
        &self,
        index: usize,
        reminder: &Reminder,
        now_s: f64,
        twelve: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let due = !reminder.done && reminder.due() <= now_s;
        let id = reminder.id_arg();
        let done = due.then(|| {
            let id = id.clone();
            action_button(("calendar-done", index), window, cx)
                .icon("check")
                .on_click(move |_, _, cx| cx.daemon().command("clock", "done", [id.clone()]))
        });
        let delete = action_button(("calendar-delete", index), window, cx)
            .icon("delete")
            .tone(Tone::Ghost)
            .on_click(move |_, _, cx| cx.daemon().command("clock", "delete", [id.clone()]));
        let t = cx.theme().clone();
        let color = if reminder.done { t.muted } else { t.foreground };
        let mut text = t
            .text(reminder.text.clone())
            .text_color(color)
            .overflow_hidden()
            .text_ellipsis();
        if reminder.done {
            text.text_style().strikethrough = Some(StrikethroughStyle {
                thickness: px(1.),
                color: None,
            });
        }
        div()
            .id(("calendar-reminder", index))
            .flex_none()
            .w_full()
            .h(t.row_height)
            .flex()
            .items_center()
            .pl(t.space_small)
            .child(
                t.text(time::time(&reminder.at(), twelve))
                    .flex_none()
                    // design: Calendar.qml's time column
                    .w(px(if twelve { 64. } else { 44. }))
                    .text_color(color)
                    .font_weight(t.weight_label)
                    .font_features(tabular()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .mx(t.space_small)
                    .flex()
                    .flex_col()
                    .child(text)
                    .children(
                        reminder_note(reminder, now_s, twelve)
                            .map(|note| t.text(note).text_size(t.text_caption).text_color(t.muted)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(t.space_tiny)
                    .children(done)
                    .child(delete),
            )
            .into_any_element()
    }
}

impl MochiView for Calendar {
    fn new(value: &Value, _init: ViewInit, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Daemon::watch_state("clock", cx);
        let given: Payload = payload(value);
        let state = given
            .state
            .clone()
            .or_else(|| cx.daemon().state("clock").cloned())
            .unwrap_or(Value::Null);
        let mut calendar = Self::new(&state, given.adding, window, cx);
        calendar.given = given.state;
        calendar.standalone = true;
        calendar
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.given = payload::<Payload>(value).state;
        cx.notify();
    }
}

impl Render for Calendar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.standalone {
            let state = match &self.given {
                Some(state) => state.clone(),
                None => cx.daemon().state("clock").cloned().unwrap_or_default(),
            };
            self.update(&state, cx);
        }
        let today = time::now().date();
        div()
            .size_full()
            .flex()
            .child(self.month(today, window, cx))
            .child(self.day(today, window, cx))
    }
}

/// Registered too, so it shows alone and counts in `mochi-ui --coverage`;
/// the panel builds it with [`Calendar::new`].
pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Calendar>(MODULE, "Calendar");
}

/// `focusInput()` on a field.
fn focus(field: &Entity<Field>, window: &mut Window, cx: &mut gpui::App) {
    field.update(cx, |field, cx| field.focus_input(window, cx));
}

#[cfg(test)]
mod tests {
    use mochi_ui_kit::payload;
    use serde_json::json;

    use super::*;
    use crate::state::tests::tour_state;

    fn date(year: i16, month: i8, day: i8) -> Date {
        Date::new(year, month, day).unwrap_or_default()
    }

    /// The clock module's state as the tour's Panel step sends it, and the
    /// registered view's payload around it.
    #[test]
    fn the_tour_state_parses() {
        let clock: Clock = payload(&tour_state());
        assert!(!clock.twelve());
        assert!(!clock.sunday_first());
        assert_eq!(clock.reminders.len(), 1);
        assert_eq!(clock.reminders[0].text, "Ana's birthday dinner");
        let given: Payload = payload(&json!({ "state": tour_state(), "adding": true }));
        assert!(given.adding);
        assert!(given.state.is_some());
        let empty: Payload = payload(&Value::Null);
        assert!(!empty.adding && empty.state.is_none());
    }

    #[test]
    fn the_grid_starts_on_the_first_weeks_start() {
        // December 2026 starts on a Tuesday.
        assert_eq!(first_cell(2026, 12, false), date(2026, 11, 30));
        assert_eq!(first_cell(2026, 12, true), date(2026, 11, 29));
        // February 2026 starts on a Sunday.
        assert_eq!(first_cell(2026, 2, false), date(2026, 1, 26));
        assert_eq!(first_cell(2026, 2, true), date(2026, 2, 1));
    }

    #[test]
    fn turning_keeps_the_day_or_takes_the_last() {
        assert_eq!(turn(date(2026, 1, 31), 1), date(2026, 2, 28));
        assert_eq!(turn(date(2026, 3, 15), -1), date(2026, 2, 15));
        assert_eq!(turn(date(2026, 12, 31), 2), date(2027, 2, 28));
        assert_eq!(shift(date(2026, 12, 31), 1), date(2027, 1, 1));
    }

    #[test]
    fn weekday_initials_follow_the_first_day() {
        assert_eq!(initials(false).join(""), "MTWTFSS");
        assert_eq!(initials(true).join(""), "SMTWTFS");
    }

    #[test]
    fn the_summary_says_when_and_how_many() {
        assert_eq!(summary(0, 0), "Today · No reminders");
        assert_eq!(summary(1, 1), "Tomorrow · 1 reminder");
        assert_eq!(summary(3, -1), "Yesterday · 3 reminders");
        assert_eq!(summary(2, 5), "In 5 days · 2 reminders");
        assert_eq!(summary(0, -4), "4 days ago · No reminders");
    }

    #[test]
    fn the_suggested_time_is_the_next_hour_today() {
        let now = date(2026, 10, 21)
            .at(18, 40, 0, 0)
            .to_zoned(TimeZone::UTC)
            .unwrap_or_else(|_| time::now());
        assert_eq!(suggested(date(2026, 10, 21), &now, false), "19:00");
        assert_eq!(suggested(date(2026, 10, 21), &now, true), "7:00 PM");
        assert_eq!(suggested(date(2026, 10, 22), &now, false), "09:00");
        let late = date(2026, 10, 21)
            .at(23, 30, 0, 0)
            .to_zoned(TimeZone::UTC)
            .unwrap_or_else(|_| time::now());
        assert_eq!(suggested(date(2026, 10, 21), &late, false), "23:00");
    }

    #[test]
    fn adding_checks_the_time_then_the_text() {
        let now = time::now();
        let ahead = shift(now.date(), 2);
        assert_eq!(
            check(ahead, "nine", "Call", &now, false),
            Err(("A time like 18:30", Wrong::Time))
        );
        assert_eq!(
            check(ahead, "9", "Call", &now, true),
            Err(("A time like 6:30 PM", Wrong::Time))
        );
        assert_eq!(
            check(ahead, "6:30 pm", "  ", &now, true),
            Err(("Write what to remind you of", Wrong::What))
        );
        assert_eq!(
            check(shift(now.date(), -1), "18:30", "Call", &now, false),
            Err(("That time has passed", Wrong::Time))
        );
        assert_eq!(
            check(ahead, "6:30 pm", " Call Ana ", &now, true),
            Ok([iso(ahead), "18:30".into(), "Call Ana".into()])
        );
    }

    #[test]
    fn a_reminder_says_done_due_or_snoozed() {
        let reminder: Reminder = payload(&json!({ "id": 1, "at": 1000, "text": "Tea" }));
        assert_eq!(reminder_note(&reminder, 999., false), None);
        assert_eq!(
            reminder_note(&reminder, 1000., false).as_deref(),
            Some("Due")
        );
        let done: Reminder = payload(&json!({ "id": 1, "at": 1000, "text": "Tea", "done": true }));
        assert_eq!(reminder_note(&done, 2000., false).as_deref(), Some("Done"));
        let snoozed: Reminder =
            payload(&json!({ "id": 1, "at": 1000, "snoozed": 5000, "text": "Tea" }));
        let note = reminder_note(&snoozed, 2000., false).unwrap_or_default();
        assert!(note.starts_with("Snoozed until "), "{note}");
    }
}
