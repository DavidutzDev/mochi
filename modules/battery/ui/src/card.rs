//! `Card.qml`: the control center's home card and a desktop widget. The
//! battery's level, how long until empty or full, and the power module's
//! profiles at the end when it has some. Under it, a line for each battery
//! of a laptop with two, and for each mouse, keyboard, controller or other
//! device that reports its battery. Without any of them, it steps aside.

use gpui::{
    AnyElement, Context, IntoElement, ParentElement as _, Render, Styled as _, Window,
    container_query, div, prelude::FluentBuilder as _, px,
};
use mochi_ui_kit::rolling_text::rolling_text;
use mochi_ui_kit::segmented::{SegmentOption, segmented};
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{
    ActiveTheme as _, Daemon, DaemonExt as _, MochiView, Registry, Slot, Theme, Value, ViewInit,
    payload, payload::payload_or_default,
};
use serde::Deserialize;

use crate::MODULE;
use crate::gauge::{gauge, percent};

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    present: bool,
    level: f64,
    charging: bool,
    low: bool,
    critical: bool,
    /// What it's doing, like "2 h 10 min left".
    state: String,
    /// The laptop's batteries, each on its own.
    batteries: Vec<Battery>,
    /// Peripherals that report their battery.
    devices: Vec<Line>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Battery {
    name: String,
    level: f64,
    charging: bool,
}

/// One line under the level: a battery, a device, or how many more there
/// are.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Line {
    id: String,
    name: String,
    /// A device's symbol; empty for one of the laptop's batteries, which
    /// draws a gauge.
    icon: String,
    level: f64,
    charging: bool,
    low: bool,
    /// The "N more" line.
    more: bool,
}

/// What the card reads of the power module's state.
#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Power {
    profiles: Vec<String>,
    profile: Option<String>,
}

impl Payload {
    /// The laptop's batteries when there are two or more, then the devices.
    fn lines(&self) -> Vec<Line> {
        let batteries = if self.batteries.len() > 1 {
            self.batteries
                .iter()
                .map(|battery| Line {
                    id: battery.name.clone(),
                    name: battery.name.clone(),
                    icon: String::new(),
                    level: battery.level,
                    charging: battery.charging,
                    low: false,
                    more: false,
                })
                .collect()
        } else {
            Vec::new()
        };
        batteries
            .into_iter()
            .chain(self.devices.iter().cloned())
            .collect()
    }

    /// As many lines as there's room for. Without room for all, the devices
    /// go before the laptop's own batteries, which the level above sums up,
    /// and low ones first; the last line says how many more there are.
    fn shown(&self, room: usize) -> Vec<Line> {
        let lines = self.lines();
        if lines.len() <= room {
            return lines;
        }
        let devices = &self.devices;
        if devices.len() <= room {
            return devices.clone();
        }
        let ranked = devices
            .iter()
            .filter(|device| device.low)
            .chain(devices.iter().filter(|device| !device.low));
        let mut kept: Vec<Line> = ranked.take(room.saturating_sub(1)).cloned().collect();
        if room > 0 {
            kept.push(Line {
                id: "more".into(),
                name: format!("{} more", devices.len() - kept.len()),
                more: true,
                ..Line::default()
            });
        }
        kept
    }
}

/// A line's height: the body text and a little air.
fn line_height(t: &Theme) -> f32 {
    f32::from(t.text_body + t.space_small).floor()
}

/// How tall the card may get: a control center card's two rows at most,
/// less its padding and its heading, as the control center lays them out.
fn card_tallest(t: &Theme) -> f32 {
    f32::from(
        t.tile_height * 2. + t.space_medium
            - t.space_medium * 2.
            - (t.text_caption + t.space_small * 2.),
    )
}

/// How many lines fit in `tallest`, under the level when `present`.
fn room(tallest: f32, present: bool, line: f32, spacing: f32, row: f32) -> usize {
    let left = tallest - if present { row + spacing } else { 0. };
    ((left + spacing) / (line + spacing)).floor().max(0.) as usize
}

/// The power profiles' symbols.
fn profile_icon(name: &str) -> &'static str {
    match name {
        "power-saver" => "eco",
        "balanced" => "balance",
        "performance" => "speed",
        _ => "dot",
    }
}

pub(crate) struct Card {
    payload: Payload,
    /// On the desktop, sized by the widget, rather than in the control
    /// center.
    widget: bool,
}

