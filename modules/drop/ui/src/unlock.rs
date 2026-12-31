//! Asks for an archive's password, in place of the actions. Enter tries it,
//! Tab goes round the field and the buttons, Cancel goes back to the
//! actions and Escape closes the panel.

use gpui::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable as _, Global,
    InteractiveElement as _, IntoElement, KeyBinding, ParentElement as _, Render, Styled as _,
    Subscription, Window, actions, div, prelude::FluentBuilder as _, px,
};
use mochi_ui_kit::button::{Tone, button};
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::text_field::{TextEvent, TextField};
use mochi_ui_kit::{ActiveTheme as _, DaemonExt as _};
use serde::Deserialize;

use crate::actions::{close, column, note};

actions!(drop_unlock, [Next, Previous]);

/// The key context around the form, where Tab stays in it.
const CONTEXT: &str = "DropUnlock";

/// Set once Tab is bound.
struct Bound;
impl Global for Bound {}

/// `password` in `payload`, in `modules/drop/src/lib.rs`.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Ask {
    archive: String,
    /// The last password didn't open it.
    wrong: bool,
    /// Into another archive, which won't have a password.
    converting: bool,
    /// Another number each time it asks.
    tries: u64,
}

impl Ask {
    fn button(&self) -> &'static str {
        if self.converting {
            "Convert"
        } else {
            "Extract"
        }
    }
}

pub(crate) struct Unlock {
    ask: Ask,
    field: Entity<TextField>,
    /// Whether the password shows in the clear.
    revealed: bool,
    /// Sent, until the module says how it went.
    trying: bool,
    show: FocusHandle,
    cancel: FocusHandle,
    go: FocusHandle,
    _subscription: Subscription,
}

impl Unlock {
    pub(crate) fn new(ask: Ask, window: &mut Window, cx: &mut Context<Self>) -> Self {
        if !cx.has_global::<Bound>() {
            cx.set_global(Bound);
            cx.bind_keys([
                KeyBinding::new("tab", Next, Some(CONTEXT)),
                KeyBinding::new("shift-tab", Previous, Some(CONTEXT)),
            ]);
        }
        let size = f32::from(cx.theme().text_body);
        let field = cx.new(|cx| {
            let mut field = TextField::new(cx);
            field.set_placeholder("Password", cx);
            field.set_masked(true, cx);
            field.set_text_size(size, cx);
            field
        });
        field.update(cx, |field, cx| field.focus(window, cx));
        let subscription = cx.subscribe(&field, |this, _, event, cx| match event {
            TextEvent::Changed => cx.notify(),
            TextEvent::Submit => this.submit(cx),
            TextEvent::Escape => close(cx),
            TextEvent::Up | TextEvent::Down => {}
        });
        Self {
            ask,
            field,
            revealed: false,
            trying: false,
            show: cx.focus_handle(),
            cancel: cx.focus_handle(),
            go: cx.focus_handle(),
            _subscription: subscription,
        }
    }

    /// Asks again: for the same archive with what was typed selected, to
    /// type over or to correct, or for the next one with nothing in it.
    pub(crate) fn ask(&mut self, ask: Ask, window: &mut Window, cx: &mut Context<Self>) {
        if ask == self.ask {
            return;
        }
        let same = ask.archive == self.ask.archive && ask.wrong;
        self.ask = ask;
        self.trying = false;
        self.field.update(cx, |field, cx| {
            if same {
                field.select_all(cx);
            } else {
                field.set_text("", cx);
            }
            field.focus(window, cx);
        });
        cx.notify();
    }

    fn ready(&self, cx: &App) -> bool {
        !self.trying && !self.field.read(cx).text().is_empty()
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        if !self.ready(cx) {
            return;
        }
        let password = self.field.read(cx).text().to_owned();
        cx.daemon().command("drop", "password", [password]);
        self.trying = true;
        cx.notify();
    }

    fn turn(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let mut stops = vec![self.field.focus_handle(cx), self.show.clone()];
        if !self.trying {
            stops.push(self.cancel.clone());
        }
        if self.ready(cx) {
            stops.push(self.go.clone());
        }
        let at = stops.iter().position(|stop| stop.is_focused(window));
        window.focus(&stops[next(at, stops.len(), back)], cx);
    }
}

