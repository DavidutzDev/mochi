//! What Discover and Installed say and offer about a package, from the
//! settings' state alone: which button it has now, how the work on it
//! goes, and what the search field means.

use mochi_ui_kit::Value;

use super::js::{items, set, strings, text, truthy, yes};

/// What a package's button does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    /// Installs it, or tries again.
    Add,
    Update,
    /// Switches to it: a theme or a bento that's installed.
    Use,
    /// Stops the job with this number, or takes it off the line.
    Cancel(u64),
    /// Reads what installing would do first, for what changes the whole
    /// setup or didn't say.
    Look,
    /// Opens its page, which says what's in the way.
    Open,
    /// Opens this section of the settings.
    Settings(String),
    /// Nothing now: the button is off.
    Nothing,
}

/// A package's button.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Offer {
    pub(crate) label: &'static str,
    pub(crate) icon: &'static str,
    pub(crate) act: Act,
}

impl Offer {
    fn new(label: &'static str, icon: &'static str, act: Act) -> Self {
        Self { label, icon, act }
    }
}

/// How something goes, for the mark beside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mark {
    None,
    /// It's in line.
    Waiting,
    /// It's worked on: the spinner.
    Busy,
    Good,
    /// There's a newer one.
    New,
    Bad,
}

pub(crate) fn job_id(job: &Value) -> u64 {
    job["id"].as_u64().unwrap_or(0)
}

fn is(job: &Value, state: &str) -> bool {
    job["state"] == state
}

/// What a job is for, as the lists name it: a plan of a package of the
/// registry calls it `bento:cozy`.
fn target(job: &Value) -> &str {
    let target = text(&job["target"]);
    target.strip_prefix("bento:").unwrap_or(target)
}

/// The job about a package: its own, or the update of everything while it
/// is at this one. What went well is over.
pub(crate) fn job_for<'a>(jobs: &'a Value, id: &str) -> Option<&'a Value> {
    let id = id.strip_prefix("bento:").unwrap_or(id);
    items(jobs).iter().rev().find(|job| {
        let target = target(job);
        let here = target == id || (target.is_empty() && is(job, "running") && job["of"] == id);
        here && !is(job, "done") && job["action"] != "try"
    })
}

/// The job the pages' status line is about: the one that runs, else the
/// last one that ended. A try says how it goes on the island itself.
pub(crate) fn job_now(jobs: &Value) -> Option<&Value> {
    let jobs = items(jobs);
    jobs.iter()
        .find(|job| is(job, "running") && job["action"] != "try")
        .or_else(|| {
            jobs.iter()
                .rev()
                .find(|job| is(job, "failed") || (is(job, "done") && job["action"] != "try"))
        })
}

/// How many jobs wait.
pub(crate) fn waiting(jobs: &Value) -> usize {
    items(jobs).iter().filter(|job| is(job, "waiting")).count()
}

/// The settings section of a module: where a plugin's options are.
pub(crate) fn section_of<'a>(settings: &'a Value, module: &str) -> Option<&'a str> {
    items(&settings["sections"])
        .iter()
        .find(|section| section["module"] == module)?["id"]
        .as_str()
}

/// What stops a job, if anything does: only installs and updates take
/// long enough.
fn stop(job: &Value) -> Offer {
    let long = matches!(text(&job["action"]), "add" | "update");
    if yes(&job["stopping"]) {
        Offer::new("Stopping", "", Act::Nothing)
    } else if is(job, "waiting") {
        Offer::new("Cancel", "close", Act::Cancel(job_id(job)))
    } else if long {
        Offer::new("Stop", "close", Act::Cancel(job_id(job)))
    } else {
        Offer::new("Working", "", Act::Nothing)
    }
}

