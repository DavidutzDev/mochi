//! The `audio` module's views, drawn with GPUI: one file per view or helper
//! component. Each view the daemon names is in the backend crate's `VIEWS`
//! too; mochid's views check compares the two lists.

use mochi_ui_kit::Registry;

mod card;
mod mixer;
mod page;
mod panel;
mod volume;

/// The module id the views register under.
pub const MODULE: &str = "audio";

/// Files that are helper components, not views the daemon names.
pub const COMPONENTS: &[&str] = &["Mixer", "Volume"];

pub fn register(reg: &mut Registry) {
    card::register(reg);
    mixer::register(reg);
    page::register(reg);
    panel::register(reg);
    volume::register(reg);
}
