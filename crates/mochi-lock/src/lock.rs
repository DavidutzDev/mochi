//! The session lock: `ext-session-lock-v1` on the compositor, a lock
//! surface on every monitor, the keyboard, and the password checks.
//!
//! The compositor shows nothing but these surfaces, and gives input to
//! nothing else, from the moment it says `locked` until [`Lock::unlock`],
//! which takes the [`Granted`] only a password PAM accepted makes. If this
//! process dies before that, the screen stays locked: the protocol says so,
//! and nothing here unlocks on the way out (`main` aborts on a panic, and a
//! dropped lock is destroyed, not unlocked).

use std::collections::HashMap;
use std::time::{Duration, Instant};

use smithay_client_toolkit::compositor::{CompositorHandler, CompositorState};
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::reexports::calloop::channel::{self, Sender};
use smithay_client_toolkit::reexports::calloop::generic::Generic;
use smithay_client_toolkit::reexports::calloop::{Interest, Mode, PostAction};
use smithay_client_toolkit::reexports::calloop::timer::{TimeoutAction, Timer};
use smithay_client_toolkit::reexports::calloop::{EventLoop, LoopHandle};
use smithay_client_toolkit::reexports::calloop_wayland_source::WaylandSource;
use smithay_client_toolkit::reexports::client::globals::registry_queue_init;
use smithay_client_toolkit::reexports::client::protocol::{
    wl_keyboard, wl_output, wl_pointer, wl_seat, wl_shm, wl_surface,
};
use smithay_client_toolkit::reexports::client::{Connection, QueueHandle};
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::seat::keyboard::{
    KeyEvent, KeyboardHandler, Keysym, Modifiers, RawModifiers,
};
use smithay_client_toolkit::reexports::protocols::wp::cursor_shape::v1::client::wp_cursor_shape_device_v1::{
    Shape, WpCursorShapeDeviceV1,
};
use smithay_client_toolkit::seat::pointer::cursor_shape::CursorShapeManager;
use smithay_client_toolkit::seat::pointer::{PointerEvent, PointerEventKind, PointerHandler};
use smithay_client_toolkit::seat::{Capability, SeatHandler, SeatState};
use smithay_client_toolkit::session_lock::{
    SessionLock, SessionLockHandler, SessionLockState, SessionLockSurface,
    SessionLockSurfaceConfigure,
};
use smithay_client_toolkit::shm::slot::SlotPool;
use smithay_client_toolkit::shm::{Shm, ShmHandler};
use smithay_client_toolkit::{
    delegate_compositor, delegate_keyboard, delegate_output, delegate_pointer, delegate_registry,
    delegate_seat, delegate_session_lock, delegate_shm, registry_handlers,
};

use crate::auth::{self, Granted, Refused};
use crate::config::Config;
use crate::face::{self, Clock, Face};
use crate::renderer::{self, Asked, Renderer};
use crate::state::{Effect, Key, Phase, State};

/// How often the renderer's display is served and its frames shown.
const FRAME: Duration = Duration::from_millis(16);
/// How long the renderer has to draw a change, or to draw at all, before
/// the lock shows its own face instead.
const STALE: Duration = Duration::from_millis(1500);
/// How long the renderer has to say a monitor is drawn, before the lock shows
/// its own face there.
const READY_WAIT: Duration = Duration::from_secs(3);

/// The longest a password check may take before the field opens again.
const CHECK_WAIT: Duration = Duration::from_secs(30);

/// The longest the backgrounds may take before the lock is asked for.
const SCENE_WAIT: Duration = Duration::from_millis(300);

/// What a monitor shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    Renderer,
    Background,
    Face,
}

/// What a monitor shows now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Drawn {
    /// The renderer's frame made at that time.
    Frame(Instant),
    Background,
    Face,
}

/// How the process ends, for mochid.
pub mod exit {
    /// The password was right and the screen is unlocked.
    pub const UNLOCKED: i32 = 0;
    /// Something broke, like the compositor going away. Locked or not,
    /// mochid starts the lock again.
    pub const BROKEN: i32 = 1;
    /// The compositor refused the lock: it has no session lock protocol, or
    /// another locker holds it.
    pub const REFUSED: i32 = 2;
    /// No way to unlock, so no lock: the PAM service is missing, or the
    /// user is unknown.
    pub const UNSAFE: i32 = 3;
}

/// When this process started, for the timings it reports.
static STARTED: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

