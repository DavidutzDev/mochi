//! `Stopwatch.qml`: the Stopwatch tab. The time big, to the tenth of a
//! second or the hundredth as `precision` says, with Start or Pause in the
//! accent color, the one accent here, Lap and Reset under it. On the right,
//! the laps, newest first, with how long each took and the fastest and
//! slowest named, or the past runs, each kept when Reset ends it; Copy hands
//! one, with its laps, to the clipboard. The clock module keeps the
//! stopwatch, so it runs on with the panel closed; this counts up from when
//! it started.
//!
//! A tab of the clock panel and the Clock page, not a view the daemon
//! names: built with [`Stopwatch::new`] and fed the clock module's state
//! with [`Stopwatch::update`].

use std::time::Duration;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    SharedString, Styled as _, Task, Window, div, px,
};
use mochi_ui_kit::button::{Tone, action_button};
use mochi_ui_kit::rolling_text::tabular;
use mochi_ui_kit::scroll::scroll_area;
use mochi_ui_kit::segmented::{SegmentOption, segmented};
use mochi_ui_kit::ticker::now_ms;
use mochi_ui_kit::{
    ActiveTheme as _, Daemon, DaemonExt as _, MochiView, Registry, Value, ViewInit, payload,
};
use serde::Deserialize;

use crate::MODULE;
use crate::time;

/// What this tab reads of the clock module's state.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Clock {
    /// "12" or "24".
    hours: String,
    /// "tenths" or "hundredths".
    precision: String,
    /// How many past runs the module keeps; 0 keeps none.
    history: Option<i64>,
    stopwatch: Watch,
    /// The past runs, newest first.
    runs: Vec<Run>,
}

impl Clock {
    fn twelve(&self) -> bool {
        self.hours == "12"
    }

    fn hundredths(&self) -> bool {
        self.precision == "hundredths"
    }
}

/// The stopwatch, `Stopwatch` in `modules/clock/src/stopwatch.rs`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Watch {
    /// Epoch milliseconds it last started at, while it runs.
    since_ms: Option<f64>,
    /// Milliseconds counted before that.
    banked_ms: f64,
    /// The time it showed at each lap, in order.
    laps: Vec<f64>,
}

impl Watch {
    fn running(&self) -> bool {
        self.since_ms.is_some()
    }

    /// The time it shows at `now`, in epoch milliseconds.
    fn elapsed(&self, now: f64) -> f64 {
        self.banked_ms + self.since_ms.map_or(0., |since| (now - since).max(0.))
    }
}

/// A run kept when Reset ended it.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Run {
    /// When it was reset, in epoch seconds.
    ended: f64,
    total_ms: f64,
    laps: Vec<f64>,
}

/// One lap's row: its number, how long it took, and the time at its end.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Lap {
    number: usize,
    split: f64,
    total: f64,
}

/// Each lap with how long it took, newest first.
fn rows(laps: &[f64]) -> Vec<Lap> {
    let mut before = 0.;
    let mut rows: Vec<Lap> = laps
        .iter()
        .enumerate()
        .map(|(index, &total)| {
            let lap = Lap {
                number: index + 1,
                split: total - before,
                total,
            };
            before = total;
            lap
        })
        .collect();
    rows.reverse();
    rows
}

/// The fastest and slowest splits, once there are two laps to compare.
fn extremes(rows: &[Lap]) -> (f64, f64) {
    if rows.len() < 2 {
        return (-1., -1.);
    }
    let fastest = rows
        .iter()
        .map(|row| row.split)
        .fold(f64::INFINITY, f64::min);
    let slowest = rows
        .iter()
        .map(|row| row.split)
        .fold(f64::NEG_INFINITY, f64::max);
    (fastest, slowest)
}

/// m:ss.t, or h:mm:ss.t from an hour, with hundredths as m:ss.cc.
fn format(ms: f64, hundredths: bool) -> String {
    let ms = ms.max(0.);
    let fraction = if hundredths {
        format!("{:02}", (ms / 10.).floor() as u64 % 100)
    } else {
        format!("{}", (ms / 100.).floor() as u64 % 10)
    };
    let seconds = (ms / 1000.).floor() as u64;
    let hours = seconds / 3600;
    let minutes = seconds / 60 % 60;
    let rest = format!("{:02}.{fraction}", seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{rest}")
    } else {
        format!("{minutes}:{rest}")
    }
}

