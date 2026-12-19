//! Runs the UI, `mochi-ui`, as a child process and restarts it when it
//! exits. `mochid --ui` runs another program with the same command line
//! instead, like a wrapper around mochi-ui.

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
    /// with a host, which it gets as `MOCHI_UI_HOST`, for a wrapper to run
    /// itself.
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
    /// keeps a view it built while it shows.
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
/// version.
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
        _ => Err(io::Error::other(format!(
            "{program} --version doesn't say mochi-ui: {}",
            text.lines().next().unwrap_or("nothing")
        ))),
    }
}

/// The version `mochi-ui` must report: the daemon's, as the workspace has
/// one version.
const VERSION: &str = env!("CARGO_PKG_VERSION");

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
        // A plugins' host that keeps exiting, like one built for another
        // system's libraries, gives way to the stock mochi-ui: the plugins'
        // .json views still draw, where giving up would leave no UI at all.
        if exits.len() >= MAX_CRASHES && program != command.program {
            tracing::error!(
                host = %program.to_string_lossy(),
                "the plugins' host exited {MAX_CRASHES} times in {}s; running {} without their native views",
                CRASH_WINDOW.as_secs(),
                command.program.to_string_lossy()
            );
            *command.host.lock().expect("host lock") = None;
            exits.clear();
            continue;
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

/// Sends the UI's log lines to tracing, keeping their level, which
/// mochi-ui starts a line with.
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

    /// `check_version` on a fake just written. A child another test forked
    /// while `fake` had the file open for writing keeps it open until its own
    /// exec, and running the file meanwhile fails with ETXTBSY: wait that out.
    fn check_fake(program: &OsString) -> io::Result<()> {
        const ETXTBSY: i32 = 26;
        for _ in 0..50 {
            match check_version(program) {
                Err(error) if error.raw_os_error() == Some(ETXTBSY) => {
                    thread::sleep(Duration::from_millis(20));
                }
                other => return other,
            }
        }
        check_version(program)
    }

    #[test]
    fn a_host_that_keeps_exiting_gives_way_to_the_program() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("mochi-ui-host-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = |name: &str, body: &str| {
            let path = dir.join(name);
            std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            path
        };
        let ran = dir.join("ran");
        let _ = std::fs::remove_file(&ran);
        let host = script("host", "exit 1");
        let program = script("program", &format!("touch '{}'\nexec sleep 30", ran.display()));
        let mut command = command(false, None);
        command.program = program.into_os_string();
        *command.host.lock().unwrap() = Some(host);

        let (events, _receiver) = tokio::sync::mpsc::unbounded_channel();
        let supervisor = Supervisor::spawn(command.clone(), events).unwrap();
        // Five exits take the backoffs 0.25 + 0.5 + 1 + 2 s.
        let deadline = Instant::now() + Duration::from_secs(20);
        while !ran.exists() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(50));
        }
        supervisor.stop();
        assert!(ran.exists(), "the program never ran");
        assert_eq!(*command.host.lock().unwrap(), None);
    }

    #[test]
    fn takes_mochi_ui_of_this_version_only() {
        let same = check_fake(&fake("same", &format!("mochi-ui {VERSION}")));
        assert!(same.is_ok(), "{same:?}");
        let old = check_fake(&fake("old", "mochi-ui 0.0.1")).unwrap_err();
        assert!(old.to_string().contains("install both"), "{old}");
        let qs = check_fake(&fake("qs", "quickshell 0.3.1")).unwrap_err();
        assert!(qs.to_string().contains("doesn't say mochi-ui"), "{qs}");
        let other = check_fake(&fake("other", "something 1.0")).unwrap_err();
        assert!(other.to_string().contains("doesn't say mochi-ui"), "{other}");
        assert!(check_version(&"/nonexistent/mochi-ui".into()).is_err());
    }
}
