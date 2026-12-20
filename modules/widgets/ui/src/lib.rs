//! The `widgets` module's views, drawn with GPUI: one file per view or helper
//! component. Each view the daemon names is in the backend crate's `VIEWS`
//! too; mochid's views check compares the two lists.

use mochi_ui_kit::Registry;

mod analog;
mod calendar;
mod clock;
mod desktop;
mod drawer;
mod editing;
mod frame;
mod place;
mod preview;
mod settings;
mod world;

/// The module id the views register under.
pub const MODULE: &str = "widgets";

/// Files that are helper components, not views the daemon names.
pub const COMPONENTS: &[&str] = &[
    // U18
    "Frame", "Preview", // U19: helpers `Desktop` hosts.
    "Drawer", "Settings",
];

pub fn register(reg: &mut Registry) {
    analog::register(reg);
    calendar::register(reg);
    clock::register(reg);
    desktop::register(reg);
    drawer::register(reg);
    editing::register(reg);
    frame::register(reg);
    preview::register(reg);
    settings::register(reg);
    world::register(reg);
}
