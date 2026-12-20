//! `Missing.qml`: what every look of the widget shows without a forecast:
//! why, in a line or three, and the button that fixes it, which sets the
//! place, changes one Open-Meteo doesn't know, or tries again after a
//! failure. A helper component, not a view.

use gpui::{AnyElement, IntoElement, ParentElement as _, Styled as _, div};
use mochi_ui_kit::button::button;
use mochi_ui_kit::theme::LINE_HEIGHT;
use mochi_ui_kit::{Registry, Theme};

use crate::state::{Fix, Weather};

// design: Button.qml's implicitHeight
pub(crate) const BUTTON_HEIGHT: f32 = 30.;

/// The fix's button, with the wide looks' words.
pub(crate) fn fix_button(id: &'static str, fix: Fix, change: &'static str) -> AnyElement {
    let text = match fix {
        Fix::Set => "Set a place",
        Fix::Change => change,
        Fix::Retry => "Try again",
    };
    button(id)
        .text(text)
        .icon(fix.icon())
        .on_click(move |_, _, cx| fix.send(cx))
        .into_any_element()
}

/// The lines the reason may take in `room` pixels of height, as many as fit
/// over the button, from one to three; three when `room` isn't known.
pub(crate) fn lines(room: f32, button: bool, t: &Theme) -> usize {
    if room <= 0. {
        return 3;
    }
    let spacing = f32::from(t.space_small);
    let left = room - if button { BUTTON_HEIGHT + spacing } else { 0. };
    let line = f32::from(t.text_body) * LINE_HEIGHT;
    (left / line).floor().clamp(1., 3.) as usize
}

/// The reason and the button, as wide as the parent.
pub(crate) fn missing(weather: &Weather, room: f32, t: &Theme) -> AnyElement {
    let fix = weather.fix();
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(t.space_small)
        .child(
            t.text(weather.why("Set a place to see its weather here."))
                .w_full()
                .whitespace_normal()
                .line_clamp(lines(room, fix.is_some(), t))
                .text_ellipsis()
                .text_color(t.muted),
        )
        .children(fix.map(|fix| {
            div()
                .flex()
                .child(fix_button("missing-fix", fix, "Change the place"))
        }))
        .into_any_element()
}

pub(crate) fn register(_reg: &mut Registry) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reason_takes_the_lines_that_fit() {
        let t = Theme::default();
        assert_eq!(lines(0., true, &t), 3);
        // A widget 96 high: 96 - 30 - 8 = 58 over 13 * 1.21 lines.
        let line = f32::from(t.text_body) * LINE_HEIGHT;
        let expected = ((96. - 30. - f32::from(t.space_small)) / line).floor().clamp(1., 3.);
        assert_eq!(lines(96., true, &t), expected as usize);
        assert_eq!(lines(20., true, &t), 1);
        assert_eq!(lines(1000., false, &t), 3);
    }
}
