//! `Page.qml`: the control center page. A color chooser on the left, with
//! the saved colors beside it. Pick from the screen, drag through
//! saturation and value and along the hues, type a hex, rgb, hsl or named
//! color, copy it in five formats, and save or remove colors.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, AppContext as _, Bounds, Focusable as _, ClickEvent, Context, CursorStyle, Entity, Hsla,
    InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement as _, Pixels, Point, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Task, Window, canvas, div, hsla, px, relative,
    rgba,
};
use mochi_ui_kit::button::{Tone, button, icon_button};
use mochi_ui_kit::gradient::{Direction, gradient, rounded_gradient, stop};
use mochi_ui_kit::scroll::scroll_area;
use mochi_ui_kit::small::panel_header;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::text_field::{TextEvent, TextField};
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, Theme, TransitionExt as _, Value,
    ViewInit, ease, payload,
};

use crate::MODULE;
use crate::color_math::{self as cm, Rgb};
use crate::picked::{Entry, Round, State, framed};

/// `forget`'s interval on this page.
const FORGET: Duration = Duration::from_millis(1600);

// design: Page.qml's sizes
const CONTENT_HEIGHT: f32 = 390.;
const TOP_BOX: f32 = 180.;
const SWATCH_SHARE: f32 = 0.36;
const HUE_HEIGHT: f32 = 20.;
const SV_RING: f32 = 20.;
const SV_LINE: f32 = 2.5;
const SV_MARGIN: f32 = 2.;
const HUE_RING: f32 = 24.;
const HUE_LINE: f32 = 3.;
const FORMAT_HEIGHT: f32 = 52.;
const APPLY_WIDTH: f32 = 52.;
const ROW_HEIGHT: f32 = 48.;

/// The coral the chooser starts at, `#fb542b`.
const START: cm::Hsv = cm::Hsv {
    h: 0.03285,
    s: 0.8287,
    v: 0.9843,
};

/// How the last color typed in went.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Feedback {
    #[default]
    None,
    Ok,
    Error,
}

/// What the pointer drags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Drag {
    SatVal,
    Hue,
}

/// A color in HSV, 0..1 each, as `Qt.hsva` draws it.
fn hsva(h: f64, s: f64, v: f64) -> Hsla {
    let (h, s, v) = (h.rem_euclid(1.) as f32, s.clamp(0., 1.) as f32, v.clamp(0., 1.) as f32);
    let l = v * (1. - s / 2.);
    let sl = if l <= 0. || l >= 1. {
        0.
    } else {
        (v - l) / l.min(1. - l)
    };
    hsla(h, sl, l, 1.)
}

/// `Qt.lighter(color, factor)`: the HSV value times `factor`, taking
/// saturation off for what goes past white.
fn lighter(color: Hsla, factor: f32) -> Hsla {
    let l = color.l;
    let v = l + color.s * l.min(1. - l);
    let s = if v > 0. { 2. * (1. - l / v) } else { 0. };
    let mut v = v * factor;
    let mut s = s;
    if v > 1. {
        s = (s - (v - 1.)).max(0.);
        v = 1.;
    }
    let mut lighter = hsva(f64::from(color.h), f64::from(s), f64::from(v));
    lighter.a = color.a;
    lighter
}

/// The history filtered by the search: in the id or the default text.
fn filtered<'a>(colors: &'a [Entry], search: &str) -> Vec<(usize, &'a Entry)> {
    let query = search.trim().to_lowercase();
    colors
        .iter()
        .enumerate()
        .filter(|(_, entry)| {
            query.is_empty()
                || entry.color.to_lowercase().contains(&query)
                || entry.text.to_lowercase().contains(&query)
        })
        .collect()
}

/// The second line of a history row: its RGB text, or the default one.
fn subtitle(entry: &Entry) -> &str {
    entry
        .formats
        .iter()
        .find(|format| format.format == "rgb")
        .map_or(entry.text.as_str(), |format| format.text.as_str())
}

fn title(colors: usize) -> String {
    if colors == 1 {
        "1 color saved".into()
    } else {
        format!("{colors} colors saved")
    }
}

