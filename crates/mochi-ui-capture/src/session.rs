//! One capture target on a Wayland connection of its own: the globals, the
//! output or window, the protocol in use and the buffer, plus the loop that
//! copies one frame at a time.

use std::os::fd::AsRawFd;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use wayland_client::globals::{GlobalList, GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_output::{self, WlOutput};
use wayland_client::protocol::wl_shm::{self, WlShm};
use wayland_client::protocol::{wl_buffer, wl_registry, wl_shm_pool};
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum};
use wayland_protocols::ext::image_capture_source::v1::client::{
    ext_image_capture_source_v1::ExtImageCaptureSourceV1,
    ext_output_image_capture_source_manager_v1::ExtOutputImageCaptureSourceManagerV1,
};
use wayland_protocols::ext::image_copy_capture::v1::client::{
    ext_image_copy_capture_frame_v1::{self, ExtImageCopyCaptureFrameV1},
    ext_image_copy_capture_manager_v1::{self, ExtImageCopyCaptureManagerV1},
    ext_image_copy_capture_session_v1::{self, ExtImageCopyCaptureSessionV1},
};
use wayland_protocols_hyprland::toplevel_export::v1::client::{
    hyprland_toplevel_export_frame_v1::{self, HyprlandToplevelExportFrameV1},
    hyprland_toplevel_export_manager_v1::HyprlandToplevelExportManagerV1,
};
use wayland_protocols_wlr::screencopy::v1::client::{
    zwlr_screencopy_frame_v1::{self, ZwlrScreencopyFrameV1},
    zwlr_screencopy_manager_v1::ZwlrScreencopyManagerV1,
};

use crate::convert::{self, Layout, Raw};
use crate::shm::ShmBuffer;
use crate::{Error, Frame, Source, Transform};

/// How long `grab` waits for the compositor before giving up.
const GRAB_DEADLINE: Duration = Duration::from_secs(5);
/// How often a wait wakes to look at the stop flag.
const STOP_POLL: Duration = Duration::from_millis(100);

/// The protocol a capture goes through, with what it needs.
#[derive(Debug)]
enum Target {
    Wlr {
        manager: ZwlrScreencopyManagerV1,
        output: WlOutput,
    },
    Ext {
        session: ExtImageCopyCaptureSessionV1,
    },
    Hyprland {
        manager: HyprlandToplevelExportManagerV1,
        handle: u32,
    },
}

/// Which protocol copies outputs, from `MOCHI_CAPTURE`: `ext` skips
/// wlr-screencopy, to test the fallback on a compositor that has both.
fn prefer_ext() -> bool {
    std::env::var("MOCHI_CAPTURE").is_ok_and(|value| value == "ext")
}

/// The window handle Hyprland's toplevel export takes: the low 32 bits of
/// the address `hyprctl clients` prints, as xdg-desktop-portal-hyprland
/// sends it.
pub(crate) fn window_handle(address: u64) -> u32 {
    (address & 0xffff_ffff) as u32
}

#[derive(Debug)]
pub(crate) struct Capturer {
    connection: Connection,
    queue: EventQueue<State>,
    state: State,
    target: Target,
    cursor: bool,
    /// Outputs have no meaningful alpha; windows may.
    opaque: bool,
    buffer: Option<ShmBuffer>,
    /// The output's transform, for frames whose protocol doesn't say it.
    transform: Transform,
}

