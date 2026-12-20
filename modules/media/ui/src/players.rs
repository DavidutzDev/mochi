//! `Players.qml`: the player's name, between arrows that switch to the other
//! players when several have a track. The one picked stays shown until it
//! stops.

use gpui::{App, Hsla, IntoElement, ParentElement as _, Pixels, Styled as _, div, px};
use mochi_ui_kit::button::icon_button;
use mochi_ui_kit::small::look::Turn;
use mochi_ui_kit::{ActiveTheme as _, DaemonExt as _};

use crate::MODULE;
use crate::position::Track;

// design: Players.qml's arrows are 12 pixel icons, 2 pixels from the name
const ARROW: f32 = 12.;
const GAP: f32 = 2.;

/// The name in `size` and `color`, with arrows when several players have
/// a track. It shrinks to its parent, eliding the name.
pub(crate) fn players(
    track: &Track,
    size: Pixels,
    color: Hsla,
    cx: &App,
) -> impl IntoElement + use<> {
    let t = cx.theme();
    let several = track.several();
    let name = t
        .text(track.player().to_owned())
        .min_w_0()
        .truncate()
        .text_size(size)
        .text_color(color);
    if !several {
        return div().flex().min_w_0().max_w_full().child(name);
    }
    let arrow = |id: &'static str, turn: Turn, action: &'static str| {
        icon_button(id, "chevron")
            .size(ARROW)
            .turn(turn)
            .on_click(move |_, _, cx| cx.daemon().command(MODULE, action, [] as [&str; 0]))
    };
    div()
        .flex()
        .items_center()
        .min_w_0()
        .max_w_full()
        .gap(px(GAP))
        .child(arrow("previous-player", Turn::Half, "previous-player"))
        .child(name)
        .child(arrow("next-player", Turn::None, "next-player"))
}

// Players.qml is a helper component: nothing to register.
pub(crate) fn register(_reg: &mut mochi_ui_kit::Registry) {}
