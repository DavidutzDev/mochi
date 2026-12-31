//! The Bento pages of the settings: the registry, what Bento installed,
//! and sharing a setup. The work runs as `mochid bento` commands, the same
//! the terminal runs, against the daemon's own config and socket: they
//! clone, build and install, which mochid itself never does. Each one's
//! answer comes back on a channel, so the panel stays live meanwhile.
//! What changes this machine waits in line, see [`Jobs`].

use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use mochi_core::ModuleCtx;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::oneshot;

use crate::jobs::{Cancel, Heard, Job, Jobs, State};

/// How long a command may take to stop once told to: it ends its build,
/// which gets three seconds, and takes its files away.
const PATIENCE: Duration = Duration::from_secs(8);

/// A command that finished, or a line from one that runs.
#[derive(Debug)]
pub enum Done {
    Catalog(Result<Value, String>),
    /// What installing `source` would do.
    Plan(String, Result<Value, String>),
    /// A line a job printed.
    Said(u64, String),
    /// A job, and how it went.
    Job(u64, Result<(), String>),
    Shared(Result<Value, String>),
    /// What this setup has to share.
    Parts(Result<Value, String>),
}

/// What an answer changes for the panel.
#[derive(Debug, PartialEq)]
pub enum News {
    /// The published state.
    State,
    /// The same, and an install or an update ended: a title and a line for
    /// when the panel is closed.
    Ended(String, String),
    /// Only what a build prints, for the views that show it.
    Live(Value),
    Nothing,
}

#[derive(Debug, Default)]
pub struct Bento {
    catalog: Value,
    loading: bool,
    /// The source being planned, and its plan once it came.
    planning: Option<String>,
    plan: Value,
    jobs: Jobs,
    /// Stops the job that runs, by its id.
    stop: Option<(u64, oneshot::Sender<()>)>,
    sharing: bool,
    shared: Value,
    parts: Value,
}

impl Bento {
    pub fn state(&self) -> Value {
        json!({
            "catalog": self.catalog,
            "loading": self.loading,
            "planning": self.planning,
            "plan": self.plan,
            "jobs": self.jobs.state(),
            "sharing": self.sharing,
            "shared": self.shared,
            "parts": self.parts,
        })
    }

    /// Runs one of the `bento-*` actions. `Err` for a bad request; what
    /// the command says comes later, as a [`Done`].
    pub fn command(
        &mut self,
        ctx: &ModuleCtx,
        done: &UnboundedSender<Done>,
        action: &str,
        words: &[String],
    ) -> Result<(), String> {
        let word = |index: usize| words.get(index).cloned().unwrap_or_default();
        match action {
            "bento-catalog" => {
                self.loading = true;
                let mut args = vec!["catalog".to_owned()];
                if word(0) == "refresh" {
                    args.push("--refresh".into());
                }
                spawn(ctx, done, args, |result| Done::Catalog(parse(result)));
            }
            "bento-plan" => {
                let source = word(0);
                if source.trim().is_empty() {
                    return Err("say what to install".into());
                }
                self.planning = Some(source.clone());
                self.plan = Value::Null;
                self.jobs.seen();
                let args = vec!["plan".to_owned(), source.clone()];
                spawn(ctx, done, args, move |result| {
                    Done::Plan(source, parse(result))
                });
            }
            "bento-forget" => {
                self.planning = None;
                self.plan = Value::Null;
                self.shared = Value::Null;
            }
            "bento-add" | "bento-remove" | "bento-update" | "bento-try" | "bento-use" => {
                let action = action.trim_start_matches("bento-");
                let target = word(0);
                if target.trim().is_empty() && action != "update" {
                    return Err(format!("say what to {action}"));
                }
                self.jobs
                    .add(action, &target, arguments(action, &target, &word(1)));
                self.start(ctx, done);
            }
            "bento-cancel" => {
                let id = number(&word(0))?;
                if self.jobs.cancel(id) == Cancel::Tell
                    && let Some((_, stop)) = self.stop.take_if(|(running, _)| *running == id)
                {
                    let _ = stop.send(());
                }
            }
            "bento-dismiss" => self.jobs.dismiss(number(&word(0))?),
            "bento-parts" => {
                spawn(ctx, done, vec!["parts".to_owned()], |result| {
                    Done::Parts(parse(result))
                });
            }
            "bento-share" => {
                let dir = word(0);
                if dir.trim().is_empty() {
                    return Err("say which directory to write".into());
                }
                let mut args = vec!["share".to_owned(), expand(&dir), "--json".into()];
                // `theme` for a theme package; otherwise the parts, by comma.
                match word(1).as_str() {
                    "theme" => args.push("--theme".into()),
                    "" | "all" => {}
                    parts => args.extend(["--only".to_owned(), parts.to_owned()]),
                }
                let name = words
                    .get(2..)
                    .map(|rest| rest.join(" "))
                    .unwrap_or_default();
                if !name.trim().is_empty() {
                    args.extend(["--name".to_owned(), name]);
                }
                self.sharing = true;
                self.shared = Value::Null;
                spawn(ctx, done, args, |result| Done::Shared(parse(result)));
            }
            other => return Err(format!("settings has no action {other}")),
        }
        Ok(())
    }

