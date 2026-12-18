//! `Mixer.qml`: the mixer, for the control center page and the island. The
//! output and the input, each with a list of devices to switch to, then
//! every app playing sound, one row per app with its streams inside, and the
//! apps recording while any does. Every slider has a peak meter while the
//! mixer shows. The width comes from the parent.
//!
//! A helper component of `Page` and `Panel`, not a view the daemon names:
//! an entity they build and hand the payload to. Its stem is in
//! `COMPONENTS`.

pub(crate) mod model;

use std::collections::HashSet;
use std::hash::{BuildHasher as _, RandomState};
use std::time::Duration;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Context, IntoElement, ParentElement as _, Render, SharedString, Styled as _,
    Task, Window, div, px,
};
use mochi_ui_kit::list_row::list_row;
use mochi_ui_kit::scroll::scroll_area;
use mochi_ui_kit::small::section_label;
use mochi_ui_kit::{ActiveTheme as _, Daemon, DaemonExt as _, Value, payload};

use self::model::{App as AppRow, Device, Levels};
use crate::volume::{ROW_HEIGHT, VolumeRow, volume};

// design: Mixer.qml's device and output rows are 40 pixels tall, with 22
// pixel icons
const CHOICE_HEIGHT: f32 = 40.;
const CHOICE_ICON: f32 = 22.;
// design: Mixer.qml indents an app's streams by 24 pixels
const INDENT: f32 = 24.;
// design: Mixer.qml's section labels after the first sit 8 pixels lower,
// the "No output" lines have 6 pixels above and below
const SECTION_GAP: f32 = 8.;
const EMPTY_PADDING: f32 = 6.;
// design: Mixer.qml's section column spacing
const SECTION_SPACING: f32 = 2.;

/// What a click in the mixer does, for the rows' handlers.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Action {
    /// Opens or closes the list of devices of `output` or `input`.
    Choose(&'static str),
    /// Opens or closes an app's (or recorder's) streams, by name.
    Open(String),
    /// Opens or closes the outputs to move `app:<name>` or `stream:<id>` to.
    Route(String),
}

pub(crate) struct Mixer {
    payload: model::Mixer,
    /// Up to this many apps show; more scroll.
    app_rows: usize,
    /// Which device list is open: "output", "input" or "".
    choosing: &'static str,
    /// The apps showing their streams, by name.
    opened: HashSet<String>,
    /// Whose list of outputs is open: app:<name>, stream:<id> or "".
    routing: String,
    /// The meters' levels, from the module's live values. None until the
    /// first come.
    levels: Option<Levels>,
    /// Names this mixer to the module, which runs the meters while any
    /// view asks for them.
    viewer: String,
    /// The slider being dragged and where the pointer has it.
    held: Option<(String, f32)>,
    /// Dragging sends a level at most every 50 ms; letting go sends the last.
    pending: Option<(String, i64)>,
    throttle: Option<Task<()>>,
    /// Asks for the meters again every 4 seconds: each ask lasts 10.
    _ask: Task<()>,
}

/// `mixer-` and a random name, as `Math.random().toString(36)` gives.
fn viewer_name() -> String {
    let mut n = RandomState::new().hash_one(std::time::SystemTime::now());
    let mut name = String::new();
    while n > 0 && name.len() < 11 {
        let digit = (n % 36) as u32;
        name.push(char::from_digit(digit, 36).unwrap_or('0'));
        n /= 36;
    }
    format!("mixer-{name}")
}

/// The output symbol for a device's volume.
pub(crate) fn level_symbol(device: &Device) -> &'static str {
    match device.volume {
        _ if device.muted || device.volume == 0. => "volume-muted",
        v if v < 34. => "volume-1",
        v if v < 67. => "volume-2",
        _ => "volume-3",
    }
}

