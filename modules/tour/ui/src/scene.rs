//! `Scene.qml`: the island during the tour. It shows the step's view, a
//! module's real one with made-up data, or a card of the tour's own. Nothing
//! in it takes clicks or keys, because the dim layer has them. A view whose
//! module isn't running, so the shell doesn't have it, shows as a card.
//! `Stage.qml` and `StageAlt.qml` are two names for this view.

use gpui::{
    App, Context, InteractiveElement as _, IntoElement, ParentElement as _, Render, Styled as _,
    Window, div, px,
};
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{
    ActiveTheme as _, AnyMochiView, Daemon, DaemonExt as _, MochiView, Registry, Slot, Value,
    ViewInit, payload,
};
use serde::Deserialize;
use serde_json::Map;

use crate::MODULE;

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    step: Option<Step>,
}

/// A step as `modules/tour/src/steps.rs` sends it.
#[derive(Debug, Default, Clone, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Step {
    pub(crate) module: String,
    pub(crate) view: String,
    pub(crate) title: String,
    pub(crate) icon: String,
    pub(crate) caption: String,
    /// `island`, `bubble`, `card`, `widget`, `off` or `text`.
    pub(crate) place: Option<String>,
    pub(crate) payload: Value,
    /// A card's or a widget's size, `[width, height]`.
    pub(crate) size: Option<[f32; 2]>,
    /// More properties the view takes, like a widget's `settings`.
    pub(crate) properties: Value,
}

impl Step {
    fn place(&self) -> &str {
        self.place.as_deref().unwrap_or("text")
    }

    fn framed(&self) -> bool {
        matches!(self.place(), "card" | "widget")
    }

    /// Whether the step shows a module's view rather than the tour's card.
    fn hosted(&self, cx: &App) -> bool {
        !self.view.is_empty() && cx.daemon().has_module(&self.module) && self.place() != "bubble"
    }

    /// Where the view sits, for its `ViewInit`.
    fn slot(&self) -> Slot {
        match self.place() {
            "card" => Slot::Card,
            "widget" => Slot::Widget,
            _ => Slot::Step,
        }
    }
}

/// What the hosted view gets: the step's payload, with the step's
/// `properties` added beside its own fields. QML sets those as properties of
/// the view; a GPUI view has only its payload, so they go in there. The
/// payload's own fields win.
pub(crate) fn with_properties(payload: &Value, properties: &Value) -> Value {
    let Value::Object(extra) = properties else {
        return if payload.is_null() {
            Value::Object(Map::new())
        } else {
            payload.clone()
        };
    };
    let mut merged = match payload {
        Value::Object(fields) => fields.clone(),
        Value::Null => Map::new(),
        _ => return payload.clone(),
    };
    for (key, value) in extra {
        merged.entry(key.clone()).or_insert_with(|| value.clone());
    }
    Value::Object(merged)
}

/// Builds `(module, view)` through the shell's registry.
///
/// A view crate can't reach the registry `mochi-ui` keeps (its `Views`
/// global lives in `mochi-ui`, which depends on this crate), so until the kit
/// offers it (`docs/gpui-port/requests/U14.md`) an empty registry builds the
/// "not ported" placeholder. Every hosted view goes through here, so the
/// change is this one function.
pub(crate) fn host(
    module: &str,
    view: &str,
    payload: &Value,
    init: ViewInit,
    window: &mut Window,
    cx: &mut App,
) -> AnyMochiView {
    Registry::new().build(module, view, payload, init, window, cx)
}

pub(crate) struct Scene {
    payload: Payload,
    init: ViewInit,
    /// The step's view, built afresh for each step.
    view: Option<AnyMochiView>,
}

impl Scene {
    /// Builds the step's view when it shows one, or drops it.
    fn build(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.view = None;
        let Some(step) = &self.payload.step else {
            return;
        };
        if !step.hosted(cx) {
            return;
        }
        let init = ViewInit {
            module: step.module.clone().into(),
            view: step.view.clone().into(),
            slot: step.slot(),
            output: self.init.output.clone(),
            window: self.init.window.clone(),
        };
        let payload = with_properties(&step.payload, &step.properties);
        self.view = Some(host(&step.module, &step.view, &payload, init, window, cx));
    }

