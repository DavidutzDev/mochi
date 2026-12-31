//! An action under way: its plan's steps one after another, how far it is,
//! stopping it, and going on once an archive's password is known.

use std::fmt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use tokio::sync::Notify;

use crate::actions::{self, Plan, Step};
use crate::archive::{self, Failure, Job};

/// Tells an action to stop: its programs by [`Stop::told`], and what Mochi
/// does itself, on a thread of its own, by the flag.
#[derive(Debug, Default)]
pub struct Stop {
    asked: Arc<AtomicBool>,
    waking: Notify,
}

impl Stop {
    pub fn ask(&self) {
        self.asked.store(true, Ordering::Relaxed);
        // Kept for the next to wait, when nothing waits right now.
        self.waking.notify_one();
    }

    fn asked(&self) -> bool {
        self.asked.load(Ordering::Relaxed)
    }

    async fn told(&self) {
        while !self.asked() {
            self.waking.notified().await;
        }
    }
}

/// How a run ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ended {
    Done,
    /// The archive it's at has a password, and none given so far opens it.
    Locked,
    Stopped,
    Failed(String),
}

impl From<Failure> for Ended {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::Locked => Self::Locked,
            Failure::Stopped => Self::Stopped,
            Failure::Said(said) => Self::Failed(said),
        }
    }
}

/// The passwords given for archives, which no log shows.
#[derive(Clone, Default)]
struct Passwords(Vec<String>);

impl fmt::Debug for Passwords {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} passwords", self.0.len())
    }
}

/// An action and how far through its plan it is.
#[derive(Debug)]
pub struct Work {
    pub action: String,
    pub plan: Plan,
    /// The step it's at.
    at: usize,
    /// What it made so far.
    made: Vec<PathBuf>,
    /// Every archive tries them all: those dropped together often share one.
    passwords: Passwords,
    /// The step the last password was given for.
    unlocked: Option<usize>,
}

impl Work {
    pub fn new(action: &str, plan: Plan) -> Self {
        Self {
            action: action.to_owned(),
            plan,
            at: 0,
            made: Vec::new(),
            passwords: Passwords::default(),
            unlocked: None,
        }
    }

    /// The archive it's at.
    pub fn archive(&self) -> Option<&Path> {
        match self.plan.steps.get(self.at) {
            Some(Step::Extract { archive, .. }) => Some(archive),
            _ => None,
        }
    }

    /// Whether a password was given for the archive it's at already.
    pub fn answered(&self) -> bool {
        self.unlocked == Some(self.at)
    }

    /// Takes a password for the archive it's at.
    pub fn unlock(&mut self, password: &str) {
        self.unlocked = Some(self.at);
        // The likeliest first.
        self.passwords.0.retain(|known| known != password);
        self.passwords.0.insert(0, password.to_owned());
    }

    /// What it made that stays if it goes no further.
    pub fn kept(&self) -> Vec<PathBuf> {
        let scratch = self.plan.scratch();
        self.made
            .iter()
            .filter(|path| !scratch.contains(path) && path.exists())
            .cloned()
            .collect()
    }

    /// What to say of what it did, when it goes no further than the archive
    /// it's at. None when it did nothing yet.
    pub fn so_far(&self) -> Option<String> {
        let done = self.kept().len();
        let steps = self.plan.steps.iter();
        let all = steps
            .filter(|step| matches!(step, Step::Extract { .. }))
            .count();
        let did = if self.action == "extract" {
            "Extracted"
        } else {
            "Converted"
        };
        (done > 0).then(|| format!("{did} {done} of the {all} archives"))
    }

    /// Goes on from the step it's at, until it's done or something stops it.
    /// Its scratch folders go however it ends, and what it made too when
    /// it's told to stop.
    pub async fn go(
        &mut self,
        stop: &Stop,
        report: impl Fn(f64) + Clone + Send + Sync + 'static,
    ) -> Ended {
        let ended = match self.steps(stop, report).await {
            // Whatever else happened as it was told.
            _ if stop.asked() => Ended::Stopped,
            Ok(()) => Ended::Done,
            Err(ended) => ended,
        };
        match ended {
            Ended::Stopped => {
                let made = std::mem::take(&mut self.made);
                remove([self.plan.scratch(), made].concat()).await;
            }
            Ended::Failed(_) => remove(self.plan.scratch()).await,
            Ended::Done | Ended::Locked => {}
        }
        ended
    }

    /// Removes what it made.
    pub async fn undo(self) {
        remove(self.made).await;
    }

    async fn steps(
        &mut self,
        stop: &Stop,
        report: impl Fn(f64) + Clone + Send + Sync + 'static,
    ) -> Result<(), Ended> {
        let counted = |steps: &[Step]| steps.iter().filter(|step| step.counts()).count() as f64;
        let total = counted(&self.plan.steps).max(1.0);
        while let Some(step) = self.plan.steps.get(self.at).cloned() {
            if stop.asked() {
                return Err(Ended::Stopped);
            }
            let before = counted(&self.plan.steps[..self.at]);
            let report = report.clone();
            let progress = move |fraction: f64| report((before + fraction) / total);
            progress(0.0);
            // An archive that fails removes its own; a program may leave half
            // a file.
            let own = matches!(step, Step::Extract { .. } | Step::Pack { .. });
            if !own {
                self.made.extend(step.makes());
            }
            let makes = step.makes().filter(|_| own);
            run(step, &self.passwords, stop, progress).await?;
            self.made.extend(makes);
            self.at += 1;
        }
        Ok(())
    }
}

