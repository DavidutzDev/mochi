//! `World.qml`: the time here, then in each zone of the `zones` setting, two
//! to a row, each with its city, its day next to this computer's, and how
//! far ahead or behind it is. Here is the inverted card, like the picked tab
//! in the navbar, so the others read against it. "Add a city" lays the
//! kit's ZonePicker over the cards: every zone the system has, with a
//! search, to add or take off with a click or Enter. The clock module
//! publishes the zones only while it's open. A tab of the clock panel and
//! the Clock page, not a view the daemon names.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _,
    Subscription, Task, Window, div,
};
use jiff::Zoned;
use jiff::civil::Date;
use mochi_ui_kit::button::{Tone, action_button, button};
use mochi_ui_kit::clock_time::{self, ClockTime};
use mochi_ui_kit::rolling_text::rolling_text;
use mochi_ui_kit::scroll::scroll_area;
use mochi_ui_kit::zone_picker::{ZonePicker, ZonePickerEvent};
use mochi_ui_kit::zones::{Titles, Zone};
use mochi_ui_kit::{ActiveTheme as _, DaemonExt as _, Value, payload};

use crate::state::Clock;

/// The most zones the clock module takes.
const MOST: usize = 8;

/// Common cities, west to east, listed before anything is typed so the
/// usual ones are a click away.
const CITIES: [&str; 34] = [
    "Pacific/Honolulu",
    "America/Los_Angeles",
    "America/Denver",
    "America/Chicago",
    "America/Mexico_City",
    "America/New_York",
    "America/Toronto",
    "America/Sao_Paulo",
    "America/Argentina/Buenos_Aires",
    "Europe/London",
    "Europe/Lisbon",
    "Africa/Lagos",
    "Europe/Paris",
    "Europe/Madrid",
    "Europe/Amsterdam",
    "Europe/Berlin",
    "Europe/Rome",
    "Europe/Stockholm",
    "Africa/Johannesburg",
    "Africa/Cairo",
    "Europe/Athens",
    "Europe/Istanbul",
    "Africa/Nairobi",
    "Europe/Moscow",
    "Asia/Dubai",
    "Asia/Kolkata",
    "Asia/Bangkok",
    "Asia/Singapore",
    "Asia/Hong_Kong",
    "Asia/Shanghai",
    "Asia/Seoul",
    "Asia/Tokyo",
    "Australia/Sydney",
    "Pacific/Auckland",
];

pub(crate) struct World {
    /// The clock module's state, for the zones' offsets.
    state: Value,
    clock: Clock,
    picker: Entity<ZonePicker>,
    /// The "Add a city" button, which takes the keyboard back from the list.
    add_city: FocusHandle,
    /// `ClockTime`'s five second timer.
    _tick: Task<()>,
    _picked: Subscription,
}

impl World {
    pub(crate) fn new(state: &Value, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let picker = cx.new(|cx| {
            let mut picker = ZonePicker::new(window, cx);
            picker.set_suggested(CITIES.iter().map(|&city| city.to_owned()).collect(), cx);
            picker.set_most(MOST, cx);
            picker.set_titles(
                Titles {
                    chosen: "On the World tab".into(),
                    suggested: "Common cities".into(),
                    all: "Every zone, west to east".into(),
                },
                cx,
            );
            picker
        });
        let picked = cx.subscribe_in(&picker, window, |this, _, event, window, cx| match event {
            ZonePickerEvent::Picked(zone) => {
                let action = if this.clock.world.contains(zone) {
                    "remove-zone"
                } else {
                    "add-zone"
                };
                cx.daemon().command("clock", action, [zone.clone()]);
            }
            ZonePickerEvent::Closed => this.close_picker(window, cx),
        });
        // Another tab, or the panel closing: the module stops publishing
        // the zones.
        cx.on_release(|this, cx| {
            if this.clock.picking {
                cx.daemon().command("clock", "zone-picker", ["off"]);
            }
        })
        .detach();
        let mut world = Self {
            state: Value::Null,
            clock: Clock::default(),
            picker,
            add_city: cx.focus_handle(),
            _tick: clock_time::tick(cx, false),
            _picked: picked,
        };
        world.update(state, window, cx);
        world
    }

    /// A new state from the panel; redraws only when it changed.
    pub(crate) fn update(&mut self, state: &Value, window: &mut Window, cx: &mut Context<Self>) {
        if self.state == *state {
            return;
        }
        let clock: Clock = payload(state);
        let opened = clock.picking && !self.clock.picking;
        let closed = !clock.picking && self.clock.picking;
        let searched = clock.picking && clock.zone_search != self.clock.zone_search;
        let zones: Option<Vec<Zone>> = state
            .get("timezones")
            .filter(|zones| !zones.is_null())
            .map(payload);
        let chosen = clock.world.clone();
        let search = clock.zone_search.clone();
        self.picker.update(cx, |picker, cx| {
            picker.set_zones(zones, cx);
            picker.set_chosen(chosen, cx);
            if opened || searched {
                picker.type_text(&search, cx);
            } else if closed {
                picker.clear(cx);
            }
        });
        if opened {
            self.picker
                .update(cx, |picker, cx| picker.focus_search(window, cx));
        }
        self.state = state.clone();
        self.clock = clock;
        cx.notify();
    }

