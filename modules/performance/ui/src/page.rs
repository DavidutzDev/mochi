//! `Page.qml`: the control center's Performance page. CPU, memory and GPU,
//! then disk and network, each with its graph of the last two minutes, then
//! the busiest processes, in the order the switch picks. Hovering one of
//! the user's own processes shows End: a click asks to confirm, the next
//! sends SIGTERM, and after 3 seconds one still running offers Force, for
//! SIGKILL.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui::{
    App, Context, Hsla, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    SharedString, StatefulInteractiveElement as _, Styled as _, Task, Window, div,
    prelude::FluentBuilder as _, px,
};
use mochi_ui_kit::button::{Tone, button};
use mochi_ui_kit::edge_light::edge_light;
use mochi_ui_kit::rolling_text::{rolling_text, tabular};
use mochi_ui_kit::segmented::{SegmentOption, segmented};
use mochi_ui_kit::small::section_label;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, Theme, Value, ViewInit, payload,
};

use crate::MODULE;
use crate::graph::{SPEED_FLOOR, graph};
use crate::widget::{Gpu, Process, State, caption, of, percent};

/// How often the page asks for the process list again: it only updates
/// while someone looks.
const DETAIL_EVERY: Duration = Duration::from_secs(20);
/// A confirm not taken goes back to End.
const CONFIRM_FOR: Duration = Duration::from_secs(4);
/// How long a process may take to quit before Force shows.
const FORCE_AFTER: Duration = Duration::from_secs(3);
/// How often the page looks again while a process is ending.
const TICK: Duration = Duration::from_millis(250);

// design: Page.qml's meters are 128 pixels tall with a 40 pixel graph,
// their text 12 pixels in
const METER_HEIGHT: f32 = 128.;
const GRAPH_HEIGHT: f32 = 40.;
const INSET: f32 = 12.;
// design: Page.qml's process rows are 30 pixels tall, their End button 24
const ROW_HEIGHT: f32 = 30.;
const END_HEIGHT: f32 = 24.;
// design: Page.qml's columns: CPU 60, memory 76, disk 86, the button's
// room 84, each number 12 pixels in from its right
const CPU_WIDTH: f32 = 60.;
const MEMORY_WIDTH: f32 = 76.;
const DISK_WIDTH: f32 = 86.;
const END_WIDTH: f32 = 84.;
const CELL_PADDING: f32 = 12.;
// design: Page.qml's sort switch is 240 by 32
const SORTER_WIDTH: f32 = 240.;
const SORTER_HEIGHT: f32 = 32.;

/// Where a process's End button is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    End,
    Confirm,
    Ending,
    Force,
}

impl Stage {
    fn label(self) -> &'static str {
        match self {
            Self::End => "End",
            Self::Confirm => "Confirm",
            Self::Ending => "Ending",
            Self::Force => "Force",
        }
    }
}

/// The stage of `pid`, asked to quit at `since` (if it was), at `now`.
fn stage(pid: i64, since: Option<Instant>, confirming: Option<i64>, now: Instant) -> Stage {
    match since {
        Some(since) if now.saturating_duration_since(since) >= FORCE_AFTER => Stage::Force,
        Some(_) => Stage::Ending,
        None if confirming == Some(pid) => Stage::Confirm,
        None => Stage::End,
    }
}

/// "16 threads · 58 °C".
fn cpu_detail(state: &State) -> String {
    let Some(cpu) = &state.cpu else {
        return String::new();
    };
    let mut parts = Vec::new();
    if let Some(cores) = cpu.cores.filter(|cores| *cores != 0.) {
        parts.push(format!("{cores} threads"));
    }
    if let Some(temperature) = cpu.temperature {
        parts.push(format!("{temperature} °C"));
    }
    parts.join(" · ")
}

/// "1.2 of 8.0 GB · 49 °C".
fn gpu_detail(gpu: &Gpu) -> String {
    let mut parts = Vec::new();
    if let Some(total) = gpu.memory_total.filter(|total| *total != 0.) {
        let used = gpu.memory_used.unwrap_or(0.);
        parts.push(format!("{:.1} of {:.1} GB", used / 1024., total / 1024.));
    }
    if let Some(temperature) = gpu.temperature {
        parts.push(format!("{temperature} °C"));
    }
    parts.join(" · ")
}

/// "Swap 0 B of 8.0 GB · RTX 3070", when there is swap.
fn swap_line(state: &State) -> Option<String> {
    let memory = state.memory.as_ref()?;
    if memory.swap_total.is_empty() || memory.swap_total == "0 MB" {
        return None;
    }
    let gpu = state
        .gpu
        .as_ref()
        .map(|gpu| format!(" · {}", gpu.name))
        .unwrap_or_default();
    Some(format!(
        "Swap {} of {}{gpu}",
        memory.swap_used, memory.swap_total
    ))
}

