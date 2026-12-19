//! The pomodoro plugin's native views: what `views/*.json` draw, in Rust
//! against the same kit Mochi's own views use.
//!
//! `mochi plugins install` builds a `mochi-ui` that calls [`register`].
//! A `mochi-ui` built without this crate, like a release's, draws
//! `views/Bubble.json`, `Card.json` and `Done.json` instead.

use mochi_sdk::ui::Registry;

mod bubble;
mod card;
mod clock;
mod done;
mod ring;

/// The plugin's id, which its views register under.
pub const MODULE: &str = "pomodoro";

/// Registers every view `[views] native` names in mochi-plugin.toml.
pub fn register(reg: &mut Registry) {
    reg.register::<bubble::Bubble>(MODULE, "Bubble");
    reg.register::<card::Card>(MODULE, "Card");
    reg.register::<done::Done>(MODULE, "Done");
}
