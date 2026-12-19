//! `Skeleton.qml`: rows in the shape of options, standing in while a page
//! builds. They show only once it takes a moment (120 ms), so a page that
//! builds at once doesn't flash them, then fade in and pulse.
//!
//! GPUI builds a page within the frame, so the panel shows it while the
//! settings module's state hasn't come yet, which is the wait QML's
//! asynchronous `Loader` covered.

use std::f64::consts::PI;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt as _, Context, IntoElement, ParentElement as _, Render, Styled as _,
    Task, Window, div, px, relative,
};
use mochi_ui_kit::{ActiveTheme as _, Registry, Ticker};

/// How long a page may take before the rows show.
const WAIT: Duration = Duration::from_millis(120); // design: Skeleton.qml's wait

/// Titles and descriptions of different lengths, like real options.
const TITLES: [f32; 6] = [0.3, 0.42, 0.24, 0.36, 0.28, 0.4];
const DESCRIPTIONS: [f32; 6] = [0.55, 0.4, 0.62, 0.48, 0.58, 0.44];

/// Enough rows for the tallest panel (640); the box clips the rest, as
/// QML's `Math.ceil(height / rowHeight)` did.
const ROOM: f32 = 640.; // design: Panel.qml's tallest implicitHeight

pub(crate) struct Skeleton {
    loading: bool,
    shown: bool,
    /// How many times it was shown, so each showing fades in again.
    shows: usize,
    wait: Option<Task<()>>,
    ticker: Ticker,
}

impl Skeleton {
    pub(crate) fn new(_cx: &mut Context<Self>) -> Self {
        Self {
            loading: false,
            shown: false,
            shows: 0,
            wait: None,
            ticker: Ticker::new(),
        }
    }

    pub(crate) fn set_loading(&mut self, loading: bool, cx: &mut Context<Self>) {
        if loading == self.loading {
            return;
        }
        self.loading = loading;
        if loading {
            self.wait = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(WAIT).await;
                let _ = this.update(cx, |this, cx| {
                    this.shown = true;
                    this.shows += 1;
                    cx.notify();
                });
            }));
        } else {
            self.wait = None;
            self.shown = false;
            cx.notify();
        }
    }
}

/// The pulse, 1 to 0.5 and back over `half_ms` each way, easing in and out.
fn pulse(now: f64, half_ms: f64) -> f32 {
    if half_ms <= 0. {
        return 1.;
    }
    // 1 - 0.5 * in_out_sine(t) going down, its mirror going up.
    (0.75 + 0.25 * (PI * now / half_ms).cos()) as f32
}

impl Render for Skeleton {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let animate = self.shown && !t.reduced_motion;
        self.ticker.set_running(animate, cx);
        if !self.shown {
            return div().into_any_element();
        }
        let half = t.duration(700.).as_secs_f64() * 1000.;
        let opacity = if animate {
            pulse(self.ticker.now(cx), half)
        } else {
            1.
        };
        let row = f32::from(t.row_height + t.space_small);
        let count = (ROOM / row).ceil() as usize;
        let rows = (0..count).map(|index| {
            div()
                .flex_none()
                .relative()
                .w_full()
                .h(px(row))
                .flex()
                .items_center()
                .child(
                    div()
                        .flex_1()
                        .pl(t.space_medium)
                        .flex()
                        .flex_col()
                        .gap(t.space_small)
                        .child(
                            div()
                                .w(relative(TITLES[index % 6]))
                                .h(px(10.)) // design: Skeleton.qml's title bar
                                .rounded_full()
                                .bg(t.surface),
                        )
                        .child(
                            div()
                                .w(relative(DESCRIPTIONS[index % 6]))
                                .h(px(8.)) // design: Skeleton.qml's description bar
                                .rounded_full()
                                .bg(t.surface),
                        ),
                )
                // Where the control would be.
                .child(
                    div()
                        .flex_none()
                        .mr(t.space_medium)
                        .w(px(44.)) // design: Skeleton.qml's switch-sized control
                        .h(px(24.))
                        .rounded_full()
                        .bg(t.surface),
                )
        });
        div()
            .size_full()
            .overflow_hidden()
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(2.)) // design: Skeleton.qml's row spacing
                    .opacity(opacity)
                    .children(rows),
            )
            .with_animation(
                ("settings-skeleton-fade", self.shows),
                Animation::new(t.fast),
                |el, delta| el.opacity(delta),
            )
            .into_any_element()
    }
}

/// A component, not a view the daemon names.
pub(crate) fn register(_reg: &mut Registry) {}

#[cfg(test)]
mod tests {
    use super::*;

    /// Skeleton.qml's pulse: 1 at rest, 0.5 after 700 ms, 1 again after
    /// 1400 ms, InOutSine both ways.
    #[test]
    fn the_pulse_goes_down_to_half_and_back() {
        assert!((pulse(0., 700.) - 1.).abs() < 1e-6);
        assert!((pulse(700., 700.) - 0.5).abs() < 1e-6);
        assert!((pulse(1400., 700.) - 1.).abs() < 1e-6);
        // Halfway down, InOutSine is at its middle: 0.75.
        assert!((pulse(350., 700.) - 0.75).abs() < 1e-6);
        // Reduced motion: no pulse.
        assert!((pulse(350., 0.) - 1.).abs() < 1e-6);
    }
}
