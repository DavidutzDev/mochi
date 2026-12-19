//! The `clipboard` module's views, drawn with GPUI: one file per view or helper
//! component. Each view the daemon names is in the backend crate's `VIEWS`
//! too; mochid's views check compares the two lists.

use mochi_ui_kit::Registry;

mod card;
mod page;
mod paused;
mod picker;

/// The module id the views register under.
pub const MODULE: &str = "clipboard";

/// Files that are helper components, not views the daemon names.
pub const COMPONENTS: &[&str] = &[];

pub fn register(reg: &mut Registry) {
    card::register(reg);
    page::register(reg);
    paused::register(reg);
    picker::register(reg);
}
