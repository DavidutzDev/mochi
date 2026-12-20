//! `Password.qml`: asks what joining a network takes. Its password, a user
//! name too on WPA Enterprise, or for a hidden network its name and
//! security first. It also asks the password NetworkManager needs for a
//! saved network. Tab moves between the fields, Enter joins, Escape
//! cancels.

use gpui::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable as _, Global,
    InteractiveElement as _, IntoElement, KeyBinding, ParentElement as _, Render, SharedString,
    Styled as _, Subscription, Window, actions, div, prelude::FluentBuilder as _, px,
};
use mochi_ui_kit::button::{Tone, button};
use mochi_ui_kit::daemon::EventKind;
use mochi_ui_kit::edge_light::edge_light;
use mochi_ui_kit::segmented::{SegmentOption, segmented};
use mochi_ui_kit::small::panel_header;
use mochi_ui_kit::text_field::{TextEvent, TextField};
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, Ticker, Value, ViewInit, payload,
};
use serde::Deserialize;

use crate::MODULE;

actions!(network_password, [NextField]);

/// The key context around the fields, where Tab moves to the next one.
const CONTEXT: &str = "NetworkPassword";

/// Set once Tab is bound.
struct Bound;
impl Global for Bound {}

fn bind_keys(cx: &mut App) {
    if cx.has_global::<Bound>() {
        return;
    }
    cx.set_global(Bound);
    cx.bind_keys([KeyBinding::new("tab", NextField, Some(CONTEXT))]);
}

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    /// join, enterprise, hidden or secret.
    mode: Option<String>,
    ssid: String,
    /// Who NetworkManager signs in as, for a secret.
    identity: Option<String>,
    /// The last password didn't work.
    retry: bool,
}

/// What the prompt asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Asks {
    name: bool,
    identity: bool,
    password: bool,
}

/// What `mode` asks for, with `security` the hidden network's choice.
fn asks(mode: &str, security: &str) -> Asks {
    let hidden = mode == "hidden";
    Asks {
        name: hidden,
        identity: mode == "enterprise" || (hidden && security == "enterprise"),
        password: !(hidden && security == "open"),
    }
}

/// Whether everything asked is filled in.
fn ready(asks: Asks, name: &str, identity: &str, password: &str) -> bool {
    (!asks.name || !name.trim().is_empty())
        && (!asks.identity || !identity.is_empty())
        && (!asks.password || !password.is_empty())
}

/// The answer the module reads, as `JSON.stringify` wrote it in QML.
fn answer(name: &str, identity: &str, password: &str, security: &str) -> String {
    let text = |value: &str| Value::from(value).to_string();
    format!(
        "{{\"ssid\":{},\"identity\":{},\"password\":{},\"security\":{}}}",
        text(name),
        text(identity),
        text(password),
        text(security)
    )
}

fn title(mode: &str, ssid: &str) -> String {
    match mode {
        "hidden" => "Join a hidden network".into(),
        "secret" => format!("Password for {ssid}"),
        _ => format!("Join {ssid}"),
    }
}

/// Why NetworkManager asks, for a secret; empty otherwise.
fn why(payload: &Payload) -> String {
    if payload.mode.as_deref() != Some("secret") {
        return String::new();
    }
    if payload.retry {
        return "The password didn't work. Try it again.".into();
    }
    match payload.identity.as_deref() {
        Some(identity) if !identity.is_empty() => format!("Signing in as {identity}"),
        _ => "NetworkManager needs it to connect.".into(),
    }
}

/// The fields, in the order Tab visits them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Name,
    Identity,
    Password,
}

/// Where Tab goes from `from`, as each field's `next` in QML.
fn next(from: Field, asks: Asks) -> Option<Field> {
    let to = match from {
        Field::Name if asks.identity => Field::Identity,
        Field::Name => Field::Password,
        Field::Identity => Field::Password,
        Field::Password if asks.name => Field::Name,
        Field::Password if asks.identity => Field::Identity,
        Field::Password => return None,
    };
    let shown = match to {
        Field::Name => asks.name,
        Field::Identity => asks.identity,
        Field::Password => asks.password,
    };
    shown.then_some(to)
}

pub(crate) struct Password {
    payload: Payload,
    /// For a hidden network: open, password or enterprise.
    security: String,
    name: Entity<TextField>,
    identity: Entity<TextField>,
    password: Entity<TextField>,
    /// Whether the password shows in the clear.
    revealed: bool,
    /// Sent, until the island moves on.
    joining: bool,
    /// The first field still has to take the keyboard.
    focus_first: bool,
    focus: FocusHandle,
    /// The edge light's sweep, while joining.
    ticker: Ticker,
    _subscriptions: Vec<Subscription>,
}

impl Password {
    fn mode(&self) -> &str {
        self.payload.mode.as_deref().unwrap_or("join")
    }