impl MochiView for Card {
    fn new(value: &Value, init: ViewInit, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        Daemon::watch_state("power", cx);
        Self {
            payload: payload(value),
            widget: init.slot == Slot::Widget,
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.payload = payload(value);
        cx.notify();
    }

    /// A desktop without peripherals: nothing worth a card.
    fn hidden(&self) -> bool {
        !self.payload.present && self.payload.lines().is_empty()
    }
}

/// The level, what it's doing, and the profiles.
fn header(p: &Payload, power: &Power, t: &Theme) -> impl IntoElement + use<> {
    let tint = if p.critical {
        t.danger
    } else if p.low {
        t.accent
    } else {
        t.foreground
    };
    let profiles: Vec<SegmentOption> = power
        .profiles
        .iter()
        .map(|name| SegmentOption::new(name.clone(), "").icon(profile_icon(name)))
        .collect();
    let count = profiles.len();
    div()
        .flex_none()
        .w_full()
        .h(t.row_height)
        .flex()
        .items_center()
        // design: Card.qml's size 26 gauge
        .child(gauge(p.level, p.charging, tint, 26.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .ml(t.space_medium)
                .flex()
                .flex_col()
                .child(
                    rolling_text("level", percent(p.level))
                        .color(tint)
                        .size(f32::from(t.text_title))
                        .weight(t.weight_title),
                )
                .child(
                    t.text(p.state.clone())
                        .text_size(t.text_caption)
                        .text_color(t.muted)
                        .overflow_hidden()
                        .text_ellipsis(),
                ),
        )
        .when(count > 0, |el| {
            el.child(
                segmented(
                    "profiles",
                    profiles,
                    power.profile.clone().unwrap_or_default(),
                )
                .ml(t.space_small)
                .flex_none()
                .w(t.control_height * count as f32)
                .h(t.control_height)
                .bg(t.raised)
                .on_pick(|value, _, cx| cx.daemon().command("power", "profile", [value])),
            )
        })
}

/// A battery or a device: its symbol, its name, and its level, red when low.
fn line(line: &Line, height: f32, t: &Theme) -> AnyElement {
    let tint = if line.low { t.danger } else { t.muted };
    let body = f32::from(t.text_body);
    let mark = div()
        .flex_none()
        .w(px(body * 1.5))
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .when(!line.more && line.icon.is_empty(), |el| {
            el.child(gauge(line.level, line.charging, tint, body * 0.9))
        })
        .when(!line.icon.is_empty(), |el| {
            el.child(symbol(line.icon.clone()).size(body + 2.).color(tint))
        });
    div()
        .flex_none()
        .w_full()
        .h(px(height))
        .flex()
        .items_center()
        .child(mark)
        .child(
            t.text(line.name.clone())
                .flex_1()
                .min_w_0()
                .mx(t.space_small)
                .text_size(t.text_caption)
                .text_color(if line.more { t.muted } else { t.foreground })
                .overflow_hidden()
                .text_ellipsis(),
        )
        .when(!line.more, |el| {
            el.child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    // design: Card.qml's 2 pixels between the bolt and the level
                    .gap(px(2.))
                    .when(line.charging, |el| {
                        el.child(
                            symbol("bolt")
                                .size(f32::from(t.text_caption))
                                .color(t.accent),
                        )
                    })
                    .child(
                        t.text(percent(line.level))
                            .text_size(t.text_caption)
                            .font_weight(t.weight_label)
                            .text_color(if line.low { t.danger } else { t.muted }),
                    ),
            )
        })
        .into_any_element()
}

/// The card's column, with as many lines as fit in `tallest`.
fn column(p: &Payload, power: &Power, tallest: f32, t: &Theme) -> gpui::Div {
    let height = line_height(t);
    let spacing = f32::from(t.space_tiny);
    let room = room(tallest, p.present, height, spacing, f32::from(t.row_height));
    let shown = p.shown(room);
    div()
        .flex_none()
        .w_full()
        .flex()
        .flex_col()
        .gap(t.space_tiny)
        .when(p.present, |el| el.child(header(p, power, t)))
        .children(shown.iter().map(|shown| line(shown, height, t)))
}

impl Render for Card {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let power: Power = payload_or_default(cx.daemon().state("power"));
        let t = cx.theme().clone();
        if !self.widget {
            return column(&self.payload, &power, card_tallest(&t), &t)
                // design: Card.qml's implicitWidth, for a host that doesn't size it
                .min_w(px(240.))
                .into_any_element();
        }
        // A widget's own height decides how many lines fit, and the column
        // sits in its middle.
        let p = self.payload.clone();
        container_query(move |area, _, _| {
            div()
                .size_full()
                .flex()
                .flex_col()
                .justify_center()
                .child(column(&p, &power, f32::from(area.height), &t))
        })
        .into_any_element()
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Card>(MODULE, "Card");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn device(id: &str, low: bool) -> Value {
        json!({"id": id, "name": id, "kind": "Mouse", "icon": "mouse", "level": 40, "charging": false, "low": low})
    }

