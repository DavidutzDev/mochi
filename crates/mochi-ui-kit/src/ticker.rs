//! A clock for motion that only decorates, like a wave drifting or bars
//! bouncing (`Ticker.qml` and `Pulse.qml`).
//!
//! Every running [`Ticker`] follows one shared pulse that beats 30 times a
//! second, and only while at least one runs. Each beat re-renders the views
//! whose tickers run, so a wave and the bars beside it move in the same frame.
//! A view runs its ticker only while it can be seen:
//!
//! ```ignore
//! let shows = cx.daemon().shows(&self.window) && !cx.theme().reduced_motion;
//! self.ticker.set_running(shows, cx);
//! let phase = self.ticker.now(cx) / 1000.0;
//! ```
//!
//! An animation would draw a frame for every one of the monitor's, 144 or 240
//! a second, for motion that reads the same at 30. Stopped, `now` holds where
//! it was. Decorative motion uses this, never `request_animation_frame`.

use std::rc::{Rc, Weak};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gpui::{App, Context, EntityId, Global};

/// How often the pulse beats.
pub const BEAT: Duration = Duration::from_millis(33);

/// The time in milliseconds since the Unix epoch, as QML's `Date.now()`.
pub fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0., |since| since.as_secs_f64() * 1000.)
}

/// One view's clock. See the module docs.
#[derive(Debug, Default)]
pub struct Ticker {
    /// Held while running; the pulse counts the tickers whose token lives.
    token: Option<Rc<Token>>,
    /// Where `now` was when it started or stopped.
    now: f64,
}

#[derive(Debug)]
struct Token {
    view: EntityId,
}

/// The shared clock every running ticker follows.
#[derive(Debug, Default)]
struct Pulse {
    tickers: Vec<Weak<Token>>,
    /// The time at the last beat, in milliseconds.
    now: f64,
    beating: bool,
}

impl Global for Pulse {}

impl Ticker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Run while `running`, which the owner binds to whether it can be seen.
    /// Cheap to call on every render.
    pub fn set_running<V: 'static>(&mut self, running: bool, cx: &mut Context<V>) {
        if running == self.token.is_some() {
            return;
        }
        if running {
            let token = Rc::new(Token {
                view: cx.entity_id(),
            });
            self.now = now_ms();
            cx.default_global::<Pulse>()
                .tickers
                .push(Rc::downgrade(&token));
            self.token = Some(token);
            start(cx);
        } else {
            self.now = self.now(cx);
            self.token = None;
        }
    }

    pub fn running(&self) -> bool {
        self.token.is_some()
    }

    /// The time in milliseconds since the Unix epoch: the last beat's while
    /// running, the time it stopped otherwise.
    pub fn now(&self, cx: &App) -> f64 {
        if self.token.is_none() {
            return self.now;
        }
        let pulse = cx.try_global::<Pulse>().map_or(0., |pulse| pulse.now);
        pulse.max(self.now)
    }
}

/// How many tickers run now.
pub fn running(cx: &App) -> usize {
    cx.try_global::<Pulse>().map_or(0, |pulse| {
        pulse
            .tickers
            .iter()
            .filter(|ticker| ticker.strong_count() > 0)
            .count()
    })
}

fn start(cx: &mut App) {
    let pulse = cx.default_global::<Pulse>();
    if pulse.beating {
        return;
    }
    pulse.beating = true;
    pulse.now = now_ms();
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(BEAT).await;
            if !cx.update(beat) {
                break;
            }
        }
    })
    .detach();
}

/// Move the clock on and redraw the views that follow it. Returns whether to
/// keep beating.
fn beat(cx: &mut App) -> bool {
    let pulse = cx.default_global::<Pulse>();
    pulse.tickers.retain(|ticker| ticker.strong_count() > 0);
    if pulse.tickers.is_empty() {
        pulse.beating = false;
        return false;
    }
    pulse.now = now_ms();
    let mut views: Vec<EntityId> = pulse
        .tickers
        .iter()
        .filter_map(|ticker| ticker.upgrade().map(|token| token.view))
        .collect();
    views.sort_unstable();
    views.dedup();
    for view in views {
        cx.notify(view);
    }
    true
}
