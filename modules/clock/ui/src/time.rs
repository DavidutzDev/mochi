//! `Time.js`: times and dates as the clock's tabs write them. The dates are
//! [`Zoned`], in this computer's zone as JavaScript's `Date` is; tests pass
//! a fixed zone. Names are English, as the kit's `clock_time` gives them.

use jiff::tz::TimeZone;
use jiff::{Timestamp, Zoned};
use mochi_ui_kit::clock_time::{day_name, month_name};

/// JavaScript's `Math.round`: halves go up, so -0.5 is 0.
pub(crate) fn js_round(value: f64) -> i64 {
    (value + 0.5).floor() as i64
}

/// The day of the week, 0 for Sunday, as `Date.getDay`.
fn weekday(date: &Zoned) -> u32 {
    date.weekday().to_sunday_zero_offset() as u32
}

/// Milliseconds since the epoch, as a `Date` holds it.
fn ms(date: &Zoned) -> i64 {
    date.timestamp().as_millisecond()
}

/// `new Date(seconds * 1000)`: epoch seconds as this computer's time. A
/// value out of range is the epoch.
pub(crate) fn local(seconds: f64) -> Zoned {
    from_ms((seconds * 1000.).round() as i64, TimeZone::system())
}

/// Epoch milliseconds in `zone`.
pub(crate) fn from_ms(ms: i64, zone: TimeZone) -> Zoned {
    Timestamp::from_millisecond(ms)
        .unwrap_or(Timestamp::UNIX_EPOCH)
        .to_zoned(zone)
}

/// `new Date()`.
pub(crate) fn now() -> Zoned {
    Zoned::now()
}

pub(crate) fn pad(value: i64) -> String {
    format!("{value:02}")
}

/// "19:30", or "7:30 PM" on a 12-hour clock.
pub(crate) fn time(date: &Zoned, twelve: bool) -> String {
    let hours = i64::from(date.hour());
    let minutes = pad(i64::from(date.minute()));
    if !twelve {
        return format!("{}:{minutes}", pad(hours));
    }
    let shown = if hours % 12 == 0 { 12 } else { hours % 12 };
    let half = if hours < 12 { "AM" } else { "PM" };
    format!("{shown}:{minutes} {half}")
}

/// The hour of the day as a clock in the forecast shows it: "14:00" or
/// "2 PM".
pub(crate) fn hour(value: i64, twelve: bool) -> String {
    if !twelve {
        return format!("{}:00", pad(value));
    }
    let shown = if value % 12 == 0 { 12 } else { value % 12 };
    format!("{shown} {}", if value < 12 { "AM" } else { "PM" })
}

/// Midnight starting `date`'s day.
pub(crate) fn day(date: &Zoned) -> Zoned {
    date.start_of_day().unwrap_or_else(|_| date.clone())
}

/// Whole days from `from`'s date to `to`'s.
pub(crate) fn days_between(from: &Zoned, to: &Zoned) -> i64 {
    js_round((ms(&day(to)) - ms(&day(from))) as f64 / 86_400_000.)
}

pub(crate) fn same_day(a: &Zoned, b: &Zoned) -> bool {
    days_between(a, b) == 0
}

/// How far `date` is from `now`: "in 5 min", "in 3 h", "tomorrow", "in 4
/// days", or the same into the past.
pub(crate) fn relative(date: &Zoned, now: &Zoned) -> String {
    let minutes = js_round((ms(date) - ms(now)) as f64 / 60_000.);
    let days = days_between(now, date);
    if minutes == 0 {
        return "now".into();
    }
    if minutes > 0 {
        if minutes < 60 {
            return format!("in {minutes} min");
        }
        if days == 0 {
            return format!("in {} h", js_round(minutes as f64 / 60.));
        }
        return if days == 1 {
            "tomorrow".into()
        } else {
            format!("in {days} days")
        };
    }
    if -minutes < 60 {
        return format!("{} min ago", -minutes);
    }
    if days == 0 {
        return format!("{} h ago", js_round(-minutes as f64 / 60.));
    }
    if days == -1 {
        "yesterday".into()
    } else {
        format!("{} days ago", -days)
    }
}