impl Capturer {
    pub fn open(source: &Source, cursor: bool) -> Result<Self, Error> {
        let connection =
            Connection::connect_to_env().map_err(|error| Error::Connect(error.to_string()))?;
        let (globals, mut queue) = registry_queue_init::<State>(&connection)
            .map_err(|error| Error::Connect(error.to_string()))?;
        let handle = queue.handle();
        let shm: WlShm = globals
            .bind(&handle, 1..=1, ())
            .map_err(|_| Error::Unsupported("the compositor has no shared memory".into()))?;
        let mut state = State {
            shm,
            outputs: Vec::new(),
            frame: FrameState::default(),
            ext: ExtState::default(),
            wlr_version: 0,
        };
        let (target, transform, opaque) = match source {
            Source::Output(name) => {
                let (output, transform) = find_output(&globals, &mut queue, &mut state, name)?;
                (
                    output_target(&globals, &handle, &mut state, output, cursor)?,
                    transform,
                    true,
                )
            }
            Source::HyprlandWindow(address) => {
                let manager: HyprlandToplevelExportManagerV1 =
                    globals.bind(&handle, 1..=2, ()).map_err(|_| {
                        Error::Unsupported(format!(
                            "window {address:#x}: no hyprland-toplevel-export"
                        ))
                    })?;
                let target = Target::Hyprland {
                    manager,
                    handle: window_handle(*address),
                };
                (target, Transform::Normal, false)
            }
        };
        let mut capturer = Self {
            connection,
            queue,
            state,
            target,
            cursor,
            opaque,
            buffer: None,
            transform,
        };
        if matches!(capturer.target, Target::Ext { .. }) {
            // The session's first constraints.
            capturer.wait(
                |state| state.ext.done || state.ext.stopped,
                None,
                deadline(),
            )?;
        }
        Ok(capturer)
    }

    /// Copies one frame, downscaled to fit `max`. With `wait_damage` the
    /// compositor holds the copy until the screen changes. `Ok(None)` once
    /// `stop` is set.
    pub fn capture(
        &mut self,
        wait_damage: bool,
        max: Option<(u32, u32)>,
        stop: Option<&AtomicBool>,
    ) -> Result<Option<Frame>, Error> {
        let limit = if wait_damage { None } else { deadline() };
        let copied = match &self.target {
            Target::Ext { .. } => self.capture_ext(stop, limit)?,
            Target::Wlr { .. } | Target::Hyprland { .. } => {
                self.capture_frame(wait_damage, stop, limit)?
            }
        };
        let Some((y_invert, transform)) = copied else {
            return Ok(None);
        };
        let Some(buffer) = &self.buffer else {
            return Err(Error::Failed("the copy has no buffer".into()));
        };
        let raw = Raw {
            bytes: buffer.bytes(),
            layout: buffer.layout,
            y_invert,
            transform,
        };
        let (width, height) = convert::fit(convert::shown_size(buffer.layout, transform), max);
        let bgra = convert::to_bgra(&raw, (width, height), self.opaque).ok_or_else(|| {
            Error::Failed(format!("cannot read a {:?} buffer", buffer.layout.format))
        })?;
        Ok(Some(Frame {
            width,
            height,
            bgra: Arc::from(bgra),
            transform,
        }))
    }

    /// wlr-screencopy and Hyprland's toplevel export: a frame object per
    /// copy that offers buffers, then copies into the one made for it.
    fn capture_frame(
        &mut self,
        wait_damage: bool,
        stop: Option<&AtomicBool>,
        limit: Option<Instant>,
    ) -> Result<Option<(bool, Transform)>, Error> {
        self.state.frame = FrameState::default();
        let handle = self.queue.handle();
        let frame = match &self.target {
            Target::Wlr { manager, output } => FrameObject::Wlr(manager.capture_output(
                i32::from(self.cursor),
                output,
                &handle,
                (),
            )),
            Target::Hyprland {
                manager,
                handle: window,
            } => FrameObject::Hyprland(manager.capture_toplevel(
                i32::from(self.cursor),
                *window,
                &handle,
                (),
            )),
            Target::Ext { .. } => return Err(Error::Failed("not a frame protocol".into())),
        };
        let result = self.copy_frame(&frame, wait_damage, stop, limit);
        frame.destroy();
        result
    }

