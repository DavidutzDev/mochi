//! `AppIcon.qml`: an app's tray icon. A picture file, or a name from the
//! icon theme, or the tray symbol when neither is found. A helper, listed
//! in `COMPONENTS`, not a view of its own.
//!
//! Also the breathing the drawer bubble and a pin do while an app asks for
//! attention, which both QML files write out the same way.

use std::time::Duration;

use gpui::{App, IntoElement, ObjectFit, ParentElement as _, Styled as _, StyledImage as _, div, img, px};
use mochi_ui_kit::icons;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::thumbnail::thumbnail;
use mochi_ui_kit::{ActiveTheme as _, Registry, ease};

/// The icon `icon` names, `size` pixels square.
pub(crate) fn app_icon(icon: &str, size: f32, cx: &App) -> impl IntoElement + use<> {
    let t = cx.theme();
    let muted = t.muted;
    // The tray symbol, at 80% of the icon, when nothing loads.
    let fallback = move || {
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(symbol("tray").size(size * 0.8).color(muted))
            .into_any_element()
    };
    // Looked up at twice the size, as QML's `sourceSize`.
    let found = icons::path(icon, (size * 2.).round() as u32);
    div()
        .flex_none()
        .size(px(size))
        .child(match found {
            Some(path) => img(thumbnail(path, size * 2., size * 2.).contain())
                .size_full()
                .object_fit(ObjectFit::Contain)
                .with_fallback(fallback)
                .into_any_element(),
            None => fallback(),
        })
}

/// The opacity of something breathing `ms` into its loop: down to `low`
/// over `half`, then back up over `half`, easing in and out of each.
pub(crate) fn breath(ms: f64, half: Duration, low: f32) -> f32 {
    let half = half.as_secs_f64() * 1000.;
    if half <= 0. {
        return 1.;
    }
    let phase = ms.rem_euclid(half * 2.);
    let (t, down) = if phase < half {
        (phase / half, true)
    } else {
        ((phase - half) / half, false)
    };
    let eased = ease::in_out_sine(t as f32);
    if down {
        1. - (1. - low) * eased
    } else {
        low + (1. - low) * eased
    }
}

pub(crate) fn register(_reg: &mut Registry) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_breath_goes_down_and_back() {
        let half = Duration::from_millis(900);
        assert_eq!(breath(0., half, 0.4), 1.);
        assert!((breath(900., half, 0.4) - 0.4).abs() < 1e-5);
        assert!((breath(450., half, 0.4) - 0.7).abs() < 1e-5);
        assert!((breath(1800., half, 0.4) - 1.).abs() < 1e-5);
        assert_eq!(breath(500., Duration::ZERO, 0.4), 1.);
    }
}
