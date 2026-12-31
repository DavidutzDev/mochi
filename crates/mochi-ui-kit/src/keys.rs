//! What a view's own controls need to work from the keyboard: a focus
//! handle kept by id, the ring around what has it, the page scrolling to
//! show it, and the name of a button that is only an icon.

use std::cell::Cell;
use std::rc::Rc;

use crate::small::look;
use crate::switch::switch;
use crate::{ActiveTheme as _, Theme};
use gpui::{
    AnyElement, AnyView, App, AppContext as _, Bounds, Context, Div, ElementId, FocusHandle,
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Render, ScrollHandle,
    SharedString, Stateful, StatefulInteractiveElement as _, Styled as _, Window, canvas, div,
    point, prelude::FluentBuilder as _, px,
};

/// Room left around what the keyboard reached at the page's edge.
const REVEAL_MARGIN: f32 = 24.;

/// The handle that takes the keyboard for `key`, kept across frames.
pub fn focus_of(key: &ElementId, window: &mut Window, cx: &mut App) -> FocusHandle {
    window
        .use_keyed_state(look::child_id(key, "focus"), cx, |_, cx| cx.focus_handle())
        .read(cx)
        .clone()
}

/// The scroll position that shows `bounds` whole inside `body`, when it
/// isn't already.
pub fn scroll_to(body: &ScrollHandle, bounds: Bounds<Pixels>) -> bool {
    let view = body.bounds();
    // How far to move along one axis, from where the view starts and ends.
    let by = |(from, to): (Pixels, Pixels), (start, end): (Pixels, Pixels)| {
        let before = (from + px(REVEAL_MARGIN) - start).max(px(0.));
        let after = (end + px(REVEAL_MARGIN) - to).max(px(0.));
        if before > px(0.) { before } else { -after }
    };
    let x = by((view.left(), view.right()), (bounds.left(), bounds.right()));
    let y = by((view.top(), view.bottom()), (bounds.top(), bounds.bottom()));
    let (offset, max) = (body.offset(), body.max_offset());
    let next = point(
        (offset.x + x).clamp(-max.x, px(0.)),
        (offset.y + y).clamp(-max.y, px(0.)),
    );
    if next == offset {
        return false;
    }
    body.set_offset(next);
    true
}

/// Scrolls `body` so the element this lies over shows whole, once, when
/// `reached`: Tab goes past the edge of the page.
pub fn reveal(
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
pub fn ring(radius: Pixels, outset: f32, t: &Theme) -> impl IntoElement {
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
pub fn pressable(
    element: Stateful<Div>,
    key: impl Into<ElementId>,
    radius: Pixels,
    t: &Theme,
    window: &mut Window,
    cx: &mut App,
    act: impl Fn(&mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    pressed(element, key.into(), radius, None, t, window, cx, act)
}

/// [`pressable`] for what fills a page that scrolls: `body` scrolls to show
/// it when the keyboard reaches it, and its ring is inside it, where the
/// page's edge doesn't cut it.
#[allow(clippy::too_many_arguments)]
pub fn pressable_in(
    element: Stateful<Div>,
    key: impl Into<ElementId>,
    radius: Pixels,
    body: &ScrollHandle,
    t: &Theme,
    window: &mut Window,
    cx: &mut App,
    act: impl Fn(&mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    pressed(element, key.into(), radius, Some(body), t, window, cx, act)
}

#[allow(clippy::too_many_arguments)]
fn pressed(
    element: Stateful<Div>,
    key: ElementId,
    radius: Pixels,
    body: Option<&ScrollHandle>,
    t: &Theme,
    window: &mut Window,
    cx: &mut App,
    act: impl Fn(&mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let focus = focus_of(&key, window, cx);
    let ringed = look::keyboard_focused(&key, &focus, window, cx);
    let shown = body.and_then(|body| reveal(&key, ringed, body, window, cx));
    let outset = if body.is_some() { 0. } else { 2. };
    // A focused element gets a click from Enter and Space too.
    element
        .track_focus(&focus.tab_stop(true))
        .cursor_pointer()
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            act(window, cx);
        })
        .children(shown)
        .when(ringed, |el| el.child(ring(radius, outset, t)))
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
pub fn tip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = text.into();
    move |_, cx| {
        let text = text.clone();
        cx.new(|_| Tip { text }).into()
    }
}

/// A switch the keyboard reaches: Enter and Space flip it.
pub fn switch_stop(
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
