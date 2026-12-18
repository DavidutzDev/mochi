//! `Focus.qml`: the Timer tab. On the left, the focus timer module's session
//! in a ring that waves while it runs, the one accent here, with lengths to
//! start focus or a break and the controls for what runs. On the right, its
//! custom timers: a field that takes a length the way people type it, like
//! 15m Tea, the lengths from `presets`, and each timer with its time left,
//! when it ends, "+1 min", pause and stop. Along the bottom, the alarm: its
//! volume, its sound with Choose and the theme's default, and Play it; each
//! change goes to the timer's settings through the settings module and
//! applies at once. Without the timer module, it says so and opens its
//! settings.
//!
//! QML reads every countdown through the timer module's `Countdown.qml`. A
//! view crate can't reach the registry to build `timer/Countdown` (see
//! `docs/gpui-port/requests/U10b.md`), so [`Count`] here is the same
//! reading, drawn with the same rolling digits.
//!
//! A tab of the clock panel and the Clock page, built with [`Focus::new`];
//! it reads the timer, settings and clock modules' states itself.
//! Registered too, as `clock/Focus`, so it shows alone.

use std::time::Duration;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _,
    IntoElement, KeyDownEvent, ParentElement as _, Render, Styled as _, Subscription, Task, Window,
    div, px,
};
use mochi_ui_kit::button::{Tone, action_button};
use mochi_ui_kit::rolling_text::rolling_text;
use mochi_ui_kit::scroll::scroll_area;
use mochi_ui_kit::slider::slider;
use mochi_ui_kit::small::section_label;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::ticker::now_ms;
use mochi_ui_kit::wavy::wavy_ring;
use mochi_ui_kit::{
    ActiveTheme as _, Daemon, DaemonExt as _, MochiView, Registry, Value, ViewInit, payload,
};
use serde::Deserialize;

use crate::MODULE;
use crate::field::{Field, FieldEvent};
use crate::time;

/// The setting the alarm's sound is, as the settings module names it.
const SOUND_PATH: &str = "config.module.timer.sound_file";
/// The focus session's column.
const SIDE: f32 = 300.; // design: Focus.qml's focusSide
/// The session's ring, and a timer's.
const RING: f32 = 128.; // design: Focus.qml's ring
const RING_LINE: f32 = 8.;
const DIAL: f32 = 32.; // design: Focus.qml's dial
const DIAL_LINE: f32 = 3.;
/// A timer's row.
const ROW: f32 = 48.; // design: Focus.qml's row height
/// The alarm row's icons, the slider and the percentage.
const ICON: f32 = 18.; // design: Focus.qml's symbols
const VOLUME_WIDTH: f32 = 132.; // design: Focus.qml's volumeKeys
const PERCENT_WIDTH: f32 = 36.; // design: Focus.qml's percentage
/// The lengths to start focus and a break with, in minutes.
const FOCUS_LENGTHS: [u32; 4] = [15, 25, 45, 60];
const BREAK_LENGTHS: [u32; 3] = [5, 10, 15];
/// How often a running countdown redraws: `Countdown.qml`'s timer.
const EVERY: Duration = Duration::from_millis(250);
/// A drag writes the volume once it rests, and a refused one goes back.
const SETTLE: Duration = Duration::from_millis(300);
const FORGET: Duration = Duration::from_millis(2000);

/// What's left of the phase or of a custom timer: `Countdown.qml`. The
/// daemon sends when it runs out, `ends_ms`; this counts down from there
/// while it runs, and holds `left_ms` while paused.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(default)]
struct Count {
    phase: String,
    paused: bool,
    total_ms: f64,
    ends_ms: Option<f64>,
    left_ms: Option<f64>,
    name: Option<String>,
}

impl Default for Count {
    fn default() -> Self {
        Self {
            phase: "idle".into(),
            paused: false,
            total_ms: 0.,
            ends_ms: None,
            left_ms: None,
            name: None,
        }
    }
}

impl Count {
    fn running(&self) -> bool {
        self.phase != "idle"
    }

    fn resting(&self) -> bool {
        self.phase == "break"
    }

    fn custom(&self) -> bool {
        self.phase == "timer"
    }

    fn remaining(&self, now: f64) -> f64 {
        if !self.running() {
            return 0.;
        }
        match self.ends_ms {
            Some(ends) if !self.paused => (ends - now).max(0.),
            _ => self.left_ms.unwrap_or(0.),
        }
    }

