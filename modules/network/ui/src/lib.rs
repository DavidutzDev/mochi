//! The `network` module's views, drawn with GPUI: one file per view or helper
//! component. Each view the daemon names is in the backend crate's `VIEWS`
//! too; mochid's views check compares the two lists.

use mochi_ui_kit::Registry;

mod bubble;
mod card;
mod notice;
mod page;
mod password;

/// The module id the views register under.
pub const MODULE: &str = "network";

/// Files that are helper components, not views the daemon names.
pub const COMPONENTS: &[&str] = &[];

pub fn register(reg: &mut Registry) {
    bubble::register(reg);
    card::register(reg);
    notice::register(reg);
    page::register(reg);
    password::register(reg);
}
