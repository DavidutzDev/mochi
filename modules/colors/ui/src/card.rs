//! `Card.qml`: the control center card. The latest colors as dots, as many
//! as fit, with a line under them and a button to pick one. Clicking a dot
//! copies it in the default format; hovering shows its text.
//!
//! The dots wrap in a box one dot tall that clips the rest, so only the
//! dots that fit beside the button show, as `fits` counts them in QML.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Context, CursorStyle, ElementId, Hsla, InteractiveElement as _, IntoElement,
    MouseButton, ParentElement as _, Pixels, Render, StatefulInteractiveElement as _, Styled as _,
    Task, Window, div, px, relative, transparent_black,
};
use mochi_ui_kit::button::{Tone, button};
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, TransitionExt as _, Value, ViewInit,
    ease, payload,
};

use crate::MODULE;
use crate::picked::{Entry, FORGET, State};

/// Which swatch the pointer is over and which is held down, by index.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Pointer {
    pub hovered: Option<usize>,
    pub pressed: Option<usize>,
}

/// What a swatch tells its view: hovered or not, pressed or not, clicked.
pub(crate) enum SwatchEvent {
    Hover(bool),
    Press(bool),
    Click,
}

/// A color swatch that copies on a click, `(size, radius)` big, round
/// without a radius: the border thickens to the
/// foreground while hovered, and it shrinks to 90% while pressed, as the
/// dots of `Card.qml` and the swatches of `Palette.qml` do. Divs can't
/// scale, so the scale is the swatch's size inside a box of the full size.
pub(crate) fn swatch_button<V: 'static>(
    name: &'static str,
    entry: &Entry,
    index: usize,
    (size, radius): (Pixels, Option<Pixels>),
    pointer: Pointer,
    cx: &mut Context<V>,
    on_event: impl Fn(&mut V, usize, SwatchEvent, &mut Context<V>) + 'static,
) -> AnyElement {
    let t = cx.theme();
    let id = ElementId::from((name, index));
    let hovered = pointer.hovered == Some(index);
    let pressed = pointer.pressed == Some(index);
    let fill = entry.swatch_color().unwrap_or(transparent_black());
    let (border, width): (Hsla, Pixels) = if hovered {
        (t.foreground, px(2.))
    } else {
        (t.border, px(1.))
    };
    let on_event = std::rc::Rc::new(on_event);
    let (hover, down, up, click) = (
        on_event.clone(),
        on_event.clone(),
        on_event.clone(),
        on_event,
    );
    let shape = div()
        .size_full()
        .bg(fill)
        .border(width)
        .border_color(border)
        .map(|shape| match radius {
            Some(radius) => shape.rounded(radius),
            None => shape.rounded_full(),
        });
    div()
        .id(id.clone())
        .flex_none()
        .size(size)
        .flex()
        .items_center()
        .justify_center()
        .cursor(CursorStyle::PointingHand)
        .on_hover(cx.listener(move |this, over: &bool, _, cx| {
            hover(this, index, SwatchEvent::Hover(*over), cx);
        }))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| down(this, index, SwatchEvent::Press(true), cx)),
        )
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| up(this, index, SwatchEvent::Press(false), cx)),
        )
        .on_click(cx.listener(move |this, _, _, cx| click(this, index, SwatchEvent::Click, cx)))
        .child(
            div()
                .flex_none()
                .size_full()
                .child(shape)
                .transition(
                    (id, "scale"),
                    if pressed { 0.9_f32 } else { 1. },
                    t.fast,
                    ease::linear,
                    |inner, scale| inner.w(relative(scale)).h(relative(scale)),
                ),
        )
        .into_any_element()
}

/// Applies a swatch's hover and press to `pointer`; true when it changed.
pub(crate) fn follow(pointer: &mut Pointer, index: usize, event: &SwatchEvent) -> bool {
    let before = *pointer;
    match event {
        SwatchEvent::Hover(true) => pointer.hovered = Some(index),
        SwatchEvent::Hover(false) => {
            if pointer.hovered == Some(index) {
                pointer.hovered = None;
            }
            if pointer.pressed == Some(index) {
                pointer.pressed = None;
            }
        }
        SwatchEvent::Press(true) => pointer.pressed = Some(index),
        SwatchEvent::Press(false) => pointer.pressed = None,
        SwatchEvent::Click => {}
    }
    *pointer != before
}

/// The line under the dots when nothing is hovered or copied.
fn count(colors: usize) -> String {
    match colors {
        0 => "No colors yet".into(),
        1 => "1 color".into(),
        n => format!("{n} colors"),
    }
}