/// "No laps", "1 lap", "3 laps".
fn lap_count(count: usize) -> String {
    match count {
        0 => "No laps".into(),
        1 => "1 lap".into(),
        _ => format!("{count} laps"),
    }
}

/// The empty list's line.
fn empty_text(list: List, history: Option<i64>) -> &'static str {
    match list {
        List::Laps => "Lap notes the time while the stopwatch runs.",
        List::Runs if history == Some(0) => "The history setting keeps no runs.",
        List::Runs => "Reset keeps the run here, with its laps.",
    }
}

/// What the right side lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum List {
    #[default]
    Laps,
    Runs,
}

impl List {
    fn value(self) -> &'static str {
        match self {
            Self::Laps => "laps",
            Self::Runs => "runs",
        }
    }
}

/// The registered view's payload: the clock module's state, as the panel
/// passes it; without one the view reads the module's own.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Payload {
    state: Option<Value>,
}

pub(crate) struct Stopwatch {
    /// The state the registered view was given; `None` reads the module's.
    given: Option<Value>,
    /// Registered and shown alone, rather than a tab the panel feeds.
    standalone: bool,
    clock: Clock,
    list: List,
    /// Redraws the time while it runs: every 30 ms with hundredths,
    /// otherwise every 50.
    tick: Option<(bool, Task<()>)>,
}

impl Stopwatch {
    pub(crate) fn new(state: &Value, cx: &mut Context<Self>) -> Self {
        let mut stopwatch = Self {
            given: None,
            standalone: false,
            clock: Clock::default(),
            list: List::Laps,
            tick: None,
        };
        stopwatch.update(state, cx);
        stopwatch
    }

    /// A new clock state from the panel; redraws only when it changed.
    pub(crate) fn update(&mut self, state: &Value, cx: &mut Context<Self>) {
        let clock: Clock = payload(state);
        if clock == self.clock {
            return;
        }
        self.clock = clock;
        cx.notify();
    }