/// The icon of the output an app plays through, for its button; none when
/// there's nowhere else to move it.
pub(crate) fn route_icon(outputs: &[Device], output: Option<&str>) -> String {
    if outputs.len() < 2 {
        return String::new();
    }
    outputs
        .iter()
        .find(|device| Some(device.name.as_str()) == output)
        .and_then(|device| device.icon.clone())
        .unwrap_or_else(|| "speakers".into())
}

/// `n streams`, or the app's one title.
fn subtitle(app: &AppRow) -> String {
    if app.streams.len() > 1 {
        format!("{} streams", app.streams.len())
    } else {
        app.title.clone().unwrap_or_default()
    }
}

impl Mixer {
    pub(crate) fn new(value: &Value, app_rows: usize, cx: &mut Context<Self>) -> Self {
        let viewer = viewer_name();
        cx.daemon().command("audio", "meters", [viewer.as_str(), "on"]);
        Daemon::on_live("audio", cx, |mixer: &mut Self, value, cx| {
            mixer.levels = Some(payload(value));
            cx.notify();
        });
        cx.on_release(|mixer: &mut Self, cx: &mut App| {
            cx.daemon()
                .command("audio", "meters", [mixer.viewer.as_str(), "off"]);
        })
        .detach();
        let ask = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(4000))
                    .await;
                let asked = this.update(cx, |mixer, cx| {
                    cx.daemon()
                        .command("audio", "meters", [mixer.viewer.as_str(), "on"]);
                });
                if asked.is_err() {
                    break;
                }
            }
        });
        Self {
            payload: payload(value),
            app_rows,
            choosing: "",
            opened: HashSet::new(),
            routing: String::new(),
            levels: None,
            viewer,
            held: None,
            pending: None,
            throttle: None,
            _ask: ask,
        }
    }

    pub(crate) fn set_payload(&mut self, value: &Value, cx: &mut Context<Self>) {
        self.payload = payload(value);
        cx.notify();
    }

    pub(crate) fn act(&mut self, action: &Action, cx: &mut Context<Self>) {
        match action {
            Action::Choose(kind) => {
                self.choosing = if self.choosing == *kind { "" } else { kind };
            }
            Action::Open(app) => {
                if !self.opened.remove(app) {
                    self.opened.insert(app.clone());
                }
            }
            Action::Route(key) => {
                if self.routing == *key {
                    self.routing.clear();
                } else {
                    self.routing = key.clone();
                }
            }
        }
        cx.notify();
    }

    fn send(target: &str, level: i64, cx: &App) {
        cx.daemon()
            .command("audio", "volume", [target, &level.to_string()]);
    }

    pub(crate) fn moved(&mut self, target: &str, value: f32, cx: &mut Context<Self>) {
        let level = (f64::from(value) * self.payload.max_volume()).round() as i64;
        self.held = Some((target.to_owned(), value));
        self.pending = Some((target.to_owned(), level));
        if self.throttle.is_none() {
            self.throttle = Some(cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
                let _ = this.update(cx, |mixer, cx| {
                    mixer.throttle = None;
                    if let Some((target, level)) = mixer.pending.take() {
                        Self::send(&target, level, cx);
                    }
                });
            }));
        }
        cx.notify();
    }

    pub(crate) fn released(&mut self, target: &str, value: f32, cx: &mut Context<Self>) {
        self.throttle = None;
        self.pending = None;
        self.held = None;
        let level = (f64::from(value) * self.payload.max_volume()).round() as i64;
        Self::send(target, level, cx);
        cx.notify();
    }

    fn held_for(&self, target: &str) -> Option<f32> {
        self.held
            .as_ref()
            .filter(|(held, _)| held == target)
            .map(|(_, value)| *value)
    }

    fn level(&self, f: impl FnOnce(&Levels) -> f32) -> f32 {
        self.levels.as_ref().map_or(-1., f)
    }

    fn row(&self, row: VolumeRow, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let held = self.held_for(&row.target);
        volume(row, held, window, cx)
    }

    /// A row to pick a device or an output: `command` with `[name]` or
    /// `[target, name]`.
    fn choice(
        key: String,
        device: &Device,
        selected: bool,
        args: Vec<String>,
        command: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        list_row(SharedString::from(key))
            .w_full()
            .h(px(CHOICE_HEIGHT))
            .flex_none()
            .flat(true)
            .marker(true)
            .selected(selected)
            .leading_size(CHOICE_ICON)
            .icon(device.icon.clone().unwrap_or_default())
            .title(device.description.clone().unwrap_or_default())
            .on_click(cx.listener(move |mixer, _, _, cx| {
                cx.daemon().command("audio", command, args.clone());
                if command == "move" {
                    mixer.routing.clear();
                } else {
                    mixer.choosing = "";
                }
                cx.notify();
            }))
            .into_any_element()
    }

    /// The outputs to move an app or one of its streams to, under its row.
    fn routes(
        &self,
        target: &str,
        key: &str,
        current: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        if self.routing != key {
            return Vec::new();
        }
        self.payload
            .outputs
            .iter()
            .map(|device| {
                Self::choice(
                    format!("{key}-to-{}", device.name),
                    device,
                    Some(device.name.as_str()) == current,
                    vec![target.to_owned(), device.name.clone()],
                    "move",
                    cx,
                )
            })
            .collect()
    }

    /// The output or the input, with its devices to choose from.
    fn section(&self, output: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = cx.theme().clone();
        let (kind, label, device, devices) = if output {
            (
                "output",
                "Output",
                self.payload.output.as_ref(),
                &self.payload.outputs,
            )
        } else {
            (
                "input",
                "Input",
                self.payload.input.as_ref(),
                &self.payload.inputs,
            )
        };
        let max = self.payload.max_volume();
        let mut column = div()
            .flex()
            .flex_col()
            .flex_none()
            .w_full()
            .gap(px(SECTION_SPACING))
            .child(
                div()
                    .when(!output, |d| d.pt(px(SECTION_GAP)))
                    .child(section_label(label, cx)),
            );
        match device {
            None => {
                column = column.child(
                    t.text(if output { "No output" } else { "No microphone" })
                        .py(px(EMPTY_PADDING))
                        .text_color(t.muted),
                );
            }
            Some(device) => {
                let row = VolumeRow {
                    key: kind.into(),
                    target: kind.into(),
                    title: device.description.clone().unwrap_or_default(),
                    symbol: if output {
                        level_symbol(device).into()
                    } else {
                        "mic".into()
                    },
                    muted_symbol: if output { "volume-muted" } else { "mic-muted" }.into(),
                    volume: device.volume,
                    muted: device.muted,
                    max_volume: max,
                    choose: (devices.len() > 1).then_some(Action::Choose(kind)),
                    choosing: self.choosing == kind,
                    level: self.level(|l| if output { l.output } else { l.input }),
                    ..VolumeRow::default()
                };
                column = column.child(self.row(row, window, cx));
            }
        }
        if self.choosing == kind {
            let rows: Vec<AnyElement> = devices
                .iter()
                .map(|choice| {
                    Self::choice(
                        format!("{kind}-{}", choice.name),
                        choice,
                        choice.default,
                        vec![choice.name.clone()],
                        kind,
                        cx,
                    )
                })
                .collect();
            column = column.children(rows);
        }
        column.into_any_element()
    }

    /// An app playing: its row, its outputs, and its streams when open.
    fn app(&self, app: &AppRow, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let max = self.payload.max_volume();
        let outputs = &self.payload.outputs;
        let name = app.name.clone().unwrap_or_default();
        let open = app.streams.len() > 1 && self.opened.contains(&app.id);
        let route_key = format!("app:{}", app.id);
        let row = VolumeRow {
            key: format!("app-{}", app.id).into(),
            target: app.id.clone(),
            title: name.clone(),
            subtitle: subtitle(app),
            app_icon: app.icon.clone().unwrap_or_else(|| app.id.to_lowercase()),
            volume: app.volume,
            muted: app.muted,
            max_volume: max,
            choose: (app.streams.len() > 1).then(|| Action::Open(app.id.clone())),
            choosing: open,
            route_icon: route_icon(outputs, app.output.as_deref()),
            route: Some(Action::Route(route_key.clone())),
            routing: self.routing == route_key,
            level: self.level(|l| l.apps.get(&app.id).copied().unwrap_or(0.)),
            dimmed: !app.playing.unwrap_or(true),
            ..VolumeRow::default()
        };
        let mut group = div()
            .flex()
            .flex_col()
            .flex_none()
            .w_full()
            .child(self.row(row, window, cx))
            .children(self.routes(&app.id, &route_key, app.output.as_deref(), cx));
        if open {
            for stream in &app.streams {
                let key = format!("stream:{}", stream.id);
                let title = match stream.title.as_deref() {
                    Some(title) if !title.is_empty() => title.to_owned(),
                    _ => name.clone(),
                };
                let row = VolumeRow {
                    key: format!("stream-{}", stream.id).into(),
                    target: stream.id.clone(),
                    title,
                    symbol: "music".into(),
                    muted_symbol: "volume-muted".into(),
                    volume: stream.volume,
                    muted: stream.muted,
                    max_volume: max,
                    route_icon: route_icon(outputs, stream.output.as_deref()),
                    route: Some(Action::Route(key.clone())),
                    routing: self.routing == key,
                    level: self.level(|l| l.streams.get(&stream.id).copied().unwrap_or(0.)),
                    dimmed: !stream.playing.unwrap_or(true),
                    ..VolumeRow::default()
                };
                group = group.child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_none()
                        .pl(px(INDENT))
                        .child(self.row(row, window, cx))
                        .children(self.routes(&stream.id, &key, stream.output.as_deref(), cx)),
                );
            }
        }
        group.into_any_element()
    }

    /// How tall an app's group is, for the list's height.
    fn app_height(&self, app: &AppRow) -> f32 {
        let routes = |key: &str| {
            if self.routing == key {
                self.payload.outputs.len() as f32 * CHOICE_HEIGHT
            } else {
                0.
            }
        };
        let mut height = ROW_HEIGHT + routes(&format!("app:{}", app.id));
        if app.streams.len() > 1 && self.opened.contains(&app.id) {
            for stream in &app.streams {
                height += ROW_HEIGHT + routes(&format!("stream:{}", stream.id));
            }
        }
        height
    }

    /// An app recording, with its streams when open; no outputs to move it
    /// to. Its meters show what the input hears at its volume.
    fn recorder(&self, app: &AppRow, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let max = self.payload.max_volume();
        let name = app.name.clone().unwrap_or_default();
        let target = app.target.clone().unwrap_or_default();
        let open = app.streams.len() > 1 && self.opened.contains(&target);
        let row = VolumeRow {
            key: format!("recorder-{}", app.id).into(),
            target: target.clone(),
            title: name.clone(),
            subtitle: subtitle(app),
            app_icon: app.icon.clone().unwrap_or_else(|| name.to_lowercase()),
            symbol: "mic".into(),
            muted_symbol: "mic-muted".into(),
            volume: app.volume,
            muted: app.muted,
            max_volume: max,
            choose: (app.streams.len() > 1).then(|| Action::Open(target.clone())),
            choosing: open,
            level: self.level(|l| l.recording.apps.get(&app.id).copied().unwrap_or(0.)),
            dimmed: !app.recording.unwrap_or(true),
            ..VolumeRow::default()
        };
        let mut group = div()
            .flex()
            .flex_col()
            .flex_none()
            .w_full()
            .child(self.row(row, window, cx));
        if open {
            for stream in &app.streams {
                let title = match stream.title.as_deref() {
                    Some(title) if !title.is_empty() => title.to_owned(),
                    _ => name.clone(),
                };
                let row = VolumeRow {
                    key: format!("take-{}", stream.id).into(),
                    target: stream.target.clone().unwrap_or_default(),
                    title,
                    symbol: "mic".into(),
                    muted_symbol: "mic-muted".into(),
                    volume: stream.volume,
                    muted: stream.muted,
                    max_volume: max,
                    level: self.level(|l| {
                        l.recording
                            .streams
                            .get(&stream.id)
                            .copied()
                            .unwrap_or(0.)
                    }),
                    dimmed: !stream.recording.unwrap_or(true),
                    ..VolumeRow::default()
                };
                group = group.child(
                    div()
                        .flex_none()
                        .pl(px(INDENT))
                        .child(self.row(row, window, cx)),
                );
            }
        }
        group.into_any_element()
    }
}

