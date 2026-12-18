//! `Frame.qml`: one placed widget. The card behind it, unless it asks for
//! none, and its module's view, which gets the module's state as its
//! payload with the widget's own `settings`, its `instance` id and its
//! `variant` (the look it has) merged in at the top. While arranging,
//! dragging it moves it on the grid, the corner handle resizes it, and the
//! buttons open its settings or remove it. Each change goes to the module,
//! which saves it.
//!
//! A frame is a part of the `Desktop` view, not a view of its own: the
//! desktop holds the frames, routes the pointer to them while a widget
//! moves, and draws them in their layers.

use std::time::Instant;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, BoxShadow, ElementId, Entity, InteractiveElement as _, IntoElement,
    MouseButton, ParentElement as _, StatefulInteractiveElement as _, Styled as _, Window, div,
    point, px,
};
use mochi_ui_kit::button::{Tone, icon_button};
use mochi_ui_kit::edge_light::edge_light;
use mochi_ui_kit::registry::build_view;
use mochi_ui_kit::small::look::Turn;
use mochi_ui_kit::{
    ActiveTheme as _, AnyMochiView, DaemonExt as _, Slot, TransitionExt as _, Value, ViewInit,
    WindowInfo, payload,
};
use serde::Deserialize;
use serde_json::Map;

use crate::MODULE;
use crate::desktop::{Desktop, Grab};
use crate::place::{self, Cells, Guide, Rect};

/// Within this many pixels, an edge or the middle goes to a guide, before
/// the grid.
const REACH: f32 = 6.;

// design: Frame.qml's shadow, corner handle and tool sizes.
const SHADOW_BLUR: f32 = 20.;
const SHADOW_DOWN: f32 = 3.;
const HANDLE: f32 = 18.;
const HANDLE_OUT: f32 = 6.;
const HANDLE_BORDER: f32 = 3.;
const OUTLINE_ALPHA: f32 = 0.35;

/// What the desktop adds to a widget view's payload: its own settings, its
/// id and its look. Views read these with [`Placed::from`].
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Placed {
    pub settings: Map<String, Value>,
    pub instance: String,
    pub variant: String,
}

impl From<&Value> for Placed {
    fn from(value: &Value) -> Self {
        let text = |key: &str| {
            value
                .get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        Self {
            settings: value
                .get("settings")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default(),
            instance: text("instance"),
            variant: text("variant"),
        }
    }
}

impl Placed {
    /// A text setting, or "" when it isn't one.
    pub(crate) fn text(&self, name: &str) -> &str {
        self.settings
            .get(name)
            .and_then(Value::as_str)
            .unwrap_or_default()
    }

    /// A true or false setting, when it is one.
    pub(crate) fn flag(&self, name: &str) -> Option<bool> {
        self.settings.get(name).and_then(Value::as_bool)
    }

    pub(crate) fn get(&self, name: &str) -> Option<&Value> {
        self.settings.get(name)
    }
}

/// A placed widget as the module publishes it in `widgets`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Widget {
    pub id: String,
    pub module: String,
    pub widget: String,
    pub variant: Option<String>,
    pub output: String,
    pub anchor: Option<String>,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub z: f64,
    pub settings: Value,
    /// None while its module isn't running.
    pub view: Option<String>,
    pub frame: Option<bool>,
    pub min: Option<[f32; 2]>,
    pub max: Option<[f32; 2]>,
    pub required: bool,
}

impl Widget {
    pub(crate) fn cells(&self) -> Cells<'_> {
        Cells {
            anchor: self.anchor.as_deref().unwrap_or("top-left"),
            x: self.x,
            y: self.y,
            width: self.width,
            height: self.height,
        }
    }
}

/// The payload a widget's view gets: its module's state, with `settings`,
/// `instance` and `variant` put in at the top.
pub(crate) fn merged(state: Option<&Value>, widget: &Widget) -> Value {
    let mut object = state
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let settings = if widget.settings.is_object() {
        widget.settings.clone()
    } else {
        Value::Object(Map::new())
    };
    object.insert("settings".into(), settings);
    object.insert("instance".into(), Value::String(widget.id.clone()));
    object.insert(
        "variant".into(),
        Value::String(widget.variant.clone().unwrap_or_default()),
    );
    Value::Object(object)
}

