//! `Widget.qml`: the desktop widget's looks of the weather now. `current`:
//! the sky as a large icon, the temperature beside it, and the sky in words
//! with the place and today's low and high under it. `icon`: the sky's icon
//! in a cookie, the temperature big beside it over the sky in words.
//! Everything grows with the widget. Until a place is set, they say so. The
//! forecast and the hours have views of their own.
//!
//! The payload is the module's state. The look comes from a `variant` field
//! beside it, which the desktop host adds (see the U6 request).

use gpui::{
    AnyElement, Context, IntoElement, ParentElement as _, Render, Styled as _, Task, Window, div,
    px,
};
use mochi_ui_kit::rolling_text::rolling_text;
use mochi_ui_kit::shapes::{ShapeKind, expressive_shape};
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, Slot, Theme, Value, ViewInit, payload};
use serde::Deserialize;

use crate::MODULE;
use crate::age::{age, minutely};
use crate::measure::Room;
use crate::missing::missing;
use crate::preview::{Frame, place};
use crate::state::{Weather, js_round, now_seconds};

/// What the desktop gives a widget beside the module's state.
#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Placed {
    variant: String,
}

pub(crate) struct Widget {
    weather: Weather,
    cookie: bool,
    slot: Slot,
    room: Room,
    _minute: Task<()>,
}

/// The icon's and the temperature's size: follows the height, and the
/// width so they fit side by side.
fn big(width: f32, height: f32) -> f32 {
    (height * 0.45).min(width / 5.).max(18.)
}

impl MochiView for Widget {
    fn new(value: &Value, init: ViewInit, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let placed: Placed = payload(value);
        Self {
            weather: payload(value),
            cookie: placed.variant == "icon",
            slot: init.slot,
            room: Room::default(),
            _minute: minutely(cx),
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        let placed: Placed = payload(value);
        self.weather = payload(value);
        self.cookie = placed.variant == "icon";
        cx.notify();
    }
}

impl Widget {
    fn current(&self, width: f32, height: f32, t: &Theme, window: &Window) -> AnyElement {
        let w = &self.weather;
        let big = big(width, height);
        let now = now_seconds();
        let stale = w.stale(now);
        let spacing = big * 0.3;
        let icon = big * 1.4;
        let small = f32::from(t.text_caption).max(big * 0.3);
        let column = (width - icon - spacing).max(0.);
        let range = w.today().map(|today| {
            format!(
                "{}° to {}°",
                js_round(today.min),
                js_round(today.max)
            )
        });
        let line = [w.place_name().map(str::to_owned), range]
            .into_iter()
            .flatten()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        let tall = height >= 60.;
        div()
            .w_full()
            .flex()
            .items_center()
            .gap(px(spacing))
            .child(symbol(w.icon()).size(icon).color(t.accent))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        rolling_text("temperature", w.temperature())
                            .size(big)
                            .family(t.display_family.clone())
                            .weight(t.weight_title),
                    )
                    .child(
                        t.text(w.sky())
                            .w_full()
                            .overflow_hidden()
                            .text_ellipsis()
                            .text_size(px(f32::from(t.text_body).max(big * 0.36)))
                            .font_weight(t.weight_label),
                    )
                    .when(tall && !stale, |column| {
                        column.child(
                            t.text(line)
                                .w_full()
                                .overflow_hidden()
                                .text_ellipsis()
                                .text_size(px(small))
                                .text_color(t.muted),
                        )
                    })
                    .when(tall && stale, |el| {
                        el.child(age(w, now, small, Some(column), t, window))
                    }),
            )
            .into_any_element()
    }

    /// The icon look: the cookie as high as the widget, up to a third of
    /// its width, and the temperature at about half the cookie.
    fn icon(&self, width: f32, height: f32, t: &Theme, window: &Window) -> AnyElement {
        let w = &self.weather;
        let side = height.min(width * 0.36);
        let spacing = f32::from(t.space_medium).max(side * 0.16);
        let column = (width - side - spacing).max(0.);
        let now = now_seconds();
        let stale = w.stale(now);
        let temperature = format!(
            "{}°",
            js_round(w.current.as_ref().and_then(|c| c.temperature).unwrap_or(0.))
        );
        div()
            .w_full()
            .flex()
            .items_center()
            .gap(px(spacing))
            .child(
                expressive_shape(ShapeKind::Cookie)
                    .size(side)
                    .color(t.accent)
                    .child(
                        symbol(w.icon())
                            .size((side * 0.5).round())
                            .color(t.on_accent)
                            .filled(true),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        rolling_text("temperature", temperature)
                            .size((side * 0.46).min(column / 2.6).max(18.))
                            .family(t.display_family.clone())
                            .weight(t.weight_title),
                    )
                    .child(
                        t.text(w.sky())
                            .w_full()
                            .overflow_hidden()
                            .text_ellipsis()
                            .text_size(px(f32::from(t.text_body).max(side * 0.16)))
                            .font_weight(t.weight_label),
                    )
                    .when(stale && height >= 72., |el| {
                        let pixel = f32::from(t.text_caption).max(side * 0.12);
                        el.child(age(w, now, pixel, Some(column), t, window))
                    }),
            )
            .into_any_element()
    }
}

impl Render for Widget {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let (width, height) = self.room.get();
        let look = match (&self.weather.current, self.cookie) {
            (None, _) => missing(&self.weather, height, t),
            (Some(_), false) => self.current(width, height, t, window),
            (Some(_), true) => self.icon(width, height, t, window),
        };
        let widget = div()
            .relative()
            .size_full()
            .flex()
            .items_center()
            .child(self.room.probe())
            .child(look)
            .into_any_element();
        // design: Widget.qml's implicit size
        place(self.slot, Frame::Bare(256., 96.), widget, t)
    }
}

use gpui::prelude::FluentBuilder as _;

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Widget>(MODULE, "Widget");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::state::tests::tour;

    #[test]
    fn the_tour_payload_parses() {
        let mut value = tour();
        value["variant"] = json!("icon");
        let placed: Placed = payload(&value);
        assert_eq!(placed.variant, "icon");
        let weather: Weather = payload(&value);
        assert_eq!(weather.temperature(), "18°C");
        let plain: Placed = payload(&tour());
        assert_eq!(plain.variant, "");
    }

    #[test]
    fn the_sizes_follow_the_widget() {
        assert_eq!(big(256., 96.), 96. * 0.45);
        assert_eq!(big(100., 96.), 20.);
        assert_eq!(big(40., 20.), 18.);
    }
}
