//! `Widget.qml`: the performance widget, the readings with their last two
//! minutes as graphs, stacked, sharing the widget's height. A setting for
//! each graph turns it on or off: CPU, memory and GPU show unless set, disk
//! and network only when set. A reading over its critical level turns red.
//!
//! Also what the module's other views share: the state the module
//! publishes, `hot`, the "Waiting for readings" line, the GPU's keep-alive
//! and a probe for the size a widget is given.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    App, Context, EntityId, Hsla, IntoElement, ParentElement as _, Pixels, Render, Size,
    Styled as _, Task, Window, canvas, div, prelude::FluentBuilder as _,
};
use mochi_ui_kit::rolling_text::{rolling_text, tabular};
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{
    ActiveTheme as _, Daemon, DaemonExt as _, MochiView, Registry, Theme, Value, ViewInit,
    WindowInfo, payload,
};
use serde::{Deserialize, Deserializer};

use crate::MODULE;
use crate::graph::{SPEED_FLOOR, graph};

// ---------------------------------------------------------------------------
// The module's state, as `publish` in `modules/performance/src/lib.rs` sends
// it. Numbers are `f64` and text may be null, as in QML's `?? ""`.

/// A string that may be null.
pub(crate) fn text<'de, D: Deserializer<'de>>(de: D) -> Result<String, D::Error> {
    Ok(Option::<String>::deserialize(de)?.unwrap_or_default())
}

/// A list that may be null.
pub(crate) fn list<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    de: D,
) -> Result<Vec<T>, D::Error> {
    Ok(Option::<Vec<T>>::deserialize(de)?.unwrap_or_default())
}

#[derive(Debug, Default, Clone, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Cpu {
    pub usage: Option<f64>,
    pub cores: Option<f64>,
    pub temperature: Option<f64>,
    #[serde(deserialize_with = "list")]
    pub history: Vec<f64>,
}

#[derive(Debug, Default, Clone, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Memory {
    pub percent: Option<f64>,
    #[serde(deserialize_with = "text")]
    pub used: String,
    #[serde(deserialize_with = "text")]
    pub total: String,
    #[serde(deserialize_with = "text")]
    pub swap_used: String,
    #[serde(deserialize_with = "text")]
    pub swap_total: String,
    #[serde(deserialize_with = "list")]
    pub history: Vec<f64>,
}

#[derive(Debug, Default, Clone, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Gpu {
    #[serde(deserialize_with = "text")]
    pub name: String,
    pub usage: Option<f64>,
    /// In MiB.
    pub memory_used: Option<f64>,
    pub memory_total: Option<f64>,
    pub temperature: Option<f64>,
    #[serde(deserialize_with = "list")]
    pub history: Vec<f64>,
}

/// A disk's or a card's two speeds: `in` read or received, `out` written or
/// sent, with their histories in bytes a second.
#[derive(Debug, Default, Clone, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Flow {
    #[serde(rename = "in", deserialize_with = "text")]
    pub read: String,
    #[serde(rename = "out", deserialize_with = "text")]
    pub written: String,
    #[serde(deserialize_with = "list")]
    pub in_history: Vec<f64>,
    #[serde(deserialize_with = "list")]
    pub out_history: Vec<f64>,
}

/// How full the home directory's filesystem is.
#[derive(Debug, Default, Clone, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Storage {
    pub percent: Option<f64>,
    #[serde(deserialize_with = "text")]
    pub used: String,
    #[serde(deserialize_with = "text")]
    pub total: String,
}

/// What the computer is, read once.
#[derive(Debug, Default, Clone, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct System {
    pub os: Option<String>,
    pub kernel: Option<String>,
    pub cpu: Option<String>,
    pub cores: Option<f64>,
    pub compositor: Option<String>,
    pub mochi: Option<String>,
    /// Seconds since the epoch.
    pub booted: Option<f64>,
}

