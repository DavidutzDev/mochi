//! The `demo` module's views, drawn with GPUI: one file per view or helper
//! component. Each view the daemon names is in the backend crate's `VIEWS`
//! too; mochid's views check compares the two lists.

use mochi_ui_kit::Registry;

mod big;
mod bubble;
mod bubble_wide;
mod card;
mod card_expanded;
mod controls;
mod small;
mod volume;
mod wide;

/// The module id the views register under.
pub const MODULE: &str = "demo";

/// Files that are helper components, not views the daemon names.
pub const COMPONENTS: &[&str] = &[];

pub fn register(reg: &mut Registry) {
    big::register(reg);
    bubble::register(reg);
    bubble_wide::register(reg);
    card_expanded::register(reg);
    card::register(reg);
    controls::register(reg);
    small::register(reg);
    volume::register(reg);
    wide::register(reg);
}
