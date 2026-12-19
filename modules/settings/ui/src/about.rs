//! `About.qml`: the About page. Which Mochi runs, the system and session
//! it runs in, and how the daemon and the processes it started are doing.
//! It's read when the page shows; Copy puts it on the clipboard as text
//! for a bug report, and the links open Mochi's pages in the browser.
//!
//! A helper component of the settings panel, not a view the daemon names.
//! The panel (U15) builds it when the About page shows, as QML's `Loader`:
//!
//! ```ignore
//! let about = cx.new(About::new);
//! ```
//!
//! Building it asks the daemon to read the page, as QML's
//! `Component.onCompleted` does.
// Until the merge with U15, nothing in this crate builds these components:
// the panel's page view does. Drop this then.
#![allow(dead_code)]

use std::time::Duration;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Context, Div, FocusHandle, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _, Task, Window, canvas,
    div, px,
};
use mochi_ui_kit::button::{Tone, action_button};
use mochi_ui_kit::shapes::{Outline, Stroke};
use mochi_ui_kit::small::section_label;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{ActiveTheme as _, Daemon, DaemonExt as _, Registry, Theme, Ticker, Value};

use crate::MODULE;
use crate::bento::js::{self, items, set, text, truthy};

/// How long Copy says "Copied".
const COPIED: Duration = Duration::from_millis(1600);
// design: About.qml's label column
const LABEL_WIDTH: f32 = 140.;

/// Material's `progress_activity`, turned `degrees`: three quarters of a
/// circle, drawn since a glyph can't turn. As the updater's page draws it.
pub(crate) fn spinner(size: f32, degrees: f32, color: gpui::Hsla) -> impl IntoElement {
    canvas(
        move |_, _, _| {
            let center = size / 2.;
            // design: the glyph's ring, 9 of 24 units out, 2 units thick
            let radius = size * 9. / 24.;
            let width = size * 2. / 24.;
            let at = |angle: f32| {
                let radians = (angle - 90.).to_radians();
                (
                    center + radius * radians.cos(),
                    center + radius * radians.sin(),
                )
            };
            let (x0, y0) = at(degrees);
            let (x1, y1) = at(degrees + 270.);
            let mut outline = Outline::new();
            outline.move_to(x0, y0).arc_to(radius, true, true, x1, y1);
            (outline, width)
        },
        move |bounds, (outline, width), window, _| {
            if let Some(path) = outline.stroke(bounds.origin, Stroke::round(width)) {
                window.paint_path(path, color);
            }
        },
    )
    .flex_none()
    .size(px(size))
}

/// The spinner's angle now, a turn per `Theme.duration(1000)`, with the
/// ticker running only while it turns.
pub(crate) fn spinner_degrees<V: 'static>(
    ticker: &mut Ticker,
    turning: bool,
    cx: &mut Context<V>,
) -> f32 {
    let turn_ms = cx.theme().duration(1000.).as_secs_f64() * 1000.;
    let turning = turning && turn_ms > 0.;
    ticker.set_running(turning, cx);
    if turning {
        ((ticker.now(cx) % turn_ms) / turn_ms * 360.) as f32
    } else {
        0.
    }
}

/// `size`: bytes in MiB, or GiB from 1024 MiB on; "" for no number.
pub(crate) fn size(bytes: &Value) -> String {
    let Some(bytes) = bytes.as_f64() else {
        return String::new();
    };
    let mib = bytes / (1024. * 1024.);
    if mib >= 1024. {
        format!("{:.1} GiB", mib / 1024.)
    } else {
        format!("{} MiB", js::show_number(mib.round()))
    }
}

/// `duration`: seconds as days and hours, hours and minutes, minutes, or
/// seconds; "" for no number.
pub(crate) fn duration(seconds: &Value) -> String {
    let Some(seconds) = seconds.as_f64() else {
        return String::new();
    };
    let hours = (seconds / 3600.).floor();
    let minutes = (seconds % 3600. / 60.).floor();
    if hours >= 24. {
        return format!(
            "{} d {} h",
            js::show_number((hours / 24.).floor()),
            js::show_number(hours % 24.)
        );
    }
    if hours > 0. {
        return format!(
            "{} h {} min",
            js::show_number(hours),
            js::show_number(minutes)
        );
    }
    if minutes > 0. {
        format!("{} min", js::show_number(minutes))
    } else {
        format!("{} s", js::show_number(seconds))
    }
}

