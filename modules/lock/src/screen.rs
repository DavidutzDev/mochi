//! What the lock screen's renderer needs, made ready before any lock: a
//! shell directory of its own, mochi-ui and its software Vulkan driver, the
//! theme, and the wallpaper blurred.
//!
//! The renderer is `mochi-ui --lock-face`, whose views are compiled in. Its
//! shell has the fonts, and the view files of the modules whose widgets are
//! on the lock screen, which only plugins have, never one plugin's override
//! of another module's view. Its files are copies, never links into a
//! source tree, and it doesn't reload when they change.

use std::path::{Path, PathBuf};

/// Where the fonts go in the shell, which `mochi-ui --path` reads.
const FONTS: &str = "fonts";

/// The modules whose views the lock screen always has: the widgets view
/// that lays it out, and the password field.
pub const ALWAYS: [&str; 2] = ["widgets", "lock"];

/// Writes the renderer's shell into `dir`: the fonts Mochi's packages
/// bring, and the view files of [`ALWAYS`] and of `modules`, the ones whose
/// widgets are on the lock screen, copied from the daemon's `shell`. Only
/// plugins have view files; builtin views are compiled into mochi-ui. A
/// plugin's own views come from `builtin/` when another plugin overrides
/// some of them, never the override; a plugin's widgets are there only
/// when the widgets module let them on.
pub fn write_shell(dir: &Path, shell: Option<&Path>, modules: &[String]) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    // What a lock shell for Quickshell had: shell.qml, the core QML.
    for entry in std::fs::read_dir(dir)?.flatten() {
        let name = entry.file_name();
        if name != FONTS && name != "modules" {
            let path = entry.path();
            let _ = if path.is_dir() && !path.is_symlink() {
                std::fs::remove_dir_all(path)
            } else {
                std::fs::remove_file(path)
            };
        }
    }
    write_fonts(&dir.join(FONTS), &mochi_core::assets::find_fonts())?;
    std::fs::create_dir_all(dir.join("modules"))?;
    write_views(dir, shell, modules)
}

/// Links each font into `dir` under its own name, and removes the rest.
fn write_fonts(dir: &Path, fonts: &[PathBuf]) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let names: Vec<_> = fonts.iter().filter_map(|font| font.file_name()).collect();
    for entry in std::fs::read_dir(dir)?.flatten() {
        if !names.contains(&entry.file_name().as_os_str()) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    for font in fonts {
        let Some(name) = font.file_name() else {
            continue;
        };
        let link = dir.join(name);
        if std::fs::read_link(&link).is_ok_and(|target| target == *font) {
            continue;
        }
        let _ = std::fs::remove_file(&link);
        std::os::unix::fs::symlink(font, &link)?;
    }
    Ok(())
}

/// Brings the views in `dir`'s `modules/` in line with the ones the lock
/// screen needs, as [`write_shell`] does, without touching the rest: a
/// view that didn't change is left as it was.
pub fn write_views(dir: &Path, shell: Option<&Path>, modules: &[String]) -> std::io::Result<()> {
    let mut copied = Vec::new();
    if let Some(shell) = shell {
        let wanted = ALWAYS
            .iter()
            .map(|module| (*module).to_owned())
            .chain(modules.iter().cloned());
        for module in wanted {
            // A module id is a name, never a path.
            if module.is_empty() || module.contains(['/', '\\']) || module.starts_with('.') {
                continue;
            }
            if copied.contains(&module) {
                continue;
            }
            // A plugin's own views: `builtin/<id>` when another plugin
            // overrides some, else its linked directory. A real directory
            // under `modules/` holds only overrides, never copied.
            let builtin = shell.join(mochi_core::assets::BUILTIN_DIR).join(&module);
            let linked = shell.join("modules").join(&module);
            let from = if builtin.is_dir() {
                builtin
            } else if linked.is_symlink() {
                linked
            } else {
                continue;
            };
            if from.is_dir() {
                copy_dir(&from, &dir.join("modules").join(&module))?;
                copied.push(module);
            }
        }
    }
    // The views of modules the lock screen no longer shows.
    if let Ok(entries) = std::fs::read_dir(dir.join("modules")) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !copied.contains(&name) {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
    }
    Ok(())
}

