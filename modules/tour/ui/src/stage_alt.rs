//! `StageAlt.qml`: the other of `Stage`'s two names, drawn by
//! [`crate::scene::Scene`]. See `stage.rs`.

use mochi_ui_kit::Registry;

pub(crate) fn register(reg: &mut Registry) {
    crate::scene::register_stage(reg, "StageAlt");
}
