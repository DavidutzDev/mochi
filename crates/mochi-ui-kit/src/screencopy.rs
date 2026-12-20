//! The screen's pixels in a view: `screencopy_view(source)` over
//! `mochi-ui-capture`, the GPUI side of QML's `ScreencopyView`.
//!
//! ```ignore
//! // A frozen copy of the output under the overlay, like the capture and
//! // colors overlays:
//! screencopy_view(Source::Output(output.into())).size_full()
//! // A live preview of a window, like the share picker:
//! screencopy_view(Source::HyprlandWindow(address))
//!     .live(true)
//!     .max(480, 270)
//!     .w(px(240.))
//!     .h(px(135.))
//! ```
//!
//! The element keeps a [`Screencopy`] entity in element state, so the copy
//! lives exactly as long as the element is rendered. A view that needs the
//! copied bytes (to save `frame-<output>.ppm` or read a pixel) makes the
//! entity itself with [`Screencopy::new`] and shows it with
//! [`screencopy_view_of`].
//!
//! Each new frame becomes a [`RenderImage`]; the one it replaces goes back
//! through `cx.drop_image`, so a stream's memory stays flat.

use std::sync::Arc;

use gpui::{
    App, Context, Div, ElementId, Entity, IntoElement, ObjectFit, ParentElement, RenderImage,
    RenderOnce, StyleRefinement, Styled, StyledImage, Task, Window, div, img,
};
pub use mochi_ui_capture::{Error, Frame, STREAM_FPS, Source, Transform, grab, stream};

/// A copy of an output or window, frozen or live, as an image to draw.
pub struct Screencopy {
    source: Source,
    live: bool,
    cursor: bool,
    max: Option<(u32, u32)>,
    image: Option<Arc<RenderImage>>,
    /// The copied bytes, kept for a frozen copy only: a live stream would
    /// hold every frame twice.
    frame: Option<Frame>,
    error: Option<Error>,
    /// Frames counted since the copy started, for tests and profiling.
    frames: u64,
    /// Running copy; dropping it stops the stream.
    task: Option<Task<()>>,
}

impl std::fmt::Debug for Screencopy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Screencopy")
            .field("source", &self.source)
            .field("live", &self.live)
            .field("cursor", &self.cursor)
            .field("max", &self.max)
            .field("frames", &self.frames)
            .field("error", &self.error)
            .finish_non_exhaustive()
    }
}

impl Screencopy {
    /// A frozen copy, without the cursor, at full size. It starts at once.
    pub fn new(source: Source, cx: &mut Context<Self>) -> Self {
        Self::with_options(source, false, false, None, cx)
    }

    /// A copy as [`Self::configure`] describes it. It starts at once.
    pub fn with_options(
        source: Source,
        live: bool,
        cursor: bool,
        max: Option<(u32, u32)>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.on_release(|this: &mut Self, cx: &mut App| {
            this.task = None;
            if let Some(image) = this.image.take() {
                cx.drop_image(image, None);
            }
        })
        .detach();
        let mut this = Self {
            source,
            live,
            cursor,
            max,
            image: None,
            frame: None,
            error: None,
            frames: 0,
            task: None,
        };
        this.start(cx);
        this
    }

    /// Changes what is copied and how; restarts the copy only when
    /// something changed. A frozen copy taken again shows the screen as it
    /// is now.
    pub fn configure(
        &mut self,
        source: Source,
        live: bool,
        cursor: bool,
        max: Option<(u32, u32)>,
        cx: &mut Context<Self>,
    ) {
        if self.source == source && self.live == live && self.cursor == cursor && self.max == max {
            return;
        }
        self.source = source;
        self.live = live;
        self.cursor = cursor;
        self.max = max;
        self.start(cx);
    }

    /// Copies a frozen frame again.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.start(cx);
    }

    pub fn source(&self) -> &Source {
        &self.source
    }

    pub fn live(&self) -> bool {
        self.live
    }

    /// The image last copied.
    pub fn image(&self) -> Option<Arc<RenderImage>> {
        self.image.clone()
    }

    /// The bytes of a frozen copy; `None` while live or before it arrives.
    pub fn frame(&self) -> Option<&Frame> {
        self.frame.as_ref()
    }

    /// Why the copy failed or stopped, if it did.
    pub fn error(&self) -> Option<&Error> {
        self.error.as_ref()
    }

    /// Frames shown since the copy started.
    pub fn frames(&self) -> u64 {
        self.frames
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        // Dropping the old task drops its stream, which stops the thread.
        self.task = None;
        self.error = None;
        self.frames = 0;
        let (source, cursor, max) = (self.source.clone(), self.cursor, self.max);
        self.task = Some(if self.live {
            let (wake, woken) = async_channel::bounded::<()>(1);
            let frames = Arc::new(mochi_ui_capture::stream_with_wake(
                source,
                cursor,
                max,
                move || {
                    // Full means a wake is already pending; that one reads
                    // the newest frame.
                    let _ = wake.try_send(());
                },
            ));
            cx.spawn(async move |this, cx| {
                loop {
                    let ended = woken.recv().await.is_err();
                    if let Some(result) = frames.latest() {
                        let converted = cx
                            .background_executor()
                            .spawn(async move { result.map(|frame| (image_of(&frame), frame)) })
                            .await;
                        let shown = this.update(cx, |this, cx| this.show(converted, false, cx));
                        if shown.is_err() {
                            return;
                        }
                    }
                    if ended {
                        return;
                    }
                }
            })
        } else {
            cx.spawn(async move |this, cx| {
                let converted = cx
                    .background_executor()
                    .spawn(
                        async move { grab(source, cursor).map(|frame| (image_of(&frame), frame)) },
                    )
                    .await;
                let _ = this.update(cx, |this, cx| this.show(converted, true, cx));
            })
        });
    }

    fn show(
        &mut self,
        converted: Result<(Option<Arc<RenderImage>>, Frame), Error>,
        keep_frame: bool,
        cx: &mut Context<Self>,
    ) {
        match converted {
            Ok((Some(image), frame)) => {
                self.frames += 1;
                self.frame = keep_frame.then_some(frame);
                if let Some(old) = self.image.replace(image) {
                    cx.drop_image(old, None);
                }
            }
            Ok((None, _)) => {
                log::warn!("screencopy of {:?}: the frame has no pixels", self.source);
            }
            Err(error) => {
                log::warn!("screencopy of {:?}: {error}", self.source);
                self.error = Some(error);
            }
        }
        cx.notify();
    }
}

