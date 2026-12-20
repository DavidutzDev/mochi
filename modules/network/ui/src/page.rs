//! `Page.qml`: the control center's Network page. The connection, the
//! Wi-Fi and airplane switches, the Wi-Fi networks in range, the wired
//! devices and the VPNs. A click on a network joins it; a new secured one
//! asks for its password on the island.

use gpui::{
    AnyElement, Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div,
    prelude::FluentBuilder as _, px,
};
use mochi_ui_kit::button::{Tone, button, icon_button};
use mochi_ui_kit::list_row::list_row;
use mochi_ui_kit::scroll::scroll_area;
use mochi_ui_kit::small::{panel_header, section_label};
use mochi_ui_kit::switch::switch;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, Theme, Value, ViewInit, payload,
};

use crate::MODULE;
use crate::card::state::{Network, State, Vpn, Wired};

// design: Page.qml's rows are 52 pixels tall, with a 22 pixel symbol
const ROW: f32 = 52.;
const LEADING: f32 = 22.;
/// Up to six networks show; more scroll.
const ROWS: usize = 6;

pub(crate) struct Page {
    state: State,
}

/// The header's title: the connection, and the VPN on it.
fn title(state: &State) -> String {
    match &state.status {
        None => String::new(),
        Some(status) => match &status.vpn {
            Some(vpn) if !vpn.is_empty() => format!("{} \u{b7} {vpn}", status.label),
            _ => status.label.clone(),
        },
    }
}

/// A network's second line.
fn network_subtitle(network: &Network) -> String {
    if network.connected {
        return "Connected".into();
    }
    let mut parts = Vec::new();
    if network.saved {
        parts.push("Saved");
    }
    parts.push(if network.enterprise {
        "Enterprise"
    } else if network.secure {
        "Secured"
    } else {
        "Open"
    });
    parts.join(" \u{b7} ")
}

fn wired_subtitle(device: &Wired) -> String {
    let state = if device.connected {
        "Connected"
    } else {
        "Not connected"
    };
    format!("{state} \u{b7} {}", device.interface)
}

fn vpn_subtitle(vpn: &Vpn) -> &'static str {
    if vpn.active {
        "On"
    } else if vpn.connecting {
        "Connecting\u{2026}"
    } else {
        "Off"
    }
}

/// How tall the list of `count` networks is.
fn list_height(count: usize, spacing: f32) -> f32 {
    let rows = count.min(ROWS) as f32;
    rows * ROW + (rows - 1.).max(0.) * spacing
}

fn network_row(index: usize, network: &Network, t: &Theme) -> AnyElement {
    let ssid = network.ssid.clone();
    list_row(("network", index))
        .w_full()
        .h(px(ROW))
        .flex_none()
        .leading_size(LEADING)
        .icon(network.icon.clone().unwrap_or_else(|| "wifi".into()))
        .title(network.ssid.clone())
        .subtitle(network_subtitle(network))
        .selected(network.connected)
        .marker(true)
        .when(network.secure, |row| {
            // design: Page.qml's 12 pixel lock
            row.trailing(symbol("lock").size(12.).color(t.muted))
        })
        .when(network.connected, |row| {
            let ssid = ssid.clone();
            row.trailing(
                button(("disconnect", index))
                    .text("Disconnect")
                    .tone(Tone::Ghost)
                    .on_click(move |_, _, cx| {
                        cx.daemon()
                            .command("network", "disconnect", [ssid.as_str()]);
                    }),
            )
        })
        .when(network.saved && !network.connected, |row| {
            let ssid = ssid.clone();
            row.trailing(
                icon_button(("forget", index), "trash")
                    // design: Page.qml's 14 pixel trash button
                    .size(14.)
                    .tone(Tone::Neutral)
                    .on_click(move |_, _, cx| {
                        cx.daemon().command("network", "forget", [ssid.as_str()]);
                    }),
            )
        })
        .when(!network.connected, |row| {
            row.on_click(move |_, _, cx| {
                cx.daemon().command("network", "connect", [ssid.as_str()]);
            })
        })
        .into_any_element()
}

fn wired_row(index: usize, device: &Wired) -> AnyElement {
    let interface = device.interface.clone();
    list_row(("wired", index))
        .w_full()
        .h(px(ROW))
        .flex_none()
        .leading_size(LEADING)
        .icon("ethernet")
        .title(device.name().to_owned())
        .subtitle(wired_subtitle(device))
        .when(device.connected, |row| {
            row.trailing(
                button(("unplug", index))
                    .text("Disconnect")
                    .tone(Tone::Ghost)
                    .on_click(move |_, _, cx| {
                        cx.daemon()
                            .command("network", "disconnect", [interface.as_str()]);
                    }),
            )
        })
        .into_any_element()
}

/// A VPN as a switch row that isn't flat, like the other rows here.
fn vpn_row(index: usize, vpn: &Vpn) -> AnyElement {
    let toggle = {
        let id = vpn.id.clone();
        move |cx: &mut gpui::App| {
            cx.daemon()
                .command("network", "vpn", [id.as_str(), "toggle"])
        }
    };
    let on_switch = toggle.clone();
    list_row(("vpn", index))
        .w_full()
        .h(px(ROW))
        .flex_none()
        .leading_size(LEADING)
        .icon("vpn_lock")
        .title(vpn.id.clone())
        .subtitle(vpn_subtitle(vpn))
        .trailing(
            switch(("vpn-switch", index), vpn.active).on_toggle(move |_, _, cx| on_switch(cx)),
        )
        .on_click(move |_, _, cx| toggle(cx))
        .into_any_element()
}

