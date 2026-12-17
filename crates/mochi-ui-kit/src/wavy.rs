//! `WavyProgress` and `WavyRing`: how far along or how full something is,
//! as a line or a ring that waves.
//!
//! Decorative motion follows the plan: the wave's drift reads `now`, the
//! milliseconds of the owner's `Ticker` (PLAN.md 2.4), so it moves at most
//! 30 times a second and only while the owner runs its ticker. Changes of
//! state (the wave growing or settling, the ring's fill gliding, the
//! handle growing under the pointer) are short transitions that ask for
//! frames only while they run.

use std::cell::RefCell;
use std::f32::consts::PI;
use std::rc::Rc;
use std::time::Instant;

use gpui::{
    App, Bounds, CursorStyle, DispatchPhase, ElementId, Hitbox, HitboxBehavior, Hsla,
    IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement,
    Pixels, RenderOnce, Styled, Window, canvas, div, fill, point, px, size,
};

use crate::theme::ActiveTheme as _;
use crate::shapes::{Outline, Stroke};

/// Easing curves the drawn controls use, as QML's `Easing` names them.
pub mod ease {
    pub fn linear(t: f32) -> f32 {
        t
    }
    pub fn out_cubic(t: f32) -> f32 {
        1. - (1. - t).powi(3)
    }
    pub fn out_quint(t: f32) -> f32 {
        1. - (1. - t).powi(5)
    }
    pub fn in_out_sine(t: f32) -> f32 {
        -((std::f32::consts::PI * t).cos() - 1.) / 2.
    }
}

/// A value that glides to where it is sent: QML's `Behavior on x` with a
/// `NumberAnimation`, for one number in a control's keyed state.
#[derive(Clone, Copy, Debug)]
pub struct Glide {
    from: f32,
    to: f32,
    start: Option<Instant>,
    ms: f32,
    easing: fn(f32) -> f32,
}

impl Glide {
    pub fn new(value: f32) -> Self {
        Self {
            from: value,
            to: value,
            start: None,
            ms: 0.,
            easing: ease::out_cubic,
        }
    }

    pub fn easing(mut self, easing: fn(f32) -> f32) -> Self {
        self.easing = easing;
        self
    }

    /// Glides to `target` over `ms` milliseconds, from wherever it is now.
    /// The same target again changes nothing.
    pub fn set(&mut self, target: f32, ms: f32, now: Instant) {
        if (target - self.to).abs() < f32::EPSILON {
            return;
        }
        self.from = self.value(now);
        self.to = target;
        self.ms = ms.max(0.);
        self.start = Some(now);
    }

    /// Jumps to `value`.
    pub fn jump(&mut self, value: f32) {
        *self = Self {
            from: value,
            to: value,
            start: None,
            ..*self
        };
    }

    pub fn target(&self) -> f32 {
        self.to
    }

    fn progress(&self, now: Instant) -> f32 {
        match self.start {
            Some(start) if self.ms > 0. => {
                (now.duration_since(start).as_secs_f32() * 1000. / self.ms).clamp(0., 1.)
            }
            _ => 1.,
        }
    }

    pub fn value(&self, now: Instant) -> f32 {
        let t = self.progress(now);
        self.from + (self.to - self.from) * (self.easing)(t)
    }

    pub fn running(&self, now: Instant) -> bool {
        self.progress(now) < 1.
    }
}

/// Asks for another frame while `glide` moves.
pub(crate) fn keep_going(window: &mut Window, running: bool) {
    if running {
        window.request_animation_frame();
    }
}

// ---------------------------------------------------------------------------
// WavyProgress

type Seek = Rc<dyn Fn(f32, &mut Window, &mut App)>;

#[derive(Debug)]
struct ProgressState {
    /// Where the pointer put it, until the owner reports a new value.
    held: Option<f32>,
    /// The value last seen from the owner.
    value: f32,
    hovered: bool,
    dragging: bool,
    amplitude: Glide,
    hot: Glide,
}

