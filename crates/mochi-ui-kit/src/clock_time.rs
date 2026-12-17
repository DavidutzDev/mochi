//! `ClockTime`: the time now, here or in a time zone, in parts, for clocks.
//!
//! QML had no time zone database, so a module reads each zone's offset
//! from the system and publishes it (`mochi_core::zones`): the zone's time
//! is UTC moved by that offset. This keeps that behavior, so a clock shows
//! what the module said, and the views port one to one: until the module
//! has read a zone, and for a zone the system doesn't know, it's this
//! computer's time. jiff reads the computer's own zone.

use std::time::Duration;

use gpui::{Context, Task};
use jiff::Timestamp;
use jiff::civil::Weekday;
use jiff::tz::{Offset, TimeZone};
use serde_json::Value;

/// One moment, split up as a clock shows it. `day` is 0 for Sunday and
/// `month` 0 for January, as JavaScript's `Date` has them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Parts {
    pub hours: u32,
    pub minutes: u32,
    pub seconds: u32,
    pub day: u32,
    pub date: u32,
    pub month: u32,
    pub year: i32,
}

/// A clock for one zone, or for this computer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClockTime {
    /// Like "Europe/Paris"; empty for this computer's.
    pub zone: String,
    /// Seconds from UTC, once the module has read the zone.
    pub offset: Option<i64>,
    /// The module said the system doesn't know the zone.
    pub unknown: bool,
}

impl ClockTime {
    /// This computer's clock.
    pub fn here() -> Self {
        Self::default()
    }

    /// The clock for `zone`, from the state of the module that read the
    /// zones: `zones` (offsets in seconds by zone) and `unknownZones`.
    pub fn new(payload: &Value, zone: &str) -> Self {
        if zone.is_empty() {
            return Self::here();
        }
        let offset = payload
            .get("zones")
            .and_then(|zones| zones.get(zone))
            .and_then(Value::as_f64)
            .map(|seconds| seconds.round() as i64);
        let unknown = payload
            .get("unknownZones")
            .and_then(Value::as_array)
            .is_some_and(|zones| zones.iter().any(|z| z.as_str() == Some(zone)));
        Self {
            zone: zone.to_owned(),
            offset,
            unknown,
        }
    }

    /// Whether the time shown is the zone's (or it's this computer's
    /// clock): false until the module has read the zone.
    pub fn known(&self) -> bool {
        self.zone.is_empty() || self.offset.is_some()
    }

    /// The zone's last part, like "New York".
    pub fn city(&self) -> String {
        self.zone
            .rsplit('/')
            .next()
            .unwrap_or_default()
            .replace('_', " ")
    }

    /// The parts at `now`.
    pub fn parts_at(&self, now: Timestamp) -> Parts {
        let zone = match self.offset.filter(|_| !self.zone.is_empty()) {
            Some(seconds) => match Offset::from_seconds(seconds.clamp(-93_599, 93_599) as i32) {
                Ok(offset) => TimeZone::fixed(offset),
                Err(_) => TimeZone::UTC,
            },
            None => TimeZone::system(),
        };
        let time = now.to_zoned(zone);
        Parts {
            hours: time.hour() as u32,
            minutes: time.minute() as u32,
            seconds: time.second() as u32,
            day: match time.weekday() {
                Weekday::Sunday => 0,
                other => other.to_monday_one_offset() as u32,
            },
            date: time.day() as u32,
            month: time.month() as u32 - 1,
            year: time.year() as i32,
        }
    }

    /// The parts now.
    pub fn parts(&self) -> Parts {
        self.parts_at(Timestamp::now())
    }
}

/// Two digits: `pad(7)` is "07".
pub fn pad(value: u32) -> String {
    format!("{value:02}")
}

impl Parts {
    /// The hour as a clock shows it: 9 or 12 on a 12-hour clock, 09 on a
    /// 24-hour one.
    pub fn hour(&self, twelve: bool) -> String {
        if !twelve {
            return pad(self.hours);
        }
        let hour = self.hours % 12;
        (if hour == 0 { 12 } else { hour }).to_string()
    }

