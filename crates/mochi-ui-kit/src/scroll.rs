//! Scrolling, as `WheelScroll.qml` and `ScrollFade.qml` do it, in one
//! element: [`scroll_area`].
//!
//! - A mouse wheel's step glides to where it leads instead of jumping, and
//!   steps that come quickly add up. A touchpad follows the fingers, and
//!   the list coasts on and slows down once they lift. The theme's
//!   `smooth_scroll` turns this off (GPUI's own scrolling then), and
//!   `scroll_step` sets how far a wheel's step goes.
//! - An edge with more content past it fades into `fade_color`, and stays
//!   sharp at the start or the end.
//!
//! GPUI on Wayland sends no phase for a touchpad (no `axis_stop`), so the
//! lift is a pause of [`LIFT_MS`] in its events.

use std::time::Instant;

use gpui::{
    AnyElement, App, DispatchPhase, ElementId, HitboxBehavior, Hsla, InteractiveElement,
    IntoElement, ParentElement, Pixels, RenderOnce, ScrollDelta, ScrollEvent, ScrollHandle,
    StatefulInteractiveElement, StyleRefinement, Styled, TouchPhase, Window, canvas, div,
    linear_color_stop, linear_gradient, point, px,
};

use crate::gradient::{Direction, alpha, gradient, stop};
use crate::theme::ActiveTheme as _;
use crate::wavy::{Glide, ease, keep_going};

/// How long a touchpad goes quiet before its fingers count as lifted.
pub const LIFT_MS: f32 = 60.;
/// How fast a coast slows down, in pixels a second per second. Qt's
/// Flickable default.
pub const DECELERATION: f32 = 1500.;
/// Below this speed, in pixels a second, lifting the fingers just stops.
const COAST_FROM: f32 = 60.;

/// A gpui scroll as Qt's `angleDelta`: 120 a wheel notch, positive away
/// from the user (up or left). gpui gives 3 lines a notch, and touchpad
/// pixels three times the compositor's units, which Qt reports as 12
/// eighths of a degree each.
pub fn wheel_angle(delta: &ScrollDelta) -> gpui::Point<f32> {
    match delta {
        ScrollDelta::Lines(lines) => point(lines.x * 40., lines.y * 40.),
        ScrollDelta::Pixels(pixels) => point(f32::from(pixels.x) * 4., f32::from(pixels.y) * 4.),
    }
}

/// Whole wheel notches out of scroll events, as a `WheelHandler` that
/// keeps what a touchpad's small steps add up to:
///
/// ```ignore
/// let notches = self.wheel.take(wheel_angle(&event.delta).y);
/// if notches != 0 { /* one step per notch */ }
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Notches {
    pending: f32,
}

impl Notches {
    /// Adds `angle` (Qt's units, 120 a notch) and returns the whole notches
    /// it completes, positive away from the user; keeps the rest.
    pub fn take(&mut self, angle: f32) -> i32 {
        self.pending += angle / 120.;
        let whole = self.pending.trunc();
        self.pending -= whole;
        whole as i32
    }
}

/// Styles the scrolling content.
type StyleContent = Box<dyn FnOnce(gpui::Stateful<gpui::Div>) -> gpui::Stateful<gpui::Div>>;

#[derive(Debug)]
struct ScrollState {
    handle: ScrollHandle,
    /// A wheel's glide: from, to, when it started.
    glide: Option<(f32, f32, Instant)>,
    /// A coast: from, speed (pixels a second, down the content), when.
    coast: Option<(f32, f32, Instant)>,
    /// The touchpad's speed and its last event.
    speed: f32,
    touched: Option<Instant>,
    start_fade: Glide,
    end_fade: Glide,
}

/// Where a glide or a coast puts the content at `now`, and whether it
/// still moves.
fn advance(state: &mut ScrollState, now: Instant, glide_ms: f32, max: f32) -> Option<(f32, bool)> {
    if let Some((from, to, start)) = state.glide {
        let t = if glide_ms <= 0. {
            1.
        } else {
            (now.duration_since(start).as_secs_f32() * 1000. / glide_ms).clamp(0., 1.)
        };
        let at = from + (to - from) * ease::out_cubic(t);
        if t >= 1. {
            state.glide = None;
        }
        return Some((at, t < 1.));
    }
    if let Some((from, speed, start)) = state.coast {
        let (at, moving) = coast_at(from, speed, now.duration_since(start).as_secs_f32());
        let clamped = at.clamp(0., max);
        let moving = moving && (clamped - at).abs() < 0.01;
        if !moving {
            state.coast = None;
        }
        return Some((clamped, moving));
    }
    None
}

