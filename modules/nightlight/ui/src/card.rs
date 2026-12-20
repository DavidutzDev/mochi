//! `Card.qml`: the control center's tile, night light on or off, and how warm
//! or what turns it on. A click turns it on or off until the schedule changes
//! next.

use gpui::{Context, IntoElement, Render, Styled as _, Window};
use mochi_ui_kit::tile::tile;
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, Value, ViewInit, payload,
};
use serde::Deserialize;

use crate::MODULE;

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    on: bool,
    current: Option<Value>,
    schedule: Option<String>,
    available: bool,
    problem: Option<Value>,
}

impl Payload {
    /// QML's `!!payload.problem`: a non-empty string, a true flag, and so on.
    fn problem(&self) -> bool {
        match &self.problem {
            None | Some(Value::Null) => false,
            Some(Value::Bool(b)) => *b,
            Some(Value::String(s)) => !s.is_empty(),
            Some(Value::Number(n)) => n.as_f64().is_some_and(|n| n != 0.),
            Some(_) => true,
        }
    }

    fn subtitle(&self) -> String {
        if self.problem() {
            return "Unavailable".into();
        }
        if self.on {
            let current = match &self.current {
                Some(Value::Number(n)) => n.to_string(),
                Some(Value::String(s)) => s.clone(),
                _ => "undefined".into(),
            };
            return format!("{current} K");
        }
        match self.schedule.as_deref().unwrap_or("manual") {
            "sun" => "At sunset",
            "times" => "On a schedule",
            _ => "Off",
        }
        .into()
    }
}

pub(crate) struct Card {
    payload: Payload,
}

impl MochiView for Card {
    fn new(value: &Value, _init: ViewInit, _window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {
            payload: payload(value),
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.payload = payload(value);
        cx.notify();
    }

    fn hidden(&self) -> bool {
        !self.payload.available
    }
}

impl Render for Card {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let height = f32::from(t.row_height);
        tile("nightlight", "nightlight", "Night light")
            .horizontal()
            .height(height)
            .subtitle(self.payload.subtitle())
            .checked(self.payload.on && !self.payload.problem())
            .w_full()
            .h(t.row_height)
            .on_click(|_, _, cx| cx.daemon().command(MODULE, "toggle", Vec::<String>::new()))
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Card>(MODULE, "Card");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The tour step's payload in `modules/nightlight/src/tour.rs`.
    #[test]
    fn the_tour_payload_parses() {
        let parsed: Payload = payload(&json!({
            "on": true,
            "temperature": 4000,
            "current": 4000,
            "schedule": "sun",
            "forced": false,
            "available": true,
            "problem": null
        }));
        assert!(parsed.on && parsed.available && !parsed.problem());
        assert_eq!(parsed.subtitle(), "4000 K");
    }

    #[test]
    fn the_subtitle_follows_the_state() {
        let off = |schedule: &str| {
            payload::<Payload>(&json!({"on": false, "schedule": schedule, "available": true}))
                .subtitle()
        };
        assert_eq!(off("sun"), "At sunset");
        assert_eq!(off("times"), "On a schedule");
        assert_eq!(off("manual"), "Off");
        let broken: Payload = payload(&json!({"on": true, "problem": "no gamma control"}));
        assert_eq!(broken.subtitle(), "Unavailable");
        assert!(payload::<Payload>(&json!({})).subtitle() == "Off");
    }
}