/// One reading on the page: its name, value, a detail line and the graph.
/// With `speeds`, two named speeds instead, the first drawn in the accent
/// color and the second in green.
struct Meter {
    id: &'static str,
    icon: &'static str,
    title: &'static str,
    value: String,
    detail: String,
    speeds: Option<[(&'static str, String); 2]>,
    values: Vec<f64>,
    others: Vec<f64>,
    hot: bool,
}

fn meter(t: &Theme, meter: Meter) -> impl IntoElement {
    let id = |part: &str| SharedString::from(format!("{}-{part}", meter.id));
    let tint = |rest: Hsla| if meter.hot { t.danger } else { rest };
    let inset = px(INSET);
    let header = div()
        .absolute()
        .left(inset)
        .top(inset)
        .flex()
        .items_center()
        .gap(t.space_small)
        .child(symbol(meter.icon).size(13.).color(tint(t.muted)))
        .child(
            caption(t, meter.title)
                .text_color(t.muted)
                .font_weight(t.weight_title),
        );
    let reading = match &meter.speeds {
        None => div()
            .child(
                div().absolute().left(inset).top(px(32.)).child( // design: Page.qml sets the value at y 32
                    rolling_text(id("value"), meter.value.clone())
                        .color(tint(t.foreground))
                        .size(f32::from(t.text_title))
                        .weight(t.weight_title),
                ),
            )
            .child(
                caption(t, meter.detail.clone())
                    .absolute()
                    .left(inset)
                    .right(inset)
                    // design: Page.qml's detail line is 60 pixels down
                    .top(px(60.))
                    .overflow_hidden()
                    .text_ellipsis()
                    .text_color(t.muted),
            ),
        Some(speeds) => div().child(
            div()
                .absolute()
                .left(inset)
                // design: Page.qml's values are 32 pixels down
                .top(px(32.))
                .flex()
                .gap(t.space_huge)
                .children(speeds.iter().enumerate().map(|(index, (name, speed))| {
                    div()
                        .flex()
                        .flex_col()
                        // design: Page.qml's 2 pixels between a speed and its name
                        .gap(px(2.))
                        .child(
                            rolling_text(id(name), speed.clone())
                                .color(if index == 0 { t.accent } else { t.success })
                                .size(f32::from(t.text_title))
                                .weight(t.weight_title),
                        )
                        .child(caption(t, *name).text_color(t.muted))
                })),
        ),
    };
    let floor = if meter.speeds.is_some() {
        SPEED_FLOOR
    } else {
        0.
    };
    div()
        .flex_1()
        .min_w_0()
        .relative()
        .h(px(METER_HEIGHT))
        .rounded(t.radius_surface)
        .bg(t.surface)
        .when(meter.hot, |el| el.border_1().border_color(t.danger))
        .child(
            edge_light(id("light"))
                .radius(f32::from(t.radius_surface))
                .color(tint(t.accent)),
        )
        .child(header)
        .child(reading)
        .child(
            // design: Page.qml's graph is 1 pixel in from the sides and bottom
            div()
                .absolute()
                .left(px(1.))
                .right(px(1.))
                .bottom(px(1.))
                .h(px(GRAPH_HEIGHT))
                .child(
                    graph(&meter.values, tint(t.accent), t.success)
                        .others(&meter.others)
                        .floor(floor)
                        .into_canvas()
                        .size_full(),
                ),
        )
}

/// A number in the process list; the column the list is sorted by is
/// brighter.
fn cell(t: &Theme, text: String, width: f32, sorted: bool) -> impl IntoElement {
    caption(t, text)
        .flex_none()
        .w(px(width))
        .pr(px(CELL_PADDING))
        .text_right()
        .text_color(if sorted { t.foreground } else { t.muted })
        .font_features(tabular())
}

pub(crate) struct Page {
    state: State,
    /// The process whose End button asks to confirm.
    confirming: Option<i64>,
    /// When each process was asked to quit, by pid.
    ending: HashMap<i64, Instant>,
    /// The process row the pointer is on, by index.
    hovered: Option<usize>,
    _detail: Task<()>,
    confirm_timer: Option<Task<()>>,
    ticking: Option<Task<()>>,
}

impl Page {
    fn end(&mut self, pid: i64, cx: &mut Context<Self>) {
        cx.daemon().command(MODULE, "end", [pid.to_string()]);
        self.confirming = None;
        self.ending.insert(pid, Instant::now());
        self.tick(cx);
    }

    fn force(&mut self, pid: i64, cx: &mut Context<Self>) {
        cx.daemon().command(MODULE, "kill", [pid.to_string()]);
        // Counting again keeps it on "Ending" until it goes.
        self.ending.insert(pid, Instant::now());
        self.tick(cx);
    }

    fn confirm(&mut self, pid: i64, cx: &mut Context<Self>) {
        self.confirming = Some(pid);
        self.confirm_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(CONFIRM_FOR).await;
            let _ = this.update(cx, |this, cx| {
                this.confirming = None;
                cx.notify();
            });
        }));
    }

    /// Redraws while a process is ending, to offer Force on time.
    fn tick(&mut self, cx: &mut Context<Self>) {
        if self.ticking.is_some() {
            return;
        }
        self.ticking = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                let Ok(going) = this.update(cx, |this, cx| {
                    cx.notify();
                    let going = !this.ending.is_empty();
                    if !going {
                        this.ticking = None;
                    }
                    going
                }) else {
                    break;
                };
                if !going {
                    break;
                }
            }
        }));
    }

    fn clicked(&mut self, pid: i64, stage: Stage, cx: &mut Context<Self>) {
        match stage {
            Stage::End => self.confirm(pid, cx),
            Stage::Confirm => self.end(pid, cx),
            Stage::Force => self.force(pid, cx),
            Stage::Ending => {}
        }
        cx.notify();
    }

    /// Forgets the processes that are gone.
    fn forget_gone(&mut self) {
        let processes = &self.state.processes;
        self.ending
            .retain(|pid, _| processes.iter().any(|process| process.pid == Some(*pid)));
    }

    fn process_row(
        &self,
        index: usize,
        process: &Process,
        now: Instant,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = cx.theme();
        let sort = self.state.sort.as_deref().unwrap_or("cpu");
        let pid = process.pid.unwrap_or(-1);
        let stage = stage(pid, self.ending.get(&pid).copied(), self.confirming, now);
        let hovered = self.hovered == Some(index);
        let shows_button = process.own == Some(true) && (hovered || stage != Stage::End);
        let end = button(("end", index))
            .text(stage.label())
            .tone(if stage == Stage::End {
                Tone::Neutral
            } else {
                Tone::Danger
            })
            .disabled(stage == Stage::Ending)
            .h(px(END_HEIGHT))
            .on_click(cx.listener(move |this, _, _, cx| this.clicked(pid, stage, cx)));
        div()
            .id(("process", index))
            .w_full()
            .h(px(ROW_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .rounded(t.radius_control)
            .when(index.is_multiple_of(2), |el| el.bg(t.surface))
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if *hovered {
                    this.hovered = Some(index);
                } else if this.hovered == Some(index) {
                    this.hovered = None;
                }
                cx.notify();
            }))
            .child(
                t.text(process.name.clone())
                    .flex_1()
                    .min_w_0()
                    .mx(t.space_medium)
                    .overflow_hidden()
                    .text_ellipsis(),
            )
            .child(cell(
                t,
                format!("{:.1}%", process.cpu.unwrap_or(0.)),
                CPU_WIDTH,
                sort == "cpu",
            ))
            .child(cell(
                t,
                process.memory.clone(),
                MEMORY_WIDTH,
                sort == "memory",
            ))
            .child(cell(t, process.disk.clone(), DISK_WIDTH, sort == "disk"))
            // Room for the button, so the columns don't move.
            .child(
                div()
                    .flex_none()
                    .w(px(END_WIDTH))
                    .mr(t.space_tiny)
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_end()
                    .when(shows_button, |el| el.child(end)),
            )
    }
}

