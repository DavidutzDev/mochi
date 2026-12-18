//! `DeviceIcon.qml`: a device's icon. The one BlueZ names, like
//! audio-headset, from the icon theme, else the Material symbol for its
//! kind, else the Bluetooth symbol.
//!
//! A helper component of `Page`, not a view the daemon names: its stem is in
//! `COMPONENTS`.

use gpui::{
    AnyElement, Hsla, IntoElement, ObjectFit, ParentElement as _, Styled as _, StyledImage as _,
    div, img, px,
};
use mochi_ui_kit::Registry;
use mochi_ui_kit::icons;
use mochi_ui_kit::symbol::symbol;

/// The Material symbol for a kind of device BlueZ names.
pub(crate) fn fallback(icon: &str) -> &'static str {
    match icon {
        "audio-headset" => "headset_mic",
        "audio-headphones" => "headphones",
        "audio-card" => "speaker",
        "input-mouse" => "mouse",
        "input-keyboard" => "keyboard",
        "input-gaming" => "sports_esports",
        "input-tablet" => "stylus",
        "phone" => "smartphone",
        "computer" => "computer",
        "video-display" => "tv",
        "camera-photo" => "photo_camera",
        "printer" => "print",
        _ => "bluetooth",
    }
}

/// `icon` from the theme, its symbolic variant first, `size` pixels square.
pub(crate) fn device_icon(icon: &str, size: f32, color: Hsla) -> AnyElement {
    let source = (size * 2.).round() as u32;
    let picture = if icon.is_empty() {
        None
    } else {
        icons::path(&format!("{icon}-symbolic"), source).or_else(|| icons::path(icon, source))
    };
    let base = div()
        .flex_none()
        .size(px(size))
        .flex()
        .items_center()
        .justify_center();
    match picture {
        Some(path) => base
            .child(img(path).size(px(size)).object_fit(ObjectFit::Contain))
            .into_any_element(),
        None => base
            .child(symbol(fallback(icon)).size(size * 0.85).color(color))
            .into_any_element(),
    }
}

/// A component, not a view: nothing to register.
pub(crate) fn register(_reg: &mut Registry) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_have_symbols() {
        assert_eq!(fallback("audio-headphones"), "headphones");
        assert_eq!(fallback("input-gaming"), "sports_esports");
        assert_eq!(fallback(""), "bluetooth");
        assert_eq!(fallback("something-else"), "bluetooth");
    }
}
