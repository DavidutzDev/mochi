//! `TodayWeather.qml`: today's weather, from the weather module's state:
//! the sky and the temperature now with the place, the details, the next
//! hours and the next days. Without a forecast it says why, with the button
//! that fixes it: turn the module on, set a place, change one Open-Meteo
//! doesn't know, or try again after a failure. A helper component of Today.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, IntoElement, ParentElement as _, SharedString, Styled as _, Window, div, px,
    relative,
};
use mochi_ui_kit::button::action_button;
use mochi_ui_kit::clock_time::day_name;
use mochi_ui_kit::rolling_text::rolling_text;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{ActiveTheme as _, DaemonExt as _};

use crate::state::{Current, Weather};
use crate::time::{self, js_round};

/// What the button under a missing forecast does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fix {
    None,
    Enable,
    Set,
    Change,
    Retry,
}

fn fix(weather: Option<&Weather>, on: bool) -> Fix {
    if !on {
        return Fix::Enable;
    }
    let Some(weather) = weather else {
        return Fix::None;
    };
    if !weather.configured {
        return Fix::Set;
    }
    if weather.loading || weather.error.is_none() {
        return Fix::None;
    }
    if weather.next.is_none() {
        Fix::Change
    } else {
        Fix::Retry
    }
}

/// Why there's no forecast.
fn reason(weather: Option<&Weather>, on: bool) -> String {
    if !on {
        return "The weather module is off. Turn it on for the forecast here.".into();
    }
    match weather {
        None => "Fetching the weather\u{2026}".into(),
        Some(weather) if weather.loading => "Fetching the weather\u{2026}".into(),
        Some(weather) if !weather.configured => "Set a place to see its weather here.".into(),
        Some(weather) => weather
            .error
            .clone()
            .unwrap_or_else(|| "No forecast yet.".into()),
    }
}

fn degrees(value: f64) -> String {
    format!("{}°", js_round(value))
}

/// The card, filling its parent. `weather` is the weather module's state,
/// `on` whether the module runs.
pub(crate) fn today_weather(
    weather: Option<&Weather>,
    on: bool,
    twelve: bool,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let t = cx.theme().clone();
    let card = div()
        .relative()
        .size_full()
        .rounded(t.radius_surface)
        .bg(t.surface);
    let current = weather.and_then(|weather| weather.current.as_ref());
    match (weather, current) {
        (Some(weather), Some(current)) => card
            .child(forecast(weather, current, twelve, window, cx))
            .into_any_element(),
        _ => card
            .flex()
            .items_center()
            .justify_center()
            .child(missing(weather, on, window, cx))
            .into_any_element(),
    }
}

/// No forecast: why, and what to do about it.
fn missing(weather: Option<&Weather>, on: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let configured = weather.is_some_and(|weather| weather.configured);
    let icon = if !on {
        "cloud_off"
    } else if configured {
        "cloud"
    } else {
        "location_on"
    };
    let fix = fix(weather, on);
    let (label, button_icon) = match fix {
        Fix::Enable => ("Open the weather settings", "settings"),
        Fix::Set => ("Set a place", "edit"),
        Fix::Change => ("Change the place", "edit"),
        Fix::Retry => ("Try again", "refresh"),
        Fix::None => ("", "edit"),
    };
    div()
        .w_full()
        .px(t.space_huge)
        .flex()
        .flex_col()
        .items_center()
        .gap(t.space_medium)
        // design: TodayWeather.qml's 28 pixel cloud
        .child(symbol(icon).size(28.).color(t.muted))
        .child(
            t.text(reason(weather, on))
                .w_full()
                .text_center()
                .whitespace_normal()
                .line_clamp(3)
                .text_color(t.muted),
        )
        .when(fix != Fix::None, |el| {
            el.child(
                action_button("weather-fix", window, cx)
                    .text(label)
                    .icon(button_icon)
                    .on_click(move |_, _, cx| {
                        let daemon = cx.daemon();
                        match fix {
                            Fix::Retry => {
                                daemon.command("weather", "refresh", Vec::<String>::new())
                            }
                            Fix::Enable => daemon.command("settings", "open", ["weather"]),
                            _ => {
                                daemon.command("settings", "open", ["config.module.weather.place"])
                            }
                        }
                    }),
            )
        })
        .into_any_element()
}