pub(crate) struct Frame {
    pub widget: Widget,
    /// The view, with the `module/View` it was built for.
    content: Option<(String, AnyMochiView)>,
    /// The payload it was given last.
    sent: Value,
    /// While dragging or resizing, and until the saved layout comes back.
    pub moving: bool,
    pub live: Rect,
    /// Pointed at, the widget or its buttons.
    pub hovered: bool,
    pub tools_hovered: bool,
    /// Its buttons stay this long after the pointer leaves.
    pub linger_until: Option<Instant>,
}

impl Frame {
    pub(crate) fn new(widget: Widget) -> Self {
        Self {
            widget,
            content: None,
            sent: Value::Null,
            moving: false,
            live: Rect::default(),
            hovered: false,
            tools_hovered: false,
            linger_until: None,
        }
    }

    /// A new copy of the widget from the layout: the module saved a move,
    /// which ends `moving`.
    pub(crate) fn set_widget(&mut self, widget: Widget) {
        if widget != self.widget {
            self.moving = false;
            self.widget = widget;
        }
    }

    /// Builds the view, or hands it the module's new state.
    pub(crate) fn sync_content(
        &mut self,
        output: &str,
        info: &WindowInfo,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(view) = self.widget.view.clone() else {
            self.content = None;
            return;
        };
        let module = self.widget.module.clone();
        let key = format!("{module}/{view}");
        let value = merged(cx.daemon().state(&module), &self.widget);
        match &self.content {
            Some((built, content)) if *built == key => {
                if value != self.sent {
                    content.clone().set_payload(&value, window, cx);
                    self.sent = value;
                }
            }
            _ => {
                let init = ViewInit {
                    module: module.clone().into(),
                    view: view.clone().into(),
                    slot: Slot::Widget,
                    output: Some(output.to_owned().into()),
                    window: info.clone(),
                };
                let built = build_view(&module, &view, &value, init, window, cx);
                self.content = Some((key, built));
                self.sent = value;
            }
        }
    }

    /// A view can step aside, like a card with nothing to show.
    pub(crate) fn hidden(&self, cx: &App) -> bool {
        self.content
            .as_ref()
            .is_some_and(|(_, content)| content.hidden(cx))
    }

    /// A view with a text field that has the focus.
    pub(crate) fn typing(&self, cx: &App) -> bool {
        self.content
            .as_ref()
            .is_some_and(|(_, content)| content.wants_keyboard(cx))
    }

    pub(crate) fn framed(&self, cx: &App) -> bool {
        self.widget.frame.unwrap_or(true) && !self.hidden(cx)
    }

    pub(crate) fn visible(&self, editing: bool, cx: &App) -> bool {
        self.widget.view.is_some() && (!self.hidden(cx) || editing)
    }

    /// Where the layout puts it.
    pub(crate) fn placed(&self, cell: f32, width: f32, height: f32) -> Rect {
        place::rect(&self.widget.cells(), cell, width, height)
    }

    /// Where it is now: following the pointer, or where it's placed.
    pub(crate) fn shown(&self, cell: f32, width: f32, height: f32) -> Rect {
        if self.moving {
            self.live
        } else {
            self.placed(cell, width, height)
        }
    }

    pub(crate) fn begin(&mut self, at: Rect) {
        self.live = at;
        self.moving = true;
    }

    /// Puts the widget's top-left corner near x, y while dragging: on a
    /// guide where one is in reach and the spot can be saved as it is, else
    /// on the grid. Returns the guides to show.
    pub(crate) fn move_to(
        &mut self,
        x: f32,
        y: f32,
        others: &[Rect],
        cell: f32,
        width: f32,
        height: f32,
    ) -> Vec<Guide> {
        let size = [width, height];
        let length = [self.live.width, self.live.height];
        let spot = [x, y];
        // On the grid, where it will be saved, so it doesn't jump when let go.
        let saved = place::saved(
            Rect::new(x, y, self.live.width, self.live.height),
            cell,
            width,
            height,
        );
        let grid = [saved.x, saved.y];
        let mut live = [0., 0.];
        for axis in [0, 1] {
            let at = Rect::new(x, y, self.live.width, self.live.height);
            let shift = place::guide_shift(&at, axis, others, size[axis], REACH, |shift| {
                let moved = spot[axis] + shift;
                if moved < 0. || moved > size[axis] - length[axis] {
                    return false;
                }
                let at = if axis == 0 {
                    Rect::new(moved, y, length[0], length[1])
                } else {
                    Rect::new(x, moved, length[0], length[1])
                };
                place::fits(at, cell, width, height)[axis]
            });
            live[axis] = match shift {
                Some(shift) => spot[axis] + shift,
                None => grid[axis].min(size[axis] - length[axis]).max(0.),
            };
        }
        self.live.x = live[0];
        self.live.y = live[1];
        place::guides(&self.live, others, width, height)
    }

