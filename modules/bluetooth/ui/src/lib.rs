//! The `bluetooth` module's views, drawn with GPUI: one file per view or helper
//! component. Each view the daemon names is in the backend crate's `VIEWS`
//! too; mochid's views check compares the two lists.

use mochi_ui_kit::Registry;

mod bubble;
mod card;
mod device_icon;
mod notice;
mod page;
mod prompt;

/// The module id the views register under.
pub const MODULE: &str = "bluetooth";

/// Files that are helper components, not views the daemon names.
pub const COMPONENTS: &[&str] = &["DeviceIcon"];

pub fn register(reg: &mut Registry) {
    bubble::register(reg);
    card::register(reg);
    device_icon::register(reg);
    notice::register(reg);
    page::register(reg);
    prompt::register(reg);
}
