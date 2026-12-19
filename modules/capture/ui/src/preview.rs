//! `Preview.qml`: a capture just saved. The screenshot, or a film icon for a
//! recording, with buttons to copy, edit, open the folder or delete. Or what
//! went wrong. The clipboard shows its images here too, with a title of its
//! own and no folder.

use std::path::{Path, PathBuf};
use std::time::Instant;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Context, IntoElement, ObjectFit, ParentElement as _, Render, Styled as _, StyledImage as _,
    Window, div, img, px,
};
use mochi_ui_kit::button::{Tone, icon_button};
use mochi_ui_kit::daemon::EventKind;
use mochi_ui_kit::edge_light::edge_light;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::thumbnail::thumbnail;
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, Value, ViewInit, payload,
};
use serde::Deserialize;

use crate::MODULE;

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    kind: String,
    title: Option<String>,
    path: Option<String>,
    name: Option<String>,
    /// `null` for an image from the clipboard, which has no folder.
    folder: Option<String>,
    copied: bool,
    editable: bool,
    /// A recording's frame, once it's made.
    thumbnail: Option<String>,
    error: Option<String>,
}

impl Payload {
    fn screenshot(&self) -> bool {
        self.kind == "screenshot"
    }

    fn failed(&self) -> bool {
        self.error.is_some()
    }

    fn title(&self) -> String {
        if let Some(title) = self.title.as_deref().filter(|title| !title.is_empty()) {
            return title.to_owned();
        }
        let what = if self.screenshot() {
            "Screenshot"
        } else {
            "Recording"
        };
        if self.failed() {
            format!("{what} failed")
        } else {
            format!("{what} saved")
        }
    }

    fn subtitle(&self) -> String {
        if let Some(error) = &self.error {
            return error.clone();
        }
        let name = self.name.clone().unwrap_or_default();
        if self.copied {
            format!("{name} · copied")
        } else {
            name
        }
    }

    /// A screenshot shows itself, a recording a frame once it's made.
    fn picture(&self) -> Option<&str> {
        let picture = if self.screenshot() {
            self.path.as_deref()
        } else {
            self.thumbnail.as_deref()
        };
        picture.filter(|path| !path.is_empty() && !self.failed())
    }
}

// design: Preview.qml's width and its 128 by 80 thumbnail
const WIDTH: f32 = 440.;
const THUMB_WIDTH: f32 = 128.;
const THUMB_HEIGHT: f32 = 80.;

pub(crate) struct Preview {
    payload: Payload,
    /// When the edge last lit up: a capture saved, or copied again.
    flashed_at: Option<Instant>,
}

impl MochiView for Preview {
    fn new(value: &Value, _init: ViewInit, _window: &mut Window, _cx: &mut Context<Self>) -> Self {
        let payload: Payload = payload(value);
        let flashed_at = (!payload.failed()).then(Instant::now);
        Self {
            payload,
            flashed_at,
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.payload = payload(value);
        cx.notify();
    }
}

impl Render for Preview {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let p = &self.payload;
        let failed = p.failed();
        let picture = p.picture().map(PathBuf::from);
        // QML waits for the image to load; a file that is there will.
        let shown = picture.as_deref().is_some_and(Path::is_file);
        let (icon, filled, color) = if failed {
            ("close", false, t.danger)
        } else if shown {
            ("play_circle", true, t.foreground)
        } else if p.screenshot() {
            ("camera", false, t.muted)
        } else {
            ("video", false, t.muted)
        };
        let marked = failed || !shown || !p.screenshot();

        let thumbnail = div()
            .relative()
            .flex_none()
            .w(px(THUMB_WIDTH))
            .h(px(THUMB_HEIGHT))
            .rounded(t.radius_field)
            .bg(t.raised)
            .flex()
            .items_center()
            .justify_center()
            .when_some(picture, |el, path| {
                el.child(
                    img(thumbnail(path, THUMB_WIDTH, THUMB_HEIGHT))
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .rounded(t.radius_field)
                        .object_fit(ObjectFit::Cover),
                )
            })
            .when(marked, |el| {
                el.child(symbol(icon).size(28.).filled(filled).color(color))
            });

