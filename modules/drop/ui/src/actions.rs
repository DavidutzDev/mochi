//! `Actions.qml`: what was dropped and what to do with it, a button for
//! each action that fits. While one runs, its button says so and Stop ends
//! it, removing what it made; after, the result shows, with a way to its
//! folder. An archive with a password asks for it first. Escape closes it.

use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _,
    IntoElement, ParentElement as _, Pixels, Render, SharedString, Styled as _, Window, div, px,
};
use mochi_ui_kit::button::{Tone, button};
use mochi_ui_kit::contrast::readable;
use mochi_ui_kit::small::section_label;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, Value, ViewInit, payload,
};
use serde::Deserialize;

use crate::MODULE;
use crate::unlock::{Ask, Unlock};

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Action {
    id: String,
    label: String,
    icon: String,
    convert: bool,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Encoder {
    id: String,
    label: String,
}

/// `panel_payload` in `modules/drop/src/lib.rs`.
#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    summary: String,
    actions: Vec<Action>,
    missing: Vec<String>,
    encoders: Vec<Encoder>,
    encoder: Option<String>,
    running: Option<String>,
    /// An archive whose password it needs to go on.
    password: Option<Ask>,
    message: Option<String>,
    failed: bool,
    result: bool,
}

impl Payload {
    fn busy(&self) -> bool {
        self.running.is_some()
    }

    fn running(&self, id: &str) -> bool {
        self.running.as_deref() == Some(id)
    }

    /// The actions that aren't conversions.
    fn actions(&self) -> impl Iterator<Item = &Action> {
        self.actions.iter().filter(|action| !action.convert)
    }

    /// The formats it converts to, under "Convert to".
    fn formats(&self) -> impl Iterator<Item = &Action> {
        self.actions.iter().filter(|action| action.convert)
    }

    /// The encoders to pick from, Auto first, and whether each is picked.
    fn encoders(&self) -> Vec<(Encoder, bool)> {
        let picked = self
            .encoder
            .as_deref()
            .filter(|id| !id.is_empty())
            .unwrap_or("auto");
        let auto = Encoder {
            id: "auto".into(),
            label: "Auto".into(),
        };
        std::iter::once(auto)
            .chain(self.encoders.iter().cloned())
            .map(|encoder| {
                let on = encoder.id == picked;
                (encoder, on)
            })
            .collect()
    }

    fn nothing(&self) -> bool {
        self.actions.is_empty() && self.missing.is_empty()
    }
}

// design: Actions.qml is 360 wide: its Flow wraps at the width it is given, so
// it never asks for more unless one button is wider than the column
const WIDTH: f32 = 360.;

/// The column inside the padding.
pub(crate) fn column(t: &mochi_ui_kit::Theme) -> Pixels {
    px(WIDTH) - t.padding * 2.
}

pub(crate) struct Actions {
    payload: Payload,
    /// The form for an archive's password. It's kept while the password is
    /// tried, so a wrong one is there to correct.
    unlock: Option<Entity<Unlock>>,
    focus: FocusHandle,
}

pub(crate) fn close(cx: &mut App) {
    cx.daemon().command("drop", "close", [] as [&str; 0]);
}

fn run(id: &str, cx: &mut App) {
    cx.daemon().command("drop", "run", [id]);
}

/// A row of buttons that wraps, like QML's `Flow`.
fn flow(t: &mochi_ui_kit::Theme, buttons: Vec<AnyElement>) -> gpui::Div {
    div()
        .flex()
        .flex_wrap()
        .gap(t.space_small)
        .children(buttons)
}

/// A line of caption text after a small symbol.
pub(crate) fn note(
    icon: impl Into<SharedString>,
    color: gpui::Hsla,
    text: impl Into<SharedString>,
    ink: gpui::Hsla,
    max: Pixels,
    t: &mochi_ui_kit::Theme,
) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(t.space_small)
        .child(symbol(icon).size(f32::from(t.text_body)).color(color))
        .child(
            t.text(text)
                .max_w(max)
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .text_size(t.text_caption)
                // `muted` and `danger` can be too light for small text.
                .text_color(readable(ink, t.background, t.foreground)),
        )
}