    /// The panel closed: what went well isn't news the next time.
    pub fn closed(&mut self) {
        self.jobs.seen();
    }

    /// Where a package in the registry has its code: the one page of its
    /// that opens in the browser.
    pub fn repository(&self, id: &str) -> Option<&str> {
        self.catalog["packages"]
            .as_array()?
            .iter()
            .find(|package| package["id"] == id)?["repository"]
            .as_str()
            .filter(|url| url.starts_with("https://"))
    }

    /// Starts the next job, unless one runs.
    fn start(&mut self, ctx: &ModuleCtx, done: &UnboundedSender<Done>) {
        if let Some((id, args)) = self.jobs.next() {
            let (stop, stopped) = oneshot::channel();
            self.stop = Some((id, stop));
            run_job(ctx, done, id, args, stopped);
        }
    }

    /// A command finished or said something. Installs and removals bring a
    /// new catalog, and the next job.
    pub fn finished(
        &mut self,
        ctx: &ModuleCtx,
        sender: &UnboundedSender<Done>,
        done: Done,
    ) -> News {
        match done {
            Done::Catalog(result) => {
                self.loading = false;
                self.catalog = match result {
                    Ok(catalog) => catalog,
                    Err(error) => json!({ "error": error, "packages": [], "installed": [] }),
                };
            }
            Done::Plan(source, result) => {
                if self.planning.as_deref() != Some(source.as_str()) {
                    return News::Nothing;
                }
                self.plan = match result {
                    Ok(plan) => plan,
                    Err(error) => json!({ "problem": error }),
                };
            }
            Done::Said(id, line) => {
                return match self.jobs.said(id, &line) {
                    Heard::State => News::State,
                    Heard::Line(line) => News::Live(line),
                    Heard::Nothing => News::Nothing,
                };
            }
            Done::Job(id, result) => {
                self.stop = None;
                let news = match self.jobs.ended(id, result) {
                    Some(job) => {
                        // The page of what installed has done its part.
                        if job.state == State::Done && self.plan["source"] == job.target.as_str() {
                            self.planning = None;
                            self.plan = Value::Null;
                        }
                        ended(job, &self.catalog)
                    }
                    None => News::State,
                };
                // Also after a failure: an update of several may have moved
                // some.
                let _ = self.command(ctx, sender, "bento-catalog", &[]);
                self.start(ctx, sender);
                return news;
            }
            Done::Parts(result) => {
                self.parts = result.unwrap_or_else(|error| json!({ "error": error }));
            }
            Done::Shared(result) => {
                self.sharing = false;
                self.shared = match result {
                    Ok(shared) => shared,
                    Err(error) => json!({ "error": error }),
                };
            }
        }
        News::State
    }
}

