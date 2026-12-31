//! What Bento does on this machine, one after the other: installs,
//! removals, updates and switches all write the same files. Installing
//! something while something else installs waits its turn, and one that
//! waits or builds can be stopped.

use std::collections::VecDeque;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

/// How much of a build's output a failed one keeps to show.
const LOG_LINES: usize = 300;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Waiting,
    Running,
    Done,
    Failed,
}

impl State {
    fn name(self) -> &'static str {
        match self {
            Self::Waiting => "waiting",
            Self::Running => "running",
            Self::Done => "done",
            Self::Failed => "failed",
        }
    }
}

#[derive(Debug)]
pub struct Job {
    pub id: u64,
    /// `add`, `remove`, `update`, `use` or `try`.
    pub action: String,
    /// What it's for: an id, a source, or nothing for every update.
    pub target: String,
    pub state: State,
    /// `mochid bento`'s arguments.
    args: Vec<String>,
    /// The package at work now, `fetching` or `building`: for a bento, each
    /// of its plugins in turn.
    of: String,
    step: String,
    log: VecDeque<String>,
    pub error: Option<String>,
    /// When it started, in seconds since the epoch.
    since: Option<u64>,
    /// Someone asked it to stop.
    stopping: bool,
    /// What it installed or updated: `{kind, id, name}`.
    pub done: Vec<Value>,
}

/// What a line a job printed changes.
#[derive(Debug, PartialEq)]
pub enum Heard {
    /// The job's state: every view gets it.
    State,
    /// Only the build's latest line, too often for that.
    Line(Value),
    Nothing,
}

/// What stopping a job takes.
#[derive(Debug, PartialEq, Eq)]
pub enum Cancel {
    /// It hadn't started, and is gone.
    Dropped,
    /// It runs: tell its command.
    Tell,
    Nothing,
}

#[derive(Debug, Default)]
pub struct Jobs {
    list: Vec<Job>,
    last: u64,
}

impl Jobs {
    /// Puts a job at the end. One like it that waits or runs already does
    /// for both, so pressing Install twice installs once; one that ended
    /// makes room.
    pub fn add(&mut self, action: &str, target: &str, args: Vec<String>) {
        let same = |job: &Job| job.action == action && job.target == target;
        let open = |job: &Job| matches!(job.state, State::Waiting | State::Running);
        if self.list.iter().any(|job| same(job) && open(job)) {
            return;
        }
        self.list
            .retain(|job| open(job) || (job.state == State::Failed && !same(job)));
        self.last += 1;
        self.list.push(Job {
            id: self.last,
            action: action.to_owned(),
            target: target.to_owned(),
            state: State::Waiting,
            args,
            of: String::new(),
            step: String::new(),
            log: VecDeque::new(),
            error: None,
            since: None,
            stopping: false,
            done: Vec::new(),
        });
    }

    /// The next job to start, unless one runs: its id and the command.
    pub fn next(&mut self) -> Option<(u64, Vec<String>)> {
        if self.list.iter().any(|job| job.state == State::Running) {
            return None;
        }
        let job = self
            .list
            .iter_mut()
            .find(|job| job.state == State::Waiting)?;
        job.state = State::Running;
        job.since = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()
            .map(|now| now.as_secs());
        Some((job.id, job.args.clone()))
    }

    /// A line a job's command printed, as `mochid bento add --progress`
    /// writes them.
    pub fn said(&mut self, id: u64, line: &str) -> Heard {
        let Some(job) = self.running(id) else {
            return Heard::Nothing;
        };
        let Ok(said) = serde_json::from_str::<Value>(line) else {
            return Heard::Nothing;
        };
        if let Some(of) = said["of"].as_str() {
            job.of = of.to_owned();
        }
        if said["done"].is_object() {
            job.done.push(said["done"].clone());
            Heard::State
        } else if let Some(step) = said["step"].as_str() {
            job.step = step.to_owned();
            Heard::State
        } else if let Some(line) = said["line"].as_str() {
            let line = own_line(line);
            if job.log.len() == LOG_LINES {
                job.log.pop_front();
            }
            job.log.push_back(line.trim_end().to_owned());
            Heard::Line(json!({ "job": id, "line": line.trim() }))
        } else {
            Heard::Nothing
        }
    }