    /// Sizes the widget near w by h pixels while resizing, in whole cells
    /// within its limits: its far edge or middle on a guide in reach, else
    /// the nearest cell. Returns the guides to show.
    pub(crate) fn size_to(
        &mut self,
        w: f32,
        h: f32,
        others: &[Rect],
        cell: f32,
        width: f32,
        height: f32,
    ) -> Vec<Guide> {
        let min = self.widget.min.unwrap_or([2., 2.]);
        let max = self.widget.max.unwrap_or([200., 120.]);
        let start = [self.live.x, self.live.y];
        let size = [width, height];
        let wanted = [w, h];
        let live_rect = self.live;
        let mut live = [0., 0.];
        for axis in [0, 1] {
            let length = place::guide_length(
                start[axis],
                wanted[axis],
                others,
                axis,
                size[axis],
                cell,
                REACH,
                |length| {
                    if length < min[axis] * cell || length > max[axis] * cell {
                        return false;
                    }
                    let at = if axis == 0 {
                        Rect::new(live_rect.x, live_rect.y, length, live_rect.height)
                    } else {
                        Rect::new(live_rect.x, live_rect.y, live_rect.width, length)
                    };
                    place::fits(at, cell, width, height)[axis]
                },
            );
            let cells = place::js_round(wanted[axis] / cell)
                .min(max[axis])
                .max(min[axis]);
            live[axis] = length.unwrap_or(cells * cell);
        }
        self.live.width = live[0];
        self.live.height = live[1];
        place::guides(&self.live, others, width, height)
    }

    /// The commands that save where it is and how big: `move`, and
    /// `resize` when the size changed. The module answers with the new
    /// layout, which ends `moving`.
    pub(crate) fn commit(
        &self,
        output: &str,
        cell: f32,
        width: f32,
        height: f32,
    ) -> Vec<(&'static str, Vec<String>)> {
        let spot = place::place(self.live, cell, width, height);
        let id = self.widget.id.clone();
        let mut commands = vec![(
            "move",
            vec![
                id.clone(),
                output.to_owned(),
                spot.anchor,
                spot.x.to_string(),
                spot.y.to_string(),
            ],
        )];
        let columns = place::js_round(self.live.width / cell);
        let rows = place::js_round(self.live.height / cell);
        if columns != self.widget.width || rows != self.widget.height {
            commands.push((
                "resize",
                vec![id, (columns as i64).to_string(), (rows as i64).to_string()],
            ));
        }
        commands
    }
}

/// How the desktop wants a frame drawn.
pub(crate) struct Look {
    pub index: usize,
    pub rect: Rect,
    /// Slides to a new spot; not while following the pointer.
    pub slide: bool,
    pub editing: bool,
    pub selected: bool,
    pub tools: bool,
    pub grabbed: bool,
}