/// The button of a package of the registry. `in_use` is whether what's
/// installed is in use, for a theme or a bento, and `opened` whether its
/// page is open, which says what the card has no room for.
pub(crate) fn offer(
    entry: &Value,
    job: Option<&Value>,
    section: Option<&str>,
    in_use: Option<bool>,
    opened: bool,
) -> Offer {
    if let Some(job) = job.filter(|job| !is(job, "failed")) {
        return stop(job);
    }
    let failed = |action: &str| job.is_some_and(|job| job["action"] == action);
    let kind = text(&entry["kind"]);
    if yes(&entry["installed"]) {
        if set(&entry["update"]) {
            return if failed("update") {
                Offer::new("Try again", "refresh", Act::Update)
            } else {
                Offer::new("Update", "update", Act::Update)
            };
        }
        return match (kind, section, in_use) {
            ("plugin", Some(section), _) => {
                Offer::new("Settings", "tune", Act::Settings(section.to_owned()))
            }
            ("theme" | "bento", _, Some(false)) => Offer::new("Use", "check", Act::Use),
            ("theme" | "bento", _, Some(true)) => Offer::new("In use", "", Act::Nothing),
            _ => Offer::new("Installed", "", Act::Nothing),
        };
    }
    let install = |act: Act| {
        if failed("add") {
            Offer::new("Try again", "refresh", act)
        } else {
            Offer::new("Install", "download", act)
        }
    };
    if set(&entry["problem"]) {
        return install(Act::Nothing);
    }
    let plugin = &entry["plugin"];
    // A bento takes the place of the whole setup, and an index made by an
    // older Mochi doesn't say what a plugin runs.
    if kind == "bento" || (kind == "plugin" && !set(plugin)) {
        return install(Act::Look);
    }
    if !items(&plugin["lacks"]).is_empty() {
        return install(if opened { Act::Nothing } else { Act::Open });
    }
    if !items(&plugin["missing"]).is_empty() && !yes(&plugin["nix"]) && !opened {
        return install(Act::Open);
    }
    install(Act::Add)
}

/// Seconds as a person says them.
fn elapsed(job: &Value, now: u64) -> Option<String> {
    let seconds = now.saturating_sub(job["since"].as_u64()?);
    Some(match seconds {
        0 => return None,
        1..60 => format!("{seconds} s"),
        _ => format!("{} min {} s", seconds / 60, seconds % 60),
    })
}

/// What a job that waits or runs is at, on a package's card.
fn at(job: &Value, now: u64) -> String {
    if is(job, "waiting") {
        return "Waiting its turn".into();
    }
    if yes(&job["stopping"]) {
        return "Stopping".into();
    }
    let doing = match (text(&job["action"]), text(&job["step"])) {
        (_, "fetching") => "Downloading",
        (_, "building") => "Building",
        ("add", _) => "Installing",
        ("remove", _) => "Removing",
        ("update", _) => "Updating",
        _ => "Switching",
    };
    match elapsed(job, now) {
        Some(elapsed) => format!("{doing}, {elapsed}"),
        None => doing.to_owned(),
    }
}

/// What failed, without why.
fn failure(action: &str) -> &'static str {
    match action {
        "add" => "didn't install",
        "remove" => "wasn't removed",
        "update" => "didn't update",
        "try" => "can't be tried",
        _ => "can't be used",
    }
}

/// The line under a package's name: how the work on it goes, what's in
/// the way, what's new, or who looks after it.
pub(crate) fn line(entry: &Value, job: Option<&Value>, now: u64) -> (Mark, String) {
    if let Some(job) = job {
        return if is(job, "failed") {
            (Mark::Bad, capital(failure(text(&job["action"]))))
        } else if is(job, "waiting") {
            (Mark::Waiting, at(job, now))
        } else {
            (Mark::Busy, at(job, now))
        };
    }
    if yes(&entry["installed"]) {
        return match entry["update"].as_str() {
            Some(update) => (Mark::New, format!("{} is out", capital(update))),
            None => (Mark::Good, "Installed".into()),
        };
    }
    if set(&entry["problem"]) {
        // The name is right above it.
        let problem = text(&entry["problem"]);
        let name = format!("{} ", text(&entry["name"]));
        return (
            Mark::Bad,
            capital(problem.strip_prefix(&name).unwrap_or(problem)),
        );
    }
    let makers = strings(&entry["maintainers"]);
    if makers.is_empty() {
        (Mark::None, String::new())
    } else {
        (Mark::None, format!("by {}", makers.join(", ")))
    }
}

