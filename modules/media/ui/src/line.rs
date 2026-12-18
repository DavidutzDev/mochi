//! `Line.qml`: the progress line, as the media settings draw it: wavy while
//! the track plays unless `wavy` is off, in the text's color or the accent.
//! The settings come in the payload's `line`; a payload without it, like the
//! tour's, gets the defaults.

use gpui::{App, ElementId};
use mochi_ui_kit::wavy::{WavyProgress, wavy_progress};
use mochi_ui_kit::{ActiveTheme as _, Theme};

use crate::position::Track;

/// Whether the line may wave for this track; the theme's `waves` still
/// decides too.
fn wavy(track: &Track) -> bool {
    track.line.wavy.unwrap_or(true)
}

/// Whether the line waves, so its owner runs a ticker for the drift:
/// QML's `amplitude > 0`, while seen and motion isn't reduced.
pub(crate) fn ticks(track: &Track, shown: bool, t: &Theme) -> bool {
    track.playing() && wavy(track) && t.waves && shown && !t.reduced_motion
}

/// The line at `value`, from 0 to 1, drifting with the owner's ticker `now`.
pub(crate) fn line(
    id: impl Into<ElementId>,
    track: &Track,
    value: f64,
    now: f64,
    cx: &App,
) -> WavyProgress {
    let t = cx.theme();
    let fill = if track.line.color.as_deref() == Some("accent") {
        t.accent
    } else {
        t.foreground
    };
    wavy_progress(id, value as f32)
        .playing(track.playing())
        .wavy(wavy(track))
        .fill(fill)
        .now(now)
}

// Line.qml is a helper component: nothing to register.
pub(crate) fn register(_reg: &mut mochi_ui_kit::Registry) {}
