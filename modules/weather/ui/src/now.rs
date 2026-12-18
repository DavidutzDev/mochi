//! `Now.qml`: the control center's small card, one column wide. The sky's
//! icon, the temperature, and the sky in words with the place. Without a
//! forecast, a line on why and the button that fixes it, like the wide card.

use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div};
use mochi_ui_kit::rolling_text::rolling_text;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, Slot, Value, ViewInit, payload};

use crate::MODULE;
use crate::missing::fix_button;
use crate::preview::{Frame, place};
use crate::state::Weather;

// design: Now.qml's sky icon
const SKY: f32 = 34.;

pub(crate) struct Now {
    weather: Weather,
    slot: Slot,
}

impl MochiView for Now {
    fn new(value: &Value, init: ViewInit, _window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {
            weather: payload(value),
            slot: init.slot,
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

impl Render for Now {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let w = &self.weather;
        let base = div()
            .size_full()
            .min_h(t.row_height)
            .flex()
            .items_center();
        let look = if w.current.is_some() {
            base.gap(t.space_medium)
                .child(symbol(w.icon()).size(SKY).color(t.accent))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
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
                )
        } else {
            // No place yet, or no forecast yet.
            base.child(
                t.text(w.why("No place set yet."))
                    .flex_1()
                    .min_w_0()
                    .mr(t.space_small)
                    .whitespace_normal()
                    .line_clamp(2)
                    .text_ellipsis()
                    .text_size(t.text_caption)
                    .text_color(t.muted),
            )
            .children(w.fix().map(|fix| fix_button("fix", fix, "Change")))
        };
        // design: a one column card, half the tour's wide one
        place(self.slot, Frame::Card(266., 96.), look.into_any_element(), t)
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Now>(MODULE, "Now");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::state::tests::tour;

    #[test]
    fn the_tour_payload_parses() {
        let weather: Weather = payload(&tour());
        assert_eq!(weather.icon(), "partly_cloudy_day");
        assert_eq!(weather.temperature(), "18°C");
    }

    #[test]
    fn hides_until_a_place_is_set_without_a_prompt() {
        let weather: Weather = payload(&json!({"configured": false, "prompt": false}));
        assert!(weather.hidden());
        assert_eq!(weather.why("No place set yet."), "No place set yet.");
    }
}