/// `mochid bento`'s arguments for a job.
fn arguments(action: &str, target: &str, at: &str) -> Vec<String> {
    let mut args = vec![action.to_owned()];
    if !target.is_empty() {
        args.push(target.to_owned());
    }
    if matches!(action, "add" | "remove" | "update") {
        args.push("--yes".into());
    }
    if matches!(action, "add" | "update") {
        args.push("--progress".into());
    }
    if action == "add" && !at.is_empty() {
        args.extend(["--at".to_owned(), at.to_owned()]);
    }
    if action == "try" {
        args.extend(["--page".to_owned(), "bento".to_owned()]);
    }
    args
}

fn number(word: &str) -> Result<u64, String> {
    word.parse()
        .map_err(|_| format!("{word:?} isn't a job's number"))
}

/// What to say about a job that ended while the panel is closed. Only
/// installs and updates take long enough to go do something else.
fn ended(job: &Job, catalog: &Value) -> News {
    let name = name_of(&job.target, catalog);
    let (title, body) = match (job.action.as_str(), &job.error) {
        ("add", None) => {
            let done = job.done.last();
            let name = done
                .and_then(|done| done["name"].as_str())
                .unwrap_or(&name)
                .to_owned();
            let plugin = done.is_some_and(|done| done["kind"] == "plugin");
            (
                format!("{name} is installed"),
                if plugin {
                    "It's on. The settings have its options.".to_owned()
                } else {
                    "It's in use now.".to_owned()
                },
            )
        }
        ("add", Some(error)) => (format!("{name} didn't install"), first_line(error)),
        ("update", Some(error)) if job.target.is_empty() => {
            ("Some updates failed".to_owned(), first_line(error))
        }
        ("update", Some(error)) => (format!("{name} didn't update"), first_line(error)),
        ("update", None) if job.target.is_empty() => (
            "Bento's updates are in".to_owned(),
            "Everything it installed is at its newest release.".to_owned(),
        ),
        ("update", None) if job.done.is_empty() => (
            format!("{name} has nothing newer"),
            "It was at its newest release already.".to_owned(),
        ),
        ("update", None) => (
            format!("{name} is updated"),
            "It runs its new release now.".to_owned(),
        ),
        _ => return News::State,
    };
    News::Ended(title, body)
}

/// A package's name, from the registry or what's installed, or what was
/// asked for.
fn name_of(target: &str, catalog: &Value) -> String {
    ["packages", "installed"]
        .iter()
        .flat_map(|list| catalog[*list].as_array().into_iter().flatten())
        .find(|entry| entry["id"] == target)
        .and_then(|entry| entry["name"].as_str())
        .unwrap_or(target)
        .to_owned()
}

fn first_line(text: &str) -> String {
    text.lines().next().unwrap_or_default().to_owned()
}

/// `mochid bento` for the daemon this module runs in.
fn mochid(ctx: &ModuleCtx, args: Vec<String>) -> Command {
    // The daemon's own binary; after an upgrade replaced it, Linux names it
    // "... (deleted)", and the new one is at the same path, or on the PATH.
    let program = std::env::current_exe()
        .ok()
        .map(|exe| {
            let text = exe.to_string_lossy();
            PathBuf::from(text.strip_suffix(" (deleted)").unwrap_or(&text))
        })
        .filter(|exe| exe.is_file())
        .unwrap_or_else(|| PathBuf::from("mochid"));
    let mut command = Command::new(program);
    if let Some(config) = ctx.config_file() {
        command.arg("--config").arg(config);
    }
    if let Some(socket) = ctx.socket() {
        command.env(mochi_core::SOCKET_ENV, socket);
    }
    // There's no terminal here to answer git from. A repository that isn't
    // there looks like a private one, and would ask for a password.
    command
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ASKPASS", "");
    command.arg("bento").args(args).kill_on_drop(true);
    command
}