/// How far along something is, from 0 to 1, as a line that waves while
/// `playing`, like a track's progress (`WavyProgress.qml`). With
/// `interactive` it seeks like a thin slider.
#[derive(IntoElement)]
pub struct WavyProgress {
    id: ElementId,
    value: f32,
    playing: bool,
    wavy: bool,
    interactive: bool,
    enabled: bool,
    thickness: f32,
    fill: Option<Hsla>,
    track: Option<Hsla>,
    width: Option<f32>,
    now: f64,
    /// `(period, move, fast)` in milliseconds; the theme's when not set.
    durations: Option<(f32, f32, f32)>,
    waves: Option<bool>,
    on_moved: Option<Seek>,
    on_released: Option<Seek>,
}

impl std::fmt::Debug for WavyProgress {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WavyProgress")
            .field("id", &self.id)
            .field("value", &self.value)
            .field("playing", &self.playing)
            .finish_non_exhaustive()
    }
}

pub fn wavy_progress(id: impl Into<ElementId>, value: f32) -> WavyProgress {
    WavyProgress {
        id: id.into(),
        value,
        playing: false,
        wavy: true,
        interactive: true,
        enabled: true,
        thickness: 4.,
        fill: None,
        track: None,
        width: None,
        now: 0.,
        durations: None,
        waves: None,
        on_moved: None,
        on_released: None,
    }
}