/// One line of a group: a label, a value, and whether it says something
/// is wrong.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Line {
    pub(crate) label: String,
    pub(crate) value: String,
    pub(crate) danger: bool,
}

/// A group of lines under a title.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Group {
    pub(crate) title: &'static str,
    pub(crate) lines: Vec<Line>,
}

fn line(label: impl Into<String>, value: impl Into<String>, danger: bool) -> Line {
    Line {
        label: label.into(),
        value: value.into(),
        danger,
    }
}

/// A screen of the status: its name, or the text QML would show.
fn screen(output: &Value) -> String {
    match output {
        Value::String(name) => name.clone(),
        other => other["name"]
            .as_str()
            .map_or_else(|| js::show(Some(other)), str::to_owned),
    }
}

/// `groups`: the rows of each group, leaving out empty values.
pub(crate) fn groups(about: &Value) -> Vec<Group> {
    if about.is_null() {
        return Vec::new();
    }
    let mochi = &about["mochi"];
    let system = &about["system"];
    let session = &about["session"];
    let status = &about["status"];
    // Any release of the series Mochi pins works, like 0.3.x.
    let wanted = text(&mochi["quickshell_wanted"])
        .split('.')
        .take(2)
        .collect::<Vec<_>>()
        .join(".");
    let quickshell = mochi["quickshell"].as_str().unwrap_or("Not found");
    let running = items(&status["modules"]);
    let compositor = &status["compositor"];
    let outputs: Vec<String> = items(&compositor["outputs"]).iter().map(screen).collect();
    let build = if truthy(&mochi["revision"]) {
        format!(
            "{}, {}",
            js::show(mochi.get("build")),
            js::show(mochi.get("revision"))
        )
    } else {
        text(&mochi["build"]).to_owned()
    };
    let processor = if truthy(&system["cpu"]) {
        let cores = if truthy(&system["cores"]) {
            format!(", {} threads", js::show(system.get("cores")))
        } else {
            String::new()
        };
        format!("{}{cores}", js::show(system.get("cpu")))
    } else {
        String::new()
    };
    let shown = |key: &str, value: &Value| {
        if truthy(value) {
            format!("{key}{}", js::show(Some(value)))
        } else {
            String::new()
        }
    };
    let mut running_lines = vec![line(
        "mochid",
        format!(
            "pid {}, up {}, {}",
            js::show(mochi.get("pid")),
            duration(&mochi["uptime"]),
            size(&mochi["memory"])
        ),
        false,
    )];
    running_lines.extend(items(&about["processes"]).iter().map(|process| {
        line(
            js::show(process.get("name")),
            format!(
                "pid {}, {}",
                js::show(process.get("pid")),
                size(&process["memory"])
            ),
            false,
        )
    }));
    running_lines.push(line(
        "Modules",
        if running.is_empty() {
            String::new()
        } else {
            format!(
                "{}: {}",
                running.len(),
                running
                    .iter()
                    .map(|module| js::show(Some(module)))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        },
        false,
    ));
    running_lines.extend(items(&status["plugins"]).iter().map(|plugin| {
        let state = text(&plugin["state"]);
        line(
            js::show(plugin.get("id")),
            if truthy(&plugin["message"]) {
                format!("{state}: {}", js::show(plugin.get("message")))
            } else {
                state.to_owned()
            },
            state == "failed" || state == "missing",
        )
    }));
    let groups = vec![
        Group {
            title: "Mochi",
            lines: vec![
                line("Version", text(&mochi["version"]), false),
                line("Build", build, false),
                line("Quickshell", quickshell, !quickshell.contains(&wanted)),
                line(
                    "Protocol",
                    match mochi.get("api") {
                        Some(api) => format!("API {}", js::show(Some(api))),
                        None => String::new(),
                    },
                    false,
                ),
                line("Config", text(&mochi["config"]), false),
                line("Socket", text(&mochi["socket"]), false),
            ],
        },
        Group {
            title: "System",
            lines: vec![
                line("Distribution", text(&system["os"]), false),
                line("Kernel", shown("Linux ", &system["kernel"]), false),
                line("Architecture", text(&system["arch"]), false),
                line("Processor", processor, false),
                line("Memory", size(&system["memory"]), false),
            ],
        },
        Group {
            title: "Session",
            lines: vec![
                line("Desktop", text(&session["desktop"]), false),
                line("Session", text(&session["type"]), false),
                line("Compositor", text(&compositor["backend"]), false),
                line("Screens", outputs.join(", "), false),
                line(
                    "Workspaces",
                    match compositor.get("workspaces") {
                        Some(count) => js::show(Some(count)),
                        None => String::new(),
                    },
                    false,
                ),
                line(
                    "Interface",
                    if status.is_null() {
                        String::new()
                    } else if truthy(&status["ui_connected"]) {
                        "Connected".into()
                    } else {
                        "Not connected".into()
                    },
                    status["ui_connected"] == false,
                ),
                line(
                    "Daemon",
                    if truthy(&about["status_error"]) {
                        format!("No status: {}", js::show(about.get("status_error")))
                    } else {
                        String::new()
                    },
                    true,
                ),
            ],
        },
        Group {
            title: "Running",
            lines: running_lines,
        },
    ];
    groups
        .into_iter()
        .map(|mut group| {
            group.lines.retain(|line| !line.value.is_empty());
            group
        })
        .collect()
}

/// What the line under the title says about the build.
pub(crate) fn build_note(mochi: &Value) -> &'static str {
    match mochi["build"].as_str() {
        Some("debug") => "A debug build, from the source tree",
        Some("release") => "A release build",
        _ => "",
    }
}