    fn asks(&self) -> Asks {
        asks(self.mode(), &self.security)
    }

    fn field(&self, field: Field) -> &Entity<TextField> {
        match field {
            Field::Name => &self.name,
            Field::Identity => &self.identity,
            Field::Password => &self.password,
        }
    }

    fn ready(&self, cx: &App) -> bool {
        ready(
            self.asks(),
            self.name.read(cx).text(),
            self.identity.read(cx).text(),
            self.password.read(cx).text(),
        )
    }

    fn join(&mut self, cx: &mut Context<Self>) {
        if !self.ready(cx) {
            return;
        }
        let answer = answer(
            self.name.read(cx).text(),
            self.identity.read(cx).text(),
            self.password.read(cx).text(),
            &self.security,
        );
        cx.daemon().command("network", "answer", [answer]);
        self.joining = true;
        cx.notify();
    }

    fn next_field(&mut self, _: &NextField, window: &mut Window, cx: &mut Context<Self>) {
        let asks = self.asks();
        let from = [Field::Name, Field::Identity, Field::Password]
            .into_iter()
            .find(|field| self.field(*field).read(cx).is_focused(window));
        if let Some(to) = from.and_then(|from| next(from, asks)) {
            let handle = self.field(to).focus_handle(cx);
            window.focus(&handle, cx);
        }
    }

    fn text_field(
        placeholder: &'static str,
        masked: bool,
        cx: &mut Context<Self>,
    ) -> (Entity<TextField>, Subscription) {
        let size = f32::from(cx.theme().text_body);
        let field = cx.new(|cx| {
            let mut field = TextField::new(cx);
            field.set_placeholder(placeholder, cx);
            field.set_masked(masked, cx);
            field.set_text_size(size, cx);
            field
        });
        let subscription = cx.subscribe(&field, |this, _, event, cx| match event {
            TextEvent::Changed => cx.notify(),
            TextEvent::Submit => this.join(cx),
            TextEvent::Escape => cx.daemon().event(EventKind::Dismiss),
            TextEvent::Up | TextEvent::Down => {}
        });
        (field, subscription)
    }

    /// One line to type in, in a pill, with Show and Hide for a secret.
    fn pill(&self, id: &'static str, field: Field, cx: &mut Context<Self>) -> gpui::Div {
        let t = cx.theme();
        let secret = field == Field::Password;
        let entity = self.field(field).clone();
        div()
            .flex_none()
            .w_full()
            // design: Password.qml's fields are 40 pixel pills
            .h(px(40.))
            .rounded(px(20.))
            .bg(t.surface)
            .flex()
            .items_center()
            .pl(t.space_large)
            .pr(if secret { t.space_tiny } else { t.space_small })
            .gap(t.space_small)
            .child(div().flex_1().min_w_0().overflow_hidden().child(entity))
            .when(secret, |el| {
                el.child(
                    button(SharedString::from(format!("{id}-reveal")))
                        .text(if self.revealed { "Hide" } else { "Show" })
                        .tone(Tone::Ghost)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.revealed = !this.revealed;
                            let masked = !this.revealed;
                            this.password
                                .update(cx, |field, cx| field.set_masked(masked, cx));
                            cx.notify();
                        })),
                )
            })
    }
}