    /// A job's command ended. Returns the job, or nothing for one the user
    /// stopped, which leaves no trace.
    pub fn ended(&mut self, id: u64, result: Result<(), String>) -> Option<&Job> {
        let index = self.list.iter().position(|job| job.id == id)?;
        if self.list[index].stopping && result.is_err() {
            self.list.remove(index);
            return None;
        }
        let job = &mut self.list[index];
        job.state = match &result {
            Ok(()) => State::Done,
            Err(_) => State::Failed,
        };
        if result.is_ok() {
            job.log.clear();
        }
        job.error = result.err();
        Some(job)
    }

    pub fn cancel(&mut self, id: u64) -> Cancel {
        let Some(index) = self.list.iter().position(|job| job.id == id) else {
            return Cancel::Nothing;
        };
        let job = &mut self.list[index];
        match job.state {
            State::Waiting => {
                self.list.remove(index);
                Cancel::Dropped
            }
            State::Running if !job.stopping && matches!(job.action.as_str(), "add" | "update") => {
                job.stopping = true;
                Cancel::Tell
            }
            _ => Cancel::Nothing,
        }
    }

    /// Takes a job that ended off the list.
    pub fn dismiss(&mut self, id: u64) {
        self.list
            .retain(|job| job.id != id || matches!(job.state, State::Waiting | State::Running));
    }

    /// Takes the ones that went well off, once the user had a look.
    pub fn seen(&mut self) {
        self.list.retain(|job| job.state != State::Done);
    }

    fn running(&mut self, id: u64) -> Option<&mut Job> {
        self.list
            .iter_mut()
            .find(|job| job.id == id && job.state == State::Running)
    }

    pub fn state(&self) -> Value {
        self.list
            .iter()
            .map(|job| {
                let log: Vec<&str> = job.log.iter().map(String::as_str).collect();
                json!({
                    "id": job.id,
                    "action": job.action,
                    "target": job.target,
                    "state": job.state.name(),
                    "of": job.of,
                    "step": job.step,
                    "since": job.since,
                    "stopping": job.stopping,
                    "error": job.error,
                    "done": job.done,
                    "log": (job.state == State::Failed && !log.is_empty())
                        .then(|| log.join("\n")),
                })
            })
            .collect()
    }
}