#[derive(Debug, Default, Clone, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Process {
    pub pid: Option<i64>,
    #[serde(deserialize_with = "text")]
    pub name: String,
    pub cpu: Option<f64>,
    #[serde(deserialize_with = "text")]
    pub memory: String,
    #[serde(deserialize_with = "text")]
    pub disk: String,
    pub own: Option<bool>,
}

/// A reading over its critical level.
#[derive(Debug, Default, Clone, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Critical {
    #[serde(deserialize_with = "text")]
    pub icon: String,
    #[serde(deserialize_with = "text")]
    pub label: String,
    #[serde(deserialize_with = "text")]
    pub value: String,
}

#[derive(Debug, Default, Clone, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct State {
    pub cpu: Option<Cpu>,
    pub memory: Option<Memory>,
    pub gpu: Option<Gpu>,
    pub disk: Option<Flow>,
    pub storage: Option<Storage>,
    pub system: Option<System>,
    pub network: Option<Flow>,
    pub sort: Option<String>,
    #[serde(deserialize_with = "list")]
    pub processes: Vec<Process>,
    #[serde(deserialize_with = "list")]
    pub critical: Vec<Critical>,
    pub wavy: Option<bool>,
}

impl State {
    /// Whether the reading named `label` is over its critical level.
    pub(crate) fn hot(&self, label: &str) -> bool {
        self.critical.iter().any(|entry| entry.label == label)
    }
}

/// What a widget is handed: the module's state, or null before its first
/// reading, with the widget's own `settings` beside it. QML's Frame sets
/// `payload` and `settings` apart; here the widgets host puts `settings`
/// (and `instance`, `variant`) into the payload object. See
/// `docs/gpui-port/requests/U7.md`.
#[derive(Debug, Default, Clone, PartialEq)]
pub(crate) struct WidgetPayload {
    /// None while QML's `payload === null`.
    pub state: Option<State>,
    pub settings: serde_json::Map<String, Value>,
}

/// The keys the host adds beside the module's state.
const HOST_KEYS: [&str; 3] = ["settings", "instance", "variant"];

pub(crate) fn widget_payload(value: &Value) -> WidgetPayload {
    let settings = value
        .get("settings")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let readings = value
        .as_object()
        .is_some_and(|object| object.keys().any(|key| !HOST_KEYS.contains(&key.as_str())));
    WidgetPayload {
        state: readings.then(|| payload(value)),
        settings,
    }
}

/// `"23%"`: a number as QML's template strings print it.
pub(crate) fn percent(value: Option<f64>) -> String {
    format!("{}%", value.unwrap_or(0.))
}

/// `"58 °C"`, or nothing without a reading.
pub(crate) fn degrees(value: Option<f64>) -> String {
    value.map(|value| format!("{value} °C")).unwrap_or_default()
}

/// "12.8 GB of 31.2 GB".
pub(crate) fn of(used: &str, total: &str) -> String {
    format!("{used} of {total}")
}

/// The line a widget shows before the first reading, in its middle.
pub(crate) fn waiting(t: &Theme) -> impl IntoElement {
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .child(t.text("Waiting for readings").text_color(t.muted))
}

/// QML's `Text` at `Theme.textCaption`.
pub(crate) fn caption(t: &Theme, content: impl Into<gpui::SharedString>) -> gpui::Div {
    t.text(content).text_size(t.text_caption)
}

/// How long nvidia-smi keeps running after a view asks for it.
const GPU_EVERY: Duration = Duration::from_secs(20);

/// nvidia-smi runs only while a view shows the GPU: says so every 20
/// seconds, and at once, while `wants` and the view can be seen (QML's
/// `Timer` with `triggeredOnStart`, bound to `Daemon.shows`).
pub(crate) fn gpu_keepalive<V: 'static>(
    window: WindowInfo,
    wants: fn(&V) -> bool,
    cx: &mut Context<V>,
) -> Task<()> {
    cx.spawn(async move |this, cx| {
        let mut last: Option<Instant> = None;
        loop {
            let Ok(running) = this.update(cx, |view, cx| wants(view) && cx.daemon().shows(&window))
            else {
                break;
            };
            if !running {
                last = None;
            } else if last.is_none_or(|at| at.elapsed() >= GPU_EVERY) {
                last = Some(Instant::now());
                let _ = this.update(cx, |_, cx| {
                    cx.daemon().command(MODULE, "gpu", Vec::<String>::new());
                });
            }
            cx.background_executor()
                .timer(Duration::from_millis(500))
                .await;
        }
    })
}

