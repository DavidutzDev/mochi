//! `Page.qml`: the control center's Weather page. A header with the place,
//! how old the forecast is while it's stale, and buttons to fetch it again
//! and change the place. Under it, the weather now beside the next 7 days,
//! then the next 24 hours as a curve. The weather now is the sky in a cookie
//! and the temperature, with what it feels like, the humidity, the wind, the
//! UV index, and today's sunrise and sunset under them. The days and the
//! hours are the widget's forecast and hours looks. Without a forecast, it
//! says why, with the button that fixes it.

use gpui::{
    AnyElement, Context, IntoElement, ParentElement as _, Render, Styled as _, Task, Window, div,
    px,
};
use mochi_ui_kit::button::icon_button;
use mochi_ui_kit::edge_light::edge_light;
use mochi_ui_kit::rolling_text::rolling_text;
use mochi_ui_kit::shapes::{ShapeKind, expressive_shape};
use mochi_ui_kit::small::panel_header;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{
    ActiveTheme as _, Daemon, DaemonExt as _, MochiView, Registry, Slot, Theme, Ticker, Value,
    ViewInit, payload,
};

use crate::MODULE;
use crate::age::{age, minutely};
use crate::forecast::forecast;
use crate::hours::hours;
use crate::measure::Room;
use crate::missing::missing;
use crate::preview::{Frame, place};
use crate::state::{Weather, compass, degrees, exposure, js_round, now_seconds};

// design: Page.qml's cookie, its icons, and the waiting pane's height
const COOKIE: f32 = 76.;
const SKY: f32 = 38.;
const WAITING: f32 = 34.;
const WAITING_HEIGHT: f32 = 120.;
const MISSING_WIDTH: f32 = 420.;
const MISSING_ROOM: f32 = 96.;
const FACT_ICON: f32 = 18.;
const CURVE: f32 = 150.;

pub(crate) struct Page {
    weather: Weather,
    slot: Slot,
    ticker: Ticker,
    /// The waiting pane's content, the 7 days' and the hours'.
    waiting: Room,
    days: Room,
    hours: Room,
    _minute: Task<()>,
}

/// A detail under the weather now.
#[derive(Debug, PartialEq)]
pub(crate) struct Fact {
    pub icon: &'static str,
    pub label: &'static str,
    pub value: String,
    pub note: String,
}

/// The details, each left out while the forecast has no value for it.
pub(crate) fn facts(w: &Weather) -> Vec<Fact> {
    let fact = |icon, label, value: String, note: &str| Fact {
        icon,
        label,
        value,
        note: note.to_owned(),
    };
    let mut list = Vec::new();
    let Some(now) = &w.current else {
        return list;
    };
    if let Some(feels_like) = now.feels_like {
        list.push(fact("thermostat", "Feels like", degrees(feels_like), ""));
    }
    if let Some(humidity) = now.humidity {
        let value = format!("{}%", js_round(humidity));
        list.push(fact("humidity_percentage", "Humidity", value, ""));
    }
    if let Some(speed) = now.wind_speed {
        let value = format!("{} {}", js_round(speed), w.speed());
        let note = now
            .wind_direction
            .map(|direction| format!("from {}", compass(direction)))
            .unwrap_or_default();
        list.push(fact("air", "Wind", value, &note));
    }
    if let Some(uv) = now.uv_index {
        let value = format!("{}", js_round(uv));
        list.push(fact("light_mode", "UV index", value, exposure(uv)));
    }
    if let Some(sunrise) = w.today().and_then(|today| today.sunrise) {
        list.push(fact("wb_twilight", "Sunrise", w.clock(sunrise), ""));
    }
    if let Some(sunset) = w.today().and_then(|today| today.sunset) {
        list.push(fact("bedtime", "Sunset", w.clock(sunset), ""));
    }
    list
}

/// A surface with an icon and a title at the top, like a card on the home,
/// or without them when the title is empty; `content` fills the rest.
fn pane(
    id: &'static str,
    icon: &'static str,
    title: &'static str,
    working: bool,
    ticks: f64,
    content: impl IntoElement,
    t: &Theme,
) -> gpui::Div {
    let inset = t.space_medium;
    // A heading's height with the space under it, as the home's cards have.
    let heading = f32::from(t.text_caption) + 2. * f32::from(t.space_small);
    let row = f32::from(t.text_caption) + f32::from(t.space_tiny);
    div()
        .relative()
        .flex()
        .flex_col()
        .rounded(t.radius_surface)
        .bg(t.surface)
        .overflow_hidden()
        .p(inset)
        .child(
            edge_light(id)
                .radius(f32::from(t.radius_surface))
                .working(working)
                .now(ticks),
        )
        .when(!title.is_empty(), |pane| {
            pane.child(
                div()
                    .flex_none()
                    .h(px(row))
                    .mb(px(heading - row))
                    .flex()
                    .items_center()
                    .gap(t.space_tiny)
                    .child(symbol(icon).size(f32::from(t.text_body)).color(t.muted))
                    .child(
                        t.text(title)
                            .text_size(t.text_caption)
                            .font_weight(t.weight_label)
                            .text_color(t.muted),
                    ),
            )
        })
        .child(content)
}