pub(crate) struct Page {
    payload: State,
    hue: f64,
    saturation: f64,
    value: f64,
    /// Which copy or save just happened, for its check mark.
    copied_key: Option<SharedString>,
    feedback: Feedback,
    search: String,
    input: Entity<TextField>,
    search_field: Entity<TextField>,
    forget: Option<Task<()>>,
    swatch_hovered: bool,
    save_hovered: bool,
    save_pressed: bool,
    drag: Option<Drag>,
    sat_val_bounds: Rc<Cell<Bounds<Pixels>>>,
    hue_bounds: Rc<Cell<Bounds<Pixels>>>,
}

impl Page {
    fn rgb(&self) -> Rgb {
        cm::hsv_to_rgb(self.hue, self.saturation, self.value)
    }

    fn hex(&self) -> String {
        let Rgb { r, g, b } = self.rgb();
        cm::rgb_to_hex(f64::from(r), f64::from(g), f64::from(b), false)
    }

    /// Clears the check marks and the field's color after a moment.
    fn forget_later(&mut self, cx: &mut Context<Self>) {
        self.forget = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(FORGET).await;
            let _ = this.update(cx, |this, cx| {
                this.copied_key = None;
                this.feedback = Feedback::None;
                cx.notify();
            });
        }));
    }

    fn copy_text(&mut self, text: &str, key: impl Into<SharedString>, cx: &mut Context<Self>) {
        cx.daemon().command("clipboard", "copy-text", [text]);
        self.copied_key = Some(key.into());
        self.forget_later(cx);
        cx.notify();
    }

    fn add_to_history(&mut self, cx: &mut Context<Self>) {
        cx.daemon().command(MODULE, "add", [self.hex()]);
        self.copied_key = Some("ADD".into());
        self.forget_later(cx);
        cx.notify();
    }

    fn set_rgb(&mut self, rgb: Rgb) {
        let hsv = cm::rgb_to_hsv(rgb.r, rgb.g, rgb.b);
        self.hue = hsv.h;
        self.saturation = hsv.s;
        self.value = hsv.v;
    }

    fn select_color(&mut self, hex: &str, cx: &mut Context<Self>) {
        if let Some(rgb) = cm::hex_to_rgb(hex) {
            self.set_rgb(rgb);
            cx.notify();
        }
    }

    fn apply_custom_color(&mut self, input: &str, cx: &mut Context<Self>) {
        match cm::parse_color_string(input) {
            Some(rgb) => {
                self.set_rgb(rgb);
                self.feedback = Feedback::Ok;
            }
            None => self.feedback = Feedback::Error,
        }
        self.forget_later(cx);
        cx.notify();
    }

    /// The field's text applied, unless it is blank.
    fn apply_input(&mut self, cx: &mut Context<Self>) {
        let text = self.input.read(cx).text().to_owned();
        if !text.trim().is_empty() {
            self.apply_custom_color(&text, cx);
        }
    }

    /// Follows the pointer through saturation and value, or the hues.
    fn drag_to(&mut self, at: Point<Pixels>) {
        match self.drag {
            Some(Drag::SatVal) => {
                let bounds = self.sat_val_bounds.get();
                let range_x = f32::from(bounds.size.width) - SV_RING - SV_MARGIN * 2.;
                let range_y = f32::from(bounds.size.height) - SV_RING - SV_MARGIN * 2.;
                if range_x > 0. && range_y > 0. {
                    let x = f32::from(at.x - bounds.origin.x) - SV_MARGIN - SV_RING / 2.;
                    let y = f32::from(at.y - bounds.origin.y) - SV_MARGIN - SV_RING / 2.;
                    self.saturation = f64::from((x / range_x).clamp(0., 1.));
                    self.value = f64::from((1. - y / range_y).clamp(0., 1.));
                }
            }
            Some(Drag::Hue) => {
                let bounds = self.hue_bounds.get();
                let range = f32::from(bounds.size.width) - HUE_RING;
                if range > 0. {
                    let x = f32::from(at.x - bounds.origin.x) - HUE_RING / 2.;
                    self.hue = f64::from((x / range).clamp(0., 1.));
                }
            }
            None => {}
        }
    }

    fn press(&mut self, drag: Drag, event: &MouseDownEvent, cx: &mut Context<Self>) {
        self.drag = Some(drag);
        self.drag_to(event.position);
        cx.notify();
    }

    /// Keeps dragging when the pointer leaves the box, as a held
    /// `MouseArea` does, and lets go on release anywhere.
    fn drag_tracker(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let this = cx.entity();
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let moved = this.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if !phase.bubble() {
                        return;
                    }
                    moved.update(cx, |page, cx| {
                        if page.drag.is_none() {
                            return;
                        }
                        if event.pressed_button == Some(MouseButton::Left) {
                            page.drag_to(event.position);
                        } else {
                            page.drag = None;
                        }
                        cx.notify();
                    });
                });
                let released = this.clone();
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase.bubble() {
                        released.update(cx, |page, _| page.drag = None);
                    }
                });
            },
        )
        .absolute()
        .size_full()
    }

    /// A box showing the current color in one format: a click copies it,
    /// a double click puts it in the field to edit.
    fn format(
        &self,
        label: &'static str,
        value: String,
        small: bool,
        editable: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = cx.theme();
        let copied = self.copied_key.as_deref() == Some(label);
        let text = value.clone();
        let (frame, fill) = framed(t.surface, t.border, px(1.), Round::By(t.radius_control));
        let highlight = t.highlight;
        let fill = fill
            .group_hover(label, move |style| style.bg(highlight))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(2.)) // design: Page.qml's 2 pixel spacing
            .child(
                t.text(label)
                    .text_size(t.text_caption)
                    .font_weight(t.weight_title)
                    .text_color(t.muted),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(t.space_tiny)
                    .child(
                        t.text(value)
                            .when(small, |text| text.text_size(t.text_caption))
                            .font_weight(t.weight_label),
                    )
                    .when(copied, |row| {
                        row.child(symbol("check").size(11.).color(t.success))
                    }),
            );
        frame
            .id(label)
            .group(label)
            .flex_1()
            .min_w_0()
            .h(px(FORMAT_HEIGHT))
            .cursor(CursorStyle::PointingHand)
            .child(fill)
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                if event.click_count() < 2 {
                    this.copy_text(&text, label, cx);
                } else if editable {
                    let field = this.input.clone();
                    field.update(cx, |field, cx| field.set_text(text.clone(), cx));
                    let focus = field.read(cx).focus_handle(cx);
                    window.focus(&focus, cx);
                }
            }))
            .into_any_element()
    }

    fn save(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = cx.theme();
        let saved = self.copied_key.as_deref() == Some("ADD");
        let fill = if self.save_hovered {
            lighter(t.accent, 1.1)
        } else {
            t.accent
        };
        let face = div()
            .size_full()
            .rounded(t.radius_control)
            .bg(fill)
            .flex()
            .items_center()
            .justify_center()
            .gap(t.space_small)
            .child(
                symbol(if saved { "check" } else { "plus" })
                    .size(13.)
                    .color(t.on_accent),
            )
            .child(
                t.text(if saved { "Saved" } else { "Save" })
                    .font_weight(t.weight_title)
                    .text_color(t.on_accent),
            );
        div()
            .id("save")
            .flex_1()
            .min_w_0()
            .h(px(FORMAT_HEIGHT))
            .flex()
            .items_center()
            .justify_center()
            .cursor(CursorStyle::PointingHand)
            .on_hover(cx.listener(|this, hover: &bool, _, cx| {
                this.save_hovered = *hover;
                if !hover {
                    this.save_pressed = false;
                }
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.save_pressed = true;
                    cx.notify();
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.save_pressed = false;
                    cx.notify();
                }),
            )
            .on_click(cx.listener(|this, _, _, cx| this.add_to_history(cx)))
            .child(div().flex_none().size_full().child(face).transition(
                "save-scale",
                if self.save_pressed { 0.96_f32 } else { 1. },
                t.fast,
                ease::linear,
                |face, scale| face.w(relative(scale)).h(relative(scale)),
            ))
            .into_any_element()
    }

    /// The color, and saturation and value to drag through.
    fn top_box(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = cx.theme();
        let color = hsva(self.hue, self.saturation, self.value);
        let copied = self.copied_key.as_deref() == Some("SWATCH");
        let hex = self.hex();
        let swatch = div()
            .id("swatch")
            .flex_none()
            .w(relative(SWATCH_SHARE))
            .h_full()
            .bg(color)
            .flex()
            .items_center()
            .justify_center()
            .cursor(CursorStyle::PointingHand)
            .on_hover(cx.listener(|this, hover: &bool, _, cx| {
                this.swatch_hovered = *hover;
                cx.notify();
            }))
            .on_click(cx.listener(move |this, _, _, cx| this.copy_text(&hex, "SWATCH", cx)))
            .child(
                div()
                    .size(t.control_height)
                    .rounded_full()
                    .bg(t.surface)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        symbol(if copied { "check" } else { "copy" })
                            .size(14.)
                            .color(if copied { t.success } else { t.foreground }),
                    )
                    .transition(
                        "swatch-hover",
                        if self.swatch_hovered { 0.9_f32 } else { 0. },
                        t.fast,
                        ease::linear,
                        |circle, opacity| circle.opacity(opacity),
                    ),
            );
        let bounds = self.sat_val_bounds.clone();
        let thumb_room = div()
            .absolute()
            .left(px(SV_MARGIN))
            .top(px(SV_MARGIN))
            .right(px(SV_MARGIN + SV_RING))
            .bottom(px(SV_MARGIN + SV_RING))
            .child(
                div()
                    .absolute()
                    .left(relative(self.saturation as f32))
                    .top(relative(1. - self.value as f32))
                    .child(ring(SV_RING, SV_LINE, None)),
            );
        let picker = div()
            .id("sat-val")
            .relative()
            .flex_1()
            .h_full()
            .overflow_hidden()
            .bg(hsva(self.hue, 1., 1.))
            .cursor(CursorStyle::Crosshair)
            .child(
                canvas(move |b, _, _| bounds.set(b), |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            )
            // Saturation, from white on the left.
            .child(
                gradient(
                    Direction::Horizontal,
                    &[
                        stop(0., rgba(0xffffffff)), // design: saturation's scale
                        stop(1., rgba(0xffffff00)), // design: saturation's scale
                    ],
                )
                .absolute()
                .inset_0(),
            )
            // Value, to black at the bottom.
            .child(
                gradient(
                    Direction::Vertical,
                    &[
                        stop(0., rgba(0x00000000)), // design: value's scale
                        stop(1., rgba(0x000000ff)), // design: value's scale
                    ],
                )
                .absolute()
                .inset_0(),
            )
            .child(thumb_room)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    this.press(Drag::SatVal, event, cx);
                }),
            );
        div()
            .flex_none()
            .w_full()
            .h(px(TOP_BOX))
            .rounded(t.radius_surface)
            .bg(t.surface)
            .overflow_hidden()
            .flex()
            .child(swatch)
            .child(picker)
    }

    /// The hue strip.
    fn hue_slider(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let bounds = self.hue_bounds.clone();
        // design: the hues
        let hues = [
            stop(0., rgba(0xff0000ff)),
            stop(0.167, rgba(0xffff00ff)),
            stop(0.333, rgba(0x00ff00ff)),
            stop(0.5, rgba(0x00ffffff)),
            stop(0.667, rgba(0x0000ffff)),
            stop(0.833, rgba(0xff00ffff)),
            stop(1., rgba(0xff0000ff)),
        ];
        div()
            .id("hue")
            .flex_none()
            .relative()
            .w_full()
            .h(px(HUE_HEIGHT))
            .cursor(CursorStyle::PointingHand)
            .child(
                canvas(move |b, _, _| bounds.set(b), |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .child(rounded_gradient(
                        Direction::Horizontal,
                        &hues,
                        px(HUE_HEIGHT / 2.),
                    )),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right(px(HUE_RING))
                    .top(px((HUE_HEIGHT - HUE_RING) / 2.))
                    .child(
                        div()
                            .absolute()
                            .left(relative(self.hue as f32))
                            .child(ring(HUE_RING, HUE_LINE, Some(hsva(self.hue, 1., 1.)))),
                    ),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    this.press(Drag::Hue, event, cx);
                }),
            )
    }

    /// Any hex, rgb, hsl or named color.
    fn input_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = cx.theme();
        let (tone, icon) = match self.feedback {
            Feedback::Error => (t.danger, t.danger),
            Feedback::Ok => (t.success, t.success),
            Feedback::None => (t.border, t.muted),
        };
        let width = if self.feedback == Feedback::None {
            1.
        } else {
            1.5
        };
        let apply = div()
            .id("apply")
            .flex_none()
            .w(px(APPLY_WIDTH))
            .h(t.control_height - t.space_small)
            .mr(t.space_tiny)
            .rounded_full()
            .bg(t.raised)
            .hover(|style| style.bg(t.highlight))
            .cursor(CursorStyle::PointingHand)
            .flex()
            .items_center()
            .justify_center()
            .gap(t.space_tiny)
            .child(symbol("check").size(11.).color(if self.feedback == Feedback::Ok {
                t.success
            } else {
                t.foreground
            }))
            .child(
                t.text("Set")
                    .text_size(t.text_caption)
                    .font_weight(t.weight_title),
            )
            .on_click(cx.listener(|this, _, _, cx| this.apply_input(cx)));
        let (frame, fill) = framed(t.surface, t.border, px(width), Round::Full);
        let fill = fill
            .flex()
            .items_center()
            .child(
                div()
                    .flex_none()
                    .ml(t.space_medium - px(width))
                    .child(symbol("edit").size(13.).color(icon)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .mx(t.space_small)
                    .overflow_hidden()
                    .child(self.input.clone()),
            )
            .child(apply);
        frame
            .flex_none()
            .w_full()
            .h(t.control_height)
            .child(fill)
            .transition(
                "input-border",
                tone,
                t.fast,
                ease::linear,
                |bar, color| bar.border_color(color),
            )
    }

    fn history_row(&self, index: usize, entry: &Entry, cx: &mut Context<Self>) -> AnyElement {
        let t = cx.theme();
        let copied = self.copied_key.as_deref() == Some(entry.color.as_str());
        let color = entry.color.clone();
        let copy = entry.color.clone();
        let remove = entry.color.clone();
        let group = SharedString::from(format!("row-{index}"));
        let (frame, fill) = framed(t.surface, t.border, px(1.), Round::By(t.radius_control));
        let (swatch_frame, swatch_fill) = framed(
            entry.swatch_color().unwrap_or_default(),
            t.border,
            px(1.),
            Round::By(t.radius_control),
        );
        let highlight = t.highlight;
        let fill = fill
            .group_hover(group.clone(), move |style| style.bg(highlight))
            .px(t.space_small - px(1.))
            .flex()
            .items_center()
            .gap(t.space_small)
            .child(
                swatch_frame
                    .flex_none()
                    .size(t.control_height)
                    .child(swatch_fill),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(1.)) // design: Page.qml's 1 pixel spacing
                    .child(t.text(entry.color.clone()).font_weight(t.weight_title))
                    .child(
                        t.text(subtitle(entry).to_owned())
                            .text_size(t.text_caption)
                            .text_color(t.muted),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(t.space_tiny)
                    .child(
                        icon_button(("copy", index), if copied { "check" } else { "copy" })
                            .size(13.)
                            .tone(Tone::Neutral)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.copy_text(&copy, copy.clone(), cx);
                            })),
                    )
                    .child(
                        icon_button(("remove", index), "trash")
                            .size(13.)
                            .tone(Tone::Neutral)
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.daemon().command(MODULE, "remove", [remove.as_str()]);
                            })),
                    ),
            );
        frame
            .id(("row", index))
            .group(group)
            .flex_none()
            .w_full()
            .h(px(ROW_HEIGHT))
            .cursor(CursorStyle::PointingHand)
            .on_click(cx.listener(move |this, _, _, cx| this.select_color(&color, cx)))
            .child(fill)
            .into_any_element()
    }

    /// The saved colors, with a search over them.
    fn history(&self, t: &Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let colors = &self.payload.history;
        let shown = filtered(colors, &self.search);
        let rows: Vec<AnyElement> = shown
            .iter()
            .map(|(index, entry)| self.history_row(*index, entry, cx))
            .collect();
        let (search, search_fill) = framed(t.surface, t.border, px(1.), Round::Full);
        let search_fill = search_fill
            .flex()
            .items_center()
            .child(
                div()
                    .flex_none()
                    .ml(t.space_medium - px(1.))
                    .child(symbol("search").size(13.).color(t.muted)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .ml(t.space_small)
                    .mr(t.space_medium - px(1.))
                    .overflow_hidden()
                    .child(self.search_field.clone()),
            );
        let search = search
            .flex_none()
            .w_full()
            .h(t.control_height)
            .child(search_fill);
        let empty = shown.is_empty().then(|| {
            let lines: &[&str] = if colors.is_empty() {
                &["No colors saved yet", "Pick or save a color"]
            } else {
                &["No matches"]
            };
            div()
                .flex_none()
                .w_full()
                .pt(t.space_large)
                .flex()
                .flex_col()
                .items_center()
                .children(lines.iter().map(|line| t.text(*line).text_color(t.muted)))
        });
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .gap(t.space_small)
            .child(search)
            .children(empty)
            .child(
                scroll_area("history")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .content({
                        let gap = t.space_small;
                        move |content| content.flex().flex_col().gap(gap)
                    })
                    .children(rows),
            )
    }
}

