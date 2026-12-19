//! Runs the UI, `mochi-ui`, as a child process and restarts it when it
//! exits. `mochid --ui` (or its old name, `--quickshell`) runs another
//! program with the same command line instead, like Quickshell 0.3 with the
//! QML shell, until that goes.

use std::collections::VecDeque;
use std::ffi::OsString;
use std::io::{self, BufRead, BufReader, Read};
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use tokio::sync::mpsc::UnboundedSender;

/// The UI's executable, next to mochid's own or on the `PATH`.
pub const UI_PROGRAM: &str = "mochi-ui";

/// The Quickshell version pinned in flake.lock, for `--ui quickshell`. Bump
/// both together.
pub const QUICKSHELL_VERSION: &str = "0.3.1";

/// Quickshell is before 1.0, so a minor release may break its QML API. Any
/// patch release of the pinned minor version is accepted.
const QUICKSHELL_SERIES: (u32, u32) = (0, 3);

/// Giving up after this many exits inside `CRASH_WINDOW`.
const MAX_CRASHES: usize = 5;
const CRASH_WINDOW: Duration = Duration::from_secs(30);
const FIRST_BACKOFF: Duration = Duration::from_millis(250);
const MAX_BACKOFF: Duration = Duration::from_secs(5);

#[derive(Debug, Clone)]
pub struct UiCommand {
    /// What runs when there is no [`host`](Self::host), or always when
    /// [`chosen`](Self::chosen).
    pub program: OsString,
    /// Whether `program` is the one `mochid --ui` named. Then it runs even
    /// with a host, which it gets as `MOCHI_UI_HOST`: a wrapper like
    /// `tools/ui/as-quickshell.sh` execs that itself.
    pub chosen: bool,
    pub shell_dir: PathBuf,
    pub socket: PathBuf,
    /// The UI reloads by itself when a view file changes, for `mochid --dev`.
    /// Otherwise only the daemon's `reload` does, once the shell is written.
    pub watch: bool,
    /// The `mochi-ui` built with the plugins' native views, when it fits
    /// the plugins installed: read at every start, so a restart after
    /// `mochi plugins install` runs it.
    pub host: UiHost,
}

impl UiCommand {
    /// The program the next start runs: the plugins' host when there is one
    /// and `--ui` named nothing, else [`program`](Self::program).
    pub fn current(&self) -> OsString {
        match self.host.lock().expect("host lock").as_ref() {
            Some(host) if !self.chosen => host.clone().into_os_string(),
            _ => self.program.clone(),
        }
    }
}

/// The stock `mochi-ui`: the one next to the running executable, as the
/// packages install it and `cargo build` leaves it, else the `PATH`'s.
pub fn default_program() -> OsString {
    std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join(UI_PROGRAM)))
        .filter(|path| path.is_file())
        .map_or_else(|| UI_PROGRAM.into(), PathBuf::into_os_string)
}

/// The shared, changing [`UiCommand::host`].
pub type UiHost = Arc<Mutex<Option<PathBuf>>>;

/// The environment variable [`UiCommand::host`] is passed in.
pub const HOST_ENV: &str = "MOCHI_UI_HOST";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiEvent {
    /// A new UI process is running. It should say hello soon.
    Started { pid: u32 },
    /// The UI exited too often; the supervisor stopped restarting it.
    GaveUp,
}

#[derive(Debug)]
pub struct Supervisor {
    pid: Arc<Mutex<Option<u32>>>,
    stopping: Arc<AtomicBool>,
    /// Set by [`Supervisor::reload`]: the next exit is asked for, not a
    /// crash.
    reloading: Arc<AtomicBool>,
}

impl Supervisor {
    /// Starts the UI and keeps it running.
    ///
    /// The process is spawned from a dedicated thread that lives as long as
    /// the supervisor: `PR_SET_PDEATHSIG` fires when the spawning *thread*
    /// exits, so a tokio worker thread would kill the UI at random.
    pub fn spawn(command: UiCommand, events: UnboundedSender<UiEvent>) -> io::Result<Self> {
        let pid = Arc::new(Mutex::new(None));
        let stopping = Arc::new(AtomicBool::new(false));
        let reloading = Arc::new(AtomicBool::new(false));
        let supervisor = Self {
            pid: Arc::clone(&pid),
            stopping: Arc::clone(&stopping),
            reloading: Arc::clone(&reloading),
        };

        thread::Builder::new()
            .name("ui".into())
            .spawn(move || supervise(&command, &pid, &stopping, &reloading, &events))?;
        Ok(supervisor)
    }

