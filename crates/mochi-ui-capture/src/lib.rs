//! Screencopy for the GPUI views (PLAN.md section 2.5): outputs through
//! `wlr-screencopy-unstable-v1` (then `ext-image-copy-capture-v1`), Hyprland
//! windows through `hyprland-toplevel-export-v1`, each on its own Wayland
//! connection. No gpui here; the kit's `screencopy` module wraps it.
//!
//! `MOCHI_CAPTURE=ext` copies outputs through ext-image-copy-capture even
//! when wlr-screencopy is there, to test the fallback.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

mod convert;
mod session;
mod shm;

use session::Capturer;

/// The most frames a second a stream copies.
pub const STREAM_FPS: u32 = 30;

/// What to copy.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Source {
    /// An output, by name (`DP-1`).
    Output(String),
    /// A Hyprland window, by the address `hyprctl clients` prints.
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

/// One copied frame, BGRA rows with no padding, upright: the bytes are as
/// the screen shows them, rows top first, with the output's transform
/// already undone. `transform` says what that transform was.
#[derive(Debug, Clone)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub bgra: Arc<[u8]>,
    pub transform: Transform,
}

impl Frame {
    /// The pixel at `x`, `y` as blue, green, red, alpha, or `None` outside.
    pub fn pixel(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let at = (y as usize * self.width as usize + x as usize) * 4;
        let pixel = self.bgra.get(at..at + 4)?;
        Some([pixel[0], pixel[1], pixel[2], pixel[3]])
    }

    /// The frame as a binary PPM (`P6`), as the capture overlay saves
    /// `frame-<output>.ppm`.
    pub fn to_ppm(&self) -> Vec<u8> {
        let header = format!("P6\n{} {}\n255\n", self.width, self.height);
        let mut out = Vec::with_capacity(header.len() + self.bgra.len() / 4 * 3);
        out.extend_from_slice(header.as_bytes());
        for pixel in self.bgra.as_chunks::<4>().0 {
            out.extend_from_slice(&[pixel[2], pixel[1], pixel[0]]);
        }
        out
    }
}

#[derive(Debug, Clone, thiserror::Error)]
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

/// Copy one frame. Blocks; opens and closes its own connection. Gives up
/// after five seconds without an answer.
pub fn grab(source: Source, cursor: bool) -> Result<Frame, Error> {
    let mut capturer = Capturer::open(&source, cursor)?;
    capturer
        .capture(false, None, None)?
        .ok_or_else(|| Error::Failed("stopped".into()))
}

/// Copy frames as they change, at most [`STREAM_FPS`] a second, downscaled
/// to fit `max` when given. Dropping the stream stops it.
pub fn stream(source: Source, cursor: bool, max: Option<(u32, u32)>) -> Stream {
    stream_with_wake(source, cursor, max, || {})
}

/// [`stream`], calling `wake` on the copying thread after each new frame
/// (or the error that ends the stream), so a UI can await frames instead of
/// polling.
pub fn stream_with_wake(
    source: Source,
    cursor: bool,
    max: Option<(u32, u32)>,
    wake: impl Fn() + Send + 'static,
) -> Stream {
    let shared = Arc::new(Shared::default());
    let thread_shared = shared.clone();
    let name = format!("mochi-capture {source:?}");
    let spawned = std::thread::Builder::new().name(name).spawn(move || {
        run(&source, cursor, max, &thread_shared, &wake);
        thread_shared.end();
        wake();
    });
    if let Err(error) = spawned {
        shared.push(Err(Error::Failed(format!(
            "cannot start the copy: {error}"
        ))));
        shared.end();
    }
    Stream { shared }
}

/// The copying thread: a frame as soon as it can, then one per change of
/// the screen, no more than [`STREAM_FPS`] a second.
fn run(source: &Source, cursor: bool, max: Option<(u32, u32)>, shared: &Shared, wake: &dyn Fn()) {
    let mut capturer = match Capturer::open(source, cursor) {
        Ok(capturer) => capturer,
        Err(error) => {
            shared.push(Err(error));
            return;
        }
    };
    let period = Duration::from_secs(1) / STREAM_FPS;
    let mut last: Option<Instant> = None;
    loop {
        if let Some(last) = last {
            let next = last + period;
            while Instant::now() < next {
                if shared.stopped() {
                    return;
                }
                std::thread::sleep(next.saturating_duration_since(Instant::now()).min(period));
            }
        }
        // Paced from when each copy was asked for: the copy itself takes a
        // frame or two of the compositor.
        let asked = Instant::now();
        match capturer.capture(last.is_some(), max, Some(&shared.stop)) {
            Ok(Some(frame)) => {
                last = Some(asked);
                shared.push(Ok(frame));
                wake();
            }
            Ok(None) => return,
            Err(error) => {
                log::warn!("screencopy of {source:?} stopped: {error}");
                shared.push(Err(error));
                return;
            }
        }
    }
}

