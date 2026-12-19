//! `Preview.qml`: a widget as it looks on the desktop, for the drawer. Its
//! module's real view with the module's real state and the default
//! settings, at the size it's added at, fitted into the box, and taking no
//! clicks. `entry` is a widget of the catalog and `variant` one of its
//! looks, or none.
//!
//! The drawer (U19) makes one with `cx.new(|cx| Preview::new(..))` and puts
//! the entity where it wants it; it fills that box.
//!
//! QML scaled the widget down as a picture (`scale`). gpui has no transform
//! on elements, so the view is laid out at the smaller size instead: the
//! looks grow with their box, so most read the same, a little crisper.

#![allow(dead_code)] // The drawer (U19) builds these.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Context, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    Styled as _, Window, container_query, div, px,
};
use mochi_ui_kit::registry::build_view;
use mochi_ui_kit::{
    ActiveTheme as _, AnyMochiView, Daemon, DaemonExt as _, Slot, Value, ViewInit, WindowInfo,
};
use serde_json::{Map, json};

/// What a preview shows: a catalog entry's look, worked out from the
/// entry and the variant.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Shown {
    pub module: String,
    pub view: String,
    /// In cells.
    pub size: [f32; 2],
    /// Whether it has a card: its look's, which can go without.
    pub framed: bool,
    /// The look's own defaults first, then the widget's.
    pub defaults: Map<String, Value>,
    pub variant: String,
}

fn cells(value: Option<&Value>) -> Option<[f32; 2]> {
    let pair = value?.as_array()?;
    Some([
        pair.first()?.as_f64()? as f32,
        pair.get(1)?.as_f64()? as f32,
    ])
}

impl Shown {
    pub(crate) fn new(entry: &Value, variant: Option<&Value>) -> Self {
        let text = |value: Option<&Value>, key: &str| {
            value
                .and_then(|value| value.get(key))
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
                .map(str::to_owned)
        };
        let mut defaults = Map::new();
        for setting in entry
            .get("settings")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(name) = setting.get("name").and_then(Value::as_str) else {
                continue;
            };
            let value = variant
                .and_then(|variant| variant.get("defaults"))
                .and_then(|defaults| defaults.get(name))
                .or_else(|| setting.get("default"))
                .cloned()
                .unwrap_or(Value::Null);
            defaults.insert(name.to_owned(), value);
        }
        Self {
            module: text(Some(entry), "module").unwrap_or_default(),
            view: text(variant, "view")
                .or_else(|| text(Some(entry), "view"))
                .unwrap_or_default(),
            size: cells(variant.and_then(|variant| variant.get("size")))
                .or_else(|| cells(entry.get("size")))
                .unwrap_or([2., 2.]),
            framed: variant
                .and_then(|variant| variant.get("frame"))
                .or_else(|| entry.get("frame"))
                .and_then(Value::as_bool)
                .unwrap_or(true),
            defaults,
            variant: text(variant, "id").unwrap_or_default(),
        }
    }

    /// The view's payload: the module's state with the defaults, the
    /// "preview" id and the look.
    pub(crate) fn payload(&self, state: Option<&Value>) -> Value {
        let mut object = state
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        object.insert("settings".into(), Value::Object(self.defaults.clone()));
        object.insert("instance".into(), json!("preview"));
        object.insert("variant".into(), json!(self.variant));
        Value::Object(object)
    }
}

/// How much smaller than its full size it is drawn: at most full size.
pub(crate) fn ratio(width: f32, height: f32, full: [f32; 2]) -> f32 {
    if full[0] <= 0. || full[1] <= 0. {
        return 1.;
    }
    1f32.min(width / full[0]).min(height / full[1]).max(0.)
}

pub(crate) struct Preview {
    shown: Shown,
    cell: f32,
    content: AnyMochiView,
    sent: Value,
}

impl Preview {
    pub(crate) fn new(
        entry: &Value,
        variant: Option<&Value>,
        cell: f32,
        output: &str,
        info: WindowInfo,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let shown = Shown::new(entry, variant);
        Daemon::watch_state(&shown.module, cx);
        let sent = shown.payload(cx.daemon().state(&shown.module));
        let init = ViewInit {
            module: shown.module.clone().into(),
            view: shown.view.clone().into(),
            slot: Slot::Embedded,
            output: Some(output.to_owned().into()),
            window: info,
        };
        let content = build_view(&shown.module, &shown.view, &sent, init, window, cx);
        Self {
            shown,
            cell,
            content,
            sent,
        }
    }

