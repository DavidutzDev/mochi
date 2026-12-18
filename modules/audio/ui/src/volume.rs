//! `Volume.qml`: one volume in the mixer. An icon that mutes on click, the
//! name, a slider and the percent. `symbol` is a built-in icon, `app_icon`
//! an icon theme name for apps, which falls back to `symbol` when the theme
//! lacks it, and to a note without one. With `choose`, clicking the name
//! picks another device or opens an app's streams. With `route_icon`, a
//! button with that icon at the end opens the app's outputs. `level` is the
//! meter's, from 0 to 1 on the scale of 100%; below 0, none.
//!
//! A helper component of the mixer, not a view the daemon names: its stem
//! is in `COMPONENTS`.

use std::path::PathBuf;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Context, ElementId, InteractiveElement as _, IntoElement, ObjectFit,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _,
    StyledImage as _, Window, div, img, px, transparent_black,
};
use mochi_ui_kit::button::{Tone, icon_button};
use mochi_ui_kit::icons;
use mochi_ui_kit::rolling_text::rolling_text;
use mochi_ui_kit::slider::slider;
use mochi_ui_kit::small::look::{self, child_id, hovered, track_hover, tween};
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{ActiveTheme as _, DaemonExt as _};

use crate::mixer::{Action, Mixer};

// design: Volume.qml is 52 pixels tall, its mute button 40
pub(crate) const ROW_HEIGHT: f32 = 52.;
const BUTTON: f32 = 40.;
// design: Volume.qml's heading is 20 pixels tall
const HEADING: f32 = 20.;
// design: Volume.qml's slider is 6 thick, in a 16 pixel item
const THICKNESS: f32 = 6.;
const SLIDER_HEIGHT: f32 = 16.;
// design: IconButton size 14 is 28 pixels round
const ROUTE_BUTTON: f32 = 28.;

/// What one `Volume` shows.
#[derive(Debug, Clone, Default)]
pub(crate) struct VolumeRow {
    /// The element id, unique in the mixer.
    pub key: SharedString,
    /// What `volume` and `mute` name: `output`, an app, `recording:<app>`.
    pub target: String,
    pub title: String,
    pub subtitle: String,
    pub symbol: String,
    pub muted_symbol: String,
    pub app_icon: String,
    pub volume: f64,
    pub muted: bool,
    pub max_volume: f64,
    pub choose: Option<Action>,
    pub choosing: bool,
    pub route_icon: String,
    pub route: Option<Action>,
    pub routing: bool,
    pub level: f32,
    /// At 60% opacity, for an app that's paused.
    pub dimmed: bool,
}

/// The icon file for an app's `icon`: a file path, or a theme icon.
fn picture(app_icon: &str) -> Option<PathBuf> {
    // design: Volume.qml's sourceSize, 52 pixels
    icons::path(app_icon, 52)
}

/// The percent shown: the dragged value while the slider is held.
pub(crate) fn shown_percent(volume: f64, max_volume: f64, held: Option<f32>) -> i64 {
    match held {
        Some(value) => (f64::from(value) * max_volume).round() as i64,
        None => volume.round() as i64,
    }
}

/// Where a mixer's slider sits, from 0 to 1.
pub(crate) fn fraction(volume: f64, max_volume: f64) -> f32 {
    if max_volume <= 0. {
        return 0.;
    }
    (volume / max_volume) as f32
}

/// The slider's meter, on the slider's scale; below 0, none.
pub(crate) fn meter(level: f32, max_volume: f64) -> f32 {
    if level < 0. || max_volume <= 0. {
        -1.
    } else {
        level * 100. / max_volume as f32
    }
}

