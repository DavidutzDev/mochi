//! The connection to mochid (`Daemon.qml`). Everything the interface shows
//! comes from here, and the daemon sends all of it again after every
//! reconnect, so nothing has to survive a restart. See `docs/protocol.md`.
//!
//! A reader thread connects to `$MOCHI_SOCKET`, says `hello` as the UI, parses
//! each line and hands it to the foreground, which applies it to the
//! [`Daemon`] global. It retries every 500 ms while disconnected.
//!
//! Views read through `cx.daemon()` and re-render on what they watch, so one
//! module's `state` doesn't redraw every view:
//!
//! ```ignore
//! fn new(.., cx: &mut Context<Self>) -> Self {
//!     Daemon::watch_state("media", cx);
//!     Daemon::on_live("audio", cx, |this, value, cx| { .. });
//!     ..
//! }
//! fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
//!     let media: Media = payload_or_default(cx.daemon().state("media"));
//!     ..
//!     .on_click(cx.listener(|_, _, _, cx| cx.daemon().command("media", "toggle", ["now"])))
//! }
//! ```

use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use gpui::{
    App, AppContext as _, Context, Entity, EventEmitter, Global, SharedString, Subscription,
};
use serde_json::Value;

pub use mochi_protocol::{
    API, Activity, ActivityId, Area, Arrangement, Bubble, BubbleId, Click, ClientMessage,
    Contribution, DaemonMessage, EventKind, Overflow, Role, Scroll, Stacking,
};

use crate::outputs::{self, Outputs};
use crate::theme;
use crate::view::WindowInfo;

/// How long to wait between connection attempts.
const RETRY: Duration = Duration::from_millis(500);

/// The environment variable naming a file that gets every line the UI sends.
pub const TRACE_ENV: &str = "MOCHI_UI_TRACE";

// ---------------------------------------------------------------------------
// Lines in.

/// One line from the daemon.
#[derive(Debug, Clone, PartialEq)]
pub enum Incoming {
    /// Boxed: a message is far bigger than the other variants.
    Message(Box<DaemonMessage>),
    /// Valid JSON with a `type` the UI doesn't know.
    Unknown(String),
    /// Not a message: broken JSON, or a known type with the wrong fields.
    Malformed { line: String, error: String },
}

/// The message types `Daemon.qml` handles, and the replies a UI connection
/// never gets but `DaemonMessage` has.
const KNOWN_TYPES: [&str; 17] = [
    "hello",
    "modules",
    "contributions",
    "state",
    "live",
    "present",
    "bubbles",
    "theme",
    "ok",
    "output",
    "status",
    "actions",
    "error",
    "profiling",
    "covered",
    "reload_views",
    "frames",
];

/// Parse one line, with or without its newline.
pub fn parse_line(line: &str) -> Incoming {
    let line = line.trim_end_matches(['\n', '\r']);
    let error = match serde_json::from_str::<DaemonMessage>(line) {
        Ok(message) => return Incoming::Message(Box::new(message)),
        Err(error) => error.to_string(),
    };
    let malformed = || Incoming::Malformed {
        line: line.to_owned(),
        error: error.clone(),
    };
    let Ok(value) = serde_json::from_str::<Value>(line) else {
        return malformed();
    };
    // mochi-lock's control socket greets with `{"type":"hello","api":1}`,
    // no version.
    if value.get("type").and_then(Value::as_str) == Some("hello")
        && value.get("version").is_none()
        && let Some(api) = value
            .get("api")
            .and_then(Value::as_u64)
            .and_then(|api| u32::try_from(api).ok())
    {
        return Incoming::Message(Box::new(DaemonMessage::Hello {
            api,
            version: String::new(),
        }));
    }
    match value.get("type").and_then(Value::as_str) {
        Some(kind) if !KNOWN_TYPES.contains(&kind) => Incoming::Unknown(kind.to_owned()),
        _ => malformed(),
    }
}

// ---------------------------------------------------------------------------
// The state, as plain data.

/// Every bubble and how the areas draw them (the `bubbles` message).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BubbleSet {
    /// In drawing order. Consecutive bubbles with the same area and group
    /// share a pill.
    pub bubbles: Vec<Bubble>,
    /// The areas with more bubbles than fit.
    pub overflow: Vec<Overflow>,
    /// How stacked areas behave, when any area stacks.
    pub stack: Option<Stacking>,
    /// How each area draws its bubbles; areas left out lay them apart.
    pub arrangements: HashMap<Area, Arrangement>,
    /// How long the pointer rests on a bubble before its tooltip shows; 0
    /// for never.
    pub tooltip_ms: u64,
}