/// Says how long a step took since the start, as a `timing` event: what
/// to look at when a lock is slow to show.
pub fn timing(step: &str) {
    let elapsed = STARTED.get_or_init(Instant::now).elapsed().as_millis();
    report("timing", Some(&format!("{step} after {elapsed} ms")));
}

/// Tells mochid what happened, one JSON object per line on stdout.
pub fn report(event: &str, reason: Option<&str>) {
    say(&serde_json::json!({ "event": event, "reason": reason }));
}

/// Passes on a command the renderer asked for, which mochid checks again.
fn report_command(asked: &Asked) {
    say(&serde_json::json!({ "event": "command", "module": asked.module, "action": asked.action }));
}

/// A line to mochid, in one write. When stdout is mochid's pipe it doesn't
/// block (see [`dont_block_on_mochid`]): a mochid that stops reading loses
/// lines, and the lock still takes keys. A line shorter than the pipe's
/// buffer goes whole or not at all.
fn say(message: &serde_json::Value) {
    let mut line = message.to_string();
    line.push('\n');
    // SAFETY: stdout's descriptor is open for the process's whole life, and
    // write only reads `line`, which outlives the call.
    let _ = unsafe { libc::write(libc::STDOUT_FILENO, line.as_ptr().cast(), line.len()) };
}

/// Makes stdout not block when it's a pipe, as mochid gives it. A
/// terminal is left alone: its flags are the shell's too.
fn dont_block_on_mochid() {
    // SAFETY: fstat fills `stat`, and fcntl only reads and sets stdout's
    // status flags.
    unsafe {
        let mut stat: libc::stat = std::mem::zeroed();
        if libc::fstat(libc::STDOUT_FILENO, &raw mut stat) != 0
            || stat.st_mode & libc::S_IFMT != libc::S_IFIFO
        {
            return;
        }
        let flags = libc::fcntl(libc::STDOUT_FILENO, libc::F_GETFL);
        if flags >= 0 {
            libc::fcntl(libc::STDOUT_FILENO, libc::F_SETFL, flags | libc::O_NONBLOCK);
        }
    }
}

