//! `Page.qml`: the control center's Captures page. The newest screenshots
//! and recordings in their folders, whatever made them. A click opens one in
//! the preview card; each row can also copy it, edit a screenshot, open its
//! folder or delete it. Shift+click or Ctrl+click selects several.

use std::path::PathBuf;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Context, IntoElement, ObjectFit, ParentElement as _, Render, Styled as _, StyledImage as _,
    Window, div, img, px,
};
use mochi_ui_kit::button::{Tone, button, icon_button};
use mochi_ui_kit::list_row::list_row;
use mochi_ui_kit::scroll::scroll_area;
use mochi_ui_kit::small::panel_header;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::thumbnail::thumbnail;
use mochi_ui_kit::ticker::now_ms;
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, Value, ViewInit, payload,
};
use serde::Deserialize;

use crate::MODULE;

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    captures: Vec<Capture>,
    editable: bool,
}

#[derive(Debug, Default, Deserialize, PartialEq, Clone)]
#[serde(default)]
struct Capture {
    path: String,
    name: Option<String>,
    kind: String,
    /// When it was made, in seconds since the epoch.
    time: f64,
    bytes: f64,
    /// A recording's frame, once it's made.
    thumbnail: Option<String>,
}

impl Capture {
    fn screenshot(&self) -> bool {
        self.kind == "screenshot"
    }

    /// What its row shows: a screenshot itself, a recording a frame once
    /// it's made.
    fn picture(&self) -> Option<PathBuf> {
        if self.screenshot() {
            Some(self.path.clone())
        } else {
            self.thumbnail.clone()
        }
        .filter(|picture| !picture.is_empty())
        .map(PathBuf::from)
    }
}

/// The pictures of `captures` that are there, looked at once per payload
/// instead of on every frame.
fn pictures(captures: &[Capture]) -> Vec<Option<PathBuf>> {
    captures
        .iter()
        .map(|capture| capture.picture().filter(|picture| picture.is_file()))
        .collect()
}

// design: Page.qml's 60 pixel rows, 8 apart, up to five showing, 64 pixel pictures
const ROW: f32 = 60.;
const ROW_GAP: f32 = 8.;
const ROWS: usize = 5;
const LEADING: f32 = 64.;

/// "now", "5 min ago", "3 h ago", "2 d ago".
fn ago(time: f64, now_seconds: f64) -> String {
    let seconds = (now_seconds - time).max(0.);
    if seconds < 60. {
        "now".into()
    } else if seconds < 3600. {
        format!("{} min ago", (seconds / 60.).floor())
    } else if seconds < 86400. {
        format!("{} h ago", (seconds / 3600.).floor())
    } else {
        format!("{} d ago", (seconds / 86400.).floor())
    }
}

/// `toFixed(1)`.
fn fixed(value: f64) -> String {
    format!("{value:.1}")
}

fn size(bytes: f64) -> String {
    const MB: f64 = 1024. * 1024.;
    if bytes < MB {
        format!("{} KB", (bytes / 1024.).round().max(1.))
    } else if bytes < MB * 1024. {
        format!("{} MB", fixed(bytes / MB))
    } else {
        format!("{} GB", fixed(bytes / MB / 1024.))
    }
}

/// The header's title: the selection, or how many of each.
fn title(captures: &[Capture], chosen: usize) -> String {
    if chosen > 0 {
        return format!("{chosen} selected");
    }
    let shots = captures.iter().filter(|c| c.screenshot()).count();
    let videos = captures.len() - shots;
    let plural =
        |count: usize, word: &str| format!("{count} {word}{}", if count == 1 { "" } else { "s" });
    format!(
        "{} · {}",
        plural(shots, "screenshot"),
        plural(videos, "recording")
    )
}

pub(crate) struct Page {
    payload: Payload,
    /// The selected captures' paths.
    chosen: Vec<String>,
    /// Each capture's picture, when its file is there.
    pictures: Vec<Option<PathBuf>>,
}