/// The stop after `at`, or before it, going round. From elsewhere, the
/// first.
fn next(at: Option<usize>, count: usize, back: bool) -> usize {
    match at {
        Some(at) if back => (at + count - 1) % count,
        Some(at) => (at + 1) % count,
        None => 0,
    }
}

impl Render for Unlock {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ready = self.ready(cx);
        let focused = self.field.read(cx).is_focused(window);
        let t = cx.theme();
        let title = t
            .text(format!("Password for {}", self.ask.archive))
            .w(column(t) - t.control_height)
            .flex_none()
            .overflow_hidden()
            .text_ellipsis_middle()
            .text_size(t.text_title)
            .font_weight(t.weight_title);
        let reveal = button("reveal")
            .text(if self.revealed { "Hide" } else { "Show" })
            .tone(Tone::Ghost)
            .focusable(self.show.clone())
            .on_click(cx.listener(|this, _, _, cx| {
                this.revealed = !this.revealed;
                let masked = !this.revealed;
                this.field
                    .update(cx, |field, cx| field.set_masked(masked, cx));
                cx.notify();
            }));
        let field = div()
            .flex_none()
            .w_full()
            // design: the same 40 pixel pill as the network's password
            .h(px(40.))
            .rounded(px(20.))
            .bg(t.surface)
            .border_2()
            .border_color(if focused { t.accent } else { t.surface })
            .flex()
            .items_center()
            .pl(t.space_medium)
            .pr(t.space_tiny)
            .gap(t.space_small)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .child(self.field.clone()),
            )
            .child(reveal);
        let buttons = div()
            .flex()
            .justify_end()
            .gap(t.space_small)
            .child(
                button("cancel")
                    .text("Cancel")
                    .tone(Tone::Ghost)
                    .disabled(self.trying)
                    .focusable(self.cancel.clone())
                    .on_click(|_, _, cx| {
                        cx.daemon().command("drop", "stop", [] as [&str; 0]);
                    }),
            )
            .child(
                button("unlock")
                    .text(if self.trying {
                        "Trying…"
                    } else {
                        self.ask.button()
                    })
                    .tone(Tone::Accent)
                    .disabled(!ready)
                    .focusable(self.go.clone())
                    .on_click(cx.listener(|this, _, _, cx| this.submit(cx))),
            );
        div()
            .key_context(CONTEXT)
            .on_action(cx.listener(|this, _: &Next, window, cx| this.turn(false, window, cx)))
            .on_action(cx.listener(|this, _: &Previous, window, cx| this.turn(true, window, cx)))
            .flex()
            .flex_col()
            .gap(t.space_medium)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(t.space_small)
                    .child(symbol("lock").color(t.accent))
                    .child(title),
            )
            .child(field)
            .when(self.ask.wrong && !self.trying, |form| {
                let said = "The password didn't work. Try it again.";
                form.child(note("error", t.danger, said, t.danger, column(t), t))
            })
            .when(self.ask.converting, |form| {
                let said = "The new archive won't have a password.";
                form.child(note("info", t.muted, said, t.muted, column(t), t))
            })
            .child(buttons)
    }
}

#[cfg(test)]
mod tests {
    use mochi_ui_kit::payload;
    use serde_json::json;

    use super::*;

    #[test]
    fn the_payload_parses() {
        let ask: Ask = payload(&json!({
            "archive": "photos.7z", "wrong": true, "converting": false, "tries": 3
        }));
        assert!(ask.wrong && ask.archive == "photos.7z");
        assert_eq!(ask.button(), "Extract");
        let ask: Ask = payload(&json!({ "archive": "photos.7z", "converting": true }));
        assert_eq!(ask.button(), "Convert");
    }

    #[test]
    fn tab_goes_round() {
        assert_eq!(next(Some(0), 4, false), 1);
        assert_eq!(next(Some(3), 4, false), 0);
        assert_eq!(next(Some(0), 4, true), 3);
        assert_eq!(next(None, 4, true), 0);
    }
}