/// Runs a command and sends what it printed, or the error it ended with.
fn spawn(
    ctx: &ModuleCtx,
    done: &UnboundedSender<Done>,
    args: Vec<String>,
    wrap: impl FnOnce(Result<String, String>) -> Done + Send + 'static,
) {
    let mut command = mochid(ctx, args);
    command.stdin(Stdio::null());
    let done = done.clone();
    tokio::spawn(async move {
        let result = match command.output().await {
            Ok(output) if output.status.success() => {
                Ok(String::from_utf8_lossy(&output.stdout).into_owned())
            }
            Ok(output) => Err(why(&String::from_utf8_lossy(&output.stderr))),
            Err(error) => Err(format!("cannot run mochid: {error}")),
        };
        let _ = done.send(wrap(result));
    });
}

/// Runs a job's command, sending each line it prints and how it ended.
/// `stopped` has it stop, and ends it when it doesn't.
fn run_job(
    ctx: &ModuleCtx,
    done: &UnboundedSender<Done>,
    id: u64,
    args: Vec<String>,
    mut stopped: oneshot::Receiver<()>,
) {
    let mut command = mochid(ctx, args);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let done = done.clone();
    tokio::spawn(async move {
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(error) => {
                let _ = done.send(Done::Job(id, Err(format!("cannot run mochid: {error}"))));
                return;
            }
        };
        let mut stdin = child.stdin.take();
        let mut errors = child.stderr.take();
        // Read beside the lines: a full pipe would hold the command up.
        let said = tokio::spawn(async move {
            let mut text = Vec::new();
            if let Some(errors) = &mut errors {
                let _ = errors.read_to_end(&mut text).await;
            }
            String::from_utf8_lossy(&text).into_owned()
        });
        let mut lines = child
            .stdout
            .take()
            .map(|stdout| BufReader::new(stdout).lines());
        let mut give_up = None;
        let status = loop {
            tokio::select! {
                line = async { match &mut lines {
                    Some(lines) => lines.next_line().await.ok().flatten(),
                    None => std::future::pending().await,
                }} => match line {
                    Some(line) => {
                        let _ = done.send(Done::Said(id, line));
                    }
                    None => lines = None,
                },
                Ok(()) = &mut stopped, if give_up.is_none() => {
                    if let Some(stdin) = &mut stdin {
                        let _ = stdin.write_all(b"stop\n").await;
                    }
                    give_up = Some(tokio::time::Instant::now() + PATIENCE);
                }
                () = async { match give_up {
                    Some(at) => tokio::time::sleep_until(at).await,
                    None => std::future::pending().await,
                }} => {
                    let _ = child.kill().await;
                    give_up = Some(tokio::time::Instant::now() + PATIENCE);
                }
                // Once it said everything.
                status = child.wait(), if lines.is_none() => break status,
            }
        };
        let said = said.await.unwrap_or_default();
        let result = match status {
            Ok(status) if status.success() => Ok(()),
            Ok(_) => Err(why(&said)),
            Err(error) => Err(format!("cannot run mochid: {error}")),
        };
        let _ = done.send(Done::Job(id, result));
    });
}

/// Why a command failed, from what it printed: its last message, which may
/// take several lines, or its last line.
fn why(said: &str) -> String {
    let lines: Vec<&str> = said.lines().collect();
    let message = lines
        .iter()
        .rposition(|line| line.starts_with("mochi:"))
        .map(|at| lines[at..].join("\n"))
        .or_else(|| {
            let last = lines.iter().rev().find(|line| !line.trim().is_empty());
            last.map(|line| (*line).to_owned())
        })
        .unwrap_or_else(|| "it failed".to_owned());
    message.trim_start_matches("mochi:").trim().to_owned()
}

fn parse(result: Result<String, String>) -> Result<Value, String> {
    let text = result?;
    serde_json::from_str(text.trim()).map_err(|error| format!("mochid answered oddly: {error}"))
}

/// `~/` is the home directory, as the panel's users type it.
fn expand(path: &str) -> String {
    match (path.strip_prefix("~/"), std::env::var("HOME")) {
        (Some(rest), Ok(home)) => format!("{home}/{rest}"),
        _ => path.to_owned(),
    }
}

