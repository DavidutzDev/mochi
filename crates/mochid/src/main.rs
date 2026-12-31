//! The Mochi daemon. It owns all state, runs the modules, decides what the
//! island shows, and keeps the UI, mochi-ui, running.

mod appearance;
mod bento;
mod daemon;
mod desktops;
mod doctor;
mod ipc;
mod modules;
mod plugins;
mod profile;
mod session;
mod settings;
#[cfg(test)]
mod views_check;

use std::ffi::OsString;
use std::io::IsTerminal;
use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::Context;
use clap::{Parser, Subcommand};
use mochi_core::supervisor::{self, Supervisor, UiCommand};
use mochi_core::{Paths, examples};
use tokio::sync::mpsc;
use tracing_subscriber::EnvFilter;

use crate::daemon::{Daemon, Files, Inputs};
use crate::modules::Runner;
use crate::settings::Store;

#[derive(Debug, Parser)]
#[command(version, about)]
struct Args {
    /// Dev mode, the default of a debug build like `cargo run`: take over
    /// from the shell already running, which starts again when this one
    /// stops. A bubble shows the revision. Release builds, like the
    /// packages, never run it.
    #[arg(long, overrides_with = "no_dev")]
    dev: bool,

    /// Run a debug build as an installed shell runs, without dev mode.
    #[arg(long)]
    no_dev: bool,

    /// Read this config.toml instead of ~/.config/mochi/config.toml. The
    /// theme.toml next to it is used too.
    #[arg(long, value_name = "FILE", global = true)]
    config: Option<PathBuf>,

    /// Enable these modules instead of the list in config.toml.
    #[arg(long, value_name = "IDS", value_delimiter = ',')]
    modules: Option<Vec<String>>,

    /// Keep the socket and the generated shell here instead of
    /// $XDG_RUNTIME_DIR/mochi, for example to run a second daemon in tests.
    #[arg(long, value_name = "DIR")]
    runtime_dir: Option<PathBuf>,

    /// Run this UI program instead of the mochi-ui next to mochid (or on
    /// the PATH). It gets mochi-ui's command line, and `--version` must
    /// say mochi-ui of this version.
    #[arg(long, value_name = "PATH")]
    ui: Option<OsString>,

    /// Ignored. It named Quickshell, which drew the interface before
    /// mochi-ui; kept so an old service file still starts mochid.
    #[arg(long, value_name = "PATH", hide = true)]
    quickshell: Option<OsString>,

    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Work with config.toml and theme.toml without running the daemon.
    Config {
        #[command(subcommand)]
        action: ConfigAction,
    },
    /// Check what Mochi needs around it and say what to install or change.
    Doctor,
    /// Share setups, themes and plugins, and install them.
    Bento {
        #[command(subcommand)]
        action: bento::Action,
    },
}

#[derive(Debug, Subcommand)]
enum ConfigAction {
    /// Write the commented example files where they're missing. Never
    /// overwrites.
    Init {
        /// Print them instead of writing.
        #[arg(long)]
        print: bool,
    },
    /// Check both files, with the errors mochid would give.
    Check,
    /// Print where the files are.
    Path,
}

fn main() -> ExitCode {
    init_logging();

    let args = Args::parse();
    if let Some(Command::Config { action }) = &args.command {
        return config_main(action, args.config.clone());
    }
    if let Some(Command::Doctor) = &args.command {
        return doctor_main(args.config.clone());
    }
    if let Some(Command::Bento { action }) = &args.command {
        return bento_main(action, args.config.clone());
    }
    let runtime = match tokio::runtime::Runtime::new() {
        Ok(runtime) => runtime,
        Err(error) => {
            tracing::error!(%error, "could not start the async runtime");
            return ExitCode::FAILURE;
        }
    };
    let outcome = match runtime.block_on(run(args)) {
        Ok(outcome) => outcome,
        Err(error) => {
            tracing::error!("{error:#}");
            return ExitCode::FAILURE;
        }
    };
    let daemon::Outcome::SteppedAside(pid) = outcome else {
        return ExitCode::SUCCESS;
    };
    // Every module task, D-Bus connection and child goes with the runtime,
    // so nothing of this daemon stands in the other's way while it waits.
    runtime.shutdown_timeout(std::time::Duration::from_secs(2));
    let parked = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(anyhow::Error::from)
        .and_then(|runtime| runtime.block_on(session::park(pid)));
    match parked {
        Ok(session::Parked::Resume) => {
            tracing::info!("the other daemon stopped, starting again");
            let error = session::restart();
            tracing::error!(%error, "could not start again");
            ExitCode::FAILURE
        }
        Ok(session::Parked::Stop) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!("{error:#}");
            ExitCode::FAILURE
        }
    }
}

