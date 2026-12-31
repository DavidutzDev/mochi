//! Following an install from somewhere that isn't a terminal, like the
//! settings panel: what it's doing, each line its build prints, and a way
//! to stop it. In a terminal, git, cargo and nix print for themselves and
//! Ctrl-C stops them, so nothing here is used.

use std::io::Read;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::Mutex;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

/// How long a build may take to end once it's asked to.
const PATIENCE: Duration = Duration::from_secs(3);
/// How often a silent build is looked at.
const LOOK: Duration = Duration::from_millis(100);

/// What an install is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step<'a> {
    /// Cloning its repository, or downloading its release.
    Fetching,
    /// Running its build.
    Building,
    /// A line its build printed, without colors.
    Line(&'a str),
}

/// Who follows an install, and what stops it.
#[derive(Clone, Copy)]
pub struct Watch<'a> {
    /// Gets the plugin's id and what's happening to it.
    pub report: &'a dyn Fn(&str, Step<'_>),
    pub stop: &'a Stop,
}

impl std::fmt::Debug for Watch<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Watch")
            .field("stop", self.stop)
            .finish_non_exhaustive()
    }
}

/// Stops an install, from any thread: the build that runs ends, and no
/// other starts.
#[derive(Debug, Default)]
pub struct Stop(Mutex<Stopping>);

#[derive(Debug, Default)]
struct Stopping {
    asked: bool,
    /// The build that runs, by its process group.
    group: Option<i32>,
}

impl Stop {
    pub const fn new() -> Self {
        Self(Mutex::new(Stopping {
            asked: false,
            group: None,
        }))
    }

    pub fn stop(&self) {
        let mut state = self.state();
        state.asked = true;
        if let Some(group) = state.group {
            signal(group, libc::SIGTERM);
        }
    }

    pub fn stopped(&self) -> bool {
        self.state().asked
    }

    fn state(&self) -> std::sync::MutexGuard<'_, Stopping> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Starts a build in a process group of its own, unless stopped.
    fn start(&self, command: &mut Command) -> std::io::Result<Child> {
        let mut state = self.state();
        if state.asked {
            return Err(std::io::Error::other("stopped"));
        }
        let child = command.process_group(0).spawn()?;
        state.group = i32::try_from(child.id()).ok();
        Ok(child)
    }

    /// Ends the group whether it wants to or not.
    fn kill(&self) {
        if let Some(group) = self.state().group {
            signal(group, libc::SIGKILL);
        }
    }

    fn ended(&self) {
        self.state().group = None;
    }
}

fn signal(group: i32, signal: i32) {
    // SAFETY: kill takes no pointers. The group is a child's that hasn't
    // been waited for, since `ended` clears it under the same lock first, so
    // its number can't have gone to another process.
    unsafe {
        libc::kill(-group, signal);
    }
}

impl Watch<'_> {
    /// Runs a build and reports each line it prints. Returns how it ended
    /// and the first line that says what went wrong, when one does.
    pub(crate) fn run(
        &self,
        id: &str,
        command: &mut Command,
    ) -> std::io::Result<(ExitStatus, Option<String>)> {
        let (mut reader, writer) = std::io::pipe()?;
        command
            .stdin(Stdio::null())
            .stdout(writer.try_clone()?)
            .stderr(writer);
        let mut child = self.stop.start(command)?;
        // The command keeps its ends of the pipe, which would never close.
        command.stdout(Stdio::null()).stderr(Stdio::null());

        // Read on a thread, not waited for: something the build left running
        // may hold the pipe open after it ended.
        let (lines, received) = mpsc::channel::<String>();
        std::thread::spawn(move || {
            let mut pending = Vec::new();
            let mut chunk = [0; 8192];
            while let Ok(count @ 1..) = reader.read(&mut chunk) {
                pending.extend_from_slice(&chunk[..count]);
                while let Some(end) = pending.iter().position(|byte| *byte == b'\n') {
                    let line: Vec<u8> = pending.drain(..=end).collect();
                    if lines.send(plain(&line)).is_err() {
                        return;
                    }
                }
            }
            if !pending.is_empty() {
                let _ = lines.send(plain(&pending));
            }
        });

        let mut problem = None;
        let mut hear = |line: String| {
            if line.trim().is_empty() {
                return;
            }
            if problem.is_none() {
                problem = said_wrong(&line).map(str::to_owned);
            }
            (self.report)(id, Step::Line(&line));
        };
        let mut asked: Option<Instant> = None;
        let mut closed = false;
        let status = loop {
            if closed {
                std::thread::sleep(LOOK);
            } else {
                match received.recv_timeout(LOOK) {
                    Ok(line) => {
                        hear(line);
                        continue;
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => closed = true,
                }
            }
            if self.stop.stopped() && asked.get_or_insert_with(Instant::now).elapsed() > PATIENCE {
                self.stop.kill();
            }
            // Ended, by the look of it, before the group's number is let go.
            if exited(&child) {
                self.stop.ended();
                break child.wait()?;
            }
        };
        while let Ok(line) = received.try_recv() {
            hear(line);
        }
        Ok((status, problem))
    }
}

