//! `Panel.qml`: the mixer on the island, opened by `mochi ipc audio toggle`.
//! Escape or a click outside closes it; the island sends the dismiss for
//! Escape, as `Keys.onEscapePressed: Daemon.event("dismiss")` did.

use gpui::{
    AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, Styled as _, Window,
    div, px,
};
use mochi_ui_kit::edge_light::edge_light;
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, Value, ViewInit};

use crate::MODULE;
use crate::mixer::Mixer;

// design: Panel.qml is 440 pixels wide and shows up to 4 apps
const WIDTH: f32 = 440.;
const APP_ROWS: usize = 4;

pub(crate) struct Panel {
    mixer: Entity<Mixer>,
}

impl MochiView for Panel {
    fn new(value: &Value, _init: ViewInit, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let value = value.clone();
        Self {
            mixer: cx.new(|cx| Mixer::new(&value, APP_ROWS, cx)),
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.mixer
            .update(cx, |mixer, cx| mixer.set_payload(value, cx));
    }
}

impl Render for Panel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        div()
            .relative()
            .w(px(WIDTH))
            .p(t.padding)
            .child(edge_light("edge").radius(f32::from(t.radius_surface)))
            .child(self.mixer.clone())
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Panel>(MODULE, "Panel");
}

#[cfg(test)]
mod tests {
    use mochi_ui_kit::payload;
    use serde_json::json;

    use crate::mixer::model;

    /// The "mixer" tour step shows this view with the mixer's payload.
    #[test]
    fn the_tour_payload_parses() {
        let parsed: model::Mixer = payload(&json!({
            "connected": true, "max_volume": 150,
            "output": {"name": "out", "description": "Arctis Nova 7", "volume": 62,
                       "muted": false, "icon": "headset", "default": true},
            "outputs": [], "inputs": [], "apps": []
        }));
        assert!(parsed.connected);
        assert_eq!(parsed.max_volume(), 150.);
    }
}
