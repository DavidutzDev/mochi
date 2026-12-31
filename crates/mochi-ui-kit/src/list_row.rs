//! ListRow (`ListRow.qml`).

use std::rc::Rc;

use gpui::{
    AnyElement, App, ClickEvent, ElementId, InteractiveElement, IntoElement, ObjectFit,
    ParentElement, Refineable, RenderOnce, SharedString, StatefulInteractiveElement,
    StyleRefinement, Styled, StyledImage, Window, div, img, prelude::FluentBuilder, px,
};

use crate::button::OnClick;
use crate::contrast::readable;
use crate::small::look::{self, Look, Turn, child_id, hovered, symbol, track_hover, tween};

/// A row in a list: something at the start (an icon, an image, or any
/// element), a title and subtitle, and trailing elements, like a close
/// button. `ListRow.qml`.
///
/// `flat` rows have no fill until hovered or selected; `marker` draws the
/// accent bar on the selected one. With `selectable`, Shift+click or
/// Ctrl+click calls `on_selection_toggle` instead of `on_click`.
///
/// Not ported here: dragging the row out as files (`file`, `files`), which
/// needs `DragOut` from `crates/mochi-ui` (W0-E), and a styled subtitle
/// with links, which needs `rich_text` (W0-C). Rows that need either build
/// the subtitle themselves and pass it as an element with
/// [`ListRow::subtitle_element`].
#[derive(IntoElement)]
pub struct ListRow {
    id: ElementId,
    icon: Option<SharedString>,
    image: Option<SharedString>,
    leading: Option<AnyElement>,
    title: SharedString,
    subtitle: Option<SharedString>,
    subtitle_element: Option<AnyElement>,
    selected: bool,
    flat: bool,
    marker: bool,
    selectable: bool,
    leading_size: f32,
    trailing: Vec<AnyElement>,
    on_click: Option<OnClick>,
    on_selection_toggle: Option<OnClick>,
    style: StyleRefinement,
}

pub fn list_row(id: impl Into<ElementId>) -> ListRow {
    ListRow {
        id: id.into(),
        icon: None,
        image: None,
        leading: None,
        title: SharedString::default(),
        subtitle: None,
        subtitle_element: None,
        selected: false,
        flat: false,
        marker: false,
        selectable: false,
        leading_size: 34., // design: ListRow.qml's leadingSize
        trailing: Vec::new(),
        on_click: None,
        on_selection_toggle: None,
        style: StyleRefinement::default(),
    }
}

impl ListRow {
    pub fn icon(mut self, icon: impl Into<SharedString>) -> Self {
        let icon = icon.into();
        self.icon = (!icon.is_empty()).then_some(icon);
        self
    }

    /// An image file to lead the row, fitted inside the leading square.
    pub fn image(mut self, path: impl Into<SharedString>) -> Self {
        let path = path.into();
        self.image = (!path.is_empty()).then_some(path);
        self
    }

    /// Any element to lead the row, inside the leading square.
    pub fn leading(mut self, element: impl IntoElement) -> Self {
        self.leading = Some(element.into_any_element());
        self
    }

    /// The leading square's side, 34 by default.
    pub fn leading_size(mut self, size: f32) -> Self {
        self.leading_size = size;
        self
    }

    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = title.into();
        self
    }

    pub fn subtitle(mut self, subtitle: impl Into<SharedString>) -> Self {
        let subtitle = subtitle.into();
        self.subtitle = (!subtitle.is_empty()).then_some(subtitle);
        self
    }

    /// A subtitle drawn by the owner, like rich text with links.
    pub fn subtitle_element(mut self, element: impl IntoElement) -> Self {
        self.subtitle_element = Some(element.into_any_element());
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub fn flat(mut self, flat: bool) -> Self {
        self.flat = flat;
        self
    }

    pub fn marker(mut self, marker: bool) -> Self {
        self.marker = marker;
        self
    }

    /// Shift+click and Ctrl+click call `on_selection_toggle`.
    pub fn selectable(mut self, selectable: bool) -> Self {
        self.selectable = selectable;
        self
    }

    /// Adds an element at the end of the row.
    pub fn trailing(mut self, element: impl IntoElement) -> Self {
        self.trailing.push(element.into_any_element());
        self
    }

    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }

    pub fn on_selection_toggle(
        mut self,
        f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_selection_toggle = Some(Rc::new(f));
        self
    }
}