    /// From 1 when it starts to 0 when it runs out.
    fn progress(&self, now: f64) -> f32 {
        if self.total_ms > 0. {
            (self.remaining(now) / self.total_ms) as f32
        } else {
            0.
        }
    }

    /// m:ss, or h:mm:ss from an hour; seconds round up.
    fn text(&self, now: f64) -> String {
        let seconds = (self.remaining(now) / 1000.).ceil() as u64;
        let (hours, minutes, rest) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
        if hours > 0 {
            format!("{hours}:{minutes:02}:{rest:02}")
        } else {
            format!("{minutes}:{rest:02}")
        }
    }

    fn what(&self) -> String {
        if self.custom() {
            self.name.clone().unwrap_or_else(|| "Timer".into())
        } else if self.resting() {
            "Break".into()
        } else {
            "Focus".into()
        }
    }

    fn counting(&self, now: f64) -> bool {
        self.running() && !self.paused && self.remaining(now) > 0.
    }
}

/// The timer module's state, `publish` in `modules/timer/src/lib.rs`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Timer {
    sessions: u32,
    focus_minutes: Option<u32>,
    timers: Vec<Custom>,
    presets: Vec<Preset>,
    more_label: Option<String>,
    alarm: Option<Alarm>,
}

/// A custom timer, `timer_payload` in `modules/timer/src/lib.rs`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Custom {
    id: Value,
    name: Option<String>,
    paused: bool,
    ends_ms: Option<f64>,
    #[serde(flatten)]
    rest: serde_json::Map<String, Value>,
}

