//! Slider and SliderRow (`Slider.qml`, `SliderRow.qml`).

use std::rc::Rc;

use gpui::{
    App, Bounds, ElementId, Hsla, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Refineable, RenderOnce, SharedString,
    StatefulInteractiveElement, StyleRefinement, Styled, TextRun, Window, canvas, div,
    prelude::FluentBuilder, px, relative,
};

use crate::button::icon_button;
use crate::small::look::{self, Look, Turn, child_id, hovered, symbol, track_hover};

/// What a slider reports: the value from 0 to 1.
pub type OnValue = Rc<dyn Fn(f32, &mut Window, &mut App)>;

/// Picks a value from 0 to 1 by clicking or dragging. `Slider.qml`.
///
/// Thick, with an icon inside, like a control center's volume; or thin,
/// like a seek bar, with a small `thickness` and no icon. `on_moved`
/// follows the pointer, `on_released` gives the final value; the slider
/// shows the pointer's value until `value` catches up. With `reset` set, a
/// double click goes back to it. With `level` set, a sound's level shows in
/// the fill, like a meter.
#[derive(IntoElement)]
pub struct Slider {
    id: ElementId,
    value: f32,
    icon: Option<SharedString>,
    thickness: f32,
    fill: Option<Hsla>,
    reset: f32,
    level: f32,
    on_moved: Option<OnValue>,
    on_released: Option<OnValue>,
    style: StyleRefinement,
}

pub fn slider(id: impl Into<ElementId>, value: f32) -> Slider {
    Slider {
        id: id.into(),
        value,
        icon: None,
        thickness: 32., // design: Slider.qml's default thickness
        fill: None,
        reset: -1.,
        level: -1.,
        on_moved: None,
        on_released: None,
        style: StyleRefinement::default(),
    }
}

impl Slider {
    pub fn icon(mut self, icon: impl Into<SharedString>) -> Self {
        let icon = icon.into();
        self.icon = (!icon.is_empty()).then_some(icon);
        self
    }

    /// The track's height, 32 by default; under 12 it grows by 2 while
    /// hovered or dragged.
    pub fn thickness(mut self, thickness: f32) -> Self {
        self.thickness = thickness;
        self
    }

    /// The fill's color, `foreground` by default.
    pub fn fill(mut self, color: Hsla) -> Self {
        self.fill = Some(color);
        self
    }

    /// Where a double click puts it, from 0 to 1; below 0, nowhere.
    pub fn reset(mut self, reset: f32) -> Self {
        self.reset = reset;
        self
    }

    /// A sound's level from 0 to 1, on the same scale as the value; below
    /// 0, none. The fill dims, and the part of it the level reaches stays
    /// lit.
    pub fn level(mut self, level: f32) -> Self {
        self.level = level;
        self
    }

    pub fn on_moved(mut self, f: impl Fn(f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_moved = Some(Rc::new(f));
        self
    }

    pub fn on_released(mut self, f: impl Fn(f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_released = Some(Rc::new(f));
        self
    }
}

impl Styled for Slider {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

#[derive(Default)]
struct SliderState {
    /// Where the pointer put it, until the owner reports a new value; below
    /// 0, nowhere.
    held: f32,
    dragging: bool,
    /// Set by a double click, so the release after it leaves the reset.
    resetting: bool,
    /// The value last drawn, to see the owner report a new one.
    value: f32,
    bounds: Option<Bounds<Pixels>>,
}

impl SliderState {
    fn at(&self, x: Pixels) -> f32 {
        let Some(bounds) = self.bounds else {
            return 0.;
        };
        let width = f32::from(bounds.size.width);
        if width <= 0. {
            return 0.;
        }
        (f32::from(x - bounds.left()) / width).clamp(0., 1.)
    }
}

fn clamp01(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0., 1.)
    } else {
        0.
    }
}

impl RenderOnce for Slider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = Look::get(cx);
        let state = window.use_keyed_state(child_id(&self.id, "state"), cx, |_, _| SliderState {
            held: -1.,
            value: self.value,
            ..SliderState::default()
        });
        let hover = hovered(&self.id, window, cx);
        let value = self.value;
        let (shown, dragging, width) = state.update(cx, |s, _| {
            if s.value != value {
                s.value = value;
                if !s.dragging {
                    s.held = -1.;
                }
            }
            let shown = clamp01(if s.held >= 0. { s.held } else { value });
            let width = s.bounds.map_or(0., |b| f32::from(b.size.width));
            (shown, s.dragging, width)
        });
        let thin = self.thickness < 12.;
        let track = self.thickness
            + if thin && (*hover.read(cx) || dragging) {
                2.
            } else {
                0.
            };
        let fill = self.fill.unwrap_or(t.foreground);
        let reach = width * self.level.min(shown);

