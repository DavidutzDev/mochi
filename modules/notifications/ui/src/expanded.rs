//! `Expanded.qml`: the whole notification, app and time, picture, summary,
//! body and the app's actions. Clicking the text runs the default action,
//! when there is one; a link in the body opens in the browser. Reply, for
//! apps that take one, opens a text field that holds the keyboard: Enter
//! sends, Escape goes back. An expanded notification never times out, so
//! neither does the field.

use std::time::{SystemTime, UNIX_EPOCH};

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AppContext as _, Context, Entity, FocusHandle, Focusable as _, InteractiveElement as _,
    IntoElement, MouseButton, ParentElement as _, Render, StatefulInteractiveElement as _,
    Styled as _, Subscription, Window, div, px,
};
use mochi_ui_kit::button::{Tone, button};
use mochi_ui_kit::edge_light::edge_light;
use mochi_ui_kit::text_field::{TextEvent, TextField};
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, Value, ViewInit, payload,
};

use crate::MODULE;
use crate::app_icon::{Note, app_icon, markup};

// design: Expanded.qml is 400 pixels wide, with a 48 pixel picture, a 40
// pixel reply field, a two line summary and a six line body at 85%
const WIDTH: f32 = 400.;
const ICON: f32 = 48.;
const FIELD: f32 = 40.;
const SUMMARY_LINES: usize = 2;
const BODY_LINES: usize = 6;
const BODY_OPACITY: f32 = 0.85;

/// "now", "5 min", "2 h", then the date. `now` and `received` in
/// milliseconds since the epoch.
fn ago(received: f64, now: f64) -> String {
    let minutes = ((now - received) / 60_000.).floor();
    if minutes < 1. {
        return "now".into();
    }
    if minutes < 60. {
        return format!("{minutes} min");
    }
    if minutes < 24. * 60. {
        return format!("{} h", (minutes / 60.).floor());
    }
    short_date(received, &locale())
}

/// The locale dates are written in, as Qt reads it.
fn locale() -> String {
    ["LC_ALL", "LC_TIME", "LANG"]
        .iter()
        .filter_map(|name| std::env::var(name).ok())
        .find(|value| !value.is_empty())
        .unwrap_or_default()
}

/// `Date.toLocaleDateString(Qt.locale(), Locale.ShortFormat)` for the
/// common cases: `M/d/yy` in American English, `d/M/yy` in Qt's C locale,
/// and `dd/MM/yyyy` elsewhere.
fn short_date(ms: f64, locale: &str) -> String {
    let Ok(stamp) = jiff::Timestamp::from_millisecond(ms as i64) else {
        return String::new();
    };
    let date = stamp.to_zoned(jiff::tz::TimeZone::system()).date();
    let (day, month, year) = (date.day(), date.month(), date.year());
    let short_year = year.rem_euclid(100);
    let language = locale.split(['.', '@']).next().unwrap_or("");
    match language {
        "en_US" => format!("{month}/{day}/{short_year:02}"),
        "" | "C" | "POSIX" => format!("{day}/{month}/{short_year:02}"),
        _ => format!("{day:02}/{month:02}/{year}"),
    }
}

fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as f64)
        .unwrap_or_default()
}

pub(crate) struct Expanded {
    payload: Note,
    replying: bool,
    input: Entity<TextField>,
    /// The notification's own focus, so the keyboard stays with it when the
    /// field closes and the next Escape closes the notification.
    focus: FocusHandle,
    _input_events: Subscription,
}

impl Expanded {
    fn invoke(&self, action: &str, cx: &mut Context<Self>) {
        cx.daemon()
            .command(MODULE, "invoke", [self.payload.id(), action.to_owned()]);
    }

    fn open_reply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.replying = true;
        window.focus(&self.input.focus_handle(cx), cx);
        cx.notify();
    }

    /// Back to the buttons.
    fn close_reply(&mut self, window: Option<&mut Window>, cx: &mut Context<Self>) {
        self.replying = false;
        self.input.update(cx, |input, cx| input.set_text("", cx));
        if let Some(window) = window {
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }

    fn send(&self, cx: &mut Context<Self>) {
        let text = self.input.read(cx).text().to_owned();
        if !text.trim().is_empty() {
            cx.daemon()
                .command(MODULE, "reply", [self.payload.id(), text]);
        }
    }

    fn input_event(
        &mut self,
        _input: &Entity<TextField>,
        event: &TextEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            TextEvent::Submit => self.send(cx),
            TextEvent::Escape => self.close_reply(Some(window), cx),
            TextEvent::Changed => cx.notify(),
            TextEvent::Up | TextEvent::Down => {}
        }
    }
}

impl MochiView for Expanded {
    fn new(value: &Value, _init: ViewInit, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| {
            let mut field = TextField::new(cx);
            field.set_placeholder("Reply", cx);
            field
        });
        let subscription = cx.subscribe_in(&input, window, Self::input_event);
        Self {
            payload: payload(value),
            replying: false,
            input,
            focus: cx.focus_handle(),
            _input_events: subscription,
        }
    }

    fn set_payload(&mut self, value: &Value, window: &mut Window, cx: &mut Context<Self>) {
        self.payload = payload(value);
        // A new message from the same app can take this one's place while
        // the field is open: the reply then goes to it, unless it takes none.
        if self.payload.reply().is_empty() && self.replying {
            self.close_reply(Some(window), cx);
        }
        cx.notify();
    }
}

impl Render for Expanded {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let note = &self.payload;
        let id = note.id();

