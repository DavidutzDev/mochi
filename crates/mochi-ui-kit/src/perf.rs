//! Opt-in timing for finding lag: `MOCHI_UI_PERF=1` in mochi-ui's
//! environment logs, at info with the `perf` prefix and the milliseconds
//! since the process started:
//!
//! - startup milestones, up to each window's first frame;
//! - each daemon message whose handling on the main thread took long
//!   (parsing happens on the connection's thread and is logged with it);
//! - each island change: how long the view took to build, the time from
//!   the daemon's message to the first frame that shows it, and the frames
//!   drawn while the island moved (count, the longest and the 95th
//!   percentile of the draw time and of the time between frames).
//!
//! Nothing is measured or kept when it is off: every entry point checks
//! [`enabled`] first, which reads the environment once.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use gpui::WindowId;

/// A frame that takes longer misses a 60 Hz refresh.
const SLOW: Duration = Duration::from_micros(16_700);

/// The environment variable that turns the timing on.
pub const ENV: &str = "MOCHI_UI_PERF";

struct Clock {
    on: bool,
    /// `run_with`'s first line, close to exec.
    start: Instant,
}

static CLOCK: OnceLock<Clock> = OnceLock::new();

fn clock() -> &'static Clock {
    CLOCK.get_or_init(|| Clock {
        on: std::env::var_os(ENV).is_some_and(|value| !value.is_empty() && value != "0"),
        start: Instant::now(),
    })
}

/// Call first thing in `main`: the clock starts here, and the frame hook is
/// set when timing is on.
pub fn start() {
    if clock().on {
        gpui::set_frame_timing_hook(frame_drawn);
    }
}

/// Whether `MOCHI_UI_PERF` is set.
pub fn enabled() -> bool {
    clock().on
}

/// Milliseconds since [`start`].
pub fn now_ms() -> f64 {
    ms(clock().start.elapsed())
}

/// Milliseconds since `at`.
pub fn ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.
}

/// Logs one line with the time since start, when timing is on.
#[macro_export]
macro_rules! perf {
    ($($arg:tt)*) => {
        if $crate::perf::enabled() {
            ::log::info!("perf {:>9.1} {}", $crate::perf::now_ms(), format_args!($($arg)*));
        }
    };
}

/// Runs `f` and logs its duration under `what` when it took `min` or more.
pub fn time<R>(what: &str, min: Duration, f: impl FnOnce() -> R) -> R {
    if !enabled() {
        return f();
    }
    let started = Instant::now();
    let result = f();
    let took = started.elapsed();
    if took >= min {
        perf!("{what}: {:.2} ms", ms(took));
    }
    result
}

/// The frames of one island change.
struct Burst {
    label: String,
    /// When the daemon's message arrived on the connection's thread.
    since: Instant,
    first: Option<Instant>,
    last: Option<Instant>,
    draws: Vec<Duration>,
    presents: Vec<Duration>,
    gaps: Vec<Duration>,
}

#[derive(Default)]
struct Frames {
    bursts: HashMap<WindowId, Burst>,
    /// Windows that haven't drawn yet, with their name.
    unseen: HashMap<WindowId, String>,
}

thread_local! {
    static FRAMES: RefCell<Frames> = RefCell::default();
}

/// Logs the first frame `window` draws, under `name`.
pub fn watch_first_frame(window: WindowId, name: impl Into<String>) {
    if enabled() {
        FRAMES.with(|frames| frames.borrow_mut().unseen.insert(window, name.into()));
    }
}

/// Starts collecting `window`'s frames for a change named `label` that the
/// daemon asked for at `since`. A burst still open is logged first.
pub fn begin_burst(window: WindowId, label: String, since: Instant) {
    if !enabled() {
        return;
    }
    end_burst(window);
    FRAMES.with(|frames| {
        frames.borrow_mut().bursts.insert(
            window,
            Burst {
                label,
                since,
                first: None,
                last: None,
                draws: Vec::new(),
                presents: Vec::new(),
                gaps: Vec::new(),
            },
        )
    });
}

/// Logs and forgets `window`'s burst, if one is open.
pub fn end_burst(window: WindowId) {
    if !enabled() {
        return;
    }
    let Some(burst) = FRAMES.with(|frames| frames.borrow_mut().bursts.remove(&window)) else {
        return;
    };
    let first = burst
        .first
        .map(|first| format!("{:.1}", ms(first - burst.since)))
        .unwrap_or_else(|| "-".into());
    perf!(
        "island {}: first frame {first} ms after the message, {} frames, draw max {:.2} p95 {:.2} ms, present max {:.2} p95 {:.2} ms, gap max {:.1} p95 {:.1} ms",
        burst.label,
        burst.draws.len(),
        max(&burst.draws),
        p95(&burst.draws),
        max(&burst.presents),
        p95(&burst.presents),
        max(&burst.gaps),
        p95(&burst.gaps),
    );
    // Frames that missed a 60 Hz deadline, by number.
    let slow: Vec<String> = (0..burst.draws.len())
        .filter(|&index| burst.draws[index] + burst.presents[index] > SLOW)
        .map(|index| {
            format!(
                "#{index} draw {:.1} present {:.1}",
                ms(burst.draws[index]),
                ms(burst.presents[index])
            )
        })
        .collect();
    if !slow.is_empty() {
        perf!("  slow frames: {}", slow.join(", "));
    }
}

fn frame_drawn(window: WindowId, draw: Duration, present: Duration) {
    let now = Instant::now();
    FRAMES.with(|frames| {
        let mut frames = frames.borrow_mut();
        if let Some(name) = frames.unseen.remove(&window) {
            perf!(
                "first frame of {name}: draw {:.2} ms, present {:.2} ms",
                ms(draw),
                ms(present)
            );
        }
        if let Some(burst) = frames.bursts.get_mut(&window) {
            if burst.first.is_none() {
                burst.first = Some(now);
            }
            if let Some(last) = burst.last {
                burst.gaps.push(now - last);
            }
            burst.last = Some(now);
            burst.draws.push(draw);
            burst.presents.push(present);
        }
    });
}

fn max(values: &[Duration]) -> f64 {
    values.iter().max().copied().map(ms).unwrap_or(0.)
}

fn p95(values: &[Duration]) -> f64 {
    if values.is_empty() {
        return 0.;
    }
    let mut sorted = values.to_vec();
    sorted.sort();
    let index = ((sorted.len() as f64 * 0.95).ceil() as usize).saturating_sub(1);
    ms(sorted[index.min(sorted.len() - 1)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn p95_takes_the_value_below_which_95_percent_fall() {
        let values: Vec<Duration> = (1..=100).map(Duration::from_millis).collect();
        assert_eq!(p95(&values), 95.);
        assert_eq!(p95(&[Duration::from_millis(3)]), 3.);
        assert_eq!(p95(&[]), 0.);
        assert_eq!(max(&values), 100.);
    }
}
