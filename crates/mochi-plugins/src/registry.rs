//! Bento's registry: an index of plugins, themes and bentos, each pinned to
//! a commit.
//!
//! The registry is a git repository, <https://github.com/DavidutzDev/bento>,
//! with a file per package, `packages/<id>.toml`:
//!
//! ```toml
//! repository = "https://github.com/User/mochi-pomodoro"
//! commit = "4f1c2a9d0e7b5a3c1d2e3f4a5b6c7d8e9f0a1b2c"
//! tags = ["productivity", "widget"]
//! ```
//!
//! A person approves each of these files. Its `bento.py` reads the rest from
//! the package's repository at that commit and publishes every package
//! together as `index.json`, which is what this reads: Mochi downloads it
//! and keeps it in `$XDG_CACHE_HOME/mochi/bento/`. The code stays in each
//! package's own repository, and installing clones it at the commit listed.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use mochi_protocol::version;
use serde::{Deserialize, Serialize};

/// The registry Mochi knows without being told: its name in `bento:`
/// sources, and where its index is.
pub const DEFAULT: (&str, &str) = ("bento", "https://davidutzdev.github.io/bento/index.json");

/// The index's format. A newer one is refused, so an old Mochi says to
/// update instead of misreading it.
pub const FORMAT: u32 = 1;

/// How long a downloaded index counts as current.
const FRESH: Duration = Duration::from_secs(600);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Plugin,
    Theme,
    Bento,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Plugin => "plugin",
            Self::Theme => "theme",
            Self::Bento => "bento",
        }
    }
}

/// A package in `index.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Package {
    pub kind: Kind,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Where its code is: an `https://` URL `git clone` takes.
    pub repository: String,
    /// Who looks after it, by GitHub name.
    pub maintainers: Vec<String>,
    /// An SPDX license, like `MIT`.
    pub license: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub homepage: Option<String>,
    /// Pictures of it, as URLs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub screenshots: Vec<String>,
    #[serde(rename = "release")]
    pub releases: Vec<Release>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Release {
    /// The version its manifest says.
    pub version: String,
    /// The full commit that gets installed.
    pub commit: String,
    /// The oldest Mochi it works with.
    pub mochi: String,
    /// Why it shouldn't be installed any more. Installed ones keep
    /// working, with a warning.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub yanked: Option<String>,
    /// Why it must not run: Mochi refuses to install it and stops it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub malicious: Option<String>,
}

impl Package {
    /// The release to install: `wanted`, or the newest this Mochi runs.
    /// Yanked and malicious ones are never picked.
    pub fn pick(&self, wanted: Option<&str>) -> Result<&Release, String> {
        let usable = |release: &&Release| release.yanked.is_none() && release.malicious.is_none();
        if let Some(wanted) = wanted {
            let release = self
                .releases
                .iter()
                .find(|release| version::parse(&release.version) == version::parse(wanted))
                .ok_or_else(|| format!("{} has no release {wanted}", self.name))?;
            if let Some(why) = release.malicious.as_ref().or(release.yanked.as_ref()) {
                return Err(format!("{} {wanted} was withdrawn: {why}", self.name));
            }
            version::supports(&release.mochi)
                .map_err(|error| format!("{} {wanted}: {error}", self.name))?;
            return Ok(release);
        }
        let mut candidates: Vec<&Release> = self.releases.iter().filter(usable).collect();
        candidates.sort_by_key(|release| version::parse(&release.version));
        let newest = candidates
            .last()
            .ok_or_else(|| format!("every release of {} was withdrawn", self.name))?;
        candidates
            .iter()
            .rev()
            .find(|release| version::supports(&release.mochi).is_ok())
            .copied()
            .ok_or_else(|| {
                format!(
                    "{} needs Mochi {} or newer, this is {}",
                    self.name,
                    newest.mochi,
                    version::VERSION
                )
            })
    }

