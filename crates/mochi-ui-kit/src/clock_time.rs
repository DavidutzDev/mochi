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

    /// The parts in a Qt date or time format, as `Qt.formatTime`,
    /// `Qt.formatDate` and `Qt.locale().toString(date, format)` write them
    /// in English: `h`, `hh`, `H`, `HH`, `m`, `mm`, `s`, `ss`, `z`, `zzz`,
    /// `AP`, `ap`, `A`, `a`, `d` to `dddd`, `M` to `MMMM`, `yy`, `yyyy`, and
    /// text in single quotes. `h` is the 12-hour clock when the format has
    /// an AM/PM marker, as in Qt.
    pub fn format(&self, format: &str) -> String {
        let chars: Vec<char> = format.chars().collect();
        let twelve = chars.iter().any(|c| *c == 'a' || *c == 'A');
        let mut out = String::new();
        let mut i = 0;
        while i < chars.len() {
            let c = chars[i];
            if c == '\'' {
                // Quoted text; '' is a quote.
                if chars.get(i + 1) == Some(&'\'') {
                    out.push('\'');
                    i += 2;
                    continue;
                }
                i += 1;
                while i < chars.len() {
                    if chars[i] == '\'' {
                        if chars.get(i + 1) == Some(&'\'') {
                            out.push('\'');
                            i += 2;
                            continue;
                        }
                        i += 1;
                        break;
                    }
                    out.push(chars[i]);
                    i += 1;
                }
                continue;
            }
            let run = chars[i..].iter().take_while(|have| **have == c).count();
            let take = |most: usize| run.min(most);
            let used = match c {
                'h' | 'H' => {
                    let n = take(2);
                    let hour = if c == 'h' && twelve {
                        match self.hours % 12 {
                            0 => 12,
                            hour => hour,
                        }
                    } else {
                        self.hours
                    };
                    out.push_str(&number(hour, n));
                    n
                }
                'm' => {
                    let n = take(2);
                    out.push_str(&number(self.minutes, n));
                    n
                }
                's' => {
                    let n = take(2);
                    out.push_str(&number(self.seconds, n));
                    n
                }
                'z' => {
                    // No milliseconds in the parts.
                    let n = if run >= 3 { 3 } else { 1 };
                    out.push_str(if n == 3 { "000" } else { "0" });
                    n
                }
                'A' | 'a' => {
                    let upper = c == 'A';
                    let marker = chars.get(i + 1).is_some_and(|next| *next == 'P' || *next == 'p');
                    let half = self.half();
                    out.push_str(&if upper {
                        half.to_owned()
                    } else {
                        half.to_lowercase()
                    });
                    if marker { 2 } else { 1 }
                }
                'd' => {
                    let n = take(4);
                    match n {
                        1 | 2 => out.push_str(&number(self.date, n)),
                        _ => out.push_str(day_name(self.day, n == 3)),
                    }
                    n
                }
                'M' => {
                    let n = take(4);
                    match n {
                        1 | 2 => out.push_str(&number(self.month + 1, n)),
                        _ => out.push_str(month_name(self.month, n == 3)),
                    }
                    n
                }
                'y' if run >= 4 => {
                    out.push_str(&format!("{:04}", self.year));
                    4
                }
                'y' if run >= 2 => {
                    out.push_str(&format!("{:02}", self.year.rem_euclid(100)));
                    2
                }
                other => {
                    out.push(other);
                    1
                }
            };
            i += used;
        }
        out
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

/// `value` with at least `digits` digits.
fn number(value: u32, digits: usize) -> String {
    format!("{value:0digits$}")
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

/// How long until the clock next turns a second (or a minute), plus a
/// little so the redraw lands after it, as QML's `SystemClock` ticks on the
/// turn.
pub fn until_turn(now: Timestamp, seconds: bool) -> Duration {
    let unit: i128 = if seconds { 1_000_000_000 } else { 60_000_000_000 };
    let into = now.as_nanosecond().rem_euclid(unit);
    let left = u64::try_from(unit - into).unwrap_or(0);
    Duration::from_nanos(left) + Duration::from_millis(5)
}

/// Redraws the view each time the clock turns a second (with `seconds`) or
/// a minute, while the returned task lives: `SystemClock` with
/// `precision: Seconds` or `Minutes`. Keep it in the view.
pub fn tick_on_turn<V: 'static>(cx: &mut Context<V>, seconds: bool) -> Task<()> {
    cx.spawn(async move |this, cx| {
        loop {
            let wait = until_turn(Timestamp::now(), seconds);
            cx.background_executor().timer(wait).await;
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

    #[test]
    fn qt_formats() {
        let parts = Parts {
            hours: 21,
            minutes: 5,
            seconds: 7,
            day: 3,
            date: 7,
            month: 9,
            year: 2026,
        };
        // What Qt.formatTime and Qt.locale().toString give for these.
        assert_eq!(parts.format("HH:mm"), "21:05");
        assert_eq!(parts.format("H:mm:ss"), "21:05:07");
        assert_eq!(parts.format("h:mm AP"), "9:05 PM");
        assert_eq!(parts.format("hh:mm ap"), "09:05 pm");
        assert_eq!(parts.format("h:mm"), "21:05");
        assert_eq!(parts.format("ddd d MMM"), "Wed 7 Oct");
        assert_eq!(parts.format("dddd, dd MMMM yyyy"), "Wednesday, 07 October 2026");
        assert_eq!(parts.format("d/M/yy"), "7/10/26");
        assert_eq!(parts.format("HH'h'mm"), "21h05");
        assert_eq!(parts.format("'it''s' HH"), "it's 21");
        let midnight = Parts { hours: 0, ..parts };
        assert_eq!(midnight.format("h:mm a"), "12:05 am");
    }

    #[test]
    fn ticks_land_on_the_turn() {
        let now = at("2026-10-07T23:50:07.250Z");
        assert_eq!(until_turn(now, true), Duration::from_millis(755));
        assert_eq!(until_turn(now, false), Duration::from_millis(52_755));
    }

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