pub(crate) struct About {
    /// Copy says "Copied" for a moment after a click.
    copied: bool,
    copied_reset: Option<Task<()>>,
    /// The "Read again" link reached with Tab.
    refresh_focus: FocusHandle,
    ticker: Ticker,
}

impl About {
    pub(crate) fn new(cx: &mut Context<Self>) -> Self {
        Daemon::watch_state(MODULE, cx);
        // Read when the page shows, not when the panel opens.
        read(cx);
        Self {
            copied: false,
            copied_reset: None,
            refresh_focus: cx.focus_handle(),
            ticker: Ticker::new(),
        }
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        cx.daemon()
            .command(MODULE, "about-copy", Vec::<String>::new());
        self.copied = true;
        self.copied_reset = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COPIED).await;
            this.update(cx, |this, cx| {
                this.copied = false;
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }
}

fn read(cx: &App) {
    cx.daemon().command(MODULE, "about", Vec::<String>::new());
}

fn link(page: &'static str) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) {
    move |_, _, cx| cx.daemon().command(MODULE, "open-link", [page])
}

/// One group: its label, then its lines on the surface.
fn group(
    group: &Group,
    reading: bool,
    refresh: &FocusHandle,
    window: &Window,
    t: &Theme,
    cx: &App,
) -> Div {
    let header = div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .pl(t.space_medium)
                .child(section_label(group.title, cx)),
        );
    // The figures change: read them again.
    let header = header.when(group.title == "Running", |d| {
        let focused = refresh.is_focused(window);
        d.child(
            div()
                .id("about-refresh")
                .mr(t.space_medium)
                .track_focus(&refresh.clone().tab_stop(true))
                .font_family(t.font_family.clone())
                .text_size(t.text_caption)
                .line_height(gpui::relative(mochi_ui_kit::theme::LINE_HEIGHT))
                .text_color(if focused { t.foreground } else { t.muted })
                .when(focused, |d| d.underline())
                .hover(|style| style.text_color(t.foreground))
                .cursor_pointer()
                .on_click(|_, _, cx| read(cx))
                .on_key_down(|event, _, cx| {
                    if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                        cx.stop_propagation();
                        read(cx);
                    }
                })
                .child(if reading {
                    "Reading\u{2026}"
                } else {
                    "Read again"
                }),
        )
    });
    let rows = group.lines.iter().map(|line| {
        div()
            .w_full()
            .flex()
            .items_center()
            .gap(t.space_medium)
            .min_h(t.control_height)
            .py(t.space_small / 2.)
            .child(
                t.text(line.label.clone())
                    .flex_none()
                    .w(px(LABEL_WIDTH))
                    .overflow_hidden()
                    .text_ellipsis()
                    .text_color(t.muted),
            )
            .child(
                t.text(line.value.clone())
                    .flex_1()
                    .min_w_0()
                    .whitespace_normal()
                    .text_color(if line.danger { t.danger } else { t.foreground }),
            )
    });
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(t.space_small)
        .child(header)
        .child(
            div()
                .w_full()
                .flex()
                .flex_col()
                .px(t.space_medium)
                .py(t.space_small)
                .rounded(t.radius_field)
                .bg(t.surface)
                .children(rows),
        )
}

