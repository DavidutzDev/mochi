//! The trait every view implements, and what a view learns about where it is
//! shown. The signatures are frozen (PLAN.md section 2.2): every view crate
//! depends on them.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{Bounds, Context, Pixels, Render, SharedString, Window};
use serde_json::Value;

/// Where a view is shown. The same view name can be built in several slots,
/// such as a module's `Card` in the control center and on a settings page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Slot {
    /// The island's activity view.
    Island,
    /// A bubble beside the island. `wide` for the wide variant of a pill.
    Bubble { wide: bool },
    /// A full-screen overlay under the bubbles, such as the capture overlay.
    Overlay,
    /// A virtual screen's content (`MOCHI-<MODULE>` outputs).
    Screen,
    /// A control center card.
    Card,
    /// A settings or control center page.
    Page,
    /// A desktop widget.
    Widget,
    /// A section inside a host view, such as a settings section.
    Section,
    /// A tour step.
    Step,
    /// Any other view embedded in a host view through the registry.
    Embedded,
}

/// What a view is told when it is built.
#[derive(Debug, Clone)]
pub struct ViewInit {
    pub module: SharedString,
    pub view: SharedString,
    pub slot: Slot,
    /// The output the view is shown on, by name, when it is shown on one.
    pub output: Option<SharedString>,
    pub window: WindowInfo,
}

/// The window a view is shown in, as `Daemon.shows` needs it: its output and
/// whether it is visible, drawn over fullscreen windows, or under windows (the
/// desktop's own). Clones share the flags, so the shell window that owns them
/// updates every view's copy at once.
#[derive(Debug, Clone, Default)]
pub struct WindowInfo {
    /// The output's name, such as `DP-1`. Empty when not known yet.
    pub output: SharedString,
    flags: Rc<WindowFlags>,
}

#[derive(Debug, Default)]
struct WindowFlags {
    visible: Cell<bool>,
    over_fullscreen: Cell<bool>,
    under_windows: Cell<bool>,
}

impl WindowInfo {
    pub fn new(output: impl Into<SharedString>) -> Self {
        let info = Self {
            output: output.into(),
            flags: Rc::default(),
        };
        info.flags.visible.set(true);
        info
    }

    pub fn visible(&self) -> bool {
        self.flags.visible.get()
    }

    pub fn over_fullscreen(&self) -> bool {
        self.flags.over_fullscreen.get()
    }

    pub fn under_windows(&self) -> bool {
        self.flags.under_windows.get()
    }

    pub fn set_visible(&self, visible: bool) {
        self.flags.visible.set(visible);
    }

    pub fn set_over_fullscreen(&self, over: bool) {
        self.flags.over_fullscreen.set(over);
    }

    pub fn set_under_windows(&self, under: bool) {
        self.flags.under_windows.set(under);
    }
}

/// A view the daemon can name: `(module, view)` with a JSON payload.
///
/// `new` builds it with its first payload. `set_payload` hands it the next one
/// when the island continues the same activity, so the view keeps its state
/// (scroll position, running transitions) instead of being rebuilt.
pub trait MochiView: Render + Sized + 'static {
    fn new(payload: &Value, init: ViewInit, window: &mut Window, cx: &mut Context<Self>) -> Self;

    fn set_payload(&mut self, payload: &Value, window: &mut Window, cx: &mut Context<Self>);

    /// Overlays: whether the view has what it needs to show (a frozen frame,
    /// say). The island holds the previous view until then.
    fn ready(&self) -> bool {
        true
    }

    /// Control center cards: whether the card has nothing to show.
    fn hidden(&self) -> bool {
        false
    }

    /// Desktop widgets: whether the widget takes keyboard input, which makes
    /// the desktop window ask for keyboard focus on demand.
    fn wants_keyboard(&self) -> bool {
        false
    }

    /// Bubbles: what the pointer resting on the view shows beside it, in
    /// place of the bubble's own tooltip (a QML bubble view's `tooltip`).
    /// `None` keeps the bubble's.
    fn tooltip(&self) -> Option<SharedString> {
        None
    }

    /// Desktop widgets: the boxes that take clicks, in window pixels, each
    /// with its corner radius, as `Desktop.qml`'s `shapes`. The desktop
    /// window takes clicks only there outside arranging, and blurs behind the
    /// framed ones.
    fn regions(&self) -> Regions {
        Regions::default()
    }
}

/// What a desktop view reports to its window: where it takes clicks, and
/// where the compositor blurs behind it (`shapes` and `framed`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Regions {
    pub input: Vec<(Bounds<Pixels>, Pixels)>,
    pub blur: Vec<(Bounds<Pixels>, Pixels)>,
}