impl WavyProgress {
    pub fn playing(mut self, playing: bool) -> Self {
        self.playing = playing;
        self
    }
    /// Whether it may wave at all; the theme can still keep it flat.
    pub fn wavy(mut self, wavy: bool) -> Self {
        self.wavy = wavy;
        self
    }
    /// The theme's `waves`: off, every progress line lies flat.
    pub fn theme_waves(mut self, waves: bool) -> Self {
        self.waves = Some(waves);
        self
    }
    pub fn interactive(mut self, interactive: bool) -> Self {
        self.interactive = interactive;
        self
    }
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
    pub fn thickness(mut self, thickness: f32) -> Self {
        self.thickness = thickness;
        self
    }
    pub fn fill(mut self, color: impl Into<Hsla>) -> Self {
        self.fill = Some(color.into());
        self
    }
    pub fn track(mut self, color: impl Into<Hsla>) -> Self {
        self.track = Some(color.into());
        self
    }
    /// A fixed width; without, it fills its parent's width.
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }
    /// The owner's `Ticker` time in milliseconds: the wave drifts with it.
    pub fn now(mut self, ms: f64) -> Self {
        self.now = ms;
        self
    }
    /// `t.duration(1800)`, a wavelength's drift, and `t.move_`, `t.fast`.
    pub fn durations(mut self, period_ms: f32, move_ms: f32, fast_ms: f32) -> Self {
        self.durations = Some((period_ms, move_ms, fast_ms));
        self
    }
    /// Follows the pointer while it seeks.
    pub fn on_moved(mut self, f: impl Fn(f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_moved = Some(Rc::new(f));
        self
    }
    /// The final value when the pointer lets go.
    pub fn on_released(mut self, f: impl Fn(f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_released = Some(Rc::new(f));
        self
    }

    /// The height it takes for a line `thickness` thick.
    pub fn implicit_height(thickness: f32) -> f32 {
        16f32
            .max(thickness + thickness * 0.75 * 2.)
            .max(thickness * 3.5 + 2.)
    }
}

/// The geometry of a progress line at one moment, in its own coordinates.
#[derive(Clone, Debug, PartialEq)]
pub struct ProgressLayout {
    pub track: Option<Bounds<Pixels>>,
    pub wave: Outline,
    pub caps: Vec<(f32, f32)>,
    pub handle: Option<Bounds<Pixels>>,
}

/// Lays out a progress line `width` by `height` at `shown` (0 to 1).
pub fn progress_layout(
    width: f32,
    height: f32,
    thickness: f32,
    shown: f32,
    amplitude: f32,
    phase: f32,
    handle: (f32, f32),
) -> ProgressLayout {
    let t = thickness;
    let wavelength = t * 7.;
    let start = t / 2.;
    let reach = (width - t).max(0.);
    let at = start + reach * shown.clamp(0., 1.);
    let gap = t;
    let middle = height / 2.;
    let (handle_width, handle_height) = handle;
    let fill_end = at - handle_width / 2. - gap - t / 2.;
    let track_start = at + handle_width / 2. + gap + t / 2.;
    let wave_at = |x: f32| middle + amplitude * ((x - start - phase) / wavelength * 2. * PI).sin();

    let track = (track_start <= width - t / 2.).then(|| {
        Bounds::new(
            point(px(track_start - t / 2.), px(middle - t / 2.)),
            size(px(width - track_start + t / 2.), px(t)),
        )
    });
    let mut wave = Outline::new();
    let mut caps = Vec::new();
    if fill_end >= start {
        if amplitude < 0.1 {
            wave.move_to(start, middle).line_to(fill_end.max(start + 0.01), middle);
        } else {
            let steps = ((fill_end - start) / 2.).ceil().max(1.) as u32;
            for i in 0..=steps {
                let x = start + (fill_end - start) * i as f32 / steps as f32;
                if i == 0 {
                    wave.move_to(x, wave_at(x));
                } else {
                    wave.line_to(x, wave_at(x));
                }
            }
        }
        caps = vec![(start, wave_at(start)), (fill_end, wave_at(fill_end))];
    }
    let handle = (handle_width > 0.).then(|| {
        Bounds::new(
            point(px(at - handle_width / 2.), px(middle - handle_height / 2.)),
            size(px(handle_width), px(handle_height)),
        )
    });
    ProgressLayout {
        track,
        wave,
        caps,
        handle,
    }
}

impl RenderOnce for WavyProgress {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let now = Instant::now();
        let theme = cx.theme();
        let ms = |d: std::time::Duration| d.as_secs_f32() * 1000.;
        let (period_ms, move_ms, fast_ms) = self.durations.unwrap_or_else(|| {
            (ms(theme.duration(1800.)), ms(theme.move_), ms(theme.fast))
        });
        let waves = self.waves.unwrap_or(theme.waves);
        let fill_color = self.fill.unwrap_or(theme.foreground);
        let track_color = self.track.unwrap_or(theme.raised);
        let t = self.thickness;
        let seeks = self.interactive && self.enabled;
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| ProgressState {
            held: None,
            value: self.value,
            hovered: false,
            dragging: false,
            amplitude: Glide::new(0.),
            hot: Glide::new(0.),
        });
        let target_amplitude = if self.playing && self.wavy && waves {
            t * 0.75
        } else {
            0.
        };
        let (shown, amplitude, hot, running) = state.update(cx, |s, _| {
            if (s.value - self.value).abs() > f32::EPSILON {
                s.value = self.value;
                if !s.dragging {
                    s.held = None;
                }
            }
            s.amplitude.set(target_amplitude, move_ms, now);
            let hot = seeks && (s.hovered || s.dragging);
            s.hot.set(if hot { 1. } else { 0. }, fast_ms, now);
            (
                s.held.unwrap_or(self.value).clamp(0., 1.),
                s.amplitude.value(now),
                s.hot.value(now),
                s.amplitude.running(now) || s.hot.running(now),
            )
        });
        keep_going(window, running);

        let wavelength = t * 7.;
        let period = period_ms.max(1.) as f64;
        let phase = ((self.now % period) / period) as f32 * wavelength;
        let handle = if seeks {
            (t + 2. * hot, t * 3.5 + 2. * hot)
        } else {
            (0., 0.)
        };
        let (on_moved, on_released) = (self.on_moved.clone(), self.on_released.clone());
        let height = WavyProgress::implicit_height(t);
        let paint_state = state.clone();

        let drawing = canvas(
            move |bounds, window, _| {
                let layout = progress_layout(
                    bounds.size.width.into(),
                    bounds.size.height.into(),
                    t,
                    shown,
                    amplitude,
                    phase,
                    handle,
                );
                let hitbox = seeks.then(|| window.insert_hitbox(bounds, HitboxBehavior::Normal));
                (layout, hitbox)
            },
            move |bounds, (layout, hitbox), window, _| {
                let origin = bounds.origin;
                let offset = |b: Bounds<Pixels>| Bounds::new(b.origin + origin, b.size);
                if let Some(track) = layout.track {
                    window.paint_quad(fill(offset(track), track_color).corner_radii(px(t / 2.)));
                }
                if let Some(path) = layout.wave.stroke(
                    origin,
                    Stroke {
                        width: t,
                        cap: gpui::LineCap::Butt,
                        join: gpui::LineJoin::Round,
                    },
                ) {
                    window.paint_path(path, fill_color);
                }
                for (x, y) in &layout.caps {
                    let cap = Bounds::new(
                        point(origin.x + px(x - t / 2.), origin.y + px(y - t / 2.)),
                        size(px(t), px(t)),
                    );
                    window.paint_quad(fill(cap, fill_color).corner_radii(px(t / 2.)));
                }
                if let Some(handle) = layout.handle {
                    let radius = handle.size.width / 2.;
                    window.paint_quad(fill(offset(handle), fill_color).corner_radii(radius));
                }
                let Some(hitbox) = hitbox else {
                    return;
                };
                window.set_cursor_style(CursorStyle::PointingHand, &hitbox);
                paint_seek_listeners(
                    &hitbox,
                    bounds,
                    t,
                    paint_state.clone(),
                    on_moved.clone(),
                    on_released.clone(),
                    window,
                );
            },
        )
        .size_full();
        let base = div().flex_none().h(px(height)).relative();
        let base = match self.width {
            Some(width) => base.w(px(width)),
            None => base.w_full(),
        };
        base.child(drawing)
    }
}

