//! `EdgeLight`: a line along the top edge of a panel, card or tile that
//! says something happens. While `working`, a band sweeps back and forth;
//! [`EdgeLight::flashed_at`] shows it briefly when something finishes. At
//! rest there's nothing. It takes no clicks.
//!
//! The sweep is decorative and loops, so it follows the owner's `Ticker`
//! (`now`), like the waves: QML ran it at the monitor's frame rate. The
//! flash is one-shot and asks for frames only while it shows.

use std::time::Instant;

use gpui::{
    App, ElementId, Hsla, IntoElement, ParentElement, RenderOnce, Styled, Window, div, px,
};

use crate::gradient::{Direction, alpha, gradient, stop};
use crate::theme::ActiveTheme as _;
use crate::wavy::{Glide, ease, keep_going};

#[derive(Debug)]
struct EdgeState {
    working: Glide,
}

/// A line along the top of its parent, which must be `relative`.
#[derive(Debug, IntoElement)]
pub struct EdgeLight {
    id: ElementId,
    radius: Option<f32>,
    working: bool,
    color: Option<Hsla>,
    now: f64,
    flashed_at: Option<Instant>,
    /// `(sweep, fast, move)` in milliseconds; the theme's when not set.
    durations: Option<(f32, f32, f32)>,
}

pub fn edge_light(id: impl Into<ElementId>) -> EdgeLight {
    EdgeLight {
        id: id.into(),
        radius: None,
        working: false,
        color: None,
        now: 0.,
        flashed_at: None,
        durations: None,
    }
}

/// Where the band is, from 0 to 1 of its room, `now` ms into a sweep that
/// takes `sweep_ms` each way: 0.15 to 0.85 and back, easing in and out.
pub fn sweep(now: f64, sweep_ms: f32) -> f32 {
    let each = sweep_ms.max(1.) as f64;
    let cycle = now.rem_euclid(each * 2.);
    let (t, forward) = if cycle < each {
        (cycle / each, true)
    } else {
        ((cycle - each) / each, false)
    };
    let eased = ease::in_out_sine(t as f32);
    if forward {
        0.15 + 0.7 * eased
    } else {
        0.85 - 0.7 * eased
    }
}

/// How lit a flash that started `elapsed_ms` ago is: up over `fast_ms`,
/// then down over twice `move_ms`.
pub fn flash(elapsed_ms: f32, fast_ms: f32, move_ms: f32) -> f32 {
    if elapsed_ms < 0. {
        return 0.;
    }
    if elapsed_ms < fast_ms {
        return ease::out_cubic(elapsed_ms / fast_ms.max(1.));
    }
    let down = move_ms * 2.;
    let t = (elapsed_ms - fast_ms) / down.max(1.);
    if t >= 1. {
        0.
    } else {
        1. - ease::out_quint(t)
    }
}

impl EdgeLight {
    /// The corners it keeps clear of, usually its owner's radius.
    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = Some(radius);
        self
    }
    pub fn working(mut self, working: bool) -> Self {
        self.working = working;
        self
    }
    /// Neutral unless the owner means something by it.
    pub fn color(mut self, color: impl Into<Hsla>) -> Self {
        self.color = Some(color.into());
        self
    }
    /// The owner's `Ticker` time, in milliseconds: the band sweeps with it.
    pub fn now(mut self, ms: f64) -> Self {
        self.now = ms;
        self
    }
    /// When it last flashed, for `flash()`.
    pub fn flashed_at(mut self, at: Option<Instant>) -> Self {
        self.flashed_at = at;
        self
    }
    /// `t.duration(1300)`, `t.fast` and `t.move_`.
    pub fn durations(mut self, sweep_ms: f32, fast_ms: f32, move_ms: f32) -> Self {
        self.durations = Some((sweep_ms, fast_ms, move_ms));
        self
    }
}

impl RenderOnce for EdgeLight {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let now = Instant::now();
        let theme = cx.theme();
        let ms = |d: std::time::Duration| d.as_secs_f32() * 1000.;
        let (sweep_ms, fast_ms, move_ms) = self.durations.unwrap_or_else(|| {
            (ms(theme.duration(1300.)), ms(theme.fast), ms(theme.move_))
        });
        let radius = self.radius.unwrap_or(f32::from(theme.radius_surface));
        let color = self.color.unwrap_or_else(|| alpha(theme.foreground, 0.6));
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| EdgeState {
            working: Glide::new(0.).easing(ease::out_quint),
        });
        let (working, running) = state.update(cx, |s, _| {
            s.working
                .set(if self.working { 0.9 } else { 0. }, move_ms, now);
            (s.working.value(now), s.working.running(now))
        });
        let flashing = self.flashed_at.map_or(0., |at| {
            flash(
                now.duration_since(at).as_secs_f32() * 1000.,
                fast_ms,
                move_ms,
            )
        });
        let flash_running = self.flashed_at.is_some_and(|at| {
            now.duration_since(at).as_secs_f32() * 1000. < fast_ms + move_ms * 2.
        });
        keep_going(window, running || flash_running);
        let lit = flashing.max(working);
        let place = if self.working {
            sweep(self.now, sweep_ms)
        } else {
            0.5
        };
        div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(px(2.))
            .child(gpui::container_query(move |area, _, _| {
                let width = f32::from(area.width);
                let band = ((width - radius * 2.) * 0.4).max(0.);
                let room = (width - radius * 2. - band).max(0.);
                let x = radius + room * place;
                div().size_full().relative().when(lit > 0.001, |el| {
                    el.child(
                        div()
                            .absolute()
                            .top_0()
                            .left(px(x))
                            .w(px(band))
                            .h(px(1.5))
                            .opacity(lit)
                            .child(gradient(
                                Direction::Horizontal,
                                &[
                                    stop(0., alpha(color, 0.)),
                                    stop(0.5, color),
                                    stop(1., alpha(color, 0.)),
                                ],
                            )),
                    )
                })
            }))
    }
}

use gpui::prelude::FluentBuilder as _;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sweep_goes_back_and_forth() {
        assert!((sweep(0., 1300.) - 0.15).abs() < 1e-4);
        assert!((sweep(1300., 1300.) - 0.85).abs() < 1e-4);
        assert!((sweep(650., 1300.) - 0.5).abs() < 1e-4);
        assert!((sweep(2600., 1300.) - 0.15).abs() < 1e-4);
    }

    #[test]
    fn flash_rises_then_fades() {
        assert_eq!(flash(0., 150., 350.), 0.);
        assert!((flash(150., 150., 350.) - 1.).abs() < 1e-4);
        assert!(flash(500., 150., 350.) < 0.1);
        assert_eq!(flash(900., 150., 350.), 0.);
    }
}
