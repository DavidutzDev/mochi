//! `Entry.qml`: a one-line text field. It shows `text`, and says
//! [`EntryEvent::Accepted`] with what was typed on Enter or when it loses
//! the keyboard. Escape puts `text` back. A `live` field says
//! [`EntryEvent::Edited`] on every keystroke too, like a search box, and
//! takes only Enter: leaving it isn't a choice.
//!
//! The owner keeps it as an `Entity<Entry>`, sets `text` with
//! [`Entry::set_text`] when its value changes, listens with `cx.subscribe`,
//! and sizes it: it fills the width it's given, `control_height` tall.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable, Hsla, IntoElement,
    ParentElement as _, Render, SharedString, Styled as _, Subscription, Window, div,
};
use mochi_ui_kit::text_field::{TextAlign, TextEvent, TextField};
use mochi_ui_kit::{ActiveTheme as _, Registry};

/// What an [`Entry`] tells its owner: QML's `accepted` and `edited`, and
/// the keys that aren't its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum EntryEvent {
    Accepted(String),
    Edited(String),
    /// Enter or Escape: whoever had the keyboard before may take it back.
    Done,
    /// The arrows, in a `live` field: they move in the list under it.
    Up,
    Down,
}

pub(crate) struct Entry {
    field: Entity<TextField>,
    /// The owner's text, which Escape puts back.
    text: String,
    live: bool,
    color: Option<Hsla>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<EntryEvent> for Entry {}

impl Focusable for Entry {
    fn focus_handle(&self, cx: &gpui::App) -> FocusHandle {
        self.field.read(cx).focus_handle(cx)
    }
}

impl Entry {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let field = cx.new(TextField::new);
        let events = cx.subscribe_in(&field, window, |this, field, event, window, cx| {
            match event {
                TextEvent::Changed => {
                    if this.live {
                        let text = field.read(cx).text().to_owned();
                        cx.emit(EntryEvent::Edited(text));
                    }
                }
                // A live field only takes Enter.
                TextEvent::Submit => {
                    if this.live {
                        let text = field.read(cx).text().to_owned();
                        cx.emit(EntryEvent::Accepted(text));
                    } else {
                        this.commit(cx);
                        cx.emit(EntryEvent::Done);
                    }
                }
                TextEvent::Escape => {
                    let text = this.text.clone();
                    field.update(cx, |field, cx| field.set_text(text, cx));
                    window.blur(cx);
                    cx.emit(EntryEvent::Done);
                }
                TextEvent::Up if this.live => cx.emit(EntryEvent::Up),
                TextEvent::Down if this.live => cx.emit(EntryEvent::Down),
                TextEvent::Up | TextEvent::Down => {}
            }
            cx.notify();
        });
        let focus = field.read(cx).focus_handle(cx);
        let blur = cx.on_blur(&focus, window, |this, _, cx| {
            if !this.live {
                this.commit(cx);
            }
            cx.notify();
        });
        let refocus = cx.on_focus(&focus, window, |_, _, cx| cx.notify());
        Self {
            field,
            text: String::new(),
            live: false,
            color: None,
            _subscriptions: vec![events, blur, refocus],
        }
    }

    /// QML's `text`: shown unless it's being typed in.
    pub(crate) fn set_text(
        &mut self,
        text: impl Into<String>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let text = text.into();
        self.text.clone_from(&text);
        // What was typed may read otherwise now, like "8" as "8 s".
        if !self.editing(window, cx) && self.field.read(cx).text() != text {
            self.field.update(cx, |field, cx| field.set_text(text, cx));
        }
    }

    pub(crate) fn set_placeholder(
        &mut self,
        text: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        let text = text.into();
        self.field
            .update(cx, |field, cx| field.set_placeholder(text, cx));
    }

    pub(crate) fn set_live(&mut self, live: bool) {
        self.live = live;
    }

    /// A click in it selects its text, for a value one replaces.
    pub(crate) fn set_selects_on_click(&mut self, on: bool, cx: &mut Context<Self>) {
        self.field
            .update(cx, |field, _| field.set_selects_on_click(on));
    }

    /// QML's `horizontalAlignment`.
    pub(crate) fn set_align(&mut self, align: TextAlign, cx: &mut Context<Self>) {
        self.field
            .update(cx, |field, cx| field.set_align(align, cx));
    }

    /// QML's `mono`: monospace, for colors and paths.
    pub(crate) fn set_mono(&mut self, mono: bool, cx: &mut Context<Self>) {
        let family = if mono {
            cx.theme().mono_family.clone()
        } else {
            cx.theme().font_family.clone()
        };
        self.field
            .update(cx, |field, cx| field.set_font_family(family, cx));
    }

    /// The box's fill, `raised` by default.
    pub(crate) fn set_color(&mut self, color: Hsla, cx: &mut Context<Self>) {
        self.color = Some(color);
        cx.notify();
    }

    /// Empties what's typed.
    pub(crate) fn clear(&mut self, cx: &mut Context<Self>) {
        self.field.update(cx, |field, cx| field.set_text("", cx));
    }

    /// Gives it the keyboard, with everything in it selected.
    pub(crate) fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.field.update(cx, |field, cx| {
            field.focus(window, cx);
            field.select_all(cx);
        });
    }

    /// Says `accepted` when what's typed differs from `text`.
    pub(crate) fn commit(&mut self, cx: &mut Context<Self>) {
        let typed = self.field.read(cx).text().to_owned();
        if typed != self.text {
            self.text.clone_from(&typed);
            cx.emit(EntryEvent::Accepted(typed));
        }
    }

    /// QML's `editing`: the field has the keyboard.
    pub(crate) fn editing(&self, window: &Window, cx: &gpui::App) -> bool {
        self.field.read(cx).is_focused(window)
    }
}

impl Render for Entry {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let focused = self.editing(window, cx);
        div()
            .w_full()
            .h(t.control_height)
            .flex()
            .items_center()
            .px(t.space_small)
            .overflow_hidden()
            .rounded(t.radius_control)
            .bg(self.color.unwrap_or(t.raised))
            .when(focused, |el| el.border_1().border_color(t.accent))
            .child(self.field.clone())
    }
}

/// A component, not a view the daemon names.
pub(crate) fn register(_reg: &mut Registry) {}