        let this = cx.entity();
        let buttons = div()
            .flex()
            .gap(t.space_small)
            .child(
                icon_button("copy", "copy")
                    .tone(Tone::Neutral)
                    .on_click(move |_, _, cx| {
                        cx.daemon().command(MODULE, "copy", [] as [&str; 0]);
                        this.update(cx, |this, cx| {
                            this.flashed_at = Some(Instant::now());
                            cx.notify();
                        });
                    }),
            )
            .when(p.editable, |row| {
                row.child(
                    icon_button("edit", "edit")
                        .tone(Tone::Neutral)
                        .on_click(|_, _, cx| {
                            let daemon = cx.daemon();
                            daemon.command(MODULE, "edit", [] as [&str; 0]);
                            daemon.event(EventKind::Dismiss);
                        }),
                )
            })
            // An image from the clipboard has no folder.
            .when(p.folder.is_some(), |row| {
                row.child(
                    icon_button("folder", "folder")
                        .tone(Tone::Neutral)
                        .on_click(|_, _, cx| {
                            let daemon = cx.daemon();
                            daemon.command(MODULE, "open", [] as [&str; 0]);
                            daemon.event(EventKind::Dismiss);
                        }),
                )
            })
            .child(
                icon_button("trash", "trash")
                    .tone(Tone::Danger)
                    .on_click(|_, _, cx| cx.daemon().command(MODULE, "delete", [] as [&str; 0])),
            );

        let subtitle = t
            .text(p.subtitle())
            .text_color(t.muted)
            .text_size(t.text_caption)
            .w_full()
            .overflow_hidden()
            .map(|el| {
                if failed {
                    el.whitespace_normal().line_clamp(3).text_ellipsis()
                } else {
                    el.text_ellipsis_middle()
                }
            });

        let text = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(t.space_tiny)
            .child(
                t.text(p.title())
                    .font_weight(t.weight_title)
                    .w_full()
                    .overflow_hidden()
                    .text_ellipsis(),
            )
            .child(subtitle)
            .child(div().flex_none().w(px(1.)).h(t.space_tiny))
            .when(!failed, |column| column.child(buttons));

        div()
            .relative()
            .w(px(WIDTH))
            .p(t.padding)
            .flex()
            .items_start()
            .gap(t.space_medium)
            .child(
                edge_light("light")
                    .radius(f32::from(t.radius_surface))
                    .flashed_at(self.flashed_at),
            )
            .child(thumbnail)
            .child(text)
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Preview>(MODULE, "Preview");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The tour step's payload in `modules/capture/src/tour.rs`.
    #[test]
    fn the_tour_payload_parses() {
        let parsed: Payload = payload(&json!({
            "kind": "screenshot",
            "title": "Screenshot",
            "path": "",
            "name": "Screenshot from 2026-10-08.png",
            "folder": "~/Pictures/Screenshots",
            "copied": true,
            "editable": true
        }));
        assert_eq!(parsed.title(), "Screenshot");
        assert_eq!(parsed.subtitle(), "Screenshot from 2026-10-08.png · copied");
        assert!(parsed.editable && parsed.folder.is_some());
        // An empty path shows the camera, not an image.
        assert_eq!(parsed.picture(), None);
    }

    #[test]
    fn failures_and_clipboard_images_read_like_qml() {
        let failed: Payload = payload(&json!({"kind": "recording", "error": "no encoder"}));
        assert_eq!(failed.title(), "Recording failed");
        assert_eq!(failed.subtitle(), "no encoder");
        let clipboard: Payload = payload(&json!({
            "kind": "screenshot",
            "title": "From the clipboard",
            "path": "/tmp/a.png",
            "name": "image/png",
            "copied": false,
            "editable": false,
            "folder": null,
        }));
        assert_eq!(clipboard.folder, None);
        assert_eq!(clipboard.picture(), Some("/tmp/a.png"));
        let recording: Payload =
            payload(&json!({"kind": "recording", "path": "/v.mp4", "thumbnail": "/t.png"}));
        assert_eq!(recording.title(), "Recording saved");
        assert_eq!(recording.picture(), Some("/t.png"));
    }
}
