//! A `mochi-ui` of the user's own, with the native views of the installed
//! Rust plugins compiled in.
//!
//! GPUI has no stable ABI, so a plugin's native views can't load into the
//! stock `mochi-ui` at run time. Instead `mochi plugins install` writes a
//! small Cargo project, the *host*, that depends on `mochi-ui` and on each
//! plugin's view crate (`[views] crate` in its manifest), and whose `main`
//! is `mochi_ui::run(|reg| { plugin_a::register(reg); ... })`. It builds
//! the host and installs the binary with a [`Stamp`] next to it: the Mochi
//! version and a hash of each view crate.
//!
//! mochid runs the host while its stamp matches the plugins installed now,
//! and the stock `mochi-ui` otherwise, where the plugins' `.json` views
//! stand in for their native ones.
//!
//! Where things go:
//!
//! - the project: `$XDG_STATE_HOME/mochi/ui-host/`
//! - its build: `$XDG_CACHE_HOME/mochi/ui-host-target/`, kept between builds
//! - the binary and `stamp.json`: `$XDG_STATE_HOME/mochi/ui/`, or
//!   `$MOCHI_UI_HOST_DIR`, which the Nix module points at its own build.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::Manifest;
use crate::install::InstallError;

/// The host's binary, in the host directory.
pub const BINARY: &str = "mochi-ui";
/// What the binary was built from, next to it.
pub const STAMP: &str = "stamp.json";
/// Overrides where mochid looks for the host: a directory with
/// [`BINARY`] and [`STAMP`].
pub const DIR_ENV: &str = "MOCHI_UI_HOST_DIR";
/// A Mochi source checkout to build the host against, instead of this
/// version's tag in [`REPOSITORY`].
pub const SOURCE_ENV: &str = "MOCHI_SOURCE";
/// `release` (the default) or `dev`: the Cargo profile of the host.
pub const PROFILE_ENV: &str = "MOCHI_UI_PROFILE";
/// Where Mochi's source is.
pub const REPOSITORY: &str = "https://github.com/DavidutzDev/mochi";
/// The Mochi version this is.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The vendored GPUI crates every build that links `mochi-ui` must patch in,
/// as Mochi's own `Cargo.toml` does.
const PATCHED: [(&str, &str); 4] = [
    ("gpui", "vendor/gpui"),
    ("gpui-macros", "vendor/gpui-macros"),
    ("gpui_platform_linux", "vendor/gpui_platform_linux"),
    ("gpui_renderer_wgpu", "vendor/gpui_renderer_wgpu"),
];

/// Mochi's crates a plugin's view crate may depend on through git, pointed
/// at the host's own source so there is one copy of each.
const OWN: [(&str, &str); 4] = [
    ("mochi-ui", "crates/mochi-ui"),
    ("mochi-ui-kit", "crates/mochi-ui-kit"),
    ("mochi-sdk", "crates/mochi-sdk"),
    ("mochi-protocol", "crates/mochi-protocol"),
];

/// A plugin with native views: its id and its view crate's directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Native {
    pub id: String,
    pub crate_dir: PathBuf,
}

/// The plugins among `found` that have a native view crate.
pub fn natives<'a>(
    found: impl IntoIterator<Item = (&'a str, &'a Path, &'a Manifest)>,
) -> Vec<Native> {
    let mut natives: Vec<Native> = found
        .into_iter()
        .filter_map(|(id, dir, manifest)| {
            Some(Native {
                id: id.to_owned(),
                crate_dir: manifest.native_crate(dir)?,
            })
        })
        .collect();
    natives.sort_by(|a, b| a.id.cmp(&b.id));
    natives
}

/// What a host binary was built from.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stamp {
    /// The Mochi version, whose `mochi-ui` it links.
    pub mochi: String,
    /// Each plugin's view crate, by id: a hash of its files.
    pub plugins: BTreeMap<String, String>,
}

impl Stamp {
    /// The stamp a host built now from `natives` would have.
    pub fn of(natives: &[Native]) -> std::io::Result<Self> {
        let mut plugins = BTreeMap::new();
        for native in natives {
            plugins.insert(native.id.clone(), crate_hash(&native.crate_dir)?);
        }
        Ok(Self {
            mochi: VERSION.to_owned(),
            plugins,
        })
    }

