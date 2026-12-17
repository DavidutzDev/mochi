//! `Transition`, the replacement for QML's `Behavior on x`, and the easing
//! curves QML views use.
//!
//! ```ignore
//! let t = cx.theme();
//! div()
//!     .transition("bg", color, t.fast, ease::out_cubic, |el, color| el.bg(color))
//! ```
//!
//! When `value` changes between renders, the element animates from what it
//! shows now to the new value over `duration`, and asks for frames only
//! while it runs. The first render shows `value` at once, as `Behavior` does.

use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, Hsla, InspectorElementId,
    IntoElement, LayoutId, ParentElement, Pixels, Point, Rgba, Size, Window,
};

/// Easing curves, by their Qt names.
pub mod ease {
    use std::f32::consts::PI;

    /// `Easing.Linear`.
    pub fn linear(t: f32) -> f32 {
        t
    }

    /// `Easing.OutCubic`.
    pub fn out_cubic(t: f32) -> f32 {
        1. - (1. - t).powi(3)
    }

    /// `Easing.InOutSine`.
    pub fn in_out_sine(t: f32) -> f32 {
        -((PI * t).cos() - 1.) / 2.
    }

    /// `Easing.OutQuint`.
    pub fn out_quint(t: f32) -> f32 {
        1. - (1. - t).powi(5)
    }

    /// Qt's default `easing.overshoot` for the back curves.
    const BACK: f32 = 1.70158;

    /// `Easing.OutBack` with Qt's default overshoot.
    pub fn out_back(t: f32) -> f32 {
        let t = t - 1.;
        t * t * ((BACK + 1.) * t + BACK) + 1.
    }

    /// `Easing.InBack` with Qt's default overshoot.
    pub fn in_back(t: f32) -> f32 {
        t * t * ((BACK + 1.) * t - BACK)
    }

    /// `Easing.BezierSpline` with one segment: a CSS-style cubic Bézier
    /// from (0, 0) to (1, 1) with control points (x1, y1) and (x2, y2).
    pub fn cubic_bezier(
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
    ) -> impl Fn(f32) -> f32 + Clone + 'static {
        move |t| {
            if t <= 0. {
                return 0.;
            }
            if t >= 1. {
                return 1.;
            }
            let s = solve_x(t, x1, x2);
            bezier(s, y1, y2)
        }
    }

    /// One coordinate of the curve at parameter `s`.
    fn bezier(s: f32, p1: f32, p2: f32) -> f32 {
        let r = 1. - s;
        3. * r * r * s * p1 + 3. * r * s * s * p2 + s * s * s
    }

    fn bezier_slope(s: f32, p1: f32, p2: f32) -> f32 {
        let r = 1. - s;
        3. * r * r * p1 + 6. * r * s * (p2 - p1) + 3. * s * s * (1. - p2)
    }

    /// The parameter where the curve's x is `x`: Newton's method, then
    /// bisection when the slope is too flat for it.
    fn solve_x(x: f32, x1: f32, x2: f32) -> f32 {
        let mut s = x;
        for _ in 0..8 {
            let error = bezier(s, x1, x2) - x;
            if error.abs() < 1e-6 {
                return s;
            }
            let slope = bezier_slope(s, x1, x2);
            if slope.abs() < 1e-6 {
                break;
            }
            s -= error / slope;
        }
        let (mut low, mut high) = (0f32, 1f32);
        s = x;
        for _ in 0..32 {
            let value = bezier(s, x1, x2);
            if (value - x).abs() < 1e-6 {
                break;
            }
            if value < x {
                low = s;
            } else {
                high = s;
            }
            s = (low + high) / 2.;
        }
        s
    }
}

/// A value a [`Transition`] can animate: a straight line between two values.
/// Colors go through RGBA, as Qt's `ColorAnimation` does.
pub trait Lerp: Clone + PartialEq + 'static {
    fn lerp(&self, to: &Self, t: f32) -> Self;
}

impl Lerp for f32 {
    fn lerp(&self, to: &Self, t: f32) -> Self {
        self + (to - self) * t
    }
}

impl Lerp for f64 {
    fn lerp(&self, to: &Self, t: f32) -> Self {
        self + (to - self) * f64::from(t)
    }
}

impl Lerp for Pixels {
    fn lerp(&self, to: &Self, t: f32) -> Self {
        *self + (*to - *self) * t
    }
}