    fn copy_frame(
        &mut self,
        frame: &FrameObject,
        wait_damage: bool,
        stop: Option<&AtomicBool>,
        limit: Option<Instant>,
    ) -> Result<Option<(bool, Transform)>, Error> {
        if !self.wait(
            |state| state.frame.offers_done || state.frame.failed.is_some(),
            stop,
            limit,
        )? {
            return Ok(None);
        }
        self.check_failed()?;
        let layout = self
            .state
            .frame
            .offers
            .iter()
            .copied()
            .filter(|layout| convert::preference(layout.format).is_some())
            .min_by_key(|layout| convert::preference(layout.format))
            .ok_or_else(|| {
                Error::Unsupported(format!(
                    "no shared memory format Mochi reads among {:?}",
                    self.state.frame.offers
                ))
            })?;
        let buffer = self.buffer_for(layout)?;
        match frame {
            FrameObject::Wlr(frame) => {
                if wait_damage && frame.version() >= 2 {
                    frame.copy_with_damage(buffer);
                } else {
                    frame.copy(buffer);
                }
            }
            FrameObject::Hyprland(frame) => frame.copy(buffer, i32::from(!wait_damage)),
        }
        if !self.wait(
            |state| state.frame.ready || state.frame.failed.is_some(),
            stop,
            limit,
        )? {
            return Ok(None);
        }
        self.check_failed()?;
        Ok(Some((self.state.frame.y_invert, self.transform)))
    }

    /// ext-image-copy-capture: one session, a frame object per copy into a
    /// buffer the session's constraints describe. After the first frame the
    /// compositor waits for new content by itself.
    fn capture_ext(
        &mut self,
        stop: Option<&AtomicBool>,
        limit: Option<Instant>,
    ) -> Result<Option<(bool, Transform)>, Error> {
        let Target::Ext { session } = &self.target else {
            return Err(Error::Failed("not an ext session".into()));
        };
        let session = session.clone();
        // Constraints can change once (a resized output); then try again.
        for _ in 0..3 {
            if self.state.ext.stopped {
                return Err(Error::Failed("the compositor stopped the capture".into()));
            }
            let (width, height) = self
                .state
                .ext
                .size
                .ok_or_else(|| Error::Failed("the compositor gave no buffer size".into()))?;
            let format = self
                .state
                .ext
                .formats
                .iter()
                .copied()
                .filter(|format| convert::preference(*format).is_some())
                .min_by_key(|format| convert::preference(*format))
                .ok_or_else(|| {
                    Error::Unsupported(format!(
                        "no shared memory format Mochi reads among {:?}",
                        self.state.ext.formats
                    ))
                })?;
            let size = convert::pixel_size(format).unwrap_or(4) as u32;
            let layout = Layout {
                format,
                width,
                height,
                stride: width * size,
            };
            self.state.frame = FrameState::default();
            let handle = self.queue.handle();
            let buffer = self.buffer_for(layout)?.clone();
            let frame = session.create_frame(&handle, ());
            frame.attach_buffer(&buffer);
            frame.damage_buffer(0, 0, width as i32, height as i32);
            frame.capture();
            let finished = self.wait(
                |state| state.frame.ready || state.frame.failed.is_some(),
                stop,
                limit,
            );
            frame.destroy();
            if !finished? {
                return Ok(None);
            }
            if self.state.frame.ready {
                let transform = self.state.frame.transform.unwrap_or(self.transform);
                return Ok(Some((false, transform)));
            }
            if !self.state.frame.constraints {
                self.check_failed()?;
            }
            // New constraints follow, ending with a `done`.
            self.wait(|state| state.ext.done || state.ext.stopped, stop, limit)?;
        }
        Err(Error::Failed(
            "the compositor kept changing the buffer it wants".into(),
        ))
    }

    fn check_failed(&self) -> Result<(), Error> {
        match &self.state.frame.failed {
            Some(reason) => Err(Error::Failed(reason.clone())),
            None => Ok(()),
        }
    }

    /// The buffer for `layout`, made anew only when the layout changes.
    fn buffer_for(&mut self, layout: Layout) -> Result<&wl_buffer::WlBuffer, Error> {
        if self
            .buffer
            .as_ref()
            .is_none_or(|buffer| buffer.layout != layout)
        {
            self.buffer = None;
            let handle = self.queue.handle();
            self.buffer =
                Some(ShmBuffer::new(&self.state.shm, layout, &handle).map_err(Error::Failed)?);
        }
        self.buffer
            .as_ref()
            .map(|buffer| &buffer.buffer)
            .ok_or_else(|| Error::Failed("no buffer".into()))
    }