/// A package's name, from what the registry lists or what's installed. A
/// source is its address, without what every address has.
pub(crate) fn name_of(target: &str, catalog: &Value) -> String {
    ["packages", "installed"]
        .iter()
        .flat_map(|list| items(&catalog[*list]))
        .find(|entry| entry["id"] == target)
        .and_then(|entry| entry["name"].as_str())
        .map_or_else(
            || {
                let plain = target.strip_prefix("git:").unwrap_or(target);
                plain.strip_prefix("https://").unwrap_or(plain).to_owned()
            },
            str::to_owned,
        )
}

/// Whether something installed is its newest release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Release {
    Newest,
    /// This one is out.
    Old(String),
    /// It came from a link, so only its repository knows.
    Ask,
    /// Nothing to say: it follows its bento, it's a directory, or the
    /// registry wasn't read.
    Unknown,
}

pub(crate) fn release(entry: &Value) -> Release {
    if let Some(update) = entry["update"].as_str() {
        Release::Old(update.to_owned())
    } else if yes(&entry["newest"]) {
        Release::Newest
    } else if yes(&entry["unchecked"]) {
        Release::Ask
    } else {
        Release::Unknown
    }
}

/// How long ago, for when the registry was read.
fn ago(seconds: u64) -> String {
    let some = |count: u64, unit: &str| format!("{count} {unit} ago");
    match seconds {
        0..60 => "just now".into(),
        60..3600 => some(seconds / 60, "min"),
        3600..86_400 => some(seconds / 3600, "h"),
        86_400..172_800 => "yesterday".into(),
        _ => some(seconds / 86_400, "days"),
    }
}

/// When the registry was last read, if it was.
pub(crate) fn checked(catalog: &Value, now: u64) -> Option<String> {
    let at = catalog["checked"].as_u64()?;
    Some(format!("checked {}", ago(now.saturating_sub(at))))
}

/// Installed's status line when nothing happened: how many there are,
/// whether they're current, and as of when.
pub(crate) fn installed_text(catalog: &Value, now: u64) -> String {
    let installed = items(&catalog["installed"]);
    let mut said = count_text(installed.len(), installed.len(), updates(catalog));
    let newest = |entry: &Value| release(entry) == Release::Newest;
    if !installed.is_empty() && installed.iter().all(newest) {
        said.push_str(if installed.len() == 1 {
            ", up to date"
        } else {
            ", all up to date"
        });
    }
    if let Some(checked) = checked(catalog, now) {
        said.push_str(&format!(", {checked}"));
    }
    said
}

/// Where something installed came from: the registry, with who looks
/// after it, or its address.
pub(crate) fn origin(entry: &Value, catalog: &Value) -> String {
    let source = text(&entry["source"]);
    let from = match source.strip_prefix("bento:") {
        // A registry of one's own is part of the name: `friends/clock`.
        Some(package) if !package.contains('/') => {
            let id = package.split(':').next().unwrap_or(package);
            let makers = items(&catalog["packages"])
                .iter()
                .find(|entry| entry["id"] == id)
                .map(|entry| strings(&entry["maintainers"]).join(", "))
                .filter(|makers| !makers.is_empty());
            match makers {
                Some(makers) => format!("From the registry, by {makers}"),
                None => "From the registry".into(),
            }
        }
        Some(package) => format!("From {package}"),
        None => name_of(source, &Value::Null),
    };
    match entry["by"].as_str() {
        Some(bento) => format!("{from}, with {}", name_of(bento, catalog)),
        None => from,
    }
}