impl Render for About {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let settings = cx.daemon().state(MODULE).cloned().unwrap_or(Value::Null);
        let about = &settings["about"];
        let reading = settings["about_reading"] == true;
        let mochi = &about["mochi"];
        let known = set(about);

        let heading = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(t.space_tiny)
            .child(
                t.text(if known {
                    format!("Mochi {}", text(&mochi["version"]))
                } else {
                    "Mochi".into()
                })
                .overflow_hidden()
                .text_ellipsis()
                .text_size(t.text_title)
                .font_weight(t.weight_title),
            )
            // The Build row has the revision; this says where it runs from.
            .child(
                t.text(build_note(mochi))
                    .overflow_hidden()
                    .text_ellipsis()
                    .text_size(t.text_caption)
                    .text_color(t.muted),
            );
        let copied = self.copied;
        let actions = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(t.space_small)
            .child(
                action_button("about-github", window, cx)
                    .text("GitHub")
                    .icon("code")
                    .tone(Tone::Ghost)
                    .on_click(link("repository")),
            )
            .child(
                action_button("about-docs", window, cx)
                    .text("Documentation")
                    .icon("menu_book")
                    .tone(Tone::Ghost)
                    .on_click(link("documentation")),
            )
            .child(
                action_button("about-issue", window, cx)
                    .text("Report a bug")
                    .icon("bug_report")
                    .tone(Tone::Ghost)
                    .on_click(link("issue")),
            )
            .child(
                action_button("about-copy", window, cx)
                    .text(if copied { "Copied" } else { "Copy details" })
                    .icon(if copied { "check" } else { "content_copy" })
                    .tone(Tone::Accent)
                    .disabled(!known)
                    .on_click(cx.listener(|this, _, _, cx| this.copy(cx))),
            );

        let mut root = div().w_full().flex().flex_col().gap(t.space_large).child(
            div()
                .w_full()
                .flex()
                .items_center()
                .gap(t.space_medium)
                .child(heading)
                .child(actions),
        );

        // While it's read the first time, or when it couldn't be.
        let degrees = spinner_degrees(&mut self.ticker, !known && reading, cx);
        if !known {
            let mark: AnyElement = if reading {
                spinner(f32::from(t.text_title), degrees, t.muted).into_any_element()
            } else {
                symbol("error")
                    .size(f32::from(t.text_title))
                    .color(t.danger)
                    .into_any_element()
            };
            root = root.child(
                div()
                    .flex()
                    .items_center()
                    .gap(t.space_small)
                    .px(t.space_medium)
                    .child(mark)
                    .child(
                        t.text(if reading {
                            "Reading what runs\u{2026}"
                        } else {
                            "Nothing read yet."
                        })
                        .text_color(t.muted),
                    )
                    .when(!reading, |d| {
                        d.child(
                            action_button("about-read", window, cx)
                                .text("Read again")
                                .icon("refresh")
                                .on_click(|_, _, cx| read(cx)),
                        )
                    }),
            );
        }

        let refresh = self.refresh_focus.clone();
        let blocks: Vec<Div> = groups(about)
            .iter()
            .map(|entry| group(entry, reading, &refresh, window, &t, cx))
            .collect();
        root.children(blocks)
    }
}