/// Copies a directory's files, following links, so the copy holds the
/// files themselves and nothing that points elsewhere.
fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    let mut names = std::collections::BTreeSet::new();
    for entry in std::fs::read_dir(from)?.flatten() {
        let target = to.join(entry.file_name());
        names.insert(entry.file_name());
        if entry.path().is_dir() {
            copy_dir(&entry.path(), &target)?;
            continue;
        }
        // Only what changed: a file left as it was keeps its time.
        let contents = std::fs::read(entry.path())?;
        let unchanged = std::fs::symlink_metadata(&target).is_ok_and(|meta| meta.is_file())
            && std::fs::read(&target).is_ok_and(|old| old == contents);
        if !unchanged {
            let _ = std::fs::remove_file(&target);
            std::fs::write(&target, contents)?;
        }
    }
    // What the module no longer has.
    for entry in std::fs::read_dir(to)?.flatten() {
        if !names.contains(&entry.file_name()) {
            let path = entry.path();
            let _ = if path.is_dir() {
                std::fs::remove_dir_all(path)
            } else {
                std::fs::remove_file(path)
            };
        }
    }
    Ok(())
}

/// mochi-ui, by its full path: the one next to mochid, as Mochi's packages
/// install it, else the first on the PATH mochid has.
pub fn mochi_ui() -> Option<PathBuf> {
    let beside = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join("mochi-ui")));
    let path = std::env::var_os("PATH").unwrap_or_default();
    beside
        .into_iter()
        .chain(std::env::split_paths(&path).map(|dir| dir.join("mochi-ui")))
        .find(|candidate| candidate.is_file())
}

/// Mesa's lavapipe, the Vulkan driver that draws on the CPU, as the
/// loader's manifest: the one `MOCHI_LAVAPIPE_ICD` names (the Nix package
/// sets it), else `vulkan/icd.d/lvp_icd.<arch>.json` in `XDG_DATA_DIRS`,
/// `/run/opengl-driver/share` (NixOS) or `/usr/share`.
///
/// The lock face draws into shared memory on mochi-lock's private display,
/// which a GPU driver can't present to: with this, mochi-ui never loads one.
/// Without it, wgpu falls back to OpenGL on llvmpipe.
pub fn lavapipe() -> Option<PathBuf> {
    if let Some(named) = std::env::var_os("MOCHI_LAVAPIPE_ICD").map(PathBuf::from)
        && named.is_file()
    {
        return Some(named);
    }
    let data = std::env::var_os("XDG_DATA_DIRS").unwrap_or_default();
    let dirs = std::env::split_paths(&data)
        .chain(["/run/opengl-driver/share", "/usr/share"].map(PathBuf::from))
        .map(|dir| dir.join("vulkan/icd.d"));
    let names = [
        format!("lvp_icd.{}.json", std::env::consts::ARCH),
        "lvp_icd.json".to_owned(),
    ];
    dirs.flat_map(|dir| names.iter().map(move |name| dir.join(name)))
        .find(|file| file.is_file())
}

/// An image, or the wallpaper with `auto`, blurred into `out`: a
/// small copy, which the renderer stretches smoothly, so a lock never
/// waits on it. `None` when there's no image to use.
pub fn blur(source: Option<String>, out: &Path) -> Option<PathBuf> {
    let wanted = source?;
    let mochi_core::palette::Source::Image(path) = mochi_core::palette::source(&wanted).ok()?
    else {
        return None;
    };
    blurred(image::open(&path).ok()?, out)?;
    Some(out.to_owned())
}

/// Each monitor as it is now, for the lock screen's background: taken
/// before locking, since the lock screen is all there is to see after. A
/// compositor that doesn't answer within a second gives none, so a lock
/// never waits longer. Blurring them comes after, with [`blur_shots`],
/// once the screen is locked.
pub fn capture(dir: &Path) -> Vec<mochi_core::compositor::capture::Frame> {
    let (sent, received) = std::sync::mpsc::channel();
    let scratch = dir.to_owned();
    let started = std::thread::Builder::new()
        .name("lock-shot".into())
        .spawn(move || {
            let _ = sent.send(mochi_core::compositor::capture::capture(&scratch));
        });
    if started.is_err() {
        return Vec::new();
    }
    match received.recv_timeout(std::time::Duration::from_secs(1)) {
        Ok(Ok(frames)) => frames,
        Ok(Err(error)) => {
            tracing::warn!(%error, "can't take the screenshot for the lock screen");
            Vec::new()
        }
        Err(_) => {
            tracing::warn!("the screenshot for the lock screen took too long");
            Vec::new()
        }
    }
}

/// The screenshots, small and blurred, into `dir` as `shot-<monitor>.png`,
/// by monitor.
pub fn blur_shots(
    frames: &[mochi_core::compositor::capture::Frame],
    dir: &Path,
) -> std::collections::BTreeMap<String, PathBuf> {
    frames
        .iter()
        .filter_map(|frame| {
            let (width, height, pixels) = frame.thumbnail(SMALL);
            let image = image::RgbImage::from_raw(width, height, pixels)?;
            let name: String = frame
                .output
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || c == '-' {
                        c
                    } else {
                        '_'
                    }
                })
                .collect();
            let out = dir.join(format!("shot-{name}.png"));
            blurred(image::DynamicImage::ImageRgb8(image), &out)?;
            Some((frame.output.clone(), out))
        })
        .collect()
}

