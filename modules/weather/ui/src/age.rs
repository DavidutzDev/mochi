//! `Age.qml`: how old the forecast is, for the looks to show in place of a
//! line while it's stale: after the last fetch failed, or once it's older
//! than the state's `stale_after`. A helper component, not a view.

use std::time::Duration;

use gpui::{
    AnyElement, Context, IntoElement, ParentElement as _, Styled as _, Task, Window, div, px,
};
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{Registry, Theme};

use crate::measure::text_width;
use crate::state::Weather;

/// `Age.qml`'s timer: draws the view again each minute, for the age to grow.
pub(crate) fn minutely<V: 'static>(cx: &mut Context<V>) -> Task<()> {
    cx.spawn(async move |this, cx| {
        loop {
            cx.background_executor()
                .timer(Duration::from_secs(60))
                .await;
            if this.update(cx, |_, cx| cx.notify()).is_err() {
                break;
            }
        }
    })
}

/// The mark's size at `pixel`, and the line's height.
fn mark(pixel: f32) -> f32 {
    (pixel * 1.2).round()
}

/// `Age`'s `implicitHeight`: the mark or the line, whichever is taller.
pub(crate) fn height(pixel: f32) -> f32 {
    mark(pixel).max(pixel * mochi_ui_kit::theme::LINE_HEIGHT)
}

/// The age at `now` in `pixel` text. `room` is the width it has: without
/// "Updated" where the whole line doesn't fit; `None` to size from the text,
/// like `width: implicitWidth`.
pub(crate) fn age(
    weather: &Weather,
    now: f64,
    pixel: f32,
    room: Option<f32>,
    t: &Theme,
    window: &Window,
) -> AnyElement {
    let short = weather.age(now);
    let full = format!("Updated {short}");
    let side = mark(pixel);
    let fits = room.is_none_or(|room| {
        text_width(&full, &t.font_family, pixel, t.weight_body, window)
            <= room - side - f32::from(t.space_tiny)
    });
    let icon = if weather.failed() {
        "sync_problem"
    } else {
        "history"
    };
    div()
        .flex()
        .items_center()
        .min_w_0()
        .h(px(height(pixel)))
        .gap(t.space_tiny)
        .child(symbol(icon).size(side).color(t.muted))
        .child(
            t.text(if fits { full } else { short })
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .text_size(px(pixel))
                .text_color(t.muted),
        )
        .into_any_element()
}

pub(crate) fn register(_reg: &mut Registry) {}
