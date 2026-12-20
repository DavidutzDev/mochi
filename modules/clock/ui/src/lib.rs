//! The `clock` module's views, drawn with GPUI: one file per view or helper
//! component. Each view the daemon names is in the backend crate's `VIEWS`
//! too; mochid's views check compares the two lists.

use mochi_ui_kit::Registry;

mod calendar;
mod card;
mod field;
mod focus;
mod inspired;
mod notice;
mod page;
mod panel;
mod stopwatch;
mod time;
mod today;
mod today_weather;
mod world;

// U10a: shared by the Today, World, Panel and Page files.
mod state;
mod tabs;

/// The module id the views register under.
pub const MODULE: &str = "clock";

/// Files that are helper components, not views the daemon names.
pub const COMPONENTS: &[&str] = &[
    // U10a
    "Field",
    "Today",
    "TodayWeather",
    "World",
];

pub fn register(reg: &mut Registry) {
    calendar::register(reg);
    card::register(reg);
    field::register(reg);
    focus::register(reg);
    inspired::register(reg);
    notice::register(reg);
    page::register(reg);
    panel::register(reg);
    stopwatch::register(reg);
    today::register(reg);
    today_weather::register(reg);
    world::register(reg);
}
