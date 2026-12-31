//! What every Mochi GPUI view uses: the daemon client, the theme, the view
//! trait and registry, motion helpers and the controls.
//!
//! Every module file exists from the start (unit W0-A), so the units that fill
//! them in never edit this file. See `docs/gpui-port/PLAN.md`.

// Runtime core (W0-B).
pub mod daemon;
pub mod motion;
pub mod outputs;
pub mod payload;
pub mod registry;
pub mod theme;
pub mod ticker;
pub mod view;

// Drawn controls (W0-C).
pub mod clock_time;
pub mod contrast;
pub mod edge_light;
pub mod gradient;
pub mod icons;
pub mod rich_text;
pub mod rolling_text;
pub mod scroll;
pub mod shapes;
pub mod stacked_time;
pub mod symbol;
pub mod wavy;

// Pictures decoded off the main thread at the size they show (PERF-LISTS).
pub mod thumbnail;

// Interactive controls (W0-D).
pub mod button;
pub mod keys;
pub mod list_row;
pub mod lists;
pub mod segmented;
pub mod slider;
pub mod small;
pub mod switch;
pub mod text_field;
pub mod tile;
pub mod zone_picker;
pub mod zones;

// Screencopy (W0-F).
pub mod screencopy;

// Declarative views (U-D).
pub mod declarative;

// Shared by the shell windows and host views (kit steward).
pub mod measure;

// Opt-in timing, `MOCHI_UI_PERF=1` (PERF-OPEN).
pub mod perf;

pub use registry::{AnyMochiView, DeclarativeLoad, Registry};
pub use view::{MochiView, Regions, Slot, ViewInit, WindowInfo};

// The runtime core's names views use most (W0-B): `cx.theme()`,
// `cx.daemon()`, `kit::payload(..)`, `el.transition(..)`, `Ticker`.
pub use daemon::{Daemon, DaemonExt};
pub use motion::{TransitionExt, ease};
pub use payload::payload;
pub use theme::{ActiveTheme, Theme};
pub use ticker::Ticker;

/// Re-exported so view crates and plugins build against the same gpui.
pub use gpui;
/// Re-exported for payload values.
pub use serde_json::Value;