    /// The stamp in the host directory `dir`, if there is a readable one.
    pub fn load(dir: &Path) -> Option<Self> {
        let text = std::fs::read_to_string(dir.join(STAMP)).ok()?;
        serde_json::from_str(&text).ok()
    }
}

/// A hash of a crate's files: their paths and contents, in order, leaving
/// out `target/`, `Cargo.lock` and hidden files. Any edit changes it.
pub fn crate_hash(dir: &Path) -> std::io::Result<String> {
    fn walk(root: &Path, dir: &Path, files: &mut Vec<PathBuf>) -> std::io::Result<()> {
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with('.') || name == "target" || name == "Cargo.lock" {
                continue;
            }
            let path = entry.path();
            // Follows links, as the Nix store and `path:` plugins have them.
            let meta = std::fs::metadata(&path)?;
            if meta.is_dir() {
                walk(root, &path, files)?;
            } else if meta.is_file() {
                files.push(path.strip_prefix(root).unwrap_or(&path).to_owned());
            }
        }
        Ok(())
    }
    let mut files = Vec::new();
    walk(dir, dir, &mut files)?;
    files.sort();
    let mut hasher = blake3::Hasher::new();
    for file in files {
        let name = file.to_string_lossy();
        hasher.update(&(name.len() as u64).to_le_bytes());
        hasher.update(name.as_bytes());
        let contents = std::fs::read(dir.join(&file))?;
        hasher.update(&(contents.len() as u64).to_le_bytes());
        hasher.update(&contents);
    }
    Ok(hasher.finalize().to_hex().to_string())
}

/// Where the host's binary and stamp are: `$MOCHI_UI_HOST_DIR`, or
/// `$XDG_STATE_HOME/mochi/ui`.
pub fn host_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os(DIR_ENV).filter(|value| !value.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    Some(state_home()?.join("mochi").join("ui"))
}

/// Where `mochi plugins install` writes the host's project.
pub fn project_dir() -> Option<PathBuf> {
    Some(state_home()?.join("mochi").join("ui-host"))
}

/// Where the host builds, kept between builds so the next one is quick.
pub fn target_dir() -> Option<PathBuf> {
    let cache = xdg("XDG_CACHE_HOME", ".cache")?;
    Some(cache.join("mochi").join("ui-host-target"))
}

fn state_home() -> Option<PathBuf> {
    xdg("XDG_STATE_HOME", ".local/state")
}

fn xdg(var: &str, fallback: &str) -> Option<PathBuf> {
    std::env::var_os(var)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| Path::new(&home).join(fallback)))
}

/// Whether the host in `dir` fits the plugins installed now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// No plugin has native views: the stock `mochi-ui` draws everything.
    NotNeeded,
    /// The host binary to run.
    Ready(PathBuf),
    /// No host, or one built for other plugins or another Mochi: why, and
    /// the plugins whose native views it lacks.
    Stale { why: String, plugins: Vec<String> },
}

/// Compares the host in `dir` with what `natives` would build.
pub fn status(dir: &Path, natives: &[Native]) -> Status {
    if natives.is_empty() {
        return Status::NotNeeded;
    }
    let ids = || natives.iter().map(|native| native.id.clone()).collect();
    let wanted = match Stamp::of(natives) {
        Ok(wanted) => wanted,
        Err(error) => {
            return Status::Stale {
                why: format!("cannot read a plugin's view crate: {error}"),
                plugins: ids(),
            };
        }
    };
    let binary = dir.join(BINARY);
    let Some(built) = Stamp::load(dir).filter(|_| binary.is_file()) else {
        return Status::Stale {
            why: "no mochi-ui with native plugin views is built".into(),
            plugins: ids(),
        };
    };
    if built.mochi != wanted.mochi {
        return Status::Stale {
            why: format!(
                "the mochi-ui with native plugin views is for Mochi {}, this is {}",
                built.mochi, wanted.mochi
            ),
            plugins: ids(),
        };
    }
    let lacking: Vec<String> = wanted
        .plugins
        .iter()
        .filter(|(id, hash)| built.plugins.get(*id) != Some(hash))
        .map(|(id, _)| id.clone())
        .collect();
    let extra = built
        .plugins
        .keys()
        .any(|id| !wanted.plugins.contains_key(id));
    if lacking.is_empty() && !extra {
        Status::Ready(binary)
    } else {
        Status::Stale {
            why: "the mochi-ui with native plugin views was built for other plugins".into(),
            plugins: if lacking.is_empty() { ids() } else { lacking },
        }
    }
}

