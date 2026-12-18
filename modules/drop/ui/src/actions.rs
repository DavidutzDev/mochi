//! `Actions.qml`: what was dropped and what to do with it, a button for
//! each action that fits. While one runs, its button says so and Stop ends
//! it, removing what it made; after, the result shows, with a way to its
//! folder. Escape closes it.

use gpui::{
    AnyElement, App, Context, FocusHandle, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, Styled as _, Window, div, px,
};
use mochi_ui_kit::button::{Tone, button};
use mochi_ui_kit::small::section_label;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, Value, ViewInit, payload,
};
use serde::Deserialize;

use crate::MODULE;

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

// design: Actions.qml is at least 360 wide
const MIN_WIDTH: f32 = 360.;
// design: Symbol.qml's default size, before the summary
const ICON: f32 = 20.;

pub(crate) struct Actions {
    payload: Payload,
    focus: FocusHandle,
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
fn note(
    icon: impl Into<SharedString>,
    color: gpui::Hsla,
    text: impl Into<SharedString>,
    ink: gpui::Hsla,
    t: &mochi_ui_kit::Theme,
) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(t.space_small)
        .child(symbol(icon).size(f32::from(t.text_body)).color(color))
        .child(
            t.text(text)
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .text_size(t.text_caption)
                .text_color(ink),
        )
}

impl MochiView for Actions {
    fn new(value: &Value, _init: ViewInit, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        // `focus: true`: Escape comes here first.
        window.focus(&focus, cx);
        Self {
            payload: payload(value),
            focus,
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.payload = payload(value);
        cx.notify();
    }
}

impl Render for Actions {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
        let mut column: Vec<AnyElement> = Vec::new();
        column.push(
            div()
                .w_0()
                .min_w_full()
                .flex()
                .items_center()
                .gap(t.space_small)
                .child(symbol("place_item").color(t.accent))
                .child(
                    t.text(p.summary.clone())
                        .flex_1()
                        .min_w_0()
                        // The QML's text is the column less a control's
                        // height, which leaves this much after the icon.
                        .mr(t.control_height - px(ICON) - t.space_small)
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
                    .text_color(t.muted)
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
                            .text_color(t.muted),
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
            column.push(
                note("info", t.muted, missing.clone(), t.muted, t)
                    .w_0()
                    .min_w_full()
                    .into_any_element(),
            );
        }
        if let Some(message) = &p.message {
            let (icon, color, ink) = if p.failed {
                ("error", t.danger, t.danger)
            } else {
                ("check_circle", t.success, t.foreground)
            };
            column.push(
                div()
                    .w_0()
                    .min_w_full()
                    .flex()
                    .items_center()
                    .gap(t.space_small)
                    .child(
                        note(icon, color, message.clone(), ink, t)
                            .min_w_0()
                            // The QML's text stops three controls short of
                            // the column's edge.
                            .mr(t.control_height * 3. - px(ICON) - t.space_small * 2.),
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
        div()
            .key_context("DropActions")
            .track_focus(&self.focus)
            .on_key_down(|event, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.daemon().command("drop", "close", [] as [&str; 0]);
                    cx.stop_propagation();
                }
            })
            .min_w(px(MIN_WIDTH))
            .p(t.padding)
            .flex()
            .flex_col()
            .gap(t.space_medium)
            .children(column)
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
        assert!(empty.nothing());
    }
}