impl Frame {
    pub(crate) fn element(&self, look: Look, desk: &Entity<Desktop>, cx: &App) -> AnyElement {
        let t = cx.theme();
        let framed = self.framed(cx);
        let id = self.widget.id.clone();
        let rect = look.rect;
        let radius = t.radius_surface;
        let duration = if look.slide {
            t.move_
        } else {
            Default::default()
        };
        let key = |part: &str| ElementId::Name(format!("{part}-{id}").into());

        let card = framed.then(|| {
            let shadow = (t.shadow.a > 0.).then(|| BoxShadow {
                color: t.shadow,
                offset: point(px(0.), px(SHADOW_DOWN)),
                blur_radius: px(SHADOW_BLUR),
                spread_radius: px(0.),
                inset: false,
            });
            div()
                .absolute()
                .inset_0()
                .rounded(radius)
                .bg(t.background)
                .border_1()
                .border_color(t.border)
                .when_some(shadow, |card, shadow| card.shadow(vec![shadow]))
                .child(edge_light(key("light")).radius(radius.into()))
        });
        let content = self.content.as_ref().map(|(_, content)| {
            div()
                .absolute()
                .inset(if framed { t.padding } else { px(0.) })
                .child(content.clone())
        });

        let mut frame = div()
            .absolute()
            .w(px(rect.width))
            .h(px(rect.height))
            .children(card)
            .children(content);

        if look.editing {
            let selected = look.selected;
            let outline = div()
                .absolute()
                .inset_0()
                .rounded(radius)
                .when(selected, |outline| {
                    outline.border_2().border_color(t.accent)
                })
                .when(!selected, |outline| {
                    outline
                        .border_1()
                        .border_color(t.foreground.opacity(OUTLINE_ALPHA))
                });
            // Over the view, which takes no clicks while arranging: a
            // handle to drag.
            let hover = desk.clone();
            let press = desk.clone();
            let which = id.clone();
            let drag = div()
                .id(key("drag"))
                .absolute()
                .inset_0()
                .occlude()
                .when(look.grabbed, |drag| drag.cursor_grabbing())
                .when(!look.grabbed, |drag| drag.cursor_grab())
                .on_hover({
                    let id = id.clone();
                    move |over, _, cx| {
                        let over = *over;
                        hover.update(cx, |desk, cx| desk.hover(&id, over, false, cx));
                    }
                })
                .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                    cx.stop_propagation();
                    let at = event.position;
                    press.update(cx, |desk, cx| {
                        desk.grab(&which, Grab::Move, at, window, cx);
                    });
                });
            // Resizing, from the bottom-right corner, within the widget's
            // limits.
            let resize = desk.clone();
            let which = id.clone();
            let corner = div()
                .id(key("corner"))
                .absolute()
                .right(px(-HANDLE_OUT * 2.))
                .bottom(px(-HANDLE_OUT * 2.))
                .size(px(HANDLE + HANDLE_OUT * 2.))
                .flex()
                .items_center()
                .justify_center()
                .occlude()
                .cursor_nwse_resize()
                .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                    cx.stop_propagation();
                    let at = event.position;
                    resize.update(cx, |desk, cx| {
                        desk.grab(&which, Grab::Resize, at, window, cx);
                    });
                })
                .child(
                    div()
                        .size(px(HANDLE))
                        .rounded(px(HANDLE / 2.))
                        .bg(t.foreground)
                        .border(px(HANDLE_BORDER))
                        .border_color(t.background),
                );
            frame = frame.child(outline).child(drag).child(corner);

            if look.tools {
                frame = frame.child(self.tools(rect.height, desk, cx));
            }
        }

        let _ = look.index;
        frame
            .transition(
                key("spot"),
                point(px(rect.x), px(rect.y)),
                duration,
                t.overshoot(),
                |frame, at| frame.left(at.x).top(at.y),
            )
            .into_any_element()
    }

    /// The buttons over its top-right corner: layers, settings, remove.
    fn tools(&self, height: f32, desk: &Entity<Desktop>, cx: &App) -> AnyElement {
        let t = cx.theme();
        let id = self.widget.id.clone();
        let key = |part: &str| ElementId::Name(format!("{part}-{id}").into());
        let command = |action: &'static str, args: Vec<String>| {
            move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
                cx.daemon().command(MODULE, action, args.clone());
            }
        };
        let hover = desk.clone();
        let select = desk.clone();
        let which = id.clone();
        div()
            .id(key("tools"))
            .absolute()
            .right_0()
            .bottom(px(height) + t.space_small)
            .flex()
            .gap(t.space_tiny)
            .occlude()
            .on_hover({
                let id = id.clone();
                move |over, _, cx| {
                    let over = *over;
                    hover.update(cx, |desk, cx| desk.hover(&id, over, true, cx));
                }
            })
            // Layers: over or under the widgets it overlaps.
            .child(
                icon_button(key("up"), "chevron")
                    .turn(Turn::ThreeQuarters)
                    .size(12.)
                    .tone(Tone::Neutral)
                    .on_click(command("layer", vec![id.clone(), "up".into()])),
            )
            .child(
                icon_button(key("down"), "chevron")
                    .turn(Turn::Quarter)
                    .size(12.)
                    .tone(Tone::Neutral)
                    .on_click(command("layer", vec![id.clone(), "down".into()])),
            )
            .child(
                icon_button(key("edit"), "edit")
                    .size(14.)
                    .tone(Tone::Neutral)
                    .on_click(move |_, _, cx| {
                        select.update(cx, |desk, cx| desk.toggle_selected(&which, cx));
                    }),
            )
            // Not for one it can't do without, like the lock screen's field.
            .when(!self.widget.required, |row| {
                row.child(
                    icon_button(key("trash"), "trash")
                        .size(14.)
                        .tone(Tone::Danger)
                        .on_click(command("remove", vec![id.clone()])),
                )
            })
            .into_any_element()
    }
}

/// A part of the desktop, not a view the daemon names.
pub(crate) fn register(_reg: &mut mochi_ui_kit::Registry) {}