    /// A card of the tour's own: a welcome, a look, a module that's off.
    fn card(&self, cx: &App) -> impl IntoElement + use<> {
        let t = cx.theme();
        let step = self.payload.step.clone().unwrap_or_default();
        let off = step.place() == "off";
        let icon = if step.icon.is_empty() {
            "auto_awesome".to_owned()
        } else {
            step.icon.clone()
        };
        // design: Scene.qml's card is 360 to 520 pixels wide, its badge 44
        let badge = 44.;
        div()
            .flex_none()
            .min_w(px(360.))
            .max_w(px(520.))
            .p(t.padding)
            .flex()
            .items_center()
            .gap(t.padding)
            // The badge is centered on the texts and takes no height: the card is
            // as tall as its texts.
            .child(
                div()
                    .flex_none()
                    .w(px(badge))
                    .h(px(0.))
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .flex_none()
                            .size(px(badge))
                            .rounded(px(badge / 2.))
                            .bg(if off { t.raised } else { t.accent })
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(symbol(icon).size(f32::from(t.text_headline)).color(if off {
                                t.muted
                            } else {
                                t.on_accent
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    // design: Scene.qml's 2 pixels between the title and "Off"
                    .gap(px(2.))
                    .child(
                        t.text(step.title)
                            .text_size(t.text_headline)
                            .font_weight(t.weight_title),
                    )
                    .when(off, |texts| {
                        texts.child(
                            t.text("Off")
                                .text_size(t.text_caption)
                                .text_color(t.muted)
                                .font_weight(t.weight_label),
                        )
                    }),
            )
    }
}

impl MochiView for Scene {
    fn new(value: &Value, init: ViewInit, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Daemon::watch_session(cx);
        let mut scene = Self {
            payload: payload(value),
            init,
            view: None,
        };
        scene.build(window, cx);
        scene
    }

    fn set_payload(&mut self, value: &Value, window: &mut Window, cx: &mut Context<Self>) {
        let next: Payload = payload(value);
        if next != self.payload {
            let rebuild = next.step != self.payload.step;
            self.payload = next;
            if rebuild {
                self.build(window, cx);
            }
            cx.notify();
        }
    }
}

impl Render for Scene {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // A module that starts or stops changes what the step shows.
        let hosted = self
            .payload
            .step
            .as_ref()
            .is_some_and(|step| step.hosted(cx));
        if hosted != self.view.is_some() {
            self.build(window, cx);
        }
        let t = cx.theme();
        let Some((view, step)) = self.view.clone().zip(self.payload.step.as_ref()) else {
            return div().child(self.card(cx)).into_any_element();
        };
        // The view takes no clicks: a layer over it catches them.
        let blocked = |content: gpui::AnyElement| {
            div()
                .relative()
                .child(content)
                .child(div().id("blocked").absolute().inset_0().occlude())
        };
        if !step.framed() {
            return blocked(div().flex_none().child(view).into_any_element()).into_any_element();
        }
        // A card's or a widget's frame, as the control center and the
        // desktop draw them, as tall as the view needs when that's more.
        let [width, height] = step.size.unwrap_or([280., f32::from(t.tile_height)]);
        div()
            .p(t.padding)
            .child(blocked(
                div()
                    .flex_none()
                    .w(px(width))
                    .min_h(px(height))
                    .p(t.space_medium)
                    .flex()
                    .flex_col()
                    .rounded(t.radius_surface)
                    .bg(t.surface)
                    .child(div().flex_1().flex().flex_col().child(view))
                    .into_any_element(),
            ))
            .into_any_element()
    }
}

use gpui::prelude::FluentBuilder as _;

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Scene>(MODULE, "Scene");
}

/// `Stage.qml` and `StageAlt.qml`: steps take turns between the two names,
/// so the island moves between them as between any two views.
pub(crate) fn register_stage(reg: &mut Registry, name: &str) {
    reg.register::<Scene>(MODULE, name);
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// A run's payload, as `modules/tour/src/lib.rs` sends it for the
    /// control center's step in `modules/control-center/src/tour.rs`.
    #[test]
    fn a_step_parses() {
        let parsed: Payload = payload(&json!({
            "step": {
                "id": "control-center/home",
                "module": "control-center",
                "view": "ControlCenter",
                "title": "The control center",
                "icon": "space_dashboard",
                "caption": "The control center: a card for each thing worth a glance.",
                "chapter": "panels",
                "place": "island",
                "payload": {"page": "home", "width": 860, "height": 420},
                "size": null,
                "properties": null
            },
            "chapter": "Panels",
            "index": 3,
            "count": 40,
            "news": false,
            "confirming": false,
            "seconds": 6.0
        }));
        let step = parsed.step.expect("a step");
        assert_eq!(step.module, "control-center");
        assert_eq!(step.view, "ControlCenter");
        assert_eq!(step.place(), "island");
        assert!(!step.framed());
        assert_eq!(step.payload["width"], json!(860));
        assert_eq!(step.size, None);
    }

    /// The to-do widget's step in `modules/notes/src/tour.rs`.
    #[test]
    fn a_widget_step_parses_with_its_size_and_properties() {
        let parsed: Payload = payload(&json!({
            "step": {
                "module": "notes",
                "view": "Todo",
                "title": "To-do lists",
                "icon": "checklist",
                "place": "widget",
                "size": [256, 224],
                "payload": {"pages": {"tour": {"items": [{"text": "Take the tour", "done": true}]}}},
                "properties": {"settings": {"title": "To-do"}, "instance": "tour"}
            }
        }));
        let step = parsed.step.expect("a step");
        assert!(step.framed());
        assert_eq!(step.slot(), Slot::Widget);
        assert_eq!(step.size, Some([256., 224.]));
        let merged = with_properties(&step.payload, &step.properties);
        assert_eq!(merged["settings"]["title"], json!("To-do"));
        assert_eq!(merged["instance"], json!("tour"));
        assert!(merged["pages"]["tour"]["items"].is_array());
    }

    #[test]
    fn a_text_card_has_no_place() {
        let parsed: Payload = payload(&json!({"step": {"title": "Welcome", "view": ""}}));
        let step = parsed.step.expect("a step");
        assert_eq!(step.place(), "text");
        assert_eq!(step.slot(), Slot::Step);
    }

    #[test]
    fn properties_never_replace_the_payload() {
        let merged = with_properties(&json!({"a": 1}), &json!({"a": 2, "b": 3}));
        assert_eq!(merged, json!({"a": 1, "b": 3}));
        assert_eq!(with_properties(&Value::Null, &Value::Null), json!({}));
        assert_eq!(
            with_properties(&json!({"a": 1}), &Value::Null),
            json!({"a": 1})
        );
    }
}
