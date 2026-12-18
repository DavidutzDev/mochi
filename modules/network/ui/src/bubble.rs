//! `Bubble.qml`: the connection at a glance. The Wi-Fi's strength,
//! Ethernet, or offline, with a lock while a VPN runs. A click opens the
//! control center's Network page, which the bubble host does.

use gpui::{
    Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div,
    prelude::FluentBuilder as _, px,
};
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, Value, ViewInit, payload};
use serde::Deserialize;

use crate::MODULE;

/// The connection's status, as the module's `status` makes it.
#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    icon: Option<String>,
    label: String,
    /// The VPN on, if any.
    vpn: Option<String>,
}

pub(crate) struct Bubble {
    payload: Payload,
}

/// What the pointer resting on it shows beside it. The kit has no view
/// tooltip yet (`requests/W0-E.md`, section 1), so only the tests call it
/// until then.
#[cfg_attr(not(test), allow(dead_code))]
fn tooltip(label: &str, vpn: Option<&str>) -> String {
    let vpn = vpn.map(|vpn| format!("VPN {vpn}"));
    [Some(label.to_owned()), vpn]
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" \u{b7} ")
}

impl MochiView for Bubble {
    fn new(value: &Value, _init: ViewInit, _window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {
            payload: payload(value),
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.payload = payload(value);
        cx.notify();
    }
}

impl Render for Bubble {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let icon = self
            .payload
            .icon
            .clone()
            .unwrap_or_else(|| "offline".into());
        let tone = if icon == "offline" {
            t.muted
        } else {
            t.foreground
        };
        // design: Bubble.qml is 26 pixels square, with a 16 pixel symbol
        // and a 10 pixel lock in the corner
        div()
            .relative()
            .size(px(26.))
            .flex()
            .items_center()
            .justify_center()
            .child(symbol(icon).size(16.).color(tone))
            .when(self.payload.vpn.is_some(), |el| {
                el.child(
                    div()
                        .absolute()
                        .right_0()
                        .bottom_0()
                        .child(symbol("lock").size(10.).color(t.accent)),
                )
            })
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Bubble>(MODULE, "Bubble");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The bubble's payload: the status, as `lib.rs` sends it.
    #[test]
    fn the_payload_parses() {
        let parsed: Payload =
            payload(&json!({"icon": "wifi-2", "label": "HomeNet", "vpn": "Work"}));
        assert_eq!(parsed.icon.as_deref(), Some("wifi-2"));
        assert_eq!(parsed.vpn.as_deref(), Some("Work"));
        let parsed: Payload = payload(&json!({"icon": "offline", "label": "Offline", "vpn": null}));
        assert_eq!(parsed.vpn, None);
    }

    #[test]
    fn the_tooltip_names_the_vpn() {
        assert_eq!(tooltip("HomeNet", Some("Work")), "HomeNet \u{b7} VPN Work");
        assert_eq!(tooltip("HomeNet", None), "HomeNet");
        assert_eq!(tooltip("", Some("Work")), "VPN Work");
    }
}