/// The status line about a job.
pub(crate) fn job_text(job: &Value, catalog: &Value, now: u64) -> (Mark, String) {
    let target = target(job);
    let action = text(&job["action"]);
    let done = items(&job["done"]).last();
    let name = match target {
        "mine" => "your own setup".to_owned(),
        "" => "everything".to_owned(),
        target => done
            .and_then(|done| done["name"].as_str())
            .map_or_else(|| name_of(target, catalog), str::to_owned),
    };
    if is(job, "failed") {
        let error = text(&job["error"]);
        let why = error.lines().next().unwrap_or_default();
        let who = if target.is_empty() {
            "Something".to_owned()
        } else {
            capital(&name)
        };
        return (Mark::Bad, format!("{who} {}: {why}", failure(action)));
    }
    if is(job, "done") {
        let said = match action {
            "add" if done.is_some_and(|done| done["kind"] == "plugin") => {
                format!("{name} is installed and on")
            }
            "add" => format!("{name} is installed and in use"),
            "remove" => format!("Removed {name}"),
            "update" if target.is_empty() => "Everything is at its newest release".into(),
            "update" if done.is_none() => format!("{name} has nothing newer"),
            "update" => format!("{name} is updated"),
            _ => format!("Switched to {name}"),
        };
        return (Mark::Good, said);
    }
    if yes(&job["stopping"]) {
        return (Mark::Busy, format!("Stopping {name}"));
    }
    let mut said = match action {
        "add" => format!("Installing {name}"),
        "remove" => format!("Removing {name}"),
        "update" => format!("Updating {name}"),
        _ => format!("Switching to {name}"),
    };
    // Of a bento or of everything, the package it's at.
    let of = text(&job["of"]);
    let of = of.strip_prefix("bento:").unwrap_or(of);
    let part = if of.is_empty() || of == target {
        String::new()
    } else {
        format!(" {}", name_of(of, catalog))
    };
    match text(&job["step"]) {
        "fetching" => said.push_str(&format!(": downloading{part}")),
        "building" => said.push_str(&format!(": building{part}")),
        _ => {}
    }
    if let Some(elapsed) = elapsed(job, now) {
        said.push_str(&format!(", {elapsed}"));
    }
    (Mark::Busy, said)
}

/// A sentence from a message that starts in lowercase.
pub(crate) fn capital(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

/// What the search field has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Typed {
    Words,
    /// A repository's address, or a directory's.
    Link(String),
    /// The page of a person or an organization: `github.com/someone`.
    Person(String),
}

/// An address the way two of them compare: lower case, without the
/// scheme, `www.`, `.git` and the last slash.
fn address(text: &str) -> String {
    let text = text.trim().to_lowercase();
    let text = text.strip_prefix("git:").unwrap_or(&text);
    let text = text.split_once("://").map_or(text, |(_, rest)| rest);
    let text = text.strip_prefix("www.").unwrap_or(text);
    let text = text.trim_end_matches('/');
    text.strip_suffix(".git").unwrap_or(text).to_owned()
}

pub(crate) fn typed(query: &str) -> Typed {
    let query = query.trim();
    let link = || Typed::Link(query.to_owned());
    if query.contains(char::is_whitespace) || query.len() < 2 {
        return Typed::Words;
    }
    if ["/", "~/", "./", "git:", "git@", "file:"]
        .iter()
        .any(|start| query.starts_with(start))
    {
        return link();
    }
    let address = address(query);
    let parts: Vec<&str> = address.split('/').collect();
    match parts.as_slice() {
        // Half typed: `github.com/`, `https://git`.
        [_] | [_, ""] => Typed::Words,
        [host, _] if ["github.com", "codeberg.org", "gitlab.com"].contains(host) => {
            Typed::Person(address)
        }
        [host, ..] if host.contains('.') => link(),
        _ => Typed::Words,
    }
}

/// Whether a registry entry fits Discover's kind and what the field has:
/// every word, the repository, or the person. A link says what it's after,
/// whatever the kind.
pub(crate) fn found(entry: &Value, kind: &str, query: &str) -> bool {
    let tags = strings(&entry["tags"]);
    let fits = match kind {
        "all" => true,
        "widget" => {
            tags.contains(&"widget")
                || strings(&entry["plugin"]["adds"]).contains(&"widgets/widget")
        }
        kind => entry["kind"] == kind,
    };
    let repository = address(text(&entry["repository"]));
    match typed(query) {
        Typed::Link(link) => !repository.is_empty() && repository == address(&link),
        Typed::Person(person) => repository.starts_with(&format!("{person}/")),
        Typed::Words if !fits => false,
        Typed::Words => {
            let haystack = [
                text(&entry["id"]),
                text(&entry["name"]),
                text(&entry["description"]),
                &tags.join(" "),
                &strings(&entry["maintainers"]).join(" "),
            ]
            .join(" ")
            .to_lowercase();
            query
                .to_lowercase()
                .split_whitespace()
                .all(|word| haystack.contains(word))
        }
    }
}

