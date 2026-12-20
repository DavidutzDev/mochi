//! `Position.qml`: where playback is now. The daemon sends the position as
//! it was at `read_at_ms`; [`Clock`] moves it on while the track plays.
//!
//! It also holds [`Track`], the payload every media view reads: the media
//! module's state, or an activity's or bubble's payload, which are the same.

use std::time::Duration;

use gpui::{Context, Task};
use mochi_ui_kit::ticker::now_ms;
use serde::Deserialize;

/// The media module's payload (`modules/media/src/notice.rs`, `payload`),
/// with the settings' `line`.
#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Track {
    pub player: Option<String>,
    pub status: Option<String>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub art: Option<String>,
    pub length_ms: Option<f64>,
    pub position_ms: Option<f64>,
    pub read_at_ms: Option<f64>,
    pub rate: Option<f64>,
    pub can_previous: bool,
    pub can_next: bool,
    pub can_play_pause: bool,
    pub can_seek: bool,
    pub volume: Option<f64>,
    pub can_volume: bool,
    pub players: Vec<serde_json::Value>,
    pub line: LineSettings,
}

/// How the settings draw the progress line (`Line.qml`).
#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct LineSettings {
    pub wavy: Option<bool>,
    pub color: Option<String>,
    pub card_seeks: Option<bool>,
}

impl Track {
    pub fn playing(&self) -> bool {
        self.status.as_deref() == Some("playing")
    }

    pub fn paused(&self) -> bool {
        self.status.as_deref() == Some("paused")
    }

    pub fn title(&self) -> &str {
        self.title.as_deref().unwrap_or_default()
    }

    pub fn artist(&self) -> &str {
        self.artist.as_deref().unwrap_or_default()
    }

    pub fn player(&self) -> &str {
        self.player.as_deref().unwrap_or_default()
    }

    pub fn art(&self) -> &str {
        self.art.as_deref().unwrap_or_default()
    }

    /// The track's length in milliseconds, 0 without one.
    pub fn length(&self) -> f64 {
        self.length_ms.unwrap_or(0.)
    }

    /// The position at `now` (milliseconds since the epoch): moved on while
    /// playing, and kept within the track.
    pub fn position(&self, now: f64) -> f64 {
        let Some(mut position) = self.position_ms else {
            return 0.;
        };
        if self.playing() {
            position += (now - self.read_at_ms.unwrap_or(0.)) * self.rate.unwrap_or(1.);
        }
        let length = self.length();
        let position = if length > 0. {
            position.min(length)
        } else {
            position
        };
        position.max(0.)
    }

    /// From 0 to 1, or 0 for a track without a length.
    pub fn progress(&self, now: f64) -> f64 {
        let length = self.length();
        if length > 0. {
            self.position(now) / length
        } else {
            0.
        }
    }

    /// Whether several players have a track, so arrows switch between them.
    pub fn several(&self) -> bool {
        self.players.len() > 1
    }

    /// The player's own volume in percent.
    pub fn volume(&self) -> u32 {
        self.volume.unwrap_or(0.).max(0.).round() as u32
    }
}

/// `Position.qml`'s `now`: reset when a payload comes, and moved on every
/// half second while the track plays. The timer finds it in the view that
/// holds it through `clock`.
pub(crate) struct Clock {
    now: f64,
    timer: Option<Task<()>>,
}

impl Clock {
    pub fn new() -> Self {
        Self {
            now: now_ms(),
            timer: None,
        }
    }

    /// A new payload: `now` is now, and the timer runs while playing.
    pub fn reset<V: 'static>(
        &mut self,
        playing: bool,
        clock: fn(&mut V) -> &mut Clock,
        cx: &mut Context<V>,
    ) {
        self.now = now_ms();
        if !playing {
            self.timer = None;
        } else if self.timer.is_none() {
            self.timer = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(500))
                        .await;
                    let ticked = this.update(cx, |view, cx| {
                        clock(view).now = now_ms();
                        cx.notify();
                    });
                    if ticked.is_err() {
                        break;
                    }
                }
            }));
        }
    }

    /// The time the position is read at, in milliseconds since the epoch.
    pub fn now(&self) -> f64 {
        self.now
    }
}

/// `m:ss`, or `h:mm:ss` from an hour on.
pub(crate) fn time(milliseconds: f64) -> String {
    let seconds = (milliseconds / 1000.).floor().max(0.) as u64;
    let minutes = seconds / 60;
    let rest = seconds % 60;
    if minutes < 60 {
        format!("{minutes}:{rest:02}")
    } else {
        format!("{}:{:02}:{rest:02}", minutes / 60, minutes % 60)
    }
}

