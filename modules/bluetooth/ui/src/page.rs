//! `Page.qml`: the control center's Bluetooth page. The power switch, the
//! paired devices to connect, disconnect or forget, and a scan for devices
//! in range to pair.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Context, IntoElement, ParentElement as _, Render, SharedString, Styled as _,
    Window, div, px,
};
use mochi_ui_kit::button::{Tone, button, icon_button};
use mochi_ui_kit::list_row::list_row;
use mochi_ui_kit::small::{panel_header, section_label};
use mochi_ui_kit::switch::switch;
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, Value, ViewInit, payload,
};
use serde::Deserialize;

use crate::MODULE;
use crate::device_icon::device_icon;

/// A paired device, or one in range.
#[derive(Debug, Default, Clone, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Device {
    pub name: String,
    pub address: String,
    pub icon: Option<String>,
    pub paired: bool,
    pub connected: bool,
    pub battery: Option<i64>,
}

/// The module's state, which the card and the page get.
#[derive(Debug, Default, Clone, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct State {
    pub available: bool,
    pub powered: bool,
    pub scanning: bool,
    pub paired: Vec<Device>,
    pub found: Vec<Device>,
    pub connected: Vec<String>,
}

// design: Page.qml's device rows are 52 pixels tall, with 22 pixel icons;
// it's 60 tall without an adapter; the scan row is 30 tall
const ROW_HEIGHT: f32 = 52.;
const ICON: f32 = 22.;
const DEVICE_ICON: f32 = 20.;
const EMPTY_HEIGHT: f32 = 60.;
const SCAN_ROW: f32 = 30.;
// design: Page.qml's "Paired devices" label sits 4 pixels lower
const LABEL_GAP: f32 = 4.;

/// "Connected · 72%".
fn status(device: &Device) -> String {
    let mut parts = vec![if device.connected {
        "Connected".to_owned()
    } else {
        "Not connected".to_owned()
    }];
    if let Some(battery) = device.battery {
        parts.push(format!("{battery}%"));
    }
    parts.join(" \u{b7} ")
}

fn connect_action(device: &Device) -> &'static str {
    if device.connected {
        "disconnect"
    } else {
        "connect"
    }
}

pub(crate) struct Page {
    state: State,
}

impl MochiView for Page {
    fn new(value: &Value, _init: ViewInit, _window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {
            state: payload(value),
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.state = payload(value);
        cx.notify();
    }
}

impl Page {
    fn paired_row(&self, index: usize, device: &Device, cx: &mut Context<Self>) -> AnyElement {
        let t = cx.theme();
        let address = device.address.clone();
        let action = connect_action(device);
        let click = {
            let address = address.clone();
            move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut gpui::App| {
                cx.stop_propagation();
                cx.daemon().command("bluetooth", action, [address.as_str()]);
            }
        };
        list_row(SharedString::from(format!("paired-{index}")))
            .w_full()
            .h(px(ROW_HEIGHT))
            .flex_none()
            .leading_size(ICON)
            .selected(device.connected)
            .marker(true)
            .title(device.name.clone())
            .subtitle(status(device))
            .leading(device_icon(
                device.icon.as_deref().unwrap_or_default(),
                DEVICE_ICON,
                t.foreground,
            ))
            .trailing(
                button(SharedString::from(format!("connect-{index}")))
                    .tone(Tone::Ghost)
                    .text(if device.connected {
                        "Disconnect"
                    } else {
                        "Connect"
                    })
                    .on_click(click.clone()),
            )
            .trailing(
                icon_button(SharedString::from(format!("forget-{index}")), "trash")
                    .size(14.)
                    .tone(Tone::Neutral)
                    .on_click({
                        let address = address.clone();
                        move |_, _, cx| {
                            cx.daemon()
                                .command("bluetooth", "forget", [address.as_str()]);
                        }
                    }),
            )
            .on_click(click)
            .into_any_element()
    }