    /// The release at `commit`, if the registry lists it.
    pub fn at(&self, commit: &str) -> Option<&Release> {
        self.releases
            .iter()
            .find(|release| release.commit == commit)
    }
}

/// `index.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Index {
    pub format: u32,
    pub packages: BTreeMap<String, Package>,
    /// What each package's own files say, by id. Beside the packages and
    /// not in them: a Mochi from before these refuses a package with fields
    /// it doesn't know, and skips this.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub details: BTreeMap<String, Details>,
}

/// What a package's files say about it, read from its newest release when
/// the index is made: Discover shows it with nothing downloaded. Fields only
/// get added here, and a reader skips the ones it doesn't know.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Details {
    /// The release these were read from.
    pub version: String,
    /// A plugin's icon: its card's in the control center, or the first it
    /// gives.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Where a plugin shows, as `<module>/<kind>`, like
    /// `control-center/card`, and `bubble` when it has some.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub adds: Vec<String>,
    /// The program a plugin runs, when it has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub starts: Option<String>,
    /// The command that builds that program.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub build: Option<String>,
    /// It has a `flake.nix`, which Nix builds it with.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub flake: bool,
    /// The program is in the repository already, like a script.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub built: bool,
    /// The programs a plugin runs, the modules whose state it reads, the
    /// views it replaces and its actions, by name.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub needs: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub reads: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub replaces: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<String>,
    /// The colors a theme sets, by role, in the versions it has.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub dark: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub light: BTreeMap<String, String>,
    /// The plugins a bento needs, and the themes it brings.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub plugins: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub themes: Vec<String>,
}

impl Details {
    /// What a plugin's manifest and the files next to it say.
    pub fn of_plugin(manifest: &crate::Manifest, dir: &Path) -> Self {
        let offers = &manifest.contributions;
        let icon = offers
            .iter()
            .filter(|offer| offer.target == "control-center" && offer.kind == "card")
            .chain(offers)
            .find_map(|offer| offer.icon.clone());
        let mut adds: Vec<String> = Vec::new();
        let bubble = manifest.bubbles.is_some().then(|| "bubble".to_owned());
        for place in offers
            .iter()
            .map(|offer| format!("{}/{}", offer.target, offer.kind))
            .chain(bubble)
        {
            if !adds.contains(&place) {
                adds.push(place);
            }
        }
        let backend = manifest.backend.as_ref();
        Self {
            version: manifest.plugin.version.clone(),
            icon,
            adds,
            starts: backend.map(|backend| backend.exec.clone()),
            build: backend.and_then(|backend| backend.build.clone()),
            flake: dir.join("flake.nix").is_file(),
            built: backend.is_some_and(|backend| dir.join(&backend.exec).is_file()),
            needs: backend
                .map(|backend| backend.needs.clone())
                .unwrap_or_default(),
            reads: manifest.uses.state.clone(),
            replaces: manifest.views.overrides.clone(),
            actions: manifest
                .actions
                .iter()
                .map(|action| action.name.clone())
                .collect(),
            ..Self::default()
        }
    }
}

impl Index {
    pub fn parse(text: &str) -> Result<Self, String> {
        let index: Self = serde_json::from_str(text).map_err(|error| error.to_string())?;
        if index.format > FORMAT {
            return Err(format!(
                "the registry's index is format {}, and this Mochi reads {FORMAT}: update Mochi",
                index.format
            ));
        }
        Ok(index)
    }

    pub fn get(&self, id: &str) -> Result<&Package, String> {
        self.packages
            .get(id)
            .ok_or_else(|| format!("the registry has no {id:?}"))
    }