/// The registry's packages that [`found`] keeps, by name: ids say little
/// and don't show.
pub(crate) fn listed<'a>(packages: &'a [Value], kind: &str, query: &str) -> Vec<&'a Value> {
    let mut listed: Vec<&Value> = packages
        .iter()
        .filter(|entry| found(entry, kind, query))
        .collect();
    listed.sort_by_cached_key(|entry| text(&entry["name"]).to_lowercase());
    listed
}

/// The status line when nothing happened: what's listed, and what's new.
pub(crate) fn count_text(found: usize, all: usize, updates: usize) -> String {
    let packages = |count: usize| {
        if count == 1 {
            "1 package".to_owned()
        } else {
            format!("{count} packages")
        }
    };
    let mut said = if found == all {
        packages(all)
    } else {
        format!("{found} of {}", packages(all))
    };
    match updates {
        0 => {}
        1 => said.push_str(", 1 update"),
        _ => said.push_str(&format!(", {updates} updates")),
    }
    said
}

/// Why the registry can't be read, and what to do about it.
pub(crate) fn unread(error: &str) -> String {
    let said = capital(error.trim().trim_end_matches('.'));
    format!("{said}. Check your connection, then refresh.")
}

/// Why Discover lists nothing, and what to do about it.
pub(crate) fn nothing(all: usize, kind: &str, query: &str) -> String {
    if all == 0 {
        return "The registry lists nothing yet. Paste a repository's link above to install from it.".into();
    }
    match typed(query) {
        Typed::Person(person) => {
            let name = person.rsplit('/').next().unwrap_or(&person);
            format!(
                "Nothing by {name} is in the registry. Paste the link of one of their repositories to install from it."
            )
        }
        _ if query.trim().is_empty() => match kind {
            "theme" => "No themes yet. Share yours makes one from your colors.".into(),
            "bento" => "No bentos yet. Share yours makes one from your setup.".into(),
            _ => "None yet.".into(),
        },
        _ if kind == "all" => {
            "Nothing matches. Try another word, or paste a repository's link.".into()
        }
        _ => "Nothing matches here. All looks through every kind.".into(),
    }
}

/// What a plugin puts where, from the places its manifest names.
pub(crate) fn adds(places: &[&str]) -> Vec<(&'static str, &'static str)> {
    let has = |place: &str| places.contains(&place);
    let mut out = Vec::new();
    match (has("control-center/card"), has("control-center/page")) {
        (true, true) => out.push((
            "dashboard",
            "A card in the control center, with a page behind it",
        )),
        (true, false) => out.push(("dashboard", "A card in the control center")),
        (false, true) => out.push(("dashboard", "A page in the control center")),
        (false, false) => {}
    }
    for (place, icon, said) in [
        ("bubble", "bubble_chart", "A bubble beside the island"),
        ("widgets/widget", "widgets", "A widget for the desktop"),
        ("launcher/provider", "search", "Results in the launcher"),
    ] {
        if has(place) {
            out.push((icon, said));
        }
    }
    out
}