/// Where a coast from `from` at `speed` is after `seconds`, slowing down at
/// [`DECELERATION`], and whether it still moves.
pub fn coast_at(from: f32, speed: f32, seconds: f32) -> (f32, bool) {
    let stop_after = speed.abs() / DECELERATION;
    let t = seconds.min(stop_after);
    let travelled = speed * t - speed.signum() * DECELERATION * t * t / 2.;
    (from + travelled, seconds < stop_after)
}

/// A scrolling box: its children in a column (or a row), with smooth wheel
/// scrolling and soft edges. Style it like a div; it scrolls what doesn't
/// fit.
#[derive(IntoElement)]
pub struct ScrollArea {
    id: ElementId,
    handle: Option<ScrollHandle>,
    horizontal: bool,
    /// `(smooth, step)`; the theme's when not set.
    smooth: Option<(bool, f32)>,
    /// `(glide, fast)` in milliseconds; the theme's when not set.
    durations: Option<(f32, f32)>,
    fade_color: Option<Hsla>,
    fade_size: f32,
    fade_corner: Pixels,
    fades: bool,
    style: StyleRefinement,
    content: Option<StyleContent>,
    children: Vec<AnyElement>,
}

impl std::fmt::Debug for ScrollArea {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScrollArea")
            .field("id", &self.id)
            .field("horizontal", &self.horizontal)
            .finish_non_exhaustive()
    }
}

/// A vertical scroll area.
pub fn scroll_area(id: impl Into<ElementId>) -> ScrollArea {
    ScrollArea {
        id: id.into(),
        handle: None,
        horizontal: false,
        smooth: None,
        durations: None,
        fade_color: None,
        fade_size: 16.,
        fade_corner: Pixels::ZERO,
        fades: true,
        style: StyleRefinement::default(),
        content: None,
        children: Vec::new(),
    }
}

impl ScrollArea {
    /// Scrolls sideways, with fades on the left and right. The wheel is
    /// GPUI's own then.
    pub fn horizontal(mut self) -> Self {
        self.horizontal = true;
        self
    }
    /// Uses the owner's handle, to scroll to an item or read the offset.
    pub fn track(mut self, handle: &ScrollHandle) -> Self {
        self.handle = Some(handle.clone());
        self
    }
    /// The theme's `smooth_scroll` and `scroll_step`.
    pub fn smooth(mut self, smooth: bool, step: f32) -> Self {
        self.smooth = Some((smooth, step));
        self
    }
    /// `t.duration(280)` for a wheel's glide, and `t.fast` for the fades.
    pub fn durations(mut self, glide_ms: f32, fast_ms: f32) -> Self {
        self.durations = Some((glide_ms, fast_ms));
        self
    }
    /// What the edges fade into, usually what is behind the list.
    pub fn fade_color(mut self, color: impl Into<Hsla>) -> Self {
        self.fade_color = Some(color.into());
        self
    }
    /// How deep the fades are, `t.space_large` by default (16).
    pub fn fade_size(mut self, size: f32) -> Self {
        self.fade_size = size;
        self
    }
    /// The bottom right corner of what it's in, when the list reaches it
    /// and that corner is round: GPUI clips to rectangles, so the fade
    /// there keeps to the corner by itself.
    pub fn fade_corner(mut self, radius: impl Into<Pixels>) -> Self {
        self.fade_corner = radius.into();
        self
    }
    /// Without fades.
    pub fn no_fades(mut self) -> Self {
        self.fades = false;
        self
    }
    /// Styles the scrolling content (padding, gap) instead of the box.
    pub fn content(
        mut self,
        f: impl FnOnce(gpui::Stateful<gpui::Div>) -> gpui::Stateful<gpui::Div> + 'static,
    ) -> Self {
        self.content = Some(Box::new(f));
        self
    }
}

