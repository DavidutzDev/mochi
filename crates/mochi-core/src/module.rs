//! The interface every module implements, builtin or plugin.
//!
//! A module runs as its own task. It talks to the daemon only through its
//! [`ModuleCtx`]: it publishes state, activities and bubbles, and receives
//! commands and events about its activities and bubbles. Every `ModuleCtx` call maps to one protocol message, which
//! is what lets an external plugin process stand in for a builtin module.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use mochi_compositor::Compositor;
use mochi_protocol::{ActionSpec, ActivityId, BubbleId, Contribution};
use serde::de::DeserializeOwned;
use serde_json::Value;
use tokio::sync::{mpsc, oneshot};

use crate::actions::Args;
use crate::arbiter::{ActivitySpec, EndReason};
use crate::bubbles::{BubbleHome, BubbleSpec};
use crate::contributions::ContributionSpec;
pub use mochi_protocol::spec::CallError;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

pub type ModuleError = Box<dyn std::error::Error + Send + Sync>;

pub trait Module: Send + 'static {
    /// Stable identifier: the name in `config.toml`, in `mochi ipc <module>`
    /// and in `modules/<id>/` for its views.
    fn id(&self) -> &'static str;

    /// The views the module names, which mochi-ui draws.
    fn assets(&self) -> Assets;

    /// The actions `mochi ipc <module> <action>` can run.
    fn actions(&self) -> Vec<ActionSpec> {
        Vec::new()
    }

    /// Its commented `[module.<id>]` section for the generated `config.toml`
    /// and the documentation: usually `include_str!("../settings.toml")`.
    /// Defaults go on lines like `# timeout_ms = 1500`; check them with
    /// [`crate::examples::check_module`] in a test.
    fn settings_example(&self) -> &'static str {
        ""
    }

    /// How its page in the settings panel reads, as a
    /// [`Page`](crate::options::Page): usually
    /// `include_str!("../panel.toml")`. Every option should be in it.
    fn settings_page(&self) -> &'static str {
        ""
    }

    /// Checks its `[module.<id>]` table the way `run` will read it, so a typo
    /// fails at startup or reload with the file and the key, not later.
    /// Usually `settings::<Settings>(table).map(drop)`.
    fn check_settings(&self, table: &toml::Table) -> Result<(), String> {
        match table.keys().next() {
            None => Ok(()),
            Some(key) => Err(format!("unknown setting `{key}`: this module has none")),
        }
    }

    /// The keys of its `[module.<id>]` table it applies while running. A
    /// reload that changes only these sends [`ModuleEvent::Reconfigured`]
    /// instead of restarting the module, so what it shows stays open.
    fn live_settings(&self) -> &'static [&'static str] {
        &[]
    }

    /// The programs it runs, given its `[module.<id>]` table, for `mochi
    /// doctor` to look for.
    fn needs(&self, _settings: &toml::Table) -> Vec<Need> {
        Vec::new()
    }

    /// The JSON schema of its `[module.<id>]` table, which the settings
    /// panel builds its rows from: usually
    /// `Some(options::schema_of::<Settings>())`, with the settings type
    /// deriving `JsonSchema`. `None` leaves the table to the panel's TOML
    /// editor.
    fn settings_schema(&self) -> Option<Value> {
        None
    }

    /// Where its bubbles go unless the user moves them, for the settings
    /// panel's bubble editor; `None` for a module without bubbles. Build
    /// the specs from the same value with [`BubbleSpec::at`].
    fn bubbles(&self) -> Option<BubbleHome> {
        None
    }

    /// What it offers other modules, like a page for the control center. Unused
    /// when the module it's for isn't enabled.
    fn contributions(&self) -> Vec<ContributionSpec> {
        Vec::new()
    }

    /// Runs the module until the daemon shuts down, which closes
    /// [`ModuleCtx::next_event`]. Returning early stops the module and
    /// withdraws its activities.
    fn run(self: Box<Self>, ctx: ModuleCtx) -> BoxFuture<'static, Result<(), ModuleError>>;
}

/// The modules whose panels take the keyboard, each with a `close` action:
/// see [`ModuleCtx::close_other_panels`].
pub const PANELS: [&str; 8] = [
    "control-center",
    "launcher",
    "clipboard",
    "audio",
    "tray",
    "emoji",
    "settings",
    "clock",
];