    /// Dispatches events until `done` holds. `Ok(false)` once `stop` is
    /// set; an error past `limit` or when the connection fails.
    fn wait(
        &mut self,
        done: impl Fn(&State) -> bool,
        stop: Option<&AtomicBool>,
        limit: Option<Instant>,
    ) -> Result<bool, Error> {
        let lost = |error: &dyn std::fmt::Display| {
            Error::Failed(format!("the connection failed: {error}"))
        };
        loop {
            self.queue
                .dispatch_pending(&mut self.state)
                .map_err(|error| lost(&error))?;
            if done(&self.state) {
                return Ok(true);
            }
            if stop.is_some_and(|stop| stop.load(Ordering::Relaxed)) {
                return Ok(false);
            }
            let mut timeout = STOP_POLL;
            if let Some(limit) = limit {
                let left = limit.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return Err(Error::Failed("the compositor never sent the frame".into()));
                }
                timeout = timeout.min(left);
            }
            self.connection.flush().map_err(|error| lost(&error))?;
            let Some(guard) = self.queue.prepare_read() else {
                continue;
            };
            if readable(guard.connection_fd().as_raw_fd(), timeout)? {
                match guard.read() {
                    Ok(_) => {}
                    Err(wayland_client::backend::WaylandError::Io(error))
                        if error.kind() == std::io::ErrorKind::WouldBlock => {}
                    Err(error) => return Err(lost(&error)),
                }
            }
        }
    }
}

fn deadline() -> Option<Instant> {
    Some(Instant::now() + GRAB_DEADLINE)
}

/// Waits up to `timeout` for the descriptor to have something to read.
fn readable(fd: i32, timeout: Duration) -> Result<bool, Error> {
    let mut poll = libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    };
    let millis = timeout.as_millis().min(i32::MAX as u128) as i32;
    // SAFETY: one valid pollfd, and the count says one.
    let ready = unsafe { libc::poll(&mut poll, 1, millis) };
    if ready < 0 {
        let error = std::io::Error::last_os_error();
        if error.kind() == std::io::ErrorKind::Interrupted {
            return Ok(false);
        }
        return Err(Error::Failed(format!(
            "cannot wait for the compositor: {error}"
        )));
    }
    Ok(ready > 0)
}

/// Binds every output, learns their names and transforms, and returns the
/// one named `name`.
fn find_output(
    globals: &GlobalList,
    queue: &mut EventQueue<State>,
    state: &mut State,
    name: &str,
) -> Result<(WlOutput, Transform), Error> {
    let handle = queue.handle();
    let registry = globals.registry();
    globals.contents().with_list(|list| {
        for global in list.iter().filter(|global| global.interface == "wl_output") {
            let index = state.outputs.len();
            let proxy: WlOutput = registry.bind(global.name, global.version.min(4), &handle, index);
            state.outputs.push(OutputInfo {
                proxy,
                name: String::new(),
                transform: Transform::Normal,
            });
        }
    });
    queue
        .roundtrip(state)
        .map_err(|error| Error::Connect(error.to_string()))?;
    let found = state
        .outputs
        .iter()
        .find(|output| output.name == name)
        .map(|output| (output.proxy.clone(), output.transform));
    found.ok_or_else(|| {
        let names: Vec<&str> = state
            .outputs
            .iter()
            .map(|output| output.name.as_str())
            .collect();
        log::debug!("outputs: {names:?}");
        Error::NoOutput(name.to_owned())
    })
}

/// wlr-screencopy for `output`, or ext-image-copy-capture when the
/// compositor lacks it (or `MOCHI_CAPTURE=ext`).
fn output_target(
    globals: &GlobalList,
    handle: &QueueHandle<State>,
    state: &mut State,
    output: WlOutput,
    cursor: bool,
) -> Result<Target, Error> {
    if !prefer_ext()
        && let Ok(manager) = globals.bind::<ZwlrScreencopyManagerV1, _, _>(handle, 1..=3, ())
    {
        state.wlr_version = manager.version();
        return Ok(Target::Wlr { manager, output });
    }
    let sources = globals.bind::<ExtOutputImageCaptureSourceManagerV1, _, _>(handle, 1..=1, ());
    let manager = globals.bind::<ExtImageCopyCaptureManagerV1, _, _>(handle, 1..=1, ());
    let (Ok(sources), Ok(manager)) = (sources, manager) else {
        return Err(Error::Unsupported(
            "outputs: neither wlr-screencopy nor ext-image-copy-capture".into(),
        ));
    };
    let source = sources.create_source(&output, handle, ());
    let options = if cursor {
        ext_image_copy_capture_manager_v1::Options::PaintCursors
    } else {
        ext_image_copy_capture_manager_v1::Options::empty()
    };
    let session = manager.create_session(&source, options, handle, ());
    // The session keeps what it needs from the source.
    source.destroy();
    sources.destroy();
    manager.destroy();
    Ok(Target::Ext { session })
}