impl Styled for ScrollArea {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl ParentElement for ScrollArea {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for ScrollArea {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let now = Instant::now();
        let theme = cx.theme();
        let ms = |d: std::time::Duration| d.as_secs_f32() * 1000.;
        let (glide_ms, fast_ms) = self
            .durations
            .unwrap_or_else(|| (ms(theme.duration(280.)), ms(theme.fast)));
        let (smooth_wheel, step) = self
            .smooth
            .unwrap_or((theme.smooth_scroll, f32::from(theme.wheel_step)));
        let fade_color = self.fade_color.unwrap_or(theme.background);
        let given = self.handle.clone();
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| ScrollState {
            handle: given.unwrap_or_default(),
            glide: None,
            coast: None,
            speed: 0.,
            touched: None,
            start_fade: Glide::new(0.),
            end_fade: Glide::new(0.),
        });
        let horizontal = self.horizontal;
        let (handle, start_fade, end_fade, moving) = state.update(cx, |s, _| {
            if let Some(handle) = &self.handle {
                s.handle = handle.clone();
            }
            let max = if horizontal {
                f32::from(s.handle.max_offset().x)
            } else {
                f32::from(s.handle.max_offset().y)
            };
            // A touchpad that went quiet: the fingers lifted.
            let mut touching = false;
            if let Some(touched) = s.touched {
                let quiet = now.duration_since(touched).as_secs_f32() * 1000.;
                if quiet >= LIFT_MS {
                    if s.speed.abs() > COAST_FROM {
                        let at = -f32::from(s.handle.offset().y);
                        s.coast = Some((at, s.speed, now));
                    }
                    s.speed = 0.;
                    s.touched = None;
                } else {
                    touching = true;
                }
            }
            let mut moving = touching;
            if let Some((at, still)) = advance(s, now, glide_ms, max) {
                s.handle.set_offset(point(px(0.), px(-at.clamp(0., max))));
                moving |= still;
            }
            let position = if horizontal {
                -f32::from(s.handle.offset().x)
            } else {
                -f32::from(s.handle.offset().y)
            };
            s.start_fade
                .set(if position > 0.5 { 1. } else { 0. }, fast_ms, now);
            s.end_fade
                .set(if position < max - 0.5 { 1. } else { 0. }, fast_ms, now);
            let fading = s.start_fade.running(now) || s.end_fade.running(now);
            (
                s.handle.clone(),
                s.start_fade.value(now),
                s.end_fade.value(now),
                moving || fading,
            )
        });
        keep_going(window, moving);

        let content = div().id(self.id.clone()).size_full().track_scroll(&handle);
        let content = if horizontal {
            content.flex().flex_row().overflow_x_scroll()
        } else {
            content.flex().flex_col().overflow_y_scroll()
        };
        let content = match self.content {
            Some(f) => f(content),
            None => content,
        };
        let content = content.children(self.children);

        let (color, depth, corner) = (fade_color, self.fade_size, self.fade_corner);
        let fade = |start: bool, shown: f32| {
            if corner > Pixels::ZERO && !horizontal && !start {
                // As tall as the corner needs, and clear above the fade.
                let height = (corner * 2.).max(px(depth));
                let clear = 1. - depth / f32::from(height);
                return div()
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .right_0()
                    .h(height)
                    .rounded_br(corner)
                    .opacity(shown)
                    .bg(linear_gradient(
                        180.,
                        linear_color_stop(alpha(color, 0.), clear),
                        linear_color_stop(color, 1.),
                    ));
            }
            let (from, to) = if start { (1., 0.) } else { (0., 1.) };
            let direction = if horizontal {
                Direction::Horizontal
            } else {
                Direction::Vertical
            };
            let edge = div().absolute().opacity(shown).child(gradient(
                direction,
                &[stop(0., alpha(color, from)), stop(1., alpha(color, to))],
            ));
            match (horizontal, start) {
                (false, true) => edge.top_0().left_0().right_0().h(px(depth)),
                (false, false) => edge.bottom_0().left_0().right_0().h(px(depth)),
                (true, true) => edge.left_0().top_0().bottom_0().w(px(depth)),
                (true, false) => edge.right_0().top_0().bottom_0().w(px(depth)),
            }
        };

