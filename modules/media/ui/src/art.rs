//! `Art.qml`: the cover, or a note while there is none or it doesn't load.
//!
//! QML rounds the cover with a `ClippingRectangle`, or with a `Canvas` under
//! Qt's software renderer, which has no shaders. GPUI paints an image with
//! rounded corners itself, so one `img` with `rounded` does both.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui::{
    App, EntityId, ImageSource, IntoElement, ObjectFit, ParentElement as _, Pixels, RenderOnce,
    Size, Styled as _, StyledImage as _, Window, canvas, div, img, prelude::FluentBuilder as _, px,
};
use mochi_ui_kit::ActiveTheme as _;
use mochi_ui_kit::symbol::symbol;

/// The cover at `source`, `size` pixels square.
#[derive(IntoElement)]
pub(crate) struct Art {
    source: String,
    size: f32,
    radius: Option<f32>,
}

pub(crate) fn art(source: &str, size: f32) -> Art {
    Art {
        source: source.to_owned(),
        size,
        radius: None,
    }
}

impl Art {
    /// The corners' radius, a fifth of the size by default.
    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = Some(radius);
        self
    }
}

/// [`source`], without a local file that isn't there: players like Firefox
/// delete a cover file and keep naming it. The note shows then, as it would
/// after the image failed, without an error in the log for every view that
/// draws the cover.
pub(crate) fn cover(url: &str) -> Option<ImageSource> {
    source(url).filter(|source| match source {
        ImageSource::Resource(gpui::Resource::Path(path)) => path.is_file(),
        _ => true,
    })
}

/// What an MPRIS `artUrl` names: a local file for `file://` URLs, with
/// their escapes undone, or the URL itself.
pub(crate) fn source(url: &str) -> Option<ImageSource> {
    if url.is_empty() {
        return None;
    }
    if let Some(path) = url.strip_prefix("file://") {
        return Some(PathBuf::from(unescape(path)).into());
    }
    // A bare path, as QML's Image takes too; `img` would read it as an
    // embedded asset.
    if url.starts_with('/') {
        return Some(PathBuf::from(url).into());
    }
    Some(url.to_owned().into())
}

/// `%20` and the like back to bytes; anything else stays as it is.
fn unescape(path: &str) -> String {
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        if bytes[i] == b'%'
            && let (Some(&a), Some(&b)) = (bytes.get(i + 1), bytes.get(i + 2))
            && let (Some(a), Some(b)) = (hex(a), hex(b))
        {
            out.push((a * 16 + b) as u8);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

impl RenderOnce for Art {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.theme();
        let size = self.size.max(0.);
        let radius = self.radius.unwrap_or((size / 5.).round()).min(size / 2.);
        let (muted, note_size) = (t.muted, size * 0.5);
        let note = move || {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(symbol("note").size(note_size).color(muted))
        };
        let cover = cover(&self.source);
        div()
            .flex_none()
            .size(px(size))
            .rounded(px(radius))
            .bg(t.raised)
            .map(|el| match cover {
                Some(cover) => el.child(
                    img(cover)
                        .size_full()
                        .rounded(px(radius))
                        .object_fit(ObjectFit::Cover)
                        .with_loading(move || note().into_any_element())
                        .with_fallback(move || note().into_any_element()),
                ),
                None => el.child(note()),
            })
    }
}

/// An absolute canvas over its parent that records the parent's size in
/// `size` and redraws `view` when it changes: for views whose cover is
/// sized from the room they get, as QML binds to `root.width`.
pub(crate) fn measure(size: Rc<Cell<Size<Pixels>>>, view: EntityId) -> impl IntoElement {
    canvas(
        move |bounds, _, cx| {
            let was = size.get();
            if (was.width - bounds.size.width).abs() > px(0.5)
                || (was.height - bounds.size.height).abs() > px(0.5)
            {
                size.set(bounds.size);
                cx.notify(view);
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_full()
}

// Art.qml is a helper component: nothing to register.
pub(crate) fn register(_reg: &mut mochi_ui_kit::Registry) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_urls_become_paths() {
        assert!(source("").is_none());
        let Some(ImageSource::Resource(gpui::Resource::Path(path))) =
            source("file:///tmp/My%20Cover.jpg")
        else {
            panic!("a file URL is a path");
        };
        assert_eq!(path.as_ref(), std::path::Path::new("/tmp/My Cover.jpg"));
        assert!(matches!(
            source("/tmp/cover.png"),
            Some(ImageSource::Resource(gpui::Resource::Path(_)))
        ));
        assert!(matches!(
            source("https://example.com/a.jpg"),
            Some(ImageSource::Resource(gpui::Resource::Uri(_)))
        ));
        assert!(cover("file:///nonexistent/mochi-cover.png").is_none());
        assert!(cover("https://example.com/a.jpg").is_some());
        assert_eq!(unescape("/a%2"), "/a%2");
        assert_eq!(unescape("/%C3%A9t%C3%A9"), "/été");
    }
}
