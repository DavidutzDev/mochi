//! The `timer` module's views, drawn with GPUI: one file per view or helper
//! component. Each view the daemon names is in the backend crate's `VIEWS`
//! too; mochid's views check compares the two lists.

use mochi_ui_kit::Registry;

mod alarm;
mod bubble;
mod card;
mod countdown;
mod done;
mod inspired;
mod notice;
mod ring;
mod wide;
mod widget;

/// The module id the views register under.
pub const MODULE: &str = "timer";

/// Files that are helper components, not views the daemon names.
pub const COMPONENTS: &[&str] = &["Ring"];

pub fn register(reg: &mut Registry) {
    alarm::register(reg);
    bubble::register(reg);
    card::register(reg);
    countdown::register(reg);
    done::register(reg);
    inspired::register(reg);
    notice::register(reg);
    ring::register(reg);
    wide::register(reg);
    widget::register(reg);
}