    /// Packages whose id, name, description or tags contain `query`,
    /// ignoring case; every one without a query.
    pub fn search<'a>(
        &'a self,
        query: &str,
        kind: Option<Kind>,
    ) -> impl Iterator<Item = (&'a String, &'a Package)> {
        let query = query.to_lowercase();
        self.packages.iter().filter(move |(id, package)| {
            kind.is_none_or(|kind| package.kind == kind)
                && (query.is_empty()
                    || id.contains(&query)
                    || package.name.to_lowercase().contains(&query)
                    || package.description.to_lowercase().contains(&query)
                    || package.tags.iter().any(|tag| tag.to_lowercase() == query))
        })
    }
}

/// A registry: its name in `bento:<name>/<id>`, and its index's URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Registry {
    pub name: String,
    pub url: String,
}

/// The registries: the default one, then the ones `bento.toml` adds in
/// `[registries]`, which can also point the default elsewhere.
pub fn registries(locations: &crate::Locations) -> Result<Vec<Registry>, String> {
    let installed = crate::bento::Installed::load(&locations.bento).map_err(|e| e.to_string())?;
    let mut list = vec![Registry {
        name: DEFAULT.0.to_owned(),
        url: DEFAULT.1.to_owned(),
    }];
    for (name, url) in installed.registries {
        match list.iter_mut().find(|registry| registry.name == name) {
            Some(registry) => registry.url = url,
            None => list.push(Registry { name, url }),
        }
    }
    Ok(list)
}

/// A registry by name, the default one without.
pub fn registry(locations: &crate::Locations, name: Option<&str>) -> Result<Registry, String> {
    let name = name.unwrap_or(DEFAULT.0);
    registries(locations)?
        .into_iter()
        .find(|registry| registry.name == name)
        .ok_or_else(|| format!("no registry called {name:?}; add it to [registries] in bento.toml"))
}

/// An index, and how current it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Look {
    pub index: Index,
    /// When it was downloaded.
    pub at: Option<SystemTime>,
    /// Why this is the kept copy, when a new one was wanted.
    pub stale: Option<String>,
}

/// A registry's index, as [`look`] finds it.
// Only commands run in a terminal load an index, so it says there when it
// falls back to the kept copy.
#[allow(clippy::print_stderr)]
pub fn load(registry: &Registry, cache: &Path, refresh: bool) -> Result<Index, String> {
    let look = look(registry, cache, refresh)?;
    if let Some(error) = look.stale {
        eprintln!(
            "mochi: can't reach the registry {} ({error}), using the copy from before",
            registry.name
        );
    }
    Ok(look.index)
}

/// A registry's index: the copy kept in `cache` while it's fresh, or a new
/// download, or the kept copy when the download fails.
pub fn look(registry: &Registry, cache: &Path, refresh: bool) -> Result<Look, String> {
    let kept = cache.join(format!("{}.json", registry.name));
    let at = std::fs::metadata(&kept)
        .and_then(|meta| meta.modified())
        .ok();
    let age = at.and_then(|at| SystemTime::now().duration_since(at).ok());
    if !refresh
        && age.is_some_and(|age| age < FRESH)
        && let Ok(index) = read(&kept)
    {
        return Ok(Look {
            index,
            at,
            stale: None,
        });
    }
    match download(&registry.url) {
        Ok(text) => {
            let index =
                Index::parse(&text).map_err(|error| format!("{}: {error}", registry.url))?;
            let _ = std::fs::create_dir_all(cache);
            let temporary = kept.with_extension("json.new");
            if std::fs::write(&temporary, &text).is_ok() {
                let _ = std::fs::rename(&temporary, &kept);
            }
            Ok(Look {
                index,
                at: Some(SystemTime::now()),
                stale: None,
            })
        }
        Err(error) => match read(&kept) {
            Ok(index) => Ok(Look {
                index,
                at,
                stale: Some(error),
            }),
            Err(_) => Err(format!(
                "can't reach the registry {}: {error}",
                registry.name
            )),
        },
    }
}

/// The kept copy only, never downloading: for mochid, which checks at
/// start that no plugin it runs was withdrawn.
pub fn cached(registry: &Registry, cache: &Path) -> Option<Index> {
    read(&cache.join(format!("{}.json", registry.name))).ok()
}

