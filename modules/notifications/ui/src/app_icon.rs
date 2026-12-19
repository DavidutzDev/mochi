//! `AppIcon.qml`: a notification's picture if it has one, otherwise its
//! app's icon from the icon theme, otherwise a bell. A helper the views use,
//! not a view the daemon names, so its stem is in `COMPONENTS`. Also the
//! notification every view reads, as `modules/notifications/src/lib.rs`
//! sends it.

use std::path::PathBuf;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, ElementId, Hsla, IntoElement, ObjectFit, ParentElement as _, SharedString,
    Styled as _, StyledImage as _, div, img, px,
};
use mochi_ui_kit::icons;
use mochi_ui_kit::rich_text::{RichText, rich_text};
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::thumbnail::thumbnail;
use mochi_ui_kit::{ActiveTheme as _, DaemonExt as _};
use serde::Deserialize;

use crate::MODULE;

/// One of the app's buttons.
#[derive(Debug, Default, Deserialize, PartialEq, Clone)]
#[serde(default)]
pub(crate) struct Action {
    pub(crate) key: String,
    pub(crate) label: String,
}

/// One notification. Every view gets this shape, alone or in `notes`.
#[derive(Debug, Default, Deserialize, PartialEq, Clone)]
#[serde(default)]
pub(crate) struct Note {
    pub(crate) id: Option<serde_json::Value>,
    pub(crate) app: Option<String>,
    pub(crate) icon: Option<String>,
    pub(crate) image: Option<String>,
    pub(crate) summary: Option<String>,
    /// StyledText: the whole body.
    pub(crate) body: Option<String>,
    /// StyledText: the body's first line, for one-line rows.
    pub(crate) line: Option<String>,
    pub(crate) actions: Vec<Action>,
    pub(crate) default: bool,
    /// The Reply button's label, when the app takes a reply.
    pub(crate) reply: Option<String>,
    pub(crate) urgency: Option<String>,
    pub(crate) received_ms: Option<f64>,
}

impl Note {
    /// `String(note.id)`, as the commands send it.
    pub(crate) fn id(&self) -> String {
        match &self.id {
            Some(serde_json::Value::String(s)) => s.clone(),
            Some(serde_json::Value::Number(n)) => n.to_string(),
            Some(serde_json::Value::Bool(b)) => b.to_string(),
            _ => String::new(),
        }
    }

    pub(crate) fn app(&self) -> &str {
        self.app.as_deref().unwrap_or("")
    }

    /// `summary || app`.
    pub(crate) fn title(&self) -> &str {
        match self.summary.as_deref() {
            Some(summary) if !summary.is_empty() => summary,
            _ => self.app(),
        }
    }

    pub(crate) fn body(&self) -> &str {
        self.body.as_deref().unwrap_or("")
    }

    pub(crate) fn line(&self) -> &str {
        self.line.as_deref().unwrap_or("")
    }

    pub(crate) fn reply(&self) -> &str {
        self.reply.as_deref().unwrap_or("")
    }

    pub(crate) fn critical(&self) -> bool {
        self.urgency.as_deref() == Some("critical")
    }

    fn image(&self) -> &str {
        self.image.as_deref().unwrap_or("")
    }

    /// The file to draw: the picture, else the icon, else the app's icon by
    /// its name in lower case. `Quickshell.iconPath` finds names in the icon
    /// theme at twice the size, as `sourceSize` asks.
    fn source(&self, size: f32) -> Option<PathBuf> {
        let pixels = (size * 2.).round() as u32;
        let file = |path: &str| -> Option<PathBuf> {
            let path = path.strip_prefix("file://").unwrap_or(path);
            path.starts_with('/').then(|| PathBuf::from(path))
        };
        let find = |name: &str| icons::path(name, pixels);
        let image = self.image();
        if !image.is_empty() {
            return file(image).or_else(|| find(image));
        }
        let icon = self.icon.as_deref().unwrap_or("");
        file(icon)
            .or_else(|| find(icon))
            .or_else(|| find(&self.app().to_lowercase()))
    }
}

/// `AppIcon { note; size }`.
pub(crate) fn app_icon(note: &Note, size: f32, cx: &App) -> impl IntoElement + use<> {
    // Pictures, like avatars, get rounded corners; icons keep their shape.
    let picture = !note.image().is_empty();
    let source = note.source(size);
    let muted = cx.theme().muted;
    div().flex_none().size(px(size)).map(|d| match source {
        // Decoded off the main thread at twice the size, as QML's sourceSize.
        Some(path) => d.child(
            img({
                let thumbnail = thumbnail(path, size * 2., size * 2.);
                if picture {
                    thumbnail
                } else {
                    thumbnail.contain()
                }
            })
            .size_full()
            .when(picture, |i| i.rounded(px(size / 4.)))
            .object_fit(if picture {
                ObjectFit::Cover
            } else {
                ObjectFit::Contain
            })
            .with_fallback(move || bell(size, muted))
            .with_loading(move || bell(size, muted)),
        ),
        None => d.child(bell(size, muted)),
    })
}

/// The bell shown while there is no picture, or it has not loaded.
fn bell(size: f32, color: Hsla) -> AnyElement {
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .child(symbol("bell").size(size * 0.7).color(color))
        .into_any_element()
}

/// What the card, the page and the history get: the missed notifications,
/// newest first, and do not disturb.
#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct History {
    pub(crate) dnd: bool,
    pub(crate) notes: Vec<Note>,
}

/// A notification's StyledText, whose links open in the browser through
/// the module (`open`), which closes the notification. A click on a link
/// goes no further, as QML's `onLinkActivated` takes it.
pub(crate) fn markup(id: impl Into<ElementId>, text: &str, note: &Note, cx: &App) -> RichText {
    let note = note.id();
    rich_text(id, SharedString::from(text.to_owned()))
        .link_color(cx.theme().accent)
        .on_link(move |link, _, cx| {
            cx.stop_propagation();
            cx.daemon()
                .command(MODULE, "open", [note.clone(), link.to_owned()]);
        })
}

pub(crate) fn register(_reg: &mut mochi_ui_kit::Registry) {}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn ids_and_titles_read_like_qml() {
        let note: Note = mochi_ui_kit::payload(&json!({"id": 12, "app": "Discord", "summary": ""}));
        assert_eq!(note.id(), "12");
        assert_eq!(note.title(), "Discord");
        assert_eq!(Note::default().id(), "");
    }

    #[test]
    fn a_file_picture_is_used_as_is() {
        let note: Note = mochi_ui_kit::payload(&json!({"image": "file:///tmp/a.png"}));
        assert_eq!(note.source(28.), Some(PathBuf::from("/tmp/a.png")));
        let note: Note = mochi_ui_kit::payload(&json!({"icon": "/tmp/b.png", "app": "B"}));
        assert_eq!(note.source(28.), Some(PathBuf::from("/tmp/b.png")));
    }
}