/// Spread over the card's height, the days at the bottom.
fn forecast(
    weather: &Weather,
    current: &Current,
    twelve: bool,
    _window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let t = cx.theme().clone();
    let units = weather.unit.clone().unwrap_or_default();
    let unit = units.temperature.unwrap_or_else(|| "°".into());
    let speed = units.speed.unwrap_or_else(|| "km/h".into());
    let hours: Vec<_> = weather.hourly.iter().take(8).collect();
    let days: Vec<_> = weather.daily.iter().take(5).collect();
    let caption = |text: SharedString| t.text(text).text_size(t.text_caption);

    // The sky and the temperature now, and where.
    let range = days
        .first()
        .map(|today| format!(" · {} / {}", degrees(today.min), degrees(today.max)))
        .unwrap_or_default();
    let now = div()
        .w_full()
        .flex()
        .items_start()
        .justify_between()
        .gap(t.space_medium)
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(t.space_medium)
                .child(
                    // design: TodayWeather.qml's 40 pixel sky
                    symbol(current.icon.clone().unwrap_or_else(|| "cloud".into()))
                        .size(40.)
                        .color(t.foreground),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            rolling_text(
                                "weather-now",
                                format!("{}{unit}", js_round(current.temperature)),
                            )
                            .size(f32::from(t.text_headline))
                            .family(t.display_family.clone())
                            .weight(t.weight_title),
                        )
                        .child(
                            caption(format!("{}{range}", current.text).into()).text_color(t.muted),
                        ),
                ),
        )
        .child(
            caption(
                weather
                    .place
                    .as_ref()
                    .map(|place| place.name.clone())
                    .unwrap_or_default()
                    .into(),
            )
            .min_w_0()
            .overflow_hidden()
            .text_ellipsis()
            .text_color(t.muted)
            .font_weight(t.weight_label),
        );

    // The details, as chips.
    let details = [
        (
            "thermostat",
            format!("Feels {}", degrees(current.feels_like)),
        ),
        (
            "humidity_percentage",
            format!("{}%", js_round(current.humidity)),
        ),
        ("air", format!("{} {speed}", js_round(current.wind_speed))),
        (
            "wb_sunny",
            format!("UV {}", js_round(current.uv_index.unwrap_or(0.))),
        ),
    ];
    let details = div()
        .w_full()
        .flex()
        .flex_wrap()
        .gap(t.space_small)
        .children(details.into_iter().map(|(icon, text)| {
            div()
                .flex_none()
                // design: TodayWeather.qml's 24 pixel chips
                .h(px(24.))
                .px(t.space_medium)
                .rounded(t.radius_control)
                .bg(t.raised)
                .flex()
                .items_center()
                .gap(t.space_tiny)
                // design: TodayWeather.qml's 14 pixel chip icons
                .child(symbol(icon).size(14.).color(t.muted))
                .child(caption(text.into()))
        }));

    // The next hours, from the one that runs.
    let count = hours.len().max(1) as f32;
    let hours_row =
        div()
            .w_full()
            .flex()
            .children(hours.iter().enumerate().map(|(index, hour)| {
                let first = index == 0;
                let label = if first {
                    "Now".to_owned()
                } else {
                    time::hour(hour.hour, twelve)
                };
                // The running hour has the temperature now.
                let temperature = if first {
                    current.temperature
                } else {
                    hour.temperature
                };
                div()
                    .w(relative(1. / count))
                    .flex_none()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(2.)) // design: TodayWeather.qml's spacing
                    .child(
                        caption(label.into())
                            .text_color(if first { t.foreground } else { t.muted })
                            .font_weight(if first { t.weight_title } else { t.weight_body }),
                    )
                    // design: TodayWeather.qml's 18 pixel icons
                    .child(symbol(hour.icon.clone()).size(18.).color(t.foreground))
                    .child(caption(degrees(temperature).into()).font_weight(t.weight_label))
            }));

    // The next days, each with its sky, its low and its high.
    let count = days.len().max(1) as f32;
    let days_row = div()
        .w_full()
        .flex()
        .children(days.iter().enumerate().map(|(index, day)| {
            let label = if index == 0 {
                "Today"
            } else {
                day_name(day.weekday, true)
            };
            div()
                .w(relative(1. / count))
                .flex_none()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(2.)) // design: TodayWeather.qml's spacing
                .child(caption(label.into()).text_color(t.muted))
                // design: TodayWeather.qml's 18 pixel icons
                .child(symbol(day.icon.clone()).size(18.).color(t.foreground))
                .child(
                    div()
                        .flex()
                        .gap(t.space_tiny)
                        .child(caption(degrees(day.min).into()).text_color(t.muted))
                        .child(caption(degrees(day.max).into()).font_weight(t.weight_label)),
                )
        }));

    div()
        .absolute()
        .inset_0()
        .p(t.space_large)
        .flex()
        .flex_col()
        .justify_between()
        .gap(t.space_small)
        .child(now)
        .child(details)
        .child(hours_row)
        .child(div().w_full().h(px(1.)).flex_none().bg(t.raised))
        .child(days_row)
        .into_any_element()
}

/// A helper component, not a view the daemon names: nothing to register.
pub(crate) fn register(_reg: &mut mochi_ui_kit::Registry) {}

#[cfg(test)]
mod tests {
    use mochi_ui_kit::payload;
    use serde_json::json;

    use super::*;
    use crate::state::tests::tour_weather;

    #[test]
    fn the_button_fixes_what_is_missing() {
        assert_eq!(fix(None, false), Fix::Enable);
        assert_eq!(fix(None, true), Fix::None);
        let weather: Weather = payload(&tour_weather());
        assert_eq!(fix(Some(&weather), true), Fix::None);
        let unset: Weather = payload(&json!({ "configured": false }));
        assert_eq!(fix(Some(&unset), true), Fix::Set);
        let unknown: Weather = payload(&json!({ "configured": true, "error": "No such place" }));
        assert_eq!(fix(Some(&unknown), true), Fix::Change);
        assert_eq!(reason(Some(&unknown), true), "No such place");
        let failed: Weather =
            payload(&json!({ "configured": true, "error": "Offline", "next": 1_800_000_000 }));
        assert_eq!(fix(Some(&failed), true), Fix::Retry);
        assert_eq!(reason(None, true), "Fetching the weather\u{2026}");
    }

    #[test]
    fn degrees_round_as_javascript() {
        assert_eq!(degrees(18.4), "18°");
        assert_eq!(degrees(18.5), "19°");
        assert_eq!(degrees(-2.5), "-2°");
    }
}