        let when = ago(note.received_ms.unwrap_or_else(now_ms), now_ms());
        let heading = [note.app(), when.as_str()]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" \u{b7} ");
        let top = div()
            .w_full()
            .flex()
            .items_center()
            .gap(t.space_small)
            .child(
                t.text(heading)
                    .flex_1()
                    .min_w_0()
                    .text_size(t.text_caption)
                    .text_color(t.muted)
                    .overflow_hidden()
                    .text_ellipsis(),
            )
            .child(button("close").icon("close").on_click({
                let id = id.clone();
                move |_, _, cx| cx.daemon().command(MODULE, "dismiss", [id.clone()])
            }));

        // Over the picture and the text, under the links in the body.
        let content = div()
            .id("content")
            .w_full()
            .flex()
            .gap(t.space_medium)
            .when(note.default, |d| {
                d.cursor_pointer().on_click(cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.invoke("default", cx);
                }))
            })
            .child(app_icon(note, ICON, cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(t.space_tiny)
                    .child(
                        t.text(note.summary.clone().unwrap_or_default())
                            .whitespace_normal()
                            .line_clamp(SUMMARY_LINES)
                            .text_ellipsis()
                            .text_size(t.text_title)
                            .font_weight(t.weight_title)
                            .text_color(if note.critical() {
                                t.accent
                            } else {
                                t.foreground
                            }),
                    )
                    .when(!note.body().is_empty(), |col| {
                        col.child(
                            div()
                                .font_family(t.font_family.clone())
                                .line_height(gpui::relative(mochi_ui_kit::theme::LINE_HEIGHT))
                                .text_size(t.text_body)
                                .text_color(t.foreground)
                                .opacity(BODY_OPACITY)
                                .line_clamp(BODY_LINES)
                                .text_ellipsis()
                                .child(markup("body", note.body(), note, cx)),
                        )
                    }),
            );

        let reply = note.reply().to_owned();
        let buttons =
            (!self.replying && (!note.actions.is_empty() || !reply.is_empty())).then(|| {
                div()
                    .w_full()
                    .flex()
                    .flex_wrap()
                    .gap(t.space_small)
                    .when(!reply.is_empty(), |flow| {
                        flow.child(
                            button("reply")
                                .text(reply.clone())
                                .tone(Tone::Accent)
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.open_reply(window, cx)),
                                ),
                        )
                    })
                    .children(note.actions.iter().enumerate().map(|(index, action)| {
                        let key = action.key.clone();
                        button(("action", index))
                            .text(action.label.clone())
                            .on_click(cx.listener(move |this, _, _, cx| this.invoke(&key, cx)))
                    }))
            });

        let field = self.replying.then(|| {
            let focused = self.input.read(cx).is_focused(window);
            let empty = self.input.read(cx).text().trim().is_empty();
            div()
                .id("field")
                .w_full()
                .h(px(FIELD))
                .rounded(px(FIELD / 2.))
                .bg(t.surface)
                .when(focused, |d| d.border_1().border_color(t.accent))
                .flex()
                .items_center()
                .pl(t.space_large)
                .pr(t.space_tiny)
                .gap(t.space_small)
                .cursor_text()
                // Clicks on the field stay here instead of collapsing the
                // notification.
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        window.focus(&this.input.focus_handle(cx), cx);
                    }),
                )
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .child(self.input.clone()),
                )
                .child(
                    button("send")
                        .text("Send")
                        .tone(Tone::Accent)
                        .disabled(empty)
                        .on_click(cx.listener(|this, _, _, cx| this.send(cx))),
                )
        });

        div()
            .id("expanded")
            .track_focus(&self.focus)
            .relative()
            .w(px(WIDTH))
            .p(t.padding)
            .flex()
            .flex_col()
            .gap(t.space_small)
            .child(edge_light("edge").radius(f32::from(t.radius_surface)))
            .child(top)
            .child(content)
            .children(buttons)
            .children(field)
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Expanded>(MODULE, "Expanded");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The "Replies" tour step's payload in
    /// `modules/notifications/src/tour.rs`.
    #[test]
    fn the_tour_payload_parses() {
        let parsed: Note = payload(&json!({
            "id": 12,
            "app": "Discord",
            "icon": "discord",
            "image": null,
            "summary": "Alex",
            "body": "<b>Ship it</b> tonight, the notes are <a href=\"https://example.com\">here</a>.",
            "line": "Ship it tonight, the notes are here.",
            "actions": [{"key": "default", "label": "View"}],
            "default": true,
            "reply": "Reply",
            "urgency": "normal",
            "received_ms": 1_760_000_000_000_i64
        }));
        assert_eq!(parsed.id(), "12");
        assert_eq!(parsed.reply(), "Reply");
        assert_eq!(parsed.actions.len(), 1);
        assert_eq!(parsed.actions[0].key, "default");
        assert!(parsed.default);
    }

    #[test]
    fn ages_read_like_qml() {
        let now = 1_760_000_000_000.;
        assert_eq!(ago(now - 30_000., now), "now");
        assert_eq!(ago(now - 5. * 60_000., now), "5 min");
        assert_eq!(ago(now - 125. * 60_000., now), "2 h");
        let date = ago(now - 3. * 24. * 3_600_000., now);
        assert!(date.contains('/'), "{date}");
    }

    #[test]
    fn short_dates_follow_the_locale() {
        // 2025-10-09 08:53 UTC: the 9th in every zone from UTC-8 to UTC+15.
        let ms = 1_760_000_000_000.;
        let day = jiff::Timestamp::from_millisecond(ms as i64)
            .map(|s| s.to_zoned(jiff::tz::TimeZone::system()).date().day())
            .unwrap_or_default();
        assert_eq!(short_date(ms, "en_US.UTF-8"), format!("10/{day}/25"));
        assert_eq!(short_date(ms, "C.UTF-8"), format!("{day}/10/25"));
        assert_eq!(short_date(ms, "de_DE.UTF-8"), format!("{day:02}/10/2025"));
    }
}