/// A program a module runs, and what for: what `mochi doctor` looks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Need {
    pub program: String,
    /// What doesn't work without it, like "Copy in the color picker".
    pub purpose: String,
    /// Without it, the module itself doesn't work, rather than one feature.
    pub required: bool,
}

impl Need {
    pub fn new(program: impl Into<String>, purpose: impl Into<String>) -> Self {
        Self {
            program: program.into(),
            purpose: purpose.into(),
            required: false,
        }
    }

    #[must_use]
    pub fn required(mut self) -> Self {
        self.required = true;
        self
    }
}

/// Reads a `[module.<id>]` table into a module's settings type.
pub fn settings<T: DeserializeOwned>(table: &toml::Table) -> Result<T, toml::de::Error> {
    toml::Value::Table(table.clone()).try_into()
}

/// The views a module names in its activities, bubbles and contributions.
///
/// A builtin module's views are compiled into mochi-ui, so the module lists
/// their names; a test in mochid checks each list against mochi-ui's
/// registry. A plugin's views are files in a directory, or native views its
/// own build of mochi-ui draws.
///
/// ```ignore
/// const VIEWS: &[&str] = &["Card", "Page"];
///
/// fn assets(&self) -> Assets {
///     Assets::Names(VIEWS)
/// }
/// ```
#[derive(Debug, Clone)]
pub enum Assets {
    /// A builtin module's views, by name.
    Names(&'static [&'static str]),
    /// A plugin's views directory, always linked, never copied, so edits
    /// hot-reload: `<View>.json` declarative views, and the views its native
    /// crate draws.
    Plugin {
        dir: PathBuf,
        /// The views its native view crate registers, which have no file.
        native: Vec<String>,
    },
}

impl Assets {
    /// A plugin's views in `dir`, with no native ones.
    pub fn plugin(dir: PathBuf) -> Self {
        Self::Plugin {
            dir,
            native: Vec::new(),
        }
    }

    /// Whether the view is there: one of the names, or for a plugin
    /// `<view>.json` or a native view.
    pub fn has_view(&self, view: &str) -> bool {
        match self {
            Self::Names(names) => names.contains(&view),
            Self::Plugin { dir, native } => {
                native.iter().any(|name| name == view) || dir.join(format!("{view}.json")).is_file()
            }
        }
    }
}

/// Hands out activity and bubble ids that are unique across all modules.
#[derive(Debug, Clone, Default)]
pub struct ActivityIds(Arc<AtomicU64>);

impl ActivityIds {
    pub fn next(&self) -> ActivityId {
        ActivityId(self.0.fetch_add(1, Ordering::Relaxed) + 1)
    }
}

/// What a module asks the daemon to do.
#[derive(Debug)]
pub struct ModuleRequest {
    pub module: &'static str,
    pub request: Request,
}

#[derive(Debug)]
pub enum Request {
    PublishState(Value),
    /// A passing value for the views; see [`ModuleCtx::publish_live`].
    PublishLive(Value),
    Present {
        id: ActivityId,
        spec: ActivitySpec,
    },
    Update {
        id: ActivityId,
        payload: Value,
    },
    Withdraw {
        id: ActivityId,
    },
    ShowBubble {
        id: BubbleId,
        spec: BubbleSpec,
    },
    UpdateBubble {
        id: BubbleId,
        payload: Value,
    },
    HideBubble {
        id: BubbleId,
    },
    /// Sends it another module's state from now on.
    WatchState {
        module: String,
    },
    /// Pauses the island for everyone else, or resumes it: see
    /// [`ModuleCtx::pause_island`].
    PauseIsland(bool),
    /// Reads or changes the settings, for the settings panel.
    Settings {
        op: SettingsOp,
        reply: oneshot::Sender<Result<Value, String>>,
    },
    /// Runs another module's action.
    Call {
        module: String,
        action: String,
        args: Vec<String>,
        reply: oneshot::Sender<Result<Option<String>, CallError>>,
    },
}