/// Locks the session and waits for the right password. Returns the exit
/// code: [`exit::UNLOCKED`] only once it's unlocked.
pub fn run(config: Config, marker: Option<std::path::PathBuf>) -> i32 {
    STARTED.get_or_init(Instant::now);
    dont_block_on_mochid();
    let Some(user) = auth::user() else {
        report("refused", Some("can't tell who runs the lock"));
        return exit::UNSAFE;
    };
    if !auth::has_service(&config.pam_service) {
        let reason = format!(
            "there is no PAM service {:?} in {}, so the screen could never be unlocked",
            config.pam_service,
            auth::config_dir().display()
        );
        report("refused", Some(&reason));
        return exit::UNSAFE;
    }

    let Ok(connection) = Connection::connect_to_env() else {
        report("broken", Some("can't reach the compositor"));
        return exit::BROKEN;
    };
    let Ok((globals, queue)) = registry_queue_init::<Lock>(&connection) else {
        report("broken", Some("can't read the compositor's globals"));
        return exit::BROKEN;
    };
    let qh = queue.handle();
    let Ok(mut event_loop) = EventLoop::<Lock>::try_new() else {
        report("broken", Some("can't start the event loop"));
        return exit::BROKEN;
    };
    let (Ok(compositor), Ok(shm)) = (
        CompositorState::bind(&globals, &qh),
        Shm::bind(&globals, &qh),
    ) else {
        report(
            "broken",
            Some("the compositor lacks wl_compositor or wl_shm"),
        );
        return exit::BROKEN;
    };
    let Ok(pool) = SlotPool::new(1, &shm) else {
        report("broken", Some("can't share memory with the compositor"));
        return exit::BROKEN;
    };
    let (checks, results) = channel::channel::<(u64, Result<Granted, Refused>)>();

    let session_state = SessionLockState::new(&globals, &qh);
    let mut lock = Lock {
        connection: connection.clone(),
        registry: RegistryState::new(&globals),
        outputs: OutputState::new(&globals, &qh),
        seats: SeatState::new(&globals, &qh),
        compositor,
        shm,
        pool,
        session: None,
        surfaces: Vec::new(),
        keyboard: None,
        loop_handle: event_loop.handle(),
        state: State::default(),
        face: Face::new(&config),
        clock: face::clock(&config.hours),
        config,
        user,
        checks,
        checking: None,
        checks_made: 0,
        secured: false,
        marker,
        exit: None,
        renderer: None,
        cursor_shapes: CursorShapeManager::bind(&globals, &qh).ok(),
        pointer: None,
        cursor: None,
        drawn: HashMap::new(),
        pushed: Instant::now(),
        backgrounds: serde_json::Value::Null,
        scenes: HashMap::new(),
    };

    // Each monitor's background, made before locking, at once: the
    // compositor blanks the screens from the moment a lock is asked for, so
    // they'd be blank for as long as this takes.
    let mut queue = queue;
    if queue.roundtrip(&mut lock).is_ok() {
        lock.prepare_scenes();
    }

    // Before anything draws.
    let Ok(session) = session_state.lock(&qh) else {
        report("refused", Some("the compositor has no ext-session-lock-v1"));
        return exit::REFUSED;
    };
    lock.session = Some(session);
    for output in lock.outputs.outputs() {
        lock.cover(&output, &qh);
    }

    // The renderer, once the lock is asked for: until it draws, the lock
    // draws its own face.
    if let Some(settings) = lock.config.renderer.clone().filter(renderer::usable) {
        match Renderer::new(settings, lock.config.theme.clone()) {
            Ok(renderer) => {
                timing("renderer started");
                lock.renderer = Some(renderer);
            }
            Err(error) => report("warning", Some(&error)),
        }
    }
    lock.push();
    let (lines, input) = channel::channel::<String>();
    std::thread::Builder::new()
        .name("stdin".into())
        .spawn(move || {
            use std::io::BufRead;
            for line in std::io::stdin().lock().lines().map_while(Result::ok) {
                if lines.send(line).is_err() {
                    break;
                }
            }
        })
        .ok();

    let inserted = WaylandSource::new(connection, queue)
        .insert(event_loop.handle())
        .is_ok()
        && event_loop
            .handle()
            .insert_source(results, |event, (), lock| {
                if let channel::Event::Msg((number, result)) = event {
                    lock.checked(number, result);
                }
            })
            .is_ok()
        && event_loop
            .handle()
            .insert_source(input, |event, (), lock| {
                if let channel::Event::Msg(line) = event {
                    lock.input(&line);
                }
            })
            .is_ok()
        && event_loop
            .handle()
            .insert_source(Timer::from_duration(FRAME), |_, (), lock| {
                lock.frame();
                TimeoutAction::ToDuration(FRAME)
            })
            .is_ok()
        && event_loop
            .handle()
            .insert_source(
                Timer::from_duration(Duration::from_secs(1)),
                |_, (), lock| {
                    lock.tick();
                    TimeoutAction::ToDuration(Duration::from_secs(1))
                },
            )
            .is_ok();
    if !inserted {
        report("broken", Some("can't watch the compositor"));
        return exit::BROKEN;
    }
    // The renderer's display as soon as it has something, not only every
    // frame: its first frame waits on many round trips.
    if let Some(renderer) = &mut lock.renderer
        && let Ok(fds) = renderer.display.fds()
    {
        for fd in fds {
            let _ = event_loop.handle().insert_source(
                Generic::new(fd, Interest::READ, Mode::Level),
                |_, _, lock| {
                    if let Some(renderer) = &mut lock.renderer {
                        renderer.serve();
                    }
                    Ok(PostAction::Continue)
                },
            );
        }
    }

    while lock.exit.is_none() {
        if event_loop.dispatch(None, &mut lock).is_err() {
            report("broken", Some("lost the compositor"));
            return exit::BROKEN;
        }
    }
    lock.exit.unwrap_or(exit::BROKEN)
}

struct Covered {
    surface: SessionLockSurface,
    output: wl_output::WlOutput,
    /// In logical pixels, once the compositor said.
    size: Option<(u32, u32)>,
}