    fn open_picker(&mut self, cx: &mut Context<Self>) {
        cx.daemon().command("clock", "zone-picker", ["on"]);
    }

    /// Back to the cards, the keyboard on the button that opened the list.
    fn close_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.daemon().command("clock", "zone-picker", ["off"]);
        window.focus(&self.add_city, cx);
    }
}

/// Days from `here`'s date to `there`'s: -1, 0 or 1.
fn days(here: &clock_time::Parts, there: &clock_time::Parts) -> i64 {
    let date = |parts: &clock_time::Parts| {
        Date::new(parts.year as i16, (parts.month + 1) as i8, parts.date as i8).ok()
    };
    match (date(here), date(there)) {
        (Some(ours), Some(theirs)) => (theirs - ours).get_days().into(),
        _ => 0,
    }
}

/// Hours and minutes ahead of here, like "+9 h" or "−4 h 30", from the
/// offsets in seconds.
fn ahead(local: i64, offset: Option<i64>) -> String {
    let difference = crate::time::js_round((offset.unwrap_or(local) - local) as f64 / 60.);
    if difference == 0 {
        return "Same time".into();
    }
    let hours = difference.abs() / 60;
    let minutes = difference.abs() % 60;
    let sign = if difference > 0 { "+" } else { "\u{2212}" };
    if minutes > 0 {
        format!("{sign}{hours} h {minutes}")
    } else {
        format!("{sign}{hours} h")
    }
}

fn day_word(days: i64) -> &'static str {
    if days > 0 {
        "Tomorrow"
    } else if days < 0 {
        "Yesterday"
    } else {
        "Today"
    }
}

/// The footer's count.
fn count(zones: usize) -> String {
    match zones {
        0 => "No time zones yet. Add a city, or any zone in the settings.".into(),
        1 => "1 time zone".into(),
        n => format!("{n} time zones"),
    }
}

