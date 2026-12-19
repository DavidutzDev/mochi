//! The `tray` module's views, drawn with GPUI: one file per view or helper
//! component. Each view the daemon names is in the backend crate's `VIEWS`
//! too; mochid's views check compares the two lists.

use mochi_ui_kit::Registry;

mod app_icon;
mod drawer;
mod panel;
mod pin;

/// The module id the views register under.
pub const MODULE: &str = "tray";

/// Files that are helper components, not views the daemon names.
pub const COMPONENTS: &[&str] = &["AppIcon"];

pub fn register(reg: &mut Registry) {
    app_icon::register(reg);
    drawer::register(reg);
    panel::register(reg);
    pin::register(reg);
}
