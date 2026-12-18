//! `Bubble.qml`: a module's bubble, with made-up data, for a step of the
//! tour. The tour owns the bubble, the module's view draws it. It takes no
//! clicks.

use gpui::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _, Render, Styled as _,
    Window, div,
};
use mochi_ui_kit::{
    AnyMochiView, DaemonExt as _, MochiView, Registry, Slot, Value, ViewInit, payload,
};
use serde::Deserialize;

use crate::MODULE;
use crate::scene::host;

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    module: String,
    view: String,
    payload: Value,
}

pub(crate) struct Bubble {
    view: Option<AnyMochiView>,
}

impl MochiView for Bubble {
    fn new(value: &Value, init: ViewInit, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let parsed: Payload = payload(value);
        // Built once, as the QML loads it once: a module that isn't running
        // leaves the bubble empty.
        let view = cx.daemon().has_module(&parsed.module).then(|| {
            let inner = if parsed.payload.is_null() {
                Value::Object(Default::default())
            } else {
                parsed.payload.clone()
            };
            let init = ViewInit {
                module: parsed.module.clone().into(),
                view: parsed.view.clone().into(),
                slot: Slot::Bubble { wide: false },
                output: init.output.clone(),
                window: init.window.clone(),
            };
            host(&parsed.module, &parsed.view, &inner, init, window, cx)
        });
        Self { view }
    }

    fn set_payload(&mut self, _value: &Value, _window: &mut Window, _cx: &mut Context<Self>) {}
}

impl Render for Bubble {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().relative().children(self.view.clone().map(|view| {
            div()
                .flex_none()
                .child(view)
                .child(div().id("blocked").absolute().inset_0().occlude())
        }))
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Bubble>(MODULE, "Bubble");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// What `modules/tour/src/lib.rs` shows for a bubble step, like the
    /// tray's in `modules/tray/src/tour.rs`.
    #[test]
    fn the_payload_parses() {
        let parsed: Payload = payload(&json!({
            "module": "tray",
            "view": "Bubble",
            "payload": {"area": "center-right", "items": []}
        }));
        assert_eq!(parsed.module, "tray");
        assert_eq!(parsed.view, "Bubble");
        assert_eq!(parsed.payload["area"], json!("center-right"));
    }
}
