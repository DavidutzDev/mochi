//! Writes the shell directory mochi-ui reads with `--path`.
//!
//! The layout is `fonts/`, with links to the fonts Mochi's packages bring
//! (see [`find_fonts`]), and `modules/<id>/` with the view files of the
//! enabled modules that have any:
//!
//! - a plugin's views directory, linked, so edits hot-reload;
//! - for a module some of whose views a plugin overrides, a real directory
//!   where the overriding files are links, next to links to the module's
//!   own files when it is a plugin.
//!
//! A builtin module's views are compiled into mochi-ui and have no files.
//! A plugin module with overridden views also gets its own directory linked
//! as `builtin/<id>`, which the lock screen copies so it never shows an
//! override. Anything else in the directory is removed, like the QML an
//! older mochid wrote for Quickshell.

use std::fs;
use std::io::{self, ErrorKind};
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use crate::module::Assets;

/// Where a plugin module's own views go, as `builtin/<id>`, when another
/// plugin overrides some.
pub const BUILTIN_DIR: &str = "builtin";

/// Where the fonts go.
const FONTS_DIR: &str = "fonts";

/// The fonts the UI loads: the text font and the icon font, and the static
/// faces mochi-ui needs because it draws a variable font at its default
/// instance only: Inter's weights and the filled icons. The same list as
/// `mochi_ui_kit::symbol::FONT_FILES`.
pub const FONT_FILES: [&str; 4] = [
    "InterVariable.ttf",
    "MaterialSymbolsRounded.ttf",
    "MaterialSymbolsRoundedFilled.ttf",
    "Inter.ttc",
];

/// Where packages put the fonts when `MOCHI_FONTS` doesn't say.
const SYSTEM_FONTS: &str = "/usr/share/mochi/fonts";

/// The font files found, by name: in the directories `MOCHI_FONTS` lists
/// (the Nix package sets it), then in `share/mochi/fonts` beside the
/// binary's directory, where a release unpacked under a prefix like
/// `~/.local` has them, then in `/usr/share/mochi/fonts`. A missing one
/// makes the shell fall back to the system's fonts and drawn symbols.
pub fn find_fonts() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("MOCHI_FONTS")
        .map(|value| std::env::split_paths(&value).collect())
        .unwrap_or_default();
    if let Some(prefix) = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.parent()?.to_owned()))
    {
        dirs.push(prefix.join("share/mochi/fonts"));
    }
    dirs.push(PathBuf::from(SYSTEM_FONTS));
    FONT_FILES
        .iter()
        .filter_map(|name| {
            dirs.iter()
                .map(|dir| dir.join(name))
                .find(|path| path.is_file())
        })
        .collect()
}

/// One module's views in the shell.
#[derive(Debug, Clone, Copy)]
pub struct ShellModule<'a> {
    pub id: &'a str,
    pub assets: &'a Assets,
    /// Files that replace some of its views, by file name, like
    /// `Compact.json`: a plugin's override.
    pub overrides: &'a [(String, PathBuf)],
}

