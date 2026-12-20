//! `Stage.qml`: a step of the tour, drawn by [`crate::scene::Scene`]. Steps
//! take turns between this and `StageAlt`, two names for the same scene, so
//! the island moves between them as between any two views instead of only
//! swapping the payload.

use mochi_ui_kit::Registry;

pub(crate) fn register(reg: &mut Registry) {
    crate::scene::register_stage(reg, "Stage");
}