struct Lock {
    connection: Connection,
    registry: RegistryState,
    outputs: OutputState,
    seats: SeatState,
    compositor: CompositorState,
    shm: Shm,
    pool: SlotPool,
    session: Option<SessionLock>,
    surfaces: Vec<Covered>,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    loop_handle: LoopHandle<'static, Lock>,
    state: State,
    face: Face,
    clock: Clock,
    config: Config,
    user: String,
    checks: Sender<(u64, Result<Granted, Refused>)>,
    /// The check PAM has now, by its number, and since when: one that takes
    /// longer than [`CHECK_WAIT`] is given up on.
    checking: Option<(u64, Instant)>,
    /// How many checks there were, to number them.
    checks_made: u64,
    /// The compositor said `locked`: only then do keys count.
    secured: bool,
    /// Where to say a lock is on, with this process's id, for mochid to find
    /// it again after a restart: written on `locked`, removed on unlocking.
    marker: Option<std::path::PathBuf>,
    exit: Option<i32>,
    renderer: Option<Renderer>,
    cursor_shapes: Option<CursorShapeManager>,
    pointer: Option<wl_pointer::WlPointer>,
    cursor: Option<WpCursorShapeDeviceV1>,
    /// What each monitor shows now.
    drawn: HashMap<String, Drawn>,
    /// When the renderer was last told the lock's state.
    pushed: Instant,
    /// A background for each monitor, by its name, from mochid: what each
    /// showed before locking, blurred.
    backgrounds: serde_json::Value,
    /// Each monitor's scene, by its name, for the lock to draw itself while
    /// the renderer gets ready, and under its own face.
    scenes: HashMap<String, Scene>,
}

/// A monitor's background, made once: scaling it is slow.
struct Scene {
    path: Option<std::path::PathBuf>,
    pixmap: tiny_skia::Pixmap,
    /// The same, as the surface takes it.
    bgra: Vec<u8>,
}

impl Scene {
    fn new(path: Option<std::path::PathBuf>, pixmap: tiny_skia::Pixmap) -> Self {
        let bgra = Face::bgra(&pixmap);
        Self { path, pixmap, bgra }
    }
}

impl Lock {
    /// A lock surface on a monitor, for as long as it's there.
    fn cover(&mut self, output: &wl_output::WlOutput, qh: &QueueHandle<Self>) {
        let Some(session) = &self.session else {
            return;
        };
        if self
            .surfaces
            .iter()
            .any(|covered| &covered.output == output)
        {
            return;
        }
        let surface = self.compositor.create_surface(qh);
        let surface = session.create_lock_surface(surface, output, qh);
        self.surfaces.push(Covered {
            surface,
            output: output.clone(),
            size: None,
        });
    }

    fn scale(&self, output: &wl_output::WlOutput) -> i32 {
        self.outputs
            .info(output)
            .map_or(1, |info| info.scale_factor.max(1))
    }

    fn name(&self, output: &wl_output::WlOutput) -> Option<String> {
        self.outputs.info(output).and_then(|info| info.name)
    }

    /// What a monitor shows: the renderer's last frame when it has one of
    /// the right size that isn't stale, nothing but the background while
    /// the renderer starts and nothing's typed yet, and else the lock's own
    /// face.
    fn source(&self, name: Option<&str>, pixels: (u32, u32)) -> Source {
        let Some(renderer) = &self.renderer else {
            return Source::Face;
        };
        let ready = name.is_some_and(|name| renderer.is_ready(name));
        let frame = name.and_then(|name| renderer.display.server.frames.get(name));
        if ready
            && let Some(frame) = frame
            && (frame.width, frame.height) == pixels
            && (frame.at >= self.pushed || self.pushed.elapsed() < STALE)
        {
            return Source::Renderer;
        }
        // While it gets ready, the background alone, as it will be under
        // it; the lock's own face once something's typed, or when it takes
        // too long.
        let quiet = self.state.typed() == 0 && self.state.message.is_none();
        if !ready
            && quiet
            && renderer
                .started()
                .is_some_and(|since| since.elapsed() < READY_WAIT)
        {
            return Source::Background;
        }
        Source::Face
    }

    /// Tells the renderer the lock's state: how many characters, never
    /// which.
    fn push(&mut self) {
        let (phase, wait) = match self.state.phase {
            Phase::Typing => ("typing", 0),
            Phase::Checking => ("checking", 0),
            Phase::Waiting(until) => (
                "waiting",
                until.saturating_duration_since(Instant::now()).as_secs() + 1,
            ),
        };
        let state = serde_json::json!({
            "typed": self.state.typed(),
            "phase": phase,
            "wait": wait,
            "message": self.state.message,
            "capsLock": self.state.caps_lock,
            "failures": self.state.failures,
            "user": self.user,
            "hours": self.config.hours,
            "background": self.config.background,
            "backgrounds": self.backgrounds,
        });
        if let Some(renderer) = &mut self.renderer {
            renderer.state("lock", state);
        }
        self.pushed = Instant::now();
    }

