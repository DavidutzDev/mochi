//! `Picked.qml`: a color just picked, and copied in the default format: a
//! big swatch and a row for each format. Clicking a row copies it.
//!
//! Also the color entry every view shares: what the module sends for each
//! color, in `Picked`'s payload and in its state's `history`.

use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Context, CursorStyle, Div, Hsla, InteractiveElement as _, IntoElement, ParentElement as _,
    Pixels, Render,
    StatefulInteractiveElement as _, Styled as _, Task, Window, div, px, transparent_black,
};
use mochi_ui_kit::edge_light::edge_light;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::theme::parse_color;
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, TransitionExt as _, Value, ViewInit,
    ease, payload,
};
use serde::Deserialize;

use crate::MODULE;

/// One format of a color: `{format, label, text}`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct FormatEntry {
    pub format: String,
    pub label: String,
    pub text: String,
}

/// One color, as the module's `entry` sends it.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Entry {
    /// The color's id, `#rrggbb`, what `copy` and `remove` take.
    pub color: String,
    /// The color to draw, `#rrggbb` or Qt's `#aarrggbb`.
    pub swatch: String,
    /// The color in the default format.
    pub text: String,
    pub formats: Vec<FormatEntry>,
}

impl Entry {
    /// The swatch as a color to draw, if it is one.
    pub fn swatch_color(&self) -> Option<Hsla> {
        swatch(&self.swatch)
    }
}

/// A `#rrggbb` or `#aarrggbb` string as a color.
pub(crate) fn swatch(text: &str) -> Option<Hsla> {
    parse_color(text).map(Hsla::from)
}

/// How round a box is: by a radius, or fully.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Round {
    By(Pixels),
    Full,
}

/// A box with a border as Qt's `Rectangle` draws one: the fill stops at
/// the border, so a translucent border shows what is behind the box, not
/// the fill. `Theme.border` is 5% white: it darkens a swatch's edge in QML,
/// where a GPUI border over the fill would lighten it. Returns the frame
/// and the fill; children go in the fill, the frame's only child.
pub(crate) fn framed(fill: Hsla, border: Hsla, width: Pixels, round: Round) -> (Div, Div) {
    let outer = div().border(width).border_color(border);
    let inner = div().size_full().bg(fill);
    match round {
        Round::By(radius) => (
            outer.rounded(radius),
            inner.rounded((radius - width).max(Pixels::ZERO)),
        ),
        Round::Full => (outer.rounded_full(), inner.rounded_full()),
    }
}

/// What the control center card, the page and the widget read: the
/// module's state.
#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct State {
    pub history: Vec<Entry>,
}

/// How long a check mark shows after a copy: `forget`'s 1500 ms.
pub(crate) const FORGET: Duration = Duration::from_millis(1500);

// design: Picked.qml's sizes
const WIDTH: f32 = 400.;
const SWATCH: f32 = 104.;
const ROW: f32 = 26.;
const LABEL_X: f32 = 8.;
const LABEL_WIDTH: f32 = 50.;

pub(crate) struct Picked {
    payload: Entry,
    /// The format copied last, for the check mark.
    copied: Option<String>,
    hovered: Option<usize>,
    flashed_at: Option<Instant>,
    forget: Option<Task<()>>,
}

