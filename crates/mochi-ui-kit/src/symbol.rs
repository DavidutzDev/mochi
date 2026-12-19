//! Icons by name (`Symbol.qml`), in the theme's colors so every module's
//! icons match: from Material Symbols Rounded, the icon font Mochi's
//! packages bring, by one of Mochi's names or any Material icon's own
//! (`timer`, `wb_sunny`); without the font, the drawn symbols below; or
//! else an icon from the system theme, like an app's.
//!
//! GPUI draws a variable font at its default instance only: it never sets
//! the `FILL` axis (or `wght`, `opsz`). The default instance is the
//! outlined icon at weight 400 and optical size 24. Filled icons come from
//! a static instance, `MaterialSymbolsRoundedFilled.ttf`, family
//! [`FILLED_FAMILY`], which `packaging/nix/fonts.nix` makes with fonttools.
//! Without it a filled symbol is drawn outlined. QML's `opsz` follows the
//! size (20 to 48); here it is always 24, which makes strokes a little
//! thicker under 24 px and thinner over it.

use std::borrow::Cow;
use std::collections::HashMap;
use std::path::{Path as FsPath, PathBuf};
use std::sync::{Mutex, OnceLock};

use gpui::{
    App, Global, Hsla, IntoElement, ParentElement, RenderOnce, SharedString, Styled, TextRun,
    Window, canvas, div, font, img, point, px,
};

use crate::theme::ActiveTheme as _;
use crate::shapes::{Outline, Stroke};

/// The icon font's family, outlined.
pub const FAMILY: &str = "Material Symbols Rounded";
/// The static filled instance's family.
pub const FILLED_FAMILY: &str = "Material Symbols Rounded Filled";

/// The font files the kit loads, by name, from the first folder that has
/// each: the icon font, its filled instance, and Inter with static weights
/// (GPUI can't pick a weight from `InterVariable.ttf`, see the W0-C report).
pub const FONT_FILES: [&str; 4] = [
    "MaterialSymbolsRounded.ttf",
    "MaterialSymbolsRoundedFilled.ttf",
    "Inter.ttc",
    "InterVariable.ttf",
];

/// Which icon fonts loaded.
#[derive(Clone, Copy, Debug, Default)]
pub struct SymbolFonts {
    pub outlined: bool,
    pub filled: bool,
}

impl Global for SymbolFonts {}

/// The folders fonts are looked for in: the shell's `fonts` folder, then
/// those `MOCHI_FONTS` lists, then `share/mochi/fonts` beside the binary,
/// then `/usr/share/mochi/fonts`. The same order as
/// `mochi_core::assets::find_fonts`, with the shell's own folder first.
pub fn font_dirs(shell_dir: Option<&FsPath>) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(shell) = shell_dir {
        dirs.push(shell.join("fonts"));
    }
    if let Some(value) = std::env::var_os("MOCHI_FONTS") {
        dirs.extend(std::env::split_paths(&value));
    }
    if let Some(prefix) = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.parent()?.to_owned()))
    {
        dirs.push(prefix.join("share/mochi/fonts"));
    }
    dirs.push(PathBuf::from("/usr/share/mochi/fonts"));
    dirs
}

/// Loads [`FONT_FILES`] into GPUI and records which icon fonts it has.
/// Returns the files loaded.
pub fn load_fonts(cx: &mut App, shell_dir: Option<&FsPath>) -> Vec<PathBuf> {
    let dirs = font_dirs(shell_dir);
    let mut loaded = Vec::new();
    for name in FONT_FILES {
        let Some(path) = dirs.iter().map(|dir| dir.join(name)).find(|p| p.is_file()) else {
            continue;
        };
        match map_font(&path) {
            Ok(bytes) => match cx.text_system().add_fonts(vec![bytes]) {
                Ok(()) => loaded.push(path),
                Err(error) => log::warn!("could not load {}: {error}", path.display()),
            },
            Err(error) => log::warn!("could not read {}: {error}", path.display()),
        }
    }
    let names = cx.text_system().all_font_names();
    let fonts = SymbolFonts {
        outlined: names.iter().any(|n| n == FAMILY),
        filled: names.iter().any(|n| n == FILLED_FAMILY),
    };
    if !fonts.outlined {
        log::info!("no {FAMILY}: symbols are drawn");
    }
    cx.set_global(fonts);
    loaded
}

