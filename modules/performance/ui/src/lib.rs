//! The `performance` module's views, drawn with GPUI: one file per view or helper
//! component. Each view the daemon names is in the backend crate's `VIEWS`
//! too; mochid's views check compares the two lists.

use mochi_ui_kit::Registry;

mod bubble;
mod graph;
mod meters;
mod notice;
mod page;
mod rings;
mod system;
mod widget;

/// The module id the views register under.
pub const MODULE: &str = "performance";

/// Files that are helper components, not views the daemon names.
pub const COMPONENTS: &[&str] = &["Graph"];

pub fn register(reg: &mut Registry) {
    bubble::register(reg);
    graph::register(reg);
    meters::register(reg);
    notice::register(reg);
    page::register(reg);
    rings::register(reg);
    system::register(reg);
    widget::register(reg);
}