/// A helper component: the settings panel builds it (`About.qml`).
pub(crate) fn register(_reg: &mut Registry) {}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn sizes_and_durations_read_as_about_qml_writes_them() {
        assert_eq!(size(&json!(52_428_800)), "50 MiB");
        assert_eq!(size(&json!(34_359_738_368u64)), "32.0 GiB");
        assert_eq!(size(&json!(1_610_612_736u64)), "1.5 GiB");
        assert_eq!(size(&json!("x")), "");
        assert_eq!(duration(&json!(59)), "59 s");
        assert_eq!(duration(&json!(60)), "1 min");
        assert_eq!(duration(&json!(3 * 3600 + 25 * 60)), "3 h 25 min");
        assert_eq!(duration(&json!(26 * 3600 + 60)), "1 d 2 h");
        assert_eq!(duration(&Value::Null), "");
    }

    /// The fixture from `modules/settings/src/about.rs`'s tests, with the
    /// keys the daemon adds.
    fn fixture() -> Value {
        json!({
            "mochi": { "version": "0.0.8", "build": "release", "revision": null, "api": 1,
                "quickshell": "Quickshell 0.3.1", "quickshell_wanted": "0.3.2",
                "pid": 7, "uptime": 60, "memory": 52428800, "config": null, "socket": "/run/mochi.sock" },
            "system": { "os": "NixOS 26.05", "kernel": "7.2.9", "arch": "x86_64", "cpu": "Ryzen",
                "cores": 16, "memory": 34359738368u64 },
            "session": { "desktop": "Hyprland", "type": "wayland" },
            "status": { "compositor": { "backend": "hyprland", "outputs": [{ "name": "DP-3" }],
                "workspaces": 4 }, "ui_connected": false, "modules": ["idle", "osd"],
                "plugins": [{ "id": "meteo", "state": "failed", "message": "exited" }] },
            "status_error": null,
            "processes": [{ "pid": 8, "name": "quickshell", "memory": 104857600 }],
        })
    }

    #[test]
    fn groups_leave_out_empty_values() {
        let groups = groups(&fixture());
        let titles: Vec<&str> = groups.iter().map(|group| group.title).collect();
        assert_eq!(titles, ["Mochi", "System", "Session", "Running"]);
        let mochi: Vec<(&str, &str)> = groups[0]
            .lines
            .iter()
            .map(|line| (line.label.as_str(), line.value.as_str()))
            .collect();
        assert_eq!(
            mochi,
            [
                ("Version", "0.0.8"),
                ("Build", "release"),
                ("Quickshell", "Quickshell 0.3.1"),
                ("Protocol", "API 1"),
                ("Socket", "/run/mochi.sock"),
            ]
        );
        assert!(!groups[0].lines[2].danger, "0.3.1 is of the 0.3 series");
        let system: Vec<&str> = groups[1]
            .lines
            .iter()
            .map(|line| line.value.as_str())
            .collect();
        assert_eq!(
            system,
            [
                "NixOS 26.05",
                "Linux 7.2.9",
                "x86_64",
                "Ryzen, 16 threads",
                "32.0 GiB"
            ]
        );
        let session: Vec<(&str, &str, bool)> = groups[2]
            .lines
            .iter()
            .map(|line| (line.label.as_str(), line.value.as_str(), line.danger))
            .collect();
        assert_eq!(
            session,
            [
                ("Desktop", "Hyprland", false),
                ("Session", "wayland", false),
                ("Compositor", "hyprland", false),
                ("Screens", "DP-3", false),
                ("Workspaces", "4", false),
                ("Interface", "Not connected", true),
            ]
        );
        let running: Vec<(&str, &str, bool)> = groups[3]
            .lines
            .iter()
            .map(|line| (line.label.as_str(), line.value.as_str(), line.danger))
            .collect();
        assert_eq!(
            running,
            [
                ("mochid", "pid 7, up 1 min, 50 MiB", false),
                ("quickshell", "pid 8, 100 MiB", false),
                ("Modules", "2: idle, osd", false),
                ("meteo", "failed: exited", true),
            ]
        );
    }

    #[test]
    fn a_quickshell_of_another_series_is_marked() {
        let mut about = fixture();
        about["mochi"]["quickshell"] = json!("Quickshell 0.2.0");
        assert!(groups(&about)[0].lines[2].danger);
        about["mochi"]["quickshell"] = Value::Null;
        assert_eq!(groups(&about)[0].lines[2].value, "Not found");
        about["status_error"] = json!("timed out");
        let session = &groups(&about)[2];
        let daemon = session.lines.last().cloned();
        assert_eq!(daemon, Some(line("Daemon", "No status: timed out", true)));
        assert!(groups(&Value::Null).is_empty());
        assert_eq!(
            build_note(&json!({ "build": "debug" })),
            "A debug build, from the source tree"
        );
    }
}