/// Logs to stderr, filtered by `MOCHI_LOG` (default `info`). Colors only on a
/// terminal, and no timestamps under systemd, whose journal adds its own.
fn init_logging() {
    let filter = EnvFilter::try_from_env("MOCHI_LOG").unwrap_or_else(|_| EnvFilter::new("info"));
    let logs = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_ansi(std::io::stderr().is_terminal());
    if std::env::var_os("JOURNAL_STREAM").is_some() {
        logs.without_time().init();
    } else {
        logs.init();
    }
}

/// The default config.toml, or the one `--config` names.
fn config_file(config: Option<PathBuf>) -> anyhow::Result<PathBuf> {
    match config {
        Some(file) => Ok(file),
        None => Ok(Paths::from_env()?.config_file()),
    }
}

/// `mochid doctor`: its report on the terminal, and failure when something
/// is broken.
#[allow(clippy::print_stderr)]
fn doctor_main(config: Option<PathBuf>) -> ExitCode {
    let result = config_file(config).and_then(|file| {
        let runtime = tokio::runtime::Runtime::new()?;
        runtime.block_on(doctor::run(&file))
    });
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("mochid: {error:#}");
            ExitCode::FAILURE
        }
    }
}

/// `mochid config`, which answers on the terminal like any command-line
/// tool.
#[allow(clippy::print_stderr)]
fn config_main(action: &ConfigAction, config: Option<PathBuf>) -> ExitCode {
    match config_command(action, config) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("mochid: {error:#}");
            ExitCode::FAILURE
        }
    }
}

#[allow(clippy::print_stderr)]
fn bento_main(action: &bento::Action, config: Option<PathBuf>) -> ExitCode {
    let result = config_file(config)
        .map_err(|error| format!("{error:#}"))
        .and_then(|config_file| bento::run(action, &config_file));
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("mochi: {error}");
            ExitCode::FAILURE
        }
    }
}

#[allow(clippy::print_stdout)]
fn config_command(action: &ConfigAction, config: Option<PathBuf>) -> anyhow::Result<()> {
    let config_file = config_file(config)?;
    let theme_file = config_file.with_file_name("theme.toml");
    match action {
        ConfigAction::Init { print: true } => {
            println!("# {}\n", config_file.display());
            print!("{}", modules::example_config());
            println!("\n# {}\n", theme_file.display());
            print!("{}", examples::THEME);
        }
        ConfigAction::Init { print: false } => {
            let written = modules::write_examples(&config_file)
                .with_context(|| format!("cannot write next to {}", config_file.display()))?;
            for file in [&config_file, &theme_file] {
                let verb = if written.contains(file) {
                    "wrote"
                } else {
                    "kept"
                };
                println!("{verb} {}", file.display());
            }
        }
        ConfigAction::Check => {
            modules::load_config(&config_file, None)?;
            mochi_core::config::load_theme(&theme_file)?;
            let widgets_file = config_file.with_file_name(mochi_module_widgets::FILE);
            let widgets = mochi_module_widgets::check(&widgets_file).map_err(anyhow::Error::msg)?;
            println!("{} is fine", config_file.display());
            println!("{} is fine", theme_file.display());
            for note in mochi_core::config::theme_notes(&theme_file)? {
                println!("  {note}; the old name still works for now");
            }
            if widgets {
                println!("{} is fine", widgets_file.display());
            }
        }
        ConfigAction::Path => {
            println!("{}", config_file.display());
            println!("{}", theme_file.display());
        }
    }
    Ok(())
}

/// Builds the `mochi-ui` of this source next to this mochid. `cargo run -p
/// mochid` builds mochid alone, which would then run an older one, or the
/// installed one on the PATH. Does nothing outside `cargo run`.
fn build_ui() -> anyhow::Result<()> {
    let Some(cargo) = std::env::var_os("CARGO") else {
        return Ok(());
    };
    let exe = std::env::current_exe()?;
    // <target>/debug/mochid.
    let Some(target) = exe
        .parent()
        .filter(|profile| profile.ends_with("debug"))
        .and_then(std::path::Path::parent)
    else {
        return Ok(());
    };
    tracing::info!("building mochi-ui too, which takes a few minutes the first time");
    let status = std::process::Command::new(cargo)
        .args(["build", "--package", "mochi-ui", "--manifest-path"])
        .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.toml"))
        .arg("--target-dir")
        .arg(target)
        .status()
        .context("cannot run cargo to build mochi-ui")?;
    anyhow::ensure!(status.success(), "mochi-ui didn't build");
    Ok(())
}

