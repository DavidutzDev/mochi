//! `Card.qml`: the control center's home card. Wi-Fi (or Ethernet without
//! it), the VPN and airplane mode, as tiles as tall as the card, each
//! saying its state. Wi-Fi and airplane mode switch on a click; the others
//! open the Network page.

use gpui::{
    App, Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div,
    prelude::FluentBuilder as _,
};
use mochi_ui_kit::tile::tile;
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, Value, ViewInit, payload,
};

use crate::MODULE;
use crate::card::state::State;

pub(crate) struct Card {
    state: State,
}

/// Opens the control center's Network page.
pub(crate) fn open_page(cx: &App) {
    cx.daemon()
        .command("control-center", "open", ["network/page"]);
}

/// The Wi-Fi tile's (or the Ethernet tile's) icon, title, subtitle and
/// whether it's checked.
fn first_tile(state: &State) -> (String, &'static str, String, bool) {
    let wired = state.wired_connected();
    if !state.wifi.available {
        let subtitle =
            wired.map_or_else(|| "Unplugged".to_owned(), |wired| wired.name().to_owned());
        return ("ethernet".into(), "Ethernet", subtitle, wired.is_some());
    }
    if !state.wifi.enabled {
        return ("wifi-off".into(), "Wi-Fi", "Off".into(), false);
    }
    let icon = state
        .status
        .as_ref()
        .and_then(|status| status.icon.clone())
        .unwrap_or_else(|| "wifi".into());
    let subtitle = match state.networks.iter().find(|network| network.connected) {
        Some(network) => network.ssid.clone(),
        // Online through a cable instead.
        None => match wired {
            Some(wired) => format!("Ethernet \u{b7} {}", wired.name()),
            None => "Not connected".into(),
        },
    };
    (icon, "Wi-Fi", subtitle, true)
}

/// The VPN tile's subtitle.
fn vpn_subtitle(state: &State) -> String {
    match (state.active_vpn(), state.vpns.as_slice()) {
        (Some(vpn), _) => vpn.id.clone(),
        (None, [only]) => only.id.clone(),
        _ => "Off".into(),
    }
}

impl MochiView for Card {
    fn new(value: &Value, _init: ViewInit, _window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {
            state: payload(value),
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.state = payload(value);
        cx.notify();
    }

    fn hidden(&self) -> bool {
        !self.state.available
    }
}

impl Render for Card {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let state = &self.state;
        let height = f32::from(t.row_height);
        if !state.available {
            return div()
                .w_full()
                .h(t.row_height)
                .flex()
                .items_center()
                .justify_center()
                .child(t.text("NetworkManager isn't running").text_color(t.muted))
                .into_any_element();
        }
        let wifi = state.wifi.available;
        let (icon, title, subtitle, checked) = first_tile(state);
        let vpns = state.vpns.clone();
        div()
            // As tall as the card, a row at least.
            .size_full()
            .min_h(t.row_height)
            .flex()
            .gap(t.space_small)
            .child(
                tile("network", icon, title)
                    .horizontal()
                    .height(height)
                    .subtitle(subtitle)
                    .checked(checked)
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .on_click(move |_, _, cx| {
                        if wifi {
                            cx.daemon().command("network", "wifi", ["toggle"]);
                        } else {
                            open_page(cx);
                        }
                    }),
            )
            .when(!vpns.is_empty(), |el| {
                el.child(
                    tile("vpn", "lock", "VPN")
                        .horizontal()
                        .height(height)
                        .subtitle(vpn_subtitle(state))
                        .checked(state.active_vpn().is_some())
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .on_click(move |_, _, cx| match vpns.as_slice() {
                            [only] => {
                                cx.daemon()
                                    .command("network", "vpn", [only.id.as_str(), "toggle"]);
                            }
                            _ => open_page(cx),
                        }),
                )
            })
            .child(
                tile("airplane", "airplane", "Airplane")
                    .horizontal()
                    .height(height)
                    .subtitle(if state.airplane { "On" } else { "Off" })
                    .checked(state.airplane)
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .on_click(|_, _, cx| cx.daemon().command("network", "airplane", ["toggle"])),
            )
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
    use crate::card::state::tests::tour;

    #[test]
    fn the_tour_card_shows_the_network() {
        let state: State = payload(&tour());
        assert_eq!(
            first_tile(&state),
            ("wifi".into(), "Wi-Fi", "HomeNet".into(), true)
        );
        assert_eq!(vpn_subtitle(&state), "Off");
    }

    #[test]
    fn wifi_off_and_cables() {
        let mut state: State = payload(&tour());
        state.wifi.enabled = false;
        assert_eq!(
            first_tile(&state),
            ("wifi-off".into(), "Wi-Fi", "Off".into(), false)
        );
        let state: State = payload(&json!({
            "available": true,
            "wifi": {"available": true, "enabled": true},
            "networks": [],
            "wired": [{"interface": "enp3s0", "connected": true, "connection": null}]
        }));
        assert_eq!(first_tile(&state).2, "Ethernet \u{b7} enp3s0");
        let state: State =
            payload(&json!({"available": true, "wifi": {"available": false}, "wired": []}));
        assert_eq!(
            first_tile(&state),
            ("ethernet".into(), "Ethernet", "Unplugged".into(), false)
        );
    }

    #[test]
    fn the_vpn_tile_names_one() {
        let state: State = payload(&json!({"vpns": [{"id": "Work", "active": false}]}));
        assert_eq!(vpn_subtitle(&state), "Work");
        let state: State =
            payload(&json!({"vpns": [{"id": "Work"}, {"id": "Home", "active": true}]}));
        assert_eq!(vpn_subtitle(&state), "Home");
        let state: State = payload(&json!({"vpns": [{"id": "Work"}, {"id": "Home"}]}));
        assert_eq!(vpn_subtitle(&state), "Off");
    }
}

/// The module's state, which the Card and the Page share. It lives here
/// because the crate's `lib.rs` only lists the QML files.
pub(crate) mod state {
    // The network module's state, as `modules/network/src/model.rs` makes it,
    // shared by the Card and the Page.

