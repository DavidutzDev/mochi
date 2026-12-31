//! Choices one looks at rather than reads: a theme in its own colors, and
//! the shapes the island takes, drawn on a small screen.

use gpui::{
    AnyElement, Div, Hsla, IntoElement, ParentElement as _, Styled as _, div,
    prelude::FluentBuilder as _, px, relative,
};
use mochi_ui_kit::Theme;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::theme::parse_color;

use super::model::Choice;

/// A theme's card.
pub(super) const THEME_SIZE: (f32, f32) = (152., 72.);
/// A shape's screen.
pub(super) const SHAPE_SIZE: (f32, f32) = (204., 84.);

// The pictures are drawn at about half of what they show, so their sizes
// are their own and not the theme's.

/// A bubble, and the island's height with it.
const BUBBLE: f32 = 14.;
/// The island, and the notch, which hangs a little lower.
const ISLAND: f32 = 56.;
const NOTCH: f32 = 18.;
/// Between the island and its bubbles, and above them.
const APART: f32 = 5.;
/// A card or a window, and how round it is.
const CARD: f32 = 20.;
const WINDOW: f32 = 48.;
const ROUND: f32 = 6.;
/// A line of text, thicker in a theme's card.
const LINE: f32 = 3.;
const THEME_LINE: f32 = 5.;

/// The island and a bubble on a scrap of desktop, in a theme's `colors`:
/// its background, cards, accent and text. The wallpaper's theme has none
/// before it's picked.
pub(super) fn theme(choice: &Choice, t: &Theme) -> Div {
    let color = |index: usize| {
        choice
            .colors
            .get(index)
            .and_then(|color| parse_color(color))
            .map(Hsla::from)
    };
    let (Some(background), Some(surface), Some(accent), Some(text)) =
        (color(0), color(1), color(2), color(3))
    else {
        return div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(t.raised)
            .child(symbol("wallpaper").size(26.).color(t.foreground));
    };
    let line = |width: f32, color: Hsla| {
        div()
            .w(px(width))
            .h(px(THEME_LINE))
            .rounded_full()
            .bg(color)
    };
    div()
        .size_full()
        .flex()
        .flex_col()
        .justify_center()
        .gap(t.space_small)
        .px(t.space_medium)
        .bg(background.opacity(1.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(ROUND))
                .child(div().size(px(BUBBLE)).rounded_full().bg(accent))
                .child(line(44., text)),
        )
        .child(
            div()
                .w_full()
                .h(px(CARD))
                .px(t.space_small)
                .rounded(px(ROUND))
                .bg(surface)
                .flex()
                .items_center()
                .child(line(56., text.opacity(0.6)))
                .child(div().flex_1())
                .child(line(16., accent)),
        )
}

/// The top of a screen with the island in the shape `value` names, a few
/// bubbles beside it and a window below.
pub(super) fn shape(value: &str, t: &Theme) -> Div {
    let ink = t.background.opacity(1.);
    let content = |width: f32| {
        div()
            .w(px(width))
            .h(px(LINE))
            .rounded_full()
            .bg(t.foreground.opacity(0.8))
    };
    let island = |el: Div| {
        el.w(px(ISLAND))
            .h(px(BUBBLE))
            .flex()
            .items_center()
            .justify_center()
            .bg(ink)
            .child(content(18.))
    };
    let bubble = || {
        div()
            .size(px(BUBBLE))
            .rounded_full()
            .bg(ink)
            .flex()
            .items_center()
            .justify_center()
            .child(content(5.))
    };
    let window = div()
        .absolute()
        .left(relative(0.14))
        .right(relative(0.14))
        .bottom_0()
        .h(px(WINDOW))
        .rounded_t(px(ROUND))
        .bg(t.surface);
    let top = match value {
        "bar" => div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(px(BUBBLE))
            // The picture's own corners: nothing clips to them.
            .rounded_t(t.radius_field)
            .bg(ink)
            .flex()
            .items_center()
            .justify_center()
            .gap(t.space_small)
            .child(content(5.))
            .child(content(18.))
            .child(content(5.)),
        "notch" => div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .gap(px(APART))
            .child(div().pt(px(APART)).child(bubble()))
            .child(island(div()).h(px(NOTCH)).rounded_b(px(NOTCH / 2.)))
            .child(div().pt(px(APART)).child(bubble())),
        _ => div()
            .absolute()
            .top(px(APART))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .gap(px(APART))
            .child(bubble())
            .child(island(div()).rounded_full())
            .child(bubble()),
    };
    div()
        .relative()
        .size_full()
        .overflow_hidden()
        .bg(t.highlight)
        .child(window)
        .child(top)
}

/// A picture to pick, with its name under it, ringed when it's the one.
pub(super) fn card(
    picture: Div,
    label: &str,
    size: (f32, f32),
    picked: bool,
    t: &Theme,
) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(t.space_tiny)
        .w(px(size.0))
        .child(
            div()
                .relative()
                .w(px(size.0))
                .h(px(size.1))
                .rounded(t.radius_field)
                .overflow_hidden()
                .child(picture.rounded(t.radius_field))
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(t.radius_field)
                        .when(picked, |el| el.border_2().border_color(t.accent))
                        .when(!picked, |el| el.border_1().border_color(t.raised)),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(t.space_tiny)
                // Not only the ring's color says which one it is.
                .when(picked, |el| {
                    el.child(symbol("check").size(14.).color(t.foreground))
                })
                .child(
                    t.text(label.to_owned())
                        .text_size(t.text_caption)
                        .font_weight(if picked {
                            t.weight_title
                        } else {
                            t.weight_body
                        }),
                ),
        )
        .into_any_element()
}