impl MochiView for Page {
    fn new(value: &Value, init: ViewInit, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        Daemon::watch_session(cx);
        Self {
            weather: payload(value),
            slot: init.slot,
            ticker: Ticker::new(),
            waiting: Room::default(),
            days: Room::default(),
            hours: Room::default(),
            _minute: minutely(cx),
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.weather = payload(value);
        cx.notify();
    }
}

impl Page {
    fn header(&self, settings: bool, t: &Theme, window: &Window) -> AnyElement {
        let w = &self.weather;
        let title = match &w.place {
            None => "Weather".to_owned(),
            Some(place) => [place.name.as_deref(), place.country.as_deref()]
                .into_iter()
                .flatten()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(", "),
        };
        let now = now_seconds();
        panel_header("header", title)
            .icon("location_on")
            .when(w.stale(now) && w.current.is_some(), |header| {
                header.child(age(w, now, f32::from(t.text_caption), None, t, window))
            })
            .when(w.configured, |header| {
                header.child(
                    icon_button("refresh", "refresh")
                        .disabled(w.loading)
                        .on_click(|_, _, cx| {
                            cx.daemon().command::<&str>("weather", "refresh", []);
                        }),
                )
            })
            .when(settings, |header| {
                header.child(icon_button("place", "edit_location_alt").on_click(|_, _, cx| {
                    cx.daemon()
                        .command("settings", "open", ["config.module.weather.place"]);
                }))
            })
            .into_any_element()
    }

    /// No place yet, or no forecast yet: the place's pin, or a cloud, in a
    /// quiet cookie, and why, with the button that fixes it.
    fn waiting(&self, ticks: f64, t: &Theme) -> AnyElement {
        let w = &self.weather;
        let (width, _) = self.waiting.get();
        let spacing = f32::from(t.space_large);
        let icon = if w.configured { "cloud" } else { "location_on" };
        let content = div()
            .relative()
            .flex_1()
            .flex()
            .items_center()
            .gap(px(spacing))
            .child(self.waiting.probe())
            .child(
                expressive_shape(ShapeKind::Cookie)
                    .size(COOKIE)
                    .color(t.raised)
                    .child(symbol(icon).size(WAITING).color(t.muted)),
            )
            .child(
                div()
                    .w(px((width - COOKIE - spacing).clamp(0., MISSING_WIDTH)))
                    .child(missing(w, MISSING_ROOM, t)),
            );
        pane("waiting", "", "", w.loading, ticks, content, t)
            .w_full()
            .h(px(WAITING_HEIGHT))
            .into_any_element()
    }