/// Returns how many links were made or remade.
pub fn write_shell(
    out: &Path,
    modules: &[ShellModule<'_>],
    fonts: &[PathBuf],
) -> io::Result<usize> {
    fs::create_dir_all(out.join("modules"))?;
    let mut written = 0;

    // What older shells had, like Quickshell's `shell.qml`, goes.
    let keep = ["modules", BUILTIN_DIR, FONTS_DIR].map(str::to_owned);
    remove_others(out, &keep)?;

    // Fonts are big and never copied: always links.
    fs::create_dir_all(out.join(FONTS_DIR))?;
    let mut names = Vec::new();
    for font in fonts {
        let name = file_name(font);
        written += link(font, &out.join(FONTS_DIR).join(&name))?;
        names.push(name);
    }
    remove_others(&out.join(FONTS_DIR), &names)?;

    fs::create_dir_all(out.join(BUILTIN_DIR))?;
    let mut ids = Vec::new();
    let mut builtin = Vec::new();
    for module in modules {
        let target = out.join("modules").join(module.id);
        match module.assets {
            Assets::Names(_) if module.overrides.is_empty() => continue,
            Assets::Names(_) => {
                written += overridden(None, module.overrides, &target)?;
            }
            // A plugin without views, like a launcher provider, has nothing.
            Assets::Plugin { dir, .. } if module.overrides.is_empty() => {
                if !dir.is_dir() {
                    continue;
                }
                written += link(dir, &target)?;
            }
            Assets::Plugin { dir, .. } => {
                written += overridden(Some(dir), module.overrides, &target)?;
                if dir.is_dir() {
                    written += link(dir, &out.join(BUILTIN_DIR).join(module.id))?;
                    builtin.push(module.id.to_owned());
                }
            }
        }
        ids.push(module.id.to_owned());
    }
    remove_others(&out.join("modules"), &ids)?;
    remove_others(&out.join(BUILTIN_DIR), &builtin)?;
    Ok(written)
}

/// A module directory with some files replaced: a real directory where the
/// replacements are links, and the plugin's other files, if any, are links
/// one by one.
fn overridden(
    own: Option<&Path>,
    overrides: &[(String, PathBuf)],
    target: &Path,
) -> io::Result<usize> {
    if is_symlink(target) {
        remove(target)?;
    }
    fs::create_dir_all(target)?;
    let replaced = |name: &str| overrides.iter().any(|(file, _)| file == name);

    let mut written = 0;
    let mut keep: Vec<String> = Vec::new();
    if let Some(dir) = own.filter(|dir| dir.is_dir()) {
        for child in fs::read_dir(dir)? {
            let name = child?.file_name().to_string_lossy().into_owned();
            if !replaced(&name) {
                written += link(&dir.join(&name), &target.join(&name))?;
                keep.push(name);
            }
        }
    }
    for (name, replacement) in overrides {
        written += link(replacement, &target.join(name))?;
        keep.push(name.clone());
    }
    remove_others(target, &keep)?;
    Ok(written)
}

fn link(source: &Path, target: &Path) -> io::Result<usize> {
    if fs::read_link(target).is_ok_and(|current| current == source) {
        return Ok(0);
    }
    remove(target)?;
    symlink(source, target)?;
    Ok(1)
}

fn remove_others(dir: &Path, keep: &[String]) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if !keep.iter().any(|name| entry.file_name() == name.as_str()) {
            remove(&entry.path())?;
        }
    }
    Ok(())
}

