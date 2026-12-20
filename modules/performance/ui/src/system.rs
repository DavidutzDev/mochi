//! `System.qml`: the system info widget. The distribution's name over a
//! line each for the kernel, the uptime, Mochi's version, the compositor,
//! the CPU and the memory in use, as many as fit. The performance module
//! reads what the computer is once, and the memory with its other readings;
//! the uptime counts on here.

use std::time::Duration;

use gpui::{
    Context, IntoElement, ParentElement as _, Render, SharedString, Styled as _, Task, TextRun,
    Window, div, font, px,
};
use mochi_ui_kit::theme::LINE_HEIGHT;
use mochi_ui_kit::ticker::now_ms;
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, Theme, Value, ViewInit};

use crate::MODULE;
use crate::widget::{Measure, State, WidgetPayload, of, waiting, widget_payload};

/// "45 min", "3 h 12 min", "2 d 4 h": the time since `booted`, in seconds
/// since the epoch, at `now_ms`.
fn uptime(booted: f64, now_ms: f64) -> String {
    let minutes = ((now_ms / 1000. - booted) / 60.).floor().max(0.) as u64;
    let hours = minutes / 60;
    let days = hours / 24;
    if days > 0 {
        return if !hours.is_multiple_of(24) {
            format!("{days} d {} h", hours % 24)
        } else {
            format!("{days} d")
        };
    }
    if hours > 0 {
        return if !minutes.is_multiple_of(60) {
            format!("{hours} h {} min", minutes % 60)
        } else {
            format!("{hours} h")
        };
    }
    format!("{minutes} min")
}

/// The lines under the name, those the computer has.
fn rows(state: &State, now_ms: f64) -> Vec<(&'static str, String)> {
    let Some(system) = &state.system else {
        return Vec::new();
    };
    let given = |text: &Option<String>| text.clone().filter(|text| !text.is_empty());
    let cpu = given(&system.cpu).map(|cpu| match system.cores {
        Some(cores) if cores != 0. => format!("{cpu} ({cores})"),
        _ => cpu,
    });
    let memory = state.memory.as_ref().map(|m| of(&m.used, &m.total));
    [
        (
            "Kernel",
            given(&system.kernel).map(|kernel| format!("Linux {kernel}")),
        ),
        (
            "Uptime",
            system
                .booted
                .filter(|booted| *booted != 0.)
                .map(|booted| uptime(booted, now_ms)),
        ),
        ("Mochi", given(&system.mochi)),
        ("Compositor", given(&system.compositor)),
        ("CPU", cpu),
        ("Memory", memory),
    ]
    .into_iter()
    .filter_map(|(name, value)| value.map(|value| (name, value)))
    .collect()
}

pub(crate) struct System {
    payload: WidgetPayload,
    measure: Measure,
    /// Counts the uptime on every 30 seconds while there's a system.
    _clock: Task<()>,
}

impl MochiView for System {
    fn new(value: &Value, _init: ViewInit, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let clock = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_secs(30))
                    .await;
                let Ok(()) = this.update(cx, |this: &mut Self, cx| {
                    if this.has_system() {
                        cx.notify();
                    }
                }) else {
                    break;
                };
            }
        });
        Self {
            payload: widget_payload(value),
            measure: Measure::default(),
            _clock: clock,
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.payload = widget_payload(value);
        cx.notify();
    }
}

impl System {
    fn has_system(&self) -> bool {
        self.payload
            .state
            .as_ref()
            .is_some_and(|state| state.system.is_some())
    }
}

/// The names' column, as wide as the widest, "Compositor".
fn names_width(t: &Theme, window: &Window) -> f32 {
    let mut names = font(t.font_family.clone());
    names.weight = t.weight_label;
    let run = TextRun {
        len: "Compositor".len(),
        font: names,
        color: t.muted,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window.text_system().shape_line(
        SharedString::from("Compositor"),
        t.text_body,
        &[run],
        None,
    );
    f32::from(line.width).ceil()
}

impl Render for System {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let probe = self.measure.probe(cx.entity_id());
        let t = cx.theme();
        let root = div().relative().size_full().child(probe);
        let Some(state) = self.payload.state.as_ref().filter(|s| s.system.is_some()) else {
            return root.child(waiting(t));
        };
        let os = state
            .system
            .as_ref()
            .and_then(|system| system.os.clone())
            .unwrap_or_else(|| "Linux".into());
        let line = f32::from(t.text_body) * 1.5;
        let name_height = f32::from(t.text_headline) * LINE_HEIGHT;
        let height = f32::from(self.measure.size().height);
        // As many lines as fit under the name.
        let fit = ((height - name_height - f32::from(t.space_small)) / line)
            .floor()
            .max(0.) as usize;
        let names = names_width(t, window);
        let rows = rows(state, now_ms());
        root.child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .flex_col()
                .child(
                    t.text(os)
                        .w_full()
                        .overflow_hidden()
                        .text_ellipsis()
                        .text_size(t.text_headline)
                        .font_family(t.display_family.clone())
                        .font_weight(t.weight_title),
                )
                .child(div().mt(t.space_small).w_full().flex().flex_col().children(
                    rows.into_iter().take(fit).map(|(name, value)| {
                        div()
                            .w_full()
                            .h(px(line))
                            .flex()
                            .items_center()
                            .gap(t.space_medium)
                            .child(
                                t.text(name)
                                    .flex_none()
                                    .w(px(names))
                                    .text_color(t.muted)
                                    .font_weight(t.weight_label),
                            )
                            .child(
                                t.text(value)
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .text_ellipsis(),
                            )
                    }),
                )),
        )
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<System>(MODULE, "System");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widget::tests::{published, tour};

    #[test]
    fn uptime_reads_like_qml() {
        let booted = 1_000_000.;
        let at = |minutes: f64| (booted + minutes * 60.) * 1000.;
        assert_eq!(uptime(booted, at(45.)), "45 min");
        assert_eq!(uptime(booted, at(60.)), "1 h");
        assert_eq!(uptime(booted, at(192.)), "3 h 12 min");
        assert_eq!(uptime(booted, at(48. * 60.)), "2 d");
        assert_eq!(uptime(booted, at(52. * 60. + 30.)), "2 d 4 h");
        // A clock behind the boot time reads 0.
        assert_eq!(uptime(booted, at(-5.)), "0 min");
    }

    #[test]
    fn rows_are_what_the_computer_has() {
        let state = widget_payload(&published()).state.expect("readings");
        let now = (1_700_000_000. + 45. * 60.) * 1000.;
        let rows = rows(&state, now);
        assert_eq!(
            rows,
            vec![
                ("Kernel", "Linux 6.12.1".to_owned()),
                ("Uptime", "45 min".to_owned()),
                ("Mochi", "0.4.8".to_owned()),
                ("CPU", "AMD Ryzen 7 (16)".to_owned()),
                ("Memory", "12.8 GB of 31.2 GB".to_owned()),
            ]
        );
        // The tour sends no system: the widget waits.
        let tour = widget_payload(&tour()).state.expect("readings");
        assert!(super::rows(&tour, now).is_empty());
    }
}
