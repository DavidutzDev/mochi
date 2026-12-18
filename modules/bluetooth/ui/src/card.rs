//! `Card.qml`: the control center's home tile. Bluetooth on or off, with
//! what's connected. A click switches it. No adapter: nothing worth a card.

use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div};
use mochi_ui_kit::tile::tile;
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, Value, ViewInit, payload,
};

use crate::MODULE;
use crate::page::State;

pub(crate) struct Card {
    state: State,
}

/// The tile's second line.
fn subtitle(state: &State) -> String {
    if !state.available {
        return "No adapter".into();
    }
    if !state.powered {
        return "Off".into();
    }
    match state.connected.as_slice() {
        [] => "On".into(),
        [one] => one.clone(),
        many => format!("{} devices", many.len()),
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
        let available = self.state.available;
        let mut tile = tile("bluetooth", "bluetooth", "Bluetooth")
            .horizontal()
            .height(f32::from(t.row_height))
            .w_full()
            .subtitle(subtitle(&self.state))
            .checked(self.state.powered);
        if available {
            tile = tile.on_click(|_, _, cx| {
                cx.daemon().command("bluetooth", "power", ["toggle"]);
            });
        }
        div()
            .w_full()
            .h(t.row_height)
            .opacity(if available { 1. } else { 0.5 })
            .child(tile)
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Card>(MODULE, "Card");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The tour step's payload in `modules/bluetooth/src/tour.rs`.
    #[test]
    fn the_tour_payload_parses() {
        let state: State = payload(&json!({
            "available": true, "powered": true, "scanning": false,
            "paired": [{"name": "WH-1000XM4", "address": "AA:BB:CC:DD:EE:FF",
                        "icon": "audio-headphones", "paired": true, "connected": true,
                        "battery": 72}],
            "found": [], "connected": ["WH-1000XM4"]
        }));
        assert_eq!(subtitle(&state), "WH-1000XM4");
    }

    #[test]
    fn subtitles_follow_qml() {
        let at = |value| subtitle(&payload(&value));
        assert_eq!(at(json!({"available": false})), "No adapter");
        assert_eq!(at(json!({"available": true, "powered": false})), "Off");
        assert_eq!(at(json!({"available": true, "powered": true})), "On");
        assert_eq!(
            at(json!({"available": true, "powered": true, "connected": ["a", "b"]})),
            "2 devices"
        );
    }
}
