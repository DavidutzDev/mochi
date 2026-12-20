//! Mochi's interface, drawn with GPUI: the shell windows, the `mochi` module's
//! own views and the command line. `mochi_ui::run` is also the entry point of
//! a custom build with native plugin views.
//!
//! mochid starts it with `--path <shell_dir> --no-color`, and `MOCHI_SOCKET`
//! and `MOCHI_WATCH` in the environment.
//! mochi-lock starts it with `--lock-face` on its private display.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;
use std::rc::Rc;
use std::time::Duration;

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
mod gpu_drivers;
mod heap;
pub mod http;
mod island;
mod island_window;
mod lock_face;
mod mochi_views;
mod overlay;
mod process;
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
    /// The shell directory mochid writes: fonts, and plugins' declarative
    /// views and overrides.
    #[arg(long, value_name = "DIR")]
    path: Option<PathBuf>,

    /// Accepted because mochid passes it; the log never has color.
    #[arg(long)]
    no_color: bool,

    /// Print how many views this build draws, by module, then exit. With a
    /// module id, list that module's views.
    #[arg(long, value_name = "MODULE", num_args = 0..=1, default_missing_value = "")]
    coverage: Option<String>,

    /// Print the JSON schema of declarative view files, then exit.
    #[arg(long)]
    schema: bool,

    /// Draw the lock screen on mochi-lock's private display instead of the
    /// shell: a face on every monitor, nothing else.
    #[arg(long)]
    lock_face: bool,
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

/// [`run`] with a given command line. Like [`run`], call it at the start of
/// `main`, before starting threads: it sets the text renderer's environment
/// (`mochi_ui_kit::theme::use_qt_text_blending`), the thread counts
/// (`process::limit`), malloc's settings (`heap::tune`) and the GPU drivers
/// the shell loads (`gpu_drivers::limit`).
pub fn run_with(
    args: impl IntoIterator<Item = impl Into<OsString> + Clone>,
    extra: impl FnOnce(&mut Registry),
) -> ExitCode {
    mochi_ui_kit::perf::start();
    // SAFETY: `run` is what `main` calls first; no other thread exists yet.
    unsafe { mochi_ui_kit::theme::use_qt_text_blending() };
    // SAFETY: the same.
    unsafe { process::limit() };
    heap::tune();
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
    // SAFETY: as above, still the only thread.
    let drivers = unsafe { gpu_drivers::limit(args.lock_face) };
    init_logging();
    for line in drivers {
        log::info!("{line}");
    }
    if args.coverage.is_none() && !args.schema {
        // The drivers load meanwhile, instead of in the first window.
        gpui_platform_linux::prewarm_gpu();
    }
    mochi_ui_kit::perf!("{:.0} ms after exec", since_exec_ms());

    let mut registry = mochi_ui_kit::perf::time("registry", Duration::ZERO, registry);
    let builtin = registry.names();
    extra(&mut registry);
    // A plugin's native views come before its own .json files, which stand
    // in for them only in a mochi-ui built without them.
    let added: Vec<(String, String)> = registry.names().difference(&builtin).cloned().collect();
    for (module, view) in added {
        log::info!("native plugin view {module}/{view}");
        registry.prefer_native(&module, &view);
    }

    if let Some(module) = &args.coverage {
        let module = (!module.is_empty()).then_some(module.as_str());
        return coverage::print(&registry, module);
    }
    if args.schema {
        print_schema();
        return ExitCode::SUCCESS;
    }

    let options = Options::from_env(&args);
    let lock_face = args.lock_face;
    // Declarative files in the shell directory come before the builtins.
    if let Some(dir) = &options.shell_dir {
        mochi_ui_kit::declarative::install(&mut registry, dir.clone());
    }
    let application =
        mochi_ui_kit::perf::time("platform", Duration::ZERO, gpui_platform::application);
    application.run(move |cx| {
        mochi_ui_kit::perf!("app running");
        mochi_ui_kit::perf::time("theme and fonts", Duration::ZERO, || {
            mochi_ui_kit::theme::init(options.shell_dir.as_deref(), cx)
        });
        // `img` with an https:// source, like a player's cover.
        cx.set_http_client(http::CurlClient::new());
        mochi_ui_kit::perf::time("outputs", Duration::ZERO, || {
            mochi_ui_kit::outputs::init(cx)
        });
        mochi_ui_kit::daemon::connect(options.socket.as_deref(), cx);
        log_daemon(cx);
        cx.set_global(Views(Rc::new(registry)));
        if lock_face {
            lock_face::start(cx);
        } else {
            mochi_ui_kit::perf::time("shell start", Duration::ZERO, || shell::start(&options, cx));
            warm(cx);
        }
    });
    ExitCode::SUCCESS
}

/// `--schema`: what a declarative view file may hold, as JSON Schema.
#[allow(clippy::print_stdout)]
fn print_schema() {
    let schema = mochi_ui_kit::declarative::schema();
    println!(
        "{}",
        serde_json::to_string_pretty(&schema).unwrap_or_default()
    );
}

/// Log what the daemon says: its hello at info; the session, the island and
/// bubbles at debug (`RUST_LOG=debug`), since the session changes with almost
/// every message.
fn log_daemon(cx: &mut gpui::App) {
    use mochi_ui_kit::daemon::{Daemon, DaemonEvent, DaemonExt as _};
    Daemon::subscribe(cx, |event, _| {
        if let DaemonEvent::Ready { version } = event {
            log::info!("mochid {version} said hello");
        }
    })
    .detach();
    Daemon::observe_session(cx, |cx| log::debug!("daemon: {}", cx.daemon().summary())).detach();
    Daemon::observe_activity("", cx, |cx| {
        log::debug!("daemon: {}", cx.daemon().summary())
    })
    .detach();
    Daemon::observe_bubbles(cx, |cx| log::debug!("daemon: {}", cx.daemon().summary())).detach();
}

/// The registry the shell windows build views from, as a gpui global, and
/// the function that builds through it. Both live in the kit so view crates
/// that host other views (control center, tour) can reach them.
pub use mochi_ui_kit::registry::{Views, build_view};

/// Log to stderr, level first, as mochid's supervisor reads the UI's log:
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

/// How long the process has run, from `/proc/self/stat` (in clock ticks,
/// 10 ms), for `MOCHI_UI_PERF`'s first line. -1 when unknown.
fn since_exec_ms() -> f64 {
    let read = || -> Option<f64> {
        let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
        // The fields after the command name, which may hold spaces.
        let fields: Vec<&str> = stat.rsplit_once(')')?.1.split_whitespace().collect();
        // Field 22, `starttime`, is the 20th after the name.
        let start: f64 = fields.get(19)?.parse().ok()?;
        let uptime: f64 = std::fs::read_to_string("/proc/uptime")
            .ok()?
            .split_whitespace()
            .next()?
            .parse()
            .ok()?;
        // /proc counts in USER_HZ, which is 100 on Linux.
        Some((uptime - start / 100.) * 1000.)
    };
    read().unwrap_or(-1.)
}

/// Does off the main thread what the first open of a panel would otherwise
/// do on it, like QML's `Preloader.qml`: reading the icon themes' folders,
/// which took 10 ms per icon name that no theme has.
fn warm(cx: &mut gpui::App) {
    cx.background_executor()
        .spawn(async {
            mochi_ui_kit::perf::time(
                "icon themes read",
                Duration::ZERO,
                mochi_ui_kit::icons::warm,
            );
        })
        .detach();
}
