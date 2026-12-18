//! `Region.qml`: draws the area to share over one live monitor. Drag it, and
//! releasing shares it, the way the portal's own picker does. Escape or a
//! right click goes back to the list. The area goes to the portal on its
//! monitor, in logical pixels.

use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Bounds, Context, CursorStyle, FocusHandle, InteractiveElement as _, IntoElement, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement as _, Pixels, Point,
    Render, SharedString, Styled as _, Window, canvas, div, point, px, size,
};
use mochi_ui_kit::{ActiveTheme as _, DaemonExt as _, MochiView, Registry, Value, ViewInit};

use crate::MODULE;

// design: Region.qml's shade is black at 40%
const SHADE: f32 = 0.4;
// design: Region.qml ignores areas under 4 pixels a side
const SMALLEST: f32 = 4.;

/// The area from `start` to `to`, with `to` held inside `room`.
fn area(start: Point<f32>, to: Point<f32>, room: (f32, f32)) -> Bounds<f32> {
    let x = to.x.clamp(0., room.0.max(0.));
    let y = to.y.clamp(0., room.1.max(0.));
    Bounds {
        origin: point(start.x.min(x), start.y.min(y)),
        size: size((x - start.x).abs(), (y - start.y).abs()),
    }
}

/// `share area` arguments for `area` on `screen`, or `None` when it is too
/// small to share.
fn area_args(screen: &str, area: Bounds<f32>) -> Option<[String; 5]> {
    if area.size.width < SMALLEST || area.size.height < SMALLEST {
        return None;
    }
    let round = |value: f32| format!("{}", value.round() as i64);
    Some([
        screen.to_owned(),
        round(area.origin.x),
        round(area.origin.y),
        round(area.size.width),
        round(area.size.height),
    ])
}

pub(crate) struct Region {
    screen: Option<SharedString>,
    focus: FocusHandle,
    start: Point<f32>,
    dragged: Option<Bounds<f32>>,
    /// Where the overlay is in the window, from the last paint.
    bounds: Rc<Cell<Bounds<Pixels>>>,
}

impl Region {
    fn local(&self, position: Point<Pixels>) -> Point<f32> {
        let origin = self.bounds.get().origin;
        point(
            f32::from(position.x - origin.x),
            f32::from(position.y - origin.y),
        )
    }

    fn back(cx: &mut Context<Self>) {
        cx.daemon().command(MODULE, "back", Vec::<String>::new());
    }

    fn pressed(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        match event.button {
            MouseButton::Right => Self::back(cx),
            MouseButton::Left => {
                let at = self.local(event.position);
                self.start = at;
                self.dragged = Some(Bounds {
                    origin: at,
                    size: size(0., 0.),
                });
                cx.notify();
            }
            _ => {}
        }
    }

    fn moved(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.pressed_button != Some(MouseButton::Left) || self.dragged.is_none() {
            return;
        }
        let room = self.bounds.get().size;
        let room = (f32::from(room.width), f32::from(room.height));
        self.dragged = Some(area(self.start, self.local(event.position), room));
        cx.notify();
    }

    fn released(&mut self, event: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(dragged) = self.dragged.take() else {
            return;
        };
        cx.notify();
        if event.button != MouseButton::Left {
            return;
        }
        let Some(screen) = &self.screen else {
            log::warn!("share Region: no output to share an area of");
            return;
        };
        if let Some(args) = area_args(screen, dragged) {
            cx.daemon().command(MODULE, "area", args);
        }
    }

    fn on_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            Self::back(cx);
            cx.stop_propagation();
        }
    }
}

impl MochiView for Region {
    fn new(_value: &Value, init: ViewInit, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            screen: init.output,
            focus: cx.focus_handle(),
            start: point(0., 0.),
            dragged: None,
            bounds: Rc::default(),
        }
    }

    fn set_payload(&mut self, _value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
    }
}

impl Render for Region {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.focus.contains_focused(window, cx) {
            window.focus(&self.focus, cx);
        }
        let t = cx.theme();
        // design: Region.qml's shade is plain black
        let black = gpui::black();
        let shade = |el: gpui::Div| el.absolute().bg(black);
        // The shade around the area being drawn, or over everything before.
        let shades = div()
            .absolute()
            .inset_0()
            .opacity(SHADE)
            .map(|shades| match self.dragged {
                None => shades.child(shade(div()).inset_0()),
                Some(cut) => {
                    let (x, y) = (px(cut.origin.x), px(cut.origin.y));
                    let (w, h) = (px(cut.size.width), px(cut.size.height));
                    shades
                        .child(shade(div()).top_0().left_0().right_0().h(y))
                        .child(shade(div()).top(y + h).left_0().right_0().bottom_0())
                        .child(shade(div()).top(y).left_0().w(x).h(h))
                        .child(shade(div()).top(y).left(x + w).right_0().h(h))
                }
            });
        let bounds = self.bounds.clone();
        div()
            .id("share-region")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .size_full()
            .relative()
            .cursor(CursorStyle::Crosshair)
            .on_mouse_down(MouseButton::Left, cx.listener(Self::pressed))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::pressed))
            .on_mouse_move(cx.listener(Self::moved))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::released))
            .on_mouse_up(MouseButton::Right, cx.listener(Self::released))
            .child(
                canvas(move |at, _, _| bounds.set(at), |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            )
            .child(shades)
            .when_some(self.dragged, |el, cut| {
                el.child(
                    div()
                        .absolute()
                        .left(px(cut.origin.x))
                        .top(px(cut.origin.y))
                        .w(px(cut.size.width))
                        .h(px(cut.size.height))
                        .border_2()
                        .border_color(t.accent),
                )
            })
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Region>(MODULE, "Region");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drag_any_way_makes_an_area_inside_the_screen() {
        let room = (1600., 900.);
        let back = area(point(300., 200.), point(100., 50.), room);
        assert_eq!(back.origin, point(100., 50.));
        assert_eq!(back.size, size(200., 150.));
        let out = area(point(1500., 800.), point(1700., 950.), room);
        assert_eq!(out.size, size(100., 100.));
        let neg = area(point(10., 10.), point(-20., -5.), room);
        assert_eq!(neg.origin, point(0., 0.));
    }

    #[test]
    fn small_areas_are_not_shared() {
        let tiny = area(point(10., 10.), point(13., 40.), (100., 100.));
        assert_eq!(area_args("DP-1", tiny), None);
        let fine = area(point(10.4, 10.6), point(20.5, 40.), (100., 100.));
        assert_eq!(
            area_args("DP-1", fine),
            Some([
                "DP-1".to_owned(),
                "10".into(),
                "11".into(),
                "10".into(),
                "29".into()
            ])
        );
    }
}
