//! `ColorPopover.qml`: picks a color. Saturation and brightness on the
//! square, the hue and the opacity on the bars under it, or the hex typed
//! in. A helper component the panel shows for a color option: it says
//! [`Picked`] as the pointer moves, and the owner sends it on
//! (`OptionView::send_soon`).

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AppContext as _, Bounds, Context, Div, Entity, EventEmitter, Hsla, InteractiveElement as _,
    IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement as _,
    Pixels, Point, Render, Rgba, Styled as _, Subscription, Window, canvas, div, px,
};
use mochi_ui_kit::ActiveTheme as _;
use mochi_ui_kit::Registry;
use mochi_ui_kit::gradient::{Direction, rounded_gradient, stop};
use mochi_ui_kit::theme::parse_color;

use crate::option::{Entry, EntryEvent};

/// The color picked: `#rrggbb`, or `#aarrggbb` when it isn't opaque.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Picked(pub String);

const WIDTH: f32 = 248.; // design: ColorPopover.qml's width
const SQUARE: f32 = 150.; // design: the square's height
const BAR: f32 = 14.; // design: the hue and opacity bars' height
const SQUARE_MARK: f32 = 14.; // design: the square's ring
const BAR_MARK: f32 = 18.; // design: the bars' rings
const MARK_BORDER: f32 = 2.; // design: the rings' width
/// The bars take the pointer this far around them.
const BAR_MARGIN: f32 = 4.; // design: ColorPopover.qml's `anchors.margins: -4`

/// What the pointer is moving.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Square,
    Hue,
    Alpha,
}

/// A color as hue, saturation, value and alpha, each 0 to 1, as Qt's
/// `hsvHue` and friends read it. A gray has no hue: `None`.
pub(crate) fn to_hsv(color: Rgba) -> (Option<f32>, f32, f32, f32) {
    let max = color.r.max(color.g).max(color.b);
    let min = color.r.min(color.g).min(color.b);
    let delta = max - min;
    let value = max;
    let saturation = if max > 0. { delta / max } else { 0. };
    let hue = if delta <= f32::EPSILON {
        None
    } else {
        let sector = if max == color.r {
            ((color.g - color.b) / delta).rem_euclid(6.)
        } else if max == color.g {
            (color.b - color.r) / delta + 2.
        } else {
            (color.r - color.g) / delta + 4.
        };
        Some(sector / 6.)
    };
    (hue, saturation, value, color.a)
}

/// `Qt.hsva(..)`.
pub(crate) fn from_hsv(hue: f32, saturation: f32, value: f32, alpha: f32) -> Rgba {
    let h = (hue.rem_euclid(1.)) * 6.;
    let c = value * saturation;
    let x = c * (1. - ((h % 2.) - 1.).abs());
    let m = value - c;
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.),
        1 => (x, c, 0.),
        2 => (0., c, x),
        3 => (0., x, c),
        4 => (x, 0., c),
        _ => (c, 0., x),
    };
    Rgba {
        r: r + m,
        g: g + m,
        b: b + m,
        a: alpha,
    }
}

/// `#rrggbb`, or `#aarrggbb` when it isn't opaque, as theme.toml takes them.
pub(crate) fn hex(hue: f32, saturation: f32, value: f32, alpha: f32) -> String {
    let color = from_hsv(hue, saturation, value, alpha);
    let byte = |v: f32| format!("{:02x}", (v.clamp(0., 1.) * 255.).round() as u8);
    let rgb = format!("{}{}{}", byte(color.r), byte(color.g), byte(color.b));
    if alpha < 1. {
        format!("#{}{rgb}", byte(alpha))
    } else {
        format!("#{rgb}")
    }
}

/// Whether `text` is a hex color theme.toml takes.
pub(crate) fn valid_hex(text: &str) -> bool {
    text.strip_prefix('#').is_some_and(|digits| {
        (digits.len() == 6 || digits.len() == 8) && digits.chars().all(|c| c.is_ascii_hexdigit())
    })
}

pub(crate) struct ColorPopover {
    value: String,
    hue: f32,
    saturation: f32,
    brightness: f32,
    alpha: f32,
    /// Set while the pointer moves, so the daemon's answers don't move the
    /// marks back under it.
    dragging: Option<Target>,
    square: Rc<Cell<Bounds<Pixels>>>,
    hue_bar: Rc<Cell<Bounds<Pixels>>>,
    alpha_bar: Rc<Cell<Bounds<Pixels>>>,
    entry: Entity<Entry>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<Picked> for ColorPopover {}

impl ColorPopover {
    pub fn new(value: &str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let entry = cx.new(|cx| {
            let mut entry = Entry::new(window, cx);
            entry.set_mono(true, cx);
            entry
        });
        let subscription = cx.subscribe(&entry, |this, _, event: &EntryEvent, cx| {
            if let EntryEvent::Accepted(text) = event {
                let typed = text.trim();
                if valid_hex(typed) {
                    this.read(typed);
                    cx.emit(Picked(typed.to_lowercase()));
                    cx.notify();
                }
            }
        });
        let mut this = Self {
            value: String::new(),
            hue: 0.,
            saturation: 0.,
            brightness: 0.,
            alpha: 1.,
            dragging: None,
            square: Rc::default(),
            hue_bar: Rc::default(),
            alpha_bar: Rc::default(),
            entry,
            _subscriptions: vec![subscription],
        };
        this.set_value(value, window, cx);
        this
    }

