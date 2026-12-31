//! Bento's registry: `search` and `info` for the command line, and the
//! `catalog` that Discover shows.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::UNIX_EPOCH;

use mochi_core::themes;
use mochi_plugins::registry::{self, Details, Index, Kind, Package};
use mochi_plugins::{Locations, Manifest, PluginList, Source};

use super::apply;

/// `mochi bento search`.
pub fn search(config_file: &Path, query: &str, kind: Option<&str>) -> Result<(), String> {
    let kind = kind.map(parse_kind).transpose()?;
    let locations = Locations::beside(config_file);
    let registry = registry::registry(&locations, None)?;
    let index = registry::load(&registry, &registry::cache_dir(), false)?;
    let installed = mochi_plugins::bento::Installed::load(&locations.bento)
        .map_err(|error| error.to_string())?;
    let mut found = 0;
    for (id, package) in index.search(query, kind) {
        found += 1;
        let version = match package.pick(None) {
            Ok(release) => release.version.clone(),
            Err(_) => "needs a newer Mochi".into(),
        };
        let here = installed.plugins.contains_key(id)
            || installed.themes.contains_key(id)
            || installed.bentos.contains_key(id);
        println!(
            "{id:<20} {:<7} {version:<10} {}{}",
            package.kind.as_str(),
            if package.description.is_empty() {
                &package.name
            } else {
                &package.description
            },
            if here { "  (installed)" } else { "" }
        );
    }
    if found == 0 && index.packages.is_empty() {
        println!("The registry lists nothing yet.");
    } else if found == 0 {
        println!("Nothing in the registry matches {query:?}.");
    }
    Ok(())
}

/// `mochi bento info`.
pub fn info(config_file: &Path, id: &str) -> Result<(), String> {
    let locations = Locations::beside(config_file);
    let registry = registry::registry(&locations, None)?;
    let index = registry::load(&registry, &registry::cache_dir(), false)?;
    let package = index.get(id)?;
    println!("{} ({id}), a {}", package.name, package.kind.as_str());
    if !package.description.is_empty() {
        println!("  {}", package.description);
    }
    println!(
        "  by {}, {} license",
        package.maintainers.join(", "),
        package.license
    );
    if !package.tags.is_empty() {
        println!("  tags       {}", package.tags.join(", "));
    }
    println!("  repository {}", package.repository);
    if let Some(homepage) = &package.homepage {
        println!("  homepage   {homepage}");
    }
    let picked = package
        .pick(None)
        .ok()
        .map(|release| release.commit.clone());
    let mut releases = package.releases.clone();
    releases.sort_by_key(|release| mochi_core::version::parse(&release.version));
    for release in releases.iter().rev() {
        let note = if let Some(why) = &release.malicious {
            format!("withdrawn as harmful: {why}")
        } else if let Some(why) = &release.yanked {
            format!("withdrawn: {why}")
        } else if picked.as_ref() == Some(&release.commit) {
            "what `add` installs".into()
        } else if mochi_core::version::supports(&release.mochi).is_err() {
            format!("needs Mochi {}", release.mochi)
        } else {
            String::new()
        };
        println!("  {:<10} {} {note}", release.version, &release.commit[..10]);
    }
    println!("Install it with `mochi bento add {id}`.");
    Ok(())
}