impl Custom {
    fn count(&self) -> Count {
        let mut value = Value::Object(self.rest.clone());
        value["paused"] = Value::Bool(self.paused);
        if let Some(name) = &self.name {
            value["name"] = Value::String(name.clone());
        }
        if let Some(ends) = self.ends_ms {
            value["ends_ms"] = ends.into();
        }
        payload(&value)
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Preset {
    text: String,
    label: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Alarm {
    volume: Option<i64>,
    sound_file: String,
    own_command: bool,
}

/// What the settings module says about the sound.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Settings {
    choosing: Option<String>,
    error: Option<SettingError>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct SettingError {
    path: String,
    message: String,
}

/// The clock module's `hours`, for when a timer ends.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Hours {
    hours: Option<String>,
}

/// A JSON value as JavaScript's template string writes it: `1`, `abc`.
fn arg(id: &Value) -> String {
    match id {
        Value::String(text) => text.clone(),
        Value::Null => "undefined".into(),
        other => other.to_string(),
    }
}

/// The sound file's name without its folder or its ending, like "Bell".
fn sound_name(file: &str) -> String {
    if file.is_empty() {
        return "The theme's alarm".into();
    }
    let name = file.rsplit('/').next().unwrap_or(file);
    match name.rfind('.') {
        Some(dot) if dot > 0 => name[..dot].to_owned(),
        _ => name.to_owned(),
    }
}

/// "No sessions done yet", "1 session done", "3 sessions done".
fn sessions_text(sessions: u32) -> String {
    match sessions {
        0 => "No sessions done yet".into(),
        1 => "1 session done".into(),
        _ => format!("{sessions} sessions done"),
    }
}

/// The units a length may carry, as Focus.qml's pattern lists them.
const UNITS: [&str; 15] = [
    "h", "hr", "hrs", "hour", "hours", "m", "min", "mins", "minute", "minutes", "s", "sec", "secs",
    "second", "seconds",
];

fn digits(text: &str) -> usize {
    text.bytes().take_while(u8::is_ascii_digit).count()
}

/// The end of a length: the end of the text, a space, or (for a bare
/// number) another digit.
fn ends(rest: &str, digit: bool) -> bool {
    match rest.chars().next() {
        None => true,
        Some(c) => c.is_whitespace() || (digit && c.is_ascii_digit()),
    }
}

/// Whether `text` starts with a length the timer reads, like 10m, 1h 30,
/// 90 s or 10:00; the timer itself says what else is wrong. Focus.qml's
/// `/^\s*(\d+:\d{1,2}(:\d{1,2})?(\s|$)|\d+(\.\d+)?\s*(h|hrs?|hours?|m|mins?|minutes?|s|secs?|seconds?)?(\s|$|\d))/i`,
/// by hand, trying every way the expression could match.
fn readable(text: &str) -> bool {
    let text = text.trim_start().to_ascii_lowercase();
    let lead = digits(&text);
    if lead == 0 {
        return false;
    }
    // 10:00 or 1:02:03.
    if let Some(after) = text[lead..].strip_prefix(':') {
        let minutes = digits(after);
        for take in (1..=minutes.min(2)).rev() {
            let rest = &after[take..];
            if ends(rest, false) {
                return true;
            }
            if let Some(more) = rest.strip_prefix(':') {
                let seconds = digits(more);
                if (1..=seconds.min(2))
                    .rev()
                    .any(|take| ends(&more[take..], false))
                {
                    return true;
                }
            }
        }
    }
    // 90, 1.5h, 10 min: the number can stop at any of its digits.
    for take in 1..=lead {
        let rest = &text[take..];
        let mut numbers = vec![rest];
        if let Some(fraction) = rest.strip_prefix('.') {
            numbers.extend((1..=digits(fraction)).map(|take| &fraction[take..]));
        }
        for rest in numbers {
            let spaces = rest.len() - rest.trim_start().len();
            for skip in 0..=spaces {
                let Some(rest) = rest.get(skip..) else {
                    continue;
                };
                if ends(rest, true)
                    || UNITS
                        .iter()
                        .any(|unit| rest.strip_prefix(unit).is_some_and(|rest| ends(rest, true)))
                {
                    return true;
                }
            }
        }
    }
    false
}

/// The registered view's payload: none; the tab reads the modules' states.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Payload {}

pub(crate) struct Focus {
    field: Entity<Field>,
    /// The volume slider's tab stop, which the arrows move.
    volume_keys: FocusHandle,
    /// The volume on the way while the slider moves.
    pending_volume: Option<i64>,
    /// The error closed here, which stays closed until another comes.
    dismissed_error: String,
    settle: Option<Task<()>>,
    forget: Option<Task<()>>,
    /// Redraws every 250 ms while something counts down.
    tick: Option<Task<()>>,
    _field: Subscription,
}

impl Focus {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        for module in ["timer", "settings", "clock"] {
            Daemon::watch_state(module, cx);
        }
        Daemon::watch_session(cx);
        let field = cx.new(|cx| {
            let mut field = Field::new("15m Tea, 90s, 1h 30m, 10:00", window, cx);
            field.set_maximum_length(Some(80), cx);
            field
        });
        let on_field = cx.subscribe(&field, |this, field, event, cx| match event {
            FieldEvent::Accepted => {
                let text = field.read(cx).text(cx);
                this.add(&text, cx);
            }
            FieldEvent::Changed => cx.notify(),
        });
        Self {
            field,
            volume_keys: cx.focus_handle(),
            pending_volume: None,
            dismissed_error: String::new(),
            settle: None,
            forget: None,
            tick: None,
            _field: on_field,
        }
    }

    fn timer(cx: &Context<Self>) -> Option<Timer> {
        cx.daemon()
            .state("timer")
            .filter(|value| !value.is_null())
            .map(payload)
    }

    fn add(&mut self, text: &str, cx: &mut Context<Self>) {
        if !readable(text) {
            return;
        }
        cx.daemon().command("timer", "add", [text.trim()]);
        self.field.update(cx, |field, cx| field.set_text("", cx));
    }

    /// The alarm's volume: what's on the way, or the timer's.
    fn volume(&self, alarm: Option<&Alarm>) -> i64 {
        self.pending_volume
            .or_else(|| alarm.and_then(|alarm| alarm.volume))
            .unwrap_or(80)
    }

    fn set_volume(&mut self, volume: i64, cx: &mut Context<Self>) {
        let volume = volume.clamp(0, 100);
        self.pending_volume = Some(volume);
        cx.notify();
        self.settle = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SETTLE).await;
            let _ = this.update(cx, |this, cx| {
                this.settle = None;
                cx.daemon().command(
                    "settings",
                    "set",
                    ["config.module.timer.volume".to_owned(), format!("{volume}")],
                );
                this.forget = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(FORGET).await;
                    let _ = this.update(cx, |this, cx| {
                        this.forget = None;
                        if this.settle.is_none() {
                            this.pending_volume = None;
                            cx.notify();
                        }
                    });
                }));
            });
        }));
    }

    fn keep_ticking(&mut self, counting: bool, cx: &mut Context<Self>) {
        if counting == self.tick.is_some() {
            return;
        }
        self.tick = counting.then(|| {
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(EVERY).await;
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                }
            })
        });
    }

    /// The timer module is off.
    fn off(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let open = action_button("focus-open-settings", window, cx)
            .text("Open its settings")
            .icon("settings")
            .on_click(|_, _, cx| cx.daemon().command("settings", "open", ["timer"]));
        let t = cx.theme().clone();
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .w(px(360.)) // design: Focus.qml's message width
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(t.space_medium)
                    .child(symbol("timer_off").size(32.).color(t.muted)) // design: Focus.qml
                    .child(
                        t.text("The timer is off")
                            .text_size(t.text_title)
                            .font_weight(t.weight_title),
                    )
                    .child(
                        t.text(
                            "Turn on the timer module to count down focus sessions, breaks and \
                             timers of your own from here, with bubbles by the island.",
                        )
                        .w_full()
                        .whitespace_normal()
                        .text_center()
                        .text_color(t.muted),
                    )
                    .child(open),
            )
            .into_any_element()
    }

    fn session(
        &mut self,
        value: &Value,
        timer: &Timer,
        now: f64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let count: Count = payload(value);
        let running = count.running();
        let paused = count.paused;
        let controls = running.then(|| {
            let pause = action_button("focus-pause", window, cx)
                .text(if paused { "Resume" } else { "Pause" })
                .icon(if paused { "play" } else { "pause" })
                .on_click(move |_, _, cx| {
                    let action = if paused { "resume" } else { "pause" };
                    cx.daemon().command("timer", action, Vec::<String>::new());
                });
            let stop = action_button("focus-stop", window, cx)
                .icon("stop")
                .tone(Tone::Ghost)
                .on_click(|_, _, cx| cx.daemon().command("timer", "stop", Vec::<String>::new()));
            (pause, stop)
        });
        let starts: Vec<AnyElement> = FOCUS_LENGTHS
            .iter()
            .map(|&minutes| {
                action_button(("focus-start", minutes as usize), window, cx)
                    .text(format!("{minutes} min"))
                    .on_click(move |_, _, cx| {
                        cx.daemon()
                            .command("timer", "start", [format!("{minutes}")]);
                    })
                    .into_any_element()
            })
            .collect();
        let breaks: Vec<AnyElement> = BREAK_LENGTHS
            .iter()
            .map(|&minutes| {
                action_button(("focus-break", minutes as usize), window, cx)
                    .text(format!("{minutes} min"))
                    .icon("coffee")
                    .on_click(move |_, _, cx| {
                        cx.daemon()
                            .command("timer", "break", [format!("{minutes}")]);
                    })
                    .into_any_element()
            })
            .collect();
        let wavy = running && !paused;
        let t = cx.theme().clone();
        let ring = wavy_ring("focus-ring", if running { count.progress(now) } else { 0. })
            .size(RING)
            .thickness(RING_LINE)
            .wavy(wavy)
            .color(if paused {
                t.muted
            } else if count.resting() {
                t.success
            } else {
                t.accent
            })
            .child(
                rolling_text(
                    "focus-time",
                    if running {
                        count.text(now)
                    } else {
                        format!("{}:00", timer.focus_minutes.unwrap_or(25))
                    },
                )
                .color(if running { t.foreground } else { t.muted })
                .family(t.display_family.clone())
                .weight(t.weight_title)
                .size(f32::from(t.text_headline)),
            );
        let title = if running {
            if paused {
                format!("{}, paused", count.what())
            } else {
                count.what()
            }
        } else {
            "Ready to focus".into()
        };
        let status = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(t.space_small)
            .child(
                t.text(title)
                    .text_size(t.text_title)
                    .font_weight(t.weight_title)
                    .overflow_hidden()
                    .text_ellipsis(),
            )
            .child(
                t.text(sessions_text(timer.sessions))
                    .text_size(t.text_caption)
                    .text_color(t.muted),
            )
            .children(
                controls
                    .map(|(pause, stop)| div().flex().gap(t.space_small).child(pause).child(stop)),
            );
        let group = |label: &'static str, buttons: Vec<AnyElement>, cx: &Context<Self>| {
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(t.space_small)
                .child(section_label(label, cx))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(t.space_small)
                        .children(buttons),
                )
        };
        div()
            .w(px(SIDE))
            .flex_none()
            .flex()
            .flex_col()
            .gap(t.space_large)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(t.space_large)
                    .child(ring)
                    .child(status),
            )
            .child(group(
                if running {
                    "Start over with focus for"
                } else {
                    "Focus for"
                },
                starts,
                cx,
            ))
            .child(group("Or rest for", breaks, cx))
            .into_any_element()
    }

    fn timers(
        &self,
        timer: &Timer,
        twelve: bool,
        now: f64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let typed = self.field.read(cx).text(cx);
        let ok = readable(&typed);
        let start = {
            let field = self.field.clone();
            action_button("focus-timer-start", window, cx)
                .text("Start")
                .icon("play")
                .disabled(!ok)
                .on_click(cx.listener(move |this, _, _, cx| {
                    let text = field.read(cx).text(cx);
                    this.add(&text, cx);
                }))
        };
        let presets: Vec<AnyElement> = timer
            .presets
            .iter()
            .enumerate()
            .map(|(index, preset)| {
                let text = preset.text.clone();
                action_button(("focus-preset", index), window, cx)
                    .text(preset.label.clone())
                    .tone(Tone::Ghost)
                    .on_click(move |_, _, cx| cx.daemon().command("timer", "add", [text.clone()]))
                    .into_any_element()
            })
            .collect();
        let more = timer.more_label.clone().unwrap_or_else(|| "+1 min".into());
        let rows: Vec<AnyElement> = timer
            .timers
            .iter()
            .enumerate()
            .map(|(index, custom)| self.row(index, custom, &more, twelve, now, window, cx))
            .collect();
        let t = cx.theme().clone();
        let wrong = !typed.trim().is_empty() && !ok;
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .gap(t.space_small)
            .child(section_label("Timers", cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(t.space_small)
                    .child(div().flex_1().min_w_0().child(self.field.clone()))
                    .child(start),
            )
            .when(wrong, |el| {
                el.child(
                    t.text(
                        "Start with a length, like 10m, 90s, 1h 30m or 10:00; a label can follow it.",
                    )
                    .whitespace_normal()
                    .text_size(t.text_caption)
                    .text_color(t.danger),
                )
            })
            .child(div().flex().flex_wrap().gap(t.space_tiny).children(presets))
            .when(rows.is_empty(), |el| {
                el.child(
                    t.text(
                        "No timers running. Type a length above, or :t 10m Pizza in the \
                         launcher; several can run at once.",
                    )
                    .pt(t.space_medium)
                    .whitespace_normal()
                    .text_color(t.muted),
                )
            })
            .when(!rows.is_empty(), |el| {
                el.child(
                    scroll_area("focus-timers")
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .content(move |el| el.gap(t.space_tiny))
                        .children(rows),
                )
            })
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)] // design: a row reads the tab's whole state
    fn row(
        &self,
        index: usize,
        custom: &Custom,
        more: &str,
        twelve: bool,
        now: f64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let count = custom.count();
        let paused = custom.paused;
        let id = arg(&custom.id);
        let extend = {
            let id = id.clone();
            action_button(("focus-extend", index), window, cx)
                .text(more.to_owned())
                .tone(Tone::Ghost)
                .on_click(move |_, _, cx| cx.daemon().command("timer", "extend", [id.clone()]))
        };
        let pause = {
            let id = id.clone();
            action_button(("focus-timer-pause", index), window, cx)
                .icon(if paused { "play" } else { "pause" })
                .on_click(move |_, _, cx| {
                    let action = if paused { "resume" } else { "pause" };
                    cx.daemon().command("timer", action, [id.clone()]);
                })
        };
        let stop = action_button(("focus-timer-stop", index), window, cx)
            .icon("stop")
            .tone(Tone::Ghost)
            .on_click(move |_, _, cx| cx.daemon().command("timer", "stop", [id.clone()]));
        let t = cx.theme().clone();
        let name = custom.name.clone().unwrap_or_default();
        let note = if paused {
            format!("{name}, paused")
        } else {
            let ends = time::from_ms(
                custom.ends_ms.unwrap_or(now) as i64,
                jiff::tz::TimeZone::system(),
            );
            format!("{name} · ends {}", time::time(&ends, twelve))
        };
        let color = if paused { t.muted } else { t.foreground };
        div()
            .id(("focus-timer", index))
            .flex_none()
            .w_full()
            .h(px(ROW))
            .flex()
            .items_center()
            .child(
                wavy_ring(("focus-dial", index), count.progress(now))
                    .size(DIAL)
                    .thickness(DIAL_LINE)
                    .wavy(false)
                    .color(color),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .ml(t.space_medium)
                    .mr(t.space_small)
                    .flex()
                    .flex_col()
                    .child(
                        rolling_text(("focus-left", index), count.text(now))
                            .color(color)
                            .size(f32::from(t.text_title))
                            .weight(t.weight_title),
                    )
                    .child(
                        t.text(note)
                            .text_size(t.text_caption)
                            .text_color(t.muted)
                            .overflow_hidden()
                            .text_ellipsis(),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(t.space_tiny)
                    .child(extend)
                    .child(pause)
                    .child(stop),
            )
            .into_any_element()
    }

    fn volume_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let alarm = Self::timer(cx).and_then(|timer| timer.alarm);
        let volume = self.volume(alarm.as_ref());
        let by = match event.keystroke.key.as_str() {
            "left" => -5,
            "right" => 5,
            _ => return,
        };
        cx.stop_propagation();
        self.set_volume(volume + by, cx);
    }

    fn alarm(&mut self, timer: &Timer, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let settings_on = cx.daemon().has_module("settings");
        let settings: Settings = cx
            .daemon()
            .state("settings")
            .map(payload)
            .unwrap_or_default();
        let choosing = settings.choosing.as_deref() == Some(SOUND_PATH);
        let sound_error = settings
            .error
            .filter(|error| error.path == SOUND_PATH)
            .map(|error| error.message)
            .unwrap_or_default();
        let show_error =
            !sound_error.is_empty() && sound_error != self.dismissed_error && !choosing;
        let alarm = timer.alarm.clone().unwrap_or_default();
        let has_alarm = timer.alarm.is_some();
        // The timer's answer replaces what was on the way.
        if self.settle.is_none() && has_alarm && alarm.volume == self.pending_volume {
            self.pending_volume = None;
        }
        let volume = self.volume(timer.alarm.as_ref());
        let sound_file = alarm.sound_file.clone();

        let choose = settings_on.then(|| {
            action_button("focus-choose", window, cx)
                .text("Choose…")
                .icon("folder_open")
                .tone(Tone::Ghost)
                .on_click(|_, _, cx| {
                    cx.daemon().command("settings", "choose-file", [SOUND_PATH]);
                })
        });
        let default = (settings_on && !sound_file.is_empty()).then(|| {
            action_button("focus-default", window, cx)
                .text("Default")
                .icon("restart_alt")
                .tone(Tone::Ghost)
                .on_click(|_, _, cx| {
                    cx.daemon().command("settings", "set", [SOUND_PATH, "\"\""]);
                })
        });
        let play = action_button("focus-play", window, cx)
            .text("Play it")
            .icon("play")
            .disabled(volume <= 0)
            .on_click(|_, _, cx| {
                cx.daemon()
                    .command("timer", "test-sound", Vec::<String>::new());
            });
        let close = show_error.then(|| {
            let error = sound_error.clone();
            action_button("focus-close-error", window, cx)
                .icon("close")
                .tone(Tone::Ghost)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.dismissed_error = error.clone();
                    cx.notify();
                }))
        });
        let focused = self.volume_keys.is_focused(window);
        let entity = cx.entity();
        let t = cx.theme().clone();
        let left = if show_error {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(t.space_small)
                .child(symbol("error").size(ICON).color(t.danger))
                .child(
                    t.text(sound_error)
                        .flex_1()
                        .min_w_0()
                        .whitespace_normal()
                        .line_clamp(2)
                        .text_ellipsis()
                        .text_size(t.text_caption),
                )
                .children(close)
                .into_any_element()
        } else {
            let level = div()
                .flex_none()
                .flex()
                .items_center()
                .gap(t.space_small)
                .child(
                    symbol(if volume == 0 {
                        "notifications_off"
                    } else {
                        "alarm"
                    })
                    .size(ICON)
                    .color(t.muted),
                )
                .child(t.text("Alarm").font_weight(t.weight_label))
                .when(alarm.own_command, |el| {
                    el.child(
                        t.text("Your sound_command sets the volume")
                            .text_size(t.text_caption)
                            .text_color(t.muted),
                    )
                })
                .when(!alarm.own_command, |el| {
                    let moved = entity.clone();
                    let released = entity.clone();
                    el.child(
                        div()
                            .id("focus-volume")
                            .relative()
                            .w(px(VOLUME_WIDTH))
                            .h(t.control_height)
                            .flex()
                            .items_center()
                            .when(!settings_on, |el| el.opacity(0.4))
                            .when(settings_on, |el| {
                                el.track_focus(&self.volume_keys.clone().tab_stop(true))
                                    .on_key_down(cx.listener(Self::volume_key))
                            })
                            .child(
                                slider("focus-volume-slider", volume as f32 / 100.)
                                    .w_full()
                                    .thickness(4.) // design: Focus.qml's slider
                                    .reset(0.8)
                                    .on_moved(move |value, _, cx| {
                                        if !settings_on {
                                            return;
                                        }
                                        moved.update(cx, |this, cx| {
                                            this.set_volume((value * 100.).round() as i64, cx);
                                        });
                                    })
                                    .on_released(move |value, _, cx| {
                                        if !settings_on {
                                            return;
                                        }
                                        released.update(cx, |this, cx| {
                                            this.set_volume((value * 100.).round() as i64, cx);
                                        });
                                    }),
                            )
                            .when(focused, |el| {
                                el.child(
                                    div()
                                        .absolute()
                                        // design: Focus.qml's ring, 3 pixels out
                                        .inset(px(-3.))
                                        .rounded_full()
                                        .border_2()
                                        .border_color(t.accent),
                                )
                            }),
                    )
                    .child(
                        t.text(format!("{volume}%"))
                            .w(px(PERCENT_WIDTH))
                            .text_size(t.text_caption)
                            .text_color(t.muted),
                    )
                });
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .child(level)
                .child(
                    div()
                        .flex_none()
                        .mx(t.space_medium)
                        .w(px(1.))
                        .h(t.control_height - t.space_small)
                        .bg(t.border),
                )
                .child(symbol("music_note").size(ICON).color(t.muted))
                .child(
                    t.text(if choosing {
                        "Choosing a sound…".to_owned()
                    } else {
                        sound_name(&sound_file)
                    })
                    .flex_1()
                    .min_w_0()
                    .ml(t.space_small)
                    .overflow_hidden()
                    .text_ellipsis(),
                )
                .into_any_element()
        };
        div()
            .flex_none()
            .w_full()
            .h(t.row_height)
            .flex()
            .items_center()
            .pl(t.space_medium)
            .pr(t.space_small)
            .gap(t.space_small)
            .rounded(t.radius_field)
            .bg(t.surface)
            .child(left)
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(t.space_tiny)
                    .children(choose)
                    .children(default)
                    .child(play),
            )
            .into_any_element()
    }
}