impl Render for Mixer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let root = div().flex().flex_col().w_full().gap(t.space_small);
        if !self.payload.connected {
            return root.child(
                t.text("Can't reach the audio server")
                    .w_full()
                    .py(t.space_medium)
                    .text_center()
                    .text_color(t.muted),
            );
        }
        let sections = [
            self.section(true, window, cx),
            self.section(false, window, cx),
        ];
        let apps = self.payload.apps.clone();
        let recorders = self.payload.recorders.clone();
        let mut root = root.children(sections).child(
            div()
                .pt(px(SECTION_GAP))
                .child(section_label("Apps", cx)),
        );
        if apps.is_empty() {
            root = root.child(
                t.text("No app is playing sound")
                    .py(px(EMPTY_PADDING))
                    .text_color(t.muted),
            );
        } else {
            let content: f32 = apps.iter().map(|app| self.app_height(app)).sum();
            let height = content.min(self.app_rows as f32 * ROW_HEIGHT);
            let rows: Vec<AnyElement> = apps
                .iter()
                .map(|app| self.app(app, window, cx))
                .collect();
            root = root.child(
                scroll_area("apps")
                    .w_full()
                    .flex_none()
                    .h(px(height))
                    .children(rows),
            );
        }
        if !recorders.is_empty() {
            root = root.child(
                div()
                    .pt(px(SECTION_GAP))
                    .child(section_label("Recording", cx)),
            );
            let rows: Vec<AnyElement> = recorders
                .iter()
                .map(|app| self.recorder(app, window, cx))
                .collect();
            root = root.children(rows);
        }
        root
    }
}