/// What the daemon said, kept as `Daemon.qml` keeps it. Pure data: no gpui.
#[derive(Debug, Clone, Default)]
pub struct DaemonState {
    /// True once the daemon answered our hello.
    pub ready: bool,
    /// The daemon's version, from its hello.
    pub version: Option<String>,
    /// Enabled module ids.
    pub modules: Vec<String>,
    /// What modules offer each other.
    pub contributions: Vec<Contribution>,
    /// The latest published state per module id.
    pub states: HashMap<String, Value>,
    /// How many states each module sent, to know when one changed.
    pub versions: HashMap<String, u64>,
    /// Each output's activity, in the order outputs first got one. The
    /// empty name stands for every output.
    pub activities: Vec<(String, Option<Activity>)>,
    pub bubbles: BubbleSet,
    /// Design tokens, or `None` until the daemon sends them.
    pub theme: Option<mochi_protocol::Theme>,
    /// The outputs a fullscreen window covers.
    pub covered_outputs: Vec<String>,
    /// The outputs whose desktops windows hide.
    pub covered_desktops: Vec<String>,
    /// Whether mochid profiles: windows count their frames meanwhile.
    pub profiling: bool,
    /// The island holding the keyboard, for a panel, by output.
    pub focused_output: Option<String>,
    /// The island under the pointer, by output.
    pub pointed_output: Option<String>,
}

/// What a message changed, so only what watches it redraws.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    None,
    /// `ready`, `modules`, `contributions`, `covered`, `profiling`, focus.
    Session,
    State(String),
    /// The activity for this output, `""` for every output.
    Activity(String),
    Bubbles,
    Theme,
    /// A passing value, never kept.
    Live {
        module: String,
        value: Value,
    },
    /// Reload the views and say hello again.
    ReloadViews,
}

impl DaemonState {
    /// Apply one message, as `Daemon.handle` does.
    pub fn apply(&mut self, message: DaemonMessage) -> Change {
        match message {
            DaemonMessage::Hello { api, version } => {
                if api != API {
                    log::warn!("the daemon speaks api {api}, the UI speaks {API}");
                }
                self.ready = true;
                self.version = Some(version);
                Change::Session
            }
            DaemonMessage::ReloadViews => Change::ReloadViews,
            DaemonMessage::Modules { modules } => {
                self.modules = modules;
                Change::Session
            }
            DaemonMessage::Contributions { contributions } => {
                self.contributions = contributions;
                Change::Session
            }
            DaemonMessage::State { module, state } => {
                self.states.insert(module.clone(), state);
                *self.versions.entry(module.clone()).or_default() += 1;
                Change::State(module)
            }
            DaemonMessage::Live { module, value } => Change::Live { module, value },
            DaemonMessage::Present {
                activity, output, ..
            } => {
                // The output's island, or every one's before they have names.
                let key = output.unwrap_or_default();
                match self.activities.iter_mut().find(|(have, _)| *have == key) {
                    Some((_, slot)) => *slot = activity,
                    None => self.activities.push((key.clone(), activity)),
                }
                Change::Activity(key)
            }
            DaemonMessage::Bubbles {
                bubbles,
                overflow,
                stack,
                arrangements,
                tooltip_ms,
            } => {
                self.bubbles = BubbleSet {
                    bubbles,
                    overflow,
                    stack,
                    arrangements: arrangements
                        .into_iter()
                        .map(|entry| (entry.area, entry.arrangement))
                        .collect(),
                    tooltip_ms: tooltip_ms.unwrap_or(0),
                };
                Change::Bubbles
            }
            DaemonMessage::Theme { theme } => {
                self.theme = Some(*theme);
                Change::Theme
            }
            DaemonMessage::Covered { outputs, desktops } => {
                self.covered_outputs = outputs;
                self.covered_desktops = desktops;
                Change::Session
            }
            DaemonMessage::Profiling { on } => {
                self.profiling = on;
                Change::Session
            }
            // Answers to commands views send; views don't wait for them.
            DaemonMessage::Ok | DaemonMessage::Output { .. } => Change::None,
            DaemonMessage::Error { code, message } => {
                log::warn!("{}: {message}", error_code(code));
                Change::None
            }
            DaemonMessage::Status { .. } => {
                log::warn!("unknown message type status");
                Change::None
            }
            DaemonMessage::Actions { .. } => {
                log::warn!("unknown message type actions");
                Change::None
            }
        }
    }

    /// The connection dropped: mochid says these again once it's back.
    /// Everything else stays until it does.
    pub fn disconnected(&mut self) -> Change {
        self.ready = false;
        self.covered_outputs.clear();
        self.covered_desktops.clear();
        self.profiling = false;
        Change::Session
    }

    /// The latest published state of `module`.
    pub fn state(&self, module: &str) -> Option<&Value> {
        self.states.get(module).filter(|value| !value.is_null())
    }

