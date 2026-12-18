//! `Alarm.qml`: at the top of the timer's page in the settings, a button
//! that plays the alarm at its volume, so `volume` and `sound_file` can be
//! tried before a timer runs out.

use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use mochi_ui_kit::button::action_button;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, Value, ViewInit, payload,
};
use serde::Deserialize;

use crate::MODULE;

/// The alarm's settings in the module's state, `publish` in
/// `modules/timer/src/lib.rs`.
#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Alarm {
    sound: bool,
    focus_sound: bool,
    volume: u32,
}

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    alarm: Option<Alarm>,
}

impl Payload {
    fn silent(&self) -> bool {
        self.alarm.as_ref().is_some_and(|alarm| alarm.volume == 0)
    }

    fn icon(&self) -> &'static str {
        if self.silent() || self.alarm.as_ref().is_some_and(|alarm| !alarm.sound) {
            "notifications_off"
        } else {
            "alarm"
        }
    }

    fn line(&self) -> String {
        let Some(alarm) = &self.alarm else {
            return "Turn on the timer module to hear it.".into();
        };
        if self.silent() {
            return "The volume is 0, so it makes no sound.".into();
        }
        let when = match (alarm.sound, alarm.focus_sound) {
            (true, true) => "when a timer, a focus session or a break ends",
            (true, false) => "when a custom timer ends",
            (false, true) => "when a focus session or a break ends",
            (false, false) => "only from this button, with sound off",
        };
        format!("Plays {when}, at {}%.", alarm.volume)
    }
}

pub(crate) struct AlarmView {
    payload: Payload,
}

impl MochiView for AlarmView {
    fn new(value: &Value, _init: ViewInit, _window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {
            payload: payload(value),
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.payload = payload(value);
        cx.notify();
    }
}

impl Render for AlarmView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = &self.payload;
        let enabled = p.alarm.is_some() && !p.silent();
        let play = action_button("play", window, cx)
            .text("Play it")
            .icon("play")
            .disabled(!enabled)
            .on_click(|_, _, cx| {
                cx.daemon().command("timer", "test-sound", [] as [&str; 0]);
            });
        let t = cx.theme();
        div().w_full().child(
            div()
                .w_full()
                .p(t.space_medium)
                .rounded(t.radius_field)
                .bg(t.surface)
                .flex()
                .items_center()
                .gap(t.space_medium)
                .child(
                    symbol(p.icon())
                        .size(f32::from(t.text_headline))
                        .color(t.muted),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.)) // design: Alarm.qml's spacing
                        .child(
                            t.text("The alarm")
                                .whitespace_normal()
                                .font_weight(t.weight_title),
                        )
                        .child(
                            t.text(p.line())
                                .whitespace_normal()
                                .text_size(t.text_caption)
                                .text_color(t.muted),
                        ),
                )
                .child(play),
        )
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<AlarmView>(MODULE, "Alarm");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The module's state, `publish` in `modules/timer/src/lib.rs`.
    #[test]
    fn the_payload_parses() {
        let parsed: Payload = payload(&json!({
            "phase": "idle", "sessions": 0, "focus_minutes": 25,
            "alarm": {"sound": true, "focus_sound": false, "volume": 70,
                      "sound_file": "", "own_command": false}
        }));
        assert_eq!(
            parsed.alarm,
            Some(Alarm {
                sound: true,
                focus_sound: false,
                volume: 70
            })
        );
        assert_eq!(parsed.line(), "Plays when a custom timer ends, at 70%.");
        assert_eq!(parsed.icon(), "alarm");
    }

    #[test]
    fn off_or_silent_says_so() {
        let off: Payload = payload(&Value::Null);
        assert_eq!(off.line(), "Turn on the timer module to hear it.");
        let silent: Payload = payload(&json!({"alarm": {"sound": true, "volume": 0}}));
        assert_eq!(silent.line(), "The volume is 0, so it makes no sound.");
        assert_eq!(silent.icon(), "notifications_off");
        let quiet: Payload =
            payload(&json!({"alarm": {"sound": false, "focus_sound": false, "volume": 50}}));
        assert_eq!(
            quiet.line(),
            "Plays only from this button, with sound off, at 50%."
        );
        assert_eq!(quiet.icon(), "notifications_off");
    }
}
