//! `Card.qml`: the control center's card. The sky now with its icon, the
//! temperature and the place, and the next hours in a strip on the right,
//! as many as fit. Until a place is set, it says so and opens the setting.

use gpui::{
    AnyElement, Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px,
};
use mochi_ui_kit::rolling_text::rolling_text;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, Slot, Theme, Value, ViewInit, payload};

use crate::MODULE;
use crate::measure::Room;
use crate::missing::fix_button;
use crate::preview::{Frame, place};
use crate::state::{Weather, degrees};

// design: Card.qml's hour columns are 44 pixels wide, and it shows 8 at most
const HOUR_WIDTH: f32 = 44.;
const MOST_HOURS: usize = 8;
// design: Card.qml's icons
const SKY: f32 = 34.;
const WAITING: f32 = 22.;
const HOUR_ICON: f32 = 16.;

pub(crate) struct Card {
    weather: Weather,
    slot: Slot,
    room: Room,
}

/// The column under the temperature: a third of the card, 120 to 200 wide.
fn text_width(width: f32) -> f32 {
    (width * 0.32).clamp(120., 200.)
}

/// How many hours fit beside the weather now.
fn shown_hours(width: f32, hours: usize, t: &Theme) -> usize {
    let now = SKY + f32::from(t.space_medium) + text_width(width);
    let room = ((width - now - f32::from(t.space_large)) / HOUR_WIDTH).floor();
    (room.max(0.) as usize).min(hours).min(MOST_HOURS)
}

impl MochiView for Card {
    fn new(value: &Value, init: ViewInit, _window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {
            weather: payload(value),
            slot: init.slot,
            room: Room::default(),
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.weather = payload(value);
        cx.notify();
    }

    fn hidden(&self) -> bool {
        self.weather.hidden()
    }
}

impl Card {
    /// No place yet, or no forecast yet: one line, and what to do about it.
    fn waiting(&self, t: &Theme) -> AnyElement {
        let w = &self.weather;
        let icon = if w.configured { "cloud" } else { "location_on" };
        div()
            .size_full()
            .flex()
            .items_center()
            .child(symbol(icon).size(WAITING).color(t.muted))
            .child(
                t.text(w.why("Set a place to see its weather here."))
                    .flex_1()
                    .min_w_0()
                    .ml(t.space_medium)
                    .mr(t.space_small)
                    .whitespace_normal()
                    .line_clamp(2)
                    .text_ellipsis()
                    .text_color(t.muted),
            )
            .children(
                w.fix()
                    .map(|fix| fix_button("fix", fix, "Change the place")),
            )
            .into_any_element()
    }

    fn now(&self, width: f32, t: &Theme) -> AnyElement {
        let w = &self.weather;
        let hours = shown_hours(width, w.hourly.len(), t);
        let strip = div().flex().flex_none().children(
            w.hourly.iter().take(hours).enumerate().map(|(index, hour)| {
                let label = if index == 0 {
                    "Now".to_owned()
                } else {
                    format!("{:02}:00", hour.hour)
                };
                div()
                    .w(px(HOUR_WIDTH))
                    .flex()
                    .flex_col()
                    .items_center()
                    // design: Card.qml's 1 pixel between the hour's lines
                    .gap(px(1.))
                    .child(t.text(label).text_size(t.text_caption).text_color(t.muted))
                    .child(symbol(hour.icon.clone()).size(HOUR_ICON).color(t.foreground))
                    .child(
                        t.text(degrees(hour.temperature))
                            .text_size(t.text_caption)
                            .font_weight(t.weight_label),
                    )
            }),
        );
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(t.space_medium)
                    .child(symbol(w.icon()).size(SKY).color(t.accent))
                    .child(
                        div()
                            .w(px(text_width(width)))
                            .flex()
                            .flex_col()
                            .child(
                                rolling_text("temperature", w.temperature())
                                    .size(f32::from(t.text_headline))
                                    .family(t.display_family.clone())
                                    .weight(t.weight_title),
                            )
                            .child(
                                t.text(w.sky_and_place())
                                    .w_full()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .text_size(t.text_caption)
                                    .text_color(t.muted),
                            ),
                    ),
            )
            .child(strip)
            .into_any_element()
    }
}

impl Render for Card {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let (width, _) = self.room.get();
        let look = if self.weather.current.is_some() {
            self.now(width, t)
        } else {
            self.waiting(t)
        };
        let card = div()
            .relative()
            .size_full()
            .min_h(t.row_height)
            .child(self.room.probe())
            .child(look)
            .into_any_element();
        // design: the tour shows the card at 548 by 96
        place(self.slot, Frame::Card(548., 96.), card, t)
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Card>(MODULE, "Card");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::tour;

    #[test]
    fn the_tour_payload_parses() {
        let weather: Weather = payload(&tour());
        assert!(weather.current.is_some());
        assert_eq!(weather.hourly.len(), 12);
    }

    #[test]
    fn as_many_hours_as_fit() {
        let t = Theme::default();
        // The tour's card: 548 wide, less the frame's insets.
        let width = 548. - 2. * f32::from(t.space_medium);
        let now = SKY + f32::from(t.space_medium) + text_width(width);
        let expected = ((width - now - f32::from(t.space_large)) / HOUR_WIDTH).floor() as usize;
        assert_eq!(shown_hours(width, 12, &t), expected.min(8));
        assert_eq!(shown_hours(width, 2, &t), 2);
        assert_eq!(shown_hours(100., 12, &t), 0);
        assert_eq!(shown_hours(2000., 12, &t), 8);
    }
}