impl MochiView for Password {
    fn new(value: &Value, _init: ViewInit, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        bind_keys(cx);
        let (name, a) = Self::text_field("Network name", false, cx);
        let (identity, b) = Self::text_field("User name", false, cx);
        let (password, c) = Self::text_field("Password", true, cx);
        Self {
            payload: payload(value),
            security: "password".into(),
            name,
            identity,
            password,
            revealed: false,
            joining: false,
            focus_first: true,
            focus: cx.focus_handle(),
            ticker: Ticker::new(),
            _subscriptions: vec![a, b, c],
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.payload = payload(value);
        cx.notify();
    }
}

impl Render for Password {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let asks = self.asks();
        if std::mem::take(&mut self.focus_first) {
            let first = if asks.name {
                Field::Name
            } else if asks.identity {
                Field::Identity
            } else {
                Field::Password
            };
            let handle = self.field(first).focus_handle(cx);
            window.focus(&handle, cx);
        }
        let ready = self.ready(cx);
        self.ticker
            .set_running(self.joining && !cx.theme().reduced_motion, cx);
        let now = self.ticker.now(cx);
        let mode = self.mode().to_owned();
        let why = why(&self.payload);
        let this = cx.entity();
        let name = self.pill("name", Field::Name, cx);
        let identity = self.pill("identity", Field::Identity, cx);
        let password = self.pill("password", Field::Password, cx);
        let t = cx.theme();
        let options = vec![
            SegmentOption::new("open", "Open").icon("lock_open"),
            SegmentOption::new("password", "Password").icon("lock"),
            SegmentOption::new("enterprise", "Enterprise").icon("badge"),
        ];
        div()
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::next_field))
            .relative()
            // design: Password.qml is 400 pixels wide
            .w(px(400.))
            .child(
                edge_light("edge")
                    .radius(f32::from(t.radius_surface))
                    .working(self.joining)
                    .now(now),
            )
            .child(
                div()
                    .p(t.padding)
                    .flex()
                    .flex_col()
                    .gap(t.space_medium)
                    .child(panel_header("title", title(&mode, &self.payload.ssid)))
                    .when(!why.is_empty(), |el| {
                        el.child(
                            t.text(why)
                                .whitespace_normal()
                                .text_size(t.text_caption)
                                .text_color(if self.payload.retry {
                                    t.danger
                                } else {
                                    t.muted
                                }),
                        )
                    })
                    .when(asks.name, |el| {
                        el.child(name).child(
                            segmented("security", options, self.security.clone())
                                .w_full()
                                .h(t.control_height)
                                .bg(t.surface)
                                .on_pick(move |value, _, cx| {
                                    let value = value.to_owned();
                                    this.update(cx, |this, cx| {
                                        this.security = value;
                                        cx.notify();
                                    });
                                }),
                        )
                    })
                    .when(asks.identity, |el| el.child(identity))
                    .when(asks.password, |el| el.child(password))
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(t.space_small)
                            .child(
                                button("cancel")
                                    .text("Cancel")
                                    .tone(Tone::Ghost)
                                    .on_click(|_, _, cx| cx.daemon().event(EventKind::Dismiss)),
                            )
                            .child(
                                button("join")
                                    .text(if mode == "secret" { "Connect" } else { "Join" })
                                    .tone(Tone::Accent)
                                    .disabled(!ready)
                                    .on_click(cx.listener(|this, _, _, cx| this.join(cx))),
                            ),
                    ),
            )
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Password>(MODULE, "Password");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The three prompts `lib.rs` puts on the island.
    #[test]
    fn the_payloads_parse() {
        let hidden: Payload = payload(&json!({"mode": "hidden"}));
        assert_eq!(hidden.mode.as_deref(), Some("hidden"));
        let join: Payload = payload(&json!({"mode": "enterprise", "ssid": "Campus"}));
        assert_eq!(join.ssid, "Campus");
        let secret: Payload =
            payload(&json!({"mode": "secret", "ssid": "Home", "identity": null, "retry": true}));
        assert!(secret.retry);
        assert_eq!(secret.identity, None);
        assert_eq!(why(&secret), "The password didn't work. Try it again.");
        let secret: Payload =
            payload(&json!({"mode": "secret", "ssid": "Lab", "identity": "ada", "retry": false}));
        assert_eq!(why(&secret), "Signing in as ada");
        assert_eq!(why(&join), "");
    }

    #[test]
    fn each_mode_asks_its_fields() {
        let all = |name, identity, password| Asks {
            name,
            identity,
            password,
        };
        assert_eq!(asks("join", "password"), all(false, false, true));
        assert_eq!(asks("enterprise", "password"), all(false, true, true));
        assert_eq!(asks("hidden", "open"), all(true, false, false));
        assert_eq!(asks("hidden", "enterprise"), all(true, true, true));
        assert_eq!(asks("secret", "password"), all(false, false, true));
    }

    #[test]
    fn ready_once_everything_asked_is_there() {
        let hidden = asks("hidden", "password");
        assert!(!ready(hidden, "  ", "", "secret"));
        assert!(ready(hidden, "Lab", "", "secret"));
        assert!(ready(asks("hidden", "open"), "Lab", "", ""));
        assert!(!ready(asks("enterprise", ""), "", "", "pw"));
    }

    #[test]
    fn the_answer_is_json_in_qml_order() {
        assert_eq!(
            answer("", "", "p\"w", "password"),
            r#"{"ssid":"","identity":"","password":"p\"w","security":"password"}"#
        );
    }

    #[test]
    fn titles() {
        assert_eq!(title("hidden", ""), "Join a hidden network");
        assert_eq!(title("secret", "Home"), "Password for Home");
        assert_eq!(title("join", "Café"), "Join Café");
    }

    #[test]
    fn tab_goes_to_the_next_field_shown() {
        let enterprise = asks("hidden", "enterprise");
        assert_eq!(next(Field::Name, enterprise), Some(Field::Identity));
        assert_eq!(next(Field::Identity, enterprise), Some(Field::Password));
        assert_eq!(next(Field::Password, enterprise), Some(Field::Name));
        let open = asks("hidden", "open");
        assert_eq!(next(Field::Name, open), None);
        assert_eq!(next(Field::Password, asks("join", "password")), None);
        assert_eq!(
            next(Field::Password, asks("enterprise", "password")),
            Some(Field::Identity)
        );
    }
}
