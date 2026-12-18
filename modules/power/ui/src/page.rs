//! `Page.qml`: the control center page, one tile per power action, keep
//! awake, then the power profiles. Tiles that end the session ask first: the
//! first click turns "Shut down" into "Shut down?", a second click within a
//! few seconds acts. Acting closes the control center.

use std::time::Duration;

use gpui::prelude::FluentBuilder as _;
use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Task, Window, div, px};
use mochi_ui_kit::daemon::EventKind;
use mochi_ui_kit::list_row::list_row;
use mochi_ui_kit::segmented::{SegmentOption, segmented};
use mochi_ui_kit::small::section_label;
use mochi_ui_kit::switch::switch;
use mochi_ui_kit::tile::{TileTone, tile};
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, Value, ViewInit, payload,
};
use serde::Deserialize;

use crate::MODULE;

#[derive(Debug, Default, Deserialize, PartialEq, Clone)]
#[serde(default)]
struct PowerButton {
    action: String,
    label: String,
    icon: String,
    confirm: bool,
}

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    buttons: Vec<PowerButton>,
    profiles: Vec<String>,
    profile: Option<String>,
    awake: bool,
}

/// How long a tile that asks waits for its second click.
const DISARM: Duration = Duration::from_millis(3000);
// design: Page.qml's profile switcher is 52 pixels tall
const PROFILES_HEIGHT: f32 = 52.;

/// The switch row's toggle: keep awake on or off.
fn set_awake(checked: bool, _: &mut Window, cx: &mut gpui::App) {
    cx.daemon()
        .command(MODULE, "awake", [if checked { "on" } else { "off" }]);
}

/// `profileLooks`: a profile's label and icon, or its name and none.
fn profile_option(name: &str) -> SegmentOption {
    let (label, icon) = match name {
        "power-saver" => ("Power saver", "eco"),
        "balanced" => ("Balanced", "balance"),
        "performance" => ("Performance", "speed"),
        _ => (name, ""),
    };
    SegmentOption::new(name, label).icon(icon)
}

pub(crate) struct Page {
    payload: Payload,
    /// The action waiting for its second click, or "".
    armed: String,
    disarm: Option<Task<()>>,
}

impl Page {
    fn press(&mut self, button: &PowerButton, cx: &mut Context<Self>) {
        if button.confirm && self.armed != button.action {
            self.armed = button.action.clone();
            self.disarm = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(DISARM).await;
                this.update(cx, |page, cx| {
                    page.armed.clear();
                    cx.notify();
                })
                .ok();
            }));
            cx.notify();
            return;
        }
        self.armed.clear();
        self.disarm = None;
        cx.notify();
        let daemon = cx.daemon();
        daemon.command(MODULE, &button.action, Vec::<String>::new());
        daemon.event(EventKind::Dismiss);
    }
}

impl MochiView for Page {
    fn new(value: &Value, _init: ViewInit, _window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {
            payload: payload(value),
            armed: String::new(),
            disarm: None,
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.payload = payload(value);
        cx.notify();
    }
}

impl Render for Page {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let tiles = div().flex().w_full().gap(t.space_small).children(
            self.payload
                .buttons
                .iter()
                .enumerate()
                .map(|(index, button)| {
                    let asking = self.armed == button.action;
                    let title = if asking {
                        format!("{}?", button.label)
                    } else {
                        button.label.clone()
                    };
                    let pressed = button.clone();
                    tile(("power", index), button.icon.clone(), title)
                        .checked(asking)
                        .tone(TileTone::Danger)
                        .flex_1()
                        .min_w_0()
                        .on_click(cx.listener(move |page, _, _, cx| page.press(&pressed, cx)))
                }),
        );
        // The kit's `switch_row` with the page's width: it takes no style yet
        // (docs/gpui-port/requests/U1.md), so the same row is built here.
        let checked = self.payload.awake;
        let awake = list_row("awake")
            .icon("coffee")
            .title("Keep awake")
            .subtitle("No screen lock, screen off or sleep while it's on")
            .flat(true)
            .w_full()
            .trailing(switch("awake-switch", checked).on_toggle(set_awake))
            .on_click(move |_, window, cx| set_awake(!checked, window, cx));
        let profiles = &self.payload.profiles;
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(t.space_small)
            .child(section_label("Session", cx))
            .child(tiles)
            .child(div().h(t.space_small))
            .child(awake)
            .child(div().h(t.space_small))
            .when(!profiles.is_empty(), |page| {
                page.child(section_label("Power profile", cx)).child(
                    segmented(
                        "profile",
                        profiles.iter().map(|name| profile_option(name)).collect(),
                        self.payload.profile.clone().unwrap_or_default(),
                    )
                    .w_full()
                    .h(px(PROFILES_HEIGHT))
                    .on_pick(|value, _, cx| cx.daemon().command(MODULE, "profile", [value])),
                )
            })
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Page>(MODULE, "Page");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The tour step's payload in `modules/power/src/tour.rs`.
    #[test]
    fn the_tour_payload_parses() {
        let parsed: Payload = payload(&json!({
            "buttons": [
                {"action": "lock", "label": "Lock", "icon": "lock", "confirm": false},
                {"action": "logout", "label": "Log out", "icon": "logout", "confirm": true},
                {"action": "suspend", "label": "Suspend", "icon": "moon", "confirm": false},
                {"action": "reboot", "label": "Reboot", "icon": "reboot", "confirm": true},
                {"action": "poweroff", "label": "Shut down", "icon": "power", "confirm": true}
            ],
            "profiles": ["power-saver", "balanced", "performance"],
            "profile": "balanced"
        }));
        assert_eq!(parsed.buttons.len(), 5);
        assert_eq!(parsed.buttons[4].action, "poweroff");
        assert!(parsed.buttons[4].confirm);
        assert_eq!(parsed.profiles.len(), 3);
        assert_eq!(parsed.profile.as_deref(), Some("balanced"));
        assert!(!parsed.awake);
    }

    /// The module's state without profiles has `"profile": null`.
    #[test]
    fn no_profiles_parse() {
        let parsed: Payload =
            payload(&json!({"buttons": [], "profiles": [], "profile": null, "awake": true}));
        assert!(parsed.awake && parsed.profile.is_none());
    }

    #[test]
    fn profiles_look_like_qml() {
        assert_eq!(profile_option("balanced").label, "Balanced");
        assert_eq!(profile_option("power-saver").icon, "eco");
        let custom = profile_option("custom");
        assert_eq!(
            (custom.label.as_str(), custom.icon.as_str()),
            ("custom", "")
        );
    }
}