    fn slot(&self, output: &str) -> Option<&Activity> {
        self.activities
            .iter()
            .find(|(have, _)| have == output)
            .and_then(|(_, activity)| activity.as_ref())
    }

    /// The activity the island of `output` shows: its own, or every
    /// output's.
    pub fn activity_for(&self, output: &str) -> Option<&Activity> {
        self.slot(output).or_else(|| self.slot(""))
    }

    /// The contributions for `target`, of `kind`, in order.
    pub fn offered(&self, target: &str, kind: &str) -> Vec<&Contribution> {
        let mut offered: Vec<&Contribution> = self
            .contributions
            .iter()
            .filter(|entry| entry.target == target && entry.kind == kind)
            .collect();
        offered.sort_by_key(|entry| entry.order);
        offered
    }

    /// Whether a view in `window` can be seen: the window is shown and no
    /// fullscreen window covers its output, unless it's drawn over them,
    /// nor, for the desktop's own window, the windows on it.
    pub fn shows(&self, window: &WindowInfo) -> bool {
        let output = window.output.as_ref();
        if !window.visible() {
            return false;
        }
        if !window.over_fullscreen() && self.covered_outputs.iter().any(|have| have == output) {
            return false;
        }
        !(window.under_windows() && self.covered_desktops.iter().any(|have| have == output))
    }

    /// Where `event(kind)` goes: the activity of the island with the
    /// keyboard, or else the one under the pointer, or else the first shown.
    pub fn event_message(&self, kind: EventKind) -> Option<ClientMessage> {
        let output = self
            .focused_output
            .as_deref()
            .or(self.pointed_output.as_deref());
        if let Some(output) = output {
            return event_message(self.activity_for(output), kind, output);
        }
        let (output, activity) = self
            .activities
            .iter()
            .find_map(|(output, activity)| activity.as_ref().map(|activity| (output, activity)))?;
        event_message(Some(activity), kind, output)
    }
}

/// `eventFor`: something that happened to `activity` on the island of
/// `output`, which the daemon ignores unless it's still shown there.
pub fn event_message(
    activity: Option<&Activity>,
    kind: EventKind,
    output: &str,
) -> Option<ClientMessage> {
    let activity = activity?;
    Some(ClientMessage::Event {
        activity: activity.id,
        kind,
        output: (!output.is_empty()).then(|| output.to_owned()),
        click: None,
    })
}

fn error_code(code: mochi_protocol::ErrorCode) -> String {
    serde_json::to_value(code)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_else(|| format!("{code:?}"))
}

// ---------------------------------------------------------------------------
// The socket.

/// What the reader thread tells the foreground.
#[derive(Debug)]
enum LinkEvent {
    Connected,
    Line(Incoming, Arrival),
    Disconnected,
}

/// When a line came in, for `MOCHI_UI_PERF`.
#[derive(Debug, Clone, Copy)]
struct Arrival {
    at: Instant,
    parse: Duration,
    bytes: usize,
}

/// A message's type and, for a state, its module: what `MOCHI_UI_PERF`
/// logs.
fn message_kind(message: &DaemonMessage) -> String {
    match message {
        DaemonMessage::State { module, .. } => format!("state {module}"),
        DaemonMessage::Live { module, .. } => format!("live {module}"),
        DaemonMessage::Present { output, .. } => {
            format!("present {}", output.as_deref().unwrap_or("*"))
        }
        other => serde_json::to_value(other)
            .ok()
            .and_then(|value| value.get("type")?.as_str().map(str::to_owned))
            .unwrap_or_else(|| "message".into()),
    }
}

/// The write side of the connection, shared with the reader thread.
#[derive(Debug, Default)]
struct Link {
    writer: Mutex<Option<UnixStream>>,
    trace: Mutex<Option<File>>,
    /// Reconnect at once after the next disconnect, for `reload_views`.
    restart: AtomicBool,
}

impl Link {
    /// Write one message, if connected. Like QML, a message sent while
    /// disconnected is dropped.
    fn send(&self, message: &ClientMessage) {
        let line = match mochi_protocol::encode(message) {
            Ok(line) => line,
            Err(error) => {
                log::error!("could not encode {message:?}: {error}");
                return;
            }
        };
        let mut writer = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(stream) = writer.as_mut() else {
            log::debug!(
                "not connected, dropped {}",
                String::from_utf8_lossy(&line).trim_end()
            );
            return;
        };
        if let Err(error) = stream.write_all(&line).and_then(|()| stream.flush()) {
            log::warn!("could not write to the daemon: {error}");
            return;
        }
        drop(writer);
        let mut trace = self.trace.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(file) = trace.as_mut() {
            let _ = file.write_all(&line);
        }
    }