/// A desktop notification: shown by Mochi's notifications module when it
/// runs, or by whatever notification daemon does.
pub fn notify(title: String, body: String) {
    tokio::spawn(async move {
        let result = async {
            let connection = zbus::Connection::session().await?;
            let hints: std::collections::HashMap<&str, zbus::zvariant::Value<'_>> =
                std::collections::HashMap::new();
            connection
                .call_method(
                    Some("org.freedesktop.Notifications"),
                    "/org/freedesktop/Notifications",
                    Some("org.freedesktop.Notifications"),
                    "Notify",
                    &(
                        "Mochi",
                        0u32,
                        "system-software-install",
                        title,
                        body,
                        Vec::<&str>::new(),
                        hints,
                        -1i32,
                    ),
                )
                .await?;
            Ok::<(), zbus::Error>(())
        }
        .await;
        if let Err(error) = result {
            tracing::info!(%error, "could not send a notification about an install");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jobs_run_the_commands_a_terminal_would() {
        assert_eq!(
            arguments("add", "headset", ""),
            ["add", "headset", "--yes", "--progress"]
        );
        assert_eq!(
            arguments("add", "git:github.com/a/b", "4f1c"),
            [
                "add",
                "git:github.com/a/b",
                "--yes",
                "--progress",
                "--at",
                "4f1c"
            ]
        );
        assert_eq!(
            arguments("update", "", ""),
            ["update", "--yes", "--progress"]
        );
        assert_eq!(
            arguments("remove", "clock", ""),
            ["remove", "clock", "--yes"]
        );
        assert_eq!(arguments("use", "mine", ""), ["use", "mine"]);
        // Back to where Try was.
        assert_eq!(
            arguments("try", "cozy", ""),
            ["try", "cozy", "--page", "bento"]
        );
    }

    #[test]
    fn a_failure_says_its_whole_message() {
        assert_eq!(
            why("Fetching x\nmochi: a: first\nmochi: the build failed\n  - install it\n"),
            "the build failed\n  - install it"
        );
        assert_eq!(why("killed\n\n"), "killed");
        assert_eq!(why(""), "it failed");
    }

    #[test]
    fn a_job_that_ended_is_told_by_name() {
        let catalog = json!({
            "packages": [{ "id": "chrono", "name": "Clock" }],
            "installed": [],
        });
        let end = |action: &str, target: &str, done: &str, result: Result<(), String>| {
            let mut jobs = Jobs::default();
            jobs.add(action, target, Vec::new());
            let (id, _) = jobs.next().unwrap();
            jobs.said(id, done);
            match ended(jobs.ended(id, result).unwrap(), &catalog) {
                News::Ended(title, body) => (title, body),
                other => (format!("{other:?}"), String::new()),
            }
        };
        assert_eq!(
            end(
                "add",
                "chrono",
                r#"{"done":{"kind":"plugin","id":"chrono","name":"Clock"}}"#,
                Ok(())
            )
            .0,
            "Clock is installed"
        );
        assert_eq!(
            end("add", "chrono", "", Err("no network\nmore".into())),
            ("Clock didn't install".into(), "no network".into())
        );
        assert_eq!(
            end(
                "update",
                "chrono",
                r#"{"done":{"kind":"plugin","id":"chrono","name":"Clock"}}"#,
                Ok(())
            )
            .0,
            "Clock is updated"
        );
        assert_eq!(
            end("update", "chrono", "", Ok(())).0,
            "Clock has nothing newer"
        );
        assert_eq!(end("remove", "chrono", "", Ok(())).0, "State");
    }

    #[test]
    fn only_a_package_in_the_registry_opens() {
        let bento = Bento {
            catalog: json!({ "packages": [
                { "id": "chrono", "repository": "https://github.com/Xonex5/mochi-clock" },
                { "id": "odd", "repository": "file:///etc/passwd" },
            ]}),
            ..Bento::default()
        };
        assert_eq!(
            bento.repository("chrono"),
            Some("https://github.com/Xonex5/mochi-clock")
        );
        assert_eq!(bento.repository("odd"), None);
        assert_eq!(bento.repository("gone"), None);
    }
}