/// Where the host gets Mochi's crates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// A checkout, from `$MOCHI_SOURCE`.
    Path(PathBuf),
    /// This version's tag in [`REPOSITORY`].
    Git { url: String, tag: String },
}

impl Source {
    /// `$MOCHI_SOURCE` when set, else this version's tag.
    pub fn from_env() -> Self {
        match std::env::var_os(SOURCE_ENV).filter(|value| !value.is_empty()) {
            Some(dir) => Self::Path(PathBuf::from(dir)),
            None => Self::Git {
                url: REPOSITORY.to_owned(),
                tag: format!("v{VERSION}"),
            },
        }
    }

    /// The dependency on one of its crates, as an inline TOML table.
    fn dependency(&self, path: &str) -> String {
        match self {
            Self::Path(root) => format!("{{ path = {} }}", quote(&root.join(path))),
            Self::Git { url, tag } => format!("{{ git = {url:?}, tag = {tag:?} }}"),
        }
    }
}

/// A TOML string of a path.
fn quote(path: &Path) -> String {
    format!("{:?}", path.to_string_lossy())
}

/// The name a crate gives itself in `[package]`.
fn package_name(crate_dir: &Path) -> Result<String, InstallError> {
    let path = crate_dir.join("Cargo.toml");
    let text = std::fs::read_to_string(&path)
        .map_err(|error| InstallError(format!("cannot read {}: {error}", path.display())))?;
    let table: toml::Table = toml::from_str(&text)
        .map_err(|error| InstallError(format!("{}: {error}", path.display())))?;
    table
        .get("package")
        .and_then(|package| package.get("name"))
        .and_then(toml::Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| InstallError(format!("{} has no [package] name", path.display())))
}

/// The Rust name the host gives a plugin's view crate.
fn crate_name(id: &str) -> String {
    format!("plugin_{}", id.replace('-', "_"))
}

/// The host project: `Cargo.toml` and `src/main.rs`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    pub cargo_toml: String,
    pub main_rs: String,
}

/// Writes out the host for `natives`, against `source`.
pub fn project(source: &Source, natives: &[Native]) -> Result<Project, InstallError> {
    let mut cargo = String::new();
    let _ = writeln!(
        cargo,
        "# Written by `mochi plugins install`: mochi-ui with the native views of\n\
         # the plugins below. Rewritten on every install; don't edit.\n\n\
         [package]\n\
         name = \"mochi-ui-host\"\n\
         version = \"{VERSION}\"\n\
         edition = \"2024\"\n\
         publish = false\n\n\
         [[bin]]\n\
         name = \"{BINARY}\"\n\
         path = \"src/main.rs\"\n\n\
         # Its own workspace, whatever directory it is in.\n\
         [workspace]\n\n\
         [dependencies]\n\
         mochi-ui = {}",
        source.dependency("crates/mochi-ui")
    );
    for native in natives {
        let package = package_name(&native.crate_dir)?;
        let _ = writeln!(
            cargo,
            "{} = {{ package = {package:?}, path = {} }}",
            crate_name(&native.id),
            quote(&native.crate_dir)
        );
    }
    let _ = writeln!(
        cargo,
        "\n# Patches apply only in the top workspace, so GPUI's are repeated here."
    );
    let _ = writeln!(cargo, "[patch.crates-io]");
    for (name, path) in PATCHED {
        let _ = writeln!(cargo, "{name} = {}", source.dependency(path));
    }
    if let Source::Path(_) = source {
        let _ = writeln!(
            cargo,
            "\n# A plugin's view crate that takes Mochi's crates from git gets\n\
             # these, so there is one registry and one theme.\n\
             [patch.{REPOSITORY:?}]"
        );
        for (name, path) in OWN {
            let _ = writeln!(cargo, "{name} = {}", source.dependency(path));
        }
    }

    let mut main = String::from(
        "//! Written by `mochi plugins install`: mochi-ui with the native views of\n\
         //! the installed plugins.\n\n\
         fn main() -> std::process::ExitCode {\n    mochi_ui::run(|reg| {\n",
    );
    for native in natives {
        let _ = writeln!(main, "        {}::register(reg);", crate_name(&native.id));
    }
    main.push_str("    })\n}\n");
    Ok(Project {
        cargo_toml: cargo,
        main_rs: main,
    })
}