impl Picked {
    fn copy(&mut self, format: String, cx: &mut Context<Self>) {
        cx.daemon()
            .command(MODULE, "copy", [self.payload.color.as_str(), &format]);
        self.copied = Some(format);
        self.flashed_at = Some(Instant::now());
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

impl MochiView for Picked {
    fn new(value: &Value, _init: ViewInit, _window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {
            payload: payload(value),
            copied: None,
            hovered: None,
            // The color went to the clipboard as it was picked.
            flashed_at: Some(Instant::now()),
            forget: None,
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.payload = payload(value);
        cx.notify();
    }
}

impl Render for Picked {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let color = self.payload.swatch_color();
        let rows = self
            .payload
            .formats
            .iter()
            .enumerate()
            .map(|(index, line)| {
                let hovered = self.hovered == Some(index);
                let copied = self.copied.as_deref() == Some(line.format.as_str());
                let format = line.format.clone();
                div()
                    .id(("format", index))
                    .relative()
                    .flex_none()
                    .w_full()
                    .h(px(ROW))
                    .rounded(t.radius_control)
                    .flex()
                    .items_center()
                    .cursor(CursorStyle::PointingHand)
                    .on_hover(cx.listener(move |this, hover: &bool, _, cx| {
                        if *hover {
                            this.hovered = Some(index);
                        } else if this.hovered == Some(index) {
                            this.hovered = None;
                        }
                        cx.notify();
                    }))
                    .on_click(cx.listener(move |this, _, _, cx| this.copy(format.clone(), cx)))
                    .child(
                        t.text(line.label.clone())
                            .flex_none()
                            .ml(px(LABEL_X))
                            .w(px(LABEL_WIDTH))
                            .overflow_hidden()
                            .text_size(t.text_caption)
                            .font_weight(t.weight_title)
                            .text_color(t.muted),
                    )
                    .child(
                        t.text(line.text.clone())
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .text_ellipsis()
                            .mr(t.space_small),
                    )
                    .child(
                        div()
                            .flex_none()
                            .mr(t.space_small)
                            // design: Picked.qml's 14 pixel mark
                            .size(px(14.))
                            .when(hovered || copied, |mark| {
                                mark.child(
                                    symbol(if copied { "check" } else { "copy" })
                                        .size(14.)
                                        .color(if copied { t.success } else { t.muted }),
                                )
                            }),
                    )
                    .transition(
                        ("format-hover", index),
                        if hovered { t.raised } else { transparent_black() },
                        t.fast,
                        ease::linear,
                        |row, fill| row.bg(fill),
                    )
            });
        let formats = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(2.)) // design: Picked.qml's 2 pixel spacing
            .child(
                t.text(format!("Copied {}", self.payload.text))
                    .pb(px(4.)) // design: Picked.qml's bottomPadding
                    .overflow_hidden()
                    .text_ellipsis()
                    .text_size(t.text_caption)
                    .text_color(t.muted),
            )
            .children(rows);
        div()
            .relative()
            .w(px(WIDTH))
            .p(t.padding)
            .child(
                edge_light("light")
                    .radius(f32::from(t.radius_surface))
                    .color(color.unwrap_or(t.accent))
                    .flashed_at(self.flashed_at),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_stretch()
                    .gap(t.space_medium)
                    .child(
                        {
                            let (frame, fill) = framed(
                                color.unwrap_or(transparent_black()),
                                t.border,
                                px(1.),
                                Round::By(t.radius_field),
                            );
                            frame.flex_none().w(px(SWATCH)).child(fill)
                        },
                    )
                    .child(formats),
            )
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Picked>(MODULE, "Picked");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The tour step's payload in `modules/colors/src/tour.rs`.
    #[test]
    fn the_payload_parses() {
        let parsed: Entry = payload(&json!({
            "color": "#7aa2f7",
            "swatch": "#7aa2f7",
            "text": "#7AA2F7",
            "formats": [
                { "format": "hex", "label": "HEX", "text": "#7AA2F7" },
                { "format": "rgb", "label": "RGB", "text": "rgb(122, 162, 247)" },
                { "format": "hsl", "label": "HSL", "text": "hsl(221, 89%, 72%)" },
                { "format": "oklch", "label": "OKLCH", "text": "oklch(0.72 0.13 263)" }
            ]
        }));
        assert_eq!(parsed.color, "#7aa2f7");
        assert_eq!(parsed.text, "#7AA2F7");
        assert_eq!(parsed.formats.len(), 4);
        assert_eq!(
            parsed.formats[3],
            FormatEntry {
                format: "oklch".into(),
                label: "OKLCH".into(),
                text: "oklch(0.72 0.13 263)".into()
            }
        );
        assert!(parsed.swatch_color().is_some());
    }

    #[test]
    fn a_translucent_swatch_keeps_its_alpha() {
        let color = swatch("#801e1e2e").map(|c| c.a);
        assert!(color.is_some_and(|a| (a - 128. / 255.).abs() < 1e-3));
        assert_eq!(swatch("nope"), None);
    }

    #[test]
    fn an_empty_payload_is_empty() {
        let parsed: Entry = payload(&json!(null));
        assert_eq!(parsed, Entry::default());
    }
}