/// Removes files and folders, those that are there.
async fn remove(paths: Vec<PathBuf>) {
    let removed = tokio::task::spawn_blocking(move || {
        paths.iter().for_each(|path| archive::remove(path));
    });
    let _ = removed.await;
}

/// Runs one step, reporting how far it is where that's known.
async fn run(
    step: Step,
    passwords: &Passwords,
    stop: &Stop,
    progress: impl Fn(f64) + Send + Sync + 'static,
) -> Result<(), Ended> {
    match step {
        Step::Extract { archive, into } => {
            let passwords = passwords.clone();
            let job = Job::new(Arc::clone(&stop.asked), progress);
            blocking(move || archive::extract(&archive, &into, &passwords.0, &job)).await
        }
        Step::Pack {
            inputs,
            inside,
            output,
        } => {
            let job = Job::new(Arc::clone(&stop.asked), progress);
            blocking(move || archive::pack(&inputs, inside, &output, &job)).await
        }
        Step::Image { input, output } => {
            let convert = move || actions::convert_image(&input, &output).map_err(Failure::Said);
            blocking(convert).await
        }
        Step::MakeDir(folder) => tokio::fs::create_dir_all(&folder)
            .await
            .map_err(|error| Ended::Failed(format!("can't make {}: {error}", folder.display()))),
        Step::Remove(folder) => {
            remove(vec![folder]).await;
            Ok(())
        }
        Step::Move { from, to } => {
            tokio::fs::rename(&from, to)
                .await
                .map_err(|e| Ended::Failed(format!("can't move {}: {e}", from.display())))?;
            // The folder the program wrote in, now empty.
            if let Some(folder) = from.parent() {
                let _ = tokio::fs::remove_dir(folder).await;
            }
            Ok(())
        }
        // Apps outlive Mochi, in their own scope.
        Step::Run { program, args, .. } if program == "xdg-open" => {
            let argv: Vec<String> = std::iter::once(program)
                .chain(args.iter().map(|arg| arg.to_string_lossy().into_owned()))
                .collect();
            mochi_core::process::spawn_detached(&mochi_core::process::in_app_scope(&argv), None)
                .map_err(Ended::Failed)
        }
        // Dropping the other kills its program.
        Step::Run { program, args, cwd } => tokio::select! {
            () = stop.told() => Err(Ended::Stopped),
            done = async {
                if program == "ffmpeg" {
                    ffmpeg(&args, &cwd, progress).await
                } else {
                    other(&program, &args, &cwd).await
                }
            } => done.map_err(Ended::Failed),
        },
    }
}

/// Runs what Mochi does itself on a thread of its own, to its end: told to
/// stop, it cleans up before it returns.
async fn blocking(
    work: impl FnOnce() -> Result<(), Failure> + Send + 'static,
) -> Result<(), Ended> {
    match tokio::task::spawn_blocking(work).await {
        Ok(done) => done.map_err(Ended::from),
        Err(error) => {
            tracing::error!(%error, "a drop action broke off");
            Err(Ended::Failed("Something went wrong".to_owned()))
        }
    }
}

/// Runs a program to its end; when it fails, says the last thing it printed.
async fn other(program: &str, args: &[std::ffi::OsString], cwd: &Path) -> Result<(), String> {
    let output = tokio::process::Command::new(program)
        .args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output()
        .await
        .map_err(|error| format!("can't run {program}: {error}"))?;
    if output.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&output.stderr);
    let last = said
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("");
    Err(format!("{program} failed: {}", last.trim()))
}

/// Runs ffmpeg, reporting how far into the input it is, from its
/// `-progress` lines against the length ffprobe reads.
async fn ffmpeg(
    args: &[std::ffi::OsString],
    cwd: &Path,
    report: impl Fn(f64),
) -> Result<(), String> {
    use tokio::io::{AsyncBufReadExt, BufReader};

    let input = args
        .iter()
        .position(|arg| arg == "-i")
        .and_then(|index| args.get(index + 1));
    let length = match input {
        Some(input) => duration(input).await,
        None => None,
    };
    let mut child = tokio::process::Command::new("ffmpeg")
        .args(["-progress", "pipe:1", "-nostats"])
        .args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|error| format!("can't run ffmpeg: {error}"))?;
    let mut said = String::new();
    let mut errors = child.stderr.take().map(BufReader::new);
    if let Some(stdout) = child.stdout.take() {
        let mut lines = BufReader::new(stdout).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            // Microseconds, whatever the name says.
            if let (Some(length), Some(time)) = (length, line.strip_prefix("out_time_us="))
                && let Ok(micros) = time.trim().parse::<f64>()
            {
                report((micros / 1_000_000.0 / length).clamp(0.0, 1.0));
            }
        }
    }
    if let Some(errors) = &mut errors {
        let _ = tokio::io::AsyncReadExt::read_to_string(errors, &mut said).await;
    }
    let status = child
        .wait()
        .await
        .map_err(|error| format!("ffmpeg stopped: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        let last = said
            .lines()
            .rev()
            .find(|line| !line.trim().is_empty())
            .unwrap_or("");
        Err(format!("ffmpeg failed: {}", last.trim()))
    }
}

/// How long a video or a sound lasts, in seconds, from ffprobe.
async fn duration(input: &std::ffi::OsStr) -> Option<f64> {
    let output = tokio::process::Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "csv=p=0",
        ])
        .arg(input)
        .stdin(Stdio::null())
        .output()
        .await
        .ok()?;
    String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|length| *length > 0.0)
}

#[cfg(test)]
mod tests;