fn read(path: &Path) -> Result<Index, String> {
    let text = std::fs::read_to_string(path).map_err(|error| error.to_string())?;
    Index::parse(&text)
}

/// An `https://` URL with curl, or a `file://` one, for registries on disk.
fn download(url: &str) -> Result<String, String> {
    if let Some(path) = url.strip_prefix("file://") {
        return std::fs::read_to_string(path).map_err(|error| format!("{path}: {error}"));
    }
    let output = std::process::Command::new("curl")
        .args(["-fsSL", "--proto", "=https", "--max-time", "20", url])
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|error| format!("cannot run curl: {error}"))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(plain(String::from_utf8_lossy(&output.stderr).trim()).to_owned())
    }
}

/// What curl says, without its name and number: `curl: (6) Could not ...`.
fn plain(error: &str) -> &str {
    error
        .strip_prefix("curl: (")
        .and_then(|rest| rest.split_once(") "))
        .map_or(error, |(_, said)| said)
}

/// Why the registry withdrew what a `bento:` source installed at `commit`,
/// from the index kept in the cache, never downloading: `Err` when it
/// withdrew it as harmful, `Ok(Some)` when only yanked.
pub fn withdrawn(
    locations: &crate::Locations,
    source: &crate::Source,
    commit: &str,
) -> Result<Option<String>, String> {
    let crate::Source::Registry { registry, id, .. } = source else {
        return Ok(None);
    };
    let Ok(registry) = self::registry(locations, registry.as_deref()) else {
        return Ok(None);
    };
    let Some(index) = cached(&registry, &cache_dir()) else {
        return Ok(None);
    };
    let Some(release) = index
        .packages
        .get(id)
        .and_then(|package| package.at(commit))
    else {
        return Ok(None);
    };
    if let Some(why) = &release.malicious {
        return Err(format!(
            "the registry withdrew {id} {} as harmful: {why}",
            release.version
        ));
    }
    Ok(release
        .yanked
        .as_ref()
        .map(|why| format!("the registry withdrew {id} {}: {why}", release.version)))
}