/// What the settings panel asks the daemon. Paths start with the file:
/// `theme.colors.accent`, `config.module.osd.timeout_ms`.
#[derive(Debug, Clone, PartialEq)]
pub enum SettingsOp {
    /// Every section with its fields and their values: what
    /// [`ModuleEvent::Settings`] brings after each change.
    Snapshot,
    /// Sets an option, as the panel sends it; `null` unsets it.
    Set { path: String, value: Value },
    /// Drops the change to an option, or to every option of a section,
    /// back to what the files say.
    Reset { path: String },
    /// Moves, sorts, shows or hides modules' bubbles, as the bubble editor
    /// sends it: an object of module ids, each with the `[bubbles.<module>]`
    /// keys to change; `null` unsets one.
    Arrange { placements: Value },
    /// Drops every change the panel made, back to what the files say.
    Discard,
    /// A section as TOML, for its editor.
    Text { path: String },
    /// Replaces a section with the TOML its editor sends.
    Edit { path: String, text: String },
    /// Every option that isn't at its default, as `nix` or `toml`.
    Export { format: String },
    /// Tries values without keeping them: they apply, but stay in memory,
    /// and go on reload. `replace` drops what was being tried first.
    Preview {
        values: Vec<(String, Value)>,
        replace: bool,
    },
    /// Keeps what's being tried, as changes.
    Keep,
    /// Stops trying, back to the changes.
    Drop,
    /// Tries whole `config` and `theme` tables, like a bento's, in place of
    /// what was being tried.
    Try(crate::changes::Changes),
}

/// What the daemon tells a module.
#[derive(Debug)]
pub enum ModuleEvent {
    Command(ModuleCommand),
    /// A click on one of its activities that has no expanded view.
    Clicked(ActivityId),
    /// The pointer came onto one of its activities on the island, or left.
    Hovered {
        activity: ActivityId,
        hovered: bool,
    },
    /// One of its activities is gone for good.
    Ended {
        activity: ActivityId,
        reason: EndReason,
    },
    /// A click on one of its bubbles.
    BubbleClicked(BubbleId),
    /// A module it watches published state: see [`ModuleCtx::watch_state`].
    /// `Value::Null` when that module stopped.
    State {
        module: String,
        state: Value,
    },
    /// The settings changed: the new [`SettingsOp::Snapshot`]. Only the
    /// settings module gets it.
    Settings(Value),
    /// What the enabled modules offer this one, like the launcher's
    /// providers: every [`Contribution`] whose `target` is this module. Comes
    /// once at the start, then whenever a reload changes it.
    Offers(Vec<Contribution>),
    /// Its settings changed only in [`Module::live_settings`]: the whole
    /// new `[module.<id>]` table.
    Reconfigured(toml::Table),
}

/// What a module answers a command with: some output to hand back, or none.
pub type Reply = Result<Option<String>, String>;

/// A validated `mochi ipc` command. Answer it with [`ModuleCommand::reply`],
/// or [`ModuleCommand::answer`] to hand something back. A module may hold it
/// until the user decides; dropping it unanswered reports a failure to the
/// caller.
#[derive(Debug)]
pub struct ModuleCommand {
    pub action: String,
    pub args: Args,
    reply: oneshot::Sender<Reply>,
    caller: Option<u32>,
    shell: bool,
}

impl ModuleCommand {
    /// Returns the command and the receiver its reply arrives on.
    pub fn new(action: String, args: Args) -> (Self, oneshot::Receiver<Reply>) {
        let (reply, receiver) = oneshot::channel();
        (
            Self {
                action,
                args,
                reply,
                caller: None,
                shell: false,
            },
            receiver,
        )
    }

    /// Notes the process that sent it, by its id.
    #[must_use]
    pub fn from_process(mut self, pid: Option<u32>) -> Self {
        self.caller = pid;
        self
    }

    /// The process that wrote it on mochid's socket, as the kernel says
    /// (`SCM_CREDENTIALS`), so the process can't pretend to be another, nor
    /// write on a connection another process opened as that one; `None` for
    /// a call from another module, or when the kernel didn't say.
    pub fn caller(&self) -> Option<u32> {
        self.caller
    }

    /// Notes that the shell sent it: the UI mochid started.
    #[must_use]
    pub fn from_shell(mut self, shell: bool) -> Self {
        self.shell = shell;
        self
    }

    /// Whether the shell sent it: the UI mochid started, so what
    /// the user did on the island, not another program of theirs running
    /// `mochi ipc`. Saying hello as the UI isn't enough.
    pub fn is_from_shell(&self) -> bool {
        self.shell
    }

    pub fn reply(self, result: Result<(), String>) {
        self.send(result.map(|()| None));
    }

    /// Replies with output, which `mochi ipc` prints.
    pub fn answer(self, result: Result<String, String>) {
        self.send(result.map(Some));
    }