impl Lerp for Rgba {
    fn lerp(&self, to: &Self, t: f32) -> Self {
        Rgba {
            r: self.r.lerp(&to.r, t),
            g: self.g.lerp(&to.g, t),
            b: self.b.lerp(&to.b, t),
            a: self.a.lerp(&to.a, t),
        }
    }
}

impl Lerp for Hsla {
    fn lerp(&self, to: &Self, t: f32) -> Self {
        Rgba::from(*self).lerp(&Rgba::from(*to), t).into()
    }
}

impl Lerp for Point<Pixels> {
    fn lerp(&self, to: &Self, t: f32) -> Self {
        Point::new(self.x.lerp(&to.x, t), self.y.lerp(&to.y, t))
    }
}

impl Lerp for Size<Pixels> {
    fn lerp(&self, to: &Self, t: f32) -> Self {
        Size::new(
            self.width.lerp(&to.width, t),
            self.height.lerp(&to.height, t),
        )
    }
}

/// Where a transition is: from where to where, since when, and how long.
#[derive(Debug, Clone)]
pub struct TransitionState<T> {
    from: T,
    to: T,
    start: Instant,
    duration: Duration,
}

impl<T: Lerp> TransitionState<T> {
    /// Resting at `value`.
    pub fn new(value: T, now: Instant) -> Self {
        Self {
            from: value.clone(),
            to: value,
            start: now,
            duration: Duration::ZERO,
        }
    }

    /// How far it is, from 0 to 1, before easing.
    fn progress(&self, now: Instant) -> f32 {
        if self.duration.is_zero() {
            return 1.;
        }
        let elapsed = now.saturating_duration_since(self.start);
        (elapsed.as_secs_f32() / self.duration.as_secs_f32()).min(1.)
    }

    /// The value shown at `now`.
    pub fn value(&self, now: Instant, easing: &dyn Fn(f32) -> f32) -> T {
        let progress = self.progress(now);
        if progress >= 1. {
            return self.to.clone();
        }
        self.from.lerp(&self.to, easing(progress))
    }

    /// Head for `target`, from what it shows at `now`. Returns whether it
    /// still moves.
    pub fn retarget(
        &mut self,
        target: T,
        duration: Duration,
        now: Instant,
        easing: &dyn Fn(f32) -> f32,
    ) -> bool {
        if target != self.to {
            self.from = self.value(now, easing);
            self.to = target;
            self.start = now;
            self.duration = duration;
        }
        self.progress(now) < 1.
    }

    /// Stop where it is going.
    pub fn finish(&mut self) {
        self.from = self.to.clone();
        self.duration = Duration::ZERO;
    }
}

type Animator<E, T> = Box<dyn FnOnce(E, T) -> E + 'static>;

/// An element that eases `value` to each new one it gets. See the module docs.
pub struct Transition<E, T> {
    id: ElementId,
    element: Option<E>,
    value: T,
    duration: Duration,
    easing: Box<dyn Fn(f32) -> f32 + 'static>,
    animator: Option<Animator<E, T>>,
}

impl<E, T> std::fmt::Debug for Transition<E, T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Transition")
            .field("id", &self.id)
            .field("duration", &self.duration)
            .finish_non_exhaustive()
    }
}

/// Adds [`TransitionExt::transition`] to every element.
pub trait TransitionExt: Sized {
    /// Ease to `value` over `duration` whenever it changes, and draw the
    /// element at the value it has reached with `animator`. `id` keeps the
    /// state across renders: it must be unique among its siblings.
    fn transition<T: Lerp>(
        self,
        id: impl Into<ElementId>,
        value: T,
        duration: Duration,
        easing: impl Fn(f32) -> f32 + 'static,
        animator: impl FnOnce(Self, T) -> Self + 'static,
    ) -> Transition<Self, T> {
        Transition {
            id: id.into(),
            element: Some(self),
            value,
            duration,
            easing: Box::new(easing),
            animator: Some(Box::new(animator)),
        }
    }
}

impl<E: IntoElement + 'static> TransitionExt for E {}

impl<E: ParentElement, T> ParentElement for Transition<E, T> {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        if let Some(element) = &mut self.element {
            element.extend(elements);
        }
    }
}