pub(crate) fn volume(
    row: VolumeRow,
    held: Option<f32>,
    window: &mut Window,
    cx: &mut Context<Mixer>,
) -> AnyElement {
    let t = cx.theme().clone();
    let this = cx.entity();
    let id = ElementId::Name(row.key.clone());
    let percent = shown_percent(row.volume, row.max_volume, held);

    // The mute button: a ghost round button with the symbol, or the app's
    // picture with a small muted mark.
    let hover = hovered(&child_id(&id, "mute"), window, cx);
    let fill = tween(
        child_id(&id, "mute-fill"),
        if *hover.read(cx) {
            t.raised
        } else {
            transparent_black()
        },
        t.fast,
        look::linear,
        window,
        cx,
    );
    let faded = if row.muted { 0.35 } else { 1. };
    let content: AnyElement = if row.app_icon.is_empty() {
        let name = if row.muted {
            &row.muted_symbol
        } else {
            &row.symbol
        };
        symbol(name.clone())
            .size(20.)
            .color(t.foreground)
            .into_any_element()
    } else {
        let fallback = if row.symbol.is_empty() {
            "music".to_owned()
        } else {
            row.symbol.clone()
        };
        let face: AnyElement = match picture(&row.app_icon) {
            Some(path) => img(path)
                // design: Volume.qml's 26 pixel picture
                .size(px(26.))
                .object_fit(ObjectFit::Contain)
                .opacity(faded)
                .into_any_element(),
            None => div()
                .opacity(faded)
                .child(symbol(fallback).size(20.).color(t.muted))
                .into_any_element(),
        };
        let mark = if row.muted_symbol.is_empty() {
            "volume-muted".to_owned()
        } else {
            row.muted_symbol.clone()
        };
        div()
            .relative()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(face)
            .when(row.muted, |d| {
                d.child(
                    div()
                        .absolute()
                        .right_0()
                        .bottom_0()
                        .child(symbol(mark).size(14.).color(t.foreground)),
                )
            })
            .into_any_element()
    };
    let mute = {
        let target = row.target.clone();
        div()
            .id("mute")
            .absolute()
            .left_0()
            .top(px((ROW_HEIGHT - BUTTON) / 2.))
            .size(px(BUTTON))
            .rounded_full()
            .bg(fill)
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .on_hover(track_hover(&hover))
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                cx.daemon().command("audio", "mute", [target.as_str()]);
            })
            .child(content)
    };

    let left = BUTTON + f32::from(t.space_small);
    let has_route = !row.route_icon.is_empty();

    // The name, the chevron and the subtitle; a click chooses.
    let heading = div()
        .id("heading")
        .absolute()
        .left(px(left))
        .right(px(if has_route { ROUTE_BUTTON + 4. } else { 0. }))
        .top(t.space_tiny)
        .h(px(HEADING))
        .flex()
        .items_center()
        .child(
            t.text(row.title.clone())
                .flex_shrink_1()
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .font_weight(t.weight_title),
        )
        .when(row.choose.is_some(), |d| {
            d.child(
                div().flex_none().ml(t.space_tiny).child(
                    symbol(if row.choosing {
                        "expand_less"
                    } else {
                        "expand_more"
                    })
                    .size(12.)
                    .color(t.muted),
                ),
            )
        })
        .when(!row.subtitle.is_empty(), |d| {
            d.child(
                t.text(row.subtitle.clone())
                    .flex_1()
                    .min_w_0()
                    .ml(t.space_small)
                    .overflow_hidden()
                    .text_ellipsis()
                    .text_size(t.text_caption)
                    .text_color(t.muted),
            )
        })
        .when_some(row.choose.clone(), |d, action| {
            d.cursor_pointer()
                .on_click(cx.listener(move |mixer, _, _, cx| {
                    cx.stop_propagation();
                    mixer.act(&action, cx);
                }))
        });

    let route = row.route.clone().filter(|_| has_route).map(|action| {
        div()
            .absolute()
            .right_0()
            .top(t.space_tiny + px(HEADING / 2. - ROUTE_BUTTON / 2.))
            .child(
                icon_button("route", row.route_icon.clone())
                    .size(14.)
                    .tone(if row.routing {
                        Tone::Neutral
                    } else {
                        Tone::Ghost
                    })
                    .on_click(cx.listener(move |mixer, _, _, cx| mixer.act(&action, cx))),
            )
    });

    // Above 100%, louder than the device's normal level, in the accent
    // color, as in the OSD.
    let fill = if row.muted {
        t.muted
    } else if percent > 100 {
        t.accent
    } else {
        t.foreground
    };
    let value = fraction(row.volume, row.max_volume);
    let max = row.max_volume;
    let bar = {
        let moved = {
            let this = this.clone();
            let target = row.target.clone();
            move |v: f32, _: &mut Window, cx: &mut gpui::App| {
                this.update(cx, |mixer, cx| mixer.moved(&target, v, cx));
            }
        };
        let released = {
            let this = this.clone();
            let target = row.target.clone();
            move |v: f32, _: &mut Window, cx: &mut gpui::App| {
                this.update(cx, |mixer, cx| mixer.released(&target, v, cx));
            }
        };
        div()
            .relative()
            .flex_1()
            .min_w_0()
            .h(px(SLIDER_HEIGHT))
            .child(
                slider("slider", value)
                    .thickness(THICKNESS)
                    .fill(fill)
                    // A double click puts it back to 100%.
                    .reset(fraction(100., max))
                    .level(meter(row.level, max))
                    .w_full()
                    .on_moved(moved)
                    .on_released(released),
            )
            .when(max > 100., |d| {
                // Where 100% is, when the slider goes further.
                d.child(
                    div()
                        .absolute()
                        .left(gpui::relative(fraction(100., max)))
                        // design: a 2 pixel mark, 4 past the track each side
                        .ml(px(-1.))
                        .top(px((SLIDER_HEIGHT - THICKNESS - 8.) / 2.))
                        .w(px(2.))
                        .h(px(THICKNESS + 8.))
                        .rounded(px(1.))
                        .bg(t.muted),
                )
            })
    };
    // As wide as "100%", so the slider keeps its length.
    let number = div()
        .relative()
        .flex_none()
        .child(
            t.text("100%")
                .text_size(t.text_caption)
                .text_color(transparent_black()),
        )
        .child(
            div().absolute().right_0().top_0().child(
                rolling_text("percent", format!("{percent}%"))
                    .color(t.muted)
                    .size(f32::from(t.text_caption)),
            ),
        );
    let bottom = div()
        .absolute()
        .left(px(left))
        .right_0()
        .bottom(t.space_tiny)
        .h(px(SLIDER_HEIGHT))
        .flex()
        .items_center()
        .gap(t.space_small)
        .child(bar)
        .child(number);

    div()
        .id(id)
        .relative()
        .flex_none()
        .w_full()
        .h(px(ROW_HEIGHT))
        .when(row.dimmed, |d| d.opacity(0.6))
        .child(mute)
        .child(heading)
        .children(route)
        .child(bottom)
        .into_any_element()
}

/// A component, not a view: nothing to register.
pub(crate) fn register(_reg: &mut mochi_ui_kit::Registry) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_percent_follows_the_drag() {
        assert_eq!(shown_percent(62., 150., None), 62);
        assert_eq!(shown_percent(62., 150., Some(0.8)), 120);
        assert_eq!(shown_percent(62., 100., Some(0.)), 0);
    }

    #[test]
    fn the_meter_is_on_the_slider_scale() {
        assert_eq!(meter(-1., 150.), -1.);
        assert_eq!(meter(0.5, 100.), 0.5);
        assert!((meter(0.6, 150.) - 0.4).abs() < 1e-6);
        assert!((fraction(75., 150.) - 0.5).abs() < 1e-6);
    }
}