/// "Wed 21 Oct".
pub(crate) fn short_date(date: &Zoned) -> String {
    format!(
        "{} {} {}",
        day_name(weekday(date), true),
        date.day(),
        month_name(date.month() as u32 - 1, true)
    )
}

/// "Wednesday 21 October".
#[allow(dead_code)] // design: used by the Calendar and Focus tabs (unit U10b)
pub(crate) fn long_date(date: &Zoned) -> String {
    format!(
        "{} {} {}",
        day_name(weekday(date), false),
        date.day(),
        month_name(date.month() as u32 - 1, false)
    )
}

/// "2026-10-21", as the clock module's actions take it.
#[allow(dead_code)] // design: used by the Calendar and Focus tabs (unit U10b)
pub(crate) fn iso_date(date: &Zoned) -> String {
    format!(
        "{}-{}-{}",
        date.year(),
        pad(i64::from(date.month())),
        pad(i64::from(date.day()))
    )
}

/// "18:30", "6:30 pm" or "6 PM" as (hours, minutes) on a 24-hour clock, or
/// `None`. An hour alone needs AM or PM. The regular expression
/// `^\s*(\d{1,2})(?::(\d{2}))?\s*([AaPp][Mm])?\s*$`, by hand.
#[allow(dead_code)] // design: used by the Calendar and Focus tabs (unit U10b)
pub(crate) fn parse_time(text: &str) -> Option<(u32, u32)> {
    let rest = text.trim_start();
    let digits = rest.chars().take_while(char::is_ascii_digit).count();
    if !(1..=2).contains(&digits) {
        return None;
    }
    let mut hours: u32 = rest[..digits].parse().ok()?;
    let mut rest = &rest[digits..];
    let mut minutes = None;
    if let Some(after) = rest.strip_prefix(':') {
        let two = after.chars().take_while(char::is_ascii_digit).count();
        if two != 2 {
            return None;
        }
        minutes = Some(after[..2].parse::<u32>().ok()?);
        rest = &after[2..];
    }
    let rest = rest.trim_start();
    let (half, rest) = match rest.get(..2) {
        Some(word) if word.eq_ignore_ascii_case("am") || word.eq_ignore_ascii_case("pm") => {
            (Some(word.eq_ignore_ascii_case("pm")), &rest[2..])
        }
        _ => (None, rest),
    };
    if !rest.trim().is_empty() {
        return None;
    }
    if minutes.is_none() && half.is_none() {
        return None;
    }
    let minutes = minutes.unwrap_or(0);
    if let Some(pm) = half {
        if !(1..=12).contains(&hours) {
            return None;
        }
        hours = hours % 12 + if pm { 12 } else { 0 };
    }
    if hours > 23 || minutes > 59 {
        return None;
    }
    Some((hours, minutes))
}

#[cfg(test)]
mod tests {
    use jiff::tz::Offset;

    use super::*;

    /// The expected values are what `Time.js` gives under node with
    /// `TZ=Etc/GMT-2` (two hours ahead of UTC) and English names.
    fn at(seconds: i64) -> Zoned {
        let zone = TimeZone::fixed(Offset::from_hours(2).expect("a valid offset"));
        from_ms(seconds * 1000, zone)
    }

    /// Wed 21 Oct 2026, 10:30 at UTC+2.
    const BASE: i64 = 1_792_571_400;

    #[test]
    fn times() {
        assert_eq!(time(&at(BASE), false), "10:30");
        assert_eq!(time(&at(BASE), true), "10:30 AM");
        assert_eq!(time(&at(BASE + 3600 * 12), true), "10:30 PM");
        assert_eq!(time(&at(1_792_501_200), true), "3:00 PM");
        assert_eq!(time(&at(1_792_544_400), true), "3:00 AM");
    }