    /// Drop the connection; the reader thread connects again at once.
    fn restart(&self) {
        self.restart.store(true, Ordering::SeqCst);
        let writer = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(stream) = writer.as_ref() {
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
    }
}

fn run_link(path: PathBuf, link: Arc<Link>, events: async_channel::Sender<LinkEvent>) {
    loop {
        if let Ok(stream) = UnixStream::connect(&path) {
            if !serve(stream, &link, &events) {
                return;
            }
            if link.restart.swap(false, Ordering::SeqCst) {
                continue;
            }
        }
        std::thread::sleep(RETRY);
    }
}

/// Talk on one connection until it drops. Returns false once the foreground
/// is gone.
fn serve(stream: UnixStream, link: &Link, events: &async_channel::Sender<LinkEvent>) -> bool {
    let writer = match stream.try_clone() {
        Ok(writer) => writer,
        Err(error) => {
            log::warn!("could not use the daemon's socket: {error}");
            return true;
        }
    };
    let _ = writer.set_write_timeout(Some(Duration::from_secs(2)));
    *link.writer.lock().unwrap_or_else(PoisonError::into_inner) = Some(writer);
    link.restart.store(false, Ordering::SeqCst);
    link.send(&ClientMessage::Hello {
        api: API,
        role: Role::Ui,
    });
    if events.send_blocking(LinkEvent::Connected).is_err() {
        return false;
    }

    let mut reader = BufReader::new(stream);
    let mut line = Vec::new();
    let alive = loop {
        line.clear();
        let limit = mochi_protocol::MAX_LINE as u64 + 1;
        match (&mut reader).take(limit).read_until(b'\n', &mut line) {
            Ok(0) => break true,
            Ok(_) if line.len() > mochi_protocol::MAX_LINE => {
                log::warn!(
                    "the daemon sent a line over {} bytes",
                    mochi_protocol::MAX_LINE
                );
                break true;
            }
            Ok(_) => {
                let at = Instant::now();
                let text = String::from_utf8_lossy(&line);
                log::trace!("< {}", text.trim_end());
                let parsed = parse_line(&text);
                let arrival = Arrival {
                    at,
                    parse: at.elapsed(),
                    bytes: line.len(),
                };
                if events
                    .send_blocking(LinkEvent::Line(parsed, arrival))
                    .is_err()
                {
                    break false;
                }
            }
            Err(error) => {
                log::debug!("lost the daemon: {error}");
                break true;
            }
        }
    };
    *link.writer.lock().unwrap_or_else(PoisonError::into_inner) = None;
    alive && events.send_blocking(LinkEvent::Disconnected).is_ok()
}

// ---------------------------------------------------------------------------
// The global views read.

/// Re-renders whoever observes it. One per watched piece of state.
#[derive(Debug, Default)]
pub struct Signal;

/// Something that happened to the connection.
#[derive(Debug, Clone, PartialEq)]
pub enum DaemonEvent {
    Connected,
    /// The daemon answered hello.
    Ready {
        version: String,
    },
    Disconnected,
    /// The shell directory has new views: reload them. The connection starts
    /// over and says hello again by itself.
    ReloadViews,
}

/// Emits [`DaemonEvent`]s.
#[derive(Debug, Default)]
pub struct Events;

impl EventEmitter<DaemonEvent> for Events {}

/// A passing value from a module, like the audio meters' levels, many times
/// a second. Not kept: views that want it listen with [`Daemon::on_live`].
#[derive(Debug, Clone, PartialEq)]
pub struct Live {
    pub module: String,
    pub value: Value,
}

/// Emits [`Live`] values.
#[derive(Debug, Default)]
pub struct LiveHub;

impl EventEmitter<Live> for LiveHub {}

#[derive(Debug, Default)]
struct Signals {
    session: Option<Entity<Signal>>,
    bubbles: Option<Entity<Signal>>,
    states: HashMap<String, Entity<Signal>>,
    activities: HashMap<String, Entity<Signal>>,
    live: Option<Entity<LiveHub>>,
    events: Option<Entity<Events>>,
}

/// The daemon client, as a gpui global. See the module docs.
#[derive(Debug, Default)]
pub struct Daemon {
    state: DaemonState,
    link: Option<Arc<Link>>,
    signals: Signals,
    /// When the last `present` message arrived on the connection's thread.
    presented: Option<Instant>,
}

impl Global for Daemon {}

/// `cx.daemon()`, for views.
pub trait DaemonExt {
    fn daemon(&self) -> &Daemon;
}

impl DaemonExt for App {
    fn daemon(&self) -> &Daemon {
        self.try_global::<Daemon>().unwrap_or_else(|| unconnected())
    }
}

fn unconnected() -> &'static Daemon {
    thread_local! {
        static UNCONNECTED: &'static Daemon = Box::leak(Box::default());
    }
    UNCONNECTED.with(|daemon| *daemon)
}