impl MochiView for Focus {
    fn new(_value: &Value, _init: ViewInit, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::new(window, cx)
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        let _: Payload = payload(value);
        cx.notify();
    }
}

impl Render for Focus {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !cx.daemon().has_module("timer") {
            self.keep_ticking(false, cx);
            return self.off(window, cx);
        }
        let value = cx.daemon().state("timer").cloned().unwrap_or(Value::Null);
        let timer = Self::timer(cx).unwrap_or_default();
        let twelve = cx
            .daemon()
            .state("clock")
            .map(payload::<Hours>)
            .and_then(|hours| hours.hours)
            .is_some_and(|hours| hours == "12");
        let now = now_ms();
        let session: Count = payload(&value);
        let counting = session.counting(now)
            || timer
                .timers
                .iter()
                .any(|custom| custom.count().counting(now));
        self.keep_ticking(counting, cx);
        let session = self.session(&value, &timer, now, window, cx);
        let timers = self.timers(&timer, twelve, now, window, cx);
        let alarm = self.alarm(&timer, window, cx);
        let t = cx.theme().clone();
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(t.space_medium)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(
                        div()
                            .flex_none()
                            .h_full()
                            .flex()
                            .items_center()
                            .child(session),
                    )
                    .child(
                        div()
                            .flex_none()
                            .mx(t.space_large)
                            .w(px(1.))
                            .h_full()
                            .bg(t.border),
                    )
                    .child(timers),
            )
            .child(alarm)
            .into_any_element()
    }
}