/// A font file's bytes, mapped rather than read: the pages stay the file's,
/// shared with every process that maps it, and only those text touches are
/// resident. Read into memory when it can't be mapped. GPUI keeps every font
/// for the life of the process, so the mapping is never unmapped.
fn map_font(path: &FsPath) -> std::io::Result<Cow<'static, [u8]>> {
    let file = std::fs::File::open(path)?;
    // SAFETY: these are package files, which package managers replace by
    // renaming a new file over them, never by rewriting them in place. A
    // file truncated while mapped would fault, as fontdb's own mapped system
    // fonts would.
    match unsafe { memmap2::Mmap::map(&file) } {
        Ok(map) => {
            let map: &'static memmap2::Mmap = Box::leak(Box::new(map));
            Ok(Cow::Borrowed(&map[..]))
        }
        Err(_) => std::fs::read(path).map(Cow::Owned),
    }
}

/// Mochi's names in Material Symbols.
pub fn material(name: &str) -> Option<&'static str> {
    Some(match name {
        "home" => "home",
        "bell" => "notifications",
        "music" | "note" => "music_note",
        "clock" => "schedule",
        "grid" => "grid_view",
        "moon" => "bedtime",
        "search" => "search",
        "play" => "play_arrow",
        "pause" => "pause",
        "next" => "skip_next",
        "previous" => "skip_previous",
        "volume" | "volume-2" | "volume-3" => "volume_up",
        "volume-0" => "volume_mute",
        "volume-1" => "volume_down",
        "volume-muted" => "volume_off",
        "mic" => "mic",
        "mic-muted" => "mic_off",
        "headset" => "headphones",
        "speakers" => "speaker",
        "display" => "desktop_windows",
        "caps-lock" => "keyboard_capslock",
        "num-lock" => "dialpad",
        "keyboard" => "keyboard",
        "wifi" => "wifi",
        "wifi-2" => "wifi_2_bar",
        "wifi-1" => "wifi_1_bar",
        "wifi-off" => "wifi_off",
        "ethernet" => "lan",
        "offline" => "public_off",
        "airplane" => "flight",
        "bluetooth" => "bluetooth",
        "power" => "power_settings_new",
        "lock" => "lock",
        "logout" => "logout",
        "reboot" => "restart_alt",
        "snow" => "ac_unit",
        "chip" => "memory",
        "memory" => "memory_alt",
        "gpu" => "developer_board",
        "disk" => "hard_drive",
        "temperature" => "thermostat",
        "leaf" => "eco",
        "bolt" => "bolt",
        "scale" => "balance",
        "camera" => "photo_camera",
        "video" => "videocam",
        "record" => "radio_button_checked",
        "stop" => "stop",
        "region" => "crop_free",
        "window" => "web_asset",
        "copy" => "content_copy",
        "clipboard" => "content_paste",
        "palette" => "palette",
        "edit" => "edit",
        "pin" => "keep",
        "trash" => "delete",
        "folder" => "folder",
        "close" => "close",
        "check" => "check",
        "chevron" => "chevron_right",
        "plus" => "add",
        "minus" => "remove",
        "tray" => "inbox",
        "dot" => "circle",
        _ => return None,
    })
}

/// Symbols filled by default: media controls and a few small shapes.
pub fn filled_by_default(name: &str) -> bool {
    matches!(
        name,
        "play" | "pause" | "next" | "previous" | "record" | "stop" | "dot" | "bolt" | "airplane"
            | "folder"
    )
}

