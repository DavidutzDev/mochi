//! Switch and SwitchRow (`Switch.qml`, `SwitchRow.qml`).

use std::rc::Rc;

use gpui::{
    App, ElementId, InteractiveElement, IntoElement, ParentElement, Refineable, RenderOnce,
    SharedString, StatefulInteractiveElement, StyleRefinement, Styled, Window, div,
    prelude::FluentBuilder, px,
};

use crate::list_row::list_row;
use crate::small::look::{self, Look, child_id, tween};

/// What a switch says when clicked: the state it asks for.
pub type OnToggle = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// On or off. The owner flips `checked` when it hears `on_toggle`, so the
/// switch always shows the real state. `Switch.qml`.
#[derive(IntoElement)]
pub struct Switch {
    id: ElementId,
    checked: bool,
    disabled: bool,
    on_toggle: Option<OnToggle>,
}

pub fn switch(id: impl Into<ElementId>, checked: bool) -> Switch {
    Switch {
        id: id.into(),
        checked,
        disabled: false,
        on_toggle: None,
    }
}

impl Switch {
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_toggle(mut self, f: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(f));
        self
    }
}

const WIDTH: f32 = 44.; // design: Switch.qml's implicitWidth
const HEIGHT: f32 = 26.; // design: Switch.qml's implicitHeight
const INSET: f32 = 3.; // design: the knob's gap to the edge

/// The knob's x for a state.
fn knob_x(checked: bool) -> f32 {
    if checked {
        WIDTH - (HEIGHT - 2. * INSET) - INSET
    } else {
        INSET
    }
}

impl RenderOnce for Switch {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = Look::get(cx);
        let color = tween(
            child_id(&self.id, "color"),
            if self.checked { t.accent } else { t.highlight },
            t.fast,
            look::linear,
            window,
            cx,
        );
        let x = tween(
            child_id(&self.id, "knob"),
            knob_x(self.checked),
            t.move_,
            t.overshoot(),
            window,
            cx,
        );
        let knob = HEIGHT - 2. * INSET;
        let checked = self.checked;
        div()
            .id(self.id)
            .relative()
            .flex_none()
            .w(px(WIDTH))
            .h(px(HEIGHT))
            .rounded(px(HEIGHT / 2.))
            .bg(color)
            .when(self.disabled, |d| d.opacity(0.4))
            .child(
                div()
                    .absolute()
                    .left(px(x))
                    .top(px(INSET))
                    .size(px(knob))
                    .rounded(px(knob / 2.))
                    .bg(t.foreground),
            )
            .when(!self.disabled, |d| {
                d.cursor_pointer().when_some(self.on_toggle, |d, f| {
                    d.on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        f(!checked, window, cx);
                    })
                })
            })
    }
}

/// A setting that is on or off: an icon, a title and a subtitle, with a
/// switch at the end. A click anywhere on the row flips it. `SwitchRow.qml`.
#[derive(IntoElement)]
pub struct SwitchRow {
    id: ElementId,
    icon: SharedString,
    title: SharedString,
    subtitle: SharedString,
    checked: bool,
    on_toggle: Option<OnToggle>,
    style: StyleRefinement,
}

pub fn switch_row(
    id: impl Into<ElementId>,
    title: impl Into<SharedString>,
    checked: bool,
) -> SwitchRow {
    SwitchRow {
        id: id.into(),
        icon: SharedString::default(),
        title: title.into(),
        subtitle: SharedString::default(),
        checked,
        on_toggle: None,
        style: StyleRefinement::default(),
    }
}

impl SwitchRow {
    pub fn icon(mut self, icon: impl Into<SharedString>) -> Self {
        self.icon = icon.into();
        self
    }

    pub fn subtitle(mut self, subtitle: impl Into<SharedString>) -> Self {
        self.subtitle = subtitle.into();
        self
    }

    pub fn on_toggle(mut self, f: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(f));
        self
    }
}

/// Sizes and spacing go onto the row, as `SliderRow` does, so a page can make
/// it span its width (`width: parent.width` in QML).
impl Styled for SwitchRow {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for SwitchRow {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let checked = self.checked;
        let mut toggle = switch(child_id(&self.id, "switch"), checked);
        let mut row = list_row(self.id)
            .icon(self.icon)
            .title(self.title)
            .subtitle(self.subtitle)
            .flat(true);
        if let Some(f) = self.on_toggle {
            let g = f.clone();
            toggle = toggle.on_toggle(move |on, window, cx| g(on, window, cx));
            row = row.on_click(move |_, window, cx| f(!checked, window, cx));
        }
        row.style().refine(&self.style);
        row.trailing(toggle)
    }
}

look::debug_by_id!(Switch, SwitchRow);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_knob_sits_three_pixels_from_either_end() {
        assert_eq!(knob_x(false), 3.);
        assert_eq!(knob_x(true) + (HEIGHT - 6.) + 3., WIDTH);
    }
}