/// A ring around a thumb, light inside dark, so it shows on any color.
fn ring(outer: f32, line: f32, fill: Option<Hsla>) -> impl IntoElement {
    div()
        .size(px(outer))
        .rounded_full()
        .border_1()
        .border_color(rgba(0x00000080)) // design: a dark edge that shows on any color
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .size(px(outer - 4.))
                .rounded_full()
                .when_some(fill, |inner, fill| inner.bg(fill))
                .border(px(line))
                .border_color(rgba(0xffffffff)), // design: a light ring that shows on any color
        )
}

impl MochiView for Page {
    fn new(value: &Value, _init: ViewInit, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let payload: State = payload(value);
        let input = cx.new(|cx| {
            let mut field = TextField::new(cx);
            field.set_placeholder("Set a color, like #fb542b or coral", cx);
            field
        });
        cx.subscribe(&input, |this: &mut Self, _, event: &TextEvent, cx| {
            if *event == TextEvent::Submit {
                this.apply_input(cx);
            }
        })
        .detach();
        // `onEditingFinished`: leaving the field applies it too.
        let input_focus = input.read(cx).focus_handle(cx);
        cx.on_blur(&input_focus, window, |this: &mut Self, _, cx| this.apply_input(cx))
            .detach();
        let search_field = cx.new(|cx| {
            let mut field = TextField::new(cx);
            field.set_placeholder(search_placeholder(payload.history.len()), cx);
            field
        });
        cx.subscribe(&search_field, |this: &mut Self, field, event: &TextEvent, cx| {
            if *event == TextEvent::Changed {
                this.search = field.read(cx).text().to_owned();
                cx.notify();
            }
        })
        .detach();
        Self {
            payload,
            hue: START.h,
            saturation: START.s,
            value: START.v,
            copied_key: None,
            feedback: Feedback::None,
            search: String::new(),
            input,
            search_field,
            forget: None,
            swatch_hovered: false,
            save_hovered: false,
            save_pressed: false,
            drag: None,
            sat_val_bounds: Rc::default(),
            hue_bounds: Rc::default(),
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.payload = payload(value);
        let placeholder = search_placeholder(self.payload.history.len());
        self.search_field
            .update(cx, |field, cx| field.set_placeholder(placeholder, cx));
        cx.notify();
    }
}

fn search_placeholder(colors: usize) -> String {
    format!("Search {colors} saved colors")
}

impl Render for Page {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let Rgb { r, g, b } = self.rgb();
        let colors = self.payload.history.len();
        let toolbar = panel_header("toolbar", title(colors))
            .child(
                button("pick")
                    .tone(Tone::Accent)
                    .icon("colorize")
                    .text("Pick a color")
                    .on_click(cx.listener(|_, _, _, cx| {
                        cx.daemon().command(MODULE, "start", Vec::<String>::new());
                    })),
            )
            .when(colors > 0, |toolbar| {
                toolbar.child(button("clear").icon("trash").text("Clear").on_click(
                    cx.listener(|_, _, _, cx| {
                        cx.daemon().command(MODULE, "clear", Vec::<String>::new());
                    }),
                ))
            });
        let formats = div()
            .flex_none()
            .w_full()
            .flex()
            .gap(t.space_small)
            .child(self.format("HEX", self.hex(), false, true, cx))
            .child(self.format("RGB", cm::format_rgb(r, g, b), false, true, cx))
            .child(self.format("CMYK", cm::format_cmyk(r, g, b), true, false, cx));
        let more = div()
            .flex_none()
            .w_full()
            .flex()
            .gap(t.space_small)
            .child(self.format(
                "HSV",
                cm::format_hsv(self.hue, self.saturation, self.value),
                true,
                true,
                cx,
            ))
            .child(self.format("HSL", cm::format_hsl(r, g, b), true, true, cx))
            .child(self.save(cx));
        let chooser = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(t.space_small)
            .child(self.top_box(cx))
            .child(self.hue_slider(cx))
            .child(self.input_bar(cx))
            .child(formats)
            .child(more);
        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .child(self.drag_tracker(cx))
            .child(toolbar)
            .child(
                div()
                    .flex_none()
                    .mt(t.space_medium)
                    .w_full()
                    .h(px(CONTENT_HEIGHT))
                    .flex()
                    .gap(t.space_medium)
                    .child(chooser)
                    .child(self.history(&t, cx)),
            )
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Page>(MODULE, "Page");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn entry(color: &str, text: &str) -> Entry {
        Entry {
            color: color.into(),
            swatch: color.into(),
            text: text.into(),
            formats: Vec::new(),
        }
    }