    /// Kills the UI so the supervisor starts a fresh one. SIGKILL,
    /// because this is for a process that stopped responding, and a hung or
    /// stopped process never handles SIGTERM.
    pub fn restart(&self) {
        self.signal(libc::SIGKILL);
    }

    /// Stops the UI and starts a fresh one at once, which reads the shell
    /// directory again and runs the plugins' host if that changed. mochi-ui
    /// keeps a view it built while it shows, and Quickshell only finds a
    /// directory's QML types when it starts.
    pub fn reload(&self) {
        self.reloading.store(true, Ordering::SeqCst);
        self.signal(libc::SIGTERM);
    }

    /// The running UI's process id, `None` between runs.
    pub fn pid(&self) -> Option<u32> {
        *self.pid.lock().expect("pid lock")
    }

    /// Stops the UI for good.
    pub fn stop(&self) {
        self.stopping.store(true, Ordering::SeqCst);
        self.signal(libc::SIGTERM);
    }

    fn signal(&self, signal: libc::c_int) {
        if let Some(pid) = *self.pid.lock().expect("pid lock") {
            // SAFETY: kill has no memory-safety preconditions. The pid is our
            // child and is cleared as soon as it has been reaped.
            unsafe { libc::kill(pid as libc::pid_t, signal) };
        }
    }
}

/// Returns an error unless `program --version` reports `mochi-ui` of this
/// version, or Quickshell in `QUICKSHELL_SERIES`.
pub fn check_version(program: &OsString) -> io::Result<()> {
    let output = Command::new(program)
        .arg("--version")
        .output()
        .map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => io::Error::new(
                error.kind(),
                format!("{} is not in PATH", program.to_string_lossy()),
            ),
            _ => error,
        })?;

    let text = String::from_utf8_lossy(&output.stdout);
    let mut words = text.split_whitespace();
    let name = words.next().unwrap_or("").to_ascii_lowercase();
    let found = words.next().unwrap_or("unknown");
    let program = program.to_string_lossy();
    match name.as_str() {
        UI_PROGRAM if found == VERSION => Ok(()),
        UI_PROGRAM => Err(io::Error::other(format!(
            "{program} is mochi-ui {found}, mochid is {VERSION}: install both from the same release"
        ))),
        "quickshell" if compatible(found) => Ok(()),
        "quickshell" => {
            let (major, minor) = QUICKSHELL_SERIES;
            Err(io::Error::other(format!(
                "quickshell {found} is installed, mochi's QML needs {major}.{minor}.x \
                 and is tested against {QUICKSHELL_VERSION}"
            )))
        }
        _ => Err(io::Error::other(format!(
            "{program} --version says neither mochi-ui nor quickshell: {}",
            text.lines().next().unwrap_or("nothing")
        ))),
    }
}

/// The version `mochi-ui` must report: the daemon's, as the workspace has
/// one version.
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Whether a version such as `0.3.0` or `0.3.1-git` is in `QUICKSHELL_SERIES`.
fn compatible(version: &str) -> bool {
    let mut parts = version.split('.');
    let mut number = || parts.next().and_then(|part| part.parse::<u32>().ok());
    matches!((number(), number()), (Some(major), Some(minor)) if (major, minor) == QUICKSHELL_SERIES)
}

fn supervise(
    command: &UiCommand,
    pid: &Mutex<Option<u32>>,
    stopping: &AtomicBool,
    reloading: &AtomicBool,
    events: &UnboundedSender<UiEvent>,
) {
    let mut exits = VecDeque::new();

    while !stopping.load(Ordering::SeqCst) {
        let program = command.current();
        match start(command, &program) {
            Ok(mut child) => {
                let id = child.id();
                *pid.lock().expect("pid lock") = Some(id);
                tracing::info!(pid = id, program = %program.to_string_lossy(), "started the UI");
                if events.send(UiEvent::Started { pid: id }).is_err() {
                    let _ = child.kill();
                    return;
                }

                forward_logs(child.stdout.take());
                forward_logs(child.stderr.take());

                let status = child.wait();
                *pid.lock().expect("pid lock") = None;
                match status {
                    Ok(status) if stopping.load(Ordering::SeqCst) => {
                        tracing::info!(%status, "the UI stopped");
                        return;
                    }
                    Ok(_) if reloading.swap(false, Ordering::SeqCst) => {
                        tracing::info!("restarting the UI for new views");
                        continue;
                    }
                    Ok(status) => tracing::warn!(%status, "the UI exited"),
                    Err(error) => tracing::error!(%error, "lost track of the UI"),
                }
            }
            Err(error) => tracing::error!(
                %error,
                program = %program.to_string_lossy(),
                "could not start the UI"
            ),
        }

        let now = Instant::now();
        exits.push_back(now);
        while exits
            .front()
            .is_some_and(|exit| now.duration_since(*exit) > CRASH_WINDOW)
        {
            exits.pop_front();
        }
        if exits.len() >= MAX_CRASHES {
            tracing::error!(
                "the UI exited {MAX_CRASHES} times in {}s, giving up",
                CRASH_WINDOW.as_secs()
            );
            let _ = events.send(UiEvent::GaveUp);
            return;
        }

        let backoff = FIRST_BACKOFF * 2u32.pow(exits.len() as u32 - 1);
        thread::sleep(backoff.min(MAX_BACKOFF));
    }
}

