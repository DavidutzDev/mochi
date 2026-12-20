//! What QML reads off a laid out item: its `width` and `height`, and a
//! text's advance width (`FontMetrics`, `TextMetrics`).
//!
//! The looks lay themselves out from the room they get, as the QML does.
//! [`Room::probe`] fills a relative parent and records its size at prepaint;
//! a change draws the window again, so the size is one frame late.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    FontWeight, IntoElement, Pixels, SharedString, Size, Styled as _, TextRun, Window, canvas,
    font, px,
};

/// The size a probe last saw.
#[derive(Clone, Debug, Default)]
pub(crate) struct Room(Rc<Cell<Option<Size<Pixels>>>>);

impl Room {
    /// Width and height, zero before the first layout.
    pub fn get(&self) -> (f32, f32) {
        self.0
            .get()
            .map_or((0., 0.), |size| (size.width.into(), size.height.into()))
    }

    /// An empty element that fills its relative parent and records its size.
    pub fn probe(&self) -> impl IntoElement + use<> {
        let cell = self.0.clone();
        canvas(
            move |bounds, window, _| {
                if cell.get() != Some(bounds.size) {
                    cell.set(Some(bounds.size));
                    window.on_next_frame(|window, _| window.refresh());
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }
}

/// How wide `text` is set in `family` at `size` and `weight`.
pub(crate) fn text_width(
    text: &str,
    family: &SharedString,
    size: f32,
    weight: FontWeight,
    window: &Window,
) -> f32 {
    let mut face = font(family.clone());
    face.weight = weight;
    let run = TextRun {
        len: text.len(),
        font: face,
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window.text_system().shape_line(
        SharedString::from(text.to_owned()),
        px(size),
        &[run],
        None,
    );
    f32::from(line.width)
}