    /// Something the renderer shows changed.
    fn changed(&mut self) {
        self.push();
        self.draw_all();
    }

    /// Every frame's worth of time: the renderer's display, its commands,
    /// and its new frames onto the lock's surfaces.
    fn frame(&mut self) {
        let Some(renderer) = &mut self.renderer else {
            return;
        };
        for asked in renderer.poll() {
            report_command(&asked);
        }
        for index in 0..self.surfaces.len() {
            let covered = &self.surfaces[index];
            let Some((width, height)) = covered.size else {
                continue;
            };
            let Some(name) = self.name(&covered.output) else {
                continue;
            };
            let scale = self.scale(&covered.output) as u32;
            let wanted = match self.source(Some(&name), (width * scale, height * scale)) {
                Source::Renderer => self
                    .renderer
                    .as_ref()
                    .and_then(|renderer| renderer.display.server.frames.get(&name))
                    .map(|frame| Drawn::Frame(frame.at)),
                Source::Background => Some(Drawn::Background),
                Source::Face => Some(Drawn::Face),
            };
            if wanted.is_some() && self.drawn.get(&name) != wanted.as_ref() {
                self.draw(index);
            }
        }
    }

    /// A line from mochid: the theme, or a state the renderer may show.
    fn input(&mut self, line: &str) {
        let Ok(message) = serde_json::from_str::<serde_json::Value>(line) else {
            return;
        };
        if message["type"] == "backgrounds" && message["backgrounds"].is_object() {
            self.backgrounds = message["backgrounds"].clone();
            self.push();
            self.draw_all();
            return;
        }
        let Some(renderer) = &mut self.renderer else {
            return;
        };
        match message["type"].as_str() {
            Some("theme") => renderer.theme(message["theme"].clone()),
            Some("state") => {
                // Any module's, which mochid sends for the lock screen's
                // widgets, but the lock's own: that one is this process's.
                if let Some(module) = message["module"].as_str()
                    && module != "lock"
                {
                    renderer.state(module, message["state"].clone());
                }
            }
            _ => {}
        }
    }

    /// The background a monitor has, as mochid made it: its own when there
    /// is one, else the one for all.
    fn backdrop_path(&self, name: Option<&str>) -> Option<std::path::PathBuf> {
        name.and_then(|name| self.backgrounds[name].as_str())
            .map(std::path::PathBuf::from)
            .or_else(|| self.config.background.clone())
    }

    /// Makes every monitor's scene the compositor told about, each on a
    /// thread of its own.
    fn prepare_scenes(&mut self) {
        let wanted: Vec<_> = self
            .outputs
            .outputs()
            .filter_map(|output| {
                let info = self.outputs.info(&output)?;
                let (width, height) = info.logical_size?;
                let scale = info.scale_factor.max(1);
                let size = face::Size {
                    width: u32::try_from(width * scale).ok()?,
                    height: u32::try_from(height * scale).ok()?,
                    scale: scale as f32,
                };
                let name = info.name?;
                let path = self.backdrop_path(Some(&name));
                Some((name, size, path))
            })
            .collect();
        // Threads of their own, waited on for SCENE_WAIT at most: a
        // background that can't be read in time never holds the lock back.
        // One that's late is made again when its monitor is drawn.
        let (made, scenes) = std::sync::mpsc::channel();
        let count = wanted.len();
        for (name, size, path) in wanted {
            let made = made.clone();
            let palette = self.face.palette;
            let spawned = std::thread::Builder::new()
                .name("lock-scene".into())
                .spawn(move || {
                    let image = path
                        .as_ref()
                        .and_then(|path| tiny_skia::Pixmap::load_png(path).ok());
                    if let Some(pixmap) = palette.scene(size, image.as_ref()) {
                        let _ = made.send((name, Scene::new(path, pixmap)));
                    }
                });
            if spawned.is_err() {
                return;
            }
        }
        drop(made);
        let deadline = Instant::now() + SCENE_WAIT;
        for _ in 0..count {
            let left = deadline.saturating_duration_since(Instant::now());
            let Ok((name, scene)) = scenes.recv_timeout(left) else {
                break;
            };
            self.scenes.insert(name, scene);
        }
        timing("backgrounds made");
    }