impl Page {
    /// Adds a capture to the selection, or takes it off.
    fn choose(&mut self, path: &str) {
        if let Some(at) = self.chosen.iter().position(|other| other == path) {
            self.chosen.remove(at);
        } else {
            self.chosen.push(path.to_owned());
        }
    }
}

impl MochiView for Page {
    fn new(value: &Value, _init: ViewInit, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Files other tools saved show up too.
        cx.daemon().command(MODULE, "history", [] as [&str; 0]);
        let payload: Payload = payload(value);
        Self {
            pictures: pictures(&payload.captures),
            payload,
            chosen: Vec::new(),
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.payload = payload(value);
        self.pictures = pictures(&self.payload.captures);
        // A capture deleted or gone leaves the selection.
        let captures = &self.payload.captures;
        self.chosen
            .retain(|path| captures.iter().any(|capture| capture.path == *path));
        cx.notify();
    }
}

impl Render for Page {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let captures = &self.payload.captures;
        let rows = captures.len().min(ROWS);
        let list_height = if captures.is_empty() {
            ROW
        } else {
            rows as f32 * ROW + (rows - 1) as f32 * ROW_GAP
        };
        let this = cx.entity();
        let now = now_ms() / 1000.;

        let header = panel_header("header", title(captures, self.chosen.len()))
            .when(!self.chosen.is_empty(), |header| {
                let this = this.clone();
                header.child(
                    button("clear")
                        .icon("close")
                        .text("Clear")
                        .tone(Tone::Ghost)
                        .on_click(move |_, _, cx| {
                            this.update(cx, |this, cx| {
                                this.chosen.clear();
                                cx.notify();
                            });
                        }),
                )
            })
            // The module closes the control center first, so it isn't in the capture.
            .child(
                button("screenshot")
                    .icon("camera")
                    .text("Screenshot")
                    .on_click(|_, _, cx| cx.daemon().command(MODULE, "start", ["screenshot"])),
            )
            .child(
                button("record")
                    .icon("record")
                    .text("Record")
                    .on_click(|_, _, cx| cx.daemon().command(MODULE, "start", ["record"])),
            );

        let editable = self.payload.editable;
        let rows_built = captures
            .iter()
            .zip(&self.pictures)
            .map(|(capture, picture)| {
                let screenshot = capture.screenshot();
                let path = capture.path.clone();
                let selected = self.chosen.contains(&path);
                let ready = picture.is_some();
                let leading = div()
                    .relative()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(!ready, |el| {
                        el.child(
                            div()
                                .absolute()
                                .inset_0()
                                .rounded(t.radius_control)
                                .bg(t.raised),
                        )
                    })
                    .when_some(picture.clone(), |el, picture| {
                        // Decoded small and off the main thread, as QML's 128x80 sourceSize was.
                        let version = capture.time.to_bits() ^ capture.bytes.to_bits();
                        el.child(
                            img(thumbnail(picture, LEADING, ROW).version(version))
                                .absolute()
                                .top_0()
                                .left_0()
                                .size_full()
                                .object_fit(ObjectFit::Cover),
                        )
                    })
                    // A recording: a camera before its frame comes, then a play mark over it.
                    .when(!screenshot, |el| {
                        el.child(
                            symbol(if ready { "play_circle" } else { "video" })
                                .size(20.)
                                .filled(ready)
                                .color(if ready { t.foreground } else { t.muted }),
                        )
                    });
                let subtitle = [
                    if screenshot {
                        "Screenshot"
                    } else {
                        "Recording"
                    }
                    .to_owned(),
                    ago(capture.time, now),
                    size(capture.bytes),
                ]
                .join(" · ");
                let command = |action: &'static str| {
                    let path = path.clone();
                    move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut gpui::App| {
                        cx.daemon().command(MODULE, action, [path.as_str()]);
                    }
                };
                let open = {
                    let this = this.clone();
                    let path = path.clone();
                    move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut gpui::App| {
                        this.update(cx, |this, cx| {
                            this.chosen.clear();
                            cx.notify();
                        });
                        cx.daemon().command(MODULE, "preview", [path.as_str()]);
                    }
                };
                let toggle = {
                    let this = this.clone();
                    let path = path.clone();
                    move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut gpui::App| {
                        this.update(cx, |this, cx| {
                            this.choose(&path);
                            cx.notify();
                        });
                    }
                };
                list_row(gpui::SharedString::from(format!("capture {path}")))
                    .w_full()
                    .h(px(ROW))
                    .flex_none()
                    .leading_size(LEADING)
                    .leading(leading)
                    .title(capture.name.clone().unwrap_or_default())
                    .subtitle(subtitle)
                    .selectable(true)
                    .marker(true)
                    .selected(selected)
                    .on_click(open)
                    .on_selection_toggle(toggle)
                    .trailing(
                        icon_button(format!("copy {path}"), "copy")
                            .size(14.)
                            .tone(Tone::Neutral)
                            .on_click(command("copy")),
                    )
                    .when(screenshot && editable, |row| {
                        row.trailing(
                            icon_button(format!("edit {path}"), "edit")
                                .size(14.)
                                .tone(Tone::Neutral)
                                .on_click(command("edit")),
                        )
                    })
                    .trailing(
                        icon_button(format!("folder {path}"), "folder")
                            .size(14.)
                            .tone(Tone::Neutral)
                            .on_click(command("open")),
                    )
                    .trailing(
                        icon_button(format!("trash {path}"), "trash")
                            .size(14.)
                            .tone(Tone::Neutral)
                            .on_click(command("delete")),
                    )
            });