impl Actions {
    /// Brings the password's form in line with the payload.
    fn ask(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match (self.payload.password.clone(), &self.unlock) {
            (Some(ask), Some(unlock)) => {
                unlock.update(cx, |unlock, cx| unlock.ask(ask, window, cx));
            }
            (Some(ask), None) => {
                self.unlock = Some(cx.new(|cx| Unlock::new(ask, window, cx)));
            }
            (None, None) => {}
            (None, Some(_)) => {
                window.focus(&self.focus, cx);
                if !self.payload.busy() {
                    self.unlock = None;
                }
            }
        }
    }
}

impl MochiView for Actions {
    fn new(value: &Value, _init: ViewInit, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        // `focus: true`: Escape comes here first.
        window.focus(&focus, cx);
        let mut view = Self {
            payload: payload(value),
            unlock: None,
            focus,
        };
        view.ask(window, cx);
        view
    }

    fn set_payload(&mut self, value: &Value, window: &mut Window, cx: &mut Context<Self>) {
        self.payload = payload(value);
        self.ask(window, cx);
        cx.notify();
    }
}

impl Render for Actions {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let content = match &self.unlock {
            Some(unlock) if self.payload.password.is_some() => {
                vec![unlock.clone().into_any_element()]
            }
            _ => self.content(cx),
        };
        div()
            .key_context("DropActions")
            .track_focus(&self.focus)
            .on_key_down(|event, _, cx| {
                if event.keystroke.key == "escape" {
                    close(cx);
                    cx.stop_propagation();
                }
            })
            .w(px(WIDTH))
            .p(t.padding)
            .flex()
            .flex_col()
            .gap(t.space_medium)
            .children(content)
    }
}

impl Actions {
    /// What came and what to do with it, from top to bottom.
    fn content(&self, cx: &App) -> Vec<AnyElement> {
        let t = cx.theme();
        let p = &self.payload;
        let busy = p.busy();
        let actions: Vec<AnyElement> = p
            .actions()
            .map(|action| {
                let running = p.running(&action.id);
                let id = action.id.clone();
                button(SharedString::from(format!("action-{}", action.id)))
                    .icon(if running {
                        "hourglass_top".to_owned()
                    } else {
                        action.icon.clone()
                    })
                    .text(if running {
                        "Working…".to_owned()
                    } else {
                        action.label.clone()
                    })
                    .disabled(busy)
                    .on_click(move |_, _, cx| run(&id, cx))
                    .into_any_element()
            })
            .collect();
        let formats: Vec<AnyElement> = p
            .formats()
            .map(|action| {
                let running = p.running(&action.id);
                let id = action.id.clone();
                button(SharedString::from(format!("format-{}", action.id)))
                    .icon(if running { "hourglass_top" } else { "" })
                    .text(action.label.clone())
                    .tone(if running { Tone::Accent } else { Tone::Neutral })
                    .disabled(busy)
                    .on_click(move |_, _, cx| run(&id, cx))
                    .into_any_element()
            })
            .collect();
        let converts = !formats.is_empty();
        let encoders: Vec<AnyElement> = if converts && !p.encoders.is_empty() {
            p.encoders()
                .into_iter()
                .map(|(encoder, picked)| {
                    let id = encoder.id.clone();
                    button(SharedString::from(format!("encoder-{}", encoder.id)))
                        .text(encoder.label)
                        .tone(if picked { Tone::Accent } else { Tone::Ghost })
                        .disabled(busy)
                        .on_click(move |_, _, cx| {
                            cx.daemon().command("drop", "encoder", [id.as_str()]);
                        })
                        .into_any_element()
                })
                .collect()
        } else {
            Vec::new()
        };
        let inner = column(t);
        let mut column: Vec<AnyElement> = Vec::new();
        column.push(
            div()
                .flex()
                .items_center()
                .gap(t.space_small)
                .child(symbol("place_item").color(t.accent))
                .child(
                    t.text(p.summary.clone())
                        // As wide as the column less a control's height.
                        .w(inner - t.control_height)
                        .flex_none()
                        .overflow_hidden()
                        .text_ellipsis_middle()
                        .text_size(t.text_title)
                        .font_weight(t.weight_title),
                )
                .into_any_element(),
        );
        if p.nothing() {
            column.push(
                t.text("Nothing to do with these")
                    .text_size(t.text_caption)
                    .text_color(readable(t.muted, t.background, t.foreground))
                    .into_any_element(),
            );
        }
        // A Column skips items of no height, like an empty Flow.
        if !actions.is_empty() {
            column.push(flow(t, actions).into_any_element());
        }
        if converts {
            column.push(section_label("Convert to", cx).into_any_element());
            column.push(flow(t, formats).into_any_element());
        }
        if !encoders.is_empty() {
            column.push(section_label("Video encoder", cx).into_any_element());
            column.push(flow(t, encoders).into_any_element());
        }
        if busy {
            column.push(
                div()
                    .flex()
                    .items_center()
                    .gap(t.space_small)
                    .child(
                        t.text("Working…")
                            .text_size(t.text_caption)
                            .text_color(readable(t.muted, t.background, t.foreground)),
                    )
                    .child(
                        button("stop")
                            .icon("stop")
                            .text("Stop")
                            .tone(Tone::Danger)
                            .on_click(|_, _, cx| {
                                cx.daemon().command("drop", "stop", [] as [&str; 0]);
                            }),
                    )
                    .into_any_element(),
            );
        }
        for missing in &p.missing {
            column
                .push(note("info", t.muted, missing.clone(), t.muted, inner, t).into_any_element());
        }
        if let Some(message) = &p.message {
            let (icon, color, ink) = if p.failed {
                ("error", t.danger, t.danger)
            } else {
                ("check_circle", t.success, t.foreground)
            };
            column.push(
                div()
                    .flex()
                    .items_center()
                    .gap(t.space_small)
                    .child(
                        // The text stops three controls short of the column's
                        // edge.
                        note(
                            icon,
                            color,
                            message.clone(),
                            ink,
                            inner - t.control_height * 3.,
                            t,
                        ),
                    )
                    .when(p.result, |row| {
                        row.child(button("show").tone(Tone::Ghost).text("Show").on_click(
                            |_, _, cx| {
                                cx.daemon().command("drop", "show", [] as [&str; 0]);
                            },
                        ))
                    })
                    .into_any_element(),
            );
        }
        column
    }
}