/// What the copying thread hands over: only the newest frame is kept, so a
/// slow reader never makes frames pile up.
#[derive(Debug, Default)]
struct Shared {
    slot: Mutex<Slot>,
    changed: Condvar,
    stop: AtomicBool,
}

#[derive(Debug, Default)]
struct Slot {
    latest: Option<Result<Frame, Error>>,
    ended: bool,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Slot> {
        self.slot
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn push(&self, frame: Result<Frame, Error>) {
        self.lock().latest = Some(frame);
        self.changed.notify_all();
    }

    fn end(&self) {
        self.lock().ended = true;
        self.changed.notify_all();
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}

/// Frames from [`stream`]. Dropping it stops the copy.
#[derive(Debug)]
pub struct Stream {
    shared: Arc<Shared>,
}

impl Stream {
    /// The next frame, waiting at most `timeout`. `None` on timeout or once
    /// the stream has ended.
    pub fn next_timeout(&self, timeout: Duration) -> Option<Result<Frame, Error>> {
        let slot = self.shared.lock();
        let (mut slot, _) = self
            .shared
            .changed
            .wait_timeout_while(slot, timeout, |slot| slot.latest.is_none() && !slot.ended)
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        slot.latest.take()
    }

    /// The latest frame already copied, skipping older ones, without waiting.
    pub fn latest(&self) -> Option<Result<Frame, Error>> {
        self.shared.lock().latest.take()
    }

    /// Whether the copy has stopped for good (an error, or the compositor
    /// went away). Frames already copied can still be read.
    pub fn ended(&self) -> bool {
        self.shared.lock().ended
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        // The thread sees it within 100 ms, even while the compositor holds
        // a copy back until the screen changes, and closes its connection.
        self.shared.stop.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(width: u32, height: u32) -> Frame {
        let bgra: Vec<u8> = (0..width * height)
            .flat_map(|index| [index as u8, 0, 0xff, 0xff])
            .collect();
        Frame {
            width,
            height,
            bgra: Arc::from(bgra),
            transform: Transform::Normal,
        }
    }

    #[test]
    fn a_stream_keeps_only_the_newest_frame() {
        let stream = Stream {
            shared: Arc::new(Shared::default()),
        };
        assert!(stream.latest().is_none());
        assert!(stream.next_timeout(Duration::from_millis(1)).is_none());
        stream.shared.push(Ok(frame(1, 1)));
        stream.shared.push(Ok(frame(2, 1)));
        let newest = stream
            .latest()
            .and_then(Result::ok)
            .map(|frame| frame.width);
        assert_eq!(newest, Some(2));
        assert!(stream.latest().is_none());
        stream.shared.end();
        assert!(stream.ended());
        assert!(stream.next_timeout(Duration::from_secs(5)).is_none());
    }

    #[test]
    fn next_timeout_wakes_on_a_frame_from_another_thread() {
        let stream = Stream {
            shared: Arc::new(Shared::default()),
        };
        let shared = stream.shared.clone();
        let pusher = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            shared.push(Ok(frame(3, 1)));
        });
        let got = stream.next_timeout(Duration::from_secs(5));
        assert_eq!(got.and_then(Result::ok).map(|frame| frame.width), Some(3));
        let _ = pusher.join();
    }

    #[test]
    fn dropping_the_stream_asks_the_thread_to_stop() {
        let shared = Arc::new(Shared::default());
        drop(Stream {
            shared: shared.clone(),
        });
        assert!(shared.stopped());
    }

    #[test]
    fn reads_pixels_and_writes_ppm() {
        let frame = frame(2, 1);
        assert_eq!(frame.pixel(1, 0), Some([1, 0, 0xff, 0xff]));
        assert_eq!(frame.pixel(2, 0), None);
        let ppm = frame.to_ppm();
        assert!(ppm.starts_with(b"P6\n2 1\n255\n"));
        assert_eq!(&ppm[ppm.len() - 6..], &[0xff, 0, 0, 0xff, 0, 1]);
    }
}