    /// The owner's value. Read unless the pointer is moving.
    pub fn set_value(&mut self, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.value == value {
            return;
        }
        self.value = value.to_owned();
        if self.dragging.is_none() {
            self.read(value);
        }
        let text = self.value.clone();
        self.entry
            .update(cx, |entry, cx| entry.set_text(&text, window, cx));
        cx.notify();
    }

    fn read(&mut self, text: &str) {
        let Some(color) = parse_color(text) else {
            return;
        };
        let (hue, saturation, value, alpha) = to_hsv(color);
        // A gray has no hue: keep the one picked.
        if let Some(hue) = hue {
            self.hue = hue;
        }
        self.saturation = saturation;
        self.brightness = value;
        self.alpha = alpha;
    }

    fn pick(&mut self, target: Target, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.dragging = Some(target);
        match target {
            Target::Square => {
                let bounds = self.square.get();
                let (x, y) = fraction(bounds, at);
                self.saturation = x;
                self.brightness = 1. - y;
            }
            Target::Hue | Target::Alpha => {
                let bounds = if target == Target::Hue {
                    self.hue_bar.get()
                } else {
                    self.alpha_bar.get()
                };
                let width = f32::from(bounds.size.width);
                let at = if width > 0. {
                    (f32::from(at.x - bounds.origin.x) / width).clamp(0., 1.)
                } else {
                    0.
                };
                if target == Target::Hue {
                    self.hue = at.min(0.999);
                } else {
                    self.alpha = at;
                }
            }
        }
        cx.emit(Picked(hex(
            self.hue,
            self.saturation,
            self.brightness,
            self.alpha,
        )));
        cx.notify();
    }
}

/// Where `at` falls in `bounds`, each 0 to 1.
fn fraction(bounds: Bounds<Pixels>, at: Point<Pixels>) -> (f32, f32) {
    let width = f32::from(bounds.size.width).max(1.);
    let height = f32::from(bounds.size.height).max(1.);
    (
        (f32::from(at.x - bounds.origin.x) / width).clamp(0., 1.),
        (f32::from(at.y - bounds.origin.y) / height).clamp(0., 1.),
    )
}

/// A ring that shows on any color.
fn mark(size: f32) -> Div {
    div()
        .absolute()
        .size(px(size))
        .rounded_full()
        .border(px(MARK_BORDER))
        .border_color(gpui::white()) // design: the mark shows on any color
}

impl ColorPopover {
    /// Records `bounds` of an area and follows the pointer anywhere in the
    /// window while it drags there, like a MouseArea.
    fn tracker(
        &self,
        cell: &Rc<Cell<Bounds<Pixels>>>,
        target: Target,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let cell = cell.clone();
        let this = cx.weak_entity();
        let dragging = self.dragging == Some(target);
        canvas(
            move |bounds, _, _| cell.set(bounds),
            move |_, _, window, _| {
                if !dragging {
                    return;
                }
                let moving = this.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, _, _, cx| {
                    let _ = moving.update(cx, |this, cx| {
                        if this.dragging == Some(target) {
                            this.pick(target, event.position, cx);
                        }
                    });
                });
                let releasing = this.clone();
                window.on_mouse_event(move |_: &MouseUpEvent, _, _, cx| {
                    let _ = releasing.update(cx, |this, cx| {
                        this.dragging = None;
                        cx.notify();
                    });
                });
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }
}

impl Render for ColorPopover {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let inner = WIDTH - f32::from(t.space_medium) * 2.;
        let pure: Hsla = from_hsv(self.hue, 1., 1., 1.).into();
        let swatch: Hsla = parse_color(&self.value)
            .map(Hsla::from)
            .unwrap_or_else(gpui::transparent_black);
        let radius = t.radius_control;