    /// Makes a monitor's scene when it has none yet, or its background or
    /// its size changed.
    fn make_scene(&mut self, name: &str, size: face::Size) {
        let path = self.backdrop_path(Some(name));
        if self.scenes.get(name).is_some_and(|scene| {
            scene.path == path
                && (scene.pixmap.width(), scene.pixmap.height()) == (size.width, size.height)
        }) {
            return;
        }
        let image = path
            .as_ref()
            .and_then(|path| tiny_skia::Pixmap::load_png(path).ok());
        if let Some(pixmap) = self.face.scene(size, image.as_ref()) {
            self.scenes
                .insert(name.to_owned(), Scene::new(path, pixmap));
        }
    }

    fn draw_all(&mut self) {
        for index in 0..self.surfaces.len() {
            self.draw(index);
        }
    }

    fn draw(&mut self, index: usize) {
        let Some(covered) = self.surfaces.get(index) else {
            return;
        };
        let Some((width, height)) = covered.size else {
            return;
        };
        let scale = self.scale(&covered.output);
        let (pixel_width, pixel_height) = (width * scale as u32, height * scale as u32);
        let stride = pixel_width as i32 * 4;
        let name = self.name(&covered.output);
        let source = self.source(name.as_deref(), (pixel_width, pixel_height));
        let size = face::Size {
            width: pixel_width,
            height: pixel_height,
            scale: scale as f32,
        };
        if source != Source::Renderer
            && let Some(name) = &name
        {
            self.make_scene(name, size);
        }
        let scene = name.as_ref().and_then(|name| self.scenes.get(name));
        let Ok((buffer, canvas)) = self.pool.create_buffer(
            pixel_width as i32,
            pixel_height as i32,
            stride,
            wl_shm::Format::Argb8888,
        ) else {
            return;
        };
        match (source, &self.renderer, &name, scene) {
            (Source::Renderer, Some(renderer), Some(name), _) => {
                if !matches!(self.drawn.get(name), Some(Drawn::Frame(_))) {
                    timing(&format!("renderer's first frame on {name}"));
                }
                let frame = &renderer.display.server.frames[name];
                canvas.copy_from_slice(&frame.pixels);
                self.drawn.insert(name.clone(), Drawn::Frame(frame.at));
            }
            (Source::Background, _, Some(name), Some(scene))
                if scene.bgra.len() == canvas.len() =>
            {
                canvas.copy_from_slice(&scene.bgra);
                self.drawn.insert(name.clone(), Drawn::Background);
            }
            _ => {
                self.face.draw(
                    size,
                    &self.state,
                    &self.clock,
                    Instant::now(),
                    scene.map(|scene| &scene.pixmap),
                    canvas,
                );
                if let Some(name) = name {
                    self.drawn.insert(name, Drawn::Face);
                }
            }
        }
        let surface = self.surfaces[index].surface.wl_surface();
        surface.set_buffer_scale(scale);
        surface.damage_buffer(0, 0, pixel_width as i32, pixel_height as i32);
        if buffer.attach_to(surface).is_ok() {
            surface.commit();
        }
    }

    fn key(&mut self, event: &KeyEvent, modifiers: Modifiers) {
        if !self.secured {
            return;
        }
        let key = match event.keysym {
            Keysym::Return | Keysym::KP_Enter => Key::Enter,
            Keysym::BackSpace if modifiers.ctrl => Key::Clear,
            Keysym::BackSpace => Key::Backspace,
            Keysym::Escape => Key::Clear,
            Keysym::u | Keysym::U if modifiers.ctrl => Key::Clear,
            // Shortcuts type nothing.
            _ if modifiers.ctrl || modifiers.alt || modifiers.logo => return,
            _ => match &event.utf8 {
                Some(text) if !text.is_empty() => Key::Text(text.clone()),
                _ => return,
            },
        };
        match self.state.key(key, Instant::now()) {
            Effect::Nothing => {}
            Effect::Redraw => self.changed(),
            Effect::Check(password) => {
                self.changed();
                let (service, user) = (self.config.pam_service.clone(), self.user.clone());
                let checks = self.checks.clone();
                self.checks_made += 1;
                let number = self.checks_made;
                let started = std::thread::Builder::new()
                    .name("pam".into())
                    .spawn(move || {
                        let _ = checks.send((number, auth::check(&service, &user, password)));
                    });
                if started.is_ok() {
                    self.checking = Some((number, Instant::now()));
                } else {
                    self.state
                        .refused(vec!["Couldn't check the password".into()], Instant::now());
                    self.changed();
                }
            }
        }
    }

