//! `Meters.qml`: the performance widget's meters look. A bar for the CPU,
//! the memory, the GPU when there is one, and the disk the home directory
//! is on, each with its percent and what it uses, sharing the widget's
//! height. A reading over its critical level turns red.

use gpui::{
    Context, IntoElement, ParentElement as _, Render, SharedString, Styled as _, Task, Window, div,
    px,
};
use mochi_ui_kit::rolling_text::{rolling_text, tabular};
use mochi_ui_kit::small::progress_bar;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{ActiveTheme as _, Daemon, MochiView, Registry, Theme, Value, ViewInit};

use crate::MODULE;
use crate::widget::{
    Measure, WidgetPayload, caption, degrees, gpu_keepalive, of, waiting, widget_payload,
};

// design: Meters.qml's bars are 6 pixels tall
const BAR: f32 = 6.;

#[derive(Debug, Clone, PartialEq)]
struct Meter {
    icon: &'static str,
    label: &'static str,
    value: f64,
    detail: String,
}

fn meters(payload: &WidgetPayload) -> Vec<Meter> {
    let Some(state) = &payload.state else {
        return Vec::new();
    };
    let cpu = state.cpu.clone().unwrap_or_default();
    let mut meters = vec![
        Meter {
            icon: "chip",
            label: "CPU",
            value: cpu.usage.unwrap_or(0.),
            detail: degrees(cpu.temperature),
        },
        Meter {
            icon: "memory",
            label: "Memory",
            value: state.memory.as_ref().and_then(|m| m.percent).unwrap_or(0.),
            detail: state
                .memory
                .as_ref()
                .map_or_else(String::new, |m| of(&m.used, &m.total)),
        },
    ];
    if let Some(gpu) = &state.gpu {
        meters.push(Meter {
            icon: "gpu",
            label: "GPU",
            value: gpu.usage.unwrap_or(0.),
            detail: degrees(gpu.temperature),
        });
    }
    if let Some(storage) = &state.storage {
        meters.push(Meter {
            icon: "disk",
            label: "Disk",
            value: storage.percent.unwrap_or(0.),
            detail: of(&storage.used, &storage.total),
        });
    }
    meters
}

/// How many meters fit in `height`: a short widget leaves out the last, the
/// disk and then the GPU. One at least.
fn fit(t: &Theme, height: f32) -> usize {
    let meter = f32::from(t.text_body) * 1.3 + f32::from(t.space_tiny) + BAR;
    let small = f32::from(t.space_small);
    ((height + small) / (meter + small)).floor().max(1.) as usize
}

pub(crate) struct Meters {
    payload: WidgetPayload,
    measure: Measure,
    _gpu: Task<()>,
}

impl MochiView for Meters {
    fn new(value: &Value, init: ViewInit, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        Daemon::watch_session(cx);
        Self {
            payload: widget_payload(value),
            measure: Measure::default(),
            _gpu: gpu_keepalive(init.window, |_: &Self| true, cx),
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.payload = widget_payload(value);
        cx.notify();
    }
}

impl Render for Meters {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let probe = self.measure.probe(cx.entity_id());
        let t = cx.theme();
        let root = div().relative().size_full().child(probe);
        let Some(state) = &self.payload.state else {
            return root.child(waiting(t));
        };
        let fit = fit(t, f32::from(self.measure.size().height));
        let rows = meters(&self.payload).into_iter().take(fit).map(|meter| {
            let hot = state.hot(meter.label);
            let id = |part: &str| SharedString::from(format!("{part}-{}", meter.label));
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(t.space_tiny)
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(t.space_small)
                                .child(symbol(meter.icon).size(13.).color(if hot {
                                    t.danger
                                } else {
                                    t.muted
                                }))
                                .child(
                                    caption(t, meter.label)
                                        .text_color(t.muted)
                                        .font_weight(t.weight_title),
                                )
                                .child(
                                    rolling_text(id("value"), format!("{}%", meter.value))
                                        .color(if hot { t.danger } else { t.foreground })
                                        .size(f32::from(t.text_body))
                                        .weight(t.weight_title),
                                ),
                        )
                        .child(
                            caption(t, meter.detail.clone())
                                .text_color(t.muted)
                                .font_features(tabular()),
                        ),
                )
                .child(
                    progress_bar(id("bar"), (meter.value / 100.) as f32)
                        .fill(if hot { t.danger } else { t.accent })
                        .w_full()
                        .h(px(BAR)),
                )
        });
        root.child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .flex_col()
                .justify_center()
                .gap(t.space_small)
                .children(rows),
        )
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Meters>(MODULE, "Meters");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widget::tests::{published, tour};

    #[test]
    fn meters_follow_what_there_is() {
        let labels = |value: Value| -> Vec<&'static str> {
            meters(&widget_payload(&value))
                .iter()
                .map(|m| m.label)
                .collect()
        };
        // The tour has a GPU but no storage; `publish` the other way round.
        assert_eq!(labels(tour()), ["CPU", "Memory", "GPU"]);
        assert_eq!(labels(published()), ["CPU", "Memory", "Disk"]);
        let memory = &meters(&widget_payload(&tour()))[1];
        assert_eq!(memory.detail, "12.8 GB of 31.2 GB");
        assert_eq!(meters(&widget_payload(&tour()))[0].detail, "58 °C");
    }

    #[test]
    fn a_short_widget_keeps_the_first() {
        let t = Theme::default();
        let one = f32::from(t.text_body) * 1.3 + f32::from(t.space_tiny) + BAR;
        let gap = f32::from(t.space_small);
        assert_eq!(fit(&t, 0.), 1);
        assert_eq!(fit(&t, one * 2. + gap), 2);
        assert_eq!(fit(&t, one * 2. + gap - 1.), 1);
    }
}