/// Connect to the daemon at `socket` (`$MOCHI_SOCKET`) and keep the
/// [`Daemon`] global current. Without a socket the UI stays unconnected.
pub fn connect(socket: Option<&Path>, cx: &mut App) {
    let mut daemon = Daemon::default();
    daemon.signals.session = Some(cx.new(|_| Signal));
    daemon.signals.bubbles = Some(cx.new(|_| Signal));
    daemon.signals.live = Some(cx.new(|_| LiveHub));
    daemon.signals.events = Some(cx.new(|_| Events));

    let Some(socket) = socket else {
        log::error!(
            "{} is not set: not connecting to the daemon",
            mochi_protocol::SOCKET_ENV
        );
        cx.set_global(daemon);
        return;
    };

    let link = Arc::new(Link::default());
    if let Some(path) = std::env::var_os(TRACE_ENV).filter(|path| !path.is_empty()) {
        match OpenOptions::new().create(true).append(true).open(&path) {
            Ok(file) => *link.trace.lock().unwrap_or_else(PoisonError::into_inner) = Some(file),
            Err(error) => log::warn!("could not open {}: {error}", Path::new(&path).display()),
        }
    }
    daemon.link = Some(link.clone());
    cx.set_global(daemon);

    let (sender, receiver) = async_channel::unbounded();
    let path = socket.to_owned();
    let spawned = std::thread::Builder::new()
        .name("mochi-daemon".into())
        .spawn(move || run_link(path, link, sender));
    if let Err(error) = spawned {
        log::error!("could not start the daemon connection: {error}");
        return;
    }
    cx.spawn(async move |cx| {
        while let Ok(event) = receiver.recv().await {
            cx.update(|cx| handle(event, cx));
        }
    })
    .detach();
}

fn handle(event: LinkEvent, cx: &mut App) {
    match event {
        LinkEvent::Connected => {
            log::info!("connected to the daemon");
            emit(DaemonEvent::Connected, cx);
        }
        LinkEvent::Disconnected => {
            log::info!("lost the daemon, connecting again");
            let change = cx.global_mut::<Daemon>().state.disconnected();
            dispatch(change, cx);
            emit(DaemonEvent::Disconnected, cx);
        }
        LinkEvent::Line(Incoming::Message(message), arrival) => {
            let hello = matches!(*message, DaemonMessage::Hello { .. });
            let kind = crate::perf::enabled().then(|| message_kind(&message));
            let started = Instant::now();
            if matches!(*message, DaemonMessage::Present { .. }) {
                cx.global_mut::<Daemon>().presented = Some(arrival.at);
            }
            let change = cx.global_mut::<Daemon>().state.apply(*message);
            dispatch(change, cx);
            if let Some(kind) = kind {
                let took = started.elapsed();
                if took >= Duration::from_millis(1) || arrival.parse >= Duration::from_millis(1) {
                    crate::perf!(
                        "daemon {kind}: {} bytes, parsed in {:.2} ms, waited {:.2} ms, handled in {:.2} ms",
                        arrival.bytes,
                        crate::perf::ms(arrival.parse),
                        crate::perf::ms(started - arrival.at - arrival.parse),
                        crate::perf::ms(took),
                    );
                }
            }
            if hello {
                let version = cx.daemon().state.version.clone().unwrap_or_default();
                emit(DaemonEvent::Ready { version }, cx);
            }
        }
        LinkEvent::Line(Incoming::Unknown(kind), _) => {
            log::warn!("unknown message type {kind}");
        }
        LinkEvent::Line(Incoming::Malformed { line, error }, _) => {
            let mut shown: String = line.chars().take(200).collect();
            if shown.len() < line.len() {
                shown.push_str("...");
            }
            log::warn!("malformed message from the daemon ({error}): {shown}");
        }
    }
}

fn notify(signal: Option<Entity<Signal>>, cx: &mut App) {
    if let Some(signal) = signal {
        signal.update(cx, |_, cx| cx.notify());
    }
}

fn dispatch(change: Change, cx: &mut App) {
    let signals = &cx.daemon().signals;
    match change {
        Change::None => {}
        Change::Session => notify(signals.session.clone(), cx),
        Change::Bubbles => notify(signals.bubbles.clone(), cx),
        Change::State(module) => notify(signals.states.get(&module).cloned(), cx),
        Change::Activity(output) => notify(signals.activities.get(&output).cloned(), cx),
        Change::Theme => {
            let tokens = cx.daemon().state.theme.clone();
            theme::set_tokens(tokens.as_ref(), cx);
        }
        Change::Live { module, value } => {
            if let Some(hub) = signals.live.clone() {
                hub.update(cx, |_, cx| cx.emit(Live { module, value }));
            }
        }
        Change::ReloadViews => {
            log::info!("the daemon has new views: reloading and saying hello again");
            emit(DaemonEvent::ReloadViews, cx);
            if let Some(link) = &cx.daemon().link {
                link.restart();
            }
        }
    }
}

