//! The `share` module's views, drawn with GPUI: one file per view or helper
//! component. Each view the daemon names is in the backend crate's `VIEWS`
//! too; mochid's views check compares the two lists.

use mochi_ui_kit::Registry;

mod drawing;
mod picker;
mod region;
mod screen;
mod sharing;

/// The module id the views register under.
pub const MODULE: &str = "share";

/// Files that are helper components, not views the daemon names.
pub const COMPONENTS: &[&str] = &[];

pub fn register(reg: &mut Registry) {
    drawing::register(reg);
    picker::register(reg);
    region::register(reg);
    screen::register(reg);
    sharing::register(reg);
}
