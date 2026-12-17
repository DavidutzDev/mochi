//! Diffs `cx.displays()` by name and keeps one island, edge reserve and
//! desktop window per output, and a screen window per virtual output.
//! Filled in by W0-E (PLAN.md section 2.3).

use gpui::App;

use crate::Options;

/// Open the shell's windows. Until W0-E fills this in, `mochi-ui` opens none.
pub(crate) fn start(options: &Options, _cx: &mut App) {
    log::warn!("no shell windows yet (shell dir {:?})", options.shell_dir);
}