    /// Keeps the redraw timer going while the stopwatch runs.
    fn keep_ticking(&mut self, cx: &mut Context<Self>) {
        let running = self.clock.stopwatch.running();
        let hundredths = self.clock.hundredths();
        if !running {
            self.tick = None;
            return;
        }
        if self
            .tick
            .as_ref()
            .is_some_and(|(fine, _)| *fine == hundredths)
        {
            return;
        }
        let every = Duration::from_millis(if hundredths { 30 } else { 50 });
        let task = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(every).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        });
        self.tick = Some((hundredths, task));
    }

    fn face(&self, elapsed: f64, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = cx.theme().clone();
        let running = self.clock.stopwatch.running();
        let hundredths = self.clock.hundredths();
        let time = t
            .text(format(elapsed, hundredths))
            .text_size(t.text_display * 1.4)
            .font_family(t.display_family.clone())
            .font_weight(t.weight_title)
            .font_features(tabular())
            .text_color(if running || elapsed > 0. {
                t.foreground
            } else {
                t.muted
            });
        let start = action_button("stopwatch-start", window, cx)
            .text(if running {
                "Pause"
            } else if elapsed > 0. {
                "Resume"
            } else {
                "Start"
            })
            .icon(if running { "pause" } else { "play" })
            .tone(Tone::Accent)
            .on_click(move |_, _, cx| {
                let what = if running { "pause" } else { "start" };
                cx.daemon().command("clock", "stopwatch", [what]);
            });
        let lap = action_button("stopwatch-lap", window, cx)
            .text("Lap")
            .icon("flag")
            .disabled(!running)
            .on_click(|_, _, cx| cx.daemon().command("clock", "stopwatch", ["lap"]));
        let reset = action_button("stopwatch-reset", window, cx)
            .text("Reset")
            .icon("restart_alt")
            .tone(Tone::Ghost)
            .disabled(running || elapsed <= 0.)
            .on_click(|_, _, cx| cx.daemon().command("clock", "stopwatch", ["reset"]));
        div()
            .w_1_2()
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .justify_center()
            .items_center()
            .gap(t.space_huge)
            .child(time)
            .child(
                div()
                    .flex()
                    .gap(t.space_small)
                    .child(start)
                    .child(lap)
                    .child(reset),
            )
            .into_any_element()
    }

    fn laps(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = cx.theme().clone();
        let hundredths = self.clock.hundredths();
        let rows = rows(&self.clock.stopwatch.laps);
        let (fastest, slowest) = extremes(&rows);
        rows.iter()
            .map(|row| {
                let mark = if row.split == fastest {
                    "Fastest"
                } else if row.split == slowest {
                    "Slowest"
                } else {
                    ""
                };
                div()
                    .id(("stopwatch-lap", row.number))
                    .flex_none()
                    .w_full()
                    .h(t.row_height - t.space_medium)
                    .flex()
                    .items_center()
                    .child(
                        t.text(format!("Lap {}", row.number))
                            .text_color(t.muted)
                            .w(px(52.)) // design: Stopwatch.qml's lap number
                            .flex_none(),
                    )
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .items_baseline()
                            .gap(t.space_small)
                            .child(
                                t.text(format(row.split, hundredths))
                                    .font_weight(t.weight_label)
                                    .font_features(tabular()),
                            )
                            .when(!mark.is_empty(), |el| {
                                el.child(t.text(mark).text_size(t.text_caption).text_color(t.muted))
                            }),
                    )
                    .child(
                        t.text(format(row.total, hundredths))
                            .text_color(t.muted)
                            .font_features(tabular()),
                    )
                    .into_any_element()
            })
            .collect()
    }

    fn runs(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let hundredths = self.clock.hundredths();
        let twelve = self.clock.twelve();
        self.clock
            .runs
            .iter()
            .enumerate()
            .map(|(index, run)| {
                let ended = time::local(run.ended);
                let copy = action_button(("stopwatch-copy-run", index), window, cx)
                    .icon("copy")
                    .tone(Tone::Ghost)
                    .on_click(move |_, _, cx| {
                        cx.daemon()
                            .command("clock", "copy-run", [format!("{}", index + 1)]);
                    });
                let t = cx.theme().clone();
                div()
                    .id(("stopwatch-run", index))
                    .flex_none()
                    .w_full()
                    .h(t.row_height - t.space_small)
                    .flex()
                    .items_center()
                    .gap(t.space_small)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                t.text(format!(
                                    "{}, {}",
                                    time::short_date(&ended),
                                    time::time(&ended, twelve)
                                ))
                                .font_weight(t.weight_label)
                                .overflow_hidden()
                                .text_ellipsis(),
                            )
                            .child(
                                t.text(lap_count(run.laps.len()))
                                    .text_size(t.text_caption)
                                    .text_color(t.muted)
                                    .overflow_hidden()
                                    .text_ellipsis(),
                            ),
                    )
                    .child(
                        t.text(format(run.total_ms, hundredths))
                            .font_weight(t.weight_label)
                            .font_features(tabular()),
                    )
                    .child(copy)
                    .into_any_element()
            })
            .collect()
    }

    fn side(&self, elapsed: f64, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let list = self.list;
        let laps = self.clock.stopwatch.laps.len();
        let runs = self.clock.runs.len();
        let options = vec![
            SegmentOption::new(
                "laps",
                if laps > 0 {
                    format!("Laps · {laps}")
                } else {
                    "Laps".into()
                },
            ),
            SegmentOption::new(
                "runs",
                if runs > 0 {
                    format!("Runs · {runs}")
                } else {
                    "Runs".into()
                },
            ),
        ];
        let entity = cx.entity();
        let t = cx.theme().clone();
        let pick = segmented("stopwatch-list", options, list.value())
            .keyboard(true)
            .w(px(196.)) // design: Stopwatch.qml's picker
            .h(px(32.))
            .bg(t.raised)
            .on_pick(move |value, _, cx| {
                let list = if value == "runs" {
                    List::Runs
                } else {
                    List::Laps
                };
                entity.update(cx, |this, cx| {
                    this.list = list;
                    cx.notify();
                });
            });
        let laps_list = list == List::Laps;
        let action = if laps_list { elapsed > 0. } else { runs > 0 };
        let action = action.then(|| {
            action_button("stopwatch-list-action", window, cx)
                .text(if laps_list { "Copy" } else { "Clear" })
                .icon(if laps_list { "copy" } else { "trash" })
                .tone(Tone::Ghost)
                .on_click(move |_, _, cx| {
                    let action = if laps_list { "copy-run" } else { "forget-run" };
                    cx.daemon().command("clock", action, Vec::<String>::new());
                })
        });
        let empty = if laps_list { laps == 0 } else { runs == 0 };
        let items = if laps_list {
            self.laps(cx)
        } else {
            self.runs(window, cx)
        };
        let t = cx.theme().clone();
        let content = if empty {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    t.text(empty_text(list, self.clock.history))
                        .text_color(t.muted)
                        .whitespace_normal()
                        .text_center(),
                )
                .into_any_element()
        } else {
            scroll_area(SharedString::from(format!("stopwatch-{}", list.value())))
                .size_full()
                .fade_color(t.surface)
                .children(items)
                .into_any_element()
        };
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .rounded(t.radius_surface)
            .bg(t.surface)
            .child(
                div()
                    .flex_none()
                    .pt(t.space_medium)
                    .px(t.space_medium)
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(pick)
                    .children(action),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .mt(t.space_small)
                    .mb(t.space_small)
                    .px(t.space_large)
                    .child(content),
            )
            .into_any_element()
    }
}

