//! `Note.qml`: a note widget. Free text, typed straight into it on the
//! desktop. It's saved a moment after typing stops, and when the note loses
//! the keyboard. Each placed note has its own text, kept by the notes module.
//!
//! Like every desktop widget, it gets the module's state as its payload. Its
//! `instance` id and its `settings`, which QML sets as properties, come in
//! the same payload, as top-level keys the host adds (the widget frame, or
//! the tour's `properties`). See `docs/gpui-port/requests/U5.md`.

use std::collections::BTreeMap;
use std::time::Duration;

use gpui::{
    AppContext as _, Context, Entity, FocusHandle, Focusable as _, InteractiveElement as _,
    IntoElement, MouseButton, ParentElement as _, Render, Styled as _, Subscription, Task, Window,
    div,
};
use mochi_ui_kit::scroll::scroll_area;
use mochi_ui_kit::text_field::{TextEvent, TextField};
use mochi_ui_kit::{
    ActiveTheme as _, Daemon, DaemonExt as _, MochiView, Registry, Theme, Value, ViewInit, payload,
};
use serde::Deserialize;

use crate::MODULE;

/// One placed widget's page in the module's state.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Page {
    pub text: String,
    pub items: Vec<Item>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Item {
    pub text: String,
    pub done: bool,
}

/// A widget's own settings, as `[[widgets]]` entries keep them.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Settings {
    pub title: Option<String>,
    /// `"hide"` hides the items done.
    pub done: Option<String>,
}

/// What a notes widget gets: the module's state, with its id and settings.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Payload {
    pub pages: Option<BTreeMap<String, Page>>,
    pub instance: String,
    pub settings: Settings,
}

impl Payload {
    /// This widget's page: from the payload, or from the module's state
    /// when the host passed only the id and settings.
    pub fn page(&self, state: Option<&Value>) -> Page {
        let from_state = || {
            let state: Payload = state.map(payload).unwrap_or_default();
            state.pages.unwrap_or_default()
        };
        let pages = self.pages.clone().unwrap_or_else(from_state);
        pages.get(&self.instance).cloned().unwrap_or_default()
    }
}

/// A widget's heading, in capitals in the accent.
pub(crate) fn heading(title: &str, t: &Theme) -> gpui::Div {
    t.text(title.to_uppercase())
        .text_size(t.text_caption)
        .text_color(t.accent)
        .font_weight(t.weight_title)
}

/// How long after the last key the note saves: `Note.qml`'s timer.
const PAUSE: Duration = Duration::from_millis(800);
const PLACEHOLDER: &str = "Click to write";

pub(crate) struct Note {
    payload: Payload,
    /// The text last saved, which shows unless it's being edited, so a save
    /// coming back never moves the cursor.
    saved: String,
    field: Entity<TextField>,
    focus: FocusHandle,
    pause: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl Note {
    fn title(&self) -> String {
        self.payload
            .settings
            .title
            .clone()
            .unwrap_or_else(|| "Note".into())
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        self.pause = None;
        let text = self.field.read(cx).text().to_owned();
        if text == self.saved {
            return;
        }
        let instance = self.payload.instance.clone();
        let args = if text.is_empty() {
            vec![instance]
        } else {
            vec![instance, text]
        };
        cx.daemon().command("notes", "write", args);
    }

    fn typed(
        &mut self,
        _field: &Entity<TextField>,
        event: &TextEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            TextEvent::Changed if self.focus.is_focused(window) => {
                self.pause = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(PAUSE).await;
                    let _ = this.update(cx, |this, cx| this.save(cx));
                }));
            }
            TextEvent::Escape => window.blur(cx),
            _ => {}
        }
    }

    /// Takes the saved text from the payload, unless the note is being
    /// edited.
    fn take_saved(&mut self, window: &Window, cx: &mut Context<Self>) {
        let state = cx.daemon().state("notes").cloned();
        self.saved = self.payload.page(state.as_ref()).text;
        if !self.focus.is_focused(window) && self.field.read(cx).text() != self.saved {
            let saved = self.saved.clone();
            self.field.update(cx, |field, cx| field.set_text(saved, cx));
        }
    }
}

impl MochiView for Note {
    fn new(value: &Value, _init: ViewInit, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Daemon::watch_state("notes", cx);
        let field = cx.new(|cx| {
            let mut field = TextField::area(cx);
            field.set_placeholder(PLACEHOLDER, cx);
            field
        });
        let focus = field.read(cx).focus_handle(cx);
        let subscriptions = vec![
            cx.subscribe_in(&field, window, Self::typed),
            cx.on_focus(&focus, window, |this, _, cx| {
                this.field
                    .update(cx, |field, cx| field.set_placeholder("", cx));
            }),
            cx.on_blur(&focus, window, |this, _, cx| {
                this.field
                    .update(cx, |field, cx| field.set_placeholder(PLACEHOLDER, cx));
                this.save(cx);
            }),
        ];
        let mut note = Self {
            payload: payload(value),
            saved: String::new(),
            field,
            focus,
            pause: None,
            _subscriptions: subscriptions,
        };
        note.take_saved(window, cx);
        note
    }

    fn set_payload(&mut self, value: &Value, window: &mut Window, cx: &mut Context<Self>) {
        self.payload = payload(value);
        self.take_saved(window, cx);
        cx.notify();
    }

    /// It takes text, so the desktop gives it the keyboard on a click.
    fn wants_keyboard(&self) -> bool {
        true
    }
}

impl Render for Note {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The module's state changed without a new payload.
        let state = cx.daemon().state("notes").cloned();
        if self.payload.pages.is_none() && self.payload.page(state.as_ref()).text != self.saved {
            self.take_saved(window, cx);
        }
        let t = cx.theme();
        let title = self.title();
        let focus = self.focus.clone();
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(t.space_small)
            .when(!title.is_empty(), |el| {
                el.child(heading(&title, t).flex_none())
            })
            .child(
                div()
                    .id("note")
                    .flex_1()
                    .min_h_0()
                    .cursor_text()
                    // The whole note takes clicks, not only the lines written.
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        if !focus.is_focused(window) {
                            window.focus(&focus, cx);
                        }
                    })
                    .child(
                        scroll_area("lines")
                            .size_full()
                            .child(div().flex_none().w_full().child(self.field.clone())),
                    ),
            )
    }
}

use gpui::prelude::FluentBuilder as _;

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Note>(MODULE, "Note");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The module's state, `json!({ "pages": .. })` in
    /// `modules/notes/src/lib.rs`, with the widget's id and settings.
    #[test]
    fn the_payload_parses() {
        let parsed: Payload = payload(&json!({
            "pages": {
                "w2": { "text": "line one\nline two", "items": [] },
                "tour": { "text": "", "items": [{ "text": "Take the tour", "done": true }] }
            },
            "instance": "w2",
            "settings": { "title": "Ideas" }
        }));
        assert_eq!(parsed.page(None).text, "line one\nline two");
        assert_eq!(parsed.settings.title.as_deref(), Some("Ideas"));
    }

    #[test]
    fn the_page_falls_back_to_the_module_state() {
        let parsed: Payload = payload(&json!({ "instance": "w1", "settings": {} }));
        let state = json!({ "pages": { "w1": { "text": "Milk" } } });
        assert_eq!(parsed.page(Some(&state)).text, "Milk");
        assert_eq!(parsed.page(None), Page::default());
        let null: Payload = payload(&Value::Null);
        assert_eq!(null.page(None), Page::default());
    }
}
