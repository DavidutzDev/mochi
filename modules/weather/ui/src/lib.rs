//! The `weather` module's views, drawn with GPUI: one file per view or helper
//! component. Each view the daemon names is in the backend crate's `VIEWS`
//! too; mochid's views check compares the two lists.

use mochi_ui_kit::Registry;

mod age;
mod card;
mod forecast;
mod hours;
mod measure;
mod missing;
mod now;
mod page;
mod preview;
mod state;
mod widget;

/// The module id the views register under.
pub const MODULE: &str = "weather";

/// Files that are helper components, not views the daemon names.
pub const COMPONENTS: &[&str] = &["Age", "Missing"];

pub fn register(reg: &mut Registry) {
    age::register(reg);
    card::register(reg);
    forecast::register(reg);
    hours::register(reg);
    missing::register(reg);
    now::register(reg);
    page::register(reg);
    widget::register(reg);
}