/// The seek command's argument: seconds with two decimals, as
/// `(value * length / 1000).toFixed(2)`.
pub(crate) fn seconds(milliseconds: f64) -> String {
    format!("{:.2}", milliseconds / 1000.)
}

// Position.qml is a helper component: nothing to register.
pub(crate) fn register(_reg: &mut mochi_ui_kit::Registry) {}

#[cfg(test)]
pub(crate) mod tests {
    use mochi_ui_kit::payload;
    use serde_json::json;

    use super::*;

    /// The tour step's payload in `modules/media/src/tour.rs`.
    pub(crate) fn tour() -> serde_json::Value {
        json!({
            "player": "Spotify",
            "status": "playing",
            "title": "Teardrop",
            "artist": "Massive Attack",
            "album": "Mezzanine",
            "art": "",
            "length_ms": 330000,
            "position_ms": 61000,
            "read_at_ms": 0,
            "rate": 0.0,
            "can_previous": true,
            "can_next": true,
            "can_play_pause": true,
            "can_seek": true,
            "volume": 70,
            "can_volume": true,
            "players": [
                {"name": "Spotify", "shown": true, "playing": true, "volume": 70}
            ]
        })
    }

    #[test]
    fn the_tour_payload_parses() {
        let track: Track = payload(&tour());
        assert!(track.playing());
        assert_eq!(track.title(), "Teardrop");
        assert_eq!(track.artist(), "Massive Attack");
        assert_eq!(track.player(), "Spotify");
        assert_eq!(track.length(), 330_000.);
        assert_eq!(track.volume(), 70);
        assert!(track.can_volume && track.can_seek && track.can_next);
        assert!(!track.several());
        // A rate of 0 holds the position, however late it is read.
        assert_eq!(track.position(1e12), 61_000.);
        assert!((track.progress(0.) - 61. / 330.).abs() < 1e-9);
        assert_eq!(track.line, LineSettings::default());
    }

    /// The daemon's own payload, nulls and the settings' line included.
    #[test]
    fn the_module_payload_parses() {
        let track: Track = payload(&json!({
            "player": "mpv",
            "status": "paused",
            "title": "Song",
            "artist": "",
            "album": "",
            "art": null,
            "length_ms": null,
            "position_ms": null,
            "read_at_ms": 2000,
            "rate": 1.0,
            "can_previous": false,
            "can_next": false,
            "can_play_pause": true,
            "can_seek": false,
            "volume": null,
            "can_volume": false,
            "players": [{"name": "mpv"}, {"name": "Spotify"}],
            "line": {"wavy": false, "color": "accent", "card_seeks": true}
        }));
        assert!(track.paused());
        assert_eq!(track.art(), "");
        assert_eq!(track.length(), 0.);
        assert_eq!(track.position(10_000.), 0.);
        assert_eq!(track.progress(10_000.), 0.);
        assert!(track.several());
        assert_eq!(track.line.wavy, Some(false));
        assert_eq!(track.line.color.as_deref(), Some("accent"));
        assert_eq!(track.line.card_seeks, Some(true));
    }

    #[test]
    fn the_position_moves_on_while_playing() {
        let track: Track = payload(&json!({
            "status": "playing",
            "length_ms": 10_000,
            "position_ms": 1_000,
            "read_at_ms": 5_000,
            "rate": 2.0
        }));
        assert_eq!(track.position(6_000.), 3_000.);
        // Never past the end, nor before the start.
        assert_eq!(track.position(60_000.), 10_000.);
        assert_eq!(track.position(0.), 0.);
        // Without a rate, at normal speed.
        let track: Track = payload(&json!({
            "status": "playing", "position_ms": 1_000, "read_at_ms": 5_000
        }));
        assert_eq!(track.position(6_000.), 2_000.);
    }

    #[test]
    fn times_read_like_the_qml() {
        assert_eq!(time(0.), "0:00");
        assert_eq!(time(61_000.), "1:01");
        assert_eq!(time(330_000.), "5:30");
        assert_eq!(time(3_599_999.), "59:59");
        assert_eq!(time(3_600_000.), "1:00:00");
        assert_eq!(time(3_725_000.), "1:02:05");
        assert_eq!(seconds(61_234.), "61.23");
        assert_eq!(seconds(0.), "0.00");
    }
}
