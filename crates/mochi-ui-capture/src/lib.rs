//! Screencopy for the GPUI views (PLAN.md section 2.5): outputs through
//! `wlr-screencopy-unstable-v1` (then `ext-image-copy-capture-v1`), Hyprland
//! windows through `hyprland-toplevel-export-v1`, each on its own Wayland
//! connection. No gpui here; the kit's `screencopy` module wraps it.
//!
//! W0-A declares the API; W0-F implements it. Until then every call fails
//! with [`Error::Unsupported`].

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

/// What to copy.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Source {
    /// An output, by name (`DP-1`).
    Output(String),
    /// A Hyprland window, by address.
    HyprlandWindow(u64),
}

/// How the output is rotated or flipped, as `wl_output.transform` says.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Transform {
    #[default]
    Normal,
    Rotate90,
    Rotate180,
    Rotate270,
    Flipped,
    Flipped90,
    Flipped180,
    Flipped270,
}

/// One copied frame, BGRA rows with no padding.
#[derive(Debug, Clone)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub bgra: Arc<[u8]>,
    pub transform: Transform,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("could not connect to the Wayland display: {0}")]
    Connect(String),
    #[error("no output named {0}")]
    NoOutput(String),
    #[error("the compositor offers no way to copy {0}")]
    Unsupported(String),
    #[error("the copy failed: {0}")]
    Failed(String),
}

/// Copy one frame. Blocks; opens and closes its own connection.
pub fn grab(source: Source, cursor: bool) -> Result<Frame, Error> {
    let _ = cursor;
    Err(Error::Unsupported(format!("{source:?}")))
}

/// Copy frames as they change, downscaled to fit `max` when given. Dropping
/// the stream stops it.
pub fn stream(source: Source, cursor: bool, max: Option<(u32, u32)>) -> Stream {
    let _ = (source, cursor, max);
    let (_sender, frames) = mpsc::channel();
    Stream { frames }
}

/// Frames from [`stream`]. Dropping it stops the copy.
#[derive(Debug)]
pub struct Stream {
    frames: Receiver<Result<Frame, Error>>,
}

impl Stream {
    /// The next frame, waiting at most `timeout`. `None` on timeout or once
    /// the stream has ended.
    pub fn next_timeout(&self, timeout: Duration) -> Option<Result<Frame, Error>> {
        self.frames.recv_timeout(timeout).ok()
    }

    /// The latest frame already copied, skipping older ones, without waiting.
    pub fn latest(&self) -> Option<Result<Frame, Error>> {
        self.frames.try_iter().last()
    }
}