impl Styled for ListRow {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// The row's fill: `raised` when selected; when hovered `surface` if flat
/// and `raised` if not; at rest nothing if flat and `surface` if not.
fn row_fill(t: &Look, selected: bool, hovered: bool, flat: bool) -> gpui::Hsla {
    if selected {
        t.raised
    } else if hovered {
        if flat { t.surface } else { t.raised }
    } else if flat {
        gpui::transparent_black()
    } else {
        t.surface
    }
}

impl RenderOnce for ListRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = Look::get(cx);
        let hover = hovered(&self.id, window, cx);
        let fill = tween(
            child_id(&self.id, "fill"),
            row_fill(&t, self.selected, *hover.read(cx), self.flat),
            t.fast,
            look::linear,
            window,
            cx,
        );
        let size = self.leading_size;
        let leading = div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(size))
            .when_some(self.icon, |d, icon| {
                d.child(symbol(&icon, size * 0.6, t.foreground, Turn::None, &t))
            })
            .when_some(self.image, |d, path| {
                d.child(
                    img(std::path::PathBuf::from(path.as_ref()))
                        .size(px(size))
                        .object_fit(ObjectFit::Contain),
                )
            })
            .when_some(self.leading, |d, el| d.child(el));

        let text = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .font_family(t.font_family.clone())
            .line_height(gpui::relative(look::LINE_HEIGHT))
            .child(
                div()
                    .text_size(px(t.text_body))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(t.foreground)
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .text_ellipsis()
                    .child(self.title),
            )
            .when_some(self.subtitle, |d, subtitle| {
                d.child(
                    div()
                        .text_size(px(t.text_caption))
                        // On a card, a theme's `muted` can be hard to read.
                        .text_color(readable(t.muted, t.surface, t.foreground))
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(subtitle),
                )
            })
            .when_some(self.subtitle_element, |d, el| d.child(el));

        let selectable = self.selectable;
        let on_click = self.on_click;
        let on_toggle = self.on_selection_toggle;
        let mut root = div()
            .id(self.id.clone())
            .relative()
            .flex()
            .items_center()
            .w(px(360.)) // design: ListRow.qml's implicitWidth
            .h(px(56.)) // design: ListRow.qml's implicitHeight
            .pl(px(14.)) // design: ListRow.qml's leading x
            // ListRow.qml keeps the trailing row's margin even when it is empty.
            .pr(px(if self.trailing.is_empty() {
                t.space_medium * 2.
            } else {
                t.space_medium
            }))
            .gap(px(t.space_medium))
            .rounded(px(t.radius_field))
            .bg(fill)
            .cursor_pointer()
            .on_hover(track_hover(&hover))
            .on_click(move |event, window, cx| {
                let modifiers = event.modifiers();
                let toggles = selectable && (modifiers.shift || modifiers.control);
                let f = if toggles { &on_toggle } else { &on_click };
                if let Some(f) = f {
                    // The row takes its click, as ListRow.qml's MouseArea and
                    // `Button` do, so the island behind it hears nothing.
                    cx.stop_propagation();
                    f(event, window, cx);
                }
            })
            .when(self.marker && self.selected, |d| {
                d.child(
                    div()
                        .absolute()
                        .left_0()
                        .top(px(10.)) // design: ListRow.qml's marker, 20 pixels shorter than the row
                        .bottom(px(10.))
                        .w(px(3.))
                        .rounded(px(1.5))
                        .bg(t.accent),
                )
            })
            .child(leading)
            .child(text)
            .when(!self.trailing.is_empty(), |d| {
                d.child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(t.space_small))
                        .children(self.trailing),
                )
            });
        root.style().refine(&self.style);
        root
    }
}

look::debug_by_id!(ListRow);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_follow_list_row_qml() {
        let t = Look::default();
        assert_eq!(row_fill(&t, true, false, true), t.raised);
        assert_eq!(row_fill(&t, false, true, true), t.surface);
        assert_eq!(row_fill(&t, false, true, false), t.raised);
        assert_eq!(row_fill(&t, false, false, true).a, 0.);
        assert_eq!(row_fill(&t, false, false, false), t.surface);
    }
}
