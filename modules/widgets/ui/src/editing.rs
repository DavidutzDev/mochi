//! `Editing.qml`: on the island while arranging widgets, on the desktop or
//! the lock screen. While the drawer of widgets is closed, it shows a
//! button for it. The desktop layer takes the click there and opens the
//! drawer (`Desktop.qml`'s hole over the island), so this view only shows.

use gpui::prelude::FluentBuilder as _;
use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{
    ActiveTheme as _, Daemon, DaemonExt as _, MochiView, Registry, Value, ViewInit,
};

use crate::MODULE;

// design: Editing.qml is 40 pixels high.
const HEIGHT: f32 = 40.;

pub(crate) struct Editing;

impl MochiView for Editing {
    fn new(_value: &Value, _init: ViewInit, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        Daemon::watch_state(MODULE, cx);
        Self
    }

    fn set_payload(&mut self, _value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
    }
}

/// What the notice says and whether the drawer is open, from the module's
/// state.
fn reading(state: Option<&Value>) -> (&'static str, bool) {
    let lock = state
        .and_then(|state| state.get("target"))
        .and_then(Value::as_str)
        == Some("lock");
    let open = state
        .and_then(|state| state.get("drawer"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let text = if lock {
        "Arranging the lock screen"
    } else {
        "Arranging widgets"
    };
    (text, open)
}

impl Render for Editing {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (text, open) = reading(cx.daemon().state(MODULE));
        let t = cx.theme();
        let button_height = f32::from(t.control_height - t.space_tiny);
        div()
            .flex_none()
            .h(px(HEIGHT))
            .px(t.padding)
            .flex()
            .items_center()
            .justify_center()
            .gap(t.space_small)
            .child(
                symbol("dashboard_customize")
                    .size(t.text_title.into())
                    .color(t.accent),
            )
            .child(t.text(text).font_weight(t.weight_title))
            .when(!open, |row| {
                row.child(
                    div()
                        .flex_none()
                        .h(px(button_height))
                        .px(t.space_medium)
                        .rounded(px(button_height / 2.))
                        .bg(t.accent)
                        .flex()
                        .items_center()
                        .gap(t.space_tiny)
                        .child(symbol("plus").size(t.text_body.into()).color(t.on_accent))
                        .child(
                            t.text("Add widgets")
                                .text_size(t.text_caption)
                                .text_color(t.on_accent)
                                .font_weight(t.weight_title),
                        ),
                )
            })
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Editing>(MODULE, "Editing");
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_the_target_and_the_drawer() {
        assert_eq!(reading(None), ("Arranging widgets", false));
        let state = json!({ "target": "lock", "drawer": true });
        assert_eq!(reading(Some(&state)), ("Arranging the lock screen", true));
        let state = json!({ "target": "desktop", "drawer": false });
        assert_eq!(reading(Some(&state)), ("Arranging widgets", false));
    }
}