    /// The tour's chooser step in `modules/colors/src/tour.rs`.
    #[test]
    fn the_payload_parses() {
        let parsed: State = payload(&json!({
            "format": "hex",
            "picking": false,
            "history": [
                { "color": "#7aa2f7", "swatch": "#7aa2f7", "text": "#7AA2F7",
                  "formats": [{ "format": "hex", "label": "HEX", "text": "#7AA2F7" }] },
                { "color": "#f7768e", "swatch": "#f7768e", "text": "#F7768E",
                  "formats": [{ "format": "hex", "label": "HEX", "text": "#F7768E" }] },
                { "color": "#9ece6a", "swatch": "#9ece6a", "text": "#9ECE6A",
                  "formats": [{ "format": "hex", "label": "HEX", "text": "#9ECE6A" }] }
            ]
        }));
        assert_eq!(parsed.history.len(), 3);
        assert_eq!(subtitle(&parsed.history[2]), "#9ECE6A");
        assert_eq!(title(parsed.history.len()), "3 colors saved");
        assert_eq!(title(1), "1 color saved");
    }

    #[test]
    fn the_start_color_is_coral() {
        let rgb = cm::hsv_to_rgb(START.h, START.s, START.v);
        assert_eq!(
            cm::rgb_to_hex(f64::from(rgb.r), f64::from(rgb.g), f64::from(rgb.b), false),
            "#fb542b"
        );
    }

