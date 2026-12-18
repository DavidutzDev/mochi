//! `Card.qml`: the control center's home card, a slider for the laptop's
//! screen, one for each monitor that answers DDC/CI, and one for the
//! keyboard's backlight. Without any, it steps aside.

use gpui::prelude::FluentBuilder as _;
use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div};
use mochi_ui_kit::slider::slider_row;
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, Value, ViewInit, payload,
};
use serde::Deserialize;

use crate::MODULE;

#[derive(Debug, Default, Deserialize, PartialEq, Clone)]
#[serde(default)]
struct Display {
    id: String,
    name: String,
    icon: String,
    percent: f64,
    /// The keyboard's few levels, or none for a screen's many.
    levels: Option<u32>,
}

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    displays: Vec<Display>,
    keyboard: Option<Display>,
}

impl Payload {
    fn rows(&self) -> Vec<Display> {
        self.displays
            .iter()
            .chain(self.keyboard.as_ref())
            .cloned()
            .collect()
    }
}

/// JavaScript's `Math.round`: halves go up.
fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// The percentage to send for a slider moved to `value`, or `None` when a
/// keyboard stays at the level it has: it stops at its levels, and gets
/// each once.
fn moved_to(value: f32, levels: u32, current: f64) -> Option<i64> {
    let value = f64::from(value);
    if levels > 0 {
        let levels = f64::from(levels);
        let percent = js_round(js_round(value * levels) * 100. / levels);
        (percent != current).then_some(percent as i64)
    } else {
        Some(js_round(value * 100.) as i64)
    }
}

pub(crate) struct Card {
    payload: Payload,
}

impl MochiView for Card {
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
        self.payload.displays.is_empty() && self.payload.keyboard.is_none()
    }
}

impl Render for Card {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let rows = self.payload.rows();
        let several = rows.len() > 1;
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(t.space_small)
            .children(rows.into_iter().map(|row| {
                let levels = row.levels.unwrap_or(0);
                let current = row.percent;
                let id = row.id.clone();
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(t.space_small)
                    // Which display, once there are several.
                    .when(several, |entry| {
                        entry.child(
                            t.text(row.name.clone())
                                .text_size(t.text_caption)
                                .text_color(t.muted),
                        )
                    })
                    .child(
                        slider_row(
                            gpui::ElementId::Name(format!("display-{}", row.id).into()),
                            row.icon.clone(),
                            (row.percent / 100.) as f32,
                        )
                        .w_full()
                        .on_moved(move |value, _, cx| {
                            if let Some(percent) = moved_to(value, levels, current) {
                                cx.daemon().command(
                                    MODULE,
                                    "set",
                                    [percent.to_string(), id.clone()],
                                );
                            }
                        }),
                    )
            }))
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Card>(MODULE, "Card");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The module's state, as `modules/brightness/src/lib.rs` builds it.
    #[test]
    fn the_state_parses() {
        let parsed: Payload = payload(&json!({
            "displays": [
                {"id": "backlight", "name": "Built-in", "icon": "laptop", "percent": 60},
                {"id": "DP-1", "name": "DELL U2720Q", "icon": "desktop_windows", "percent": 35}
            ],
            "keyboard": {
                "id": "keyboard", "name": "Keyboard", "icon": "keyboard", "percent": 50, "levels": 2
            },
            "detecting": false,
            "step": 5
        }));
        let rows = parsed.rows();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[1].id, "DP-1");
        assert_eq!(rows[2].levels, Some(2));
        let none: Payload = payload(&json!({"displays": [], "keyboard": null}));
        assert!(none.rows().is_empty());
    }

    #[test]
    fn a_keyboard_stops_at_its_levels_once() {
        assert_eq!(moved_to(0.3, 2, 0.), Some(50));
        assert_eq!(moved_to(0.6, 2, 50.), None);
        assert_eq!(moved_to(0.9, 3, 67.), Some(100));
        assert_eq!(moved_to(0.4, 3, 0.), Some(33));
        assert_eq!(moved_to(0.425, 0, 0.), Some(43));
    }
}
