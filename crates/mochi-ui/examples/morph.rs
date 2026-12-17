//! mochi-ui with the demo views standing in as boxes of their QML sizes, so a
//! morph between them can be recorded and timed against Quickshell before the
//! demo views are ported. Run it in place of mochi-ui:
//!
//!   MOCHI_UI=target/debug/examples/morph mochid --quickshell tools/ui/as-quickshell.sh

use std::process::ExitCode;

use gpui::{
    Context, FontWeight, IntoElement, ParentElement as _, Render, SharedString, Styled as _,
    Window, div, px, rgb,
};
use mochi_ui_kit::{ActiveTheme as _, MochiView, ViewInit};
use serde_json::Value;

/// A box of `W` by `H` pixels with a thin accent frame, so the recording shows
/// where the view sits inside the island.
struct Sized<const W: u32, const H: u32>;

impl<const W: u32, const H: u32> Render for Sized<W, H> {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().w(px(W as f32)).h(px(H as f32)).p(px(12.)).child(
            div()
                .size_full()
                .border_1()
                .border_color(rgb(0xff9f0a))
                .rounded(px(8.)),
        )
    }
}

impl<const W: u32, const H: u32> MochiView for Sized<W, H> {
    fn new(_: &Value, _: ViewInit, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self
    }

    fn set_payload(&mut self, _: &Value, _: &mut Window, _: &mut Context<Self>) {}
}

fn text(payload: &Value) -> SharedString {
    payload
        .get("text")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
        .into()
}

/// `Bubble.qml`: the name's first letter in a 22 pixel accent circle.
struct Bubble(SharedString);

impl Render for Bubble {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let letter = self
            .0
            .chars()
            .next()
            .map_or_else(|| "?".to_owned(), |c| c.to_uppercase().collect());
        div()
            .size(px(22.))
            .rounded_full()
            .bg(theme.accent)
            .flex()
            .items_center()
            .justify_center()
            .text_color(theme.on_accent)
            .text_size(theme.text_caption)
            .font_weight(FontWeight::SEMIBOLD)
            .child(letter)
    }
}

impl MochiView for Bubble {
    fn new(payload: &Value, _: ViewInit, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self(text(payload))
    }

    fn set_payload(&mut self, payload: &Value, _: &mut Window, cx: &mut Context<Self>) {
        self.0 = text(payload);
        cx.notify();
    }
}

/// `BubbleWide.qml`: an accent dot and the name.
struct BubbleWide(SharedString);

impl Render for BubbleWide {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        div()
            .flex()
            .items_center()
            .gap(theme.space_small)
            .text_color(theme.foreground)
            .text_size(theme.text_body)
            .child(div().size(px(8.)).rounded_full().bg(theme.accent))
            .child(self.0.clone())
    }
}

impl MochiView for BubbleWide {
    fn new(payload: &Value, _: ViewInit, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self(text(payload))
    }

    fn set_payload(&mut self, payload: &Value, _: &mut Window, cx: &mut Context<Self>) {
        self.0 = text(payload);
        cx.notify();
    }
}

fn main() -> ExitCode {
    mochi_ui::run(|reg| {
        reg.register::<Sized<160, 40>>("demo", "Small");
        reg.register::<Sized<400, 64>>("demo", "Wide");
        reg.register::<Sized<380, 120>>("demo", "Card");
        reg.register::<Sized<520, 520>>("demo", "Big");
        reg.register::<Bubble>("demo", "Bubble");
        reg.register::<BubbleWide>("demo", "BubbleWide");
    })
}