impl MochiView for Page {
    fn new(value: &Value, _init: ViewInit, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let detail = cx.spawn(async move |this, cx| {
            loop {
                if this
                    .update(cx, |_, cx| {
                        cx.daemon().command(MODULE, "detail", Vec::<String>::new());
                    })
                    .is_err()
                {
                    break;
                }
                cx.background_executor().timer(DETAIL_EVERY).await;
            }
        });
        Self {
            state: payload(value),
            confirming: None,
            ending: HashMap::new(),
            hovered: None,
            _detail: detail,
            confirm_timer: None,
            ticking: None,
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.state = payload(value);
        self.forget_gone();
        cx.notify();
    }
}

impl Render for Page {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = Instant::now();
        let rows: Vec<_> = self
            .state
            .processes
            .iter()
            .enumerate()
            .map(|(index, process)| self.process_row(index, process, now, cx).into_any_element())
            .collect();
        let t = cx.theme();
        let state = &self.state;
        let memory = state.memory.clone().unwrap_or_default();
        let readings = div()
            .w_full()
            .flex()
            .gap(t.space_small)
            .child(meter(
                t,
                Meter {
                    id: "cpu",
                    icon: "chip",
                    title: "CPU",
                    value: percent(state.cpu.as_ref().and_then(|cpu| cpu.usage)),
                    detail: cpu_detail(state),
                    speeds: None,
                    values: state
                        .cpu
                        .as_ref()
                        .map(|c| c.history.clone())
                        .unwrap_or_default(),
                    others: Vec::new(),
                    hot: state.hot("CPU"),
                },
            ))
            .child(meter(
                t,
                Meter {
                    id: "memory",
                    icon: "memory",
                    title: "Memory",
                    value: percent(memory.percent),
                    detail: state
                        .memory
                        .as_ref()
                        .map_or_else(String::new, |m| of(&m.used, &m.total)),
                    speeds: None,
                    values: memory.history.clone(),
                    others: Vec::new(),
                    hot: state.hot("Memory"),
                },
            ))
            .when_some(state.gpu.as_ref(), |el, gpu| {
                el.child(meter(
                    t,
                    Meter {
                        id: "gpu",
                        icon: "gpu",
                        title: "GPU",
                        value: percent(gpu.usage),
                        detail: gpu_detail(gpu),
                        speeds: None,
                        values: gpu.history.clone(),
                        others: Vec::new(),
                        hot: state.hot("GPU"),
                    },
                ))
            });
        let disk = state.disk.clone().unwrap_or_default();
        let network = state.network.clone().unwrap_or_default();
        let flows = div()
            .w_full()
            .flex()
            .gap(t.space_small)
            .child(meter(
                t,
                Meter {
                    id: "disk",
                    icon: "disk",
                    title: "Disk",
                    value: String::new(),
                    detail: String::new(),
                    speeds: Some([("Read", disk.read), ("Write", disk.written)]),
                    values: disk.in_history,
                    others: disk.out_history,
                    hot: false,
                },
            ))
            .child(meter(
                t,
                Meter {
                    id: "network",
                    icon: "ethernet",
                    title: "Network",
                    value: String::new(),
                    detail: String::new(),
                    speeds: Some([("Download", network.read), ("Upload", network.written)]),
                    values: network.in_history,
                    others: network.out_history,
                    hot: false,
                },
            ));
        let sort = state.sort.clone().unwrap_or_else(|| "cpu".into());
        let sorter = segmented(
            "sort",
            vec![
                SegmentOption::new("cpu", "CPU"),
                SegmentOption::new("memory", "Memory"),
                SegmentOption::new("disk", "Disk"),
            ],
            sort,
        )
        .w(px(SORTER_WIDTH))
        .h(px(SORTER_HEIGHT))
        .flex_none()
        .on_pick(|value, _, cx: &mut App| {
            cx.daemon().command(MODULE, "sort", [value]);
        });
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(t.space_small)
            .child(readings)
            .child(flows)
            .when_some(swap_line(state), |el, line| {
                el.child(caption(t, line).text_color(t.muted))
            })
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(section_label("Busiest processes", cx))
                    .child(sorter),
            )
            .when(state.processes.is_empty(), |el| {
                el.child(t.text("Measuring…").text_color(t.muted))
            })
            .children(rows)
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Page>(MODULE, "Page");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widget::tests::{published, tour};