    fn found_row(&self, index: usize, device: &Device, cx: &mut Context<Self>) -> AnyElement {
        let t = cx.theme();
        let pair = {
            let address = device.address.clone();
            move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut gpui::App| {
                cx.stop_propagation();
                cx.daemon().command("bluetooth", "pair", [address.as_str()]);
            }
        };
        list_row(SharedString::from(format!("found-{index}")))
            .w_full()
            .h(px(ROW_HEIGHT))
            .flex_none()
            .leading_size(ICON)
            .title(device.name.clone())
            .subtitle(device.address.clone())
            .leading(device_icon(
                device.icon.as_deref().unwrap_or_default(),
                DEVICE_ICON,
                t.foreground,
            ))
            .trailing(
                button(SharedString::from(format!("pair-{index}")))
                    .tone(Tone::Ghost)
                    .text("Pair")
                    .on_click(pair.clone()),
            )
            .on_click(pair)
            .into_any_element()
    }
}

impl Render for Page {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let state = &self.state;
        if !state.available {
            return div()
                .w_full()
                .h(px(EMPTY_HEIGHT))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    t.text("No Bluetooth adapter, or BlueZ isn't running")
                        .text_color(t.muted),
                );
        }
        let powered = state.powered;
        let scanning = state.scanning;
        let header = panel_header(
            "header",
            if powered {
                "Bluetooth is on"
            } else {
                "Bluetooth is off"
            },
        )
        .icon("bluetooth")
        .icon_color(if powered { t.accent } else { t.muted })
        .child(switch("power", powered).on_toggle(|_, _, cx| {
            cx.daemon().command("bluetooth", "power", ["toggle"]);
        }));
        let paired: Vec<AnyElement> = if powered {
            self.state
                .paired
                .clone()
                .iter()
                .enumerate()
                .map(|(index, device)| self.paired_row(index, device, cx))
                .collect()
        } else {
            Vec::new()
        };
        let found: Vec<AnyElement> = if powered {
            self.state
                .found
                .clone()
                .iter()
                .enumerate()
                .map(|(index, device)| self.found_row(index, device, cx))
                .collect()
        } else {
            Vec::new()
        };
        let state = &self.state;
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(t.space_small)
            .child(header)
            .when(powered, |d| {
                d.child(
                    div()
                        .pt(px(LABEL_GAP))
                        .child(section_label("Paired devices", cx)),
                )
            })
            .when(powered && state.paired.is_empty(), |d| {
                d.child(t.text("Nothing paired yet").text_color(t.muted))
            })
            .children(paired)
            .when(powered, |d| {
                d.child(
                    div()
                        .w_full()
                        .h(px(SCAN_ROW))
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(section_label("Devices in range", cx))
                        .child(
                            button("scan")
                                .tone(if scanning { Tone::Accent } else { Tone::Ghost })
                                .text(if scanning { "Scanning\u{2026}" } else { "Scan" })
                                .on_click(|_, _, cx| {
                                    cx.daemon().command("bluetooth", "scan", ["toggle"]);
                                }),
                        ),
                )
            })
            .when(powered && state.found.is_empty(), |d| {
                d.child(
                    t.text(if scanning {
                        "Looking for devices\u{2026}"
                    } else {
                        "Scan to find devices to pair"
                    })
                    .text_color(t.muted),
                )
            })
            .children(found)
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Page>(MODULE, "Page");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The tour step's payload in `modules/bluetooth/src/tour.rs`.
    #[test]
    fn the_tour_payload_parses() {
        let state: State = payload(&json!({
            "available": true,
            "powered": true,
            "scanning": false,
            "paired": [{
                "name": "WH-1000XM4", "address": "AA:BB:CC:DD:EE:FF",
                "icon": "audio-headphones", "paired": true, "connected": true, "battery": 72
            }],
            "found": [],
            "connected": ["WH-1000XM4"]
        }));
        assert!(state.available && state.powered);
        assert_eq!(state.paired[0].battery, Some(72));
        assert_eq!(status(&state.paired[0]), "Connected \u{b7} 72%");
        assert_eq!(connect_action(&state.paired[0]), "disconnect");
        assert_eq!(state.connected, ["WH-1000XM4"]);
    }

    /// Without an adapter the module sends only `available`; devices may
    /// have no icon or battery.
    #[test]
    fn missing_fields_parse() {
        let none: State = payload(&json!({"available": false}));
        assert!(!none.available);
        let state: State = payload(&json!({
            "available": true, "powered": true,
            "found": [{"name": "Mouse", "address": "11:22", "icon": null, "paired": false,
                       "connected": false, "battery": null}]
        }));
        assert_eq!(state.found[0].icon, None);
        assert_eq!(status(&state.found[0]), "Not connected");
    }
}