    /// "09:50", "9:50" on a 12-hour clock, with ":07" for the seconds.
    pub fn time(&self, twelve: bool, seconds: bool) -> String {
        let text = format!("{}:{}", self.hour(twelve), pad(self.minutes));
        if seconds {
            format!("{text}:{}", pad(self.seconds))
        } else {
            text
        }
    }

    /// "AM" or "PM".
    pub fn half(&self) -> &'static str {
        if self.hours < 12 { "AM" } else { "PM" }
    }

    /// "Wednesday, 7 October", or "Wed 7 Oct" short.
    pub fn date(&self, short: bool) -> String {
        let day = day_name(self.day, short);
        let month = month_name(self.month, short);
        if short {
            format!("{day} {} {month}", self.date)
        } else {
            format!("{day}, {} {month}", self.date)
        }
    }
}

/// A day's name, 0 for Sunday.
pub fn day_name(day: u32, short: bool) -> &'static str {
    const LONG: [&str; 7] = [
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ];
    const SHORT: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    let i = (day % 7) as usize;
    if short { SHORT[i] } else { LONG[i] }
}

/// A month's name, 0 for January.
pub fn month_name(month: u32, short: bool) -> &'static str {
    const LONG: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    const SHORT: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let i = (month % 12) as usize;
    if short { SHORT[i] } else { LONG[i] }
}

/// How often a clock ticks: every second with seconds, otherwise every
/// five, as `ClockTime.qml`'s timer.
pub fn interval(seconds: bool) -> Duration {
    Duration::from_secs(if seconds { 1 } else { 5 })
}

/// Redraws the view every [`interval`] while the returned task lives. Keep
/// it in the view; drop it to stop, like when the clock can't be seen.
pub fn tick<V: 'static>(cx: &mut Context<V>, seconds: bool) -> Task<()> {
    let every = interval(seconds);
    cx.spawn(async move |this, cx| {
        loop {
            cx.background_executor().timer(every).await;
            if this.update(cx, |_, cx| cx.notify()).is_err() {
                break;
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn at(text: &str) -> Timestamp {
        text.parse().expect("a timestamp")
    }

    #[test]
    fn zone_from_the_payload() {
        let payload = json!({"zones": {"Asia/Tokyo": 32400}, "unknownZones": ["Mars/Olympus"]});
        let tokyo = ClockTime::new(&payload, "Asia/Tokyo");
        assert!(tokyo.known());
        assert_eq!(tokyo.city(), "Tokyo");
        let parts = tokyo.parts_at(at("2026-10-07T23:50:07Z"));
        // 23:50 UTC is 08:50 the next day in Tokyo: a Thursday.
        assert_eq!((parts.hours, parts.minutes, parts.seconds), (8, 50, 7));
        assert_eq!((parts.day, parts.date, parts.month, parts.year), (4, 8, 9, 2026));
        let mars = ClockTime::new(&payload, "Mars/Olympus");
        assert!(mars.unknown && !mars.known());
        assert_eq!(ClockTime::new(&payload, "America/New_York").city(), "New York");
    }

    #[test]
    fn formats_as_the_qml() {
        let parts = Parts {
            hours: 21,
            minutes: 5,
            seconds: 7,
            day: 3,
            date: 7,
            month: 9,
            year: 2026,
        };
        assert_eq!(parts.hour(false), "21");
        assert_eq!(parts.hour(true), "9");
        assert_eq!(parts.time(true, true), "9:05:07");
        assert_eq!(parts.time(false, false), "21:05");
        assert_eq!(parts.half(), "PM");
        assert_eq!(parts.date(false), "Wednesday, 7 October");
        assert_eq!(parts.date(true), "Wed 7 Oct");
        let midnight = Parts { hours: 0, ..parts };
        assert_eq!(midnight.hour(true), "12");
        assert_eq!(midnight.hour(false), "00");
        assert_eq!(midnight.half(), "AM");
    }

    #[test]
    fn negative_offsets() {
        let payload = json!({"zones": {"America/New_York": -14400}});
        let parts = ClockTime::new(&payload, "America/New_York").parts_at(at("2026-10-07T02:00:00Z"));
        assert_eq!((parts.hours, parts.date, parts.day), (22, 6, 2));
    }
}