fn emit(event: DaemonEvent, cx: &mut App) {
    if let Some(events) = cx.daemon().signals.events.clone() {
        events.update(cx, |_, cx| cx.emit(event));
    }
}

/// The signal for `key` in one of the maps, made on first use.
fn keyed_signal(
    cx: &mut App,
    key: &str,
    map: fn(&mut Signals) -> &mut HashMap<String, Entity<Signal>>,
) -> Entity<Signal> {
    if !cx.has_global::<Daemon>() {
        cx.set_global(Daemon::default());
    }
    if let Some(signal) = map(&mut cx.global_mut::<Daemon>().signals).get(key) {
        return signal.clone();
    }
    let signal = cx.new(|_| Signal);
    map(&mut cx.global_mut::<Daemon>().signals).insert(key.to_owned(), signal.clone());
    signal
}

fn fixed_signal<T: 'static + Default>(
    cx: &mut App,
    slot: fn(&mut Signals) -> &mut Option<Entity<T>>,
) -> Entity<T> {
    if !cx.has_global::<Daemon>() {
        cx.set_global(Daemon::default());
    }
    if let Some(signal) = slot(&mut cx.global_mut::<Daemon>().signals) {
        return signal.clone();
    }
    let signal = cx.new(|_| T::default());
    *slot(&mut cx.global_mut::<Daemon>().signals) = Some(signal.clone());
    signal
}

fn observe<V: 'static>(signal: &Entity<Signal>, cx: &mut Context<V>) {
    cx.observe(signal, |_, _, cx| cx.notify()).detach();
}

impl Daemon {
    /// The protocol version the UI speaks.
    pub const API: u32 = API;

    // Reads.

    /// Everything the daemon said, as plain data.
    pub fn snapshot(&self) -> &DaemonState {
        &self.state
    }

    /// When the last `present` message arrived from the daemon: for
    /// `MOCHI_UI_PERF`, the start of what an island change costs.
    pub fn presented_at(&self) -> Option<Instant> {
        self.presented
    }

    /// Whether the daemon answered hello.
    pub fn ready(&self) -> bool {
        self.state.ready
    }

    /// The daemon's version, once it said hello.
    pub fn version(&self) -> Option<&str> {
        self.state.version.as_deref()
    }

    /// Enabled module ids.
    pub fn modules(&self) -> &[String] {
        &self.state.modules
    }

    /// Whether a module (or a plugin) is enabled.
    pub fn has_module(&self, module: &str) -> bool {
        self.state.modules.iter().any(|have| have == module)
    }

    /// What modules offer each other.
    pub fn contributions(&self) -> &[Contribution] {
        &self.state.contributions
    }

    /// The contributions for `target`, of `kind`, in order.
    pub fn offered(&self, target: &str, kind: &str) -> Vec<&Contribution> {
        self.state.offered(target, kind)
    }

    /// The latest state `module` published, or `None`. Parse it with
    /// `payload::payload_or_default`.
    pub fn state(&self, module: &str) -> Option<&Value> {
        self.state.state(module)
    }

    /// A number that changes with each state `module` publishes: a view that
    /// parses a large one keeps what it made until then.
    pub fn state_version(&self, module: &str) -> u64 {
        self.state.versions.get(module).copied().unwrap_or_default()
    }

    /// The activity the island of `output` shows.
    pub fn activity_for(&self, output: &str) -> Option<&Activity> {
        self.state.activity_for(output)
    }

    /// Every output's activity, in the order they first got one.
    pub fn activities(&self) -> &[(String, Option<Activity>)] {
        &self.state.activities
    }

    /// The island holding the keyboard, by output.
    pub fn focused_output(&self) -> Option<&str> {
        self.state.focused_output.as_deref()
    }

    /// The island under the pointer, by output.
    pub fn pointed_output(&self) -> Option<&str> {
        self.state.pointed_output.as_deref()
    }

    /// Whether mochid profiles: windows count their frames meanwhile.
    pub fn profiling(&self) -> bool {
        self.state.profiling
    }

    /// The outputs a fullscreen window covers.
    pub fn covered_outputs(&self) -> &[String] {
        &self.state.covered_outputs
    }

    /// The outputs whose desktops windows hide.
    pub fn covered_desktops(&self) -> &[String] {
        &self.state.covered_desktops
    }

    /// Whether a view in `window` can be seen. What only decorates, like a
    /// wave, moves only then.
    pub fn shows(&self, window: &WindowInfo) -> bool {
        self.state.shows(window)
    }

    /// Every bubble in drawing order.
    pub fn bubbles(&self) -> &[Bubble] {
        &self.state.bubbles.bubbles
    }

