//! The weather module's state, which every view gets as its payload, and
//! the words and numbers the QML views make of it.

use std::time::{SystemTime, UNIX_EPOCH};

use serde::Deserialize;

/// The module's state, as `modules/weather/src/lib.rs` publishes it. Each
/// field the QML reads with `?.` and `??` is optional or defaults here.
#[derive(Debug, Default, Clone, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Weather {
    pub configured: bool,
    /// Whether the cards say "Set a place" before a place is set.
    pub prompt: Option<bool>,
    pub loading: bool,
    pub error: Option<String>,
    /// When the next fetch is due; none after a failure that waits for new
    /// settings.
    pub next: Option<f64>,
    pub updated: Option<f64>,
    pub stale_after: Option<f64>,
    pub unit: Units,
    pub place: Option<Place>,
    pub utc_offset: Option<f64>,
    pub current: Option<Current>,
    pub hourly: Vec<Hour>,
    pub daily: Vec<Day>,
}

#[derive(Debug, Default, Clone, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Units {
    pub temperature: Option<String>,
    pub speed: Option<String>,
}

#[derive(Debug, Default, Clone, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Place {
    pub name: Option<String>,
    pub country: Option<String>,
}

#[derive(Debug, Default, Clone, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Current {
    pub temperature: Option<f64>,
    pub feels_like: Option<f64>,
    pub humidity: Option<f64>,
    pub wind_speed: Option<f64>,
    pub wind_direction: Option<f64>,
    pub uv_index: Option<f64>,
    pub text: Option<String>,
    pub icon: Option<String>,
}

#[derive(Debug, Default, Clone, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Hour {
    pub hour: i64,
    pub temperature: f64,
    pub icon: String,
}

#[derive(Debug, Default, Clone, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Day {
    /// 0 is Sunday.
    pub weekday: i64,
    pub min: f64,
    pub max: f64,
    pub precipitation: Option<f64>,
    pub sunrise: Option<f64>,
    pub sunset: Option<f64>,
    pub icon: String,
}

/// What the button under a missing forecast does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fix {
    /// Set a place.
    Set,
    /// Change one Open-Meteo doesn't know.
    Change,
    /// Try again after a failure.
    Retry,
}

impl Fix {
    pub fn icon(self) -> &'static str {
        match self {
            Fix::Retry => "refresh",
            Fix::Set | Fix::Change => "edit",
        }
    }

    /// The command the button sends, with the same strings as the QML.
    pub fn send(self, cx: &gpui::App) {
        use mochi_ui_kit::DaemonExt as _;
        match self {
            Fix::Retry => cx.daemon().command::<&str>("weather", "refresh", []),
            Fix::Set | Fix::Change => {
                cx.daemon()
                    .command("settings", "open", ["config.module.weather.place"])
            }
        }
    }
}

/// JavaScript's `Math.round`: halves go up, toward positive infinity.
pub(crate) fn js_round(value: f64) -> f64 {
    (value + 0.5).floor()
}

/// A temperature as `18°`.
pub(crate) fn degrees(value: f64) -> String {
    format!("{}°", js_round(value))
}

/// The wall clock in seconds since the epoch.
pub(crate) fn now_seconds() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0., |since| since.as_secs_f64())
}

impl Weather {
    /// The temperature's unit, `°` when the state has none.
    pub fn unit(&self) -> &str {
        self.unit.temperature.as_deref().unwrap_or("°")
    }

    pub fn speed(&self) -> &str {
        self.unit.speed.as_deref().unwrap_or("")
    }

    /// The control center cards hide until a place is set, when `prompt`
    /// is off.
    pub fn hidden(&self) -> bool {
        !self.configured && !self.prompt.unwrap_or(true)
    }

    pub fn fix(&self) -> Option<Fix> {
        if !self.configured {
            return Some(Fix::Set);
        }
        if self.loading || self.error.is_none() {
            return None;
        }
        Some(if self.next.is_none() {
            Fix::Change
        } else {
            Fix::Retry
        })
    }

    /// Why there is no forecast; `unset` is what to say before a place is
    /// set, which differs between the looks.
    pub fn why(&self, unset: &str) -> String {
        if !self.configured {
            return unset.to_owned();
        }
        if self.loading {
            return "Fetching the weather…".to_owned();
        }
        self.error
            .clone()
            .unwrap_or_else(|| "No forecast yet.".to_owned())
    }

    /// The temperature now, as `18°C`.
    pub fn temperature(&self) -> String {
        let now = self.current.as_ref().and_then(|c| c.temperature);
        format!("{}{}", js_round(now.unwrap_or(0.)), self.unit())
    }

    pub fn icon(&self) -> String {
        self.current
            .as_ref()
            .and_then(|c| c.icon.clone())
            .unwrap_or_else(|| "cloud".to_owned())
    }

    pub fn sky(&self) -> String {
        self.current
            .as_ref()
            .and_then(|c| c.text.clone())
            .unwrap_or_default()
    }

