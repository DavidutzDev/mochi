//! `Ring.qml`: the battery widget's ring look. The level as a ring with the
//! percent in the middle, and under it what the battery is doing (fully
//! charged, charging or on battery) and how long until full or empty. The
//! ring waves while it charges, unless the settings keep it flat, and lies
//! flat on battery; it turns red when the battery is low. Without a battery
//! it steps aside.

use gpui::{
    Context, IntoElement, ParentElement as _, Render, Styled as _, Window, container_query, div,
    prelude::FluentBuilder as _, px,
};
use mochi_ui_kit::rolling_text::rolling_text;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::theme::LINE_HEIGHT;
use mochi_ui_kit::wavy::wavy_ring;
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, Value, ViewInit, payload};
use serde::Deserialize;

use crate::MODULE;
use crate::gauge::percent;

#[derive(Debug, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    present: bool,
    level: f64,
    charging: bool,
    plugged: bool,
    low: bool,
    critical: bool,
    /// Until full while charging, or until empty, when UPower knows.
    time: Option<String>,
    /// Whether the ring may wave while charging, from the settings.
    wavy: bool,
}

impl Default for Payload {
    fn default() -> Self {
        Self {
            present: false,
            level: 0.,
            charging: false,
            plugged: false,
            low: false,
            critical: false,
            time: None,
            wavy: true,
        }
    }
}

impl Payload {
    /// What the battery is doing.
    fn doing(&self) -> &'static str {
        if self.charging {
            "Charging"
        } else if self.plugged {
            // Held at a charge limit, it's plugged in rather than full.
            if self.level >= 99. {
                "Fully charged"
            } else {
                "Plugged in"
            }
        } else {
            "On battery"
        }
    }

    /// How long until full or empty, when UPower knows.
    fn time(&self) -> String {
        match self.time.as_deref() {
            None | Some("") => String::new(),
            Some(time) if self.charging => format!("Full in {time}"),
            Some(time) => format!("{time} left"),
        }
    }
}

pub(crate) struct Ring {
    payload: Payload,
}

impl MochiView for Ring {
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
        !self.payload.present
    }
}

impl Render for Ring {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let p = &self.payload;
        if !p.present {
            return div().size_full().into_any_element();
        }
        let level = p.level;
        let charging = p.charging;
        let low = p.low || p.critical;
        let wavy = charging && p.wavy;
        let doing = p.doing();
        let time = p.time();
        // The two lines under the ring, as tall as QML's text.
        let lines_height = f32::from(t.text_body) * LINE_HEIGHT
            + if time.is_empty() {
                0.
            } else {
                f32::from(t.text_caption) * LINE_HEIGHT
            };
        container_query(move |area, _, _| {
            let (width, height) = (f32::from(area.width), f32::from(area.height));
            let size = width
                .min(height - lines_height - f32::from(t.space_small))
                .max(0.);
            let text = f32::from(t.text_body).max(f32::from(t.text_display).min(size * 0.22));
            let tone = if low { t.danger } else { t.foreground };
            let line = |content: String| {
                t.text(content)
                    .max_w(px(width))
                    .overflow_hidden()
                    .text_ellipsis()
            };
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(t.space_small)
                        .child(
                            wavy_ring("ring", (level / 100.) as f32)
                                .size(size)
                                .thickness((size * 0.07).max(4.))
                                .wavy(wavy)
                                .color(if low { t.danger } else { t.accent })
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        // design: Ring.qml's 2 pixels between the bolt and the percent
                                        .gap(px(2.))
                                        .when(charging, |el| {
                                            el.child(
                                                symbol("bolt").size(text * 0.8).color(t.foreground),
                                            )
                                        })
                                        .child(
                                            rolling_text("percent", percent(level))
                                                .color(tone)
                                                .size(text)
                                                .weight(t.weight_title),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .items_center()
                                .child(line(doing.to_owned()).font_weight(t.weight_label))
                                .when(!time.is_empty(), |el| {
                                    el.child(
                                        line(time).text_size(t.text_caption).text_color(t.muted),
                                    )
                                }),
                        ),
                )
        })
        .into_any_element()
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Ring>(MODULE, "Ring");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The module's state, as `model::payload` and `lib.rs`'s `state` make it.
    #[test]
    fn the_state_parses() {
        let parsed: Payload = payload(&json!({
            "present": true,
            "level": 64,
            "charging": true,
            "plugged": true,
            "low": false,
            "critical": false,
            "state": "Full in 1 h 5 min",
            "time": "1 h 5 min",
            "batteries": [],
            "devices": [],
            "wavy": false
        }));
        assert!(parsed.present && parsed.charging && !parsed.wavy);
        assert_eq!(parsed.level, 64.);
        assert_eq!(parsed.time(), "Full in 1 h 5 min");
        assert_eq!(parsed.doing(), "Charging");
        let absent: Payload = payload(&json!({"present": false, "batteries": [], "devices": []}));
        assert!(!absent.present && absent.wavy);
    }

    #[test]
    fn it_says_what_the_battery_does() {
        let at = |level: f64, plugged: bool, time: Option<&str>| Payload {
            present: true,
            level,
            plugged,
            time: time.map(str::to_owned),
            ..Payload::default()
        };
        assert_eq!(at(100., true, None).doing(), "Fully charged");
        assert_eq!(at(80., true, None).doing(), "Plugged in");
        assert_eq!(at(40., false, None).doing(), "On battery");
        assert_eq!(at(40., false, Some("2 h")).time(), "2 h left");
        assert_eq!(at(40., false, Some("")).time(), "");
    }
}
