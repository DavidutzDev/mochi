//! `mochi bento publish`: lists a package in the registry, or its new
//! version. Run in the package's repository, it reads the package as `add`
//! would, writes its `packages/<id>.toml`, or moves the one there to this
//! commit, and opens the pull request with `gh`, from a fork of the
//! registry. `--print` only prints the file, to send by hand.

use std::path::Path;
use std::process::{Command, Stdio};

use mochi_core::toml::{Table, Value};
use mochi_core::{themes, version};
use mochi_plugins::Manifest;
use mochi_plugins::registry::{Details, Kind};

use super::{apply, manifest};

/// Where the default registry takes pull requests.
pub const REPOSITORY: &str = "DavidutzDev/bento";

#[derive(Debug, Default)]
pub struct Options {
    /// The registry's repository, as `owner/name`.
    pub registry: Option<String>,
    pub tags: Vec<String>,
    /// An SPDX license, when the LICENSE file doesn't say.
    pub license: Option<String>,
    /// The oldest Mochi a plugin works with; themes and bentos say it in
    /// their manifest.
    pub mochi: Option<String>,
    pub print: bool,
    pub yes: bool,
}

/// What the package in a directory says about itself.
struct About {
    id: String,
    kind: Kind,
    name: String,
    description: String,
    version: String,
    /// What a plugin runs, for who looks at the pull request.
    runs: Vec<String>,
}