    pub fn place_name(&self) -> Option<&str> {
        self.place
            .as_ref()
            .and_then(|p| p.name.as_deref())
            .filter(|name| !name.is_empty())
    }

    /// The sky in words with the place: `Partly cloudy · Lyon`.
    pub fn sky_and_place(&self) -> String {
        let sky = self.sky();
        [Some(sky.as_str()), self.place_name()]
            .into_iter()
            .flatten()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" · ")
    }

    pub fn today(&self) -> Option<&Day> {
        self.daily.first()
    }

    /// Seconds since the epoch as the time at the place, like 07:48.
    pub fn clock(&self, seconds: f64) -> String {
        let at = (seconds + self.utc_offset.unwrap_or(0.)).floor() as i64;
        let of_day = at.rem_euclid(86_400);
        format!("{:02}:{:02}", of_day / 3600, of_day % 3600 / 60)
    }

    pub fn failed(&self) -> bool {
        self.error.is_some()
    }

    /// Whether the forecast is stale at `now`: after the last fetch failed,
    /// or once it's older than `stale_after`.
    pub fn stale(&self, now: f64) -> bool {
        let updated = self.updated.unwrap_or(0.);
        updated > 0. && (self.failed() || now - updated >= self.stale_after.unwrap_or(3600.))
    }

    /// How old the forecast is, like "5 minutes ago".
    pub fn age(&self, now: f64) -> String {
        let minutes = ((now - self.updated.unwrap_or(0.)) / 60.).floor().max(0.) as i64;
        match minutes {
            0 => "just now".to_owned(),
            1 => "a minute ago".to_owned(),
            2..60 => format!("{minutes} minutes ago"),
            _ if minutes / 60 == 1 => "an hour ago".to_owned(),
            _ => format!("{} hours ago", minutes / 60),
        }
    }
}

/// Where the wind comes from, on eight points.
pub(crate) fn compass(direction: f64) -> &'static str {
    const POINTS: [&str; 8] = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
    let index = js_round(direction.rem_euclid(360.) / 45.) as usize % 8;
    POINTS[index]
}

/// The WHO's words for a UV index.
pub(crate) fn exposure(index: f64) -> &'static str {
    match index {
        _ if index < 3. => "Low",
        _ if index < 6. => "Moderate",
        _ if index < 8. => "High",
        _ if index < 11. => "Very high",
        _ => "Extreme",
    }
}

/// A day's short name, `Qt.locale().dayName(weekday, Locale.ShortFormat)` in
/// the C locale, or "Today" for the first.
pub(crate) fn day_name(day: &Day, index: usize) -> &'static str {
    const NAMES: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    if index == 0 {
        return "Today";
    }
    NAMES[day.weekday.rem_euclid(7) as usize]
}

#[cfg(test)]
pub(crate) mod tests {
    use mochi_ui_kit::payload;
    use serde_json::{Value, json};

    use super::*;

    /// The tour's made-up afternoon in Lyon, from `modules/weather/src/tour.rs`:
    /// the first hours and days, and every field of the rest.
    pub(crate) fn tour() -> Value {
        const OFFSET: i64 = 7200;
        const MIDNIGHT: i64 = 1_791_504_000 - OFFSET;
        let hours = [
            (18.0, "partly_cloudy_day"),
            (19.0, "partly_cloudy_day"),
            (19.0, "clear_day"),
            (17.0, "cloud"),
            (15.0, "rainy_light"),
            (14.0, "rainy"),
            (13.0, "cloud"),
            (13.0, "cloud"),
            (12.0, "partly_cloudy_night"),
            (12.0, "partly_cloudy_night"),
            (11.0, "clear_night"),
            (11.0, "clear_night"),
        ];
        let hourly: Vec<Value> = hours
            .iter()
            .enumerate()
            .map(|(index, (temperature, icon))| {
                json!({"code": 2, "text": "Partly cloudy", "icon": icon, "day": true,
                       "hour": (14 + index) % 24, "temperature": temperature})
            })
            .collect();
        let days = [
            (11.0, 19.0, "rainy_light", 60),
            (9.0, 18.0, "clear_day", 0),
            (10.0, 20.0, "partly_cloudy_day", 10),
            (12.0, 21.0, "cloud", 20),
            (13.0, 17.0, "rainy", 80),
            (10.0, 15.0, "rainy_light", 50),
            (8.0, 16.0, "partly_cloudy_day", 0),
        ];
        let daily: Vec<Value> = days
            .iter()
            .enumerate()
            .map(|(index, (min, max, icon, precipitation))| {
                let midnight = MIDNIGHT + index as i64 * 86_400;
                json!({"code": 61, "text": "Light rain", "icon": icon, "day": true,
                       "time": midnight, "weekday": (5 + index) % 7, "min": min, "max": max,
                       "precipitation": precipitation,
                       "sunrise": midnight + 7 * 3600 + 48 * 60,
                       "sunset": midnight + 19 * 3600 + 12 * 60})
            })
            .collect();
        json!({
            "configured": true,
            "loading": false,
            "error": null,
            "units": "metric",
            "unit": { "temperature": "°C", "speed": "km/h" },
            "place": { "name": "Lyon", "region": "", "country": "France" },
            "utc_offset": OFFSET,
            "current": {"code": 2, "text": "Partly cloudy", "icon": "partly_cloudy_day", "day": true,
                        "temperature": 18.4, "feels_like": 17.0, "humidity": 64,
                        "wind_speed": 14.0, "wind_direction": 320, "uv_index": 3.2},
            "hourly": hourly,
            "daily": daily,
        })
    }

