//! `Prompt.qml`: asks for a password the session needs, for one of:
//!
//! - polkit, when an app wants an admin action, like pkexec, systemctl or a
//!   settings app. It says which app asks and why, and for pkexec the
//!   command. When several users may allow it, a choice picks who types.
//!   polkit's own helper checks the password; a wrong one clears the field
//!   and says so.
//! - gnome-keyring, to unlock a keyring, to set a new one's password, typed
//!   twice, or for an SSH key's passphrase gcr's agent needs. It shows what
//!   the keyring says, with its choice to tick, like unlocking at login; a
//!   question without a password is a yes or no.
//! - sudo -A or ssh, through `mochi askpass`: what they ask, in their words.
//!   For an SSH key's passphrase, a choice of how long the key stays in the
//!   agent. ssh's yes or no questions are such, and its notices, like
//!   touching a security key, only show.
//!
//! Enter answers, Escape or Cancel declines.

use std::sync::Once;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _,
    IntoElement, KeyBinding, ParentElement as _, Render, Styled as _, Subscription, Window,
    actions, div, px,
};
use mochi_ui_kit::button::{Tone, button};
use mochi_ui_kit::daemon::EventKind;
use mochi_ui_kit::edge_light::edge_light;
use mochi_ui_kit::list_row::list_row;
use mochi_ui_kit::segmented::{SegmentOption, segmented};
use mochi_ui_kit::small::panel_header;
use mochi_ui_kit::switch::switch;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::text_field::{self, TextEvent, TextField};
use mochi_ui_kit::theme::LINE_HEIGHT;
use mochi_ui_kit::ticker::Ticker;
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, Theme, Value, ViewInit, payload,
};
use serde::Deserialize;

use crate::MODULE;

actions!(mochi_auth, [Answer, NextField]);

/// The key context the prompt sets.
const CONTEXT: &str = "AuthPrompt";

/// Enter answers from anywhere in the prompt (a question has no field), and
/// Tab goes from one password field to the other. Bound once per app.
fn bind_keys(cx: &mut App) {
    static BOUND: Once = Once::new();
    BOUND.call_once(|| {
        cx.bind_keys([
            KeyBinding::new("enter", Answer, Some(CONTEXT)),
            KeyBinding::new("tab", NextField, Some(CONTEXT)),
        ]);
    });
}

/// What `payload()` and `notice()` in `modules/auth/src/prompt.rs` send.
#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
struct Payload {
    id: Option<Value>,
    kind: Option<String>,
    app: Option<String>,
    title: Option<String>,
    message: Option<String>,
    description: Option<String>,
    command: Option<String>,
    privileged: bool,
    doubt: Option<String>,
    users: Vec<String>,
    user: Option<String>,
    choice: bool,
    checking: bool,
    error: Option<String>,
    tries_left: Option<i64>,
    confirm: bool,
    keep: Option<String>,
    password_new: bool,
    choice_label: Option<String>,
    continue_label: Option<String>,
    cancel_label: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Polkit,
    Keyring,
    Askpass,
    Notice,
}

impl Payload {
    fn kind(&self) -> Kind {
        match self.kind.as_deref().unwrap_or("polkit") {
            "keyring" => Kind::Keyring,
            "askpass" => Kind::Askpass,
            "notice" => Kind::Notice,
            _ => Kind::Polkit,
        }
    }

    /// A yes or no, or a notice: no password to type.
    fn question(&self) -> bool {
        let kind = self.kind();
        kind == Kind::Notice || (matches!(kind, Kind::Keyring | Kind::Askpass) && self.confirm)
    }

    /// A new keyring's password, typed twice.
    fn twice(&self) -> bool {
        self.kind() == Kind::Keyring && !self.question() && self.password_new
    }

    fn error(&self) -> &str {
        self.error.as_deref().unwrap_or_default()
    }
}

/// A program's prompt, without the colon it ends on.
fn asked(text: &str) -> String {
    let text = text.trim();
    text.strip_suffix(':').unwrap_or(text).to_owned()
}