    use serde::Deserialize;

    #[derive(Clone, Debug, Default, Deserialize, PartialEq)]
    #[serde(default)]
    pub(crate) struct State {
        /// Whether NetworkManager runs.
        pub available: bool,
        pub status: Option<Status>,
        pub wifi: Wifi,
        pub airplane: bool,
        pub networks: Vec<Network>,
        pub wired: Vec<Wired>,
        pub vpns: Vec<Vpn>,
    }

    #[derive(Clone, Debug, Default, Deserialize, PartialEq)]
    #[serde(default)]
    pub(crate) struct Status {
        pub icon: Option<String>,
        pub label: String,
        /// The VPN on: its name. The tour sends `false` for none.
        #[serde(deserialize_with = "name_or_nothing")]
        pub vpn: Option<String>,
    }

    #[derive(Clone, Debug, Default, Deserialize, PartialEq)]
    #[serde(default)]
    pub(crate) struct Wifi {
        /// Whether there's a Wi-Fi device.
        pub available: bool,
        pub enabled: bool,
    }

    #[derive(Clone, Debug, Default, Deserialize, PartialEq)]
    #[serde(default)]
    pub(crate) struct Network {
        pub ssid: String,
        pub icon: Option<String>,
        pub secure: bool,
        pub enterprise: bool,
        pub saved: bool,
        pub connected: bool,
    }

    #[derive(Clone, Debug, Default, Deserialize, PartialEq)]
    #[serde(default)]
    pub(crate) struct Wired {
        pub interface: String,
        pub connected: bool,
        /// The connection's name, while there is one.
        pub connection: Option<String>,
    }

    #[derive(Clone, Debug, Default, Deserialize, PartialEq)]
    #[serde(default)]
    pub(crate) struct Vpn {
        pub id: String,
        pub active: bool,
        pub connecting: bool,
    }

    /// A string, or nothing for `null`, `false` or anything else.
    fn name_or_nothing<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
        Ok(match serde_json::Value::deserialize(d)? {
            serde_json::Value::String(name) => Some(name),
            _ => None,
        })
    }

    impl State {
        /// The wired device that's connected, if any.
        pub fn wired_connected(&self) -> Option<&Wired> {
            self.wired.iter().find(|device| device.connected)
        }

        /// The VPN that's on, if any.
        pub fn active_vpn(&self) -> Option<&Vpn> {
            self.vpns.iter().find(|vpn| vpn.active)
        }
    }

    impl Wired {
        /// Its connection's name, or its interface's.
        pub fn name(&self) -> &str {
            self.connection.as_deref().unwrap_or(&self.interface)
        }
    }

    #[cfg(test)]
    pub(crate) mod tests {
        use mochi_ui_kit::payload;
        use serde_json::{Value, json};

        use super::*;

        /// The Card's payload in `modules/network/src/tour.rs`.
        pub(crate) fn tour() -> Value {
            json!({
                "available": true,
                "status": {"icon": "wifi", "label": "HomeNet", "vpn": false},
                "wifi": {"available": true, "enabled": true, "hardware": true},
                "airplane": false,
                "networks": [
                    {"ssid": "HomeNet", "strength": 82, "icon": "wifi", "secure": true, "enterprise": false, "saved": true, "connected": true},
                    {"ssid": "Café", "strength": 40, "icon": "wifi-2", "secure": false, "enterprise": false, "saved": false, "connected": false}
                ],
                "wired": [],
                "vpns": []
            })
        }

        #[test]
        fn the_tour_state_parses() {
            let state: State = payload(&tour());
            assert!(state.available && state.wifi.available && state.wifi.enabled);
            let status = state
                .status
                .as_ref()
                .map(|status| (status.label.as_str(), status.vpn.clone()));
            assert_eq!(status, Some(("HomeNet", None)));
            assert_eq!(state.networks.len(), 2);
            assert_eq!(state.networks[1].ssid, "Café");
            assert_eq!(state.networks[1].icon.as_deref(), Some("wifi-2"));
            assert!(state.networks[0].connected && state.networks[0].saved);
        }

        /// The module's state with a cable and a VPN, as `model::payload`
        /// makes it.
        #[test]
        fn wired_devices_and_vpns_parse() {
            let state: State = payload(&json!({
                "available": true,
                "status": {"icon": "ethernet", "label": "Wired", "vpn": "Work"},
                "wifi": {"available": false, "enabled": true, "hardware": true},
                "airplane": true,
                "networks": [],
                "wired": [
                    {"interface": "enp3s0", "connected": true, "connection": "Wired connection 1"},
                    {"interface": "enp4s0", "connected": false, "connection": null}
                ],
                "vpns": [{"id": "Work", "active": true, "connecting": false}, {"id": "Home", "active": false, "connecting": true}]
            }));
            assert!(state.airplane);
            assert_eq!(
                state.status.and_then(|status| status.vpn).as_deref(),
                Some("Work")
            );
            assert_eq!(state.wired[0].name(), "Wired connection 1");
            assert_eq!(state.wired[1].name(), "enp4s0");
            assert_eq!(state.vpns.len(), 2);
            assert!(state.vpns[1].connecting);
        }

        #[test]
        fn without_networkmanager_nothing_is_available() {
            let state: State = payload(&json!({"available": false}));
            assert!(!state.available);
            assert_eq!(state.status, None);
        }
    }
}