impl MochiView for Stopwatch {
    fn new(value: &Value, _init: ViewInit, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        Daemon::watch_state("clock", cx);
        let mut stopwatch = Self::new(&Value::Null, cx);
        stopwatch.given = payload::<Payload>(value).state;
        stopwatch.standalone = true;
        stopwatch
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.given = payload::<Payload>(value).state;
        cx.notify();
    }
}

impl Render for Stopwatch {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Registered and shown alone: the given state, or the module's.
        if let Some(state) = self.given.clone() {
            self.clock = payload(&state);
        } else if self.standalone {
            self.clock = cx.daemon().state("clock").map(payload).unwrap_or_default();
        }
        self.keep_ticking(cx);
        let elapsed = self.clock.stopwatch.elapsed(now_ms());
        div()
            .size_full()
            .flex()
            .child(self.face(elapsed, window, cx))
            .child(self.side(elapsed, window, cx))
    }
}

/// Registered too, so it shows alone with `{"state": ...}` and counts in
/// `mochi-ui --coverage`; the panel builds it with [`Stopwatch::new`].
pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Stopwatch>(MODULE, "Stopwatch");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::state::tests::tour_state;

    /// The tour's Panel step, and a running stopwatch with laps and a past
    /// run as `publish` in `modules/clock/src/lib.rs` sends them.
    #[test]
    fn the_states_parse() {
        let clock: Clock = payload(&tour_state());
        assert!(!clock.stopwatch.running());
        assert_eq!(clock.stopwatch.elapsed(5e12), 0.);
        assert!(clock.runs.is_empty() && clock.history.is_none());
        let clock: Clock = payload(&json!({
            "hours": "12", "precision": "hundredths", "history": 0,
            "stopwatch": { "since_ms": 10_000, "banked_ms": 2500, "laps": [1200, 1800] },
            "runs": [{ "ended": 1_792_607_400, "total_ms": 2800, "laps": [1200] }],
        }));
        assert!(clock.twelve() && clock.hundredths());
        assert!(clock.stopwatch.running());
        assert_eq!(clock.stopwatch.elapsed(11_000.), 3500.);
        assert_eq!(clock.stopwatch.elapsed(9_000.), 2500.);
        assert_eq!(clock.runs[0].laps, vec![1200.]);
        assert_eq!(
            empty_text(List::Runs, clock.history),
            "The history setting keeps no runs."
        );
        let given: Payload = payload(&json!({ "state": tour_state() }));
        assert!(given.state.is_some());
    }

    #[test]
    fn the_time_reads_as_qml_writes_it() {
        assert_eq!(format(0., false), "0:00.0");
        assert_eq!(format(2849., false), "0:02.8");
        assert_eq!(format(2849., true), "0:02.84");
        assert_eq!(format(61_005., true), "1:01.00");
        assert_eq!(format(3_723_456., false), "1:02:03.4");
        assert_eq!(format(3_723_456., true), "1:02:03.45");
    }

    #[test]
    fn laps_go_newest_first_with_the_extremes_named() {
        let rows = rows(&[1200., 1800., 2800.]);
        let splits: Vec<f64> = rows.iter().map(|row| row.split).collect();
        assert_eq!(splits, vec![1000., 600., 1200.]);
        assert_eq!(rows[0].number, 3);
        assert_eq!(rows[0].total, 2800.);
        assert_eq!(extremes(&rows), (600., 1200.));
        assert_eq!(extremes(&rows[..1]), (-1., -1.));
    }

    #[test]
    fn counts_and_empty_lines() {
        assert_eq!(lap_count(0), "No laps");
        assert_eq!(lap_count(1), "1 lap");
        assert_eq!(lap_count(4), "4 laps");
        assert_eq!(
            empty_text(List::Laps, None),
            "Lap notes the time while the stopwatch runs."
        );
        assert_eq!(
            empty_text(List::Runs, Some(10)),
            "Reset keeps the run here, with its laps."
        );
    }
}