/// A name that could be a Material icon's: lower case and underscores.
fn plain(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

// On a 24x24 grid: a filled path, holes by the even-odd rule, and a 2 px
// stroke path.
const SPEAKER: &str = "M3 9h4l5-4v14l-5-4H3z";
const MIC_BODY: &str = "M9 5a3 3 0 0 1 6 0v6a3 3 0 0 1-6 0z";
const WIFI_DOT: &str = "M10.5 18.5a1.5 1.5 0 1 0 3 0 1.5 1.5 0 1 0-3 0";
const NOTE: &str = "M18.5 3.1a1 1 0 0 1 .5.86V15.5a3.5 3.5 0 1 1-2-3.16V7.3l-7 1.75v8.45a3.5 3.5 0 1 1-2-3.16V6.5a1 1 0 0 1 .76-.97l9-2.25a1 1 0 0 1 .74-.18z";

/// The drawn symbols: name, fill, stroke. `Symbol.qml`'s `icons`.
const DRAWN: &[(&str, &str, &str)] = &[
    // Places and things.
    ("home", "M12 3.2 3 10.4V20a1 1 0 0 0 1 1h5.5v-6h5v6H20a1 1 0 0 0 1-1v-9.6z", ""),
    ("bell", "M12 2a6 6 0 0 0-6 6v3.6l-1.7 3A1 1 0 0 0 5.2 16h13.6a1 1 0 0 0 .9-1.4L18 11.6V8a6 6 0 0 0-6-6zM9.5 18a2.5 2.5 0 0 0 5 0z", ""),
    ("music", NOTE, ""),
    ("clock", "M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20zm0 2a8 8 0 1 1 0 16 8 8 0 0 1 0-16zm-1 3v6.2l4.9 2.9 1-1.7-3.9-2.3V7z", ""),
    ("grid", "M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM13 13h7v7h-7z", ""),
    ("moon", "M20.5 14.2A8.5 8.5 0 0 1 9.8 3.5a.6.6 0 0 0-.8-.7A9.5 9.5 0 1 0 21.2 15a.6.6 0 0 0-.7-.8z", ""),
    ("search", "M10 3a7 7 0 1 0 4.2 12.6l4.6 4.6 1.4-1.4-4.6-4.6A7 7 0 0 0 10 3zm0 2a5 5 0 1 1 0 10 5 5 0 0 1 0-10z", ""),
    // Media.
    ("play", "M8 5.5v13a1 1 0 0 0 1.5.86l10.5-6.5a1 1 0 0 0 0-1.72L9.5 4.64A1 1 0 0 0 8 5.5z", ""),
    ("pause", "M6 5a1 1 0 0 1 1-1h3a1 1 0 0 1 1 1v14a1 1 0 0 1-1 1H7a1 1 0 0 1-1-1zM13 5a1 1 0 0 1 1-1h3a1 1 0 0 1 1 1v14a1 1 0 0 1-1 1h-3a1 1 0 0 1-1-1z", ""),
    ("next", "M4 6.4v11.2a1 1 0 0 0 1.55.83L14 12.8a1 1 0 0 0 0-1.6L5.55 5.57A1 1 0 0 0 4 6.4zM17 5h2a1 1 0 0 1 1 1v12a1 1 0 0 1-1 1h-2a1 1 0 0 1-1-1V6a1 1 0 0 1 1-1z", ""),
    ("previous", "M20 6.4v11.2a1 1 0 0 1-1.55.83L10 12.8a1 1 0 0 1 0-1.6l8.45-5.63A1 1 0 0 1 20 6.4zM7 5H5a1 1 0 0 0-1 1v12a1 1 0 0 0 1 1h2a1 1 0 0 0 1-1V6a1 1 0 0 0-1-1z", ""),
    ("note", NOTE, ""),
    // Audio and devices.
    ("volume", SPEAKER, "M15.5 9.5a3.5 3.5 0 0 1 0 5M18 7a7 7 0 0 1 0 10"),
    ("volume-0", SPEAKER, ""),
    ("volume-1", SPEAKER, "M15.5 9.5a3.5 3.5 0 0 1 0 5"),
    ("volume-2", SPEAKER, "M15.5 9.5a3.5 3.5 0 0 1 0 5M18 7a7 7 0 0 1 0 10"),
    ("volume-3", SPEAKER, "M15.5 9.5a3.5 3.5 0 0 1 0 5M18 7a7 7 0 0 1 0 10M20.5 4.5a10.5 10.5 0 0 1 0 15"),
    ("volume-muted", SPEAKER, "M16 9.5l5 5M21 9.5l-5 5"),
    ("mic", MIC_BODY, "M5.5 11a6.5 6.5 0 0 0 13 0M12 17.5V21M8.5 21h7"),
    ("mic-muted", MIC_BODY, "M5.5 11a6.5 6.5 0 0 0 13 0M12 17.5V21M8.5 21h7M4 3l16 18"),
    ("headset", "M3 14h4v7H5a2 2 0 0 1-2-2zM17 14h4v5a2 2 0 0 1-2 2h-2z", "M4 15v-3a8 8 0 0 1 16 0v3"),
    ("speakers", "M10.75 7a1.25 1.25 0 1 0 2.5 0a1.25 1.25 0 1 0-2.5 0z", "M7 2.5h10a1.5 1.5 0 0 1 1.5 1.5v16a1.5 1.5 0 0 1-1.5 1.5H7a1.5 1.5 0 0 1-1.5-1.5V4A1.5 1.5 0 0 1 7 2.5zM8.5 15a3.5 3.5 0 1 0 7 0a3.5 3.5 0 1 0-7 0"),
    ("display", "", "M4 4.5h16a1 1 0 0 1 1 1v10a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1v-10a1 1 0 0 1 1-1zM9 20.5h6M12 16.5v4"),
    ("caps-lock", "", "M12 4l-7 7h4v5h6v-5h4zM9 20h6"),
    ("num-lock", "", "M6 3.5h12a2.5 2.5 0 0 1 2.5 2.5v12a2.5 2.5 0 0 1-2.5 2.5H6A2.5 2.5 0 0 1 3.5 18V6A2.5 2.5 0 0 1 6 3.5zM10.5 9l2-1.5V17M10 17h5"),
    ("keyboard", "", "M4 6h16a1.5 1.5 0 0 1 1.5 1.5v9A1.5 1.5 0 0 1 20 18H4a1.5 1.5 0 0 1-1.5-1.5v-9A1.5 1.5 0 0 1 4 6zM6.5 10h.01M10 10h.01M14 10h.01M17.5 10h.01M8.5 14.5h7"),
    // Connections.
    ("wifi", WIFI_DOT, "M3 9a13 13 0 0 1 18 0M6 12.5a8.5 8.5 0 0 1 12 0M9 15.8a4 4 0 0 1 6 0"),
    ("wifi-2", WIFI_DOT, "M6 12.5a8.5 8.5 0 0 1 12 0M9 15.8a4 4 0 0 1 6 0"),
    ("wifi-1", WIFI_DOT, "M9 15.8a4 4 0 0 1 6 0"),
    ("wifi-off", WIFI_DOT, "M3 9a13 13 0 0 1 18 0M6 12.5a8.5 8.5 0 0 1 12 0M9 15.8a4 4 0 0 1 6 0M4 3l16 18"),
    ("ethernet", "", "M9.5 3.5h5v5h-5zM3.5 15.5h5v5h-5zM15.5 15.5h5v5h-5zM12 8.5V12M6 15.5V12h12v3.5"),
    ("offline", "", "M12 3.5a8.5 8.5 0 1 0 0 17 8.5 8.5 0 1 0 0-17zM3.5 12h17M12 3.5c2.3 2.4 3.5 5.3 3.5 8.5s-1.2 6.1-3.5 8.5M12 3.5C9.7 5.9 8.5 8.8 8.5 12s1.2 6.1 3.5 8.5M4 4l16 16"),
    ("airplane", "M21 16v-2l-8-5V3.5a1.5 1.5 0 0 0-3 0V9l-8 5v2l8-2.5V19l-2 1.5V22l3.5-1 3.5 1v-1.5L13 19v-5.5z", ""),
    ("bluetooth", "", "M7 7.5l10 9-5 4.5V3l5 4.5-10 9"),
    // Power.
    ("power", "", "M12 3v9M6.5 6.5a8 8 0 1 0 11 0"),
    ("lock", "M6 11h12a1 1 0 0 1 1 1v8a1 1 0 0 1-1 1H6a1 1 0 0 1-1-1v-8a1 1 0 0 1 1-1z", "M8 11V7.5a4 4 0 0 1 8 0V11"),
    ("logout", "", "M13 4H6v16h7M10 12h10M16.5 8.5 20 12l-3.5 3.5"),
    ("reboot", "", "M20 12a8 8 0 1 1-2.34-5.66M20 4v4.5h-4.5"),
    ("snow", "", "M12 3v18M4.2 7.5l15.6 9M4.2 16.5l15.6-9"),
    ("chip", "", "M8 8h8v8H8zM10 3v3M14 3v3M10 18v3M14 18v3M3 10h3M3 14h3M18 10h3M18 14h3"),
    ("memory", "", "M3.5 7.5h17v8h-17zM7 7.5v-2M10.5 7.5v-2M14 7.5v-2M17.5 7.5v-2M6 18.5v-3M9.5 18.5v-3M14.5 18.5v-3M18 18.5v-3M7 10.5v2M10.5 10.5v2M14 10.5v2M17.5 10.5v2"),
    ("gpu", "", "M3 6.5h18v11H3zM6 17.5v2.5M9.5 17.5v2.5M13 12a3 3 0 1 0 6 0a3 3 0 1 0-6 0M6.5 10h3M6.5 13.5h3"),
    ("disk", "M16.5 15a1.2 1.2 0 1 0 0 2.4 1.2 1.2 0 1 0 0-2.4z", "M3.5 12.5l2.5-7h12l2.5 7v6h-17zM3.5 12.5h17M6.5 16.2h5"),
    ("temperature", "M12 15.2a2.3 2.3 0 1 0 0 4.6 2.3 2.3 0 1 0 0-4.6z", "M10 14.3V5a2 2 0 0 1 4 0v9.3a4.3 4.3 0 1 1-4 0zM12 9v6.5"),
    ("leaf", "M20 4C10 4 4 9 4 15c0 2 .6 3.6 1.5 5l1.4-1.4C9 15 12 12.5 16 11c-3.3 2-6 4.6-7.4 8.1.9.6 2.1.9 3.4.9 6 0 8-7 8-16z", ""),
    ("bolt", "M13 2 4 14h7l-1 8 9-12h-7z", ""),
    ("scale", "", "M12 4v16M7 20h10M5 7h14M5 7l-2.5 6a2.5 2.5 0 0 0 5 0zM19 7l-2.5 6a2.5 2.5 0 0 0 5 0z"),
    // Capture.
    ("camera", "M9.2 4h5.6a1 1 0 0 1 .83.45L16.9 6.5H19a2 2 0 0 1 2 2V18a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8.5a2 2 0 0 1 2-2h2.1l1.27-2.05A1 1 0 0 1 9.2 4zM12 9a4 4 0 1 0 0 8 4 4 0 0 0 0-8z", ""),
    ("video", "M5 6h9a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2zM17.5 10.2l3.5-2.2v8l-3.5-2.2z", ""),
    ("record", "M12 5a7 7 0 1 0 0 14 7 7 0 0 0 0-14z", ""),
    ("stop", "M7.5 6h9A1.5 1.5 0 0 1 18 7.5v9a1.5 1.5 0 0 1-1.5 1.5h-9A1.5 1.5 0 0 1 6 16.5v-9A1.5 1.5 0 0 1 7.5 6z", ""),
    ("region", "", "M4 9V5a1 1 0 0 1 1-1h4M15 4h4a1 1 0 0 1 1 1v4M20 15v4a1 1 0 0 1-1 1h-4M9 20H5a1 1 0 0 1-1-1v-4"),
    ("window", "", "M5 4.5h14a1.5 1.5 0 0 1 1.5 1.5v12a1.5 1.5 0 0 1-1.5 1.5H5A1.5 1.5 0 0 1 3.5 18V6A1.5 1.5 0 0 1 5 4.5zM3.5 9h17"),
    ("copy", "", "M9.5 9h9a1.5 1.5 0 0 1 1.5 1.5v9a1.5 1.5 0 0 1-1.5 1.5h-9A1.5 1.5 0 0 1 8 19.5v-9A1.5 1.5 0 0 1 9.5 9zM16 9V5.5A1.5 1.5 0 0 0 14.5 4h-9A1.5 1.5 0 0 0 4 5.5v9A1.5 1.5 0 0 0 5.5 16H8"),
    ("clipboard", "", "M9 4.5H7A1.5 1.5 0 0 0 5.5 6v13.5A1.5 1.5 0 0 0 7 21h10a1.5 1.5 0 0 0 1.5-1.5V6A1.5 1.5 0 0 0 17 4.5h-2M9.5 3h5a.5.5 0 0 1 .5.5v2a.5.5 0 0 1-.5.5h-5a.5.5 0 0 1-.5-.5v-2a.5.5 0 0 1 .5-.5z"),
    ("palette", "M6.25 12a1.25 1.25 0 1 0 2.5 0a1.25 1.25 0 1 0 -2.5 0zM8.25 7.75a1.25 1.25 0 1 0 2.5 0a1.25 1.25 0 1 0 -2.5 0zM13.25 7.75a1.25 1.25 0 1 0 2.5 0a1.25 1.25 0 1 0 -2.5 0z", "M12 3a9 9 0 0 0 0 18c.9 0 1.5-.6 1.5-1.4 0-.4-.1-.7-.4-1a1.5 1.5 0 0 1 1.1-2.6H16a5 5 0 0 0 5-5c0-4.4-4-8-9-8z"),
    ("edit", "", "M4 20h4L19 9a2.83 2.83 0 0 0-4-4L4 16zM13.5 6.5l4 4"),
    ("pin", "", "M8.5 3.5h7M10 3.5v5L7 12.5h10l-3-4v-5M12 12.5v8"),
    ("trash", "", "M4 7h16M10 3.5h4M6 7l1 12a1.5 1.5 0 0 0 1.5 1.5h7A1.5 1.5 0 0 0 17 19l1-12M10 11v5.5M14 11v5.5"),
    ("folder", "M4.5 4.5h4.4a1.5 1.5 0 0 1 1.06.44L11.5 6.5h8A1.5 1.5 0 0 1 21 8v10a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 18V6a1.5 1.5 0 0 1 1.5-1.5z", ""),
    // Controls.
    ("close", "", "M6.5 6.5l11 11M17.5 6.5l-11 11"),
    ("check", "", "M5 12.5l4.5 4.5L19 7.5"),
    ("chevron", "", "M9.5 6l6 6-6 6"),
    ("plus", "", "M12 5v14M5 12h14"),
    ("minus", "", "M5 12h14"),
    ("tray", "", "M4 13.5h4.5l1.5 2.5h4l1.5-2.5H20M4 13.5V18a1.5 1.5 0 0 0 1.5 1.5h13A1.5 1.5 0 0 0 20 18v-4.5M4 13.5 6.5 6h11l2.5 7.5"),
    ("dot", "M12 8.5a3.5 3.5 0 1 0 0 7 3.5 3.5 0 1 0 0-7z", ""),
];

/// Every drawn symbol's name, fill and stroke path data.
pub fn drawn_paths() -> impl Iterator<Item = (&'static str, &'static str, &'static str)> {
    DRAWN.iter().copied()
}

/// The names with a drawn symbol.
pub fn drawn_names() -> impl Iterator<Item = &'static str> {
    DRAWN.iter().map(|(name, _, _)| *name)
}