    fn send(self, reply: Reply) {
        // The caller may have disconnected; there is nobody left to tell.
        let _ = self.reply.send(reply);
    }
}

#[derive(Debug)]
pub struct ModuleCtx {
    module: &'static str,
    settings: toml::Table,
    compositor: Compositor,
    ids: ActivityIds,
    data_dir: PathBuf,
    session_dir: PathBuf,
    config_dir: Option<PathBuf>,
    config_file: Option<PathBuf>,
    socket: Option<PathBuf>,
    shell_dir: Option<PathBuf>,
    requests: mpsc::UnboundedSender<ModuleRequest>,
    events: mpsc::UnboundedReceiver<ModuleEvent>,
}

impl ModuleCtx {
    /// Creates the context for one module. The daemon keeps the returned
    /// sender to deliver the module's events.
    pub fn new(
        module: &'static str,
        settings: toml::Table,
        compositor: Compositor,
        ids: ActivityIds,
        data_dir: PathBuf,
        session_dir: PathBuf,
        requests: mpsc::UnboundedSender<ModuleRequest>,
    ) -> (Self, mpsc::UnboundedSender<ModuleEvent>) {
        let (sender, events) = mpsc::unbounded_channel();
        let ctx = Self {
            module,
            settings,
            compositor,
            ids,
            data_dir,
            session_dir,
            config_dir: None,
            config_file: None,
            shell_dir: None,
            socket: None,
            requests,
            events,
        };
        (ctx, sender)
    }

    /// Sets the directory `config.toml` is in, for modules with files of
    /// their own next to it.
    #[must_use]
    pub fn with_config_dir(mut self, dir: PathBuf) -> Self {
        self.config_dir = Some(dir);
        self
    }

    /// Sets the daemon's `config.toml` and socket, for modules that run
    /// `mochid` or `mochi` commands.
    #[must_use]
    pub fn with_daemon(mut self, config_file: PathBuf, socket: PathBuf) -> Self {
        self.config_file = Some(config_file);
        self.socket = Some(socket);
        self
    }

    /// Sets the shell directory the daemon writes for mochi-ui.
    #[must_use]
    pub fn with_shell_dir(mut self, dir: PathBuf) -> Self {
        self.shell_dir = Some(dir);
        self
    }

    /// The shell directory the daemon writes for mochi-ui: `fonts/`,
    /// `modules/<id>/` with a plugin's views or the files that override a
    /// builtin module's views, and `builtin/<id>/` with a plugin module's
    /// own views when another plugin overrides some. `None` in tests.
    pub fn shell_dir(&self) -> Option<&Path> {
        self.shell_dir.as_deref()
    }

    /// The `config.toml` the daemon reads, also when `mochid --config` names
    /// another file. `None` in tests.
    pub fn config_file(&self) -> Option<&Path> {
        self.config_file.as_deref()
    }

    /// The daemon's socket, for commands a module runs to reach it, as
    /// `MOCHI_SOCKET`. `None` in tests.
    pub fn socket(&self) -> Option<&Path> {
        self.socket.as_deref()
    }

    /// The directory `config.toml` is in, like `~/.config/mochi`, also when
    /// `mochid --config` names another file. `None` in tests.
    pub fn config_dir(&self) -> Option<&Path> {
        self.config_dir.as_deref()
    }