/// Registered too, so it shows alone and counts in `mochi-ui --coverage`;
/// the panel builds it with [`Focus::new`].
pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Focus>(MODULE, "Focus");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The timer module's state while a focus session and a custom timer
    /// run, `publish` in `modules/timer/src/lib.rs`.
    #[test]
    fn the_timer_state_parses() {
        let value = json!({
            "phase": "focus", "sessions": 2, "focus_minutes": 25, "paused": false,
            "ends_ms": 1_000_000.0, "left_ms": 1_500_000.0, "total_ms": 1_500_000.0,
            "timers": [{
                "phase": "timer", "id": 3, "label": "Tea", "name": "Tea", "paused": false,
                "ends_ms": 900_000.0, "left_ms": 900_000.0, "total_ms": 900_000.0, "count": 1,
            }],
            "presets": [{ "text": "3m", "label": "3 min" }],
            "more_label": "+1 min",
            "alarm": { "sound": "", "focus_sound": "", "volume": 70, "sound_file": "", "own_command": false },
        });
        let timer: Timer = payload(&value);
        assert_eq!(timer.sessions, 2);
        assert_eq!(timer.focus_minutes, Some(25));
        assert_eq!(timer.presets[0].label, "3 min");
        assert_eq!(
            timer.alarm.as_ref().and_then(|alarm| alarm.volume),
            Some(70)
        );
        let custom = &timer.timers[0];
        assert_eq!(arg(&custom.id), "3");
        let count = custom.count();
        assert!(count.custom() && count.running());
        assert_eq!(count.what(), "Tea");
        assert_eq!(count.text(0.), "15:00");
        assert_eq!(count.progress(450_000.), 0.5);
        let session: Count = payload(&value);
        assert_eq!(session.what(), "Focus");
        assert_eq!(session.text(1_000_000. - 61_500.), "1:02");
        assert!(session.counting(0.));
        // The idle module, and none at all.
        let idle: Timer = payload(&json!({ "phase": "idle", "sessions": 0, "focus_minutes": 25 }));
        assert!(idle.alarm.is_none() && idle.timers.is_empty());
        assert!(!payload::<Count>(&Value::Null).running());
    }

    #[test]
    fn a_paused_count_holds_what_was_left() {
        let count: Count = payload(&json!({
            "phase": "break", "paused": true, "ends_ms": 5.0, "left_ms": 3_600_000.0,
            "total_ms": 7_200_000.0,
        }));
        assert_eq!(count.text(1e12), "1:00:00");
        assert_eq!(count.progress(0.), 0.5);
        assert_eq!(count.what(), "Break");
        assert!(count.resting() && !count.counting(0.));
    }

    #[test]
    fn readable_matches_focus_qmls_pattern() {
        for text in [
            "10m",
            "15m Tea",
            "90s",
            "90 s",
            "1h 30m",
            "10:00",
            "1:02:03",
            "1:2",
            "5",
            "  7 min",
            "7min",
            "7mins tea",
            "1.5h",
            "1.5 hours",
            "2 HOURS",
            "10:000",
            "12abc",
            "1h30",
            "3 x",
            "1.25",
        ] {
            assert!(readable(text), "{text:?} should be readable");
        }
        for text in [
            "",
            "tea",
            "5x",
            "5mx",
            "7minutesx",
            "1:",
            "1.x",
            ":10",
            "m5",
            "1:02:",
            "q",
        ] {
            assert!(!readable(text), "{text:?} should not be readable");
        }
    }

    #[test]
    fn sound_names_and_sessions() {
        assert_eq!(sound_name(""), "The theme's alarm");
        assert_eq!(sound_name("/home/me/Sounds/Bell.oga"), "Bell");
        assert_eq!(sound_name("/home/me/.chime"), ".chime");
        assert_eq!(sound_name("gong"), "gong");
        assert_eq!(sessions_text(0), "No sessions done yet");
        assert_eq!(sessions_text(1), "1 session done");
        assert_eq!(sessions_text(4), "4 sessions done");
        assert_eq!(arg(&json!("abc")), "abc");
        assert_eq!(arg(&Value::Null), "undefined");
    }
}