/// Whether installed things have a newer release, and how many.
pub(crate) fn updates(catalog: &Value) -> usize {
    items(&catalog["installed"])
        .iter()
        .filter(|entry| truthy(&entry["update"]))
        .count()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn clock() -> Value {
        json!({
            "id": "chrono", "kind": "plugin", "name": "Clock", "installed": false,
            "description": "Clock, stopwatch and timer", "tags": ["time"],
            "maintainers": ["Xonex5"], "update": null, "problem": null,
            "repository": "https://github.com/Xonex5/mochi-clock",
            "plugin": { "lacks": [], "missing": [], "adds": ["widgets/widget"] },
        })
    }

    fn with(mut entry: Value, key: &str, value: Value) -> Value {
        entry[key] = value;
        entry
    }

    fn act(entry: &Value, job: Option<&Value>) -> (&'static str, Act) {
        let offer = offer(entry, job, Some("chrono"), None, false);
        (offer.label, offer.act)
    }

    #[test]
    fn one_click_installs_what_can_install() {
        assert_eq!(act(&clock(), None), ("Install", Act::Add));
        // The page first, when something is missing or it changes a lot.
        let missing = with(clock(), "plugin", json!({ "lacks": [], "missing": ["jq"] }));
        assert_eq!(act(&missing, None), ("Install", Act::Open));
        assert_eq!(offer(&missing, None, None, None, true).act, Act::Add);
        let lacks = with(
            clock(),
            "plugin",
            json!({ "lacks": ["cargo"], "missing": [] }),
        );
        assert_eq!(act(&lacks, None), ("Install", Act::Open));
        assert_eq!(offer(&lacks, None, None, None, true).act, Act::Nothing);
        assert_eq!(
            act(&with(clock(), "plugin", Value::Null), None),
            ("Install", Act::Look)
        );
        assert_eq!(
            act(&with(clock(), "kind", json!("bento")), None),
            ("Install", Act::Look)
        );
        let theme = with(with(clock(), "kind", json!("theme")), "plugin", Value::Null);
        assert_eq!(act(&theme, None), ("Install", Act::Add));
        let newer = with(clock(), "problem", json!("Clock needs Mochi 0.9"));
        assert_eq!(act(&newer, None), ("Install", Act::Nothing));
        assert_eq!(line(&newer, None, 0), (Mark::Bad, "Needs Mochi 0.9".into()));
    }

    #[test]
    fn the_button_follows_the_work() {
        let job = |state: &str, action: &str| {
            json!({ "id": 7, "action": action, "target": "chrono", "state": state,
                "step": "building", "since": 100, "stopping": false })
        };
        let waiting = job("waiting", "add");
        assert_eq!(act(&clock(), Some(&waiting)), ("Cancel", Act::Cancel(7)));
        assert_eq!(
            line(&clock(), Some(&waiting), 112),
            (Mark::Waiting, "Waiting its turn".into())
        );
        let running = job("running", "add");
        assert_eq!(act(&clock(), Some(&running)), ("Stop", Act::Cancel(7)));
        assert_eq!(
            line(&clock(), Some(&running), 112),
            (Mark::Busy, "Building, 12 s".into())
        );
        assert_eq!(
            line(&clock(), Some(&running), 190).1,
            "Building, 1 min 30 s"
        );
        let stopping = with(running, "stopping", json!(true));
        assert_eq!(act(&clock(), Some(&stopping)), ("Stopping", Act::Nothing));
        assert_eq!(
            act(&clock(), Some(&job("running", "remove"))),
            ("Working", Act::Nothing)
        );
        let failed = job("failed", "add");
        assert_eq!(act(&clock(), Some(&failed)), ("Try again", Act::Add));
        assert_eq!(
            line(&clock(), Some(&failed), 0),
            (Mark::Bad, "Didn't install".into())
        );

        let installed = with(clock(), "installed", json!(true));
        assert_eq!(
            act(&installed, None),
            ("Settings", Act::Settings("chrono".into()))
        );
        assert_eq!(offer(&installed, None, None, None, false).act, Act::Nothing);
        let old = with(installed, "update", json!("0.4.0"));
        assert_eq!(act(&old, None), ("Update", Act::Update));
        assert_eq!(line(&old, None, 0), (Mark::New, "0.4.0 is out".into()));
        let same = with(old.clone(), "update", json!("a newer 0.4.0"));
        assert_eq!(line(&same, None, 0).1, "A newer 0.4.0 is out");
        assert_eq!(
            act(&old, Some(&job("failed", "update"))),
            ("Try again", Act::Update)
        );
        let theme = json!({ "kind": "theme", "installed": true });
        assert_eq!(offer(&theme, None, None, Some(false), false).act, Act::Use);
        assert_eq!(offer(&theme, None, None, Some(true), false).label, "In use");
    }

    #[test]
    fn a_package_finds_its_job() {
        let jobs = json!([
            { "id": 1, "action": "add", "target": "clock", "state": "done" },
            { "id": 2, "action": "update", "target": "", "state": "running", "of": "headset" },
            { "id": 3, "action": "add", "target": "bento:clock", "state": "waiting" },
        ]);
        assert_eq!(job_for(&jobs, "bento:clock").map(job_id), Some(3));
        assert_eq!(job_for(&jobs, "clock").map(job_id), Some(3));
        assert_eq!(job_for(&jobs, "headset").map(job_id), Some(2));
        assert!(job_for(&jobs, "gamma").is_none());
        assert_eq!(job_now(&jobs).map(job_id), Some(2));
        assert_eq!(waiting(&jobs), 1);
        let ended = json!([
            { "id": 1, "action": "add", "target": "clock", "state": "failed" },
            { "id": 2, "action": "add", "target": "gamma", "state": "done" },
        ]);
        assert_eq!(job_now(&ended).map(job_id), Some(2));
        assert!(job_now(&Value::Null).is_none());
    }

    #[test]
    fn the_status_line_names_what_it_does() {
        let catalog = json!({ "packages": [clock()], "installed": [] });
        let say = |job: Value| job_text(&job, &catalog, 112).1;
        assert_eq!(
            say(
                json!({ "action": "add", "target": "chrono", "of": "chrono", "state": "running",
                "step": "building", "since": 100, "done": [] })
            ),
            "Installing Clock: building, 12 s"
        );
        assert_eq!(
            say(
                json!({ "action": "update", "target": "", "of": "chrono", "state": "running",
                "step": "fetching", "since": 112, "done": [] })
            ),
            "Updating everything: downloading Clock"
        );
        assert_eq!(
            say(
                json!({ "action": "add", "target": "bento:cozy", "of": "chrono",
                "state": "running", "step": "building" })
            ),
            "Installing cozy: building Clock"
        );
        assert_eq!(
            say(json!({ "action": "add", "target": "git:github.com/a/b", "state": "running" })),
            "Installing github.com/a/b"
        );
        assert_eq!(
            say(
                json!({ "action": "add", "target": "chrono", "state": "done",
                "done": [{ "kind": "plugin", "id": "chrono", "name": "Clock" }] })
            ),
            "Clock is installed and on"
        );
        assert_eq!(
            say(
                json!({ "action": "update", "target": "chrono", "state": "done",
                "done": [{ "kind": "plugin", "id": "chrono", "name": "Clock" }] })
            ),
            "Clock is updated"
        );
        assert_eq!(
            say(json!({ "action": "update", "target": "chrono", "state": "done", "done": [] })),
            "Clock has nothing newer"
        );
        assert_eq!(
            say(json!({ "action": "use", "target": "mine", "state": "done" })),
            "Switched to your own setup"
        );
        assert_eq!(
            job_text(
                &json!({ "action": "add", "target": "chrono", "state": "failed",
                    "error": "no network\nmore" }),
                &catalog,
                0
            ),
            (Mark::Bad, "Clock didn't install: no network".into())
        );
        assert_eq!(
            say(json!({ "action": "update", "target": "", "state": "failed", "error": "x" })),
            "Something didn't update: x"
        );
    }

    #[test]
    fn what_is_installed_says_where_from() {
        let catalog = json!({ "packages": [clock(), { "id": "cozy", "name": "Cozy desk" }] });
        let say = |entry: Value| origin(&entry, &catalog);
        assert_eq!(
            say(json!({ "source": "bento:chrono" })),
            "From the registry, by Xonex5"
        );
        assert_eq!(
            say(json!({ "source": "bento:gone:1.0", "by": "cozy" })),
            "From the registry, with Cozy desk"
        );
        assert_eq!(
            say(json!({ "source": "bento:friends/clock" })),
            "From friends/clock"
        );
        assert_eq!(
            say(json!({ "source": "git:github.com/a/b" })),
            "github.com/a/b"
        );
    }

    #[test]
    fn what_is_installed_says_if_it_is_current() {
        let newest = json!({ "newest": true, "update": null });
        let old = json!({ "newest": false, "update": "0.3.0" });
        let link = json!({ "newest": false, "update": null, "unchecked": true });
        assert_eq!(release(&newest), Release::Newest);
        assert_eq!(release(&old), Release::Old("0.3.0".into()));
        assert_eq!(release(&link), Release::Ask);
        assert_eq!(release(&json!({ "update": null })), Release::Unknown);

        let say = |installed: Value, checked: Value| {
            installed_text(&json!({ "installed": installed, "checked": checked }), 1000)
        };
        assert_eq!(
            say(json!([newest, newest]), json!(970)),
            "2 packages, all up to date, checked just now"
        );
        assert_eq!(
            say(json!([newest]), json!(700)),
            "1 package, up to date, checked 5 min ago"
        );
        assert_eq!(
            say(json!([newest, old]), json!(970)),
            "2 packages, 1 update, checked just now"
        );
        // One that nobody asked about isn't called current.
        assert_eq!(say(json!([newest, link]), Value::Null), "2 packages");
        assert_eq!(ago(2 * 3600), "2 h ago");
        assert_eq!(ago(100_000), "yesterday");
        assert_eq!(ago(300_000), "3 days ago");
    }

    #[test]
    fn the_field_takes_words_links_and_people() {
        assert_eq!(typed("clock"), Typed::Words);
        assert_eq!(typed("a clock/timer"), Typed::Words);
        assert_eq!(typed("https://git"), Typed::Words);
        assert_eq!(typed("github.com/"), Typed::Words);
        assert_eq!(
            typed("https://github.com/Xonex5/"),
            Typed::Person("github.com/xonex5".into())
        );
        for link in [
            "https://github.com/Xonex5/mochi-clock",
            "github.com/a/b",
            "gist.github.com/someone/0123",
            "https://git.example.org/b",
            "~/my-bento",
            "/home/me/clock",
            "git@github.com:a/b",
        ] {
            assert_eq!(typed(link), Typed::Link(link.into()), "{link}");
        }
    }

    #[test]
    fn discover_finds_by_word_kind_link_and_person() {
        let clock = clock();
        for query in [
            "",
            "  TIMER clock ",
            "xonex5",
            "https://github.com/Xonex5/",
            "https://github.com/xonex5/mochi-clock.git",
        ] {
            assert!(found(&clock, "all", query), "{query}");
        }
        for query in [
            "weather",
            "https://github.com/Xone",
            "https://github.com/Xonex5/mochi-gamma",
        ] {
            assert!(!found(&clock, "all", query), "{query}");
        }
        assert!(found(&clock, "plugin", ""));
        // It adds one, whatever its tags say.
        assert!(found(&clock, "widget", ""));
        assert!(!found(&clock, "theme", ""));
        assert!(!found(&clock, "theme", "clock"));
        assert!(found(&clock, "theme", "https://github.com/Xonex5/"));
    }

    #[test]
    fn packages_go_by_their_names() {
        let list = [
            with(with(clock(), "id", json!("a")), "name", json!("Sunshine")),
            with(with(clock(), "id", json!("b")), "name", json!("clock")),
            with(with(clock(), "id", json!("c")), "name", json!("GitHub")),
        ];
        let names: Vec<&str> = listed(&list, "all", "")
            .iter()
            .map(|entry| text(&entry["name"]))
            .collect();
        assert_eq!(names, ["clock", "GitHub", "Sunshine"]);
    }

    #[test]
    fn an_empty_list_says_what_to_do() {
        assert_eq!(count_text(13, 13, 0), "13 packages");
        assert_eq!(count_text(2, 13, 1), "2 of 13 packages, 1 update");
        assert!(nothing(0, "all", "x").contains("lists nothing yet"));
        assert!(nothing(3, "all", "github.com/someone").contains("Nothing by someone"));
        assert!(nothing(3, "theme", "").contains("No themes yet"));
        assert!(nothing(3, "theme", "dark").contains("All looks through"));
        assert_eq!(
            unread("can't reach the registry bento: no route."),
            "Can't reach the registry bento: no route. Check your connection, then refresh."
        );
    }

    #[test]
    fn a_plugin_says_what_it_adds() {
        let said = |places: &[&str]| {
            adds(places)
                .into_iter()
                .map(|(_, said)| said)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            said(&[
                "control-center/card",
                "control-center/page",
                "mochi/preload",
                "bubble"
            ]),
            [
                "A card in the control center, with a page behind it",
                "A bubble beside the island"
            ]
        );
        assert!(said(&[]).is_empty());
    }
}