/// The header's icon.
fn icon(p: &Payload, keep: &str) -> &'static str {
    let kind = p.kind();
    if kind == Kind::Keyring || (kind == Kind::Askpass && !keep.is_empty()) {
        "key"
    } else if kind == Kind::Notice {
        "fingerprint"
    } else if kind == Kind::Askpass {
        "password"
    } else {
        "admin_panel_settings"
    }
}

/// The header's title.
fn title(p: &Payload, keep: &str) -> String {
    let app = p.app.as_deref().unwrap_or_default();
    let named = |with: String, without: &str| {
        if app.is_empty() {
            without.to_owned()
        } else {
            with
        }
    };
    match p.kind() {
        Kind::Keyring => p
            .title
            .clone()
            .or_else(|| p.message.clone())
            .unwrap_or_else(|| "The keyring needs a password".to_owned()),
        Kind::Notice => named(app.to_owned(), "A notice"),
        Kind::Askpass if p.question() => named(format!("{app} asks"), "A question"),
        Kind::Askpass if !keep.is_empty() => named(
            format!("{app} needs the key's passphrase"),
            "A key's passphrase is needed",
        ),
        Kind::Askpass => named(format!("{app} needs a password"), "A password is needed"),
        Kind::Polkit => named(
            format!("{app} needs an admin password"),
            "An admin password is needed",
        ),
    }
}

/// Why: polkit's reason, the keyring's message under its title, or what
/// sudo or ssh asks.
fn reason(p: &Payload) -> String {
    match p.kind() {
        Kind::Keyring if p.title.is_some() => p.message.clone().unwrap_or_default(),
        Kind::Keyring => String::new(),
        Kind::Askpass | Kind::Notice => asked(p.message.as_deref().unwrap_or_default()),
        Kind::Polkit => p.message.clone().unwrap_or_default(),
    }
}

/// More: the command that asks, as the kernel says it, like what pkexec or
/// sudo would run, or the keyring's description.
fn detail(p: &Payload) -> String {
    if p.kind() == Kind::Keyring {
        return p.description.clone().unwrap_or_default();
    }
    let command = p.command.clone().unwrap_or_default();
    if !command.is_empty() && p.privileged {
        format!("{command} · runs as root")
    } else {
        command
    }
}

/// What went wrong, in words, with what's left.
fn error_text(p: &Payload) -> String {
    let left = p.tries_left.unwrap_or(0);
    if p.kind() != Kind::Keyring && left == 1 {
        format!("{} One try left.", p.error())
    } else {
        p.error().to_owned()
    }
}

fn placeholder(p: &Payload, user: &str) -> String {
    if p.twice() {
        "New password".to_owned()
    } else if p.kind() == Kind::Keyring {
        "Password".to_owned()
    } else if !user.is_empty() {
        format!("Password for {user}")
    } else {
        "Password".to_owned()
    }
}

fn cancel_text(p: &Payload) -> String {
    if p.kind() == Kind::Askpass && p.question() {
        "No".to_owned()
    } else {
        p.cancel_label
            .clone()
            .unwrap_or_else(|| "Cancel".to_owned())
    }
}

fn answer_text(p: &Payload) -> String {
    if p.checking {
        return "Checking".to_owned();
    }
    match p.kind() {
        Kind::Notice => "OK".to_owned(),
        Kind::Keyring => p
            .continue_label
            .clone()
            .unwrap_or_else(|| if p.question() { "Continue" } else { "Unlock" }.to_owned()),
        Kind::Askpass => if p.question() { "Yes" } else { "Continue" }.to_owned(),
        Kind::Polkit => "Authenticate".to_owned(),
    }
}

/// The answer as `JSON.stringify` wrote it in QML: the same keys in the
/// same order, and no `id` when the payload had none.
fn answer_json(id: Option<&Value>, user: &str, password: &str, choice: bool, keep: &str) -> String {
    let text = |s: &str| serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_owned());
    let id = id
        .filter(|id| !id.is_null())
        .map(|id| format!("\"id\":{id},"))
        .unwrap_or_default();
    format!(
        "{{{id}\"user\":{},\"password\":{},\"choice\":{choice},\"keep\":{},\"accept\":true}}",
        text(user),
        text(password),
        text(keep)
    )
}

