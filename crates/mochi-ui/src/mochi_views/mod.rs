//! The `mochi` module's own views: HiddenBubbles, DevBubble, Profiler. W0-E.

use mochi_ui_kit::Registry;

mod dev_bubble;
mod hidden_bubbles;
mod profiler;

/// The module id the daemon gives these views.
pub const MODULE: &str = "mochi";

pub fn register(reg: &mut Registry) {
    dev_bubble::register(reg);
    hidden_bubbles::register(reg);
    profiler::register(reg);
}
