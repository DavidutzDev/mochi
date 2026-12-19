//! The `capture` module's views, drawn with GPUI: one file per view or helper
//! component. Each view the daemon names is in the backend crate's `VIEWS`
//! too; mochid's views check compares the two lists.

use mochi_ui_kit::Registry;

mod controls;
mod overlay;
mod page;
mod picker;
mod preview;
mod recording;
mod recording_wide;

/// The module id the views register under.
pub const MODULE: &str = "capture";

/// Files that are helper components, not views the daemon names.
pub const COMPONENTS: &[&str] = &[];

pub fn register(reg: &mut Registry) {
    controls::register(reg);
    overlay::register(reg);
    page::register(reg);
    picker::register(reg);
    preview::register(reg);
    recording::register(reg);
    recording_wide::register(reg);
}