/// Mouse handling for a seeking progress line: press, drag (anywhere, once
/// pressed) and release, and hover for the handle's size.
#[allow(clippy::too_many_arguments)]
fn paint_seek_listeners(
    hitbox: &Hitbox,
    bounds: Bounds<Pixels>,
    thickness: f32,
    state: gpui::Entity<ProgressState>,
    on_moved: Option<Seek>,
    on_released: Option<Seek>,
    window: &mut Window,
) {
    let at = move |x: Pixels| {
        let reach = (f32::from(bounds.size.width) - thickness).max(0.);
        if reach <= 0. {
            return 0.;
        }
        ((f32::from(x - bounds.origin.x) - thickness / 2.) / reach).clamp(0., 1.)
    };
    let moved = Rc::new(RefCell::new(on_moved));
    {
        let (hitbox, state, moved) = (hitbox.clone(), state.clone(), moved.clone());
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble
                || event.button != MouseButton::Left
                || !hitbox.is_hovered(window)
            {
                return;
            }
            let value = at(event.position.x);
            state.update(cx, |s, cx| {
                s.held = Some(value);
                s.dragging = true;
                cx.notify();
            });
            if let Some(f) = moved.borrow().as_ref() {
                f(value, window, cx);
            }
            cx.stop_propagation();
        });
    }
    {
        let (hitbox, state, moved) = (hitbox.clone(), state.clone(), moved.clone());
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble {
                return;
            }
            let hovered = hitbox.is_hovered(window);
            let (dragging, was_hovered) = {
                let s = state.read(cx);
                (s.dragging, s.hovered)
            };
            if was_hovered != hovered {
                state.update(cx, |s, cx| {
                    s.hovered = hovered;
                    cx.notify();
                });
            }
            if !dragging || !event.dragging() {
                return;
            }
            let value = at(event.position.x);
            state.update(cx, |s, cx| {
                s.held = Some(value);
                cx.notify();
            });
            if let Some(f) = moved.borrow().as_ref() {
                f(value, window, cx);
            }
        });
    }
    window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
        if phase != DispatchPhase::Bubble || event.button != MouseButton::Left {
            return;
        }
        if !state.read(cx).dragging {
            return;
        }
        let value = at(event.position.x);
        state.update(cx, |s, cx| {
            s.held = Some(value);
            s.dragging = false;
            cx.notify();
        });
        if let Some(f) = on_released.as_ref() {
            f(value, window, cx);
        }
    });
}

// ---------------------------------------------------------------------------
// WavyRing

/// The ring's geometry at one moment, in its own coordinates.
#[derive(Clone, Debug, PartialEq)]
pub struct RingLayout {
    pub radius: f32,
    /// The room inside the ring.
    pub inner: f32,
    pub fill: Outline,
    pub track: Outline,
}