/// The size a widget is given, which its layout reads like QML's `width`
/// and `height`. A probe inside the widget measures it while painting and
/// redraws the view when it changes.
#[derive(Debug, Clone, Default)]
pub(crate) struct Measure(Rc<Cell<Size<Pixels>>>);

impl Measure {
    pub(crate) fn size(&self) -> Size<Pixels> {
        self.0.get()
    }

    /// Put inside the widget's `relative` root.
    pub(crate) fn probe(&self, view: EntityId) -> impl IntoElement {
        let cell = self.0.clone();
        canvas(
            move |bounds, _, cx: &mut App| {
                if cell.get() != bounds.size {
                    cell.set(bounds.size);
                    cx.notify(view);
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
        .size_full()
    }
}

// ---------------------------------------------------------------------------
// The widget.

/// One graph: its reading, or two speeds for the disk and the network.
#[derive(Debug, Clone, PartialEq)]
struct Row {
    key: &'static str,
    icon: &'static str,
    label: &'static str,
    value: String,
    detail: String,
    speeds: Option<[(&'static str, String); 2]>,
    values: Vec<f64>,
    others: Vec<f64>,
}

/// Whether the graph `key` shows, by the widget's settings.
fn shown(settings: &serde_json::Map<String, Value>, key: &str) -> bool {
    // Before these settings, `reading` picked one graph, or "all".
    let reading = settings
        .get("reading")
        .and_then(Value::as_str)
        .unwrap_or("all");
    if reading != "all" {
        return key == reading;
    }
    settings
        .get(key)
        .and_then(Value::as_bool)
        .unwrap_or(key != "disk" && key != "network")
}

fn rows(payload: &WidgetPayload) -> Vec<Row> {
    let empty = State::default();
    let state = payload.state.as_ref().unwrap_or(&empty);
    let cpu = state.cpu.clone().unwrap_or_default();
    let memory = state.memory.as_ref();
    let gpu = state.gpu.clone().unwrap_or_default();
    let disk = state.disk.clone().unwrap_or_default();
    let network = state.network.clone().unwrap_or_default();
    let all = [
        Row {
            key: "cpu",
            icon: "chip",
            label: "CPU",
            value: percent(cpu.usage),
            detail: degrees(cpu.temperature),
            speeds: None,
            values: cpu.history,
            others: Vec::new(),
        },
        Row {
            key: "memory",
            icon: "memory",
            label: "Memory",
            value: percent(memory.and_then(|memory| memory.percent)),
            detail: memory.map_or_else(String::new, |memory| of(&memory.used, &memory.total)),
            speeds: None,
            values: memory
                .map(|memory| memory.history.clone())
                .unwrap_or_default(),
            others: Vec::new(),
        },
        Row {
            key: "gpu",
            icon: "gpu",
            label: "GPU",
            value: percent(gpu.usage),
            detail: degrees(gpu.temperature),
            speeds: None,
            values: gpu.history,
            others: Vec::new(),
        },
        Row {
            key: "disk",
            icon: "disk",
            label: "Disk",
            value: String::new(),
            detail: String::new(),
            speeds: Some([("Read", disk.read), ("Write", disk.written)]),
            values: disk.in_history,
            others: disk.out_history,
        },
        Row {
            key: "network",
            icon: "ethernet",
            label: "Network",
            value: String::new(),
            detail: String::new(),
            speeds: Some([("Down", network.read), ("Up", network.written)]),
            values: network.in_history,
            others: network.out_history,
        },
    ];
    all.into_iter()
        .filter(|row| {
            shown(&payload.settings, row.key) && (row.key != "gpu" || state.gpu.is_some())
        })
        .collect()
}

pub(crate) struct Widget {
    payload: WidgetPayload,
    _gpu: Task<()>,
}

impl MochiView for Widget {
    fn new(value: &Value, init: ViewInit, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        Daemon::watch_session(cx);
        Self {
            payload: widget_payload(value),
            _gpu: gpu_keepalive(
                init.window,
                |this: &Self| shown(&this.payload.settings, "gpu"),
                cx,
            ),
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.payload = widget_payload(value);
        cx.notify();
    }
}

impl Render for Widget {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let Some(state) = &self.payload.state else {
            return div().relative().size_full().child(waiting(t));
        };
        let rows = rows(&self.payload);
        div().relative().size_full().child(
            div()
                .size_full()
                .flex()
                .flex_col()
                .gap(t.space_small)
                .children(rows.into_iter().map(|row| {
                    let hot = state.hot(row.label);
                    graph_row(t, row, hot)
                })),
        )
    }
}

fn graph_row(t: &Theme, row: Row, hot: bool) -> impl IntoElement {
    let tint = |hot: bool, rest: Hsla| if hot { t.danger } else { rest };
    let label = div()
        .flex()
        .items_center()
        .gap(t.space_small)
        .child(symbol(row.icon).size(13.).color(tint(hot, t.muted)))
        .child(
            caption(t, row.label)
                .text_color(t.muted)
                .font_weight(t.weight_title),
        )
        .when(row.speeds.is_none(), |el| {
            el.child(
                rolling_text(row.key, row.value.clone())
                    .color(tint(hot, t.foreground))
                    .size(f32::from(t.text_body))
                    .weight(t.weight_title),
            )
        });
    let trailing =
        match &row.speeds {
            None => div().child(caption(t, row.detail.clone()).text_color(t.muted)),
            // A disk's or network's two speeds, colored like their lines.
            Some(speeds) => div().flex().items_center().gap(t.space_small).children(
                speeds.iter().enumerate().map(|(index, (name, speed))| {
                    caption(t, format!("{name} {speed}"))
                        .text_color(if index == 0 { t.accent } else { t.success })
                        .font_weight(t.weight_title)
                        .font_features(tabular())
                }),
            ),
        };
    let floor = if row.speeds.is_some() {
        SPEED_FLOOR
    } else {
        0.
    };
    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .justify_between()
                .child(label)
                .child(trailing),
        )
        .child(
            div().flex_1().min_h_0().mt(t.space_tiny).w_full().child(
                graph(&row.values, tint(hot, t.accent), t.success)
                    .others(&row.others)
                    .floor(floor)
                    .into_canvas()
                    .size_full(),
            ),
        )
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Widget>(MODULE, "Widget");
}

#[cfg(test)]
pub(crate) mod tests {
    use serde_json::json;

    use super::*;

    /// The tour step's payload in `modules/performance/src/tour.rs`.
    pub(crate) fn tour() -> Value {
        json!({
            "cpu": {"usage": 23, "cores": 16, "temperature": 58,
                    "history": [10, 15, 23, 30, 18, 22, 25, 23]},
            "memory": {"percent": 41, "used": "12.8 GB", "total": "31.2 GB",
                       "swap_used": "0 B", "swap_total": "8.0 GB",
                       "history": [40, 41, 41, 42, 41]},
            "gpu": {"name": "RTX 3070", "usage": 12, "memory_used": 1200,
                    "memory_total": 8192, "temperature": 49,
                    "history": [10, 12, 9, 14, 12]},
            "disk": {"in": "1.2 MB/s", "out": "0 B/s",
                     "in_history": [0, 1, 3, 1, 0], "out_history": [0, 0, 1, 0, 0]},
            "network": {"in": "340 KB/s", "out": "20 KB/s",
                        "in_history": [1, 3, 2, 4, 3], "out_history": [0, 1, 0, 1, 0]},
            "sort": "cpu",
            "processes": [
                {"pid": 4242, "name": "firefox", "cpu": 12.5, "memory": "1.4 GB",
                 "disk": "0 B/s", "own": true},
                {"pid": 2121, "name": "spotify", "cpu": 3.1, "memory": "420 MB",
                 "disk": "0 B/s", "own": true}
            ],
            "critical": []
        })
    }

    /// What `publish` sends where the tour's payload has nothing: no GPU,
    /// a process with no disk reading, the storage, the system and a
    /// critical reading.
    pub(crate) fn published() -> Value {
        json!({
            "cpu": {"usage": 92.0, "cores": 8, "temperature": null, "history": [90.0, 92.0]},
            "memory": {"percent": 41.0, "used": "12.8 GB", "total": "31.2 GB",
                       "swap_used": "0 MB", "swap_total": "0 MB", "history": []},
            "gpu": null,
            "disk": {"in": "0 B/s", "out": "0 B/s", "in_history": [], "out_history": []},
            "storage": {"percent": 63.0, "used": "300 GB", "total": "476 GB"},
            "system": {"os": "NixOS 25.11", "kernel": "6.12.1", "cpu": "AMD Ryzen 7",
                       "cores": 16, "compositor": null, "mochi": "0.4.8",
                       "booted": 1_700_000_000u64},
            "network": {"in": "0 B/s", "out": "0 B/s", "in_history": [], "out_history": []},
            "sort": "memory",
            "processes": [{"pid": 1, "name": "init", "cpu": 0.0, "memory": "10 MB",
                           "disk": null, "own": false}],
            "critical": [{"icon": "chip", "label": "CPU", "value": "92%"}],
            "wavy": false
        })
    }

    #[test]
    fn the_tour_payload_parses() {
        let parsed = widget_payload(&tour());
        let state = parsed.state.expect("readings");
        assert_eq!(state.cpu.as_ref().and_then(|cpu| cpu.usage), Some(23.));
        assert_eq!(
            state.gpu.as_ref().map(|gpu| gpu.name.as_str()),
            Some("RTX 3070")
        );
        assert_eq!(
            state.disk.as_ref().map(|disk| disk.read.as_str()),
            Some("1.2 MB/s")
        );
        assert_eq!(state.processes.len(), 2);
        assert_eq!(state.processes[0].pid, Some(4242));
        assert_eq!(state.sort.as_deref(), Some("cpu"));
    }

    #[test]
    fn the_published_state_parses() {
        let state = widget_payload(&published()).state.expect("readings");
        assert!(state.gpu.is_none());
        assert_eq!(state.processes[0].disk, "");
        assert_eq!(state.storage.as_ref().and_then(|s| s.percent), Some(63.));
        assert_eq!(state.system.as_ref().and_then(|s| s.booted), Some(1.7e9));
        assert!(state.hot("CPU"));
        assert!(!state.hot("Memory"));
        assert_eq!(state.wavy, Some(false));
    }

    #[test]
    fn nothing_yet_is_waiting() {
        assert!(widget_payload(&Value::Null).state.is_none());
        let only_settings = widget_payload(&json!({"settings": {"disk": true}}));
        assert!(only_settings.state.is_none());
        assert_eq!(only_settings.settings.get("disk"), Some(&json!(true)));
    }

    #[test]
    fn numbers_print_as_in_qml() {
        assert_eq!(percent(Some(23.)), "23%");
        assert_eq!(percent(None), "0%");
        assert_eq!(degrees(Some(58.)), "58 °C");
        assert_eq!(degrees(None), "");
    }

    #[test]
    fn settings_pick_the_graphs() {
        let keys = |value: Value| -> Vec<&'static str> {
            rows(&widget_payload(&value))
                .iter()
                .map(|row| row.key)
                .collect()
        };
        assert_eq!(keys(tour()), ["cpu", "memory", "gpu"]);
        let mut with = tour();
        with["settings"] = json!({"disk": true, "gpu": false});
        assert_eq!(keys(with), ["cpu", "memory", "disk"]);
        let mut one = tour();
        one["settings"] = json!({"reading": "network"});
        assert_eq!(keys(one), ["network"]);
        // No GPU, no GPU graph.
        assert_eq!(keys(published()), ["cpu", "memory"]);
    }
}