impl<E: IntoElement + 'static, T: Lerp> Element for Transition<E, T> {
    type RequestLayoutState = AnyElement;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let Some(global_id) = global_id else {
            // Elements with an id always get a global id; draw it still.
            let mut element = self.take(self.value.clone());
            return (element.request_layout(window, cx), element);
        };
        let now = Instant::now();
        let (value, running) =
            window.with_element_state(global_id, |state: Option<TransitionState<T>>, _| {
                let mut state =
                    state.unwrap_or_else(|| TransitionState::new(self.value.clone(), now));
                let mut running =
                    state.retarget(self.value.clone(), self.duration, now, &self.easing);
                if cx.reduce_motion() {
                    state.finish();
                    running = false;
                }
                ((state.value(now, &self.easing), running), state)
            });
        if running {
            window.request_animation_frame();
        }
        let mut element = self.take(value);
        (element.request_layout(window, cx), element)
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        element: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) {
        element.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        element: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        element.paint(window, cx);
    }
}

impl<E: IntoElement + 'static, T: Lerp> Transition<E, T> {
    fn take(&mut self, value: T) -> AnyElement {
        match (self.element.take(), self.animator.take()) {
            (Some(element), Some(animator)) => animator(element, value).into_any_element(),
            (Some(element), None) => element.into_any_element(),
            _ => gpui::Empty.into_any_element(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn curves_start_at_zero_and_end_at_one() {
        let overshoot = ease::cubic_bezier(0.38, 1.21, 0.22, 1.);
        let curves: [&dyn Fn(f32) -> f32; 7] = [
            &ease::linear,
            &ease::out_cubic,
            &ease::in_out_sine,
            &ease::out_quint,
            &ease::out_back,
            &ease::in_back,
            &overshoot,
        ];
        for curve in curves {
            assert!(close(curve(0.), 0.) && close(curve(1.), 1.));
        }
    }

    #[test]
    fn curves_match_qt_s_values() {
        assert!(close(ease::out_cubic(0.5), 0.875));
        assert!(close(ease::in_out_sine(0.25), 0.146_447));
        assert!(close(ease::out_back(0.5), 1.087_698));
        assert!(close(ease::in_back(0.5), -0.087_698));
        // Material's expressive curve overshoots past 1 on the way.
        let overshoot = ease::cubic_bezier(0.38, 1.21, 0.22, 1.);
        let peak = (1..100)
            .map(|i| overshoot(i as f32 / 100.))
            .fold(0., f32::max);
        assert!(peak > 1.0 && peak < 1.2, "peak {peak}");
        // The standard curve: x and y match at the symmetric point.
        let standard = ease::cubic_bezier(0.25, 0.25, 0.75, 0.75);
        assert!(close(standard(0.3), 0.3));
    }

    #[test]
    fn a_transition_rests_then_eases_from_where_it_is() {
        let start = Instant::now();
        let ms = |n| start + Duration::from_millis(n);
        let linear: &dyn Fn(f32) -> f32 = &ease::linear;
        let mut state = TransitionState::new(0f32, start);
        assert_eq!(state.value(start, linear), 0.);
        assert!(!state.retarget(0., Duration::from_millis(100), start, linear));

        assert!(state.retarget(10., Duration::from_millis(100), start, linear));
        assert!(close(state.value(ms(50), linear), 5.));
        // Halfway, it turns back from where it is, not from where it began.
        assert!(state.retarget(0., Duration::from_millis(100), ms(50), linear));
        assert!(close(state.value(ms(50), linear), 5.));
        assert!(close(state.value(ms(100), linear), 2.5));
        assert!(!state.retarget(0., Duration::from_millis(100), ms(150), linear));
        assert_eq!(state.value(ms(150), linear), 0.);
    }

    #[test]
    fn a_zero_duration_jumps() {
        let now = Instant::now();
        let linear: &dyn Fn(f32) -> f32 = &ease::linear;
        let mut state = TransitionState::new(px_value(1.), now);
        assert!(!state.retarget(px_value(9.), Duration::ZERO, now, linear));
        assert_eq!(state.value(now, linear), px_value(9.));
    }

    fn px_value(value: f32) -> Pixels {
        gpui::px(value)
    }

    #[test]
    fn colors_ease_through_rgba() {
        let black: Hsla = Rgba {
            r: 0.,
            g: 0.,
            b: 0.,
            a: 1.,
        }
        .into();
        let red: Hsla = Rgba {
            r: 1.,
            g: 0.,
            b: 0.,
            a: 1.,
        }
        .into();
        let mid = Rgba::from(black.lerp(&red, 0.5));
        assert!(close(mid.r, 0.5) && close(mid.g, 0.) && close(mid.a, 1.));
    }
}
