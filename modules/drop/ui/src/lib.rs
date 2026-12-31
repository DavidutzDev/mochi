//! The `drop` module's views, drawn with GPUI: one file per view or helper
//! component. Each view the daemon names is in the backend crate's `VIEWS`
//! too; mochid's views check compares the two lists.

use mochi_ui_kit::Registry;

mod actions;
mod hint;
mod notice;
mod progress;
mod unlock;

/// The module id the views register under.
pub const MODULE: &str = "drop";

/// Files that are helper components, not views the daemon names.
pub const COMPONENTS: &[&str] = &["Unlock"];

pub fn register(reg: &mut Registry) {
    actions::register(reg);
    hint::register(reg);
    notice::register(reg);
    progress::register(reg);
}
