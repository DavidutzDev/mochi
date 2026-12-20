//! Dragging files out of the island onto another app (`DragOut.qml`,
//! `DragCarrier.qml`), like screenshots from the control center. While a
//! drag is out, the islands let the pointer through, so the apps under them
//! take the drop, and the panel it came from closes.
//!
//! In QML a carrier per island window held the drag's data past the
//! panel's closing. In gpui the drag belongs to the app, not to the element
//! that started it, so only the "a drag is out" flag is left here. Starting
//! the platform drag needs a vendor change: gpui hands a drag to the
//! platform only when the pointer leaves the window, which a full-screen
//! island never sees (requests/W0-E.md).

use gpui::{App, Global};
use mochi_ui_kit::DaemonExt as _;
use mochi_ui_kit::daemon::EventKind;

/// Whether a drag out of an island is under way.
#[derive(Debug, Default)]
pub struct DragOut {
    active: bool,
}

impl Global for DragOut {}

impl DragOut {
    pub fn active(cx: &App) -> bool {
        cx.try_global::<Self>().is_some_and(|drag| drag.active)
    }

    /// A drag out started (`Drag.onDragStarted`) or finished. Starting one
    /// closes the panel it came from, out of the way of the drop.
    pub fn set_active(active: bool, cx: &mut App) {
        if Self::active(cx) == active {
            return;
        }
        cx.default_global::<Self>().active = active;
        if active {
            cx.daemon().event(EventKind::Dismiss);
        }
        cx.refresh_windows();
    }
}