/// How long an SSH key stays in the agent once added.
fn keep_options() -> Vec<SegmentOption> {
    vec![
        SegmentOption::new("until-locked", "Until locked"),
        SegmentOption::new("1h", "1 h"),
        SegmentOption::new("4h", "4 h"),
        SegmentOption::new("8h", "8 h"),
        SegmentOption::new("until-logout", "Logout"),
    ]
}

/// Which of the two fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Which {
    First,
    Confirm,
}

pub(crate) struct Prompt {
    payload: Payload,
    /// `user`, `keep` and `choice` follow the payload until picked here.
    user: Option<String>,
    keep: Option<String>,
    choice: Option<bool>,
    field: Entity<TextField>,
    confirm: Entity<TextField>,
    /// The prompt itself takes the keyboard for a question, which has no
    /// field.
    focus: FocusHandle,
    /// The passwords show as typed, from the Show button.
    shown: bool,
    /// The keyboard goes where it belongs at the next frame.
    want_focus: bool,
    ticker: Ticker,
    _events: [Subscription; 2],
}

impl Prompt {
    fn user(&self) -> String {
        self.user
            .clone()
            .or_else(|| self.payload.user.clone())
            .unwrap_or_default()
    }

    fn keep(&self) -> String {
        self.keep
            .clone()
            .or_else(|| self.payload.keep.clone())
            .unwrap_or_default()
    }

    fn choice(&self) -> bool {
        self.choice.unwrap_or(self.payload.choice)
    }

    fn matching(&self, cx: &App) -> bool {
        !self.payload.twice() || self.field.read(cx).text() == self.confirm.read(cx).text()
    }

    fn ready(&self, cx: &App) -> bool {
        !self.payload.checking
            && (self.payload.question()
                || (!self.field.read(cx).text().is_empty() && self.matching(cx)))
    }

    fn answer(&mut self, cx: &mut Context<Self>) {
        if !self.ready(cx) {
            return;
        }
        if self.payload.kind() == Kind::Notice {
            cx.daemon().event(EventKind::Dismiss);
            return;
        }
        let password = if self.payload.question() {
            String::new()
        } else {
            self.field.read(cx).text().to_owned()
        };
        let json = answer_json(
            self.payload.id.as_ref(),
            &self.user(),
            &password,
            self.choice(),
            &self.keep(),
        );
        cx.daemon().command(MODULE, "answer", [json]);
    }

    fn focus_field(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.payload.question() || self.payload.checking {
            window.focus(&self.focus, cx);
        } else {
            self.field.update(cx, |field, cx| field.focus(window, cx));
        }
    }

    fn on_field(&mut self, event: &TextEvent, cx: &mut Context<Self>) {
        match event {
            TextEvent::Changed => cx.notify(),
            TextEvent::Submit => self.answer(cx),
            TextEvent::Escape => cx.daemon().event(EventKind::Dismiss),
            TextEvent::Up | TextEvent::Down => {}
        }
    }

