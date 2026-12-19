//! The `battery` module's views, drawn with GPUI: one file per view or helper
//! component. Each view the daemon names is in the backend crate's `VIEWS`
//! too; mochid's views check compares the two lists.

use mochi_ui_kit::Registry;

mod bubble;
mod card;
mod gauge;
mod notice;
mod ring;

/// The module id the views register under.
pub const MODULE: &str = "battery";

/// Files that are helper components, not views the daemon names.
pub const COMPONENTS: &[&str] = &["Gauge"];

pub fn register(reg: &mut Registry) {
    bubble::register(reg);
    card::register(reg);
    gauge::register(reg);
    notice::register(reg);
    ring::register(reg);
}