        let smooth = smooth_wheel && !horizontal;
        let wheel_state = state.clone();
        let wheel = canvas(
            move |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hitbox, window, _| {
                if !smooth {
                    return;
                }
                window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture || !hitbox.is_hovered(window) {
                        return;
                    }
                    let now = Instant::now();
                    wheel_state.update(cx, |s, cx| {
                        let max = f32::from(s.handle.max_offset().y);
                        let at = -f32::from(s.handle.offset().y);
                        let clamp = |y: f32| y.clamp(0., max.max(0.));
                        match event.delta {
                            ScrollDelta::Lines(lines) => {
                                // GPUI counts three lines a notch, up positive.
                                let steps = lines.y / 3.;
                                let from = match s.glide {
                                    Some((_, to, _)) => to,
                                    None => at,
                                };
                                s.coast = None;
                                let to = clamp(from - steps * step);
                                s.glide = Some((at, to, now));
                                if glide_ms <= 0. {
                                    s.handle.set_offset(point(px(0.), px(-to)));
                                    s.glide = None;
                                }
                            }
                            ScrollDelta::Pixels(pixels) => {
                                s.glide = None;
                                s.coast = None;
                                if event.touch_phase == TouchPhase::Started {
                                    s.speed = 0.;
                                }
                                let elapsed = s.touched.map_or(1000., |t| {
                                    (now.duration_since(t).as_secs_f32() * 1000.).max(1.)
                                });
                                let movement = -f32::from(pixels.y);
                                s.handle
                                    .set_offset(point(px(0.), px(-clamp(at + movement))));
                                let current = movement / elapsed * 1000.;
                                s.speed = if elapsed > 100. {
                                    current
                                } else {
                                    s.speed * 0.6 + current * 0.4
                                };
                                s.touched = Some(now);
                            }
                        }
                        cx.notify();
                    });
                    cx.stop_propagation();
                });
            },
        )
        .absolute()
        .inset_0()
        .size_full();

        let mut outer = div().relative().overflow_hidden();
        outer.style().refine(&self.style);
        outer
            .child(content)
            .when(self.fades && start_fade > 0.001, |el| {
                el.child(fade(true, start_fade))
            })
            .when(self.fades && end_fade > 0.001, |el| {
                el.child(fade(false, end_fade))
            })
            .child(wheel)
    }
}

use gpui::Refineable as _;
use gpui::prelude::FluentBuilder as _;

/// Scroll offsets as `ScrollFade` reads them: whether there is more past
/// the start and past the end.
pub fn edges(offset: Pixels, max: Pixels) -> (bool, bool) {
    let at = -f32::from(offset);
    (at > 0.5, at < f32::from(max) - 0.5)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notches_add_up_touchpad_steps() {
        let mut notches = Notches::default();
        assert_eq!(notches.take(120.), 1);
        assert_eq!(notches.take(-240.), -2);
        assert_eq!(notches.take(50.), 0);
        assert_eq!(notches.take(50.), 0);
        assert_eq!(notches.take(50.), 1);
        let lines = wheel_angle(&ScrollDelta::Lines(point(0., 3.)));
        assert_eq!(lines.y, 120.);
    }

    #[test]
    fn coast_slows_and_stops() {
        let (at, moving) = coast_at(0., 1500., 0.5);
        assert!((at - (750. - 187.5)).abs() < 1e-3);
        assert!(moving);
        let (end, moving) = coast_at(0., 1500., 5.);
        assert!((end - 750.).abs() < 1e-3);
        assert!(!moving);
        let (up, _) = coast_at(100., -300., 1.);
        assert!((up - (100. - 30.)).abs() < 1e-3);
    }

    #[test]
    fn fade_edges() {
        assert_eq!(edges(px(0.), px(100.)), (false, true));
        assert_eq!(edges(px(-50.), px(100.)), (true, true));
        assert_eq!(edges(px(-100.), px(100.)), (true, false));
        assert_eq!(edges(px(0.), px(0.)), (false, false));
    }
}
