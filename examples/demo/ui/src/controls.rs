//! `Controls.qml`: every built-in control, for trying them and checking a
//! theme. The state lives here; nothing is sent anywhere.

use std::time::Instant;

use gpui::{
    App, Context, Entity, IntoElement, ParentElement as _, Render, Styled as _, Task, Window, div,
    px,
};
use mochi_ui_kit::button::{Tone, button, icon_button};
use mochi_ui_kit::clock_time::{self, ClockTime, pad};
use mochi_ui_kit::edge_light::edge_light;
use mochi_ui_kit::list_row::list_row;
use mochi_ui_kit::rolling_text::rolling_text;
use mochi_ui_kit::scroll::scroll_area;
use mochi_ui_kit::segmented::{SegmentOption, segmented};
use mochi_ui_kit::shapes::{ShapeKind, expressive_shape};
use mochi_ui_kit::slider::{slider, slider_row};
use mochi_ui_kit::small::{badge, panel_header, progress_bar, section_label};
use mochi_ui_kit::stacked_time::stacked_time;
use mochi_ui_kit::switch::{switch, switch_row};
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::ticker::Ticker;
use mochi_ui_kit::tile::tile;
use mochi_ui_kit::wavy::{wavy_progress, wavy_ring};
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, Value, ViewInit};

use crate::MODULE;

/// The shapes `ExpressiveShape` draws, each with its date.
const SHAPES: [&str; 9] = [
    "circle", "pentagon", "cookie", "clover", "burst", "hexagon", "octagon", "squircle", "pill",
];

pub(crate) struct Controls {
    wifi: bool,
    bluetooth: bool,
    airplane: bool,
    volume: f32,
    brightness: f32,
    profile: String,
    selected: usize,
    playing: bool,
    position: f32,
    /// The edge light's rectangle: sweeping while work runs.
    working: bool,
    flashed_at: Option<Instant>,
    /// Counts from when the view opened, as `lit.seconds`.
    started: Instant,
    /// Redraws every second for the clock and the counter.
    _clock: Task<()>,
    /// The wave's and the edge light's time, running only while either shows
    /// motion.
    ticker: Ticker,
}

/// A handler that changes the view's state and redraws it.
fn edit<T: 'static>(
    this: &Entity<Controls>,
    f: impl Fn(&mut Controls, T) + 'static,
) -> impl Fn(T, &mut Window, &mut App) + 'static {
    let this = this.clone();
    move |value, _, cx| {
        this.update(cx, |state, cx| {
            f(state, value);
            cx.notify();
        });
    }
}

/// `m:ss`, as the stopwatch shows it.
fn stopwatch(seconds: u64) -> String {
    format!("{}:{}", seconds / 60, pad((seconds % 60) as u32))
}

impl MochiView for Controls {
    fn new(_value: &Value, _init: ViewInit, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            wifi: true,
            bluetooth: false,
            airplane: false,
            volume: 0.6,
            brightness: 0.35,
            profile: "balanced".into(),
            selected: 0,
            playing: true,
            position: 0.3,
            working: false,
            flashed_at: None,
            started: Instant::now(),
            _clock: clock_time::tick(cx, true),
            ticker: Ticker::new(),
        }
    }

    fn set_payload(&mut self, _value: &Value, _window: &mut Window, _cx: &mut Context<Self>) {}
}

impl Render for Controls {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let flashing = self
            .flashed_at
            .is_some_and(|at| at.elapsed().as_millis() < 1500);
        self.ticker
            .set_running(self.playing || self.working || flashing, cx);
        let ticks = self.ticker.now(cx);
        let this = cx.entity();
        let t = cx.theme();
        let now = ClockTime::here().parts();
        let seconds = self.started.elapsed().as_secs();