    /// The areas with more bubbles than fit.
    pub fn overflow(&self) -> &[Overflow] {
        &self.state.bubbles.overflow
    }

    /// How stacked areas behave, when any area stacks.
    pub fn bubble_stack(&self) -> Option<Stacking> {
        self.state.bubbles.stack
    }

    /// How each area that doesn't lay its bubbles apart draws them.
    pub fn arrangements(&self) -> &HashMap<Area, Arrangement> {
        &self.state.bubbles.arrangements
    }

    /// How `area` draws its bubbles.
    pub fn arrangement(&self, area: Area) -> Arrangement {
        self.state
            .bubbles
            .arrangements
            .get(&area)
            .copied()
            .unwrap_or_default()
    }

    /// How long the pointer rests on a bubble before its tooltip shows; 0
    /// for never.
    pub fn bubble_tooltip_ms(&self) -> u64 {
        self.state.bubbles.tooltip_ms
    }

    /// The design tokens the daemon sent. Views read `cx.theme()` instead.
    pub fn theme_tokens(&self) -> Option<&mochi_protocol::Theme> {
        self.state.theme.as_ref()
    }

    /// The real monitors.
    pub fn screens(cx: &App) -> Vec<SharedString> {
        Outputs::screens(cx)
    }

    /// The monitors Mochi made, named `MOCHI-<module>`.
    pub fn virtual_screens(cx: &App) -> Vec<SharedString> {
        Outputs::virtual_screens(cx)
    }

    /// Whether `output` is one Mochi made.
    pub fn is_virtual(output: &str) -> bool {
        outputs::is_virtual(output)
    }

    // Watching.