        let list = if captures.is_empty() {
            div()
                .h(px(list_height))
                .flex()
                .items_center()
                .justify_center()
                .child(t.text("No captures yet").text_color(t.muted))
                .into_any_element()
        } else {
            scroll_area("captures")
                .h(px(list_height))
                .w_full()
                .content(|content| content.flex().flex_col().gap(px(ROW_GAP)))
                .children(rows_built)
                .into_any_element()
        };

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(t.space_medium)
            .child(header)
            .child(list)
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Page>(MODULE, "Page");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// `publish_history` and `Entry::to_json` in `modules/capture/src`.
    #[test]
    fn the_state_parses() {
        let parsed: Payload = payload(&json!({
            "captures": [
                {"path": "/p/Screenshot.png", "name": "Screenshot", "kind": "screenshot",
                 "time": 1_700_000_000_u64, "bytes": 2_400_000_u64},
                {"path": "/v/Recording.mp4", "name": "Recording", "kind": "recording",
                 "time": 1_700_000_100_u64, "bytes": 512, "thumbnail": null},
            ],
            "editable": true,
        }));
        assert_eq!(parsed.captures.len(), 2);
        assert!(parsed.editable);
        assert!(parsed.captures[0].screenshot());
        assert_eq!(parsed.captures[1].thumbnail, None);
        assert_eq!(title(&parsed.captures, 0), "1 screenshot · 1 recording");
        assert_eq!(title(&parsed.captures, 2), "2 selected");
        assert_eq!(title(&[], 0), "0 screenshots · 0 recordings");
    }

    #[test]
    fn ages_and_sizes_read_like_qml() {
        assert_eq!(ago(1000., 1030.), "now");
        assert_eq!(ago(1000., 1000. + 300.), "5 min ago");
        assert_eq!(ago(0., 3. * 3600. + 5.), "3 h ago");
        assert_eq!(ago(0., 2. * 86400. + 5.), "2 d ago");
        assert_eq!(ago(100., 0.), "now");
        assert_eq!(size(10.), "1 KB");
        assert_eq!(size(512. * 1024.), "512 KB");
        assert_eq!(size(2_400_000.), "2.3 MB");
        assert_eq!(size(3. * 1024. * 1024. * 1024.), "3.0 GB");
    }
}
