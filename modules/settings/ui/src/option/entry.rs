//! A local stand-in for `Entry.qml`, which U15 ports in `src/entry.rs`.
//! At the merge, `Option` and `ColorPopover` switch to U15's `Entry` and
//! this file goes.
//!
//! A one-line text field: shows `text`, and says [`EntryEvent::Accepted`]
//! with what was typed on Enter or when it loses focus. Escape puts `text`
//! back. A `live` field says [`EntryEvent::Edited`] on every keystroke and
//! accepts only on Enter.

use gpui::{
    AppContext as _, Context, Entity, EventEmitter, Focusable as _, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, SharedString, Styled as _, Subscription, Window, div,
};
use mochi_ui_kit::ActiveTheme as _;
use mochi_ui_kit::text_field::{TextEvent, TextField};

/// What an [`Entry`] tells its owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum EntryEvent {
    Accepted(String),
    Edited(String),
}

pub(crate) struct Entry {
    input: Entity<TextField>,
    /// The owner's text, which the field shows while it isn't being edited.
    text: String,
    live: bool,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<EntryEvent> for Entry {}

impl Entry {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(TextField::new);
        let focus = input.read(cx).focus_handle(cx);
        let subscriptions = vec![
            cx.subscribe_in(&input, window, |this, input, event, window, cx| match event {
                TextEvent::Changed => {
                    cx.notify();
                    if this.live {
                        let text = input.read(cx).text().to_owned();
                        cx.emit(EntryEvent::Edited(text));
                    }
                }
                TextEvent::Submit => {
                    if this.live {
                        let text = input.read(cx).text().to_owned();
                        cx.emit(EntryEvent::Accepted(text));
                    } else {
                        this.commit(cx);
                    }
                }
                TextEvent::Escape => {
                    let text = this.text.clone();
                    input.update(cx, |input, cx| input.set_text(text, cx));
                    window.blur(cx);
                }
                TextEvent::Up | TextEvent::Down => {}
            }),
            cx.on_blur(&focus, window, |this, _, cx| {
                if !this.live {
                    this.commit(cx);
                }
                cx.notify();
            }),
            cx.on_focus(&focus, window, |_, _, cx| cx.notify()),
        ];
        Self {
            input,
            text: String::new(),
            live: false,
            _subscriptions: subscriptions,
        }
    }

    /// Says `accepted` when the field holds something new.
    fn commit(&mut self, cx: &mut Context<Self>) {
        let typed = self.input.read(cx).text().to_owned();
        if typed != self.text {
            cx.emit(EntryEvent::Accepted(typed));
        }
    }

    /// The owner's text: shown unless the field is being edited.
    pub fn set_text(&mut self, text: &str, window: &Window, cx: &mut Context<Self>) {
        if self.text == text {
            return;
        }
        self.text = text.to_owned();
        if !self.input.read(cx).is_focused(window) {
            let text = self.text.clone();
            self.input.update(cx, |input, cx| input.set_text(text, cx));
        }
    }

    pub fn set_placeholder(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        let text = text.into();
        self.input
            .update(cx, |input, cx| input.set_placeholder(text, cx));
    }

    pub fn set_live(&mut self, live: bool) {
        self.live = live;
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| input.set_text("", cx));
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        let focus = self.input.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
    }
}

impl Render for Entry {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let focused = self.input.read(cx).is_focused(window);
        div()
            .id("entry")
            .flex()
            .items_center()
            .size_full()
            .h(t.control_height)
            .px(t.space_small)
            .rounded(t.radius_control)
            .bg(t.raised)
            .border_1()
            .border_color(if focused { t.accent } else { gpui::transparent_black() })
            .overflow_hidden()
            .child(self.input.clone())
    }
}
