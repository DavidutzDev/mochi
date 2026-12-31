//! What the settings' own controls need to work from the keyboard: a focus
//! handle kept by id, the ring around what has it, and the page scrolling
//! to show it.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyElement, AnyView, App, AppContext as _, Bounds, Context, Div, ElementId, FocusHandle,
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Render, ScrollHandle,
    SharedString, Stateful, StatefulInteractiveElement as _, Styled as _, Window, canvas, div,
    point, prelude::FluentBuilder as _, px,
};
use mochi_ui_kit::small::look;
use mochi_ui_kit::switch::switch;
use mochi_ui_kit::{ActiveTheme as _, Theme};

/// Room left around what the keyboard reached at the page's edge.
const REVEAL_MARGIN: f32 = 24.;

/// The handle that takes the keyboard for `key`, kept across frames.
pub(crate) fn focus_of(key: &ElementId, window: &mut Window, cx: &mut App) -> FocusHandle {
    window
        .use_keyed_state(look::child_id(key, "focus"), cx, |_, cx| cx.focus_handle())
        .read(cx)
        .clone()
}

/// The scroll position that shows `bounds` whole inside `body`, when it
/// isn't already.
pub(crate) fn scroll_to(body: &ScrollHandle, bounds: Bounds<Pixels>) -> bool {
    let view = body.bounds();
    let over = (view.top() + px(REVEAL_MARGIN) - bounds.top()).max(px(0.));
    let under = (bounds.bottom() + px(REVEAL_MARGIN) - view.bottom()).max(px(0.));
    let by = if over > px(0.) { over } else { -under };
    if by == px(0.) {
        return false;
    }
    let offset = body.offset();
    let y = (offset.y + by).clamp(-body.max_offset().y, px(0.));
    body.set_offset(point(offset.x, y));
    true
}

/// Scrolls `body` so the element this lies over shows whole, once, when
/// `reached`: Tab goes past the edge of the page.
pub(crate) fn reveal(
    key: &ElementId,
    reached: bool,
    body: &ScrollHandle,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let shown = window
        .use_keyed_state(look::child_id(key, "shown"), cx, |_, _| {
            Rc::new(Cell::new(false))
        })
        .read(cx)
        .clone();
    if !reached {
        shown.set(false);
        return None;
    }
    if shown.get() {
        return None;
    }
    let body = body.clone();
    Some(
        canvas(
            move |bounds, window, _| {
                shown.set(true);
                if scroll_to(&body, bounds) {
                    window.request_animation_frame();
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .size_full()
        .into_any_element(),
    )
}

/// The ring around what the keyboard is on, `outset` pixels outside it.
pub(crate) fn ring(radius: Pixels, outset: f32, t: &Theme) -> impl IntoElement {
    div()
        .absolute()
        .top(px(-outset))
        .left(px(-outset))
        .right(px(-outset))
        .bottom(px(-outset))
        .rounded(radius + px(outset))
        .border_2()
        .border_color(t.accent)
}

/// `element` as a button: a click, Enter and Space all run `act`, and Tab
/// reaches it.
pub(crate) fn pressable(
    element: Stateful<Div>,
    key: impl Into<ElementId>,
    radius: Pixels,
    t: &Theme,
    window: &mut Window,
    cx: &mut App,
    act: impl Fn(&mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let key = key.into();
    let focus = focus_of(&key, window, cx);
    let ringed = look::keyboard_focused(&key, &focus, window, cx);
    // A focused element gets a click from Enter and Space too.
    element
        .track_focus(&focus.tab_stop(true))
        .cursor_pointer()
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            act(window, cx);
        })
        .when(ringed, |el| el.child(ring(radius, 2., t)))
}

/// A short text by the pointer.
struct Tip {
    text: SharedString,
}

impl Render for Tip {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        t.text(self.text.clone())
            .px(t.space_small)
            .py(t.space_tiny)
            .rounded(t.radius_control)
            .bg(t.raised)
            .border_1()
            .border_color(t.highlight)
            .text_size(t.text_caption)
    }
}

/// What `tooltip` shows: `text`, for a button that is only an icon.
pub(crate) fn tip(
    text: impl Into<SharedString>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = text.into();
    move |_, cx| {
        let text = text.clone();
        cx.new(|_| Tip { text }).into()
    }
}

/// A switch the keyboard reaches: Enter and Space flip it.
pub(crate) fn switch_stop(
    id: impl Into<SharedString>,
    on: bool,
    disabled: bool,
    t: &Theme,
    window: &mut Window,
    cx: &mut App,
    act: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    /// The kit's switch is this round.
    const RADIUS: f32 = 13.;
    let id: SharedString = id.into();
    let shown = switch(SharedString::from(format!("{id}-switch")), on).disabled(disabled);
    let stop = div().id(id.clone()).relative().flex_none().child(shown);
    if disabled {
        return stop.into_any_element();
    }
    pressable(stop, id, px(RADIUS), t, window, cx, act).into_any_element()
}
