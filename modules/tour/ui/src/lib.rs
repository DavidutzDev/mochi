//! The `tour` module's views, drawn with GPUI: one file per view or helper
//! component. Each view the daemon names is in the backend crate's `VIEWS`
//! too; mochid's views check compares the two lists.

use mochi_ui_kit::Registry;

mod bubble;
mod dim;
mod offer;
mod scene;
mod stage;
mod stage_alt;

/// The module id the views register under.
pub const MODULE: &str = "tour";

/// Files that are helper components, not views the daemon names.
pub const COMPONENTS: &[&str] = &[];

pub fn register(reg: &mut Registry) {
    bubble::register(reg);
    dim::register(reg);
    offer::register(reg);
    scene::register(reg);
    stage_alt::register(reg);
    stage::register(reg);
}