/// A build's line without the name nix puts in front of it,
/// `mochi-plugin-headset> `: there's one build, and the page says whose.
fn own_line(line: &str) -> &str {
    line.split_once("> ")
        .filter(|(name, _)| name.starts_with("mochi-plugin-") && !name.contains(' '))
        .map_or(line, |(_, rest)| rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn add(jobs: &mut Jobs, target: &str) {
        jobs.add("add", target, vec!["add".into(), target.into()]);
    }

    fn states(jobs: &Jobs) -> Vec<(String, String)> {
        let text = |value: &Value| value.as_str().unwrap().to_owned();
        jobs.state()
            .as_array()
            .unwrap()
            .iter()
            .map(|job| (text(&job["target"]), text(&job["state"])))
            .collect()
    }

    fn said(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(target, state)| ((*target).to_owned(), (*state).to_owned()))
            .collect()
    }

    #[test]
    fn they_run_one_after_the_other() {
        let mut jobs = Jobs::default();
        assert!(jobs.next().is_none());
        add(&mut jobs, "clock");
        add(&mut jobs, "headset");
        // A second press on the same button.
        add(&mut jobs, "clock");
        let (clock, args) = jobs.next().unwrap();
        assert_eq!(args, ["add", "clock"]);
        assert!(jobs.next().is_none());
        assert_eq!(
            states(&jobs),
            said(&[("clock", "running"), ("headset", "waiting")])
        );
        assert_eq!(jobs.ended(clock, Ok(())).unwrap().target, "clock");
        let (headset, _) = jobs.next().unwrap();
        assert_eq!(jobs.cancel(clock), Cancel::Nothing);
        jobs.ended(headset, Err("no network".into()));
        assert_eq!(
            states(&jobs),
            said(&[("clock", "done"), ("headset", "failed")])
        );
        assert!(jobs.next().is_none());
    }

    #[test]
    fn a_job_says_what_it_does() {
        let mut jobs = Jobs::default();
        add(&mut jobs, "headset");
        let (id, _) = jobs.next().unwrap();
        assert_eq!(
            jobs.said(id, r#"{"of":"headset","step":"building"}"#),
            Heard::State
        );
        assert_eq!(
            jobs.said(
                id,
                r#"{"of":"headset","line":"mochi-plugin-headset>    Compiling serde v1.0.228"}"#
            ),
            Heard::Line(json!({ "job": id, "line": "Compiling serde v1.0.228" }))
        );
        assert_eq!(jobs.said(id, "not json"), Heard::Nothing);
        assert_eq!(jobs.said(id + 1, r#"{"step":"building"}"#), Heard::Nothing);
        let state = jobs.state();
        assert_eq!(state[0]["step"], "building");
        assert_eq!(state[0]["log"], Value::Null);
        jobs.ended(id, Err("its build failed".into()));
        assert_eq!(jobs.state()[0]["log"], "   Compiling serde v1.0.228");
    }

    #[test]
    fn a_long_build_keeps_its_last_lines() {
        let mut jobs = Jobs::default();
        add(&mut jobs, "headset");
        let (id, _) = jobs.next().unwrap();
        for line in 0..LOG_LINES + 5 {
            jobs.said(id, &json!({ "line": format!("line {line}") }).to_string());
        }
        jobs.ended(id, Err("no".into()));
        let state = jobs.state();
        let log: Vec<&str> = state[0]["log"].as_str().unwrap().lines().collect();
        assert_eq!(log.len(), LOG_LINES);
        assert_eq!(log[0], "line 5");
    }

    #[test]
    fn stopping_one_leaves_no_trace() {
        let mut jobs = Jobs::default();
        add(&mut jobs, "clock");
        add(&mut jobs, "headset");
        let (clock, _) = jobs.next().unwrap();
        // The one that waits goes at once; the one that runs is asked, once.
        assert_eq!(jobs.cancel(clock + 1), Cancel::Dropped);
        assert_eq!(jobs.cancel(clock), Cancel::Tell);
        assert_eq!(jobs.cancel(clock), Cancel::Nothing);
        assert!(jobs.ended(clock, Err("stopped".into())).is_none());
        assert_eq!(states(&jobs), []);

        // Asked too late: it installed.
        add(&mut jobs, "clock");
        let (clock, _) = jobs.next().unwrap();
        jobs.cancel(clock);
        assert!(jobs.ended(clock, Ok(())).is_some());

        // A removal is quick and half of one helps nobody.
        jobs.add("remove", "clock", Vec::new());
        let (remove, _) = jobs.next().unwrap();
        assert_eq!(jobs.cancel(remove), Cancel::Nothing);
    }

    #[test]
    fn failures_stay_until_dismissed_or_tried_again() {
        let mut jobs = Jobs::default();
        for target in ["clock", "headset"] {
            add(&mut jobs, target);
            let (id, _) = jobs.next().unwrap();
            jobs.ended(id, Err("no network".into()));
        }
        jobs.seen();
        add(&mut jobs, "clock");
        assert_eq!(
            states(&jobs),
            said(&[("headset", "failed"), ("clock", "waiting")])
        );
        jobs.dismiss(2);
        assert_eq!(states(&jobs), said(&[("clock", "waiting")]));
    }
}
