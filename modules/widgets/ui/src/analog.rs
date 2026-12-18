//! `Analog.qml`: the clock widget's analog look. A round face with a tick
//! for each hour, and one for each minute when there's room, the hour and
//! minute hands, and with `seconds`, a seconds hand in the accent color
//! that steps round. Here or in another time zone, like the other looks.
//!
//! QML turned each tick and hand as an item; here they are capsules drawn
//! in one canvas, turned in the path.

use gpui::{
    App, Bounds, Context, Hsla, IntoElement, ParentElement as _, Pixels, Render, Styled as _, Task,
    Window, canvas, div, fill, point, px,
};
use mochi_ui_kit::clock_time::{self, ClockTime, Parts};
use mochi_ui_kit::shapes::{Outline, Stroke};
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, TransitionExt as _, Value, ViewInit,
    WindowInfo, ease,
};

use crate::MODULE;
use crate::frame::Placed;

pub(crate) struct Analog {
    placed: Placed,
    clock: ClockTime,
    seconds: bool,
    window: WindowInfo,
    /// The seconds hand's angle, never wrapping back, so it steps on
    /// clockwise past the top.
    seconds_angle: f64,
    _tick: Task<()>,
}

impl Analog {
    fn read(&mut self, value: &Value, cx: &mut Context<Self>) {
        self.placed = Placed::from(value);
        self.clock = ClockTime::new(value, self.placed.text("timezone"));
        let seconds = self.placed.flag("seconds") == Some(true);
        if seconds != self.seconds {
            self.seconds = seconds;
            self._tick = clock_time::tick_on_turn(cx, seconds);
        }
    }
}

impl MochiView for Analog {
    fn new(value: &Value, init: ViewInit, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut view = Self {
            placed: Placed::default(),
            clock: ClockTime::here(),
            seconds: false,
            window: init.window,
            seconds_angle: 0.,
            _tick: clock_time::tick_on_turn(cx, false),
        };
        view.read(value, cx);
        view.seconds_angle = f64::from(view.clock.parts().seconds) * 6.;
        view
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.read(value, cx);
        cx.notify();
    }
}

/// The hands' angles in degrees from twelve: hour, minute.
pub(crate) fn angles(parts: &Parts, seconds: bool) -> (f32, f32) {
    let minute = (parts.minutes as f32
        + if seconds {
            parts.seconds as f32 / 60.
        } else {
            0.
        })
        * 6.;
    let hour = ((parts.hours % 12) as f32 + parts.minutes as f32 / 60.) * 30.;
    (hour, minute)
}

/// The next angle of a hand that only turns clockwise: `degrees` (0 to
/// 360) at or past `from`, less than a turn ahead.
pub(crate) fn clockwise(from: f64, degrees: f64) -> f64 {
    let turns = (from / 360.).floor();
    let mut next = turns * 360. + degrees;
    if next < from {
        next += 360.;
    }
    next
}

/// A capsule from the middle of a `side` square, `angle` degrees from
/// twelve, as a QML rectangle `width` wide whose ends are round: from
/// `start` to `end` pixels out from the middle (negative is behind it).
fn capsule(
    middle: gpui::Point<f32>,
    angle: f32,
    start: f32,
    end: f32,
    width: f32,
) -> (Outline, Stroke) {
    // The stroke's round caps add half the width at each end.
    let cap = width / 2.;
    let (from, to) = if end - start > width {
        (start + cap, end - cap)
    } else {
        let mid = (start + end) / 2.;
        (mid, mid)
    };
    let mut outline = Outline::new();
    outline
        .move_to(middle.x, middle.y - from)
        .line_to(middle.x, middle.y - to);
    (outline.rotated(angle, middle), Stroke::round(width))
}

/// What the canvas draws, worked out in render.
#[derive(Clone)]
struct Face {
    hour: f32,
    minute: f32,
    seconds: Option<f32>,
    foreground: Hsla,
    muted: Hsla,
    accent: Hsla,
}

