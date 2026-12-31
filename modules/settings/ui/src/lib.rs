//! The `settings` module's views, drawn with GPUI: one file per view or helper
//! component. Each view the daemon names is in the backend crate's `VIEWS`
//! too; mochid's views check compares the two lists.

use mochi_ui_kit::Registry;

mod about;
mod bento;
mod bubbles;
mod color_popover;
mod editor;
mod entry;
mod keys;
mod option;
mod panel;
mod skeleton;

// U15: Panel, Skeleton, Entry, Editor, and the types the settings views
// share (the module's state, the menus' contract).
mod shared;

/// The module id the views register under.
pub const MODULE: &str = "settings";

/// Files that are helper components, not views the daemon names.
pub const COMPONENTS: &[&str] = &[
    // U15
    "Editor",
    "Entry",
    "Skeleton",
    // U16: helper components the panel builds.
    "ColorPopover",
    "Option",
    // U17: built by the panel's page view, as Panel.qml's Loaders do.
    "About",
    "Bento",
    "Bubbles",
];

pub fn register(reg: &mut Registry) {
    about::register(reg);
    bento::register(reg);
    bubbles::register(reg);
    color_popover::register(reg);
    editor::register(reg);
    entry::register(reg);
    option::register(reg);
    panel::register(reg);
    skeleton::register(reg);
}