    /// What PAM said. A check given up on still unlocks when it says yes,
    /// since the password was right; its no is old news.
    fn checked(&mut self, number: u64, result: Result<Granted, Refused>) {
        match result {
            Ok(granted) => self.unlock(granted),
            Err(_) if self.checking.is_none_or(|(now, _)| now != number) => {}
            Err(refused) => {
                self.checking = None;
                self.state.refused(refused.messages, Instant::now());
                self.changed();
            }
        }
    }

    /// The only way the screen unlocks: with what PAM granted.
    fn unlock(&mut self, _granted: Granted) {
        if let Some(mut renderer) = self.renderer.take() {
            renderer.stop();
        }
        if let Some(session) = self.session.take() {
            session.unlock();
        }
        // The unlock reaches the compositor before this process goes.
        let _ = self.connection.roundtrip();
        if let Some(marker) = &self.marker {
            let _ = std::fs::remove_file(marker);
        }
        report("unlocked", None);
        self.exit = Some(exit::UNLOCKED);
    }

    fn tick(&mut self) {
        let clock = face::clock(&self.config.hours);
        let changed = clock.time != self.clock.time || clock.date != self.clock.date;
        self.clock = clock;
        // A check PAM never answers, like one waiting on a network that's
        // gone, mustn't leave the field closed for good.
        if let Some((_, since)) = self.checking
            && since.elapsed() >= CHECK_WAIT
        {
            self.checking = None;
            self.state.gave_up();
            self.changed();
        }
        let waited = self.state.tick(Instant::now());
        let waiting = matches!(self.state.phase, Phase::Waiting(_));
        if waited || waiting {
            self.push();
        }
        if changed || waited || waiting {
            self.draw_all();
        }
    }
}

impl SessionLockHandler for Lock {
    fn locked(&mut self, _: &Connection, _: &QueueHandle<Self>, _: SessionLock) {
        timing("locked");
        self.secured = true;
        if let Some(marker) = &self.marker {
            let written = marker
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| {
                    let partial = marker.with_extension("partial");
                    std::fs::write(&partial, std::process::id().to_string())?;
                    std::fs::rename(partial, marker)
                });
            if let Err(error) = written {
                report(
                    "warning",
                    Some(&format!("can't write {}: {error}", marker.display())),
                );
            }
        }
        report("locked", None);
        self.draw_all();
    }

    fn finished(&mut self, _: &Connection, _: &QueueHandle<Self>, _: SessionLock) {
        // Refused, most often because another locker holds the lock. Not
        // unlocked: the compositor decides that, and says so to whoever
        // holds it.
        self.session = None;
        report(
            "refused",
            Some(if self.secured {
                "the compositor ended the lock"
            } else {
                "the compositor refused the lock: another locker may hold it"
            }),
        );
        self.exit = Some(exit::REFUSED);
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: SessionLockSurface,
        configure: SessionLockSurfaceConfigure,
        _: u32,
    ) {
        let Some(index) = self
            .surfaces
            .iter()
            .position(|covered| covered.surface.wl_surface() == surface.wl_surface())
        else {
            return;
        };
        self.surfaces[index].size = Some(configure.new_size);
        // The renderer's monitor follows this one.
        let output = self.surfaces[index].output.clone();
        if let (Some(name), Some(renderer)) = (self.name(&output), &mut self.renderer) {
            let scale = self
                .outputs
                .info(&output)
                .map_or(1, |info| info.scale_factor);
            renderer
                .display
                .server
                .screen(&name, configure.new_size, scale);
        }
        self.draw(index);
    }
}

impl OutputHandler for Lock {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }

    // A monitor plugged in while locked is covered too.
    fn new_output(&mut self, _: &Connection, qh: &QueueHandle<Self>, output: wl_output::WlOutput) {
        self.cover(&output, qh);
    }

    fn update_output(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        output: wl_output::WlOutput,
    ) {
        if let Some(index) = self
            .surfaces
            .iter()
            .position(|covered| covered.output == output)
        {
            self.draw(index);
        }
    }

    fn output_destroyed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        output: wl_output::WlOutput,
    ) {
        if let (Some(name), Some(renderer)) = (self.name(&output), &mut self.renderer) {
            renderer.display.server.forget(&name);
            self.drawn.remove(&name);
        }
        self.surfaces.retain(|covered| covered.output != output);
    }
}

