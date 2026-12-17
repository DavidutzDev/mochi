//! The shell windows' own animated values. The windows lay out the island,
//! the pills and the shapes around them in Rust, so the input and blur
//! regions come from the same numbers the drawing uses: their animations
//! live in the model, not in elements.
//!
//! [`Tween`] is QML's `Behavior` with a `NumberAnimation` (optionally after a
//! `PauseAnimation`), and [`QtSpring`] is `SpringAnimation`, stepped the way
//! Qt steps it.

use std::time::{Duration, Instant};

use mochi_ui_kit::ease;

/// The easing curves the shell uses, by their Qt names.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Easing {
    Linear,
    OutCubic,
    OutBack,
    InBack,
    /// `Easing.BezierSpline` with these control points (`Theme.overshoot`).
    Bezier([f32; 4]),
}

impl Easing {
    pub(crate) fn apply(self, t: f32) -> f32 {
        match self {
            Easing::Linear => ease::linear(t),
            Easing::OutCubic => ease::out_cubic(t),
            Easing::OutBack => ease::out_back(t),
            Easing::InBack => ease::in_back(t),
            Easing::Bezier([x1, y1, x2, y2]) => ease::cubic_bezier(x1, y1, x2, y2)(t),
        }
    }
}

/// A number that eases to each new target from where it is, like a QML
/// property with a `Behavior`: a new target restarts the animation from the
/// value shown, and the same target changes nothing.
#[derive(Clone, Debug)]
pub(crate) struct Tween {
    from: f32,
    to: f32,
    start: Instant,
    delay: Duration,
    duration: Duration,
    easing: Easing,
}

impl Tween {
    /// Resting at `value`.
    pub(crate) fn new(value: f32) -> Self {
        Self {
            from: value,
            to: value,
            start: Instant::now(),
            delay: Duration::ZERO,
            duration: Duration::ZERO,
            easing: Easing::Linear,
        }
    }

    fn progress(&self, now: Instant) -> f32 {
        let elapsed = now.saturating_duration_since(self.start);
        if elapsed < self.delay {
            return 0.;
        }
        if self.duration.is_zero() {
            return 1.;
        }
        ((elapsed - self.delay).as_secs_f32() / self.duration.as_secs_f32()).min(1.)
    }

    /// The value shown at `now`.
    pub(crate) fn value(&self, now: Instant) -> f32 {
        let progress = self.progress(now);
        if progress >= 1. {
            return self.to;
        }
        self.from + (self.to - self.from) * self.easing.apply(progress)
    }

    /// Head for `target` over `duration`.
    pub(crate) fn set(&mut self, target: f32, duration: Duration, easing: Easing, now: Instant) {
        self.set_after(target, Duration::ZERO, duration, easing, now);
    }

    /// Head for `target` over `duration`, after staying put for `delay`.
    pub(crate) fn set_after(
        &mut self,
        target: f32,
        delay: Duration,
        duration: Duration,
        easing: Easing,
        now: Instant,
    ) {
        if target == self.to {
            return;
        }
        self.from = self.value(now);
        self.to = target;
        self.start = now;
        self.delay = delay;
        self.duration = duration;
        self.easing = easing;
    }

    /// Jump to `value`, as a property set without its `Behavior`.
    pub(crate) fn jump(&mut self, value: f32) {
        self.from = value;
        self.to = value;
        self.delay = Duration::ZERO;
        self.duration = Duration::ZERO;
    }

    /// Whether it still moves at `now`.
    pub(crate) fn running(&self, now: Instant) -> bool {
        self.progress(now) < 1.
    }
}

/// Qt's step for `SpringAnimation`: it advances in whole 16 ms steps and
/// carries the rest over to the next frame.
const STEP_MS: f32 = 16.;

/// QML's `SpringAnimation` with `spring`, `damping` and `epsilon`, stepped
/// exactly as Qt does (`QSpringAnimation::updateCurrentTime`): every 16 ms,
/// `velocity += spring * (to - value) - damping * velocity`, then
/// `value += velocity * 0.016`. It stops at the target once both the
/// distance and the velocity are under `epsilon`. A new target keeps the
/// velocity, as in Qt.
#[derive(Clone, Debug)]
pub(crate) struct QtSpring {
    value: f32,
    velocity: f32,
    to: f32,
    /// Milliseconds not yet stepped.
    carry: f32,
    last: Instant,
    running: bool,
    epsilon: f32,
}

impl QtSpring {
    pub(crate) fn new(value: f32, epsilon: f32) -> Self {
        Self {
            value,
            velocity: 0.,
            to: value,
            carry: 0.,
            last: Instant::now(),
            running: false,
            epsilon,
        }
    }