/// Removes a file, symlink or directory. Missing paths are fine.
fn remove(path: &Path) -> io::Result<()> {
    let result = match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(error) => Err(error),
    };
    match result {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

fn is_symlink(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_symlink())
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .expect("font paths have a file name")
        .to_string_lossy()
        .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/module");
    static BUILTIN: Assets = Assets::Names(&["View", "Other"]);

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mochi-assets-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn module<'a>(
        id: &'a str,
        assets: &'a Assets,
        overrides: &'a [(String, PathBuf)],
    ) -> ShellModule<'a> {
        ShellModule {
            id,
            assets,
            overrides,
        }
    }

    #[test]
    fn builtin_modules_write_nothing() {
        let out = scratch("builtin");
        write_shell(&out, &[module("clock", &BUILTIN, &[])], &[]).unwrap();
        assert!(out.join("modules").is_dir());
        assert!(!out.join("modules/clock").exists());
        fs::remove_dir_all(out).unwrap();
    }

    #[test]
    fn second_write_changes_nothing() {
        let out = scratch("idempotent");
        let plugin = Assets::plugin(PathBuf::from(FIXTURE));
        let modules = [module("plugin", &plugin, &[])];
        assert!(write_shell(&out, &modules, &[]).unwrap() > 0);
        assert_eq!(write_shell(&out, &modules, &[]).unwrap(), 0);
        fs::remove_dir_all(out).unwrap();
    }

    #[test]
    fn what_an_older_shell_had_is_removed() {
        let out = scratch("cleanup");
        fs::create_dir_all(out.join("island")).unwrap();
        fs::create_dir_all(out.join("modules/gone")).unwrap();
        fs::write(out.join("shell.qml"), "").unwrap();
        fs::write(out.join("Modules.qml"), "").unwrap();
        write_shell(&out, &[module("clock", &BUILTIN, &[])], &[]).unwrap();
        assert!(!out.join("island").exists());
        assert!(!out.join("shell.qml").exists());
        assert!(!out.join("Modules.qml").exists());
        assert!(!out.join("modules/gone").exists());
        fs::remove_dir_all(out).unwrap();
    }

    #[test]
    fn plugins_without_views_are_left_out() {
        let out = scratch("viewless");
        let plugin = Assets::plugin(out.join("nowhere"));
        write_shell(&out, &[module("plugin", &plugin, &[])], &[]).unwrap();
        assert!(!out.join("modules/plugin").exists());
        fs::remove_dir_all(out).unwrap();
    }

    #[test]
    fn fonts_are_linked_and_unlinked() {
        let out = scratch("fonts");
        let font = out.with_extension("ttf");
        fs::write(&font, b"font").unwrap();
        write_shell(&out, &[], std::slice::from_ref(&font)).unwrap();
        let linked = out.join("fonts").join(font.file_name().unwrap());
        assert_eq!(fs::read_link(&linked).unwrap(), font);
        write_shell(&out, &[], &[]).unwrap();
        assert!(!linked.exists() && out.join("fonts").is_dir());
        fs::remove_dir_all(out).unwrap();
        fs::remove_file(font).unwrap();
    }

    #[test]
    fn plugins_on_disk_are_linked() {
        let out = scratch("disk");
        let plugin = Assets::plugin(PathBuf::from(FIXTURE));
        write_shell(&out, &[module("plugin", &plugin, &[])], &[]).unwrap();
        assert!(is_symlink(&out.join("modules/plugin")));
        assert!(out.join("modules/plugin/View.json").is_file());
        fs::remove_dir_all(out).unwrap();
    }

    #[test]
    fn overrides_of_a_builtin_are_the_only_files() {
        let out = scratch("overrides");
        let replacement = out.with_extension("replacement.json");
        fs::write(&replacement, "{}\n").unwrap();
        let overrides = [("View.json".to_owned(), replacement.clone())];
        write_shell(&out, &[module("clock", &BUILTIN, &overrides)], &[]).unwrap();
        let dir = out.join("modules/clock");
        assert!(!is_symlink(&dir));
        assert_eq!(fs::read_link(dir.join("View.json")).unwrap(), replacement);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        assert!(!out.join("builtin/clock").exists());

        // Without the override, the directory goes.
        write_shell(&out, &[module("clock", &BUILTIN, &[])], &[]).unwrap();
        assert!(!dir.exists());
        fs::remove_dir_all(out).unwrap();
        fs::remove_file(replacement).unwrap();
    }

    #[test]
    fn overrides_of_a_plugin_keep_its_other_files_and_its_own() {
        let out = scratch("plugin-overrides");
        let own = out.with_extension("own");
        fs::create_dir_all(&own).unwrap();
        fs::write(own.join("View.json"), "{\"own\": true}\n").unwrap();
        fs::write(own.join("Other.json"), "{}\n").unwrap();
        let replacement = out.with_extension("replacement.json");
        fs::write(&replacement, "{}\n").unwrap();
        let plugin = Assets::plugin(own.clone());
        let overrides = [("View.json".to_owned(), replacement.clone())];
        write_shell(&out, &[module("plugin", &plugin, &overrides)], &[]).unwrap();

        let dir = out.join("modules/plugin");
        assert!(!is_symlink(&dir));
        assert_eq!(fs::read_link(dir.join("View.json")).unwrap(), replacement);
        assert_eq!(
            fs::read_link(dir.join("Other.json")).unwrap(),
            own.join("Other.json")
        );
        // Its own views stay reachable for the lock screen.
        assert_eq!(fs::read_link(out.join("builtin/plugin")).unwrap(), own);

        write_shell(&out, &[module("plugin", &plugin, &[])], &[]).unwrap();
        assert!(is_symlink(&dir));
        assert!(!out.join("builtin/plugin").exists());
        fs::remove_dir_all(out).unwrap();
        fs::remove_dir_all(own).unwrap();
        fs::remove_file(replacement).unwrap();
    }
}