/// What [`update`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Updated {
    /// No plugin has native views; a host from before was removed.
    NotNeeded,
    /// The host already fits.
    UpToDate,
    /// Built and installed.
    Built(PathBuf),
}

/// Where [`update`] works, all in the XDG directories unless a test says.
#[derive(Debug, Clone)]
pub struct Places {
    pub project: PathBuf,
    pub target: PathBuf,
    pub host: PathBuf,
}

impl Places {
    pub fn from_env() -> Result<Self, InstallError> {
        let missing = || InstallError("cannot tell the state directory: set HOME".into());
        Ok(Self {
            project: project_dir().ok_or_else(missing)?,
            target: std::env::var_os("CARGO_TARGET_DIR")
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
                .or_else(target_dir)
                .ok_or_else(missing)?,
            host: host_dir().ok_or_else(missing)?,
        })
    }
}

/// Builds and installs the host when the plugins' native views changed,
/// and removes it when no plugin has any. The build's output goes to the
/// terminal: the first one compiles GPUI and takes minutes.
pub fn update(
    places: &Places,
    source: &Source,
    natives: &[Native],
) -> Result<Updated, InstallError> {
    if natives.is_empty() {
        for name in [BINARY, STAMP] {
            match std::fs::remove_file(places.host.join(name)) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
        }
        return Ok(Updated::NotNeeded);
    }
    if matches!(status(&places.host, natives), Status::Ready(_)) {
        return Ok(Updated::UpToDate);
    }
    // Taken before building, so an edit during the build shows as stale.
    let stamp = Stamp::of(natives)?;
    let project = project(source, natives)?;
    std::fs::create_dir_all(places.project.join("src"))?;
    write_if_changed(&places.project.join("Cargo.toml"), &project.cargo_toml)?;
    write_if_changed(&places.project.join("src/main.rs"), &project.main_rs)?;
    // Mochi's own lock file pins what it was tested with; Cargo adds the
    // plugins' crates to it.
    let lock = places.project.join("Cargo.lock");
    if let Source::Path(root) = source
        && !lock.exists()
    {
        let _ = std::fs::copy(root.join("Cargo.lock"), &lock);
    }

    let release = std::env::var(PROFILE_ENV).map_or(true, |profile| profile != "dev");
    let mut cargo = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    cargo
        .arg("build")
        .arg("--manifest-path")
        .arg(places.project.join("Cargo.toml"))
        .arg("--target-dir")
        .arg(&places.target);
    if release {
        cargo.arg("--release");
    }
    let status = cargo.status().map_err(|error| {
        InstallError(format!(
            "cannot run cargo to build mochi-ui with the plugins' native views: {error}. \
             It needs a Rust toolchain; with Nix, use programs.mochi.plugins.<id>.src instead"
        ))
    })?;
    if !status.success() {
        return Err(InstallError(format!(
            "building mochi-ui with the plugins' native views failed ({status}); \
             the project is in {}",
            places.project.display()
        )));
    }
    let built = places
        .target
        .join(if release { "release" } else { "debug" })
        .join(BINARY);
    install(&built, &places.host, &stamp)?;
    Ok(Updated::Built(places.host.join(BINARY)))
}

/// Puts `binary` and its stamp in `dir`, the binary first, each through a
/// rename so mochid never sees half of either.
pub fn install(binary: &Path, dir: &Path, stamp: &Stamp) -> Result<(), InstallError> {
    std::fs::create_dir_all(dir)?;
    let temporary = dir.join(format!("{BINARY}.new"));
    std::fs::copy(binary, &temporary)
        .map_err(|error| InstallError(format!("cannot copy {}: {error}", binary.display())))?;
    std::fs::rename(&temporary, dir.join(BINARY))?;
    let text = serde_json::to_string_pretty(stamp).expect("a stamp serializes");
    let temporary = dir.join(format!("{STAMP}.new"));
    std::fs::write(&temporary, text)?;
    std::fs::rename(&temporary, dir.join(STAMP))?;
    Ok(())
}

