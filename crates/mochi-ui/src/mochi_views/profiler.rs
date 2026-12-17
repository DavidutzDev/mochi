//! `Profiler.qml`: the profiler of `mochid --dev`, which a click on its
//! bubble opens. What mochid, the UI and the programs they start cost right
//! now, the last minute of CPU, the frames each window draws, the busiest
//! threads and modules, and Record, which writes a report with a flame
//! graph of mochid. CPU is in percent of one core.
//!
//! The daemon still names the UI's process `quickshell` in the payload;
//! the row says `mochi-ui`, the program it measures now.

use std::collections::HashMap;

use gpui::{
    Bounds, Context, Hsla, IntoElement, ParentElement as _, Pixels, Render, SharedString,
    Styled as _, Window, canvas, div, px, relative,
};
use mochi_ui_kit::button::{Tone, button};
use mochi_ui_kit::daemon::{ClientMessage, EventKind};
use mochi_ui_kit::shapes::Outline;
use mochi_ui_kit::small::look::LINE_HEIGHT;
use mochi_ui_kit::small::{panel_header, section_label};
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, Theme, ViewInit, payload,
};
use serde::Deserialize;
use serde_json::Value;

use super::MODULE;

/// The processes, in the chart's stacking order: key, label, color.
const GROUPS: [(&str, &str); 3] = [
    ("mochid", "mochid"),
    ("quickshell", "mochi-ui"),
    ("helpers", "Helpers"),
];

fn group_color(index: usize, t: &Theme) -> Hsla {
    match index {
        0 => t.foreground,
        1 => t.accent,
        _ => t.muted,
    }
}

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
struct Payload {
    cpu: Option<HashMap<String, f64>>,
    wakeups: HashMap<String, f64>,
    memory: HashMap<String, f64>,
    history: Vec<HashMap<String, f64>>,
    frames: Vec<Frames>,
    threads: Vec<Thread>,
    modules: Vec<ModuleCpu>,
    recording: Option<f64>,
    report: Option<String>,
}

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
struct Frames {
    output: String,
    surface: String,
    fps: f64,
}

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
struct Thread {
    process: String,
    thread: String,
    cpu: f64,
}

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
struct ModuleCpu {
    module: String,
    cpu: f64,
}

/// QML's `number`: no decimals from 10 on, one below.
fn number(value: f64) -> String {
    if value >= 10. {
        format!("{value:.0}")
    } else {
        format!("{value:.1}")
    }
}

/// Always seven rows, padded, so the panel keeps its height: four threads,
/// then three modules.
fn busiest(payload: &Payload) -> Vec<(String, Option<f64>)> {
    let mut rows: Vec<(String, Option<f64>)> = payload
        .threads
        .iter()
        .take(4)
        .map(|thread| {
            let process = thread.process.strip_prefix('.').unwrap_or(&thread.process);
            (
                format!("{process} \u{203a} {}", thread.thread),
                Some(thread.cpu),
            )
        })
        .chain(
            payload
                .modules
                .iter()
                .take(3)
                .map(|module| (format!("module {}", module.module), Some(module.cpu))),
        )
        .collect();
    while rows.len() < 7 {
        rows.push((String::new(), None));
    }
    rows
}

pub(crate) struct Profiler {
    payload: Payload,
}