    #[test]
    fn hours() {
        let cases = [
            (0, "00:00", "12 AM"),
            (9, "09:00", "9 AM"),
            (12, "12:00", "12 PM"),
            (14, "14:00", "2 PM"),
            (23, "23:00", "11 PM"),
        ];
        for (value, day, twelve) in cases {
            assert_eq!(hour(value, false), day);
            assert_eq!(hour(value, true), twelve);
        }
    }

    #[test]
    fn days() {
        let cases = [
            (1_792_657_800, 1, false),
            (1_792_589_400, 0, true),
            (1_792_499_400, -1, false),
            (1_792_934_280, 4, false),
        ];
        for (to, days, same) in cases {
            assert_eq!(days_between(&at(BASE), &at(to)), days, "to {to}");
            assert_eq!(same_day(&at(BASE), &at(to)), same, "to {to}");
        }
    }

    #[test]
    fn relatives() {
        let cases = [
            (0, "now"),
            (29, "now"),
            (30, "in 1 min"),
            (31, "in 1 min"),
            (89, "in 1 min"),
            (90, "in 2 min"),
            (300, "in 5 min"),
            (3599, "in 1 h"),
            (3600, "in 1 h"),
            (10_800, "in 3 h"),
            (12_600, "in 4 h"),
            (86_400, "tomorrow"),
            (172_800, "in 2 days"),
            (432_000, "in 5 days"),
            (-29, "now"),
            (-30, "now"),
            (-31, "1 min ago"),
            (-300, "5 min ago"),
            (-3600, "1 h ago"),
            (-5400, "2 h ago"),
            (-86_400, "yesterday"),
            (-259_200, "3 days ago"),
        ];
        for (offset, text) in cases {
            assert_eq!(relative(&at(BASE + offset), &at(BASE)), text, "{offset}");
        }
        let zone = || TimeZone::fixed(Offset::from_hours(2).expect("a valid offset"));
        let now = from_ms(BASE * 1000, zone());
        for (ms, text) in [(29_999, "now"), (-30_000, "now"), (-30_001, "1 min ago")] {
            let date = from_ms(BASE * 1000 + ms, zone());
            assert_eq!(relative(&date, &now), text, "{ms} ms");
        }
    }

    #[test]
    fn dates() {
        let cases = [
            (BASE, "Wed 21 Oct", "Wednesday 21 October", "2026-10-21"),
            (
                1_796_027_400,
                "Mon 30 Nov",
                "Monday 30 November",
                "2026-11-30",
            ),
            (1_775_291_400, "Sat 4 Apr", "Saturday 4 April", "2026-04-04"),
        ];
        for (seconds, short, long, iso) in cases {
            assert_eq!(short_date(&at(seconds)), short);
            assert_eq!(long_date(&at(seconds)), long);
            assert_eq!(iso_date(&at(seconds)), iso);
        }
    }

    #[test]
    fn parsed_times() {
        let cases: [(&str, Option<(u32, u32)>); 20] = [
            ("18:30", Some((18, 30))),
            ("6:30 pm", Some((18, 30))),
            ("6 PM", Some((18, 0))),
            ("6", None),
            ("  7:05am ", Some((7, 5))),
            ("12am", Some((0, 0))),
            ("12 PM", Some((12, 0))),
            ("0 am", None),
            ("13 pm", None),
            ("24:00", None),
            ("23:59", Some((23, 59))),
            ("7:60", None),
            ("123", None),
            ("1:5", None),
            ("09:00", Some((9, 0))),
            ("9:00 Am", Some((9, 0))),
            (" 6:30pm", Some((18, 30))),
            ("6:30 p m", None),
            ("", None),
            ("ab", None),
        ];
        for (text, parsed) in cases {
            assert_eq!(parse_time(text), parsed, "{text:?}");
        }
    }
}
