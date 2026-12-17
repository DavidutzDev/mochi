//! Mochi's interface, drawn with GPUI: the shell windows, the `mochi` module's
//! own views and the command line. `mochi_ui::run` is also the entry point of
//! a custom build with native plugin views (PLAN.md section 3).
//!
//! The command line is Quickshell's, so `mochid --quickshell` can start it
//! unchanged: `--path <shell_dir> --no-color`, with `MOCHI_SOCKET` and
//! `MOCHI_WATCH` in the environment.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;
use std::rc::Rc;

use clap::Parser;
use mochi_ui_kit::Registry;

mod anim;
mod bubbles;
mod chrome;
mod coverage;
mod desktop_window;
pub mod drag;
mod edge_reserve;
mod frame_counter;
mod island;
mod island_window;
mod measured;
mod mochi_views;
mod overlay;
mod screen_window;
mod shell;
pub mod views;

#[derive(Debug, Parser)]
#[command(
    name = "mochi-ui",
    version,
    about = "Mochi's interface, drawn with GPUI"
)]
struct Args {
    /// The shell directory mochid writes: fonts, declarative views and plugin
    /// views. Quickshell's flag of the same name.
    #[arg(long, value_name = "DIR")]
    path: Option<PathBuf>,

    /// Accepted for Quickshell's command line; the log never has color.
    #[arg(long)]
    no_color: bool,

    /// Print, by module, the QML views and whether a GPUI view is registered
    /// for each, then exit. With a module id, only that module.
    #[arg(long, value_name = "MODULE", num_args = 0..=1, default_missing_value = "")]
    coverage: Option<String>,
}

/// What the shell windows need from the command line and the environment.
#[derive(Debug, Clone)]
pub struct Options {
    /// `--path`: the shell directory, when given.
    pub shell_dir: Option<PathBuf>,
    /// `$MOCHI_SOCKET`: the daemon's socket.
    pub socket: Option<PathBuf>,
    /// `$MOCHI_WATCH=1`: reload declarative views when they change.
    pub watch: bool,
}

impl Options {
    fn from_env(args: &Args) -> Self {
        Self {
            shell_dir: args.path.clone(),
            socket: std::env::var_os(mochi_protocol::SOCKET_ENV).map(PathBuf::from),
            watch: std::env::var_os("MOCHI_WATCH").is_some_and(|value| value == "1"),
        }
    }
}

/// Every builtin view, registered.
pub fn registry() -> Registry {
    let mut registry = Registry::new();
    views::register(&mut registry);
    registry
}

/// Run `mochi-ui` with the process's command line. `extra` registers more
/// views (native plugin views and overrides) after the builtins.
pub fn run(extra: impl FnOnce(&mut Registry)) -> ExitCode {
    run_with(std::env::args_os(), extra)
}

/// [`run`] with a given command line.
pub fn run_with(
    args: impl IntoIterator<Item = impl Into<OsString> + Clone>,
    extra: impl FnOnce(&mut Registry),
) -> ExitCode {
    let args = match Args::try_parse_from(args) {
        Ok(args) => args,
        // --help and --version land here too, with exit code 0.
        Err(error) => {
            let _ = error.print();
            return if error.use_stderr() {
                ExitCode::from(2)
            } else {
                ExitCode::SUCCESS
            };
        }
    };
    init_logging();

    let mut registry = registry();
    extra(&mut registry);

    if let Some(module) = &args.coverage {
        let module = (!module.is_empty()).then_some(module.as_str());
        return coverage::print(&registry, module);
    }

    let options = Options::from_env(&args);
    gpui_platform::application().run(move |cx| {
        mochi_ui_kit::theme::init(options.shell_dir.as_deref(), cx);
        mochi_ui_kit::outputs::init(cx);
        mochi_ui_kit::daemon::connect(options.socket.as_deref(), cx);
        log_daemon(cx);
        cx.set_global(Views(Rc::new(registry)));
        shell::start(&options, cx);
    });
    ExitCode::SUCCESS
}

/// Log what the daemon says: the session at info, the island and bubbles at
/// debug (`RUST_LOG=debug`).
fn log_daemon(cx: &mut gpui::App) {
    use mochi_ui_kit::daemon::{Daemon, DaemonEvent, DaemonExt as _};
    Daemon::subscribe(cx, |event, _| {
        if let DaemonEvent::Ready { version } = event {
            log::info!("mochid {version} said hello");
        }
    })
    .detach();
    Daemon::observe_session(cx, |cx| log::info!("daemon: {}", cx.daemon().summary())).detach();
    Daemon::observe_activity("", cx, |cx| {
        log::debug!("daemon: {}", cx.daemon().summary())
    })
    .detach();
    Daemon::observe_bubbles(cx, |cx| log::debug!("daemon: {}", cx.daemon().summary())).detach();
}

/// The registry, as a gpui global the shell windows build views from. Shared,
/// so a view that builds others in its `new` (the hidden bubbles' list) can
/// reach it while the outer build runs.
#[derive(Debug, Clone)]
pub struct Views(pub Rc<Registry>);

/// Build `(module, view)` from the registry, or the "not ported"
/// placeholder when there is no registry.
pub fn build_view(
    module: &str,
    view: &str,
    payload: &mochi_ui_kit::Value,
    init: mochi_ui_kit::ViewInit,
    window: &mut gpui::Window,
    cx: &mut gpui::App,
) -> mochi_ui_kit::AnyMochiView {
    let registry = match cx.try_global::<Views>() {
        Some(views) => views.0.clone(),
        None => Rc::new(Registry::new()),
    };
    registry.build(module, view, payload, init, window, cx)
}

impl gpui::Global for Views {}

/// Log to stderr, level first, as mochid's supervisor reads Quickshell's log:
/// `WARN ...`, `ERROR ...`. `RUST_LOG` filters; the default is `info`. gpui's
/// own `log` records go through the same subscriber.
fn init_logging() {
    use tracing_subscriber::EnvFilter;
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .without_time()
        .with_target(false)
        .try_init();
}