/// Reads a placed widget from the layout's `widgets`.
pub(crate) fn widget(value: &Value) -> Widget {
    payload(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn clock() -> Widget {
        widget(&json!({
            "id": "w1",
            "module": "widgets",
            "widget": "clock",
            "variant": "analog",
            "variantTitle": "Analog",
            "output": "HEADLESS-1",
            "anchor": "top-left",
            "x": 2,
            "y": 2,
            "width": 12,
            "height": 12,
            "z": 0,
            "settings": { "timezone": "", "seconds": true },
            "view": "Analog",
            "frame": true,
            "title": "Clock",
            "icon": "clock",
            "min": [7, 7],
            "max": [30, 30],
            "required": false
        }))
    }

    #[test]
    fn reads_a_placed_widget() {
        let w = clock();
        assert_eq!(w.id, "w1");
        assert_eq!(w.view.as_deref(), Some("Analog"));
        assert_eq!(w.min, Some([7., 7.]));
        assert_eq!(w.cells().anchor, "top-left");
        // A widget whose module isn't running has no view and no limits.
        let w = widget(&json!({ "id": "w2", "view": null, "min": null, "variant": null }));
        assert_eq!(w.view, None);
        assert_eq!(w.min, None);
        assert_eq!(w.cells().anchor, "top-left");
    }

    #[test]
    fn merges_the_state_with_the_widget() {
        let w = clock();
        let state = json!({ "zones": { "Asia/Tokyo": 32400 }, "grid": 16 });
        let value = merged(Some(&state), &w);
        assert_eq!(value["zones"]["Asia/Tokyo"], json!(32400));
        assert_eq!(value["instance"], json!("w1"));
        assert_eq!(value["variant"], json!("analog"));
        assert_eq!(value["settings"]["seconds"], json!(true));
        let placed = Placed::from(&value);
        assert_eq!(placed.flag("seconds"), Some(true));
        assert_eq!(placed.variant, "analog");
        // No state yet: only what the desktop adds.
        let value = merged(None, &w);
        assert_eq!(value.as_object().map(|o| o.len()), Some(3));
    }

    #[test]
    fn moving_snaps_to_the_grid_and_guides() {
        let mut frame = Frame::new(clock());
        // 192 by 192 at 32, 32 on a 1600 by 900 screen.
        let placed = frame.placed(16., 1600., 900.);
        assert_eq!(placed, Rect::new(32., 32., 192., 192.));
        frame.begin(placed);
        // Dragged 37 px right: on the grid at 64, no guides.
        let guides = frame.move_to(69., 32., &[], 16., 1600., 900.);
        assert_eq!((frame.live.x, frame.live.y), (64., 32.));
        assert!(guides.is_empty());
        // Near another widget's left edge at 304: on it, with a guide.
        let other = Rect::new(304., 400., 100., 100.);
        let guides = frame.move_to(301., 32., &[other], 16., 1600., 900.);
        assert_eq!(frame.live.x, 304.);
        assert_eq!(
            guides.first().map(|guide| (guide.x, guide.axis)),
            Some((304., 0))
        );
        // Never off the screen.
        frame.move_to(-50., 2000., &[], 16., 1600., 900.);
        assert_eq!((frame.live.x, frame.live.y), (0., 900. - 192.));
    }

    #[test]
    fn resizing_keeps_the_limits() {
        let mut frame = Frame::new(clock());
        frame.begin(frame.placed(16., 1600., 900.));
        frame.size_to(1000., 50., &[], 16., 1600., 900.);
        // At most 30 cells, at least 7.
        assert_eq!((frame.live.width, frame.live.height), (480., 112.));
        frame.size_to(250., 250., &[], 16., 1600., 900.);
        assert_eq!((frame.live.width, frame.live.height), (256., 256.));
    }

    #[test]
    fn commit_sends_move_and_resize() {
        let mut frame = Frame::new(clock());
        frame.begin(frame.placed(16., 1600., 900.));
        let commands = frame.commit("HEADLESS-1", 16., 1600., 900.);
        assert_eq!(
            commands,
            vec![(
                "move",
                vec![
                    "w1".to_owned(),
                    "HEADLESS-1".into(),
                    "top-left".into(),
                    "2".into(),
                    "2".into()
                ]
            )]
        );
        frame.live = Rect::new(1400., 700., 160., 160.);
        let commands = frame.commit("HEADLESS-1", 16., 1600., 900.);
        assert_eq!(commands[0].1[2], "bottom-right");
        assert_eq!(commands[0].1[3], "-2");
        assert_eq!(
            commands[1],
            ("resize", vec!["w1".to_owned(), "10".into(), "10".into()])
        );
    }
}
