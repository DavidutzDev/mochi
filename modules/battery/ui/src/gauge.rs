//! `Gauge.qml`: a small battery drawn to its level, with a bolt while
//! charging. A component the other views draw, not a view of its own.

use gpui::{
    Hsla, IntoElement, ParentElement as _, Styled as _, div, prelude::FluentBuilder as _, px,
};
use mochi_ui_kit::Registry;
use mochi_ui_kit::symbol::symbol;

/// A battery `size * 1.5` wide and `size * 0.8` tall, filled to `level`
/// percent, or with a bolt in it while `charging`.
pub(crate) fn gauge(level: f64, charging: bool, color: Hsla, size: f32) -> impl IntoElement {
    let (width, height) = (size * 1.5, size * 0.8);
    // design: Gauge.qml's 2 pixel nub, a pixel apart from the body
    let nub = 2.;
    let body = width - nub - 1.;
    let fill = fill_width(body, level);
    let nub_height = height * 0.4;
    div()
        .flex_none()
        .relative()
        .w(px(width))
        .h(px(height))
        .child(
            div()
                .absolute()
                .left_0()
                .top_0()
                .w(px(body))
                .h(px(height))
                .rounded(px(height * 0.22))
                // design: Gauge.qml's 1.5 pixel outline
                .border(px(1.5))
                .border_color(color),
        )
        .when(!charging, |el| {
            el.child(
                div()
                    .absolute()
                    // design: Gauge.qml's fill sits 3 pixels inside the body
                    .left(px(3.))
                    .top(px(3.))
                    .w(px(fill))
                    .h(px((height - 6.).max(0.)))
                    .rounded(px(1.5))
                    .bg(color),
            )
        })
        .when(charging, |el| {
            el.child(
                div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .w(px(body))
                    .h(px(height))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(symbol("bolt").size(height * 0.85).color(color)),
            )
        })
        .child(
            div()
                .absolute()
                .left(px(body + 1.))
                .top(px((height - nub_height) / 2.))
                .w(px(nub))
                .h(px(nub_height))
                .rounded(px(1.))
                .bg(color),
        )
}

/// How wide the fill is in a body `body` wide: its inside, 3 pixels in on
/// each side, to `level` percent.
pub(crate) fn fill_width(body: f32, level: f64) -> f32 {
    ((body - 6.) * level.min(100.) as f32 / 100.).max(0.)
}

/// A level as QML prints a number: `42`, or `42.5`.
pub(crate) fn percent(level: f64) -> String {
    format!("{level}%")
}

/// A component, not a view: nothing to register.
pub(crate) fn register(_reg: &mut Registry) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fill_follows_the_level() {
        // A size 26 gauge: 39 wide, a body of 36, 30 inside.
        assert_eq!(fill_width(36., 50.), 15.);
        assert_eq!(fill_width(36., 120.), 30.);
        assert_eq!(fill_width(36., -5.), 0.);
        assert_eq!(fill_width(4., 50.), 0.);
    }

    #[test]
    fn levels_print_like_qml() {
        assert_eq!(percent(42.), "42%");
        assert_eq!(percent(42.5), "42.5%");
    }
}