    #[test]
    fn the_tour_payload_parses() {
        let weather: Weather = payload(&tour());
        assert!(weather.configured);
        assert_eq!(weather.unit(), "°C");
        assert_eq!(weather.speed(), "km/h");
        assert_eq!(weather.temperature(), "18°C");
        assert_eq!(weather.sky_and_place(), "Partly cloudy · Lyon");
        assert_eq!(weather.hourly.len(), 12);
        assert_eq!(weather.hourly[0].hour, 14);
        assert_eq!(weather.daily.len(), 7);
        assert_eq!(weather.daily[0].weekday, 5);
        assert_eq!(weather.current.as_ref().and_then(|c| c.humidity), Some(64.));
        assert_eq!(weather.fix(), None);
        assert!(!weather.hidden());
        // No `updated`: never stale.
        assert!(!weather.stale(now_seconds()));
    }

    #[test]
    fn sunrise_and_sunset_are_at_the_place() {
        let weather: Weather = payload(&tour());
        let today = weather.today().cloned().unwrap_or_default();
        assert_eq!(weather.clock(today.sunrise.unwrap_or(0.)), "07:48");
        assert_eq!(weather.clock(today.sunset.unwrap_or(0.)), "19:12");
    }

    #[test]
    fn an_unset_place_asks_for_one() {
        let weather: Weather = payload(&json!({"configured": false}));
        assert_eq!(weather.fix(), Some(Fix::Set));
        assert!(!weather.hidden());
        assert!(payload::<Weather>(&json!({"configured": false, "prompt": false})).hidden());
        assert_eq!(weather.why("unset"), "unset");
        assert!(weather.current.is_none());
    }

    #[test]
    fn a_failure_offers_a_retry_or_a_change() {
        let retry: Weather =
            payload(&json!({"configured": true, "error": "offline", "next": 1000}));
        assert_eq!(retry.fix(), Some(Fix::Retry));
        assert_eq!(retry.why(""), "offline");
        let change: Weather =
            payload(&json!({"configured": true, "error": "unknown place", "next": null}));
        assert_eq!(change.fix(), Some(Fix::Change));
        let loading: Weather =
            payload(&json!({"configured": true, "error": "x", "loading": true}));
        assert_eq!(loading.fix(), None);
        assert_eq!(loading.why(""), "Fetching the weather…");
        let waiting: Weather = payload(&json!({"configured": true}));
        assert_eq!(waiting.why(""), "No forecast yet.");
    }

    #[test]
    fn ages_read_like_the_qml() {
        let weather: Weather = payload(&json!({"updated": 10_000, "stale_after": 3600}));
        assert_eq!(weather.age(10_030.), "just now");
        assert_eq!(weather.age(10_060.), "a minute ago");
        assert_eq!(weather.age(10_000. + 59. * 60.), "59 minutes ago");
        assert_eq!(weather.age(10_000. + 61. * 60.), "an hour ago");
        assert_eq!(weather.age(10_000. + 150. * 60.), "2 hours ago");
        assert_eq!(weather.age(9_000.), "just now");
        assert!(!weather.stale(10_000. + 3599.));
        assert!(weather.stale(10_000. + 3600.));
        let failed: Weather = payload(&json!({"updated": 10_000, "error": "offline"}));
        assert!(failed.stale(10_001.));
        let never: Weather = payload(&json!({"updated": null, "error": "offline"}));
        assert!(!never.stale(10_001.));
    }

    #[test]
    fn words_match_the_qml() {
        assert_eq!(compass(320.), "NW");
        assert_eq!(compass(0.), "N");
        assert_eq!(compass(-45.), "NW");
        assert_eq!(compass(337.5), "N");
        assert_eq!(compass(22.4), "N");
        assert_eq!(exposure(3.2), "Moderate");
        assert_eq!(exposure(2.9), "Low");
        assert_eq!(exposure(7.), "High");
        assert_eq!(exposure(10.), "Very high");
        assert_eq!(exposure(11.), "Extreme");
        assert_eq!(degrees(18.4), "18°");
        assert_eq!(degrees(-2.5), "-2°");
        assert_eq!(degrees(2.5), "3°");
        let day = Day {
            weekday: 5,
            ..Day::default()
        };
        assert_eq!(day_name(&day, 0), "Today");
        assert_eq!(day_name(&day, 1), "Fri");
    }
}