    /// Re-render `V` when `ready`, `modules`, `contributions`, `covered`,
    /// `profiling` or the focused or pointed output change.
    pub fn watch_session<V: 'static>(cx: &mut Context<V>) {
        let signal = fixed_signal(cx, |signals| &mut signals.session);
        observe(&signal, cx);
    }

    /// Re-render `V` when `module` publishes a state.
    pub fn watch_state<V: 'static>(module: &str, cx: &mut Context<V>) {
        let signal = keyed_signal(cx, module, |signals| &mut signals.states);
        observe(&signal, cx);
    }

    /// Re-render `V` when what [`Daemon::activity_for`] gives for `output`
    /// may change: that output's activity or every output's.
    pub fn watch_activity<V: 'static>(output: &str, cx: &mut Context<V>) {
        for key in [output, ""] {
            let signal = keyed_signal(cx, key, |signals| &mut signals.activities);
            observe(&signal, cx);
            if output.is_empty() {
                break;
            }
        }
    }

    /// Re-render `V` when the bubbles change.
    pub fn watch_bubbles<V: 'static>(cx: &mut Context<V>) {
        let signal = fixed_signal(cx, |signals| &mut signals.bubbles);
        observe(&signal, cx);
    }

    /// Call `f` with every passing value `module` sends.
    pub fn on_live<V: 'static>(
        module: &str,
        cx: &mut Context<V>,
        f: impl Fn(&mut V, &Value, &mut Context<V>) + 'static,
    ) {
        let hub = fixed_signal(cx, |signals| &mut signals.live);
        let module = module.to_owned();
        cx.subscribe(&hub, move |view, _, live: &Live, cx| {
            if live.module == module {
                f(view, &live.value, cx);
            }
        })
        .detach();
    }

    /// Call `f` on connection events, for as long as the subscription is kept.
    pub fn subscribe(
        cx: &mut App,
        mut f: impl FnMut(&DaemonEvent, &mut App) + 'static,
    ) -> Subscription {
        let events = fixed_signal(cx, |signals| &mut signals.events);
        cx.subscribe(&events, move |_, event: &DaemonEvent, cx| f(event, cx))
    }

    /// Call `f` whenever the session changes (see [`Daemon::watch_session`]),
    /// for as long as the subscription is kept. For code outside a view.
    pub fn observe_session(cx: &mut App, f: impl Fn(&mut App) + 'static) -> Subscription {
        let signal = fixed_signal(cx, |signals| &mut signals.session);
        cx.observe(&signal, move |_, cx| f(cx))
    }

    /// Like [`Daemon::observe_session`], for the activity of `output` (or
    /// `""` for every output's slot only).
    pub fn observe_activity(
        output: &str,
        cx: &mut App,
        f: impl Fn(&mut App) + 'static,
    ) -> Subscription {
        let signal = keyed_signal(cx, output, |signals| &mut signals.activities);
        cx.observe(&signal, move |_, cx| f(cx))
    }

    /// Like [`Daemon::observe_session`], for the bubbles.
    pub fn observe_bubbles(cx: &mut App, f: impl Fn(&mut App) + 'static) -> Subscription {
        let signal = fixed_signal(cx, |signals| &mut signals.bubbles);
        cx.observe(&signal, move |_, cx| f(cx))
    }

    // Set by the shell windows.

    /// The island holding the keyboard now, or none.
    pub fn set_focused_output(output: Option<&str>, cx: &mut App) {
        Self::set_output(cx, output, |state| &mut state.focused_output);
    }

    /// The island under the pointer now, or none.
    pub fn set_pointed_output(output: Option<&str>, cx: &mut App) {
        Self::set_output(cx, output, |state| &mut state.pointed_output);
    }

    /// The island of `output` lost the keyboard: clear the focused output if
    /// it is still that one.
    pub fn release_focused_output(output: &str, cx: &mut App) {
        if cx.daemon().focused_output() == Some(output) {
            Self::set_focused_output(None, cx);
        }
    }

    /// The pointer left the island of `output`.
    pub fn release_pointed_output(output: &str, cx: &mut App) {
        if cx.daemon().pointed_output() == Some(output) {
            Self::set_pointed_output(None, cx);
        }
    }

    fn set_output(
        cx: &mut App,
        output: Option<&str>,
        field: fn(&mut DaemonState) -> &mut Option<String>,
    ) {
        if !cx.has_global::<Daemon>() {
            cx.set_global(Daemon::default());
        }
        let slot = field(&mut cx.global_mut::<Daemon>().state);
        if slot.as_deref() == output {
            return;
        }
        *slot = output.map(str::to_owned);
        let signal = cx.daemon().signals.session.clone();
        notify(signal, cx);
    }

    // Writes.

    /// Send any message, such as `frames` or `profile`. Dropped while
    /// disconnected.
    pub fn send(&self, message: &ClientMessage) {
        if let Some(link) = &self.link {
            link.send(message);
        }
    }

    /// Report something that happened to the activity a view belongs to: the
    /// panel with the keyboard, or the one under the pointer.
    pub fn event(&self, kind: EventKind) {
        if let Some(message) = self.state.event_message(kind) {
            self.send(&message);
        }
    }

    /// Report something that happened to `activity` on the island of
    /// `output` (empty when not known).
    pub fn event_for(&self, activity: Option<&Activity>, kind: EventKind, output: &str) {
        if let Some(message) = event_message(activity, kind, output) {
            self.send(&message);
        }
    }

    /// A click outside the island closed `activity` on the island of
    /// `output`; the daemon passes `click` on to the window under it.
    pub fn outside_click(&self, activity: Option<&Activity>, output: &str, click: Click) {
        let Some(activity) = activity else {
            return;
        };
        self.send(&ClientMessage::Event {
            activity: activity.id,
            kind: EventKind::Outside,
            output: Some(output.to_owned()),
            click: Some(click),
        });
    }

    /// A scroll the island caught that belongs to the window under it,
    /// without closing anything. `click` has `scroll` set.
    pub fn pass_on(&self, click: Click) {
        self.send(&ClientMessage::PassOn { click });
    }

    pub fn bubble_click(&self, bubble: BubbleId) {
        self.send(&ClientMessage::BubbleClick { bubble });
    }

    /// A click on an area's "+N": the daemon lists its hidden bubbles.
    pub fn overflow_click(&self, area: Area) {
        self.send(&ClientMessage::OverflowClick { area });
    }

    /// Run a module action, for example from a button in a view.
    pub fn command<S: Into<String>>(
        &self,
        module: &str,
        action: &str,
        args: impl IntoIterator<Item = S>,
    ) {
        self.send(&ClientMessage::Command {
            module: module.to_owned(),
            action: action.to_owned(),
            args: args.into_iter().map(Into::into).collect(),
        });
    }

    /// Whether `plugin` is loaded, for the registry's override filter.
    pub fn plugin_loaded(plugin: &str, cx: &App) -> bool {
        cx.daemon().has_module(plugin)
    }

    /// One line about what the daemon said, for logs.
    pub fn summary(&self) -> String {
        let state = &self.state;
        let activities: Vec<String> = state
            .activities
            .iter()
            .map(|(output, activity)| {
                let shown = activity.as_ref().map_or_else(
                    || "nothing".to_owned(),
                    |activity| format!("{}/{}", activity.module, activity.view),
                );
                format!("{output:?}: {shown}")
            })
            .collect();
        format!(
            "{}, {} modules, {} contributions, {} states, activities {{{}}}, {} bubbles, theme {}, covered {:?}, profiling {}",
            if state.ready { "ready" } else { "not ready" },
            state.modules.len(),
            state.contributions.len(),
            state.states.len(),
            activities.join(", "),
            state.bubbles.bubbles.len(),
            if state.theme.is_some() {
                "set"
            } else {
                "default"
            },
            state.covered_outputs,
            state.profiling,
        )
    }
}

#[cfg(test)]
mod tests;