/// A frame object of either frame protocol.
#[derive(Debug)]
enum FrameObject {
    Wlr(ZwlrScreencopyFrameV1),
    Hyprland(HyprlandToplevelExportFrameV1),
}

impl FrameObject {
    fn destroy(&self) {
        match self {
            Self::Wlr(frame) => frame.destroy(),
            Self::Hyprland(frame) => frame.destroy(),
        }
    }
}

impl Drop for Capturer {
    fn drop(&mut self) {
        // The buffer goes first, while the connection is up.
        self.buffer = None;
        match &self.target {
            Target::Wlr { manager, .. } => manager.destroy(),
            Target::Ext { session } => session.destroy(),
            Target::Hyprland { manager, .. } => manager.destroy(),
        }
        let _ = self.connection.flush();
    }
}

#[derive(Debug)]
struct OutputInfo {
    proxy: WlOutput,
    name: String,
    transform: Transform,
}

/// One frame's progress, reset before each copy.
#[derive(Debug, Default)]
struct FrameState {
    /// Shared memory layouts the compositor offered.
    offers: Vec<Layout>,
    offers_done: bool,
    y_invert: bool,
    transform: Option<Transform>,
    ready: bool,
    failed: Option<String>,
    /// An ext copy failed because the buffer no longer fits.
    constraints: bool,
}

/// An ext session's buffer constraints.
#[derive(Debug, Default)]
struct ExtState {
    size: Option<(u32, u32)>,
    formats: Vec<wl_shm::Format>,
    done: bool,
    stopped: bool,
}

#[derive(Debug)]
pub(crate) struct State {
    shm: WlShm,
    outputs: Vec<OutputInfo>,
    frame: FrameState,
    ext: ExtState,
    /// From 3, wlr-screencopy says when it has offered every buffer.
    wlr_version: u32,
}

pub(crate) fn transform(value: wl_output::Transform) -> Transform {
    use wl_output::Transform as Wl;
    match value {
        Wl::_90 => Transform::Rotate90,
        Wl::_180 => Transform::Rotate180,
        Wl::_270 => Transform::Rotate270,
        Wl::Flipped => Transform::Flipped,
        Wl::Flipped90 => Transform::Flipped90,
        Wl::Flipped180 => Transform::Flipped180,
        Wl::Flipped270 => Transform::Flipped270,
        _ => Transform::Normal,
    }
}

impl Dispatch<ZwlrScreencopyFrameV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZwlrScreencopyFrameV1,
        event: zwlr_screencopy_frame_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use zwlr_screencopy_frame_v1::Event;
        let frame = &mut state.frame;
        match event {
            Event::Buffer {
                format,
                width,
                height,
                stride,
            } => {
                if let WEnum::Value(format) = format {
                    frame.offers.push(Layout {
                        format,
                        width,
                        height,
                        stride,
                    });
                }
                // Before version 3 this is the only offer.
                if state.wlr_version < 3 {
                    frame.offers_done = true;
                }
            }
            Event::BufferDone => frame.offers_done = true,
            Event::Flags {
                flags: WEnum::Value(flags),
            } => frame.y_invert = flags.contains(zwlr_screencopy_frame_v1::Flags::YInvert),
            Event::Ready { .. } => frame.ready = true,
            Event::Failed => frame.failed = Some("the compositor failed to copy it".into()),
            _ => {}
        }
    }
}