/// The frame as an image GPUI can draw: its bytes are BGRA already, which is
/// what `RenderImage` holds.
fn image_of(frame: &Frame) -> Option<Arc<RenderImage>> {
    let buffer = image::RgbaImage::from_raw(frame.width, frame.height, frame.bgra.to_vec())?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
}

enum Target {
    Source(Source),
    Entity(Entity<Screencopy>),
}

/// A copy of `source`, frozen unless `.live(true)`. Style it like a div;
/// the image fills it, keeping its aspect (`.fit(..)` to change that).
pub fn screencopy_view(source: Source) -> ScreencopyView {
    ScreencopyView::new(Target::Source(source))
}

/// Shows a [`Screencopy`] the view holds itself. `.live`, `.cursor` and
/// `.max` are ignored: configure the entity instead.
pub fn screencopy_view_of(copy: Entity<Screencopy>) -> ScreencopyView {
    ScreencopyView::new(Target::Entity(copy))
}

#[derive(IntoElement)]
pub struct ScreencopyView {
    target: Target,
    id: Option<ElementId>,
    live: bool,
    cursor: bool,
    max: Option<(u32, u32)>,
    fit: ObjectFit,
    base: Div,
}

impl std::fmt::Debug for ScreencopyView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScreencopyView")
            .field("id", &self.id)
            .field("live", &self.live)
            .field("cursor", &self.cursor)
            .field("max", &self.max)
            .finish_non_exhaustive()
    }
}

impl ScreencopyView {
    fn new(target: Target) -> Self {
        Self {
            target,
            id: None,
            live: false,
            cursor: false,
            max: None,
            fit: ObjectFit::Contain,
            base: div(),
        }
    }

    /// Follow the screen as it changes, at most [`STREAM_FPS`] a second.
    pub fn live(mut self, live: bool) -> Self {
        self.live = live;
        self
    }

    /// Draw the pointer into the copy.
    pub fn cursor(mut self, cursor: bool) -> Self {
        self.cursor = cursor;
        self
    }

    /// Copy at most `width` by `height` pixels, keeping the aspect: a small
    /// preview of a big screen costs little.
    pub fn max(mut self, width: u32, height: u32) -> Self {
        self.max = Some((width, height));
        self
    }

    /// How the image fits the element; `Contain` by default.
    pub fn fit(mut self, fit: ObjectFit) -> Self {
        self.fit = fit;
        self
    }

    /// Needed only when two copies of the same source are siblings: the
    /// copy's state is keyed by its source otherwise.
    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = Some(id.into());
        self
    }
}

impl Styled for ScreencopyView {
    fn style(&mut self) -> &mut StyleRefinement {
        self.base.style()
    }
}

impl RenderOnce for ScreencopyView {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let copy = match self.target {
            Target::Entity(copy) => copy,
            Target::Source(source) => {
                let key = self
                    .id
                    .clone()
                    .unwrap_or_else(|| ElementId::Name(format!("screencopy {source:?}").into()));
                let (live, cursor, max) = (self.live, self.cursor, self.max);
                let initial = source.clone();
                let copy = window.use_keyed_state(key, cx, move |_, cx| {
                    Screencopy::with_options(initial, live, cursor, max, cx)
                });
                copy.update(cx, |copy, cx| copy.configure(source, live, cursor, max, cx));
                copy
            }
        };
        let image = copy.read(cx).image();
        self.base
            .children(image.map(|image| img(image).size_full().object_fit(self.fit)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_becomes_an_image_of_its_size() {
        let frame = Frame {
            width: 2,
            height: 1,
            bgra: Arc::from(vec![1u8, 2, 3, 255, 4, 5, 6, 255]),
            transform: Transform::Normal,
        };
        let image = image_of(&frame);
        let size = image.as_ref().map(|image| image.size(0));
        assert_eq!(size.map(|size| (size.width.0, size.height.0)), Some((2, 1)));
        assert_eq!(
            image.as_ref().and_then(|image| image.as_bytes(0)),
            Some(&[1u8, 2, 3, 255, 4, 5, 6, 255][..])
        );
        // A frame whose bytes don't match its size has no image.
        let short = Frame {
            bgra: Arc::from(vec![0u8; 4]),
            ..frame
        };
        assert!(image_of(&short).is_none());
    }
}
