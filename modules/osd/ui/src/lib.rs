//! The `osd` module's views, drawn with GPUI: one file per view or helper
//! component. Each view the daemon names is in the backend crate's `VIEWS`
//! too; mochid's views check compares the two lists.

use mochi_ui_kit::Registry;

mod device;
mod layout;
mod lock;
mod microphone;
mod volume;

/// The module id the views register under.
pub const MODULE: &str = "osd";

/// Files that are helper components, not views the daemon names.
pub const COMPONENTS: &[&str] = &[];

pub fn register(reg: &mut Registry) {
    device::register(reg);
    layout::register(reg);
    lock::register(reg);
    microphone::register(reg);
    volume::register(reg);
}