    pub fn module(&self) -> &'static str {
        self.module
    }

    /// The module's `[module.<id>]` table from `config.toml`. Fields missing
    /// there take their `Default` values when `T` uses `#[serde(default)]`.
    pub fn settings<T: DeserializeOwned>(&self) -> Result<T, toml::de::Error> {
        settings(&self.settings)
    }

    /// Workspaces and outputs, the same for every compositor. Check
    /// `state().backend` before relying on it: without a supported compositor
    /// the state stays empty.
    pub fn compositor(&self) -> &Compositor {
        &self.compositor
    }

    /// A directory only this module writes to, emptied when the daemon
    /// starts. For files views load, like images a module received as
    /// bytes. It lives in the runtime directory, so it never outlives the
    /// session.
    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    /// A directory only this module writes to that, unlike
    /// [`data_dir`](Self::data_dir), keeps its files when the daemon
    /// restarts. It lives in the runtime directory too, so they still go at
    /// logout. Created on first use.
    pub fn session_dir(&self) -> &Path {
        &self.session_dir
    }

    /// Replaces the module's state, which the UI can read from any view.
    pub fn publish_state(&self, state: Value) {
        self.send(Request::PublishState(state));
    }

    /// Sends the views a passing value that changes many times a second,
    /// like an audio meter's level. Unlike [`publish_state`](Self::publish_state)
    /// the daemon doesn't keep it, a reconnecting UI doesn't get it again, and
    /// the module's state stays as it was. Views read it from the `live`
    /// signal of `Daemon`.
    pub fn publish_live(&self, value: Value) {
        self.send(Request::PublishLive(value));
    }

    /// Submits an activity to the arbiter and returns its id at once. Whether
    /// and when it shows is up to the arbiter.
    pub fn present(&self, spec: ActivitySpec) -> ActivityId {
        let id = self.ids.next();
        self.send(Request::Present { id, spec });
        id
    }

    /// Replaces the payload of one of the module's activities.
    pub fn update(&self, id: ActivityId, payload: Value) {
        self.send(Request::Update { id, payload });
    }

    /// Removes one of the module's activities, shown or waiting.
    pub fn withdraw(&self, id: ActivityId) {
        self.send(Request::Withdraw { id });
    }

    /// Shows a bubble, or replaces the module's bubble with the same key in
    /// place. Returns its id at once.
    pub fn show_bubble(&self, spec: BubbleSpec) -> BubbleId {
        let id = BubbleId(self.ids.next().0);
        self.send(Request::ShowBubble { id, spec });
        id
    }

    /// Replaces the payload of one of the module's bubbles.
    pub fn update_bubble(&self, id: BubbleId, payload: Value) {
        self.send(Request::UpdateBubble { id, payload });
    }

    pub fn hide_bubble(&self, id: BubbleId) {
        self.send(Request::HideBubble { id });
    }

    /// Runs another module's action, with the same checks as `mochi ipc`.
    /// Fails with [`CallError::NotEnabled`] when that module isn't enabled,
    /// so a module can use another one when it's there and carry on when it
    /// isn't.
    ///
    /// The future doesn't borrow the context. Spawn it rather than awaiting
    /// it inside the event loop when the other module might call back: each
    /// would wait for the other.
    pub fn call(
        &self,
        module: &str,
        action: &str,
        args: &[&str],
    ) -> impl Future<Output = Result<(), CallError>> + Send + 'static {
        let answer = self.ask(module, action, args);
        async move { answer.await.map(drop) }
    }

    /// Like [`ModuleCtx::call`], and returns what the action answered with,
    /// like the output `mochi ipc` prints.
    pub fn ask(
        &self,
        module: &str,
        action: &str,
        args: &[&str],
    ) -> impl Future<Output = Result<Option<String>, CallError>> + Send + 'static {
        let (reply, answer) = oneshot::channel();
        self.send(Request::Call {
            module: module.to_owned(),
            action: action.to_owned(),
            args: args.iter().map(|arg| (*arg).to_owned()).collect(),
            reply,
        });
        async move {
            answer
                .await
                .unwrap_or_else(|_| Err(CallError::Failed("the daemon stopped".into())))
        }
    }

    /// Pauses the island for every other module, like the tour does: only
    /// this module's activities and bubbles show, and the others wait to
    /// show after `pause_island(false)`. Ends when the module stops.
    pub fn pause_island(&self, paused: bool) {
        self.send(Request::PauseIsland(paused));
    }

    /// Reads or changes the settings. The answer is the snapshot or the
    /// text the op asks for, or `null`.
    pub fn settings_op(
        &self,
        op: SettingsOp,
    ) -> impl Future<Output = Result<Value, String>> + Send + 'static {
        let (reply, answer) = oneshot::channel();
        self.send(Request::Settings { op, reply });
        async move {
            answer
                .await
                .unwrap_or_else(|_| Err("the daemon stopped".to_owned()))
        }
    }

    /// Closes every other panel: views that take the keyboard, of which
    /// only one can be open. Not awaited, as they close this one the same
    /// way.
    pub fn close_other_panels(&self) {
        for module in PANELS.iter().filter(|module| **module != self.module) {
            let close = self.call(module, "close", &[]);
            tokio::spawn(async move {
                match close.await {
                    Ok(()) | Err(CallError::NotEnabled(_)) => {}
                    Err(error) => tracing::warn!(%error, module, "could not close it"),
                }
            });
        }
    }

    /// Sends it `module`'s state as [`ModuleEvent::State`]: the latest at
    /// once, when there is one, then every change. Fine to call before that
    /// module starts, or when it isn't enabled.
    pub fn watch_state(&self, module: &str) {
        self.send(Request::WatchState {
            module: module.to_owned(),
        });
    }

    /// The next command or activity event. `None` once the daemon is
    /// shutting down.
    pub async fn next_event(&mut self) -> Option<ModuleEvent> {
        self.events.recv().await
    }

    fn send(&self, request: Request) {
        // Fails only while the daemon shuts down, when the request no longer
        // matters.
        let _ = self.requests.send(ModuleRequest {
            module: self.module,
            request,
        });
    }
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;
    use serde_json::json;

    use super::*;

    fn context(settings: &str) -> (ModuleCtx, mpsc::UnboundedReceiver<ModuleRequest>) {
        let (requests, received) = mpsc::unbounded_channel();
        let settings = toml::from_str(settings).unwrap();
        let (ctx, _events) = ModuleCtx::new(
            "clock",
            settings,
            Compositor::unsupported(),
            ActivityIds::default(),
            PathBuf::from("/nonexistent"),
            PathBuf::from("/nonexistent"),
            requests,
        );
        (ctx, received)
    }

    #[test]
    fn ids_are_unique_across_clones() {
        let ids = ActivityIds::default();
        let other = ids.clone();
        assert_eq!(ids.next(), ActivityId(1));
        assert_eq!(other.next(), ActivityId(2));
    }

    #[test]
    fn requests_are_tagged_with_the_module() {
        let (ctx, mut received) = context("");
        ctx.publish_state(json!({ "time": "12:00" }));
        let id = ctx.present(ActivitySpec::new("Pill"));
        ctx.withdraw(id);

        let first = received.try_recv().unwrap();
        assert_eq!(first.module, "clock");
        assert!(matches!(first.request, Request::PublishState(_)));
        assert!(
            matches!(received.try_recv().unwrap().request, Request::Present { id: sent, .. } if sent == id)
        );
        assert!(matches!(
            received.try_recv().unwrap().request,
            Request::Withdraw { .. }
        ));
    }

    #[test]
    fn settings_deserialize_with_defaults() {
        #[derive(Debug, Deserialize, Default, PartialEq)]
        #[serde(default, deny_unknown_fields)]
        struct Settings {
            format: String,
            seconds: bool,
        }

        let (ctx, _) = context("format = \"HH:mm\"");
        assert_eq!(
            ctx.settings::<Settings>().unwrap(),
            Settings {
                format: "HH:mm".into(),
                seconds: false
            }
        );

        let (ctx, _) = context("fromat = \"HH:mm\"");
        assert!(ctx.settings::<Settings>().is_err());
    }

    #[tokio::test]
    async fn commands_reach_the_module_and_replies_come_back() {
        let (requests, _received) = mpsc::unbounded_channel();
        let (mut ctx, events) = ModuleCtx::new(
            "clock",
            toml::Table::new(),
            Compositor::unsupported(),
            ActivityIds::default(),
            PathBuf::from("/nonexistent"),
            PathBuf::from("/nonexistent"),
            requests,
        );

        let (command, reply) = ModuleCommand::new("show".into(), Args::default());
        events.send(ModuleEvent::Command(command)).unwrap();

        let Some(ModuleEvent::Command(command)) = ctx.next_event().await else {
            panic!("expected a command");
        };
        assert_eq!(command.action, "show");
        command.reply(Err("nothing to show".into()));
        assert_eq!(reply.await.unwrap(), Err("nothing to show".to_owned()));
    }

    #[tokio::test]
    async fn dropping_a_command_is_visible_to_the_caller() {
        let (command, reply) = ModuleCommand::new("show".into(), Args::default());
        drop(command);
        assert!(reply.await.is_err());
    }

    #[tokio::test]
    async fn events_end_when_the_daemon_drops_its_sender() {
        let (requests, _received) = mpsc::unbounded_channel();
        let (mut ctx, events) = ModuleCtx::new(
            "clock",
            toml::Table::new(),
            Compositor::unsupported(),
            ActivityIds::default(),
            PathBuf::from("/nonexistent"),
            PathBuf::from("/nonexistent"),
            requests,
        );
        drop(events);
        assert!(ctx.next_event().await.is_none());
    }
}