    /// Head for `target` from now. Under reduced motion it jumps there: Qt's
    /// reduced spring still rings for a few frames, which reduced motion
    /// shouldn't.
    pub(crate) fn set(&mut self, target: f32, reduced: bool, now: Instant) {
        if reduced {
            self.jump(target);
            return;
        }
        if target == self.to {
            return;
        }
        if !self.running {
            self.last = now;
            self.carry = 0.;
        }
        self.to = target;
        self.running = (self.to - self.value).abs() >= self.epsilon || self.velocity != 0.;
    }

    pub(crate) fn jump(&mut self, value: f32) {
        self.value = value;
        self.to = value;
        self.velocity = 0.;
        self.running = false;
    }

    /// Step to `now` with `spring` and `damping` (`Theme.spring` and
    /// `Theme.damping`), and return the value.
    pub(crate) fn advance(&mut self, spring: f32, damping: f32, now: Instant) -> f32 {
        if !self.running {
            return self.value;
        }
        let elapsed = now.saturating_duration_since(self.last).as_secs_f32() * 1000. + self.carry;
        self.last = now;
        // A long stall (a hidden surface) doesn't replay every missed step.
        let steps = ((elapsed / STEP_MS) as u32).min(120);
        self.carry = (elapsed - steps as f32 * STEP_MS).clamp(0., STEP_MS);
        let damping = damping.clamp(0., 1.);
        for _ in 0..steps {
            let diff = self.to - self.value;
            self.velocity += spring * diff - damping * self.velocity;
            self.value += self.velocity * STEP_MS / 1000.;
            if self.velocity.abs() < self.epsilon && (self.to - self.value).abs() < self.epsilon {
                self.jump(self.to);
                break;
            }
        }
        self.value
    }

    pub(crate) fn value(&self) -> f32 {
        self.value
    }

    pub(crate) fn running(&self) -> bool {
        self.running
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(start: Instant, n: u64) -> Instant {
        start + Duration::from_millis(n)
    }

    #[test]
    fn a_tween_waits_out_its_delay_then_eases() {
        let start = Instant::now();
        let mut tween = Tween::new(0.);
        tween.set_after(
            1.,
            Duration::from_millis(100),
            Duration::from_millis(100),
            Easing::Linear,
            start,
        );
        assert_eq!(tween.value(ms(start, 50)), 0.);
        assert!((tween.value(ms(start, 150)) - 0.5).abs() < 1e-3);
        assert_eq!(tween.value(ms(start, 250)), 1.);
        assert!(!tween.running(ms(start, 250)));
    }

    #[test]
    fn a_tween_turns_back_from_where_it_is() {
        let start = Instant::now();
        let mut tween = Tween::new(0.);
        tween.set(10., Duration::from_millis(100), Easing::Linear, start);
        tween.set(
            0.,
            Duration::from_millis(100),
            Easing::Linear,
            ms(start, 50),
        );
        assert!((tween.value(ms(start, 50)) - 5.).abs() < 1e-3);
        assert!((tween.value(ms(start, 100)) - 2.5).abs() < 1e-3);
    }

    /// Qt's island spring (4.0, 0.32) from 34 to 520: it overshoots and
    /// settles, as `SpringAnimation` does, in whole 16 ms steps.
    #[test]
    fn the_spring_steps_like_qt() {
        let start = Instant::now();
        let mut spring = QtSpring::new(34., 0.25);
        spring.set(520., false, start);
        // One step: velocity 4 * 486 = 1944, value 34 + 1944 * 0.016.
        let one = spring.advance(4., 0.32, ms(start, 16));
        assert!((one - (34. + 1944. * 0.016)).abs() < 1e-2, "{one}");
        let mut peak = one;
        let mut settled = None;
        for frame in 2..200u64 {
            let value = spring.advance(4., 0.32, ms(start, frame * 16));
            peak = peak.max(value);
            if !spring.running() && settled.is_none() {
                settled = Some(frame);
            }
        }
        assert!(peak > 520. && peak < 600., "peak {peak}");
        let settled = settled.unwrap_or(999);
        assert!(settled < 60, "settled after {settled} steps");
        assert_eq!(spring.value(), 520.);
    }

    #[test]
    fn the_spring_carries_partial_steps() {
        let start = Instant::now();
        let mut spring = QtSpring::new(0., 0.25);
        spring.set(100., false, start);
        // 10 ms: no step yet; 20 ms: one step, 4 ms carried.
        assert_eq!(spring.advance(4., 0.32, ms(start, 10)), 0.);
        assert!(spring.advance(4., 0.32, ms(start, 20)) > 0.);
    }

    #[test]
    fn reduced_motion_jumps() {
        let mut spring = QtSpring::new(0., 0.25);
        spring.set(100., true, Instant::now());
        assert_eq!(spring.value(), 100.);
        assert!(!spring.running());
    }
}