fn write_if_changed(path: &Path, text: &str) -> std::io::Result<()> {
    if std::fs::read_to_string(path).is_ok_and(|old| old == text) {
        return Ok(());
    }
    std::fs::write(path, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mochi-ui-host-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn view_crate(dir: &Path, name: &str) {
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(
            dir.join("Cargo.toml"),
            format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n"),
        )
        .unwrap();
        std::fs::write(dir.join("src/lib.rs"), "pub fn register() {}\n").unwrap();
    }

    #[test]
    fn the_hash_follows_the_files_but_not_the_build() {
        let dir = scratch("hash");
        view_crate(&dir, "views");
        let first = crate_hash(&dir).unwrap();
        std::fs::create_dir_all(dir.join("target/debug")).unwrap();
        std::fs::write(dir.join("target/debug/junk"), "x").unwrap();
        std::fs::write(dir.join("Cargo.lock"), "x").unwrap();
        assert_eq!(crate_hash(&dir).unwrap(), first);
        std::fs::write(dir.join("src/lib.rs"), "pub fn register() { }\n").unwrap();
        assert_ne!(crate_hash(&dir).unwrap(), first);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_status_says_when_to_rebuild() {
        let root = scratch("status");
        let host = root.join("host");
        let pomodoro = root.join("pomodoro/ui");
        view_crate(&pomodoro, "pomodoro-views");
        let natives = vec![Native {
            id: "pomodoro".into(),
            crate_dir: pomodoro.clone(),
        }];

        assert_eq!(status(&host, &[]), Status::NotNeeded);
        assert!(matches!(status(&host, &natives), Status::Stale { .. }));

        let binary = root.join("built");
        std::fs::write(&binary, "#!/bin/sh\n").unwrap();
        install(&binary, &host, &Stamp::of(&natives).unwrap()).unwrap();
        assert_eq!(status(&host, &natives), Status::Ready(host.join(BINARY)));

        // An edit to the view crate.
        std::fs::write(pomodoro.join("src/lib.rs"), "// changed\n").unwrap();
        let Status::Stale { plugins, .. } = status(&host, &natives) else {
            panic!("an edited crate should make it stale");
        };
        assert_eq!(plugins, vec!["pomodoro".to_owned()]);

        // Another Mochi.
        let mut other = Stamp::of(&natives).unwrap();
        other.mochi = "0.0.1".into();
        install(&binary, &host, &other).unwrap();
        assert!(
            matches!(status(&host, &natives), Status::Stale { why, .. } if why.contains("0.0.1"))
        );

        // A plugin removed since.
        install(&binary, &host, &Stamp::of(&natives).unwrap()).unwrap();
        let mut more = natives.clone();
        let meteo = root.join("meteo/ui");
        view_crate(&meteo, "meteo-views");
        more.push(Native {
            id: "meteo".into(),
            crate_dir: meteo,
        });
        install(&binary, &host, &Stamp::of(&more).unwrap()).unwrap();
        assert!(matches!(status(&host, &natives), Status::Stale { .. }));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_project_links_every_view_crate_and_patches_gpui() {
        let root = scratch("project");
        let crate_dir = root.join("my-plugin/ui");
        view_crate(&crate_dir, "my-plugin-views");
        let natives = vec![Native {
            id: "my-plugin".into(),
            crate_dir: crate_dir.clone(),
        }];

        let from_git = project(
            &Source::Git {
                url: REPOSITORY.into(),
                tag: "v1.2.3".into(),
            },
            &natives,
        )
        .unwrap();
        let manifest: toml::Table = toml::from_str(&from_git.cargo_toml).unwrap();
        assert_eq!(
            manifest["dependencies"]["mochi-ui"]["tag"].as_str(),
            Some("v1.2.3")
        );
        assert_eq!(
            manifest["dependencies"]["plugin_my_plugin"]["package"].as_str(),
            Some("my-plugin-views")
        );
        assert!(manifest["patch"]["crates-io"]["gpui"]["git"].is_str());
        assert!(
            from_git
                .main_rs
                .contains("plugin_my_plugin::register(reg);")
        );

        let from_path = project(&Source::Path(PathBuf::from("/src/mochi")), &natives).unwrap();
        let manifest: toml::Table = toml::from_str(&from_path.cargo_toml).unwrap();
        assert_eq!(
            manifest["patch"]["crates-io"]["gpui_platform_linux"]["path"].as_str(),
            Some("/src/mochi/vendor/gpui_platform_linux")
        );
        assert_eq!(
            manifest["patch"]["crates-io"]["gpui_renderer_wgpu"]["path"].as_str(),
            Some("/src/mochi/vendor/gpui_renderer_wgpu")
        );
        assert_eq!(
            manifest["patch"][REPOSITORY]["mochi-sdk"]["path"].as_str(),
            Some("/src/mochi/crates/mochi-sdk")
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}