    /// Tab in a field goes to the other one when it shows; elsewhere it
    /// moves the focus as usual.
    fn next_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let in_field = self.field.read(cx).is_focused(window);
        let in_confirm = self.confirm.read(cx).is_focused(window);
        if in_field {
            if self.payload.twice() {
                self.confirm.update(cx, |field, cx| field.focus(window, cx));
            }
        } else if in_confirm {
            self.field.update(cx, |field, cx| field.focus(window, cx));
        } else {
            window.focus_next(cx);
        }
    }

    /// One line to type a secret in, in a pill.
    fn secret(&self, which: Which, t: &Theme, window: &Window, cx: &App) -> AnyElement {
        let field = match which {
            Which::First => &self.field,
            Which::Confirm => &self.confirm,
        };
        let focused = field.read(cx).is_focused(window);
        let enabled = !self.payload.checking;
        div()
            .id(match which {
                Which::First => "field",
                Which::Confirm => "confirm",
            })
            .relative()
            .flex_none()
            .w_full()
            .h(px(40.)) // design: Prompt.qml's Secret
            .rounded(px(20.))
            .bg(t.surface)
            .when(focused, |el| el.border_2().border_color(t.accent))
            .when(!enabled, |el| el.opacity(0.6))
            .flex()
            .items_center()
            .pl(t.space_medium)
            .pr(t.space_large)
            .child(symbol("lock").size(18.).color(t.muted)) // design: Prompt.qml's lock
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .ml(t.space_small)
                    .overflow_hidden()
                    .child(field.clone()),
            )
            // A field that waits for polkit takes no clicks.
            .when(!enabled, |el| {
                el.child(div().absolute().inset_0().occlude())
            })
            .into_any_element()
    }

    /// A wrapped line in `color`, caption or body sized.
    fn words(text: String, size: gpui::Pixels, color: gpui::Hsla, t: &Theme) -> gpui::Div {
        div()
            .w_full()
            .font_family(t.font_family.clone())
            .line_height(gpui::relative(LINE_HEIGHT))
            .text_size(size)
            .text_color(color)
            .child(text)
    }

    /// A symbol and a wrapped caption beside it, in `danger`.
    fn alert(name: &'static str, text: String, t: &Theme) -> AnyElement {
        div()
            .w_full()
            .flex()
            .items_center()
            .gap(t.space_small)
            .child(
                div()
                    .flex_none()
                    .child(symbol(name).size(16.).color(t.danger)),
            ) // design: Prompt.qml's alert symbols
            .child(
                Self::words(text, t.text_caption, t.danger, t)
                    .flex_1()
                    .min_w_0(),
            )
            .into_any_element()
    }

    fn sync_fields(&mut self, cx: &mut Context<Self>) {
        let placeholder = placeholder(&self.payload, &self.user());
        let masked = !self.shown;
        for (field, hint) in [
            (&self.field, placeholder),
            (&self.confirm, "The same again".to_owned()),
        ] {
            field.update(cx, |field, cx| {
                field.set_placeholder(hint, cx);
                field.set_masked(masked, cx);
            });
        }
    }

    /// A new payload: a new prompt starts empty with the keyboard in its
    /// field; a wrong password clears the field.
    fn take(&mut self, next: Payload, cx: &mut Context<Self>) {
        let was_checking = self.payload.checking;
        let new_prompt = next.id != self.payload.id;
        let new_error = next.error() != self.payload.error();
        let keyring = next.kind() == Kind::Keyring;
        let error = !next.error().is_empty();
        self.payload = next;
        if new_prompt {
            self.field.update(cx, |field, cx| field.set_text("", cx));
            self.confirm.update(cx, |field, cx| field.set_text("", cx));
            self.want_focus = true;
        }
        if new_error && error && !keyring {
            self.field.update(cx, |field, cx| field.set_text("", cx));
            self.want_focus = true;
        }
        // Waiting for polkit, the field takes no typing; after, it does again.
        self.want_focus |= self.payload.checking || was_checking;
        self.sync_fields(cx);
        cx.notify();
    }
}

impl MochiView for Prompt {
    fn new(value: &Value, _init: ViewInit, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        bind_keys(cx);
        let body = f32::from(cx.theme().text_body);
        let make = |cx: &mut Context<Self>| {
            cx.new(|cx| {
                let mut field = TextField::new(cx);
                field.set_text_size(body, cx);
                field.set_masked(true, cx);
                field
            })
        };
        let field = make(cx);
        let confirm = make(cx);
        let events = [
            cx.subscribe(&field, |this, _, event, cx| this.on_field(event, cx)),
            cx.subscribe(&confirm, |this, _, event, cx| this.on_field(event, cx)),
        ];
        let mut prompt = Self {
            payload: payload(value),
            user: None,
            keep: None,
            choice: None,
            field,
            confirm,
            focus: cx.focus_handle(),
            shown: false,
            want_focus: true,
            ticker: Ticker::new(),
            _events: events,
        };
        prompt.sync_fields(cx);
        prompt
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.take(payload(value), cx);
    }
}