    /// The module's state, as `model::payload` makes it.
    #[test]
    fn the_state_parses() {
        let parsed: Payload = payload(&json!({
            "present": true,
            "level": 57,
            "charging": false,
            "plugged": false,
            "low": false,
            "critical": false,
            "state": "3 h 10 min left",
            "time": "3 h 10 min",
            "batteries": [
                {"name": "Battery 1", "model": "5B10W51867", "level": 60, "charging": false, "state": "x"},
                {"name": "Battery 2", "model": null, "level": 54, "charging": false, "state": "x"}
            ],
            "devices": [device("/mouse", true)],
            "wavy": true
        }));
        assert!(parsed.present);
        assert_eq!(parsed.state, "3 h 10 min left");
        assert_eq!(parsed.batteries.len(), 2);
        let lines = parsed.lines();
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].name, "Battery 1");
        assert!(lines[0].icon.is_empty());
        assert_eq!(lines[2].icon, "mouse");
        assert!(lines[2].low);
    }

    #[test]
    fn one_battery_needs_no_line() {
        let parsed: Payload = payload(&json!({
            "present": true,
            "batteries": [{"name": "Battery 1", "level": 60}],
            "devices": []
        }));
        assert!(parsed.lines().is_empty());
    }

    #[test]
    fn without_room_low_devices_go_first_and_the_rest_are_counted() {
        let parsed: Payload = payload(&json!({
            "present": true,
            "batteries": [{"name": "Battery 1"}, {"name": "Battery 2"}],
            "devices": [device("a", false), device("b", true), device("c", false), device("d", true)]
        }));
        // Everything fits.
        assert_eq!(parsed.shown(6).len(), 6);
        // The devices alone fit.
        let shown = parsed.shown(4);
        assert_eq!(
            shown.iter().map(|l| l.id.as_str()).collect::<Vec<_>>(),
            ["a", "b", "c", "d"]
        );
        // Low ones first, then how many more.
        let shown = parsed.shown(3);
        assert_eq!(
            shown.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(),
            ["b", "d", "2 more"]
        );
        assert!(shown[2].more);
        assert!(parsed.shown(0).is_empty());
    }

    #[test]
    fn room_counts_whole_lines() {
        let t = Theme::default();
        // The default theme's card: two tiles, less padding and heading.
        let tallest = card_tallest(&t);
        let line = line_height(&t);
        let spacing = f32::from(t.space_tiny);
        let row = f32::from(t.row_height);
        let expected = ((tallest - row - spacing + spacing) / (line + spacing)).floor() as usize;
        assert_eq!(room(tallest, true, line, spacing, row), expected);
        assert_eq!(room(10., true, line, spacing, row), 0);
        assert_eq!(room(line, false, line, spacing, row), 1);
    }

    #[test]
    fn profiles_have_symbols() {
        assert_eq!(profile_icon("power-saver"), "eco");
        assert_eq!(profile_icon("balanced"), "balance");
        assert_eq!(profile_icon("performance"), "speed");
        assert_eq!(profile_icon("turbo"), "dot");
    }

    /// The power module's state, as its `state` makes it.
    #[test]
    fn the_power_state_parses() {
        let power: Power =
            payload(&json!({"profiles": ["power-saver", "balanced"], "profile": "balanced"}));
        assert_eq!(power.profiles.len(), 2);
        assert_eq!(power.profile.as_deref(), Some("balanced"));
        let power: Power = payload(&json!({"profiles": [], "profile": null}));
        assert_eq!(power.profile, None);
    }
}