pub fn publish(dir: &Path, options: &Options) -> Result<(), String> {
    let dir = std::fs::canonicalize(dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    let git = |args: &[&str]| run("git", &dir, args);
    let commit = git(&["rev-parse", "HEAD"]).map_err(|_| {
        format!(
            "{} isn't a git repository with a commit: the registry pins commits",
            dir.display()
        )
    })?;
    if !git(&["status", "--porcelain"])?.is_empty() {
        return Err("commit your changes first: the registry pins what's committed".into());
    }
    let remote = git(&["config", "--get", "remote.origin.url"])
        .map_err(|_| "the repository has no `origin` remote to publish from".to_owned())?;
    let repository = https(&remote).ok_or_else(|| {
        format!("the registry needs an https repository, and `origin` is {remote}")
    })?;
    let published = git(&["ls-remote", "origin"])?;
    if !published.lines().any(|line| line.starts_with(&commit)) {
        return Err(format!(
            "push {} first: the registry reads it from {repository}",
            &commit[..10]
        ));
    }

    if !options.print {
        apply::check_dir(&dir)?;
    }
    let about = read(&dir)?;
    if let Some(mochi) = &options.mochi
        && version::parse(mochi).is_none()
    {
        return Err(format!(
            "--mochi {mochi} isn't a version, like {}",
            version::VERSION
        ));
    }
    if options.license.is_none() && !has_license(&dir) {
        eprintln!(
            "It has no LICENSE file, so Discover shows an unknown license. Add one, or name it with --license, like --license MIT."
        );
    }

    if options.print {
        println!("# packages/{}.toml", about.id);
        print!("{}", file(None, &repository, &commit, options)?);
        return Ok(());
    }

    let registry = options
        .registry
        .clone()
        .unwrap_or_else(|| REPOSITORY.to_owned());
    let gh = |args: &[&str]| run("gh", &dir, args);
    gh(&["auth", "status"]).map_err(|_| {
        "publishing opens a pull request with gh: install it and run `gh auth login`, or use --print"
            .to_owned()
    })?;
    let login = gh(&["api", "user", "--jq", ".login"])?;

    let scratch = std::env::temp_dir().join(format!("mochi-publish-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&scratch);
    let result = (|| -> Result<Option<String>, String> {
        let url = format!("https://github.com/{registry}");
        // Whole, since a shallow clone can't be pushed to a fork that's
        // behind.
        run(
            "git",
            Path::new("/"),
            &["clone", "--quiet", &url, &scratch.to_string_lossy()],
        )?;
        let path = scratch.join("packages").join(format!("{}.toml", about.id));
        let listed = std::fs::read_to_string(&path).ok();
        let before = listed.as_deref().and_then(pinned);
        if before.as_ref() == Some(&commit) {
            return Err(format!(
                "the registry lists {} at this commit already",
                about.id
            ));
        }
        // The version listed, when its commit is in this repository.
        let old = before
            .as_ref()
            .and_then(|before| {
                git(&["show", &format!("{before}:{}", manifest_of(about.kind))]).ok()
            })
            .and_then(|text| listed_version(&text, about.kind));
        if old.is_some() && old == version::parse(&about.version) {
            return Err(format!(
                "the registry lists {} {} already: raise `version` in {}, commit and push",
                about.id,
                about.version,
                manifest_of(about.kind)
            ));
        }
        let text = file(listed.as_deref(), &repository, &commit, options)
            .map_err(|error| format!("packages/{}.toml: {error}", about.id))?;
        eprintln!("\npackages/{}.toml:\n\n{text}", about.id);
        if !options.yes && !ask(&format!("Open a pull request on {registry}?")) {
            return Ok(None);
        }
        std::fs::create_dir_all(path.parent().expect("in packages/"))
            .map_err(|error| error.to_string())?;
        std::fs::write(&path, text).map_err(|error| error.to_string())?;

        let at = |args: &[&str]| run("git", &scratch, args);
        let branch = format!("{}-{}", about.id, about.version);
        let (owner, name) = registry.split_once('/').unwrap_or(("", &registry));
        // Nobody can fork their own repository, so its owner sends a branch.
        let head = if owner.eq_ignore_ascii_case(&login) {
            at(&["remote", "add", "fork", &url])?;
            branch.clone()
        } else {
            gh(&["repo", "fork", &registry, "--clone=false", "--remote=false"])?;
            at(&[
                "remote",
                "add",
                "fork",
                &format!("https://github.com/{login}/{name}"),
            ])?;
            format!("{login}:{branch}")
        };
        at(&["checkout", "--quiet", "-b", &branch])?;
        at(&["add", "packages"])?;
        let title = format!("{} {}", about.id, about.version);
        at(&["commit", "--quiet", "-m", &title])?;
        at(&[
            "-c",
            "credential.helper=",
            "-c",
            "credential.helper=!gh auth git-credential",
            "push",
            "--quiet",
            "--force",
            "fork",
            &format!("HEAD:{branch}"),
        ])?;
        let url = gh(&[
            "pr",
            "create",
            "--repo",
            &registry,
            "--head",
            &head,
            "--title",
            &title,
            "--body",
            &body(&about, &repository, &commit, before.as_deref()),
        ])?;
        Ok(Some(url))
    })();
    let _ = std::fs::remove_dir_all(&scratch);
    match result? {
        Some(url) => eprintln!(
            "Opened {url}\nOnce it's merged, {} is in Discover within a few minutes.",
            about.name
        ),
        None => eprintln!("Nothing sent."),
    }
    Ok(())
}

fn manifest_of(kind: Kind) -> &'static str {
    match kind {
        Kind::Plugin => mochi_plugins::manifest::FILE,
        Kind::Theme => themes::MANIFEST,
        Kind::Bento => manifest::FILE,
    }
}

/// What the directory's manifest says.
fn read(dir: &Path) -> Result<About, String> {
    if dir.join(manifest::FILE).is_file() {
        let bento = manifest::Bento::load(dir)?;
        let about = bento.bento;
        return Ok(About {
            id: about.id,
            kind: Kind::Bento,
            name: about.name,
            description: about.description,
            version: about.version,
            runs: bento
                .plugins
                .values()
                .map(|source| format!("It brings the plugin `{source}`."))
                .collect(),
        });
    }
    if dir.join(themes::MANIFEST).is_file() {
        let text = std::fs::read_to_string(dir.join(themes::MANIFEST))
            .map_err(|error| error.to_string())?;
        let theme = themes::ThemeFile::parse(&text)?.theme;
        return Ok(About {
            id: theme.id,
            kind: Kind::Theme,
            name: theme.name,
            description: theme.description,
            version: theme.version,
            runs: Vec::new(),
        });
    }
    let manifest = Manifest::load(dir).map_err(|error| error.to_string())?;
    let runs = runs(&Details::of_plugin(&manifest, dir));
    let plugin = manifest.plugin;
    Ok(About {
        id: plugin.id,
        kind: Kind::Plugin,
        name: plugin.name,
        description: plugin.description,
        version: plugin.version,
        runs,
    })
}

/// What a plugin runs and reads, a sentence each.
fn runs(details: &Details) -> Vec<String> {
    let list = |names: &[String]| {
        let names: Vec<String> = names.iter().map(|name| format!("`{name}`")).collect();
        names.join(", ")
    };
    let mut out = Vec::new();
    match &details.starts {
        Some(starts) => out.push(format!("It runs `{starts}`.")),
        None => out.push("It has views and no program of its own.".to_owned()),
    }
    if let Some(build) = &details.build {
        out.push(format!("`{build}` builds it."));
    }
    if !details.needs.is_empty() {
        out.push(format!("It uses {}.", list(&details.needs)));
    }
    if !details.reads.is_empty() {
        out.push(format!("It reads the state of {}.", list(&details.reads)));
    }
    out
}

/// The pull request's text: what the package is, and where to look at it.
fn body(about: &About, repository: &str, commit: &str, before: Option<&str>) -> String {
    let mut text = format!("{}, a {}", about.name, about.kind.as_str());
    if about.description.is_empty() {
        text.push('.');
    } else {
        text.push_str(&format!(": {}", about.description));
    }
    if repository.starts_with("https://github.com/") {
        text.push_str(&format!("\n\n[Its code]({repository}/tree/{commit})"));
        if let Some(before) = before {
            text.push_str(&format!(
                ", and [what changed]({repository}/compare/{before}...{commit}) since the version listed"
            ));
        }
        text.push('.');
    } else {
        text.push_str(&format!(
            "\n\nIts code is at {repository}, commit {commit}."
        ));
    }
    if !about.runs.is_empty() {
        text.push_str(&format!("\n\n{}", about.runs.join(" ")));
    }
    text.push_str("\n\nSent with `mochi bento publish`.");
    text
}

/// The commit a package file lists.
fn pinned(text: &str) -> Option<String> {
    let table: Table = mochi_core::toml::from_str(text).ok()?;
    Some(table.get("commit")?.as_str()?.to_owned())
}

/// The version in a manifest of `kind`.
fn listed_version(text: &str, kind: Kind) -> Option<[u64; 3]> {
    let table: Table = mochi_core::toml::from_str(text).ok()?;
    version::parse(table.get(kind.as_str())?.get("version")?.as_str()?)
}

/// `packages/<id>.toml` for `commit`: a new one, or the one there with what
/// changed.
fn file(
    listed: Option<&str>,
    repository: &str,
    commit: &str,
    options: &Options,
) -> Result<String, String> {
    let mut table: Table = match listed {
        Some(text) => mochi_core::toml::from_str(text).map_err(|error| error.to_string())?,
        None => Table::new(),
    };
    if let Some(from) = table.get("repository").and_then(Value::as_str)
        && !from
            .trim_end_matches(".git")
            .eq_ignore_ascii_case(repository)
    {
        return Err(format!(
            "that id is listed already, from {from}: pick another `id`, or change `repository` there by hand if yours moved"
        ));
    }
    // What Mochi 0.5.0 wrote, which the manifest says now.
    let old = table.contains_key("release");
    for key in ["kind", "name", "description", "homepage", "release"] {
        table.remove(key);
    }
    let mut changed = false;
    let mut set = |key: &str, value: Value| {
        table.insert(key.to_owned(), value);
        changed = true;
    };
    if !options.tags.is_empty() {
        let tags = options.tags.iter().map(|tag| tag.trim().to_lowercase());
        set("tags", Value::Array(tags.map(Value::String).collect()));
    }
    if let Some(license) = &options.license {
        set("license", Value::String(license.clone()));
    }
    if let Some(mochi) = &options.mochi {
        set("mochi", Value::String(mochi.clone()));
    }
    // Only the commit moves: one line, and the file stays as it was.
    if let Some(text) = listed
        && !old
        && !changed
    {
        let mut moved = false;
        let lines: Vec<String> = text
            .lines()
            .map(|line| {
                if !moved && line.split('=').next().map(str::trim) == Some("commit") {
                    moved = true;
                    format!("commit = \"{commit}\"")
                } else {
                    line.to_owned()
                }
            })
            .collect();
        if moved {
            return Ok(lines.join("\n") + "\n");
        }
    }
    table.insert("commit".into(), Value::String(commit.to_owned()));
    table.insert("repository".into(), Value::String(repository.to_owned()));
    mochi_core::toml::to_string(&table).map_err(|error| error.to_string())
}

/// `origin` as the https URL the registry takes: `git@github.com:o/r.git`
/// and `ssh://git@host/o/r` become `https://github.com/o/r`.
fn https(remote: &str) -> Option<String> {
    let remote = remote.trim().trim_end_matches('/').trim_end_matches(".git");
    if remote.starts_with("https://") {
        return Some(remote.to_owned());
    }
    if let Some(rest) = remote.strip_prefix("git@") {
        let (host, path) = rest.split_once(':')?;
        return Some(format!("https://{host}/{path}"));
    }
    if let Some(rest) = remote.strip_prefix("ssh://") {
        let rest = rest.split_once('@').map_or(rest, |(_, rest)| rest);
        return Some(format!("https://{rest}"));
    }
    None
}

/// Whether there's a file the registry reads the license from.
fn has_license(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|entries| {
        entries.flatten().any(|entry| {
            let name = entry.file_name().to_string_lossy().to_uppercase();
            ["LICENSE", "LICENCE", "COPYING"]
                .iter()
                .any(|stem| name.starts_with(stem))
        })
    })
}

/// Runs a program in `dir` and returns what it printed, trimmed.
fn run(program: &str, dir: &Path, args: &[&str]) -> Result<String, String> {
    let output = Command::new(program)
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::null())
        .output()
        .map_err(|error| format!("cannot run {program}: {error}"))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    } else {
        let said = String::from_utf8_lossy(&output.stderr);
        Err(format!(
            "{program} {}: {}",
            args.first().unwrap_or(&""),
            said.trim()
        ))
    }
}

