//! The `media` module's views, drawn with GPUI: one file per view or helper
//! component. Each view the daemon names is in the backend crate's `VIEWS`
//! too; mochid's views check compares the two lists.

use mochi_ui_kit::Registry;

mod art;
mod artwork;
mod bars;
mod bubble;
mod bubble_wide;
mod card;
mod compact;
mod cover;
mod expanded;
mod line;
mod player_volume;
mod players;
mod position;

/// The module id the views register under.
pub const MODULE: &str = "media";

/// Files that are helper components, not views the daemon names.
pub const COMPONENTS: &[&str] = &["Art", "Bars", "Line", "PlayerVolume", "Players", "Position"];

pub fn register(reg: &mut Registry) {
    art::register(reg);
    artwork::register(reg);
    bars::register(reg);
    bubble::register(reg);
    bubble_wide::register(reg);
    card::register(reg);
    compact::register(reg);
    cover::register(reg);
    expanded::register(reg);
    line::register(reg);
    players::register(reg);
    player_volume::register(reg);
    position::register(reg);
}