impl World {
    fn card(&self, index: usize, zone: &str, now: &Zoned, cx: &mut Context<Self>) -> AnyElement {
        let t = cx.theme().clone();
        let twelve = self.clock.twelve();
        let home = zone.is_empty();
        let here = ClockTime::here().parts_at(now.timestamp());
        let there_clock = ClockTime::new(&self.state, zone);
        let there = there_clock.parts_at(now.timestamp());
        let days = days(&here, &there);
        let ink = if home { t.background } else { t.foreground };
        let faint = if home {
            t.background.opacity(0.7)
        } else {
            t.muted
        };
        let local = i64::from(now.offset().seconds());
        let subtitle = if home {
            here.date(true)
        } else if there_clock.unknown {
            "No such time zone".into()
        } else if !there_clock.known() {
            "Reading the time zone\u{2026}".into()
        } else {
            format!("{} · {}", day_word(days), ahead(local, there_clock.offset))
        };
        let title = if home {
            "Here".to_owned()
        } else {
            there_clock.city()
        };
        div()
            .flex_none()
            .w_full()
            .h(t.row_height * 2. - t.space_medium)
            .rounded(t.radius_surface)
            .bg(if home { t.foreground } else { t.surface })
            .px(t.space_large)
            .flex()
            .items_center()
            .gap(t.space_small)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        t.text(title)
                            .text_size(t.text_title)
                            .font_weight(t.weight_title)
                            .text_color(ink)
                            .overflow_hidden()
                            .text_ellipsis(),
                    )
                    .child(
                        // A day that isn't today here is what's easiest to
                        // get wrong.
                        t.text(subtitle)
                            .text_size(t.text_caption)
                            .text_color(if days != 0 { ink } else { faint })
                            .font_weight(if days != 0 {
                                t.weight_title
                            } else {
                                t.weight_body
                            })
                            .overflow_hidden()
                            .text_ellipsis(),
                    ),
            )
            .when(there_clock.known(), |el| {
                el.child(
                    div()
                        .flex_none()
                        .flex()
                        .items_baseline()
                        .gap(t.space_tiny)
                        .child(
                            rolling_text(("world-time", index), there.time(twelve, false))
                                .color(ink)
                                .family(t.display_family.clone())
                                .weight(t.weight_title)
                                .size(f32::from(t.text_display) * 0.75),
                        )
                        .when(twelve, |el| {
                            el.child(
                                t.text(there.half())
                                    .text_size(t.text_caption)
                                    .text_color(faint)
                                    .font_weight(t.weight_title),
                            )
                        }),
                )
            })
            .into_any_element()
    }

    fn cards(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = cx.theme().clone();
        let now = Zoned::now();
        // Here first, as an empty zone.
        let zones: Vec<String> = std::iter::once(String::new())
            .chain(self.clock.world.iter().cloned())
            .collect();
        let rows: Vec<AnyElement> = zones
            .chunks(2)
            .enumerate()
            .map(|(row, pair)| {
                let mut el = div().flex_none().w_full().flex().gap(t.space_medium);
                for (column, zone) in pair.iter().enumerate() {
                    let card = self.card(row * 2 + column, zone, &now, cx);
                    el = el.child(div().flex_1().min_w_0().child(card));
                }
                if pair.len() < 2 {
                    el = el.child(div().flex_1());
                }
                el.into_any_element()
            })
            .collect();
        let settings = action_button("world-change", window, cx)
            .text("Change the zones")
            .icon("edit")
            .tone(Tone::Ghost)
            .on_click(|_, _, cx| {
                cx.daemon()
                    .command("settings", "open", ["config.module.clock.zones"]);
            });
        let add = button("world-add")
            .focusable(self.add_city.clone())
            .text("Add a city")
            .icon("add")
            .on_click(cx.listener(|this, _, _, cx| this.open_picker(cx)));
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(t.space_medium)
            .child(
                scroll_area("world-cards")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .content(move |el| el.gap(t.space_medium))
                    .children(rows),
            )
            .child(
                div()
                    .flex_none()
                    .w_full()
                    .h(t.control_height)
                    .flex()
                    .items_center()
                    .gap(t.space_medium)
                    .child(
                        t.text(count(self.clock.world.len()))
                            .flex_1()
                            .min_w_0()
                            .text_size(t.text_caption)
                            .text_color(t.muted)
                            .overflow_hidden()
                            .text_ellipsis(),
                    )
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap(t.space_small)
                            .child(settings)
                            .child(add),
                    ),
            )
            .into_any_element()
    }

    /// Every zone, over the cards. Escape or Done goes back to them.
    fn picker(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = cx.theme().clone();
        let zones = self.clock.world.len();
        let full = zones >= MOST;
        let hint = if full {
            format!("The World tab is full, with {MOST} zones. Take one off to add another.")
        } else {
            format!("A click or Enter adds a zone or takes it off. {zones} of {MOST}.")
        };
        div()
            .id("world-picker")
            .size_full()
            .rounded(t.radius_surface)
            .bg(t.surface)
            .p(t.space_large)
            .pb(t.space_medium)
            .flex()
            .flex_col()
            .gap(t.space_medium)
            // Clicks stay here.
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex_none()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(t.space_large)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                t.text("Add a city")
                                    .text_size(t.text_title)
                                    .font_weight(t.weight_title),
                            )
                            .child(
                                // At the limit it says so plainly, in the
                                // text's own color.
                                t.text(hint)
                                    .text_size(t.text_caption)
                                    .text_color(if full { t.foreground } else { t.muted })
                                    .font_weight(if full { t.weight_title } else { t.weight_body })
                                    .overflow_hidden()
                                    .text_ellipsis(),
                            ),
                    )
                    .child(
                        action_button("world-done", window, cx)
                            .text("Done")
                            .icon("check")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.close_picker(window, cx);
                            })),
                    ),
            )
            .child(div().flex_1().min_h_0().w_full().child(self.picker.clone()))
            .into_any_element()
    }
}

impl Render for World {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.clock.picking {
            self.picker(window, cx)
        } else {
            self.cards(window, cx)
        }
    }
}

/// A helper component, not a view the daemon names: nothing to register.
pub(crate) fn register(_reg: &mut mochi_ui_kit::Registry) {}

#[cfg(test)]
mod tests {
    use mochi_ui_kit::clock_time::Parts;

    use super::*;

    #[test]
    fn ahead_as_world_qml_writes_it() {
        assert_eq!(ahead(3600, Some(3600)), "Same time");
        assert_eq!(ahead(3600, None), "Same time");
        assert_eq!(ahead(3600, Some(36_000)), "+9 h");
        assert_eq!(ahead(3600, Some(-12_600)), "\u{2212}4 h 30");
        assert_eq!(ahead(0, Some(19_800)), "+5 h 30");
    }

    #[test]
    fn days_across_midnight() {
        let at = |date, month, year| Parts {
            date,
            month,
            year,
            ..Parts::default()
        };
        assert_eq!(days(&at(18, 11, 2026), &at(19, 11, 2026)), 1);
        assert_eq!(days(&at(1, 0, 2027), &at(31, 11, 2026)), -1);
        assert_eq!(days(&at(18, 11, 2026), &at(18, 11, 2026)), 0);
        assert_eq!(day_word(1), "Tomorrow");
        assert_eq!(day_word(-1), "Yesterday");
        assert_eq!(day_word(0), "Today");
    }

    #[test]
    fn the_footer_counts_the_zones() {
        assert_eq!(
            count(0),
            "No time zones yet. Add a city, or any zone in the settings."
        );
        assert_eq!(count(1), "1 time zone");
        assert_eq!(count(3), "3 time zones");
    }
}
