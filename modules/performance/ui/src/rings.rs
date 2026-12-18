//! `Rings.qml`: the performance widget's rings look. CPU, memory and disk,
//! each a ring that fills with what's in use, the percent inside and its
//! name under. The disk is the one the home directory is on. A reading over
//! its critical level turns red. The rings wave unless the settings keep
//! them flat.

use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use mochi_ui_kit::rolling_text::rolling_text;
use mochi_ui_kit::wavy::wavy_ring;
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, Theme, Value, ViewInit};

use crate::MODULE;
use crate::widget::{Measure, WidgetPayload, waiting, widget_payload};

/// The three rings: label and value, None when not known.
fn rings(payload: &WidgetPayload) -> [(&'static str, Option<f64>); 3] {
    let state = payload.state.as_ref();
    [
        (
            "CPU",
            state.and_then(|s| s.cpu.as_ref()).and_then(|cpu| cpu.usage),
        ),
        (
            "Memory",
            state
                .and_then(|s| s.memory.as_ref())
                .and_then(|memory| memory.percent),
        ),
        (
            "Disk",
            state
                .and_then(|s| s.storage.as_ref())
                .and_then(|storage| storage.percent),
        ),
    ]
}

/// Each ring as big as its column and the height under its label allow.
fn ring_size(t: &Theme, width: f32, height: f32) -> f32 {
    let column = width / 3.;
    let small = f32::from(t.space_small);
    (column - small)
        .min(height - f32::from(t.text_caption) - small * 2.)
        .max(0.)
}

pub(crate) struct Rings {
    payload: WidgetPayload,
    measure: Measure,
}

impl MochiView for Rings {
    fn new(value: &Value, _init: ViewInit, _window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {
            payload: widget_payload(value),
            measure: Measure::default(),
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.payload = widget_payload(value);
        cx.notify();
    }
}

impl Render for Rings {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let probe = self.measure.probe(cx.entity_id());
        let t = cx.theme();
        let root = div().relative().size_full().child(probe);
        let Some(state) = &self.payload.state else {
            return root.child(waiting(t));
        };
        let bounds = self.measure.size();
        let width = f32::from(bounds.width);
        let size = ring_size(t, width, f32::from(bounds.height));
        let wavy = state.wavy.unwrap_or(true);
        let column = width / 3.;
        root.child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .children(rings(&self.payload).into_iter().map(|(label, value)| {
                    let hot = state.hot(label);
                    let shown = value.map_or_else(|| "?".to_owned(), |value| format!("{value}%"));
                    div()
                        .flex_none()
                        .w(px(column))
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(t.space_small)
                        .child(
                            wavy_ring(label, (value.unwrap_or(0.) / 100.) as f32)
                                .size(size)
                                // design: Rings.qml's line, 7% of the ring, 3 pixels at least
                                .thickness((size * 0.07).max(3.))
                                .wavy(wavy)
                                .color(if hot { t.danger } else { t.accent })
                                .child(
                                    rolling_text(
                                        gpui::SharedString::from(format!("percent-{label}")),
                                        shown,
                                    )
                                    .color(if hot { t.danger } else { t.foreground })
                                    .size(
                                        (size * 0.22)
                                            .min(f32::from(t.text_headline))
                                            .max(f32::from(t.text_caption)),
                                    )
                                    .weight(t.weight_title),
                                ),
                        )
                        .child(
                            t.text(label)
                                .text_size(t.text_caption)
                                .text_color(t.muted)
                                .font_weight(t.weight_label),
                        )
                })),
        )
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Rings>(MODULE, "Rings");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widget::tests::{published, tour};

    #[test]
    fn rings_read_cpu_memory_and_disk() {
        let tour = rings(&widget_payload(&tour()));
        // The tour has no storage: the disk shows "?".
        assert_eq!(
            tour,
            [("CPU", Some(23.)), ("Memory", Some(41.)), ("Disk", None)]
        );
        let published = rings(&widget_payload(&published()));
        assert_eq!(published[2], ("Disk", Some(63.)));
    }
}