/// A drawn symbol's fill and stroke, parsed once.
fn drawn(name: &str) -> Option<&'static (Outline, Outline)> {
    static PARSED: OnceLock<HashMap<&'static str, (Outline, Outline)>> = OnceLock::new();
    PARSED
        .get_or_init(|| {
            DRAWN
                .iter()
                .filter_map(|(name, fill, stroke)| {
                    let parse = |data: &str| match Outline::parse_svg(data) {
                        Ok(outline) => Some(outline),
                        Err(error) => {
                            log::warn!("drawn symbol {name}: {error}");
                            None
                        }
                    };
                    Some((*name, (parse(fill)?, parse(stroke)?)))
                })
                .collect()
        })
        .get(name)
}

/// Whether the icon font draws `name` as one ligature glyph, measured once
/// per name.
fn font_has(name: &str, window: &mut Window) -> bool {
    static KNOWN: OnceLock<Mutex<HashMap<String, bool>>> = OnceLock::new();
    let known = KNOWN.get_or_init(Default::default);
    if let Some(found) = known.lock().ok().and_then(|map| map.get(name).copied()) {
        return found;
    }
    let symbol_font = font(FAMILY);
    let font_id = window.text_system().resolve_font(&symbol_font);
    let run = TextRun {
        len: name.len(),
        font: symbol_font,
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window
        .text_system()
        .shape_line(SharedString::from(name.to_owned()), px(24.), &[run], None);
    let glyphs: usize = line.runs.iter().map(|run| run.glyphs.len()).sum();
    let ours = line.runs.iter().all(|run| run.font_id == font_id);
    let found = glyphs == 1 && ours && line.width > px(20.);
    if let Ok(mut map) = known.lock() {
        map.insert(name.to_owned(), found);
    }
    found
}

/// How a symbol is drawn.
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    /// A ligature of the icon font, and its family.
    Glyph(&'static str, &'static str),
    /// A plain Material name the font has.
    Named(SharedString, &'static str),
    /// One of the drawn symbols.
    Drawn(&'static str),
    /// A file from the icon theme.
    Theme(PathBuf),
    Nothing,
}

/// Works out how `name` is drawn, as `Symbol.qml` does: the font, then the
/// drawn symbols, then the icon theme.
pub fn source(name: &str, filled: bool, size: f32, window: &mut Window, cx: &App) -> Source {
    if name.is_empty() {
        return Source::Nothing;
    }
    let fonts = cx.try_global::<SymbolFonts>().copied().unwrap_or_default();
    if fonts.outlined {
        let family = if filled && fonts.filled {
            FILLED_FAMILY
        } else {
            FAMILY
        };
        if let Some(glyph) = material(name) {
            return Source::Glyph(glyph, family);
        }
        if plain(name) && font_has(name, window) {
            return Source::Named(SharedString::from(name.to_owned()), family);
        }
    }
    if let Some((drawn_name, _, _)) = DRAWN.iter().find(|(n, _, _)| *n == name) {
        return Source::Drawn(drawn_name);
    }
    match crate::icons::path(name, (size * 2.).round() as u32) {
        Some(path) => Source::Theme(path),
        None => Source::Nothing,
    }
}

/// An icon by name, `size` pixels square (`Symbol.qml`).
#[derive(Debug, IntoElement)]
pub struct Symbol {
    name: SharedString,
    color: Option<Hsla>,
    size: f32,
    filled: Option<bool>,
    drawn: bool,
}

pub fn symbol(name: impl Into<SharedString>) -> Symbol {
    Symbol {
        name: name.into(),
        color: None,
        size: 20.,
        filled: None,
        drawn: false,
    }
}

impl Symbol {
    pub fn color(mut self, color: impl Into<Hsla>) -> Self {
        self.color = Some(color.into());
        self
    }

    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    /// Filled instead of outlined, like an active state. Media controls
    /// and a few small shapes are filled by default.
    pub fn filled(mut self, filled: bool) -> Self {
        self.filled = Some(filled);
        self
    }

    /// Draws the built-in path even where the font has the icon, as
    /// without the font: for checking the drawn set.
    pub fn drawn(mut self, drawn: bool) -> Self {
        self.drawn = drawn;
        self
    }
}

impl RenderOnce for Symbol {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let size = self.size;
        let color = self.color.unwrap_or(cx.theme().foreground);
        let filled = self
            .filled
            .unwrap_or_else(|| filled_by_default(&self.name));
        let base = div()
            .flex_none()
            .w(px(size))
            .h(px(size))
            .flex()
            .items_center()
            .justify_center();
        let glyph = |text: SharedString, family: &'static str| {
            div()
                .font_family(family)
                .text_size(px(size.round()))
                .line_height(px(size.round()))
                .text_color(color)
                .whitespace_nowrap()
                .child(text)
        };
        let source = match DRAWN.iter().find(|(n, _, _)| *n == self.name.as_ref()) {
            Some((name, _, _)) if self.drawn => Source::Drawn(name),
            _ => source(&self.name, filled, size, window, cx),
        };
        match source {
            Source::Glyph(text, family) => base.child(glyph(text.into(), family)),
            Source::Named(text, family) => base.child(glyph(text, family)),
            Source::Drawn(name) => {
                base.child(
                    canvas(
                        move |bounds, _, _| {
                            let (fill, stroke) = drawn(name)?;
                            let scale = size / 24.;
                            let at = point(0., 0.);
                            let fill = fill.scaled(scale, at).fill(bounds.origin);
                            let stroke = stroke
                                .scaled(scale, at)
                                .stroke(bounds.origin, Stroke::round(2. * scale));
                            Some((fill, stroke))
                        },
                        move |_, paths, window, _| {
                            let Some((fill, stroke)) = paths else {
                                return;
                            };
                            if let Some(fill) = fill {
                                window.paint_path(fill, color);
                            }
                            if let Some(stroke) = stroke {
                                window.paint_path(stroke, color);
                            }
                        },
                    )
                    .size_full(),
                )
            }
            Source::Theme(path) => base.child(img(path).size_full()),
            Source::Nothing => base,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_material_name_has_a_drawn_symbol() {
        // Without the font, every one of Mochi's names still draws.
        let drawn: Vec<&str> = drawn_names().collect();
        for name in drawn.iter() {
            assert!(material(name).is_some(), "{name} has no Material name");
        }
    }

    #[test]
    fn plain_names() {
        assert!(plain("wb_sunny"));
        assert!(!plain("volume-1"));
        assert!(!plain(""));
        assert!(!plain("Firefox"));
    }
}