    /// The grid's cell, which sets the size it's added at.
    pub(crate) fn set_cell(&mut self, cell: f32, cx: &mut Context<Self>) {
        if cell != self.cell {
            self.cell = cell;
            cx.notify();
        }
    }

    /// A view with nothing to show steps aside, like the battery's on a
    /// computer without one.
    pub(crate) fn hidden(&self, cx: &App) -> bool {
        self.content.hidden(cx)
    }
}

impl Render for Preview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let value = self.shown.payload(cx.daemon().state(&self.shown.module));
        if value != self.sent {
            self.content.set_payload(&value, window, cx);
            self.sent = value;
        }
        let full = [
            self.shown.size[0] * self.cell,
            self.shown.size[1] * self.cell,
        ];
        let framed = self.shown.framed;
        let hidden = self.hidden(cx);
        let content = self.content.clone();
        container_query(move |size, _, cx| -> AnyElement {
            let t = cx.theme();
            let ratio = ratio(size.width.into(), size.height.into(), full);
            let padding = if framed {
                f32::from(t.padding) * ratio
            } else {
                0.
            };
            let widget = div()
                .flex_none()
                .relative()
                .w(px(full[0] * ratio))
                .h(px(full[1] * ratio))
                .when(hidden, |el| el.opacity(0.5))
                .when(framed, |el| {
                    el.child(
                        div()
                            .absolute()
                            .inset_0()
                            .rounded(t.radius_surface * ratio)
                            .bg(t.background)
                            .border_1()
                            .border_color(t.border),
                    )
                })
                .child(div().absolute().inset(px(padding)).child(content))
                // Taking no clicks.
                .child(div().id("cover").absolute().inset_0().occlude());
            div()
                .size_full()
                .relative()
                .flex()
                .items_center()
                .justify_center()
                .child(widget)
                .when(hidden, |el| {
                    el.child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                t.text("Nothing to show right now")
                                    .w_full()
                                    .whitespace_normal()
                                    .text_center()
                                    .text_size(t.text_caption)
                                    .font_weight(t.weight_label),
                            ),
                    )
                })
                .into_any_element()
        })
    }
}

/// A component, not a view the daemon names.
pub(crate) fn register(_reg: &mut mochi_ui_kit::Registry) {}

#[cfg(test)]
mod tests {
    use super::*;

    fn clock() -> Value {
        // Shaped like the clock's catalog entry (modules/widgets/src/lib.rs).
        json!({
            "module": "widgets",
            "widget": "clock",
            "view": "Clock",
            "size": [14, 7],
            "frame": true,
            "settings": [
                { "name": "timezone", "default": "" },
                { "name": "hours", "default": "24" },
                { "name": "shape", "default": "cookie" }
            ],
            "variants": [
                { "id": "digital", "view": "Clock", "size": [14, 7], "frame": true,
                  "defaults": { "shape": "none" } },
                { "id": "minimal", "view": "Clock", "size": [20, 5], "frame": false,
                  "defaults": {} }
            ]
        })
    }

    #[test]
    fn a_look_takes_its_own_size_card_and_defaults() {
        let entry = clock();
        let digital = Shown::new(&entry, entry["variants"].get(0));
        assert_eq!(digital.view, "Clock");
        assert_eq!(digital.size, [14., 7.]);
        assert_eq!(digital.defaults["shape"], json!("none"));
        assert_eq!(digital.defaults["hours"], json!("24"));
        let minimal = Shown::new(&entry, entry["variants"].get(1));
        assert!(!minimal.framed);
        assert_eq!(minimal.size, [20., 5.]);
        assert_eq!(minimal.defaults["shape"], json!("cookie"));
        let plain = Shown::new(&entry, None);
        assert_eq!(plain.variant, "");
        let value = minimal.payload(Some(&json!({ "zones": {} })));
        assert_eq!(value["instance"], json!("preview"));
        assert_eq!(value["variant"], json!("minimal"));
        assert_eq!(value["zones"], json!({}));
    }

    #[test]
    fn fits_the_box_without_growing() {
        assert_eq!(ratio(112., 56., [224., 112.]), 0.5);
        assert_eq!(ratio(1000., 1000., [224., 112.]), 1.);
        assert_eq!(ratio(224., 28., [224., 112.]), 0.25);
    }
}