/// Whether a child ended, leaving it to be waited for.
fn exited(child: &Child) -> bool {
    // SAFETY: siginfo_t is plain data, for which zeroes are valid.
    let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
    // SAFETY: `info` outlives the call, and WNOWAIT leaves the child to
    // `Child::wait`.
    let result = unsafe {
        libc::waitid(
            libc::P_PID,
            child.id(),
            &raw mut info,
            libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
        )
    };
    // SAFETY: waitid filled `info` in, or left the zeroes.
    result != 0 || unsafe { info.si_pid() } != 0
}

/// A line without its newline, terminal colors, or what a progress bar
/// wrote over.
fn plain(line: &[u8]) -> String {
    let text = String::from_utf8_lossy(line);
    let text = text.trim_end_matches(['\n', '\r']);
    let text = text.rsplit('\r').next().unwrap_or(text);
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(char) = chars.next() {
        if char == '\u{1b}' {
            // `ESC [` up to a letter; anything else after ESC is one long.
            if chars.next() == Some('[') {
                for char in chars.by_ref() {
                    if char.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
        } else if char == '\t' {
            out.push(' ');
        } else if !char.is_control() {
            out.push(char);
        }
    }
    out
}

/// What went wrong, when a line of a build says so: `error: ...` from
/// cargo or nix, with nix's `<package>> ` before a builder's own line left
/// out.
fn said_wrong(line: &str) -> Option<&str> {
    let line = line
        .split_once("> ")
        .filter(|(name, _)| !name.contains(' '))
        .map_or(line, |(_, rest)| rest)
        .trim();
    (line.starts_with("error:") || line.starts_with("error[")).then_some(line)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    fn sh(script: &str) -> Command {
        let mut command = Command::new("sh");
        command.args(["-c", script]);
        command
    }

    #[test]
    fn a_build_is_heard_line_by_line() {
        let heard = RefCell::new(Vec::new());
        let stop = Stop::new();
        let report = |id: &str, step: Step<'_>| heard.borrow_mut().push(format!("{id} {step:?}"));
        let watch = Watch {
            report: &report,
            stop: &stop,
        };
        let (status, problem) = watch
            .run(
                "clock",
                &mut sh("echo one; printf '\\033[1;31merror\\033[0m: no\\n' >&2; echo; printf last; exit 3"),
            )
            .unwrap();
        assert_eq!(status.code(), Some(3));
        assert_eq!(problem.as_deref(), Some("error: no"));
        assert_eq!(
            *heard.borrow(),
            [
                "clock Line(\"one\")",
                "clock Line(\"error: no\")",
                "clock Line(\"last\")"
            ]
        );
    }

    #[test]
    fn what_a_build_leaves_running_does_not_hold_it() {
        let stop = Stop::new();
        let watch = Watch {
            report: &|_, _| {},
            stop: &stop,
        };
        let started = Instant::now();
        let (status, _) = watch.run("clock", &mut sh("sleep 30 & echo $!")).unwrap();
        assert!(status.success());
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn stopping_ends_the_build_and_starts_no_other() {
        let stop = Stop::new();
        let watch = Watch {
            report: &|_, _| stop.stop(),
            stop: &stop,
        };
        let started = Instant::now();
        // The sleep is the shell's child: the whole group ends.
        let (status, _) = watch
            .run("clock", &mut sh("echo ready; sleep 30; echo never"))
            .unwrap();
        assert!(!status.success());
        assert!(started.elapsed() < Duration::from_secs(10));
        assert!(watch.run("clock", &mut sh("true")).is_err());
    }

    #[test]
    fn a_build_that_ignores_being_asked_is_killed() {
        let stop = Stop::new();
        let watch = Watch {
            report: &|_, _| stop.stop(),
            stop: &stop,
        };
        let started = Instant::now();
        let (status, _) = watch
            .run(
                "clock",
                &mut sh("trap '' TERM; echo ready; while :; do sleep 1; done"),
            )
            .unwrap();
        assert!(!status.success());
        assert!(started.elapsed() < Duration::from_secs(20));
    }

    #[test]
    fn lines_lose_colors_and_what_a_bar_wrote_over() {
        assert_eq!(plain(b"  1/9\r  2/9\r  9/9\n"), "  9/9");
        assert_eq!(
            plain(b"\x1b[32m   Compiling\x1b[0m serde\r\n"),
            "   Compiling serde"
        );
        assert_eq!(
            said_wrong("mochi-plugin-chrono> error[E0433]: failed to resolve"),
            Some("error[E0433]: failed to resolve")
        );
        assert_eq!(said_wrong("   Compiling thiserror v2.0.0"), None);
        assert_eq!(said_wrong("no error here > error: x"), None);
    }
}