fn ask(question: &str) -> bool {
    use std::io::Write as _;
    eprint!("{question} [y/N] ");
    let _ = std::io::stderr().flush();
    let mut answer = String::new();
    let _ = std::io::stdin().read_line(&mut answer);
    matches!(answer.trim(), "y" | "Y" | "yes")
}

#[cfg(test)]
mod tests {
    use super::*;

    const REPO: &str = "https://github.com/someone/clock";

    #[test]
    fn remotes_become_https() {
        assert_eq!(
            https("git@github.com:someone/mochi-dusk.git").as_deref(),
            Some("https://github.com/someone/mochi-dusk")
        );
        assert_eq!(
            https("ssh://git@codeberg.org/someone/dusk").as_deref(),
            Some("https://codeberg.org/someone/dusk")
        );
        assert_eq!(
            https("https://github.com/someone/dusk/").as_deref(),
            Some("https://github.com/someone/dusk")
        );
        assert_eq!(https("/home/someone/dusk"), None);
    }

    #[test]
    fn a_new_package_is_a_few_lines() {
        let options = Options {
            tags: vec!["Time".into(), " widget".into()],
            ..Options::default()
        };
        let text = file(None, REPO, &"a".repeat(40), &options).unwrap();
        let table: Table = mochi_core::toml::from_str(&text).unwrap();
        assert_eq!(table.len(), 3, "{text}");
        assert_eq!(table["repository"].as_str(), Some(REPO));
        assert_eq!(
            table["tags"].as_array().unwrap()[1].as_str(),
            Some("widget")
        );
        assert_eq!(pinned(&text), Some("a".repeat(40)));
    }