impl MochiView for Page {
    fn new(value: &Value, _init: ViewInit, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        // A fresh list each time the page opens.
        cx.daemon().command("network", "scan", Vec::<String>::new());
        Self {
            state: payload(value),
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.state = payload(value);
        cx.notify();
    }
}

impl Render for Page {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let state = &self.state;
        if !state.available {
            return div()
                .w_full()
                // design: Page.qml is 60 pixels tall without NetworkManager
                .h(px(60.))
                .flex()
                .items_center()
                .justify_center()
                .child(t.text("NetworkManager isn't running").text_color(t.muted))
                .into_any_element();
        }
        let wifi = state.wifi.available;
        let wifi_on = state.wifi.enabled;
        let caption =
            |text: &'static str| t.text(text).text_size(t.text_caption).text_color(t.muted);

        let header = panel_header("header", title(state))
            .when(wifi, |header| {
                header
                    .child(caption("Wi-Fi"))
                    .child(switch("wifi", wifi_on).on_toggle(|_, _, cx| {
                        cx.daemon().command("network", "wifi", ["toggle"]);
                    }))
            })
            .child(div().w(t.space_small).h(px(1.)))
            .child(caption("Airplane"))
            .child(switch("airplane", state.airplane).on_toggle(|_, _, cx| {
                cx.daemon().command("network", "airplane", ["toggle"]);
            }));

        let wifi_label = div()
            .flex_none()
            .w_full()
            // design: Page.qml's Wi-Fi heading is 26 pixels tall
            .h(px(26.))
            .flex()
            .items_center()
            .justify_between()
            .child(section_label("Wi-Fi networks", cx))
            .when(wifi_on, |el| {
                el.child(
                    div()
                        .flex()
                        .child(
                            // A network that doesn't say its name, asked on the island.
                            button("hidden")
                                .text("Hidden\u{2026}")
                                .tone(Tone::Ghost)
                                .on_click(|_, _, cx| {
                                    cx.daemon()
                                        .command("network", "hidden", Vec::<String>::new());
                                }),
                        )
                        .child(button("scan").text("Scan").tone(Tone::Ghost).on_click(
                            |_, _, cx| {
                                cx.daemon().command("network", "scan", Vec::<String>::new());
                            },
                        )),
                )
            });

        let networks = &state.networks;
        let list = scroll_area("networks")
            .flex_none()
            .w_full()
            .h(px(list_height(networks.len(), f32::from(t.space_small))))
            .content({
                let gap = t.space_small;
                move |content| content.flex().flex_col().gap(gap)
            })
            .children(
                networks
                    .iter()
                    .enumerate()
                    .map(|(index, network)| network_row(index, network, t)),
            );

        let label = |text: &'static str| {
            // design: Page.qml's section labels have 4 pixels above them
            div().flex_none().pt(px(4.)).child(section_label(text, cx))
        };

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(t.space_small)
            .child(header)
            .when(wifi, |el| el.child(wifi_label))
            .when(wifi && (!wifi_on || networks.is_empty()), |el| {
                el.child(
                    t.text(if wifi_on {
                        "Looking for networks\u{2026}"
                    } else {
                        "Wi-Fi is off"
                    })
                    .text_color(t.muted),
                )
            })
            .when(wifi && wifi_on && !networks.is_empty(), |el| el.child(list))
            .when(!state.wired.is_empty(), |el| {
                el.child(label("Wired")).children(
                    state
                        .wired
                        .iter()
                        .enumerate()
                        .map(|(index, device)| wired_row(index, device)),
                )
            })
            .when(!state.vpns.is_empty(), |el| {
                el.child(label("VPN")).children(
                    state
                        .vpns
                        .iter()
                        .enumerate()
                        .map(|(index, vpn)| vpn_row(index, vpn)),
                )
            })
            .into_any_element()
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Page>(MODULE, "Page");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::card::state::tests::tour;

    #[test]
    fn the_title_names_the_vpn() {
        let state: State = payload(&tour());
        assert_eq!(title(&state), "HomeNet");
        let state: State = payload(&json!({"status": {"label": "HomeNet", "vpn": "Work"}}));
        assert_eq!(title(&state), "HomeNet \u{b7} Work");
        assert_eq!(title(&State::default()), "");
    }

    #[test]
    fn rows_say_what_each_network_is() {
        let state: State = payload(&tour());
        assert_eq!(network_subtitle(&state.networks[0]), "Connected");
        assert_eq!(network_subtitle(&state.networks[1]), "Open");
        let saved: Network =
            payload(&json!({"ssid": "Lab", "secure": true, "enterprise": true, "saved": true}));
        assert_eq!(network_subtitle(&saved), "Saved \u{b7} Enterprise");
        let secured: Network = payload(&json!({"ssid": "Lab", "secure": true}));
        assert_eq!(network_subtitle(&secured), "Secured");
    }

    #[test]
    fn wired_and_vpn_rows() {
        let device: Wired =
            payload(&json!({"interface": "enp3s0", "connected": false, "connection": null}));
        assert_eq!(wired_subtitle(&device), "Not connected \u{b7} enp3s0");
        let vpn: Vpn = payload(&json!({"id": "Work", "connecting": true}));
        assert_eq!(vpn_subtitle(&vpn), "Connecting\u{2026}");
    }

    #[test]
    fn six_networks_show_and_more_scroll() {
        assert_eq!(list_height(0, 8.), 0.);
        assert_eq!(list_height(1, 8.), 52.);
        assert_eq!(list_height(2, 8.), 112.);
        assert_eq!(list_height(9, 8.), 6. * 52. + 5. * 8.);
    }
}
