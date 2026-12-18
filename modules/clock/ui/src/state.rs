//! The clock module's state, as the tabs read it, and the weather module's
//! for Today. Every field is optional in QML (`clock.hours === "12"`,
//! `clock.reminders ?? []`), so every field has a default here.

use jiff::Zoned;
use serde::Deserialize;
use serde_json::Value;

use crate::time;

/// The clock module's published state.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Clock {
    /// "12" or "24".
    pub hours: String,
    pub seconds: bool,
    /// "line", "ring" or "none"; `None` is "line".
    pub day_progress: Option<String>,
    /// An `ExpressiveShape` name or "none"; `None` is "cookie".
    pub shape: Option<String>,
    /// "tenths" or "hundredths".
    pub precision: String,
    pub reminders: Vec<Reminder>,
    pub stopwatch: Stopwatch,
    /// The World tab's zones.
    pub world: Vec<String>,
    /// Whether the World tab's zone picker is open.
    pub picking: bool,
    #[serde(rename = "zoneSearch")]
    pub zone_search: String,
}

impl Clock {
    pub fn twelve(&self) -> bool {
        self.hours == "12"
    }

    pub fn progress(&self) -> &str {
        self.day_progress.as_deref().unwrap_or("line")
    }

    pub fn shape(&self) -> &str {
        self.shape.as_deref().unwrap_or("cookie")
    }

    /// The first reminder not done, by when it's due: one that's due comes
    /// before the ones ahead.
    pub fn next(&self) -> Option<&Reminder> {
        self.reminders
            .iter()
            .filter(|reminder| !reminder.done)
            .min_by(|a, b| a.due().total_cmp(&b.due()))
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Reminder {
    /// A number from the module; any JSON value, written as QML's
    /// `${id}` writes it.
    pub id: Value,
    pub text: String,
    /// Epoch seconds.
    pub at: f64,
    /// Epoch seconds it's snoozed to.
    pub snoozed: Option<f64>,
    pub done: bool,
}

impl Reminder {
    /// When it comes up: the snooze, or its time.
    pub fn due(&self) -> f64 {
        self.snoozed.unwrap_or(self.at)
    }

    pub fn when(&self) -> Zoned {
        time::local(self.due())
    }

    pub fn at(&self) -> Zoned {
        time::local(self.at)
    }

    /// The id as the `done` and `snooze` actions take it.
    pub fn id_arg(&self) -> String {
        id_arg(&self.id)
    }
}

/// A JSON value as JavaScript's template string writes it: `1`, `abc`.
pub(crate) fn id_arg(id: &Value) -> String {
    match id {
        Value::String(text) => text.clone(),
        Value::Null => "undefined".into(),
        other => other.to_string(),
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Stopwatch {
    /// Epoch milliseconds it last started at, while it runs.
    pub since_ms: Option<f64>,
    /// Milliseconds counted before that.
    pub banked_ms: f64,
}

/// The weather module's state.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Weather {
    pub configured: bool,
    pub loading: bool,
    pub error: Option<String>,
    /// When it tries again after a failure; none for an unknown place.
    pub next: Option<Value>,
    pub unit: Option<Units>,
    pub place: Option<Place>,
    pub current: Option<Current>,
    pub hourly: Vec<Hour>,
    pub daily: Vec<Day>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Units {
    pub temperature: Option<String>,
    pub speed: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Place {
    pub name: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Current {
    pub temperature: f64,
    pub feels_like: f64,
    pub humidity: f64,
    pub wind_speed: f64,
    pub uv_index: Option<f64>,
    pub text: String,
    pub icon: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Hour {
    pub hour: i64,
    pub temperature: f64,
    pub icon: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Day {
    pub weekday: u32,
    pub min: f64,
    pub max: f64,
    pub icon: String,
}

#[cfg(test)]
pub(crate) mod tests {
    use mochi_ui_kit::payload;
    use serde_json::json;

    use super::*;

    /// The clock module's state as the tour's Panel step sends it
    /// (`modules/clock/src/tour.rs`).
    pub(crate) fn tour_state() -> Value {
        json!({
            "tab": "today",
            "hours": "24",
            "first_day": "monday",
            "world": ["Europe/London", "America/New_York", "Asia/Tokyo"],
            "zones": {},
            "unknownZones": [],
            "reminders": [
                { "id": 1, "at": 1_792_607_400, "text": "Ana's birthday dinner", "done": false }
            ],
            "stopwatch": { "since_ms": null, "banked_ms": 0, "laps": [] }
        })
    }

    /// The tour's made-up weather in Lyon (`weather()` in `tour.rs`).
    pub(crate) fn tour_weather() -> Value {
        json!({
            "configured": true,
            "loading": false,
            "error": null,
            "unit": { "temperature": "°C", "speed": "km/h" },
            "place": { "name": "Lyon" },
            "current": {
                "temperature": 18.4,
                "feels_like": 17.0,
                "humidity": 54,
                "wind_speed": 12.0,
                "uv_index": 3.2,
                "text": "Partly cloudy",
                "icon": "partly_cloudy_day",
            },
            "hourly": [{ "hour": 14, "temperature": 18.0, "icon": "partly_cloudy_day" }],
            "daily": [{ "weekday": 3, "min": 9.0, "max": 19.0, "icon": "partly_cloudy_day" }],
        })
    }

    #[test]
    fn the_tour_state_parses() {
        let clock: Clock = payload(&tour_state());
        assert!(!clock.twelve());
        assert_eq!(clock.world.len(), 3);
        assert_eq!(clock.progress(), "line");
        assert_eq!(clock.shape(), "cookie");
        let next = clock.next().expect("a reminder");
        assert_eq!(next.text, "Ana's birthday dinner");
        assert_eq!(next.id_arg(), "1");
        assert_eq!(clock.stopwatch.since_ms, None);
    }

    #[test]
    fn the_tour_weather_parses() {
        let weather: Weather = payload(&tour_weather());
        assert!(weather.configured);
        assert_eq!(
            weather.place.map(|place| place.name).as_deref(),
            Some("Lyon")
        );
        let current = weather.current.expect("the weather now");
        assert_eq!(current.uv_index, Some(3.2));
        assert_eq!(current.humidity, 54.);
        assert_eq!(weather.hourly[0].hour, 14);
        assert_eq!(weather.daily[0].weekday, 3);
    }

    #[test]
    fn the_next_reminder_is_the_first_due() {
        let clock: Clock = payload(&json!({
            "reminders": [
                { "id": 1, "at": 300, "text": "later", "done": false },
                { "id": 2, "at": 100, "text": "done", "done": true },
                { "id": 3, "at": 50, "snoozed": 400, "text": "snoozed", "done": false },
                { "id": "x", "at": 200, "text": "first", "done": false },
            ]
        }));
        let next = clock.next().expect("a reminder");
        assert_eq!(next.text, "first");
        assert_eq!(next.id_arg(), "x");
    }
}