/// Lays out a ring in a `width` by `height` box, filled to `shown`.
pub fn ring_layout(
    width: f32,
    height: f32,
    thickness: f32,
    shown: f32,
    amplitude: f32,
    waves: Option<u32>,
) -> RingLayout {
    let radius = (width.min(height) / 2. - thickness / 2. - thickness * 0.4).max(0.);
    let inner = (radius - thickness / 2. - amplitude).max(0.);
    let waves = waves.unwrap_or_else(|| {
        ((2. * PI * radius / (thickness * 5.5)).round() as u32).max(5)
    }) as f32;
    let end = shown.clamp(0., 1.) * 2. * PI;
    let gap = if radius > 0. {
        thickness * 2. / radius
    } else {
        0.
    };
    let at = |angle: f32, r: f32| (width / 2. + r * angle.sin(), height / 2. - r * angle.cos());

    let mut fill = Outline::new();
    if end > 0. && radius > 0. {
        if amplitude <= 0. {
            let sweep = end.min(2. * PI - 0.001);
            let (x0, y0) = at(0., radius);
            let (x1, y1) = at(sweep, radius);
            fill.move_to(x0, y0)
                .arc_to(radius, sweep > PI, true, x1, y1);
        } else {
            let steps = ((end * radius / 2.).ceil() as u32).max(8);
            for i in 0..=steps {
                let angle = end * i as f32 / steps as f32;
                let r = radius + amplitude * (angle * waves).sin();
                let (x, y) = at(angle, r);
                if i == 0 {
                    fill.move_to(x, y);
                } else {
                    fill.line_to(x, y);
                }
            }
        }
    }

    let mut track = Outline::new();
    if radius > 0. && end < 2. * PI - gap * 2. {
        if end <= 0. {
            let (x0, y0) = at(0., radius);
            let (x1, y1) = at(PI, radius);
            track
                .move_to(x0, y0)
                .arc_to(radius, true, true, x1, y1)
                .arc_to(radius, true, true, x0, y0);
        } else {
            let from = end + gap;
            let to = 2. * PI - gap;
            let (x0, y0) = at(from, radius);
            let (x1, y1) = at(to, radius);
            track
                .move_to(x0, y0)
                .arc_to(radius, to - from > PI, true, x1, y1);
        }
    }
    RingLayout {
        radius,
        inner,
        fill,
        track,
    }
}

#[derive(Debug)]
struct RingState {
    shown: Glide,
}

/// How full something is, from 0 to 1, as a ring that fills clockwise from
/// the top over a flat track (`WavyRing.qml`). What's put inside sits in
/// the middle. Changes of the value glide.
#[derive(IntoElement)]
pub struct WavyRing {
    id: ElementId,
    value: f32,
    size: f32,
    thickness: f32,
    color: Option<Hsla>,
    track: Option<Hsla>,
    wavy: bool,
    theme_waves: Option<bool>,
    waves: Option<u32>,
    move_ms: Option<f32>,
    children: Vec<gpui::AnyElement>,
}

impl std::fmt::Debug for WavyRing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WavyRing")
            .field("id", &self.id)
            .field("value", &self.value)
            .finish_non_exhaustive()
    }
}

pub fn wavy_ring(id: impl Into<ElementId>, value: f32) -> WavyRing {
    WavyRing {
        id: id.into(),
        value,
        size: 48.,
        thickness: 4.,
        color: None,
        track: None,
        wavy: true,
        theme_waves: None,
        waves: None,
        move_ms: None,
        children: Vec::new(),
    }
}

impl WavyRing {
    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }
    pub fn thickness(mut self, thickness: f32) -> Self {
        self.thickness = thickness;
        self
    }
    pub fn color(mut self, color: impl Into<Hsla>) -> Self {
        self.color = Some(color.into());
        self
    }
    pub fn track(mut self, color: impl Into<Hsla>) -> Self {
        self.track = Some(color.into());
        self
    }
    pub fn wavy(mut self, wavy: bool) -> Self {
        self.wavy = wavy;
        self
    }
    /// The theme's `waves`.
    pub fn theme_waves(mut self, waves: bool) -> Self {
        self.theme_waves = Some(waves);
        self
    }
    /// Waves around the whole ring; by default one about every 5.5 times
    /// the line's width.
    pub fn waves(mut self, waves: u32) -> Self {
        self.waves = Some(waves);
        self
    }
    /// `t.move_`: how long a change of the value glides.
    pub fn move_ms(mut self, ms: f32) -> Self {
        self.move_ms = Some(ms);
        self
    }
}