/// `mochi bento catalog`: the registry's packages and what Bento
/// installed, as JSON, for the settings panel. A registry that can't be
/// reached gives an `error` and the installed list still.
pub fn catalog(config_file: &Path, refresh: bool, on: bool, preset: &str) -> Result<(), String> {
    let locations = Locations::beside(config_file);
    let installed = mochi_plugins::bento::Installed::load(&locations.bento)
        .map_err(|error| error.to_string())?;
    let lock = mochi_plugins::Lock::load(&locations.lock).unwrap_or_default();
    // While Bento is off, nothing is downloaded: only what's installed.
    let loaded = if on {
        registry::registry(&locations, None)
            .and_then(|registry| registry::look(&registry, &registry::cache_dir(), refresh))
    } else {
        Err("Bento is off".to_owned())
    };
    let (index, checked, stale, error) = match loaded {
        Ok(look) => (Some(look.index), look.at, look.stale, None),
        Err(error) => (None, None, None, Some(error)),
    };
    let checked = checked
        .and_then(|at| at.duration_since(UNIX_EPOCH).ok())
        .map(|at| at.as_secs());
    // The registries of one's own, for what came from them.
    let mut others: BTreeMap<String, Index> = BTreeMap::new();
    let entries = [&installed.bentos, &installed.themes, &installed.plugins];
    for entry in entries.into_iter().flat_map(BTreeMap::values) {
        let Ok(Source::Registry {
            registry: Some(name),
            ..
        }) = entry.source.parse()
        else {
            continue;
        };
        if on
            && !others.contains_key(&name)
            && let Ok(look) = registry::registry(&locations, Some(&name))
                .and_then(|registry| registry::look(&registry, &registry::cache_dir(), refresh))
        {
            others.insert(name, look.index);
        }
    }
    let mut list = Vec::new();
    for (kind, entries) in [
        ("bento", &installed.bentos),
        ("theme", &installed.themes),
        ("plugin", &installed.plugins),
    ] {
        for (id, entry) in entries {
            let locked = lock.plugins.get(id);
            let (version, commit) = if kind == "plugin" {
                (
                    locked.and_then(|locked| locked.version.clone()),
                    locked.and_then(|locked| locked.commit.clone()),
                )
            } else {
                (entry.version.clone(), entry.revision.clone())
            };
            let source = entry.source.parse::<Source>().ok();
            let (withdrawn, harmful) = match (&source, &commit) {
                (Some(source), Some(commit)) => {
                    match registry::withdrawn(&locations, source, commit) {
                        Ok(note) => (note, false),
                        Err(note) => (Some(note), true),
                    }
                }
                _ => (None, false),
            };
            // Whether it's the newest, for what came from a registry. What a
            // bento brought follows its bento.
            let standing = match &source {
                Some(Source::Registry {
                    registry,
                    id: package,
                    version: pinned,
                }) if entry.by.is_none() => registry
                    .as_ref()
                    .map_or(index.as_ref(), |name| others.get(name))
                    .and_then(|index| index.packages.get(package))
                    .map(|package| {
                        Standing::of(
                            package,
                            pinned.as_deref(),
                            version.as_deref(),
                            commit.as_deref(),
                        )
                    })
                    .unwrap_or_default(),
                _ => Standing::default(),
            };
            // Only its repository knows, and an update asks it.
            let unchecked = on
                && entry.by.is_none()
                && matches!(
                    source,
                    Some(Source::Git { .. } | Source::GitRelease { tag: None, .. })
                );
            let plugin = source
                .as_ref()
                .filter(|_| kind == "plugin")
                .map(|source| locations.dir(id, source))
                .and_then(|dir| Some((Manifest::load(&dir).ok()?, dir)));
            // Its own manifest's name, or the registry's, or its id.
            let own = match kind {
                "bento" => super::profiles::stored(id)
                    .ok()
                    .and_then(|dir| super::manifest::Bento::load(&dir).ok())
                    .map(|bento| bento.bento.name),
                "theme" => themes::find(id).ok().map(|theme| theme.theme.name),
                _ => plugin
                    .as_ref()
                    .map(|(manifest, _)| manifest.plugin.name.clone()),
            };
            let name = own.unwrap_or_else(|| {
                index
                    .as_ref()
                    .and_then(|index| index.packages.get(id))
                    .map_or_else(|| id.clone(), |package| package.name.clone())
            });
            let icon = plugin
                .as_ref()
                .and_then(|(manifest, dir)| Details::of_plugin(manifest, dir).icon);
            list.push(serde_json::json!({
                "id": id,
                "kind": kind,
                "name": name,
                "icon": icon,
                "version": version,
                "source": entry.source,
                "by": entry.by,
                "withdrawn": withdrawn,
                "harmful": harmful,
                "update": standing.update,
                "newest": standing.newest,
                "unchecked": unchecked,
                "in_use": match kind {
                    "bento" => installed.active.as_deref() == Some(id.as_str()),
                    "theme" => preset == id,
                    _ => false,
                },
            }));
        }
    }
    // The plugins plugins.toml lists itself are here too, whoever wrote it.
    let by_hand = PluginList::load(&locations.list).unwrap_or_default();
    let packages: Vec<serde_json::Value> = index
        .iter()
        .flat_map(|index| &index.packages)
        .map(|(id, package)| {
            let details = index.as_ref().and_then(|index| index.details.get(id));
            let mut entry = listing(id, package, details);
            let own = list.iter().find(|own| own["id"] == id.as_str());
            entry["installed"] =
                (own.is_some() || by_hand.plugins.contains_key(id.as_str())).into();
            entry["update"] = own.map_or(serde_json::Value::Null, |own| own["update"].clone());
            entry
        })
        .collect();
    println!(
        "{}",
        serde_json::json!({
            "on": on,
            "active": installed.active,
            "error": if on { error } else { None },
            "checked": checked,
            "stale": stale,
            "packages": packages,
            "installed": list,
        })
    );
    Ok(())
}

