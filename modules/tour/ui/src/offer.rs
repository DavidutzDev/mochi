//! `Offer.qml`: the offer of the whole tour the first time Mochi starts, or
//! of what's new after an update. Later asks again next time; Never stops
//! asking.

use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use mochi_ui_kit::button::{Tone, button};
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, Value, ViewInit, payload,
};
use serde::Deserialize;

use crate::MODULE;

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    /// `all` or `new`.
    tour: String,
    version: Option<String>,
    seen: Option<String>,
}

impl Payload {
    fn news(&self) -> bool {
        self.tour == "new"
    }

    fn title(&self) -> String {
        if self.news() {
            format!("New in Mochi {}", self.version.as_deref().unwrap_or(""))
        } else {
            "Welcome to Mochi".to_owned()
        }
    }

    fn text(&self) -> String {
        if self.news() {
            format!(
                "A short tour of what changed since {}?",
                self.seen.as_deref().unwrap_or("your last tour")
            )
        } else {
            "Take a two-minute tour of what it does? Your screen dims and the tour moves on by itself."
                .to_owned()
        }
    }
}

pub(crate) struct Offer {
    payload: Payload,
}

impl MochiView for Offer {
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

/// A button that runs one of the tour's actions.
fn action(id: &'static str, text: &'static str, tone: Tone) -> mochi_ui_kit::button::Button {
    button(id)
        .text(text)
        .tone(tone)
        .on_click(move |_, _, cx| cx.daemon().command(MODULE, id, Vec::<String>::new()))
}

impl Render for Offer {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        // design: Offer.qml is 440 pixels wide, its badge 40
        let (width, badge) = (440., 40.);
        let icon = if self.payload.news() {
            "new_releases"
        } else {
            "waving_hand"
        };
        div()
            .w(px(width))
            .p(t.padding)
            .flex()
            .flex_col()
            .gap(t.space_medium)
            .child(
                div()
                    .flex()
                    // A Row: the badge at the top, the texts centered beside it.
                    .items_start()
                    .gap(t.space_medium)
                    .child(
                        div()
                            .flex_none()
                            .size(px(badge))
                            .rounded(px(badge / 2.))
                            .bg(t.accent)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                symbol(icon)
                                    .size(f32::from(t.text_headline))
                                    .color(t.on_accent),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .min_h(px(badge))
                            .flex()
                            .flex_col()
                            .justify_center()
                            // design: Offer.qml's 2 pixels between the lines
                            .gap(px(2.))
                            .child(
                                t.text(self.payload.title())
                                    .text_size(t.text_title)
                                    .font_weight(t.weight_title),
                            )
                            .child(
                                t.text(self.payload.text())
                                    .whitespace_normal()
                                    .text_color(t.muted),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(t.space_small)
                    .child(action("never", "Never", Tone::Ghost))
                    .child(action("later", "Later", Tone::Ghost))
                    .child(
                        button("start")
                            .text("Take the tour")
                            .icon("play")
                            .tone(Tone::Accent)
                            .on_click(|_, _, cx| {
                                cx.daemon().command(MODULE, "start", Vec::<String>::new())
                            }),
                    ),
            )
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Offer>(MODULE, "Offer");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// What `modules/tour/src/lib.rs` sends the first time Mochi starts.
    #[test]
    fn the_first_offer_parses() {
        let parsed: Payload = payload(&json!({"tour": "all", "seen": "", "version": "0.4.8"}));
        assert!(!parsed.news());
        assert_eq!(parsed.title(), "Welcome to Mochi");
        assert!(parsed.text().starts_with("Take a two-minute tour"));
    }

    /// And after an update.
    #[test]
    fn the_news_offer_parses() {
        let parsed: Payload = payload(&json!({"tour": "new", "seen": "0.4.2", "version": "0.4.8"}));
        assert!(parsed.news());
        assert_eq!(parsed.title(), "New in Mochi 0.4.8");
        assert_eq!(parsed.text(), "A short tour of what changed since 0.4.2?");
    }
}