fn paint(face: &Face, bounds: Bounds<Pixels>, window: &mut Window) {
    let width = f32::from(bounds.size.width);
    let height = f32::from(bounds.size.height);
    let side = width.min(height);
    if side <= 0. {
        return;
    }
    let middle = point(width / 2., height / 2.);
    let origin = bounds.origin;
    let mut draw = |(outline, stroke): (Outline, Stroke), color: Hsla| {
        if let Some(path) = outline.stroke(origin, stroke) {
            window.paint_path(path, color);
        }
    };
    let half = side / 2.;
    // Minute ticks only where they're far enough apart to tell.
    let minute_ticks = side >= 120.;
    let count = if minute_ticks { 60 } else { 12 };
    let step = if minute_ticks { 6. } else { 30. };
    for index in 0..count {
        let hour = !minute_ticks || index % 5 == 0;
        let (thick, long) = if hour {
            ((side * 0.022).max(2.), side * 0.07)
        } else {
            ((side * 0.008).max(1.), side * 0.03)
        };
        let outer = half - side * 0.03;
        draw(
            capsule(middle, index as f32 * step, outer - long, outer, thick),
            if hour { face.foreground } else { face.muted },
        );
    }
    draw(
        capsule(middle, face.hour, 0., side * 0.26, (side * 0.05).max(3.)),
        face.foreground,
    );
    draw(
        capsule(middle, face.minute, 0., side * 0.38, (side * 0.032).max(2.)),
        face.foreground,
    );
    if let Some(angle) = face.seconds {
        draw(
            capsule(
                middle,
                angle,
                -side * 0.1,
                side * 0.4,
                (side * 0.012).max(1.5),
            ),
            face.accent,
        );
    }
    let dot = (side * 0.05).max(5.);
    let at = point(
        origin.x + px(middle.x - dot / 2.),
        origin.y + px(middle.y - dot / 2.),
    );
    let color = if face.seconds.is_some() {
        face.accent
    } else {
        face.foreground
    };
    window.paint_quad(
        fill(Bounds::new(at, gpui::size(px(dot), px(dot))), color).corner_radii(px(dot / 2.)),
    );
}

impl Render for Analog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let parts = self.clock.parts();
        let (hour, minute) = angles(&parts, self.seconds);
        self.seconds_angle = clockwise(self.seconds_angle, f64::from(parts.seconds) * 6.);
        let shown = cx.daemon().shows(&self.window);
        let t = cx.theme();
        let face = Face {
            hour,
            minute,
            seconds: None,
            foreground: t.foreground,
            muted: t.muted,
            accent: t.accent,
        };
        let seconds = self.seconds;
        // Steps round with each second, only where it can be seen.
        let duration = if shown { t.fast } else { Default::default() };
        div()
            .size_full()
            .relative()
            .child(div().size_full().transition(
                "seconds",
                self.seconds_angle,
                duration,
                ease::out_cubic,
                move |el, angle| {
                    let face = Face {
                        seconds: seconds.then_some(angle.rem_euclid(360.) as f32),
                        ..face
                    };
                    el.child(
                        canvas(
                            |_, _, _| {},
                            move |bounds, _, window, _: &mut App| paint(&face, bounds, window),
                        )
                        .size_full(),
                    )
                },
            ))
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Analog>(MODULE, "Analog");
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn hands_follow_the_time() {
        let parts = Parts {
            hours: 15,
            minutes: 30,
            seconds: 30,
            ..Parts::default()
        };
        // Half past three: the hour hand halfway from 3 to 4.
        assert_eq!(angles(&parts, false), (105., 180.));
        // With seconds, the minute hand creeps on.
        assert_eq!(angles(&parts, true), (105., 183.));
    }

    #[test]
    fn the_seconds_hand_goes_past_the_top() {
        assert_eq!(clockwise(354., 0.), 360.);
        assert_eq!(clockwise(360., 6.), 366.);
        assert_eq!(clockwise(366., 6.), 366.);
        assert_eq!(clockwise(0., 30.), 30.);
    }

    #[test]
    fn reads_the_tour_payload() {
        // tour.rs: the clock step's payload and properties, merged.
        let value = json!({
            "zones": {},
            "settings": { "timezone": "", "hours": "24", "seconds": true, "date": true },
            "instance": "tour"
        });
        let placed = Placed::from(&value);
        assert_eq!(placed.flag("seconds"), Some(true));
        assert_eq!(placed.text("timezone"), "");
        assert_eq!(placed.instance, "tour");
        let clock = ClockTime::new(&value, placed.text("timezone"));
        assert!(clock.known());
    }
}