        let icon = self.icon.map(|icon| {
            let size = 18f32.min(track - 12.).max(0.);
            let ink = if width * shown > track {
                t.background
            } else {
                t.muted
            };
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(px((track - size) / 2.))
                .flex()
                .items_center()
                .child(symbol(&icon, size, ink, Turn::None, &t))
        });

        let bar = div()
            .relative()
            .w_full()
            .h(px(track))
            .rounded(px(track / 2.))
            .bg(t.raised)
            .when(shown > 0., |d| {
                d.child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .h_full()
                        .w(relative(shown))
                        .min_w(px(track))
                        .rounded(px(track / 2.))
                        .bg(fill)
                        .when(self.level >= 0., |d| d.opacity(0.6)),
                )
            })
            .when(reach >= 1., |d| {
                d.child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .h_full()
                        .w(relative(self.level.min(shown)))
                        .min_w(px(track))
                        .rounded(px(track / 2.))
                        .bg(fill),
                )
            })
            .when_some(icon, |d, icon| d.child(icon));

        // Records the bounds for the pointer's value, and follows the
        // pointer anywhere in the window while dragging, like a MouseArea
        // that holds the grab.
        let tracker = {
            let state = state.clone();
            let on_moved = self.on_moved.clone();
            let on_released = self.on_released.clone();
            canvas(
                {
                    let state = state.clone();
                    move |bounds, _, cx| state.update(cx, |s, _| s.bounds = Some(bounds))
                },
                move |_, _, window, _| {
                    let moved_state = state.clone();
                    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                        if !phase.bubble() {
                            return;
                        }
                        let held = moved_state.update(cx, |s, cx| {
                            if !s.dragging || s.resetting {
                                return None;
                            }
                            s.held = s.at(event.position.x);
                            cx.notify();
                            Some(s.held)
                        });
                        if let (Some(held), Some(f)) = (held, &on_moved) {
                            f(held, window, cx);
                        }
                    });
                    let up_state = state.clone();
                    let on_released = on_released.clone();
                    window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                        if !phase.bubble() || event.button != MouseButton::Left {
                            return;
                        }
                        let released = up_state.update(cx, |s, cx| {
                            if !s.dragging {
                                return None;
                            }
                            s.dragging = false;
                            cx.notify();
                            if s.resetting {
                                s.resetting = false;
                                return None;
                            }
                            s.held = s.at(event.position.x);
                            Some(s.held)
                        });
                        if let (Some(held), Some(f)) = (released, &on_released) {
                            f(held, window, cx);
                        }
                    });
                },
            )
            .absolute()
            .size_full()
        };

        let reset = self.reset;
        let on_moved = self.on_moved;
        let on_released = self.on_released;
        let mut root = div()
            .id(self.id.clone())
            .relative()
            .flex()
            .items_center()
            .w(px(200.)) // design: Slider.qml's implicitWidth
            .h(px(self.thickness.max(16.)))
            .cursor_pointer()
            .on_hover(track_hover(&hover))
            .on_mouse_down(MouseButton::Left, {
                let state = state.clone();
                move |event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    let (held, reset_to) = state.update(cx, |s, cx| {
                        s.dragging = true;
                        s.held = s.at(event.position.x);
                        cx.notify();
                        let reset_to = (event.click_count >= 2 && reset >= 0.).then(|| {
                            s.resetting = true;
                            s.held = reset;
                            reset
                        });
                        (s.at(event.position.x), reset_to)
                    });
                    if let Some(f) = &on_moved {
                        f(held, window, cx);
                    }
                    if let (Some(reset), Some(f)) = (reset_to, &on_released) {
                        f(reset, window, cx);
                    }
                }
            })
            .child(bar)
            .child(tracker);
        root.style().refine(&self.style);
        root
    }
}

/// A level on a tile, like the volume in a control center: an icon that
/// can be clicked (to mute, say), a thin slider, the value as a
/// percentage, and a chevron that opens more when `on_open` is set.
/// `SliderRow.qml`.
#[derive(IntoElement)]
pub struct SliderRow {
    id: ElementId,
    icon: SharedString,
    value: f32,
    maximum: f32,
    reset: f32,
    level: f32,
    on_moved: Option<OnValue>,
    on_released: Option<OnValue>,
    on_icon: Option<crate::button::OnClick>,
    on_open: Option<crate::button::OnClick>,
    style: StyleRefinement,
}

