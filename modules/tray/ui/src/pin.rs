//! `Pin.qml`: a pinned app's own bubble, its icon. A click activates the
//! app, a right click opens its menu, a middle click does its second
//! action, and the wheel scrolls on it. It breathes while the app asks for
//! attention.

use gpui::{
    App, Context, InteractiveElement as _, IntoElement, MouseButton, MouseUpEvent,
    ParentElement as _, Render, ScrollEvent, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, div, px,
};
use mochi_ui_kit::scroll::wheel_angle;
use mochi_ui_kit::{
    ActiveTheme as _, Daemon, DaemonExt as _, MochiView, Registry, Ticker, Value, ViewInit,
    WindowInfo, payload,
};
use serde::Deserialize;

use crate::MODULE;
use crate::app_icon::{app_icon, breath};

/// An app as the module sends it, for a pin and for the drawer's tiles.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Item {
    pub key: String,
    pub id: String,
    pub title: String,
    pub icon: String,
    pub tooltip: String,
    pub attention: bool,
    pub passive: bool,
    pub menu: bool,
}

/// What the pointer resting on it shows beside it (`tooltip` in QML): the
/// app's own tooltip, under its name.
fn tooltip(item: &Item) -> String {
    [item.title.as_str(), item.tooltip.as_str()]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// The `scroll` action's arguments for a wheel turned by `(x, y)` in
/// QML's angle units: the bigger direction wins; nothing for no turn.
fn scroll_args(key: &str, x: f32, y: f32) -> Option<[String; 3]> {
    let vertical = y.abs() >= x.abs();
    let delta = (if vertical { y } else { x }).round() as i64;
    (delta != 0).then(|| {
        [
            key.to_owned(),
            delta.to_string(),
            if vertical { "vertical" } else { "horizontal" }.to_owned(),
        ]
    })
}

pub(crate) struct Pin {
    item: Item,
    window: WindowInfo,
    ticker: Ticker,
}

impl Pin {
    fn send(&self, action: &str, cx: &App) {
        cx.daemon().command(MODULE, action, [self.item.key.clone()]);
    }
}

impl MochiView for Pin {
    fn new(value: &Value, init: ViewInit, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        Daemon::watch_session(cx);
        Self {
            item: payload(value),
            window: init.window,
            ticker: Ticker::new(),
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.item = payload(value);
        cx.notify();
    }

    fn tooltip(&self) -> Option<SharedString> {
        Some(tooltip(&self.item).into())
    }
}

impl Render for Pin {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let breathing = self.item.attention && cx.daemon().shows(&self.window);
        self.ticker.set_running(breathing, cx);
        let t = cx.theme();
        let opacity = if breathing {
            breath(self.ticker.now(cx), t.duration(900.), 0.35)
        } else {
            1.
        };
        // Over the pill's own area, so every button lands here and not on
        // the bubble's click.
        let up = |action: &'static str| {
            cx.listener(move |this: &mut Self, _: &MouseUpEvent, _, cx| {
                cx.stop_propagation();
                this.send(action, cx);
            })
        };
        // design: Pin.qml is 26 pixels square with an 18 pixel icon
        div()
            .id("pin")
            .size(px(26.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.send("activate", cx);
            }))
            .on_mouse_up(MouseButton::Right, up("menu"))
            .on_mouse_up(MouseButton::Middle, up("secondary"))
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                cx.stop_propagation();
                let angle = wheel_angle(&event.delta);
                if let Some(args) = scroll_args(&this.item.key, angle.x, angle.y) {
                    cx.daemon().command(MODULE, "scroll", args);
                }
            }))
            .child(
                div()
                    .opacity(opacity)
                    .child(app_icon(&self.item.icon, 18., cx)),
            )
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Pin>(MODULE, "Pin");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// What `Item::to_json` in `modules/tray/src/item.rs` sends.
    #[test]
    fn the_item_parses() {
        let item: Item = payload(&json!({
            "key": ":1.42/StatusNotifierItem",
            "id": "discord",
            "title": "Discord",
            "icon": "discord-tray",
            "tooltip": "3 unread",
            "attention": true,
            "passive": false,
            "menu": true
        }));
        assert_eq!(item.key, ":1.42/StatusNotifierItem");
        assert!(item.attention);
        assert_eq!(tooltip(&item), "Discord\n3 unread");
        let plain = Item {
            title: "Steam".into(),
            ..Item::default()
        };
        assert_eq!(tooltip(&plain), "Steam");
    }

    #[test]
    fn the_wheel_sends_the_bigger_direction() {
        let args = scroll_args("k", 0., -120.).map(|args| args.to_vec());
        assert_eq!(
            args,
            Some(vec!["k".into(), "-120".into(), "vertical".into()])
        );
        let args = scroll_args("k", 60., 10.).map(|args| args.to_vec());
        assert_eq!(
            args,
            Some(vec!["k".into(), "60".into(), "horizontal".into()])
        );
        assert_eq!(scroll_args("k", 0., 0.), None);
    }
}