    fn now(&self, ticks: f64, t: &Theme) -> AnyElement {
        let w = &self.weather;
        let range = w
            .today()
            .map(|today| format!("Today {} to {}", degrees(today.min), degrees(today.max)));
        let sky = div()
            .flex()
            .items_center()
            .gap(t.space_large)
            .child(
                expressive_shape(ShapeKind::Cookie)
                    .size(COOKIE)
                    .color(t.accent)
                    .child(
                        symbol(w.icon())
                            .size(SKY)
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
                        rolling_text("temperature", w.temperature())
                            .size(f32::from(t.text_display))
                            .family(t.display_family.clone())
                            .weight(t.weight_title),
                    )
                    .child(
                        t.text(w.sky())
                            .w_full()
                            .overflow_hidden()
                            .text_ellipsis()
                            .font_weight(t.weight_label),
                    )
                    .children(range.map(|range| {
                        t.text(range)
                            .w_full()
                            .overflow_hidden()
                            .text_ellipsis()
                            .text_size(t.text_caption)
                            .text_color(t.muted)
                    })),
            );
        let facts = facts(w);
        let rows = facts.chunks(3).map(|row| {
            let cells = row.iter().map(|fact| {
                div()
                    .flex_1()
                    .flex_basis(px(0.))
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(t.space_small)
                    .child(symbol(fact.icon).size(FACT_ICON).color(t.muted))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                t.text(fact.label)
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .text_size(t.text_caption)
                                    .text_color(t.muted),
                            )
                            // The value, and a word on it, like the wind's
                            // direction.
                            .child(
                                div()
                                    .flex()
                                    .items_baseline()
                                    .gap(t.space_tiny)
                                    .min_w_0()
                                    .child(
                                        t.text(fact.value.clone())
                                            .flex_none()
                                            .overflow_hidden()
                                            .text_ellipsis()
                                            .font_weight(t.weight_label),
                                    )
                                    .when(!fact.note.is_empty(), |el| {
                                        el.child(
                                            t.text(fact.note.clone())
                                                .flex_1()
                                                .min_w_0()
                                                .overflow_hidden()
                                                .text_ellipsis()
                                                .text_size(t.text_caption)
                                                .text_color(t.muted),
                                        )
                                    }),
                            ),
                    )
                    .into_any_element()
            });
            // Short rows keep their cells a third wide.
            let blanks = (0..3 - row.len()).map(|_| {
                div()
                    .flex_1()
                    .flex_basis(px(0.))
                    .into_any_element()
            });
            div()
                .flex()
                .gap(t.space_small)
                .children(cells)
                .children(blanks)
        });
        let content = div()
            .flex()
            .flex_col()
            .child(sky)
            .child(
                div()
                    .mt(t.space_large)
                    .flex()
                    .flex_col()
                    .gap(t.space_medium)
                    .children(rows),
            );
        pane(
            "now",
            "partly_cloudy_day",
            "Now",
            w.loading,
            ticks,
            content,
            t,
        )
        .flex_1()
        .flex_basis(px(0.))
        .min_w_0()
        .into_any_element()
    }
}

impl Render for Page {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = cx.daemon().has_module("settings");
        self.ticker.set_running(self.weather.loading, cx);
        let ticks = self.ticker.now(cx);
        let t = cx.theme();
        let w = &self.weather;
        let mut column = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(t.space_medium)
            .child(self.header(settings, t, window));
        if w.current.is_none() {
            column = column.child(self.waiting(ticks, t));
        } else {
            let days = div()
                .relative()
                .flex_1()
                .child(self.days.probe())
                .child(
                    // Out of the flow, so the days never make the pane taller.
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .child(forecast(w, self.days.get(), false, t, window)),
                );
            let curve = div()
                .relative()
                .h(px(CURVE))
                .child(self.hours.probe())
                // design: Page.qml draws the next 24 hours
                .child(hours(w, self.hours.get(), 24, false, t, window));
            column = column
                .child(
                    div()
                        .w_full()
                        .flex()
                        .gap(t.space_medium)
                        .child(self.now(ticks, t))
                        .child(
                            pane("days", "calendar_month", "7 days", false, ticks, days, t)
                                .flex_1()
                                .flex_basis(px(0.))
                                .min_w_0(),
                        ),
                )
                .child(pane(
                    "hours",
                    "schedule",
                    "Next 24 hours",
                    false,
                    ticks,
                    curve,
                    t,
                ));
        }
        // design: the tour shows the page at 828 by 470
        place(
            self.slot,
            Frame::Page(828., 470.),
            column.into_any_element(),
            t,
        )
    }
}

use gpui::prelude::FluentBuilder as _;

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Page>(MODULE, "Page");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::state::tests::tour;

    #[test]
    fn the_tour_payload_has_every_detail() {
        let weather: Weather = payload(&tour());
        let facts = facts(&weather);
        let shown: Vec<(&str, &str, &str)> = facts
            .iter()
            .map(|f| (f.label, f.value.as_str(), f.note.as_str()))
            .collect();
        assert_eq!(
            shown,
            [
                ("Feels like", "17°", ""),
                ("Humidity", "64%", ""),
                ("Wind", "14 km/h", "from NW"),
                ("UV index", "3", "Moderate"),
                ("Sunrise", "07:48", ""),
                ("Sunset", "19:12", ""),
            ]
        );
    }

    #[test]
    fn missing_values_leave_their_detail_out() {
        let weather: Weather = payload(&json!({
            "current": {"temperature": 3, "wind_speed": 5},
            "unit": {"speed": "mph"},
        }));
        let facts = facts(&weather);
        assert_eq!(facts.len(), 1);
        assert_eq!(facts[0].value, "5 mph");
        assert_eq!(facts[0].note, "");
    }
}