impl Render for Prompt {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.want_focus {
            self.want_focus = false;
            cx.on_next_frame(window, |this, window, cx| this.focus_field(window, cx));
        }
        let p = &self.payload;
        self.ticker.set_running(p.checking, cx);
        let ticks = self.ticker.now(cx);
        let t = cx.theme().clone();
        let kind = p.kind();
        let question = p.question();
        let twice = p.twice();
        let keep = self.keep();
        let user = self.user();
        let ready = self.ready(cx);
        let matching = self.matching(cx);
        let confirm_typed = !self.confirm.read(cx).text().is_empty();
        let this = cx.entity();

        let header = panel_header("header", title(p, &keep)).icon(icon(p, &keep));
        let reason = reason(p);
        let detail = detail(p);
        let doubt = p.doubt.clone().unwrap_or_default();
        let error = p.error().to_owned();
        let choice_label = p.choice_label.clone().unwrap_or_default();

        let users = (p.users.len() > 1).then(|| {
            let options = p
                .users
                .iter()
                .map(|name| SegmentOption::new(name.clone(), name.clone()).icon("person"))
                .collect();
            let this = this.clone();
            segmented("users", options, user.clone())
                .w_full()
                .h(t.control_height)
                .on_pick(move |value, window, cx| {
                    let value = value.to_owned();
                    this.update(cx, |this, cx| {
                        this.user = Some(value);
                        this.sync_fields(cx);
                        this.field.update(cx, |field, cx| field.focus(window, cx));
                        cx.notify();
                    });
                })
        });

        let keep_picker = (kind == Kind::Askpass && !keep.is_empty()).then(|| {
            let this = this.clone();
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(t.space_small)
                .child(Self::words(
                    "Keep the key".to_owned(),
                    t.text_caption,
                    t.muted,
                    &t,
                ))
                .child(
                    segmented("keep", keep_options(), keep.clone())
                        .w_full()
                        .h(t.control_height)
                        .on_pick(move |value, window, cx| {
                            let value = value.to_owned();
                            this.update(cx, |this, cx| {
                                this.keep = Some(value);
                                this.field.update(cx, |field, cx| field.focus(window, cx));
                                cx.notify();
                            });
                        }),
                )
        });

        // SwitchRow, built here so it fills the column (requests/U9.md).
        let choice_row = (kind == Kind::Keyring && !choice_label.is_empty()).then(|| {
            let checked = self.choice();
            let toggle = this.clone();
            let click = this.clone();
            list_row("choice")
                .icon("lock_open")
                .title(choice_label.clone())
                .flat(true)
                .w_full()
                .on_click(move |_, _, cx| {
                    click.update(cx, |this, cx| {
                        this.choice = Some(!checked);
                        cx.notify();
                    });
                })
                .trailing(
                    switch("choice-switch", checked).on_toggle(move |on, _, cx| {
                        toggle.update(cx, |this, cx| {
                            this.choice = Some(on);
                            cx.notify();
                        });
                    }),
                )
        });

