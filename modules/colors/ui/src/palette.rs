//! `Palette.qml`: the desktop widget. The latest colors as swatches, as
//! many as the widget fits, newest first, with a line over them. Clicking a
//! swatch copies it in the default format; hovering shows its text there.
//! The button beside the line opens the picker.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Context, IntoElement, ParentElement as _, Pixels, Render, Size, Styled as _, Task,
    Window, canvas, div, px,
};
use mochi_ui_kit::button::{Tone, icon_button};
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{ActiveTheme as _, DaemonExt as _, MochiView, Registry, Value, ViewInit, payload};

use crate::MODULE;
use crate::card::{Pointer, SwatchEvent, follow, swatch_button};
use crate::picked::{FORGET, State};

/// How the swatches fill the room they have: as many columns of at least
/// `least` as fit, stretched to fill the width, and as many rows of those
/// as fit the height.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Grid {
    columns: usize,
    rows: usize,
    size: f32,
}

fn grid(width: f32, height: f32, least: f32, gap: f32) -> Grid {
    let columns = (((width + gap) / (least + gap)).floor() as usize).max(1);
    let size = (width - gap * (columns as f32 - 1.)) / columns as f32;
    let rows = (((height + gap) / (size + gap)).floor() as usize).max(1);
    Grid {
        columns,
        rows,
        size,
    }
}

pub(crate) struct Palette {
    payload: State,
    pointer: Pointer,
    /// The text of the color just copied, for a moment.
    copied: Option<String>,
    forget: Option<Task<()>>,
    /// The swatches' room, as last laid out.
    room: Size<Pixels>,
}

impl Palette {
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
        self.copied = Some(entry.text.clone());
        self.forget = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(FORGET).await;
            let _ = this.update(cx, |this, cx| {
                this.copied = None;
                cx.notify();
            });
        }));
        cx.notify();
    }
}

impl MochiView for Palette {
    fn new(value: &Value, _init: ViewInit, _window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {
            payload: payload(value),
            pointer: Pointer::default(),
            copied: None,
            forget: None,
            room: Size::default(),
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.payload = payload(value);
        self.pointer = Pointer::default();
        cx.notify();
    }
}

impl Render for Palette {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let history = &self.payload.history;
        let gap = f32::from(t.space_small);
        let fits = grid(
            f32::from(self.room.width),
            f32::from(self.room.height),
            f32::from(t.control_height),
            gap,
        );
        let hovered = self.pointer.hovered.and_then(|index| history.get(index));
        let (line, tone) = match (&self.copied, hovered) {
            (Some(copied), _) => (format!("Copied {copied}"), t.foreground),
            (None, Some(entry)) => (entry.text.clone(), t.foreground),
            (None, None) => ("Recent colors".to_owned(), t.muted),
        };
        let header = div()
            .flex_none()
            .w_full()
            .flex()
            .items_center()
            .when(self.copied.is_some(), |header| {
                header.child(
                    div().flex_none().mr(t.space_tiny).child(
                        symbol("check")
                            .size(f32::from(t.text_caption))
                            .color(t.success),
                    ),
                )
            })
            .child(
                t.text(line)
                    .flex_1()
                    .min_w_0()
                    .mr(t.space_small)
                    .overflow_hidden()
                    .text_ellipsis()
                    .text_size(t.text_caption)
                    .font_weight(t.weight_label)
                    .text_color(tone),
            )
            .child(
                icon_button("pick", "colorize")
                    .size(14.)
                    .tone(Tone::Neutral)
                    .flex_none()
                    .on_click(cx.listener(|_, _, _, cx| {
                        cx.daemon().command(MODULE, "pick", Vec::<String>::new());
                    })),
            );
        let pointer = self.pointer;
        let shown = history.len().min(fits.columns * fits.rows);
        let swatches: Vec<AnyElement> = history[..shown]
            .iter()
            .enumerate()
            .map(|(index, entry)| {
                swatch_button(
                    "swatch",
                    entry,
                    index,
                    (px(fits.size), Some(t.radius_control)),
                    pointer,
                    cx,
                    |this: &mut Self, index, event, cx| this.swatch(index, event, cx),
                )
            })
            .collect();
        // Lays the swatches out again when their room changes size.
        let this = cx.entity();
        let measure = canvas(
            move |bounds, _, cx| {
                this.update(cx, |palette, cx| {
                    if palette.room != bounds.size {
                        palette.room = bounds.size;
                        cx.notify();
                    }
                });
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        let room = div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .mt(t.space_small)
            .child(measure)
            .when(history.is_empty(), |room| {
                room.child(
                    t.text("Colors you pick show here")
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_center()
                        .whitespace_normal()
                        .text_color(t.muted),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(gap))
                    .w(px(fits.size * fits.columns as f32 + gap * (fits.columns as f32 - 1.)))
                    .children(swatches),
            );
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(header)
            .child(room)
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Palette>(MODULE, "Palette");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swatches_stretch_to_fill_each_row() {
        // 16 by 7 cells of the default widget grid, less the header.
        let fits = grid(300., 100., 30., 8.);
        assert_eq!(fits.columns, 8);
        assert!((fits.size - 30.5).abs() < 1e-4);
        assert_eq!(fits.rows, 2);
    }

    #[test]
    fn at_least_one_swatch_fits() {
        let fits = grid(10., 0., 30., 8.);
        assert_eq!((fits.columns, fits.rows), (1, 1));
        assert_eq!(fits.size, 10.);
    }

    #[test]
    fn the_state_parses() {
        let parsed: State = payload(&serde_json::json!({
            "history": [{ "color": "#9ece6a", "swatch": "#9ece6a", "text": "#9ECE6A" }]
        }));
        assert_eq!(parsed.history[0].color, "#9ece6a");
        assert!(parsed.history[0].formats.is_empty());
    }
}