        let square = div()
            .id("square")
            .relative()
            .w_full()
            .h(px(SQUARE))
            .rounded(radius)
            .bg(pure)
            .cursor_crosshair()
            .child(self.tracker(&self.square.clone(), Target::Square, cx))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .child(rounded_gradient(
                        Direction::Horizontal,
                        &[
                            stop(0., gpui::white()), // design: the saturation ramp starts at white
                            stop(1., gpui::transparent_black()),
                        ],
                        radius,
                    )),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .child(rounded_gradient(
                        Direction::Vertical,
                        &[
                            stop(0., gpui::transparent_black()),
                            stop(1., gpui::black()), // design: the brightness ramp ends at black
                        ],
                        radius,
                    )),
            )
            .child(
                mark(SQUARE_MARK)
                    .left(px(self.saturation * inner - SQUARE_MARK / 2.))
                    .top(px((1. - self.brightness) * SQUARE - SQUARE_MARK / 2.)),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.pick(Target::Square, event.position, cx);
                }),
            );

        let hues: Vec<_> = (0..=6)
            .map(|step| {
                let at = step as f32 / 6.;
                stop(at, from_hsv(at, 1., 1., 1.))
            })
            .collect();
        let fade = [
            stop(0., from_hsv(self.hue, self.saturation, self.brightness, 0.)),
            stop(1., from_hsv(self.hue, self.saturation, self.brightness, 1.)),
        ];
        let bar = |id: &'static str,
                   stops: &[mochi_ui_kit::gradient::Stop],
                   at: f32,
                   cell: Rc<Cell<Bounds<Pixels>>>,
                   target: Target,
                   cx: &mut Context<Self>| {
            div()
                .id(id)
                .relative()
                .w_full()
                .h(px(BAR))
                .rounded(px(BAR / 2.))
                .bg(t.raised)
                .cursor_pointer()
                .child(rounded_gradient(Direction::Horizontal, stops, px(BAR / 2.)))
                .child(
                    mark(BAR_MARK)
                        .left(px(at * (inner - BAR_MARK)))
                        .top(px((BAR - BAR_MARK) / 2.)),
                )
                .child(self.tracker(&cell, target, cx))
                // The bar takes the pointer a little around it.
                .child(
                    div()
                        .absolute()
                        .top(px(-BAR_MARGIN))
                        .left(px(-BAR_MARGIN))
                        .right(px(-BAR_MARGIN))
                        .bottom(px(-BAR_MARGIN))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                let mut at = event.position;
                                at.x -= px(BAR_MARGIN);
                                this.pick(target, at, cx);
                            }),
                        ),
                )
        };
        let hue_bar = bar(
            "hue",
            &hues,
            self.hue,
            self.hue_bar.clone(),
            Target::Hue,
            cx,
        );
        let alpha_bar = bar(
            "alpha",
            &fade,
            self.alpha,
            self.alpha_bar.clone(),
            Target::Alpha,
            cx,
        );

        div()
            .id("color-popover")
            .flex()
            .flex_col()
            .w(px(WIDTH))
            .p(t.space_medium)
            .gap(t.space_medium)
            .rounded(t.radius_surface)
            .bg(t.surface)
            .border_1()
            .border_color(t.raised)
            .font_family(t.font_family.clone())
            // Clicks inside don't reach the panel, which closes it.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(square)
            .child(hue_bar)
            .child(alpha_bar)
            .child(
                div()
                    .flex()
                    .items_center()
                    .w_full()
                    .gap(t.space_small)
                    .child(
                        div()
                            .flex_none()
                            .size(t.control_height)
                            .rounded(t.radius_control)
                            .bg(swatch)
                            .border_1()
                            .border_color(t.highlight),
                    )
                    .child(div().flex_1().min_w_0().child(self.entry.clone())),
            )
    }
}

pub(crate) fn register(_reg: &mut Registry) {}

#[cfg(test)]
mod tests {
    use super::*;

    fn rgba(text: &str) -> Rgba {
        parse_color(text).unwrap_or_default()
    }

    #[test]
    fn colors_read_as_hsv() {
        // Qt.color("#ff9f0a"): hsvHue 0.1014 (36.5 degrees), hsvSaturation 0.961, hsvValue 1.
        let (hue, saturation, value, alpha) = to_hsv(rgba("#ff9f0a"));
        assert!((hue.unwrap_or(0.) - 0.1014).abs() < 0.001);
        assert!((saturation - 0.961).abs() < 0.001);
        assert_eq!(value, 1.);
        assert_eq!(alpha, 1.);
        // A gray has no hue.
        assert!(to_hsv(rgba("#1c1c1e")).0.is_some());
        assert_eq!(to_hsv(rgba("#2c2c2c")).0, None);
        let (_, _, _, alpha) = to_hsv(rgba("#f5000000"));
        assert!((alpha - 245. / 255.).abs() < 1e-6);
    }

    #[test]
    fn hex_round_trips() {
        for color in [
            "#ff9f0a", "#1c1c1e", "#30d158", "#000000", "#ffffff", "#ff453a",
        ] {
            let (hue, saturation, value, alpha) = to_hsv(rgba(color));
            assert_eq!(hex(hue.unwrap_or(0.), saturation, value, alpha), color);
        }
        let (hue, saturation, value, alpha) = to_hsv(rgba("#f5000000"));
        assert_eq!(
            hex(hue.unwrap_or(0.), saturation, value, alpha),
            "#f5000000"
        );
        // Qt.hsva(0.5, 1, 1, 0.5) as hex.
        assert_eq!(hex(0.5, 1., 1., 0.5), "#8000ffff");
    }

    #[test]
    fn only_hex_colors_are_taken() {
        assert!(valid_hex("#AABBCC"));
        assert!(valid_hex("#80aabbcc"));
        assert!(!valid_hex("aabbcc"));
        assert!(!valid_hex("#abc"));
        assert!(!valid_hex("#gggggg"));
    }
}
