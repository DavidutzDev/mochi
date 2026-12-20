//! The weather looks fill what their host gives them: a control center
//! card or page, a desktop widget. The island gives nothing, as when
//! `tools/ui/fake.sh` shows a look there, so there they take the size the
//! tour shows them at, framed like the tour's cards, or a widget's
//! implicit size.

use gpui::{AnyElement, IntoElement, ParentElement as _, Styled as _, div, px};
use mochi_ui_kit::{Slot, Theme};

/// How a look sits in the island.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Frame {
    /// A control center card at the tour's size, in a surface inset by
    /// `space_medium`, as `tour/Scene.qml` frames them.
    Card(f32, f32),
    /// A page: the same, as tall as its content when that's more.
    Page(f32, f32),
    /// A widget at its implicit size.
    Bare(f32, f32),
}

pub(crate) fn place(slot: Slot, frame: Frame, look: AnyElement, t: &Theme) -> AnyElement {
    if slot != Slot::Island {
        return look;
    }
    let inset = f32::from(t.space_medium);
    let framed = |width: f32, inner: gpui::Div, look: AnyElement| {
        div()
            .p(t.padding)
            .child(
                div()
                    .w(px(width))
                    .rounded(t.radius_surface)
                    .bg(t.surface)
                    .p(t.space_medium)
                    .child(inner.w_full().relative().child(look)),
            )
            .into_any_element()
    };
    match frame {
        Frame::Card(width, height) => framed(width, div().h(px(height - 2. * inset)), look),
        Frame::Page(width, height) => framed(width, div().min_h(px(height - 2. * inset)), look),
        Frame::Bare(width, height) => div()
            .w(px(width))
            .h(px(height))
            .relative()
            .child(look)
            .into_any_element(),
    }
}