impl Dispatch<HyprlandToplevelExportFrameV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &HyprlandToplevelExportFrameV1,
        event: hyprland_toplevel_export_frame_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use hyprland_toplevel_export_frame_v1::Event;
        let frame = &mut state.frame;
        match event {
            Event::Buffer {
                format: WEnum::Value(format),
                width,
                height,
                stride,
            } => frame.offers.push(Layout {
                format,
                width,
                height,
                stride,
            }),
            Event::BufferDone => frame.offers_done = true,
            Event::Flags {
                flags: WEnum::Value(flags),
            } => {
                frame.y_invert = flags.contains(hyprland_toplevel_export_frame_v1::Flags::YInvert);
            }
            Event::Ready { .. } => frame.ready = true,
            Event::Failed => {
                frame.failed = Some("Hyprland could not copy the window (closed?)".into());
            }
            _ => {}
        }
    }
}

impl Dispatch<ExtImageCopyCaptureSessionV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ExtImageCopyCaptureSessionV1,
        event: ext_image_copy_capture_session_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use ext_image_copy_capture_session_v1::Event;
        let ext = &mut state.ext;
        match event {
            Event::BufferSize { width, height } => {
                if ext.done {
                    // A new round of constraints.
                    ext.done = false;
                    ext.formats.clear();
                }
                ext.size = Some((width, height));
            }
            Event::ShmFormat {
                format: WEnum::Value(format),
            } => {
                if ext.done {
                    ext.done = false;
                    ext.formats.clear();
                }
                ext.formats.push(format);
            }
            Event::Done => ext.done = true,
            Event::Stopped => ext.stopped = true,
            _ => {}
        }
    }
}

impl Dispatch<ExtImageCopyCaptureFrameV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ExtImageCopyCaptureFrameV1,
        event: ext_image_copy_capture_frame_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use ext_image_copy_capture_frame_v1::{Event, FailureReason};
        let frame = &mut state.frame;
        match event {
            Event::Transform {
                transform: WEnum::Value(value),
            } => frame.transform = Some(transform(value)),
            Event::Ready => frame.ready = true,
            Event::Failed { reason } => {
                frame.constraints = reason == WEnum::Value(FailureReason::BufferConstraints);
                frame.failed = Some(match reason {
                    WEnum::Value(FailureReason::Stopped) => {
                        "the compositor stopped the capture".into()
                    }
                    WEnum::Value(FailureReason::BufferConstraints) => {
                        "the buffer no longer fits".into()
                    }
                    _ => "the compositor failed to copy it".into(),
                });
            }
            _ => {}
        }
    }
}

impl Dispatch<WlOutput, usize> for State {
    fn event(
        state: &mut Self,
        _: &WlOutput,
        event: wl_output::Event,
        index: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(output) = state.outputs.get_mut(*index) else {
            return;
        };
        match event {
            wl_output::Event::Name { name } => output.name = name,
            wl_output::Event::Geometry {
                transform: WEnum::Value(value),
                ..
            } => output.transform = transform(value),
            _ => {}
        }
    }
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

/// Objects whose events don't matter here.
macro_rules! ignore {
    ($($interface:ty),*) => {
        $(impl Dispatch<$interface, ()> for State {
            fn event(
                _: &mut Self,
                _: &$interface,
                _: <$interface as Proxy>::Event,
                _: &(),
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
            }
        })*
    };
}

ignore!(
    WlShm,
    wl_shm_pool::WlShmPool,
    wl_buffer::WlBuffer,
    ZwlrScreencopyManagerV1,
    HyprlandToplevelExportManagerV1,
    ExtImageCopyCaptureManagerV1,
    ExtOutputImageCaptureSourceManagerV1,
    ExtImageCaptureSourceV1
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_handle_is_the_low_half_of_its_address() {
        assert_eq!(window_handle(0x005f_2a1c_3e80), 0x2a1c_3e80);
        assert_eq!(window_handle(0x1234), 0x1234);
    }

    #[test]
    fn maps_every_output_transform() {
        use wl_output::Transform as Wl;
        assert_eq!(transform(Wl::Normal), Transform::Normal);
        assert_eq!(transform(Wl::_90), Transform::Rotate90);
        assert_eq!(transform(Wl::Flipped270), Transform::Flipped270);
    }
}