/// A component, not a view: nothing to register.
pub(crate) fn register(_reg: &mut mochi_ui_kit::Registry) {}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(name: &str, icon: Option<&str>) -> Device {
        Device {
            name: name.into(),
            icon: icon.map(Into::into),
            ..Device::default()
        }
    }

    #[test]
    fn the_output_symbol_follows_the_volume() {
        let at = |volume, muted| Device {
            volume,
            muted,
            ..Device::default()
        };
        assert_eq!(level_symbol(&at(0., false)), "volume-muted");
        assert_eq!(level_symbol(&at(33., false)), "volume-1");
        assert_eq!(level_symbol(&at(34., false)), "volume-2");
        assert_eq!(level_symbol(&at(67., false)), "volume-3");
        assert_eq!(level_symbol(&at(80., true)), "volume-muted");
    }

    #[test]
    fn route_icons_need_two_outputs() {
        let one = [device("out", Some("headset"))];
        assert_eq!(route_icon(&one, Some("out")), "");
        let two = [device("out", Some("headset")), device("speakers", None)];
        assert_eq!(route_icon(&two, Some("out")), "headset");
        assert_eq!(route_icon(&two, Some("speakers")), "speakers");
        assert_eq!(route_icon(&two, None), "speakers");
    }

    #[test]
    fn viewers_have_a_random_name() {
        let a = viewer_name();
        assert!(a.starts_with("mixer-") && a.len() > 6);
        assert_ne!(a, viewer_name());
    }
}