    #[test]
    fn an_update_changes_one_line() {
        let listed = format!(
            "# Mine.\nrepository = \"{REPO}.git\"\ncommit = \"{}\"\ntags = [\n  \"time\",\n]\n\n[[withdrawn]]\nversion = \"0.1.0\"\ncommit = \"{}\"\nreason = \"It stops\"\n",
            "a".repeat(40),
            "b".repeat(40)
        );
        let moved = file(Some(&listed), REPO, &"c".repeat(40), &Options::default()).unwrap();
        assert_eq!(moved, listed.replace(&"a".repeat(40), &"c".repeat(40)));

        let options = Options {
            mochi: Some("0.6.0".into()),
            ..Options::default()
        };
        let text = file(Some(&listed), REPO, &"c".repeat(40), &options).unwrap();
        let table: Table = mochi_core::toml::from_str(&text).unwrap();
        assert_eq!(table["mochi"].as_str(), Some("0.6.0"));
        assert_eq!(table["withdrawn"].as_array().unwrap().len(), 1);

        let theirs = file(
            Some(&listed),
            "https://github.com/other/clock",
            &"c".repeat(40),
            &Options::default(),
        );
        assert!(theirs.unwrap_err().contains("listed already"));
    }

    #[test]
    fn a_file_mochi_0_5_wrote_gets_short() {
        let listed = format!(
            "kind = \"plugin\"\nname = \"Clock\"\ndescription = \"Time\"\nrepository = \"{REPO}\"\nmaintainers = [\"someone\"]\nlicense = \"MIT\"\ntags = [\"time\"]\n\n[[release]]\nversion = \"0.1.0\"\ncommit = \"{}\"\nmochi = \"0.5.0\"\n",
            "a".repeat(40)
        );
        let text = file(Some(&listed), REPO, &"c".repeat(40), &Options::default()).unwrap();
        let table: Table = mochi_core::toml::from_str(&text).unwrap();
        let keys: Vec<&str> = table.keys().map(String::as_str).collect();
        assert_eq!(keys.len(), 5, "{text}");
        assert!(!text.contains("release") && !text.contains("kind"));
        assert_eq!(pinned(&text), Some("c".repeat(40)));
    }

    #[test]
    fn the_pull_request_links_to_the_code() {
        let about = About {
            id: "clock".into(),
            kind: Kind::Plugin,
            name: "Clock".into(),
            description: "Shows the time".into(),
            version: "1.0.0".into(),
            runs: runs(&Details {
                starts: Some("bin/clock".into()),
                needs: vec!["curl".into(), "jq".into()],
                ..Details::default()
            }),
        };
        let text = body(&about, REPO, "cc", Some("aa"));
        assert!(text.starts_with("Clock, a plugin: Shows the time\n"));
        assert!(text.contains(&format!("({REPO}/tree/cc)")), "{text}");
        assert!(text.contains(&format!("({REPO}/compare/aa...cc)")));
        assert!(text.contains("It runs `bin/clock`. It uses `curl`, `jq`."));
        assert!(!body(&about, REPO, "cc", None).contains("compare"));
    }
}
