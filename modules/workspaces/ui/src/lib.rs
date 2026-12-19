//! The `workspaces` module's views, drawn with GPUI: one file per view or helper
//! component. Each view the daemon names is in the backend crate's `VIEWS`
//! too; mochid's views check compares the two lists.

use mochi_ui_kit::Registry;

mod workspaces;

/// The module id the views register under.
pub const MODULE: &str = "workspaces";

/// Files that are helper components, not views the daemon names.
pub const COMPONENTS: &[&str] = &[];

pub fn register(reg: &mut Registry) {
    workspaces::register(reg);
}