async fn run(args: Args) -> anyhow::Result<daemon::Outcome> {
    // A build from source runs as dev unless told not to; a release build,
    // with no source tree to link, never does.
    let dev = if cfg!(debug_assertions) {
        !args.no_dev
    } else if args.dev {
        anyhow::bail!(
            "--dev runs only in a debug build from the source tree: `cargo run -p mochid` starts one"
        );
    } else {
        false
    };
    let mut paths = Paths::from_env()?;
    // One shell per Wayland session, whatever --runtime-dir says.
    let display = std::env::var("WAYLAND_DISPLAY").ok();
    let lock = session::lock_path(&paths.runtime_dir, display.as_deref());
    if let Some(dir) = args.runtime_dir {
        paths.runtime_dir = dir;
    }
    // A new user gets commented examples to start from. A file named with
    // --config is the caller's business.
    if args.config.is_none() {
        let written = modules::write_examples(&paths.config_file())
            .with_context(|| format!("cannot write {}", paths.config_file().display()))?;
        for file in written {
            tracing::info!(file = %file.display(), "wrote an example to start from");
        }
    }
    let config_file = args.config.unwrap_or_else(|| paths.config_file());
    let (store, loaded) = Store::load(&config_file, args.modules)?;

    if dev && args.ui.is_none() {
        build_ui()?;
    }

    // Claim the session and the socket before touching anything a running
    // daemon uses. --dev takes over from a running daemon until it stops.
    let holder = session::Holder {
        pid: std::process::id(),
        socket: paths.socket(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        dev,
    };
    let (session, took_over) = session::Session::acquire(&lock, &holder, dev).await?;
    std::fs::create_dir_all(&paths.runtime_dir)
        .with_context(|| format!("cannot create {}", paths.runtime_dir.display()))?;
    let listener = match ipc::bind(&paths.socket()).await {
        // A daemon from before sessions had locks, on the same socket.
        Err(error) if error.kind() == std::io::ErrorKind::AddrInUse && dev => {
            session::step_aside(&paths.socket(), holder.pid)
                .await
                .with_context(|| {
                    format!(
                        "the mochid on {} didn't step aside",
                        paths.socket().display()
                    )
                })?;
            session::bind_when_free(&paths.socket()).await?
        }
        result => {
            result.with_context(|| format!("cannot listen on {}", paths.socket().display()))?
        }
    };

    if let Some(old) = &args.quickshell {
        tracing::warn!(
            program = %old.to_string_lossy(),
            "--quickshell is ignored: mochid runs mochi-ui, or the program --ui names"
        );
    }
    let chosen = args.ui.is_some();
    let program = args.ui.unwrap_or_else(supervisor::default_program);
    supervisor::check_version(&program)?;

    let (connection_sender, connections) = mpsc::unbounded_channel();
    let (request_sender, requests) = mpsc::unbounded_channel();
    let (exit_sender, exits) = mpsc::unbounded_channel();
    let (ui_sender, ui) = mpsc::unbounded_channel();
    let (appearance_sender, appearance) = mpsc::unbounded_channel();
    tokio::spawn(appearance::watch(appearance_sender));

    // Without a supported compositor this logs why and returns a handle whose
    // state says so; modules that need it stay idle.
    let compositor = mochi_core::compositor::connect();
    let socket = paths.socket();
    let shell_dir = paths.shell_dir();
    let mut runner = Runner::new(paths, compositor, request_sender, exit_sender);
    if let Some(dir) = config_file.parent() {
        runner.config_dir = dir.to_owned();
    }
    runner.config_file.clone_from(&config_file);

    let files = Files {
        config: config_file,
    };
    let config = loaded.config.clone();
    let mut daemon = Daemon::new(runner, files, store, loaded);
    if dev {
        daemon.show_dev(session::dev_payload(took_over.as_ref()));
    }
    daemon.apply(&config)?;
    tracing::info!(modules = ?config.modules, "started modules");

    ipc::accept_all(listener, connection_sender);
    daemon.attach(Supervisor::spawn(
        UiCommand {
            program,
            chosen,
            shell_dir,
            socket: socket.clone(),
            watch: dev,
            host: daemon.ui_host(),
        },
        ui_sender,
    )?);

    let result = daemon
        .run(Inputs {
            connections,
            requests,
            exits,
            ui,
            appearance,
        })
        .await;

    let _ = std::fs::remove_file(socket);
    // Only now, with the socket gone, may another daemon take the session.
    drop(session);
    result
}