impl ParentElement for WavyRing {
    fn extend(&mut self, elements: impl IntoIterator<Item = gpui::AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for WavyRing {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let now = Instant::now();
        let theme = cx.theme();
        let move_ms = self
            .move_ms
            .unwrap_or(theme.move_.as_secs_f32() * 1000.);
        let theme_waves = self.theme_waves.unwrap_or(theme.waves);
        let (color, track) = (
            self.color.unwrap_or(theme.accent),
            self.track.unwrap_or(theme.raised),
        );
        let target = self.value.clamp(0., 1.);
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| RingState {
            shown: Glide::new(target),
        });
        let (shown, running) = state.update(cx, |s, _| {
            s.shown.set(target, move_ms, now);
            (s.shown.value(now), s.shown.running(now))
        });
        keep_going(window, running);
        let t = self.thickness;
        let amplitude = if self.wavy && theme_waves {
            t * 0.4
        } else {
            0.
        };
        let layout = ring_layout(self.size, self.size, t, shown, amplitude, self.waves);
        let inner = layout.inner;
        div()
            .flex_none()
            .relative()
            .w(px(self.size))
            .h(px(self.size))
            .flex()
            .items_center()
            .justify_center()
            .child(
                canvas(
                    move |_, _, _| layout,
                    move |bounds, layout, window, _| {
                        if let Some(path) = layout.track.stroke(bounds.origin, Stroke::round(t)) {
                            window.paint_path(path, track);
                        }
                        if let Some(path) = layout.fill.stroke(bounds.origin, Stroke::round(t)) {
                            window.paint_path(path, color);
                        }
                    },
                )
                .absolute()
                .inset_0()
                .size_full(),
            )
            .child(
                div()
                    .w(px(inner * 2.))
                    .h(px(inner * 2.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .children(self.children),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glide_moves_and_settles() {
        let start = Instant::now();
        let mut glide = Glide::new(0.);
        glide.set(1., 100., start);
        assert_eq!(glide.value(start), 0.);
        assert!(glide.running(start));
        let later = start + std::time::Duration::from_millis(200);
        assert_eq!(glide.value(later), 1.);
        assert!(!glide.running(later));
        // Zero duration jumps, as with reduced motion.
        glide.set(0.5, 0., later);
        assert_eq!(glide.value(later), 0.5);
    }

    #[test]
    fn progress_matches_qml_geometry() {
        // A 200 px line, 4 thick, at 0.5, with a 4 px handle.
        let layout = progress_layout(200., 16., 4., 0.5, 0., 0., (4., 14.));
        // at = 2 + 196 * 0.5 = 100; fill ends at 100 - 2 - 4 - 2 = 92,
        // the track starts at 108.
        let handle = layout.handle.expect("a handle");
        assert_eq!(f32::from(handle.origin.x), 98.);
        assert_eq!(f32::from(handle.size.height), 14.);
        let track = layout.track.expect("a track");
        assert_eq!(f32::from(track.origin.x), 106.);
        assert_eq!(f32::from(track.size.width), 200. - 108. + 2.);
        assert_eq!(layout.caps[1].0, 92.);
    }

    #[test]
    fn empty_progress_has_no_fill() {
        let layout = progress_layout(200., 16., 4., 0., 3., 0., (4., 14.));
        assert!(layout.wave.is_empty());
        assert!(layout.caps.is_empty());
    }

    #[test]
    fn implicit_height_matches_qml() {
        assert_eq!(WavyProgress::implicit_height(4.), 16.);
        assert_eq!(WavyProgress::implicit_height(6.), 23.);
    }

    #[test]
    fn ring_room_and_track() {
        let layout = ring_layout(48., 48., 4., 0., 1.6, None);
        // 24 - 2 - 1.6 = 20.4 to the line's middle.
        assert!((layout.radius - 20.4).abs() < 1e-4);
        assert!((layout.inner - (20.4 - 2. - 1.6)).abs() < 1e-4);
        assert!(layout.fill.is_empty());
        assert!(!layout.track.is_empty());
        // Full: no track.
        let full = ring_layout(48., 48., 4., 1., 0., None);
        assert!(full.track.is_empty());
        assert!(!full.fill.is_empty());
    }
}