        let reveal = !question;
        let buttons = div()
            .w_full()
            .flex()
            .justify_end()
            .gap(t.space_small)
            .when(reveal, |el| {
                el.child(
                    button("reveal")
                        .text(if self.shown { "Hide" } else { "Show" })
                        .tone(Tone::Ghost)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.shown = !this.shown;
                            this.sync_fields(cx);
                            this.field.update(cx, |field, cx| field.focus(window, cx));
                            cx.notify();
                        })),
                )
            })
            .when(kind != Kind::Notice, |el| {
                el.child(
                    button("cancel")
                        .text(cancel_text(p))
                        .tone(Tone::Ghost)
                        .on_click(|_, _, cx| cx.daemon().event(EventKind::Dismiss)),
                )
            })
            .child(
                button("answer")
                    .text(answer_text(p))
                    .tone(Tone::Accent)
                    .disabled(!ready)
                    .on_click(cx.listener(|this, _, _, cx| this.answer(cx))),
            );

        let column = div()
            .w_full()
            .p(t.padding)
            .flex()
            .flex_col()
            .gap(t.space_medium)
            .child(header)
            .when(!reason.is_empty(), |el| {
                el.child(Self::words(reason, t.text_body, t.foreground, &t))
            })
            .when(!detail.is_empty(), |el| {
                el.child(
                    Self::words(detail, t.text_caption, t.muted, &t)
                        .line_clamp(4) // design: Prompt.qml's maximumLineCount
                        .text_ellipsis(),
                )
            })
            // Why to look twice: the asker runs from a folder the user can
            // write to, or asked Mochi directly, or couldn't be told.
            .when(!doubt.is_empty(), |el| {
                el.child(Self::alert("warning", doubt, &t))
            })
            .when_some(users, |el, users| el.child(users))
            .when(!question, |el| {
                el.child(self.secret(Which::First, &t, window, cx))
            })
            .when(twice, |el| {
                el.child(self.secret(Which::Confirm, &t, window, cx))
            })
            .when(twice && confirm_typed && !matching, |el| {
                el.child(Self::words(
                    "The two passwords aren't the same.".to_owned(),
                    t.text_caption,
                    t.danger,
                    &t,
                ))
            })
            .when_some(keep_picker, |el, keep| el.child(keep))
            .when_some(choice_row, |el, row| el.child(row))
            .when(!error.is_empty(), |el| {
                el.child(Self::alert("error", error_text(p), &t))
            })
            .child(buttons);

        div()
            .id("prompt")
            .relative()
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            // A click inside keeps the keyboard where it is, as QML's mouse
            // areas did.
            .on_any_mouse_down(|_, window, _| window.prevent_default())
            .on_action(cx.listener(|this, _: &Answer, _, cx| this.answer(cx)))
            .on_action(cx.listener(|this, _: &NextField, window, cx| this.next_field(window, cx)))
            // A shown password isn't copied: the clipboard's history would
            // keep it.
            .capture_action(|_: &text_field::Copy, _, cx| cx.stop_propagation())
            .capture_action(|_: &text_field::Cut, _, cx| cx.stop_propagation())
            .w(px(420.)) // design: Prompt.qml's implicitWidth
            .child(
                edge_light("light")
                    .radius(f32::from(t.radius_surface))
                    .working(p.checking)
                    .now(ticks),
            )
            .child(column)
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Prompt>(MODULE, "Prompt");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn polkit() -> Payload {
        payload(&json!({
            "id": 3,
            "kind": "polkit",
            "message": "Authentication is needed to run `/usr/bin/true' as the super user",
            "action": "org.freedesktop.policykit.exec",
            "icon": "",
            "app": "pkexec",
            "command": "pkexec /usr/bin/true",
            "doubt": null,
            "users": ["root", "me"],
            "user": "me",
            "checking": false,
            "error": null,
            "triesLeft": 3
        }))
    }

    /// The polkit payload `payload()` in `modules/auth/src/prompt.rs` writes.
    #[test]
    fn a_polkit_payload_parses() {
        let p = polkit();
        assert_eq!(p.kind(), Kind::Polkit);
        assert_eq!(p.id, Some(json!(3)));
        assert_eq!(p.users, vec!["root", "me"]);
        assert_eq!(p.tries_left, Some(3));
        assert!(!p.question());
        assert_eq!(title(&p, ""), "pkexec needs an admin password");
        assert_eq!(icon(&p, ""), "admin_panel_settings");
        assert_eq!(placeholder(&p, "me"), "Password for me");
        assert_eq!(answer_text(&p), "Authenticate");
        assert_eq!(cancel_text(&p), "Cancel");
        assert_eq!(detail(&p), "pkexec /usr/bin/true");
    }

    /// The askpass payload, for an SSH key with how long to keep it.
    #[test]
    fn an_askpass_payload_parses() {
        let p: Payload = payload(&json!({
            "id": 4,
            "kind": "askpass",
            "app": "ssh",
            "command": "ssh host",
            "privileged": false,
            "doubt": "It runs from a folder you can write to.",
            "message": "Enter passphrase for key '/home/me/.ssh/id_ed25519': ",
            "confirm": false,
            "keep": "1h",
            "checking": false
        }));
        assert_eq!(p.kind(), Kind::Askpass);
        assert_eq!(p.keep.as_deref(), Some("1h"));
        assert_eq!(icon(&p, "1h"), "key");
        assert_eq!(title(&p, "1h"), "ssh needs the key's passphrase");
        assert_eq!(
            reason(&p),
            "Enter passphrase for key '/home/me/.ssh/id_ed25519'"
        );
        assert_eq!(answer_text(&p), "Continue");
    }

    /// The keyring payload, a new keyring's password typed twice.
    #[test]
    fn a_keyring_payload_parses() {
        let p: Payload = payload(&json!({
            "id": 5,
            "kind": "keyring",
            "title": "New Keyring Password",
            "message": "Choose password for new keyring",
            "description": "An application wants to create a new keyring called \"Default keyring\".",
            "error": null,
            "confirm": false,
            "passwordNew": true,
            "choiceLabel": "Automatically unlock this keyring whenever I'm logged in",
            "choice": true,
            "continueLabel": "Continue",
            "cancelLabel": null,
            "checking": false
        }));
        assert!(p.twice());
        assert!(p.choice);
        assert_eq!(title(&p, ""), "New Keyring Password");
        assert_eq!(reason(&p), "Choose password for new keyring");
        assert_eq!(placeholder(&p, ""), "New password");
        assert_eq!(answer_text(&p), "Continue");
        assert_eq!(cancel_text(&p), "Cancel");
        assert_eq!(icon(&p, ""), "key");
    }

    /// The notice `notice()` sends, like touching a security key.
    #[test]
    fn a_notice_parses() {
        let p: Payload = payload(&json!({
            "kind": "notice", "app": "ssh", "message": "Confirm user presence for key ED25519-SK:"
        }));
        assert!(p.question());
        assert_eq!(title(&p, ""), "ssh");
        assert_eq!(icon(&p, ""), "fingerprint");
        assert_eq!(reason(&p), "Confirm user presence for key ED25519-SK");
        assert_eq!(answer_text(&p), "OK");
        let anonymous: Payload = payload(&json!({"kind": "notice", "message": "hi"}));
        assert_eq!(title(&anonymous, ""), "A notice");
    }

    #[test]
    fn questions_and_titles() {
        let p: Payload = payload(&json!({"kind": "askpass", "confirm": true, "app": ""}));
        assert!(p.question());
        assert_eq!(title(&p, ""), "A question");
        assert_eq!(answer_text(&p), "Yes");
        assert_eq!(cancel_text(&p), "No");
        let keyring: Payload = payload(&json!({"kind": "keyring", "message": "Unlock it"}));
        assert_eq!(title(&keyring, ""), "Unlock it");
        assert_eq!(reason(&keyring), "");
        assert_eq!(answer_text(&keyring), "Unlock");
        let bare: Payload = payload(&json!({"kind": "keyring"}));
        assert_eq!(title(&bare, ""), "The keyring needs a password");
        let checking: Payload = payload(&json!({"checking": true}));
        assert_eq!(answer_text(&checking), "Checking");
    }

    #[test]
    fn errors_say_whats_left() {
        let mut p = polkit();
        p.error = Some("That password didn't work.".into());
        p.tries_left = Some(1);
        assert_eq!(error_text(&p), "That password didn't work. One try left.");
        p.tries_left = Some(2);
        assert_eq!(error_text(&p), "That password didn't work.");
    }

    #[test]
    fn root_commands_say_so() {
        let p: Payload =
            payload(&json!({"kind": "askpass", "command": "sudo -A ls", "privileged": true}));
        assert_eq!(detail(&p), "sudo -A ls · runs as root");
    }

    /// The same string QML's `JSON.stringify` made.
    #[test]
    fn the_answer_is_written_as_qml_wrote_it() {
        assert_eq!(
            answer_json(Some(&json!(3)), "me", "p\"w", false, ""),
            r#"{"id":3,"user":"me","password":"p\"w","choice":false,"keep":"","accept":true}"#
        );
        assert_eq!(
            answer_json(None, "", "", true, "1h"),
            r#"{"user":"","password":"","choice":true,"keep":"1h","accept":true}"#
        );
    }

    #[test]
    fn prompts_lose_their_colon() {
        assert_eq!(asked("  Password: "), "Password");
        assert_eq!(asked("Are you sure (yes/no)?"), "Are you sure (yes/no)?");
    }
}
