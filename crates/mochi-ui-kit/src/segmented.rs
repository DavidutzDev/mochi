//! Segmented (`Segmented.qml`).

use std::rc::Rc;

use gpui::{
    AbsoluteLength, App, DefiniteLength, ElementId, InteractiveElement, IntoElement, KeyDownEvent,
    Length, ParentElement, Refineable, RenderOnce, SharedString, StatefulInteractiveElement,
    StyleRefinement, Styled, Window, div, prelude::FluentBuilder, px, relative,
};

use crate::small::look::{self, Look, Turn, child_id, symbol, tween};

// design: Segmented.qml's implicitHeight
const HEIGHT: f32 = 44.;

/// The height `style` fixes in pixels, if it does.
fn fixed_height(style: &StyleRefinement) -> Option<f32> {
    match style.size.height? {
        Length::Definite(DefiniteLength::Absolute(AbsoluteLength::Pixels(height))) => {
            Some(f32::from(height))
        }
        _ => None,
    }
}

/// One of a segmented control's choices.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(default)]
pub struct SegmentOption {
    pub value: String,
    pub label: String,
    pub icon: String,
}

impl SegmentOption {
    pub fn new(value: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
            icon: String::new(),
        }
    }

    pub fn icon(mut self, icon: impl Into<String>) -> Self {
        self.icon = icon.into();
        self
    }
}

/// One choice out of a few, side by side; the current one is a pill that
/// slides to the next. With `keyboard`, Tab reaches it and Left and Right
/// pick the choice beside. `Segmented.qml`.
#[derive(IntoElement)]
pub struct Segmented {
    id: ElementId,
    options: Vec<SegmentOption>,
    current: String,
    keyboard: bool,
    on_pick: Option<crate::button::OnText>,
    style: StyleRefinement,
}

pub fn segmented(
    id: impl Into<ElementId>,
    options: Vec<SegmentOption>,
    current: impl Into<String>,
) -> Segmented {
    Segmented {
        id: id.into(),
        options,
        current: current.into(),
        keyboard: false,
        on_pick: None,
        style: StyleRefinement::default(),
    }
}

impl Segmented {
    pub fn keyboard(mut self, keyboard: bool) -> Self {
        self.keyboard = keyboard;
        self
    }

    pub fn on_pick(mut self, f: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self {
        self.on_pick = Some(Rc::new(f));
        self
    }
}

impl Styled for Segmented {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// The index `by` away from `index`, if there is one.
fn step(index: Option<usize>, by: isize, count: usize) -> Option<usize> {
    let next = index? as isize + by;
    (next >= 0 && (next as usize) < count).then_some(next as usize)
}

impl RenderOnce for Segmented {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = Look::get(cx);
        let count = self.options.len().max(1);
        let index = self
            .options
            .iter()
            .position(|option| option.value == self.current);
        let at = tween(
            child_id(&self.id, "pill"),
            index.unwrap_or(0) as f32,
            t.move_,
            t.overshoot(),
            window,
            cx,
        );
        let focus = window
            .use_keyed_state(child_id(&self.id, "focus"), cx, |_, cx| cx.focus_handle())
            .read(cx)
            .clone();
        let focused = self.keyboard && look::keyboard_focused(&self.id, &focus, window, cx);
        // Segmented.qml's radii are `height / 2`, so they follow a height the
        // owner sets with `.h(px(..))`.
        let height = fixed_height(&self.style).unwrap_or(HEIGHT);
        let inset = 4.; // design: the pill's gap to the edge
        let inner = height - 2. * inset;

        let choices = self.options.iter().enumerate().map(|(i, option)| {
            let selected = Some(i) == index;
            let value = option.value.clone();
            let on_pick = self.on_pick.clone();
            div()
                .id(ElementId::NamedChild(
                    std::sync::Arc::new(child_id(&self.id, "choice")),
                    SharedString::from(option.value.clone()),
                ))
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .gap(px(t.space_small))
                .h_full()
                .cursor_pointer()
                .when(!option.icon.is_empty(), |d| {
                    d.child(symbol(
                        &option.icon,
                        17., // design: Segmented.qml's icon size
                        if selected { t.background } else { t.muted },
                        Turn::None,
                        &t,
                    ))
                })
                .when(!option.label.is_empty(), |d| {
                    d.child(
                        div()
                            .font_family(t.font_family.clone())
                            .line_height(relative(look::LINE_HEIGHT))
                            .text_size(px(t.text_body))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(if selected { t.background } else { t.foreground })
                            .whitespace_nowrap()
                            .child(SharedString::from(option.label.clone())),
                    )
                })
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    if let Some(f) = &on_pick {
                        f(&value, window, cx);
                    }
                })
        });

        let track = div()
            .absolute()
            .top(px(inset))
            .bottom(px(inset))
            .left(px(inset))
            .right(px(inset))
            .when(index.is_some(), |d| {
                d.child(
                    div()
                        .absolute()
                        .top_0()
                        .h_full()
                        .left(relative(at / count as f32))
                        .w(relative(1. / count as f32))
                        .rounded(px(inner / 2.))
                        .bg(t.foreground),
                )
            })
            .child(div().absolute().size_full().flex().children(choices));

        let options: Vec<String> = self.options.iter().map(|o| o.value.clone()).collect();
        let on_pick = self.on_pick;
        let keyboard = self.keyboard;
        let mut root = div()
            .id(self.id.clone())
            .relative()
            .w(px(360.)) // design: Segmented.qml's implicitWidth
            .h(px(height))
            .rounded(px(height / 2.))
            .bg(t.surface)
            .when(keyboard, |d| {
                d.track_focus(&focus.clone().tab_stop(true)).on_key_down(
                    move |event: &KeyDownEvent, window, cx| {
                        let by = match event.keystroke.key.as_str() {
                            "left" => -1,
                            "right" => 1,
                            _ => return,
                        };
                        if let Some(next) = step(index, by, options.len()) {
                            cx.stop_propagation();
                            if let Some(f) = &on_pick {
                                f(&options[next], window, cx);
                            }
                        }
                    },
                )
            })
            .when(focused, |d| {
                d.child(
                    div()
                        .absolute()
                        .top(px(-3.))
                        .left(px(-3.))
                        .right(px(-3.))
                        .bottom(px(-3.))
                        .rounded(px(height / 2. + 3.))
                        .border_2()
                        .border_color(t.accent),
                )
            })
            .child(track);
        root.style().refine(&self.style);
        root
    }
}

look::debug_by_id!(Segmented);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_radii_follow_a_fixed_height() {
        let mut style = StyleRefinement::default();
        assert_eq!(fixed_height(&style), None);
        style.size.height = Some(px(52.).into());
        assert_eq!(fixed_height(&style), Some(52.));
        style.size.height = Some(relative(1.).into());
        assert_eq!(fixed_height(&style), None);
    }

    #[test]
    fn steps_stop_at_the_ends() {
        assert_eq!(step(Some(0), -1, 3), None);
        assert_eq!(step(Some(0), 1, 3), Some(1));
        assert_eq!(step(Some(2), 1, 3), None);
        assert_eq!(step(None, 1, 3), None);
    }

    #[test]
    fn options_read_from_payloads() {
        let options: Vec<SegmentOption> =
            serde_json::from_str(r#"[{"value":"a","label":"A"},{"value":"b","icon":"wifi"}]"#)
                .unwrap_or_default();
        assert_eq!(options[0], SegmentOption::new("a", "A"));
        assert_eq!(options[1].icon, "wifi");
    }
}