        let tiles = div()
            .flex()
            .gap(t.space_small)
            .child(
                tile("wifi", "wifi", "Wi-Fi")
                    .horizontal()
                    .subtitle(if self.wifi { "Home network" } else { "Off" })
                    .checked(self.wifi)
                    .flex_1()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.wifi = !this.wifi;
                        cx.notify();
                    })),
            )
            .child(
                tile("bluetooth", "bluetooth", "Bluetooth")
                    .horizontal()
                    .subtitle(if self.bluetooth { "Earbuds" } else { "Off" })
                    .checked(self.bluetooth)
                    .flex_1()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.bluetooth = !this.bluetooth;
                        cx.notify();
                    })),
            );

        let sliders = div()
            .flex()
            .flex_col()
            .gap(t.space_medium)
            .child(
                slider("volume", self.volume)
                    .icon("volume")
                    .w_full()
                    .on_moved(edit(&this, |s, v| s.volume = v)),
            )
            .child(
                slider("brightness", self.brightness)
                    .icon("moon")
                    .w_full()
                    .on_moved(edit(&this, |s, v| s.brightness = v)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(t.space_medium)
                    .child(
                        slider("thin", self.volume)
                            .thickness(4.)
                            .flex_1()
                            .on_moved(edit(&this, |s, v| s.volume = v)),
                    )
                    .child(
                        progress_bar("progress", self.brightness)
                            .fill(t.accent)
                            // design: Controls.qml's 120 pixel progress bar
                            .w(px(120.)),
                    )
                    .child(
                        switch("airplane", self.airplane)
                            .on_toggle(edit(&this, |s, v| s.airplane = v)),
                    ),
            );

        let accents = div()
            .flex()
            .flex_col()
            .gap(t.space_medium)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(t.space_medium)
                    .child(
                        icon_button("play", if self.playing { "pause" } else { "play" })
                            .size(20.)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.playing = !this.playing;
                                cx.notify();
                            })),
                    )
                    .child(
                        div().flex_1().child(
                            wavy_progress("seek", self.position)
                                .playing(self.playing)
                                .now(ticks)
                                .on_moved(edit(&this, |s, v| s.position = v)),
                        ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(t.space_medium)
                    .child(
                        // design: Controls.qml's 64 pixel wide clock
                        div().flex_none().w(px(64.)).h(t.tile_height).child(
                            stacked_time("stacked", pad(now.hours), pad(now.minutes))
                                .date(format!(
                                    "{} {} {}",
                                    clock_time::day_name(now.day, true),
                                    now.date,
                                    clock_time::month_name(now.month, true)
                                ))
                                .size(64., f32::from(t.tile_height)),
                        ),
                    )
                    .child(
                        wavy_ring("ring-wavy", self.brightness).size(64.).child(
                            t.text(format!("{}%", (self.brightness * 100.).round() as i32))
                                .text_size(t.text_caption)
                                .font_weight(t.weight_label),
                        ),
                    )
                    .child(
                        wavy_ring("ring-plain", self.volume)
                            .size(64.)
                            .wavy(false)
                            .color(t.foreground)
                            .child(symbol("volume").size(18.).color(t.muted)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap(t.space_medium)
                    .children(SHAPES.iter().map(|name| {
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(t.space_tiny)
                            .child(
                                expressive_shape(ShapeKind::parse(name)).size(40.).child(
                                    t.text(now.date.to_string())
                                        .text_color(t.on_accent)
                                        .font_weight(t.weight_title),
                                ),
                            )
                            .child(t.text(*name).text_size(t.text_caption).text_color(t.muted))
                    })),
            );

        let choices = segmented(
            "profile",
            vec![
                SegmentOption::new("power-saver", "Saver").icon("leaf"),
                SegmentOption::new("balanced", "Balanced").icon("scale"),
                SegmentOption::new("performance", "Performance").icon("bolt"),
            ],
            self.profile.clone(),
        )
        .w_full()
        .flex_none()
        .on_pick({
            let this = this.clone();
            move |value, _, cx| {
                this.update(cx, |s, cx| {
                    s.profile = value.to_owned();
                    cx.notify();
                });
            }
        });

        let devices = [
            ("headset", "Earbuds", "Connected \u{b7} 80%"),
            ("speakers", "Speakers", "Not connected"),
        ];
        let rows =
            div()
                .flex()
                .flex_col()
                .gap(t.space_tiny)
                .children(
                    devices
                        .iter()
                        .enumerate()
                        .map(|(index, (icon, title, sub))| {
                            list_row(("device", index))
                                .icon(*icon)
                                .title(*title)
                                .subtitle(*sub)
                                .selected(self.selected == index)
                                .marker(true)
                                .w_full()
                                .trailing(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(t.space_tiny)
                                        .child(badge(3, cx))
                                        .child(
                                            icon_button(("chevron", index), "chevron").size(14.),
                                        ),
                                )
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.selected = index;
                                    cx.notify();
                                }))
                        }),
                );

        let buttons = div()
            .flex()
            .gap(t.space_small)
            .child(button("neutral").text("Neutral"))
            .child(
                button("accent")
                    .text("Accent")
                    .icon("check")
                    .tone(Tone::Accent),
            )
            .child(
                button("danger")
                    .text("Danger")
                    .icon("power")
                    .tone(Tone::Danger),
            )
            .child(button("ghost").text("Ghost").tone(Tone::Ghost))
            .child(button("plus").icon("plus"))
            .child(icon_button("play-small", "play").size(22.))
            .child(button("disabled").text("Disabled").disabled(true));

        let header = panel_header("header", "Panel header")
            .on_back(|_, _, _| {})
            .child(icon_button("search", "search"))
            .child(icon_button("edit", "edit"));

        let switches = switch_row("switch-row", "Switch row", self.wifi)
            .icon("wifi")
            .subtitle(if self.wifi { "On" } else { "Off" })
            .on_toggle(edit(&this, |s, v| s.wifi = v));

        let slider_rows = slider_row("slider-row", "volume", self.volume)
            .reset(1.)
            .on_moved(edit(&this, |s, v| s.volume = v))
            .on_open(|_, _, _| {});

        let lit = div()
            .relative()
            .flex_none()
            .w_full()
            .h(t.tile_height)
            .rounded(t.radius_surface)
            .bg(t.surface)
            .flex()
            .items_center()
            .justify_center()
            .gap(t.space_large)
            .child(
                edge_light("lit")
                    .radius(f32::from(t.radius_surface))
                    .working(self.working)
                    .now(ticks)
                    .flashed_at(self.flashed_at),
            )
            .child(
                rolling_text("seconds", stopwatch(seconds))
                    .size(f32::from(t.text_headline))
                    .weight(t.weight_title),
            )
            .child(
                button("work")
                    .text(if self.working { "Done" } else { "Work" })
                    .on_click(cx.listener(|this, _, _, cx| {
                        if this.working {
                            this.flashed_at = Some(Instant::now());
                        }
                        this.working = !this.working;
                        cx.notify();
                    })),
            );

        let faded = scroll_area("faded")
            .w_full()
            .h(t.row_height * 3.)
            .children((0..12usize).map(|index| {
                list_row(("faded", index))
                    .flat(true)
                    .icon("music")
                    .title(format!("Row {}", index + 1))
                    .w_full()
            }));

        // Taller than the island can be, so it scrolls.
        scroll_area("controls")
            // design: Controls.qml is 640 pixels wide
            .w(px(640.))
            .h(t.surface_height)
            .content({
                let pad = t.space_large;
                let gap = t.space_medium;
                move |content| content.p(pad).flex().flex_col().gap(gap)
            })
            .child(div().flex_none().child(section_label("Tiles", cx)))
            .child(tiles.flex_none())
            .child(div().flex_none().child(section_label("Sliders", cx)))
            .child(sliders.flex_none())
            .child(div().flex_none().child(section_label("Accents", cx)))
            .child(accents.flex_none())
            .child(div().flex_none().child(section_label("Choices", cx)))
            .child(choices)
            .child(
                div()
                    .flex_none()
                    .child(section_label("Rows and buttons", cx)),
            )
            .child(rows.flex_none())
            .child(buttons.flex_none())
            .child(div().flex_none().child(header))
            .child(div().flex_none().child(switches))
            .child(div().flex_none().child(slider_rows))
            .child(lit)
            .child(faded.flex_none())
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Controls>(MODULE, "Controls");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stopwatch_pads_seconds() {
        assert_eq!(stopwatch(0), "0:00");
        assert_eq!(stopwatch(65), "1:05");
        assert_eq!(stopwatch(600), "10:00");
    }
}
