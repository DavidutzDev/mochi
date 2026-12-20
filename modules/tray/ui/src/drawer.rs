//! `Drawer.qml`: the tray's bubble, which opens the drawer through the
//! bubble's own click. It breathes in the accent color while an app asks
//! for attention.

use gpui::{
    Context, IntoElement, ParentElement as _, Render, SharedString, Styled as _, Window, div, px,
};
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{
    ActiveTheme as _, Daemon, DaemonExt as _, MochiView, Registry, Ticker, Value, ViewInit,
    WindowInfo, payload,
};
use serde::Deserialize;

use crate::MODULE;
use crate::app_icon::breath;

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    count: u32,
    attention: bool,
}

/// What the pointer resting on it shows beside it (`tooltip` in QML).
fn tooltip(attention: bool) -> &'static str {
    if attention {
        "An app asks for attention"
    } else {
        "Tray"
    }
}

pub(crate) struct Drawer {
    payload: Payload,
    window: WindowInfo,
    ticker: Ticker,
}

impl MochiView for Drawer {
    fn new(value: &Value, init: ViewInit, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        Daemon::watch_session(cx);
        Self {
            payload: payload(value),
            window: init.window,
            ticker: Ticker::new(),
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.payload = payload(value);
        cx.notify();
    }

    fn tooltip(&self) -> Option<SharedString> {
        Some(tooltip(self.payload.attention).into())
    }
}

impl Render for Drawer {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let attention = self.payload.attention;
        let breathing = attention && cx.daemon().shows(&self.window);
        self.ticker.set_running(breathing, cx);
        let t = cx.theme();
        let opacity = if breathing {
            breath(self.ticker.now(cx), t.duration(900.), 0.4)
        } else {
            1.
        };
        // design: Drawer.qml is 26 pixels square with a 16 pixel symbol
        div()
            .size(px(26.))
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .opacity(opacity)
                    .child(symbol("tray").size(16.).color(if attention {
                        t.accent
                    } else {
                        t.foreground
                    })),
            )
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Drawer>(MODULE, "Drawer");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The tour step's payload in `modules/tray/src/tour.rs`.
    #[test]
    fn the_tour_payload_parses() {
        let parsed: Payload = payload(&json!({"area": "right", "count": 3, "attention": false}));
        assert_eq!(
            parsed,
            Payload {
                count: 3,
                attention: false
            }
        );
        assert_eq!(tooltip(parsed.attention), "Tray");
        assert_eq!(tooltip(true), "An app asks for attention");
    }
}