/// What a registry says of something installed from it.
#[derive(Debug, Default, PartialEq, Eq)]
struct Standing {
    /// The release an update moves it to.
    update: Option<String>,
    /// It's the newest one this Mochi runs. One kept at a version can have
    /// no update and not be the newest either.
    newest: bool,
}

impl Standing {
    fn of(
        package: &Package,
        pinned: Option<&str>,
        version: Option<&str>,
        commit: Option<&str>,
    ) -> Self {
        let here = |wanted: Option<&str>| {
            let release = package.pick(wanted).ok()?;
            Some((commit == Some(release.commit.as_str()), release))
        };
        let update = here(pinned)
            .filter(|(same, _)| !same)
            .map(|(_, release)| match version {
                // Its author changed it and left the number.
                Some(version) if version == release.version => format!("a newer {version}"),
                _ => release.version.clone(),
            });
        Self {
            newest: here(None).is_some_and(|(same, _)| same),
            update,
        }
    }
}

/// A package as Discover shows it. What its files say is there when the
/// index has it, and what it runs only when that's about the release this
/// Mochi installs.
fn listing(id: &str, package: &Package, details: Option<&Details>) -> serde_json::Value {
    let picked = package.pick(None);
    let version = picked.as_ref().ok().map(|release| release.version.clone());
    let same = |details: &&Details| {
        version.as_deref().is_some_and(|version| {
            mochi_core::version::parse(version) == mochi_core::version::parse(&details.version)
        })
    };
    let exact = details.filter(same);
    // A theme's colors in the versions it has, whole.
    let colors = |own: &BTreeMap<String, String>, light| {
        (!own.is_empty()).then(|| themes::filled(own, light))
    };
    serde_json::json!({
        "id": id,
        "kind": package.kind.as_str(),
        "name": package.name,
        "description": package.description,
        "repository": package.repository,
        "maintainers": package.maintainers,
        "license": package.license,
        "tags": package.tags,
        "homepage": package.homepage,
        "screenshots": package.screenshots,
        "version": version,
        "problem": picked.err(),
        "icon": details.and_then(|details| details.icon.clone()),
        "plugin": exact
            .filter(|_| package.kind == Kind::Plugin)
            .map(|details| apply::plugin_here(details, false)),
        "theme": details
            .filter(|_| package.kind == Kind::Theme)
            .map(|details| {
                serde_json::json!({
                    "dark": colors(&details.dark, false),
                    "light": colors(&details.light, true),
                })
            }),
        "bento": exact
            .filter(|_| package.kind == Kind::Bento)
            .map(|details| {
                serde_json::json!({ "plugins": details.plugins, "themes": details.themes })
            }),
    })
}

fn parse_kind(text: &str) -> Result<Kind, String> {
    match text {
        "plugin" | "plugins" | "widget" | "widgets" => Ok(Kind::Plugin),
        "theme" | "themes" => Ok(Kind::Theme),
        "bento" | "bentos" => Ok(Kind::Bento),
        other => Err(format!("unknown kind {other:?}: plugin, theme or bento")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_release_is_the_newest_or_has_an_update() {
        let package: Package = serde_json::from_value(serde_json::json!({
            "kind": "plugin", "name": "Clock", "description": "", "license": "MIT",
            "repository": "https://github.com/someone/clock", "maintainers": ["someone"],
            "release": [
                { "version": "1.0.0", "commit": "aaaa", "mochi": "0.0.1" },
                { "version": "1.1.0", "commit": "bbbb", "mochi": "0.0.1" },
                { "version": "9.0.0", "commit": "cccc", "mochi": "99.0" },
            ],
        }))
        .unwrap();
        let of = |pinned, version, commit| {
            let standing = Standing::of(&package, pinned, Some(version), Some(commit));
            (standing.newest, standing.update)
        };
        // The one for a newer Mochi isn't an update yet.
        assert_eq!(of(None, "1.1.0", "bbbb"), (true, None));
        assert_eq!(of(None, "1.0.0", "aaaa"), (false, Some("1.1.0".into())));
        assert_eq!(
            of(None, "1.1.0", "0000"),
            (false, Some("a newer 1.1.0".into()))
        );
        // Kept at a version: nothing to do, and not the newest.
        assert_eq!(of(Some("1.0.0"), "1.0.0", "aaaa"), (false, None));
    }
}