impl MochiView for Profiler {
    fn new(value: &Value, _init: ViewInit, _window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {
            payload: payload(value),
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.payload = payload(value);
        cx.notify();
    }
}

fn text(t: &Theme, size: Pixels, color: Hsla, content: impl Into<SharedString>) -> gpui::Div {
    div()
        .font_family(t.font_family.clone())
        .line_height(relative(LINE_HEIGHT))
        .text_size(size)
        .text_color(color)
        .whitespace_nowrap()
        .overflow_hidden()
        .text_ellipsis()
        .child(content.into())
}

/// The last minute, stacked: mochid, the UI, then helpers.
fn chart(history: Vec<HashMap<String, f64>>, t: &Theme) -> impl IntoElement {
    let total = |point: &HashMap<String, f64>| -> f64 {
        GROUPS
            .iter()
            .map(|(key, _)| point.get(*key).copied().unwrap_or(0.))
            .sum()
    };
    let top = history.iter().map(total).fold(5f64, f64::max) * 1.15;
    let colors: Vec<Hsla> = (0..GROUPS.len())
        .map(|index| group_color(index, t))
        .collect();
    let line = t.raised;
    let label = format!("{}%", number(top));
    div()
        .relative()
        .w_full()
        // design: Profiler.qml's 72 pixel chart
        .h(px(72.))
        .child(
            canvas(
                move |_, _, _| (),
                move |bounds: Bounds<Pixels>, _, window, _| {
                    let width: f32 = bounds.size.width.into();
                    let height: f32 = bounds.size.height.into();
                    let mut base = Outline::new();
                    base.move_to(0., height - 1.).line_to(width, height - 1.);
                    base.line_to(width, height).line_to(0., height).close();
                    if let Some(path) = base.fill(bounds.origin) {
                        window.paint_path(path, line);
                    }
                    if history.is_empty() {
                        return;
                    }
                    let step = width / 119.;
                    let left = width - (history.len() - 1) as f32 * step;
                    let y = |value: f64| height - (value / top) as f32 * height;
                    let mut below = vec![0f64; history.len()];
                    for (group, (key, _)) in GROUPS.iter().enumerate() {
                        let mut area = Outline::new();
                        for (i, point) in history.iter().enumerate() {
                            let value = below[i] + point.get(*key).copied().unwrap_or(0.);
                            let x = left + i as f32 * step;
                            if i == 0 {
                                area.move_to(x, y(value));
                            } else {
                                area.line_to(x, y(value));
                            }
                        }
                        for i in (0..history.len()).rev() {
                            area.line_to(left + i as f32 * step, y(below[i]));
                        }
                        area.close();
                        if let Some(path) = area.fill(bounds.origin) {
                            window.paint_path(path, colors[group]);
                        }
                        for (i, point) in history.iter().enumerate() {
                            below[i] += point.get(*key).copied().unwrap_or(0.);
                        }
                    }
                },
            )
            .size_full(),
        )
        .child(
            div()
                .absolute()
                .top_0()
                .left(px(2.))
                .child(text(t, t.text_caption, t.muted, label)),
        )
}

impl Render for Profiler {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let p = &self.payload;
        let recording = p.recording;
        let processes = GROUPS.iter().enumerate().map(|(index, (key, name))| {
            let stats = match p.cpu.as_ref().and_then(|cpu| cpu.get(*key)) {
                None => "\u{2026}".to_owned(),
                Some(cpu) => format!(
                    "{}% \u{b7} {} MB \u{b7} {} wake-ups/s",
                    number(*cpu),
                    p.memory.get(*key).copied().unwrap_or(0.).round(),
                    p.wakeups.get(*key).copied().unwrap_or(0.).round()
                ),
            };
            div()
                .flex()
                .items_center()
                .gap(t.space_small)
                .child(
                    div()
                        // design: Profiler.qml's 8 pixel legend dot
                        .size(px(8.))
                        .rounded(px(2.))
                        .bg(group_color(index, &t)),
                )
                // design: Profiler.qml's 90 pixel name column
                .child(text(&t, t.text_body, t.foreground, *name).w(px(90.)))
                .child(
                    text(&t, t.text_body, t.muted, stats)
                        .flex_1()
                        .flex()
                        .justify_end(),
                )
        });
        let frames = if p.frames.is_empty() {
            "Counting\u{2026}".to_owned()
        } else {
            p.frames
                .iter()
                .map(|frame| format!("{} {} {}", frame.output, frame.surface, frame.fps))
                .collect::<Vec<_>>()
                .join("   ")
        };
        let busy = busiest(p).into_iter().map(|(name, cpu)| {
            div()
                .flex()
                .w_full()
                .child(text(&t, t.text_caption, t.foreground, name).flex_1())
                .child(
                    // design: Profiler.qml's 60 pixel CPU column
                    text(
                        &t,
                        t.text_caption,
                        t.muted,
                        cpu.map(|cpu| format!("{cpu:.2}%")).unwrap_or_default(),
                    )
                    .w(px(60.))
                    .flex()
                    .justify_end(),
                )
        });
        let record = button("record")
            .text(match recording {
                Some(left) => format!("Recording, {left} s left"),
                None => "Record 30 s".to_owned(),
            })
            .icon("record")
            .tone(Tone::Accent)
            .disabled(recording.is_some())
            .on_click(|_, _, cx| {
                cx.daemon().send(&ClientMessage::Profile { seconds: 30 });
            });
        let report = p
            .report
            .clone()
            .filter(|report| recording.is_none() && !report.is_empty())
            .map(|report| {
                button("report")
                    .text("Open the report")
                    .on_click(move |_, _, cx| cx.open_url(&format!("file://{report}")))
            });
        div()
            // design: Profiler.qml is 520 pixels wide
            .w(px(520.))
            .p(t.padding)
            .flex()
            .flex_col()
            .gap(t.space_small)
            .child(
                panel_header("profiler-header", "Profiler")
                    .icon("code")
                    .child(
                        button("close")
                            .text("Close")
                            .on_click(|_, _, cx| cx.daemon().event(EventKind::Dismiss)),
                    ),
            )
            .child(chart(p.history.clone(), &t))
            .children(processes)
            .child(
                div()
                    .pt(t.space_tiny)
                    .child(section_label("Frames each second", cx)),
            )
            .child(text(&t, t.text_body, t.foreground, frames))
            .child(
                div()
                    .pt(t.space_tiny)
                    .child(section_label("Busiest threads and modules", cx)),
            )
            .children(busy)
            .child(
                div()
                    .pt(t.space_small)
                    .flex()
                    .gap(t.space_small)
                    .child(record)
                    .children(report),
            )
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Profiler>(MODULE, "Profiler");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn numbers_round_like_qml() {
        assert_eq!(number(12.4), "12");
        assert_eq!(number(2.46), "2.5");
    }

    #[test]
    fn busiest_pads_to_seven_rows() {
        let parsed: Payload = payload(&json!({
            "threads": [{"process": ".mochid", "thread": "main", "cpu": 1.5}],
            "modules": [{"module": "audio", "cpu": 0.25}],
            "recording": null,
        }));
        let rows = busiest(&parsed);
        assert_eq!(rows.len(), 7);
        assert_eq!(rows[0], ("mochid \u{203a} main".to_owned(), Some(1.5)));
        assert_eq!(rows[1], ("module audio".to_owned(), Some(0.25)));
        assert_eq!(rows[6], (String::new(), None));
        assert!(parsed.recording.is_none());
    }
}