impl CompositorHandler for Lock {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        _: i32,
    ) {
        if let Some(index) = self
            .surfaces
            .iter()
            .position(|covered| covered.surface.wl_surface() == surface)
        {
            self.draw(index);
        }
    }

    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }

    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {}

    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }

    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
}

impl SeatHandler for Lock {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seats
    }

    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}

    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        // The pointer, for the renderer's buttons, like play and pause.
        if capability == Capability::Pointer && self.pointer.is_none() {
            if let Ok(pointer) = self.seats.get_pointer(qh, &seat) {
                self.cursor = self
                    .cursor_shapes
                    .as_ref()
                    .map(|shapes| shapes.get_shape_device(&pointer, qh));
                self.pointer = Some(pointer);
            }
            return;
        }
        if capability != Capability::Keyboard || self.keyboard.is_some() {
            return;
        }
        // Held keys repeat, like Backspace.
        let keyboard = self.seats.get_keyboard_with_repeat(
            qh,
            &seat,
            None,
            self.loop_handle.clone(),
            Box::new(|lock: &mut Lock, _, event| {
                let modifiers = lock.modifiers();
                lock.key(&event, modifiers);
            }),
        );
        self.keyboard = keyboard.ok();
    }

    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Keyboard
            && let Some(keyboard) = self.keyboard.take()
        {
            keyboard.release();
        }
        if capability == Capability::Pointer
            && let Some(pointer) = self.pointer.take()
        {
            self.cursor = None;
            pointer.release();
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl Lock {
    /// The modifiers held, as the face last heard.
    fn modifiers(&self) -> Modifiers {
        MODIFIERS.with(std::cell::Cell::get)
    }
}

thread_local! {
    // The keyboard's modifiers, kept apart from `Lock` so the repeat
    // callback can read them.
    static MODIFIERS: std::cell::Cell<Modifiers> = std::cell::Cell::new(Modifiers::default());
}

impl KeyboardHandler for Lock {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: &wl_surface::WlSurface,
        _: u32,
        _: &[u32],
        _: &[Keysym],
    ) {
    }

    fn leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: &wl_surface::WlSurface,
        _: u32,
    ) {
    }

    fn press_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        let modifiers = self.modifiers();
        self.key(&event, modifiers);
    }

    fn repeat_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        let modifiers = self.modifiers();
        self.key(&event, modifiers);
    }

    fn release_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        _: KeyEvent,
    ) {
    }

    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        modifiers: Modifiers,
        _: RawModifiers,
        _: u32,
    ) {
        MODIFIERS.with(|held| held.set(modifiers));
        if self.state.caps_lock != modifiers.caps_lock {
            self.state.caps_lock = modifiers.caps_lock;
            self.changed();
        }
    }
}

impl ShmHandler for Lock {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for Lock {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState, SeatState];
}

delegate_compositor!(Lock);
delegate_output!(Lock);
delegate_seat!(Lock);
delegate_keyboard!(Lock);
delegate_pointer!(Lock);
delegate_shm!(Lock);
delegate_session_lock!(Lock);
delegate_registry!(Lock);

impl PointerHandler for Lock {
    /// The pointer over a lock surface goes to the renderer's panel on the
    /// same monitor; the keyboard never does.
    fn pointer_frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        for event in events {
            let output = self
                .surfaces
                .iter()
                .find(|covered| covered.surface.wl_surface() == &event.surface)
                .map(|covered| covered.output.clone());
            let name = output.as_ref().and_then(|output| self.name(output));
            if let PointerEventKind::Enter { serial } = event.kind
                && let Some(cursor) = &self.cursor
            {
                cursor.set_shape(serial, Shape::Default);
            }
            let Some(renderer) = &mut self.renderer else {
                continue;
            };
            let server = &mut renderer.display.server;
            let (x, y) = event.position;
            match event.kind {
                PointerEventKind::Enter { .. } => {
                    if let Some(name) = &name {
                        server.pointer_motion(name, x, y, 0);
                    }
                }
                PointerEventKind::Motion { time } => {
                    if let Some(name) = &name {
                        server.pointer_motion(name, x, y, time);
                    }
                }
                PointerEventKind::Press { time, button, .. } => {
                    server.pointer_button(button, true, time);
                }
                PointerEventKind::Release { time, button, .. } => {
                    server.pointer_button(button, false, time);
                }
                PointerEventKind::Leave { .. } => server.pointer_left(0),
                PointerEventKind::Axis { .. } => {}
            }
        }
    }
}