pub(crate) struct Card {
    payload: State,
    pointer: Pointer,
    copied: bool,
    forget: Option<Task<()>>,
}

impl Card {
    fn swatch(&mut self, index: usize, event: SwatchEvent, cx: &mut Context<Self>) {
        if follow(&mut self.pointer, index, &event) {
            cx.notify();
        }
        if !matches!(event, SwatchEvent::Click) {
            return;
        }
        let Some(entry) = self.payload.history.get(index) else {
            return;
        };
        cx.daemon().command(MODULE, "copy", [entry.color.as_str()]);
        self.copied = true;
        self.forget = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(FORGET).await;
            let _ = this.update(cx, |this, cx| {
                this.copied = false;
                cx.notify();
            });
        }));
        cx.notify();
    }
}

impl MochiView for Card {
    fn new(value: &Value, _init: ViewInit, _window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {
            payload: payload(value),
            pointer: Pointer::default(),
            copied: false,
            forget: None,
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.payload = payload(value);
        self.pointer = Pointer::default();
        cx.notify();
    }
}

impl Render for Card {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let dot = t.text_title + t.space_tiny;
        let colors = &self.payload.history;
        let hovered = self.pointer.hovered.and_then(|index| colors.get(index));
        let (line, tone) = if self.copied {
            ("Copied".to_owned(), t.foreground)
        } else if let Some(entry) = hovered {
            (entry.text.clone(), t.foreground)
        } else {
            (count(colors.len()), t.muted)
        };
        let line = t
            .text(line)
            .w_full()
            .overflow_hidden()
            .text_ellipsis()
            .text_size(t.text_caption)
            .text_color(tone);
        let pointer = self.pointer;
        let dots: Vec<AnyElement> = colors
            .iter()
            .enumerate()
            .map(|(index, entry)| {
                swatch_button(
                    "dot",
                    entry,
                    index,
                    (dot, None),
                    pointer,
                    cx,
                    |this: &mut Self, index, event, cx| this.swatch(index, event, cx),
                )
            })
            .collect();
        let left = if colors.is_empty() {
            div().flex_1().min_w_0().flex().items_center().child(line)
        } else {
            div()
                .flex_1()
                .min_w_0()
                .h_full()
                .flex()
                .flex_col()
                .child(
                    div().h(relative(0.5)).flex().items_end().child(
                        div()
                            .w_full()
                            .h(dot)
                            .overflow_hidden()
                            .flex()
                            .flex_wrap()
                            .gap(t.space_tiny)
                            .children(dots),
                    ),
                )
                .child(div().h(relative(0.5)).pt(t.space_tiny).child(line))
        };
        div()
            .size_full()
            .min_h(t.row_height)
            .flex()
            .items_center()
            .gap(t.space_small)
            .child(left)
            .child(
                button("pick")
                    .tone(Tone::Accent)
                    .icon("colorize")
                    .text("Pick")
                    .flex_none()
                    .on_click(cx.listener(|_, _, _, cx| {
                        cx.daemon().command(MODULE, "start", Vec::<String>::new());
                    })),
            )
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Card>(MODULE, "Card");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The state the tour's chooser step sends, from `modules/colors/src/tour.rs`.
    #[test]
    fn the_state_parses() {
        let parsed: State = payload(&json!({
            "format": "hex",
            "picking": false,
            "history": [
                { "color": "#7aa2f7", "swatch": "#7aa2f7", "text": "#7AA2F7",
                  "formats": [{ "format": "hex", "label": "HEX", "text": "#7AA2F7" }] },
                { "color": "#f7768e", "swatch": "#f7768e", "text": "#F7768E",
                  "formats": [{ "format": "hex", "label": "HEX", "text": "#F7768E" }] }
            ]
        }));
        assert_eq!(parsed.history.len(), 2);
        assert_eq!(parsed.history[1].text, "#F7768E");
    }

    #[test]
    fn the_line_counts_colors() {
        assert_eq!(count(0), "No colors yet");
        assert_eq!(count(1), "1 color");
        assert_eq!(count(7), "7 colors");
    }

    #[test]
    fn leaving_a_swatch_lets_go_of_it() {
        let mut pointer = Pointer::default();
        assert!(follow(&mut pointer, 2, &SwatchEvent::Hover(true)));
        assert!(follow(&mut pointer, 2, &SwatchEvent::Press(true)));
        assert_eq!(pointer.pressed, Some(2));
        assert!(follow(&mut pointer, 2, &SwatchEvent::Hover(false)));
        assert_eq!(pointer, Pointer::default());
        assert!(!follow(&mut pointer, 2, &SwatchEvent::Click));
    }
}