    #[test]
    fn rows_show_rgb_when_they_have_it() {
        let mut row = entry("#7aa2f7", "#7AA2F7");
        assert_eq!(subtitle(&row), "#7AA2F7");
        row.formats.push(crate::picked::FormatEntry {
            format: "rgb".into(),
            label: "RGB".into(),
            text: "rgb(122, 162, 247)".into(),
        });
        assert_eq!(subtitle(&row), "rgb(122, 162, 247)");
    }

    #[test]
    fn the_search_matches_id_or_text() {
        let colors = [entry("#7aa2f7", "#7AA2F7"), entry("#f7768e", "rgb(247, 118, 142)")];
        assert_eq!(filtered(&colors, "").len(), 2);
        assert_eq!(filtered(&colors, " 7AA ")[0].0, 0);
        assert_eq!(filtered(&colors, "247, 118")[0].0, 1);
        assert!(filtered(&colors, "zzz").is_empty());
    }

    #[test]
    fn hsv_draws_as_qt_does() {
        let red = hsva(0., 1., 1.);
        assert!((red.l - 0.5).abs() < 1e-6 && (red.s - 1.).abs() < 1e-6);
        let white = hsva(0.3, 0., 1.);
        assert!((white.l - 1.).abs() < 1e-6);
        let black = hsva(0.3, 1., 0.);
        assert!(black.l.abs() < 1e-6);
    }

    #[test]
    fn lighter_raises_the_value() {
        let orange = hsva(0.1, 1., 0.8);
        let light = lighter(orange, 1.1);
        let expected = hsva(0.1, 1., 0.88);
        assert!((light.l - expected.l).abs() < 1e-4, "{light:?} {expected:?}");
        let full = lighter(hsva(0.1, 1., 1.), 1.1);
        let expected = hsva(0.1, 0.9, 1.);
        assert!((full.s - expected.s).abs() < 1e-4 && (full.l - expected.l).abs() < 1e-4);
    }
}