    #[test]
    fn the_tour_page_reads_its_details() {
        let state: State = payload(&tour());
        assert_eq!(cpu_detail(&state), "16 threads · 58 °C");
        assert_eq!(
            gpu_detail(state.gpu.as_ref().expect("a GPU")),
            "1.2 of 8.0 GB · 49 °C"
        );
        assert_eq!(
            swap_line(&state).as_deref(),
            Some("Swap 0 B of 8.0 GB · RTX 3070")
        );
        assert_eq!(state.processes[1].name, "spotify");
        assert_eq!(
            format!("{:.1}%", state.processes[1].cpu.unwrap_or(0.)),
            "3.1%"
        );
    }

    #[test]
    fn no_swap_no_line() {
        let state: State = payload(&published());
        assert_eq!(swap_line(&state), None);
        assert_eq!(cpu_detail(&state), "8 threads");
    }

    #[test]
    fn end_asks_then_ends_then_offers_force() {
        let now = Instant::now();
        assert_eq!(stage(7, None, None, now), Stage::End);
        assert_eq!(stage(7, None, Some(7), now), Stage::Confirm);
        assert_eq!(stage(7, None, Some(8), now), Stage::End);
        assert_eq!(stage(7, Some(now), None, now), Stage::Ending);
        let later = now + FORCE_AFTER;
        assert_eq!(stage(7, Some(now), None, later), Stage::Force);
    }
}
