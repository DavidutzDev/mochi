//! The `mochi` module's own views, which the daemon shows itself:
//! HiddenBubbles (an area's "+N" list), DevBubble and Profiler (for
//! `mochid --dev`).

use mochi_ui_kit::Registry;

mod dev_bubble;
mod hidden_bubbles;
mod profiler;

pub(crate) use dev_bubble::tooltip as dev_bubble_tooltip;

/// The module id the daemon gives these views.
pub const MODULE: &str = "mochi";

pub fn register(reg: &mut Registry) {
    dev_bubble::register(reg);
    hidden_bubbles::register(reg);
    profiler::register(reg);
}