/// Where registries' indexes are kept: `$XDG_CACHE_HOME/mochi/bento`.
pub fn cache_dir() -> PathBuf {
    std::env::var_os("XDG_CACHE_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| Path::new(&home).join(".cache")))
        .unwrap_or_else(|| PathBuf::from("/nonexistent"))
        .join("mochi")
        .join("bento")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package(releases: &[(&str, &str)]) -> Package {
        Package {
            kind: Kind::Plugin,
            name: "Clock".into(),
            description: String::new(),
            repository: "https://github.com/User/clock".into(),
            maintainers: vec!["User".into()],
            license: "MIT".into(),
            tags: vec!["time".into()],
            homepage: None,
            screenshots: Vec::new(),
            releases: releases
                .iter()
                .enumerate()
                .map(|(index, (version, mochi))| Release {
                    version: (*version).into(),
                    commit: format!("{index:0>40}"),
                    mochi: (*mochi).into(),
                    yanked: None,
                    malicious: None,
                })
                .collect(),
        }
    }

    #[test]
    fn the_newest_release_this_mochi_runs_is_picked() {
        let mut clock = package(&[("1.0.0", "0.0.1"), ("1.2.0", "0.0.1"), ("2.0.0", "99.0")]);
        assert_eq!(clock.pick(None).unwrap().version, "1.2.0");
        clock.releases[1].yanked = Some("it eats batteries".into());
        assert_eq!(clock.pick(None).unwrap().version, "1.0.0");
        assert!(
            clock
                .pick(Some("1.2.0"))
                .unwrap_err()
                .contains("eats batteries")
        );
        assert!(
            clock
                .pick(Some("2.0.0"))
                .unwrap_err()
                .contains("needs Mochi 99.0")
        );
        clock.releases[0].malicious = Some("it sends your files away".into());
        assert!(clock.pick(None).unwrap_err().contains("needs Mochi 99.0"));
    }

    #[test]
    fn a_plugin_says_where_it_shows_and_what_it_runs() {
        let manifest = crate::Manifest::parse(
            r#"
            [plugin]
            id = "headset"
            name = "Headset"
            version = "0.3.0"
            api = 1
            [backend]
            exec = "target/release/headset"
            build = "cargo build --release"
            needs = ["headsetcontrol"]
            [bubbles]
            area = "right"
            [[contributions]]
            target = "control-center"
            kind = "page"
            id = "page"
            title = "Headset"
            icon = "headphones"
            [[contributions]]
            target = "control-center"
            kind = "card"
            id = "card"
            title = "Headset"
            icon = "headset_mic"
            [[contributions]]
            target = "control-center"
            kind = "card"
            id = "other"
            title = "Chat mix"
            "#,
        )
        .unwrap();
        let details = Details::of_plugin(&manifest, Path::new("/nonexistent"));
        assert_eq!(details.icon.as_deref(), Some("headset_mic"));
        assert_eq!(
            details.adds,
            ["control-center/page", "control-center/card", "bubble"]
        );
        assert_eq!(details.needs, ["headsetcontrol"]);
        assert!(!details.built && !details.flake);
    }

    #[test]
    fn a_registry_out_of_reach_leaves_the_copy_from_before() {
        let dir = std::env::temp_dir().join(format!("mochi-registry-look-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (published, cache) = (dir.join("index.json"), dir.join("cache"));
        let index = Index {
            format: FORMAT,
            packages: BTreeMap::from([("clock".into(), package(&[("1.0.0", "0.0.1")]))]),
            details: BTreeMap::new(),
        };
        std::fs::write(&published, serde_json::to_string(&index).unwrap()).unwrap();
        let registry = Registry {
            name: "bento".into(),
            url: format!("file://{}", published.display()),
        };
        let first = look(&registry, &cache, false).unwrap();
        assert_eq!((&first.index, &first.stale), (&index, &None));
        assert!(first.at.is_some());
        std::fs::remove_file(&published).unwrap();
        // Still fresh, so nothing is asked of it.
        assert_eq!(look(&registry, &cache, false).unwrap().stale, None);
        let kept = look(&registry, &cache, true).unwrap();
        assert_eq!(kept.index, index);
        assert!(kept.at.is_some());
        assert!(kept.stale.is_some());
        assert_eq!(
            plain("curl: (6) Could not resolve host: a.b"),
            "Could not resolve host: a.b"
        );
        assert_eq!(plain("no such file"), "no such file");
        std::fs::remove_dir_all(&cache).unwrap();
        assert!(look(&registry, &cache, false).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_index_reads_searches_and_refuses_newer_formats() {
        let index = Index {
            format: FORMAT,
            packages: BTreeMap::from([("clock".into(), package(&[("1.0.0", "0.0.1")]))]),
            details: BTreeMap::new(),
        };
        let text = serde_json::to_string(&index).unwrap();
        // An index made before there were details, or by a Mochi newer than
        // this one, reads too.
        assert!(!text.contains("details"));
        let newer = text.replace(
            "\"format\":1",
            "\"format\":1,\"details\":{\"clock\":{\"icon\":\"schedule\",\"stars\":4}}",
        );
        let newer = Index::parse(&newer).unwrap();
        assert_eq!(newer.details["clock"].icon.as_deref(), Some("schedule"));
        let read = Index::parse(&text).unwrap();
        assert_eq!(read, index);
        assert_eq!(read.search("TIME", None).count(), 1);
        assert_eq!(read.search("clo", Some(Kind::Theme)).count(), 0);
        assert!(
            Index::parse(&text.replace("\"format\":1", "\"format\":9"))
                .unwrap_err()
                .contains("update Mochi")
        );
    }
}