fn start(command: &UiCommand, program: &OsString) -> io::Result<Child> {
    let mut process = Command::new(program);
    process
        .arg("--path")
        .arg(&command.shell_dir)
        .arg("--no-color")
        .env(mochi_protocol::SOCKET_ENV, &command.socket)
        .env("MOCHI_WATCH", if command.watch { "1" } else { "0" })
        .env_remove(HOST_ENV)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(host) = command.host.lock().expect("host lock").as_ref() {
        process.env(HOST_ENV, host);
    }

    // SAFETY: prctl is async-signal-safe, so it may run between fork and exec.
    unsafe {
        process.pre_exec(|| {
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM) == -1 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }

    process.spawn()
}

/// Sends the UI's log lines to tracing, keeping their level: mochi-ui and
/// Quickshell both start a line with it.
fn forward_logs(stream: Option<impl Read + Send + 'static>) {
    let Some(stream) = stream else { return };
    thread::spawn(move || {
        for line in BufReader::new(stream).lines().map_while(Result::ok) {
            let line = line.trim();
            match line.split_whitespace().next() {
                Some("WARN") => tracing::warn!(target: "mochi-ui", "{line}"),
                Some("ERROR" | "FATAL" | "CRIT") => tracing::error!(target: "mochi-ui", "{line}"),
                Some("DEBUG") => tracing::debug!(target: "mochi-ui", "{line}"),
                _ => tracing::info!(target: "mochi-ui", "{line}"),
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(chosen: bool, host: Option<&str>) -> UiCommand {
        UiCommand {
            program: "mochi-ui".into(),
            chosen,
            shell_dir: PathBuf::new(),
            socket: PathBuf::new(),
            watch: false,
            host: Arc::new(Mutex::new(host.map(PathBuf::from))),
        }
    }

    #[test]
    fn the_plugins_host_runs_unless_ui_names_a_program() {
        assert_eq!(command(false, None).current(), "mochi-ui");
        assert_eq!(command(false, Some("/state/mochi-ui")).current(), "/state/mochi-ui");
        assert_eq!(command(true, Some("/state/mochi-ui")).current(), "mochi-ui");
    }

    #[test]
    fn accepts_any_patch_of_the_pinned_minor_version() {
        assert!(compatible(QUICKSHELL_VERSION));
        assert!(compatible("0.3.0"));
        assert!(compatible("0.3.7-git"));
    }

    #[test]
    fn rejects_other_minor_versions_and_garbage() {
        assert!(!compatible("0.2.1"));
        assert!(!compatible("0.4.0"));
        assert!(!compatible("1.3.0"));
        assert!(!compatible("0"));
        assert!(!compatible("unknown"));
        assert!(!compatible(""));
    }

    /// A program that prints `version` for `--version`.
    fn fake(name: &str, version: &str) -> OsString {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("mochi-ui-version-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, format!("#!/bin/sh\necho '{version}'\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path.into_os_string()
    }

    #[test]
    fn takes_mochi_ui_of_this_version_or_quickshell_0_3() {
        assert!(check_version(&fake("same", &format!("mochi-ui {VERSION}"))).is_ok());
        assert!(check_version(&fake("old", "mochi-ui 0.0.1")).is_err());
        assert!(check_version(&fake("stand-in", "quickshell 0.3.1 (mochi-ui stand-in)")).is_ok());
        assert!(check_version(&fake("qs", "Quickshell 0.2.0")).is_err());
        assert!(check_version(&fake("other", "something 1.0")).is_err());
        assert!(check_version(&"/nonexistent/mochi-ui".into()).is_err());
    }
}
