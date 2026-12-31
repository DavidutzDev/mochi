//! `Editor.qml`: a section as TOML, every option at its value. Save checks
//! it first and shows what's wrong instead of changing anything.
//!
//! The panel builds one when TOML is clicked, after asking the module with
//! `settings text <path>`, and hands it what comes back with
//! [`Editor::set_sent`] and the error with [`Editor::set_error`]. It says
//! [`EditorEvent::Closed`] on Cancel or Escape. What was typed stays until
//! the panel drops the editor, also when the daemon refuses it.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AppContext as _, Context, Entity, EventEmitter, Focusable as _, InteractiveElement as _,
    IntoElement, KeyDownEvent, ParentElement as _, Render, Styled as _, Subscription, Window, div,
};
use mochi_ui_kit::button::{Tone, button};
use mochi_ui_kit::scroll::scroll_area;
use mochi_ui_kit::text_field::{TextArea, TextEvent, TextField};
use mochi_ui_kit::{ActiveTheme as _, DaemonExt as _, Registry};

use crate::shared::Sent;

/// What the editor tells the panel: QML's `closed`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EditorEvent {
    Closed,
}

pub(crate) struct Editor {
    /// The section's path, like `config.module.osd`.
    path: String,
    area: Entity<TextArea>,
    error: String,
    /// Typed in: what the module sends again no longer replaces it.
    dirty: bool,
    /// Set while the text comes from the module, not from typing.
    filling: bool,
    /// Whether it took the keyboard yet.
    focused: bool,
    _events: Subscription,
}

impl EventEmitter<EditorEvent> for Editor {}

impl Editor {
    pub(crate) fn new(
        path: impl Into<String>,
        sent: Option<&Sent>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let area = cx.new(|cx| {
            let mut area = TextField::area(cx);
            area.set_font_family(cx.theme().mono_family.clone(), cx);
            area
        });
        let events = cx.subscribe_in(&area, window, |this, area, event, window, cx| match event {
            TextEvent::Changed => {
                if !this.filling && area.read(cx).is_focused(window) {
                    this.dirty = true;
                }
            }
            TextEvent::Escape => cx.emit(EditorEvent::Closed),
            TextEvent::Submit | TextEvent::Up | TextEvent::Down => {}
        });
        let mut editor = Self {
            path: path.into(),
            area,
            error: String::new(),
            dirty: false,
            filling: false,
            focused: false,
            _events: events,
        };
        editor.fill(sent, cx);
        editor
    }

    /// What the module sent for it: `{path, text}`, or none until it comes.
    pub(crate) fn set_sent(&mut self, sent: Option<&Sent>, cx: &mut Context<Self>) {
        if !self.dirty {
            self.fill(sent, cx);
        }
    }

    fn fill(&mut self, sent: Option<&Sent>, cx: &mut Context<Self>) {
        let Some(sent) = sent.filter(|sent| sent.path == self.path) else {
            return;
        };
        let text = sent.text.clone();
        self.filling = true;
        self.area.update(cx, |area, cx| area.set_text(text, cx));
        self.filling = false;
    }

    pub(crate) fn set_error(&mut self, error: impl Into<String>, cx: &mut Context<Self>) {
        let error = error.into();
        if error != self.error {
            self.error = error;
            cx.notify();
        }
    }

    /// The text as it is now, for the module to check and take.
    fn save(&self, cx: &mut Context<Self>) {
        let text = self.area.read(cx).text().to_owned();
        cx.daemon()
            .command("settings", "edit", [self.path.clone(), text]);
    }

    /// `[module.osd]` for config.module.osd, `[colors]` for theme.colors.
    fn table(&self) -> String {
        table_of(&self.path)
    }

    fn file(&self) -> &'static str {
        file_of(&self.path)
    }
}

fn table_of(path: &str) -> String {
    path.split('.').skip(1).collect::<Vec<_>>().join(".")
}

fn file_of(path: &str) -> &'static str {
    if path.starts_with("theme.") {
        "theme.toml"
    } else {
        "config.toml"
    }
}

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Takes the keyboard once it's shown, as `Qt.callLater(forceActiveFocus)`.
        if !self.focused {
            self.focused = true;
            let focus = self.area.focus_handle(cx);
            window.focus(&focus, cx);
        }
        let t = cx.theme().legible();
        let focused = self.area.read(cx).is_focused(window);
        let caption = format!(
            "The [{}] table of {}, every option at its value. Options you remove go back to what your files say.",
            self.table(),
            self.file()
        );
        let this = cx.entity();
        div()
            .id("settings-editor")
            .size_full()
            .flex()
            .flex_col()
            .gap(t.space_small)
            // Ctrl+S saves, as anywhere else.
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                let keys = &event.keystroke;
                if keys.key == "s" && keys.modifiers.control {
                    this.save(cx);
                    cx.stop_propagation();
                }
            }))
            .child(
                t.text(caption)
                    .flex_none()
                    .whitespace_normal()
                    .text_size(t.text_caption)
                    .text_color(t.muted),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .rounded(t.radius_field)
                    .bg(t.surface)
                    .when(focused, |el| el.border_1().border_color(t.accent))
                    .p(t.space_medium)
                    .child(
                        scroll_area("settings-editor-text")
                            .size_full()
                            .fade_color(t.surface)
                            .child(div().flex_none().w_full().child(self.area.clone())),
                    ),
            )
            .when(!self.error.is_empty(), |el| {
                // TOML's errors point at a column with a caret.
                el.child(
                    t.text(self.error.clone())
                        .flex_none()
                        .whitespace_normal()
                        .text_size(t.text_caption)
                        .text_color(t.danger),
                )
            })
            .child(
                div()
                    .flex_none()
                    .flex()
                    .justify_end()
                    .gap(t.space_small)
                    .child(
                        button("settings-editor-cancel")
                            .text("Cancel")
                            .tone(Tone::Ghost)
                            .on_click({
                                let this = this.clone();
                                move |_, _, cx| {
                                    this.update(cx, |_, cx| cx.emit(EditorEvent::Closed))
                                }
                            }),
                    )
                    .child(
                        button("settings-editor-save")
                            .text("Save")
                            .icon("check")
                            .tone(Tone::Accent)
                            .on_click(move |_, _, cx| this.update(cx, |this, cx| this.save(cx))),
                    ),
            )
    }
}

/// A component, not a view the daemon names.
pub(crate) fn register(_reg: &mut Registry) {}

#[cfg(test)]
mod tests {
    use super::*;

    /// Editor.qml's `table` and `file`.
    #[test]
    fn the_caption_names_the_table_and_its_file() {
        assert_eq!(table_of("config.module.osd"), "module.osd");
        assert_eq!(table_of("theme.colors"), "colors");
        assert_eq!(table_of("config"), "");
        assert_eq!(file_of("theme.colors"), "theme.toml");
        assert_eq!(file_of("config.module.osd"), "config.toml");
        // "theme" alone isn't under theme., as `startsWith("theme.")`.
        assert_eq!(file_of("theme"), "config.toml");
    }
}