pub fn slider_row(
    id: impl Into<ElementId>,
    icon: impl Into<SharedString>,
    value: f32,
) -> SliderRow {
    SliderRow {
        id: id.into(),
        icon: icon.into(),
        value,
        maximum: 100.,
        reset: -1.,
        level: -1.,
        on_moved: None,
        on_released: None,
        on_icon: None,
        on_open: None,
        style: StyleRefinement::default(),
    }
}

impl SliderRow {
    /// What a full slider reads as, 100 by default: the percentage is
    /// `value * maximum`.
    pub fn maximum(mut self, maximum: f32) -> Self {
        self.maximum = maximum;
        self
    }

    pub fn reset(mut self, reset: f32) -> Self {
        self.reset = reset;
        self
    }

    pub fn level(mut self, level: f32) -> Self {
        self.level = level;
        self
    }

    pub fn on_moved(mut self, f: impl Fn(f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_moved = Some(Rc::new(f));
        self
    }

    pub fn on_released(mut self, f: impl Fn(f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_released = Some(Rc::new(f));
        self
    }

    pub fn on_icon(
        mut self,
        f: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_icon = Some(Rc::new(f));
        self
    }

    /// Shows the chevron, which calls `f`.
    pub fn on_open(
        mut self,
        f: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_open = Some(Rc::new(f));
        self
    }
}

impl Styled for SliderRow {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// How wide `text` is in the caption size and label weight, so the
/// percentage keeps the width of "100%" and the slider never jumps.
fn caption_width(text: &str, t: &Look, window: &Window) -> f32 {
    let font = gpui::Font {
        family: t.font_family.clone(),
        weight: t.weight_label,
        ..gpui::font(t.font_family.clone())
    };
    let run = TextRun {
        len: text.len(),
        font,
        color: t.muted,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window.text_system().shape_line(
        SharedString::from(text.to_owned()),
        px(t.text_caption),
        &[run],
        None,
    );
    f32::from(line.width)
}

impl RenderOnce for SliderRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = Look::get(cx);
        let percent = format!("{}%", (self.value * self.maximum).round() as i64);
        let room = caption_width("100%", &t, window).ceil();
        let mut slider = slider(child_id(&self.id, "slider"), self.value)
            .thickness(6.) // design: SliderRow.qml's thin slider
            .reset(self.reset)
            .level(self.level)
            .flex_1()
            .w_auto()
            .min_w_0();
        if let Some(f) = self.on_moved {
            slider = slider.on_moved(move |v, window, cx| f(v, window, cx));
        }
        if let Some(f) = self.on_released {
            slider = slider.on_released(move |v, window, cx| f(v, window, cx));
        }
        let mut icon = icon_button(child_id(&self.id, "icon"), self.icon);
        if let Some(f) = self.on_icon {
            icon = icon.on_click(move |e, window, cx| f(e, window, cx));
        }
        let mut root = div()
            .flex()
            .items_center()
            .gap(px(t.space_small))
            .w(px(280.)) // design: SliderRow.qml's implicitWidth
            .h(px(t.row_height))
            .px(px(t.space_small))
            .rounded(px(t.radius_field))
            .bg(t.surface)
            .child(icon)
            .child(slider)
            .child(
                div()
                    .flex_none()
                    .min_w(px(room))
                    .font_family(t.font_family.clone())
                    .line_height(relative(look::LINE_HEIGHT))
                    .text_size(px(t.text_caption))
                    .font_weight(t.weight_label)
                    .text_color(t.muted)
                    .child(percent),
            )
            .when_some(self.on_open, |d, f| {
                d.child(
                    icon_button(child_id(&self.id, "open"), "chevron")
                        .size(14.)
                        .on_click(move |e, window, cx| f(e, window, cx)),
                )
            });
        root.style().refine(&self.style);
        root
    }
}

look::debug_by_id!(Slider, SliderRow);

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, size};

    #[test]
    fn the_pointer_value_is_clamped_to_the_track() {
        let s = SliderState {
            bounds: Some(Bounds::new(point(px(10.), px(0.)), size(px(200.), px(32.)))),
            ..SliderState::default()
        };
        assert_eq!(s.at(px(110.)), 0.5);
        assert_eq!(s.at(px(0.)), 0.);
        assert_eq!(s.at(px(400.)), 1.);
        assert_eq!(SliderState::default().at(px(50.)), 0.);
    }

    #[test]
    fn values_outside_zero_to_one_are_clamped() {
        assert_eq!(clamp01(1.5), 1.);
        assert_eq!(clamp01(-0.2), 0.);
        assert_eq!(clamp01(f32::NAN), 0.);
    }
}