/// The longer side of a background before it's blurred: the renderer
/// stretches it smoothly, and blurring a small one takes no time.
const SMALL: u32 = 480;

/// A small copy of `image`, blurred, into `out`.
fn blurred(image: image::DynamicImage, out: &Path) -> Option<()> {
    let small = image.resize(SMALL, SMALL, image::imageops::FilterType::Triangle);
    small.blur(6.0).to_rgb8().save(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_a_shell_of_its_own() {
        let dir = std::env::temp_dir().join(format!("mochi-lock-shell-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // A shell from when Quickshell drew the lock screen.
        std::fs::create_dir_all(dir.join("lock")).unwrap();
        std::fs::write(dir.join("shell.qml"), "ShellRoot {}").unwrap();
        std::fs::write(dir.join("Modules.qml"), "QtObject {}").unwrap();
        write_shell(&dir, None, &[]).unwrap();
        assert!(!dir.join("shell.qml").exists());
        assert!(!dir.join("Modules.qml").exists());
        assert!(!dir.join("lock").exists());
        assert!(dir.join("fonts").is_dir());
        // No module's views, nor a plugin's.
        let modules: Vec<_> = std::fs::read_dir(dir.join("modules")).unwrap().collect();
        assert!(modules.is_empty());
        // Written again, the same.
        write_shell(&dir, None, &[]).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn copies_plugin_views_and_never_an_override() {
        let root = std::env::temp_dir().join(format!("mochi-lock-views-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (shell, dir, own) = (root.join("shell"), root.join("lock"), root.join("own"));
        std::fs::create_dir_all(shell.join("modules/idle")).unwrap();
        std::fs::create_dir_all(shell.join("builtin")).unwrap();
        std::fs::create_dir_all(&own).unwrap();
        std::fs::write(own.join("Card.json"), "{}").unwrap();
        // idle: a builtin with an override, which is all its directory has.
        std::fs::write(shell.join("modules/idle/Pill.json"), "{}").unwrap();
        // plug: a plugin's linked views. other: a plugin someone overrides.
        std::os::unix::fs::symlink(&own, shell.join("modules/plug")).unwrap();
        std::os::unix::fs::symlink(&own, shell.join("builtin/other")).unwrap();
        std::fs::create_dir_all(shell.join("modules/other")).unwrap();
        std::fs::write(shell.join("modules/other/Card.json"), "{\"mine\": 1}").unwrap();

        let wanted = ["idle", "plug", "other"].map(str::to_owned);
        write_shell(&dir, Some(&shell), &wanted).unwrap();
        assert!(!dir.join("modules/idle").exists());
        assert_eq!(
            std::fs::read(dir.join("modules/plug/Card.json")).unwrap(),
            b"{}"
        );
        assert_eq!(
            std::fs::read(dir.join("modules/other/Card.json")).unwrap(),
            b"{}"
        );
        assert!(!dir.join("modules/plug").is_symlink());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn links_the_fonts_and_drops_the_rest() {
        let dir = std::env::temp_dir().join(format!("mochi-lock-fonts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let inter = dir.join("Inter.ttc");
        let filled = dir.join("MaterialSymbolsRoundedFilled.ttf");
        std::fs::write(&inter, b"inter").unwrap();
        std::fs::write(&filled, b"filled").unwrap();
        let fonts = dir.join("fonts");
        write_fonts(&fonts, &[inter.clone(), filled.clone()]).unwrap();
        assert_eq!(std::fs::read_link(fonts.join("Inter.ttc")).unwrap(), inter);
        write_fonts(&fonts, std::slice::from_ref(&filled)).unwrap();
        assert!(!fonts.join("Inter.ttc").exists());
        assert_eq!(
            std::fs::read(fonts.join("MaterialSymbolsRoundedFilled.ttf")).unwrap(),
            b"filled"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn blurs_an_image_small() {
        let dir = std::env::temp_dir().join(format!("mochi-lock-blur-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("wall.png");
        image::RgbImage::from_fn(1600, 900, |x, _| image::Rgb([(x % 256) as u8, 40, 90]))
            .save(&source)
            .unwrap();
        let out = dir.join("blurred.png");
        assert_eq!(
            blur(Some(source.to_str().unwrap().to_owned()), &out),
            Some(out.clone())
        );
        let made = image::open(&out).unwrap();
        assert!(made.width() <= 480);
        assert_eq!(blur(None, &out), None);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