use gpui::prelude::FluentBuilder as _;

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Actions>(MODULE, "Actions");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The tour step's payload in `modules/drop/src/tour.rs`.
    #[test]
    fn the_payload_parses() {
        let parsed: Payload = payload(&json!({
            "summary": "3 PDFs",
            "count": 3,
            "actions": [
                { "id": "zip", "label": "Compress", "icon": "folder_zip" },
                { "id": "merge", "label": "Merge PDFs", "icon": "picture_as_pdf" },
                { "id": "copy", "label": "Copy paths", "icon": "content_copy" },
                { "id": "open", "label": "Open", "icon": "open_in_new" }
            ],
            "running": null,
            "message": null,
            "failed": false,
            "result": false
        }));
        assert_eq!(parsed.summary, "3 PDFs");
        assert_eq!(parsed.actions().count(), 4);
        assert_eq!(parsed.formats().count(), 0);
        assert!(!parsed.busy() && !parsed.nothing());
        assert_eq!(parsed.actions[1].icon, "picture_as_pdf");
    }

    /// What `panel_payload` sends for a video while a conversion runs.
    #[test]
    fn a_video_offers_formats_and_encoders() {
        let parsed: Payload = payload(&json!({
            "summary": "clip.mkv", "count": 1,
            "actions": [
                { "id": "to-mp4", "label": "MP4", "icon": "movie", "convert": true },
                { "id": "open", "label": "Open", "icon": "open_in_new", "convert": false }
            ],
            "missing": ["Install ffmpeg to convert videos"],
            "encoders": [{ "id": "h264_vaapi", "label": "VA-API" }],
            "encoder": null, "running": "to-mp4", "message": null, "failed": false, "result": false
        }));
        assert!(parsed.busy() && parsed.running("to-mp4"));
        assert_eq!(parsed.formats().count(), 1);
        let encoders = parsed.encoders();
        assert_eq!(encoders.len(), 2);
        assert_eq!(encoders[0].0.id, "auto");
        assert!(encoders[0].1 && !encoders[1].1);
        let picked: Payload = payload(
            &json!({"encoder": "h264_vaapi", "encoders": [{"id": "h264_vaapi", "label": "VA-API"}]}),
        );
        assert!(picked.encoders()[1].1);
        let empty: Payload = payload(&json!({"actions": [], "missing": []}));
        assert!(empty.nothing() && empty.password.is_none());
        let asks: Payload = payload(&json!({
            "running": null,
            "password": {"archive": "a.zip", "wrong": false, "converting": false, "tries": 1}
        }));
        assert!(asks.password.is_some() && !asks.busy());
    }
}
