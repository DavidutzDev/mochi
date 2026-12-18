//! `Desktop.qml`: one monitor's widgets, in the desktop layer the shell
//! makes for each monitor. While arranging on this monitor, it dims the
//! screen, shows the grid and the drawer, and every widget can be moved,
//! resized and set up. Escape closes the drawer, then stops arranging.
//!
//! The drawer and a widget's settings are the `Drawer` and `Settings`
//! views (U19), built through the registry while arranging. They reach
//! this view through [`desk`] for what QML read off `desktop`: the
//! selected widget, the grid, the size, a frame's place, the room the
//! drawer covers.
//!
//! QML told the window which boxes take clicks and get blur (`shapes`,
//! `framed`) and whether a widget wants the keyboard. The view trait has
//! only `wants_keyboard`, so outside arranging the desktop takes no clicks
//! yet (requests/W0-E.md 2, requests/U18.md).

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder as _;
use gpui::{
    App, Bounds, Context, Entity, FocusHandle, Global, Hsla, InteractiveElement as _, IntoElement,
    KeyDownEvent, MouseButton, MouseMoveEvent, MouseUpEvent, ObjectFit, ParentElement as _, Pixels,
    Point, Render, SharedString, Styled as _, StyledImage as _, Task, WeakEntity, Window, black,
    canvas, div, fill, img, point, px, size, white,
};
use mochi_ui_kit::registry::build_view;
use mochi_ui_kit::theme::{Anchor, Area};
use mochi_ui_kit::{
    ActiveTheme as _, AnyMochiView, Daemon, DaemonExt as _, MochiView, Registry, Slot,
    TransitionExt as _, Value, ViewInit, WindowInfo, ease,
};
use serde_json::json;

use crate::MODULE;
use crate::frame::{self, Frame, Look};
use crate::place::{self, Guide, Rect};

// design: Desktop.qml's numbers.
/// The island's strip is this wide, and this much taller than the island.
const HOLE_WIDTH: f32 = 480.;
const HOLE_EXTRA: f32 = 6.;
const DIM: f32 = 0.45;
const GRID_ALPHA: f32 = 0.18;
const DOT: f32 = 2.;
/// A frame's buttons stay this long after the pointer leaves.
const LINGER: Duration = Duration::from_millis(500);

/// What is being dragged: the widget, or its corner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Grab {
    Move,
    Resize,
}

struct Drag {
    id: String,
    grab: Grab,
    /// The pointer where it was pressed.
    start: Point<Pixels>,
    /// The widget where it was placed then.
    from: Rect,
}

/// The layout fields the desktop reads, from the module's state.
#[derive(Debug, Default, PartialEq)]
struct Layout {
    cell: f32,
    editing: bool,
    lock_screen: bool,
    drawer: bool,
    selected: String,
    widgets: Vec<frame::Widget>,
}

impl Layout {
    fn read(state: Option<&Value>, output: &str) -> Self {
        let Some(state) = state else {
            return Self {
                cell: 16.,
                ..Self::default()
            };
        };
        let text = |key: &str| state.get(key).and_then(Value::as_str);
        let flag = |key: &str| state.get(key).and_then(Value::as_bool).unwrap_or(false);
        let editing = flag("editing") && text("output") == Some(output);
        let widgets = state
            .get("widgets")
            .and_then(Value::as_array)
            .map(|all| {
                all.iter()
                    .map(frame::widget)
                    // Widgets whose module isn't running have no view, and
                    // wait.
                    .filter(|widget| widget.output == output && widget.view.is_some())
                    .collect()
            })
            .unwrap_or_default();
        Self {
            cell: state
                .get("grid")
                .and_then(Value::as_f64)
                .map_or(16., |grid| grid as f32)
                .max(1.),
            editing,
            // Arranging the lock screen's widgets, not the desktop's: shown
            // over what the lock screen has behind them.
            lock_screen: editing && text("target").unwrap_or("desktop") == "lock",
            drawer: flag("drawer"),
            selected: text("selected").unwrap_or_default().to_owned(),
            widgets,
        }
    }
}

pub(crate) struct Desktop {
    output: SharedString,
    info: WindowInfo,
    this: WeakEntity<Desktop>,
    layout: Layout,
    frames: Vec<(String, Frame)>,
    /// Modules whose state the frames' views get.
    watched: HashSet<String>,
    /// The widget whose settings are open.
    selected: String,
    /// The alignment guides of the widget being moved or resized.
    guides: Vec<Guide>,
    drag: Option<Drag>,
    size: (f32, f32),
    /// What the drawer covers at the left and the right, from the drawer.
    covered: (f32, f32),
    report: Option<Vec<String>>,
    drawer: Option<AnyMochiView>,
    settings: Option<(String, AnyMochiView)>,
    typing: bool,
    focus: FocusHandle,
    _linger: Option<Task<()>>,
}

/// Every monitor's desktop, by output, for the drawer and the settings.
#[derive(Default)]
struct Desks(HashMap<String, WeakEntity<Desktop>>);

impl Global for Desks {}

/// The desktop on `output`, while it is there. The drawer and the settings
/// call its `pub(crate)` methods as QML's `desktop.*`.
#[allow(dead_code)]
pub(crate) fn desk(output: &str, cx: &App) -> Option<Entity<Desktop>> {
    cx.try_global::<Desks>()?.0.get(output)?.upgrade()
}

/// The island's strip, which this layer covers while arranging: a click
/// there opens the drawer the island's notice talks about. Hyprland sends
/// the pointer only to the surface holding the keyboard, so the island
/// never hears it.
fn hole(width: f32, height: f32, margin: f32, idle: f32, area: Area, anchor: Anchor) -> Rect {
    let h = margin + idle + HOLE_EXTRA;
    let x = match area {
        Area::Left => 0.,
        Area::Right => width - HOLE_WIDTH,
        Area::CenterLeft => width / 2. - HOLE_WIDTH,
        Area::CenterRight => width / 2.,
        Area::Center => (width - HOLE_WIDTH) / 2.,
    };
    let y = if anchor == Anchor::Bottom {
        height - h
    } else {
        0.
    };
    Rect::new(x, y, HOLE_WIDTH, h)
}

/// What `screen` tells the module: the monitor's size, what the drawer
/// covers at each side, and the island's strip at the top or bottom, as
/// whole numbers.
fn report(
    output: &str,
    size: (f32, f32),
    covered: (f32, f32),
    hole: Rect,
    bottom: bool,
) -> Vec<String> {
    let (top, under) = if bottom {
        (0., hole.height)
    } else {
        (hole.height, 0.)
    };
    let mut all = vec![output.to_owned()];
    all.extend(
        [size.0, size.1, covered.0, covered.1, top, under]
            .iter()
            .map(|value| (place::js_round(*value) as i64).to_string()),
    );
    all
}

// The drawer and the settings (U19) call the accessors through [`desk`].
#[allow(dead_code)]
impl Desktop {
    /// Whether this monitor's widgets are being arranged.
    pub(crate) fn editing(&self) -> bool {
        self.layout.editing
    }

    pub(crate) fn lock_screen(&self) -> bool {
        self.layout.lock_screen
    }

    pub(crate) fn output(&self) -> &str {
        &self.output
    }

    /// The grid's cell, in pixels.
    pub(crate) fn cell(&self) -> f32 {
        self.layout.cell
    }

    /// The monitor's size.
    pub(crate) fn size(&self) -> (f32, f32) {
        self.size
    }

    /// The widget whose settings are open, or "".
    pub(crate) fn selected(&self) -> &str {
        &self.selected
    }

    pub(crate) fn select(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.selected != id {
            self.selected = id.to_owned();
            cx.notify();
        }
    }

    pub(crate) fn toggle_selected(&mut self, id: &str, cx: &mut Context<Self>) {
        let next = if self.selected == id { "" } else { id };
        self.select(next, cx);
    }

    /// Where a widget is drawn now, while it moves too.
    pub(crate) fn frame_rect(&self, id: &str) -> Option<Rect> {
        let (width, height) = self.size;
        self.frames
            .iter()
            .find(|(key, _)| key == id)
            .map(|(_, frame)| frame.shown(self.layout.cell, width, height))
    }

    /// What the drawer covers at the left and the right, for placing new
    /// widgets clear of it.
    pub(crate) fn set_covered(&mut self, left: f32, right: f32, cx: &mut Context<Self>) {
        if self.covered != (left, right) {
            self.covered = (left, right);
            cx.notify();
        }
    }

    /// Gives the keyboard back to the desktop, for Escape.
    pub(crate) fn take_keys(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus, cx);
    }

    /// Where the other visible widgets are, for lining one up with them.
    fn others(&self, id: &str, cx: &App) -> Vec<Rect> {
        let (width, height) = self.size;
        self.frames
            .iter()
            .filter(|(key, frame)| key != id && frame.visible(self.layout.editing, cx))
            .map(|(_, frame)| frame.placed(self.layout.cell, width, height))
            .collect()
    }

    pub(crate) fn hover(&mut self, id: &str, over: bool, tools: bool, cx: &mut Context<Self>) {
        let Some((_, frame)) = self.frames.iter_mut().find(|(key, _)| key == id) else {
            return;
        };
        let was = frame.hovered || frame.tools_hovered;
        if tools {
            frame.tools_hovered = over;
        } else {
            frame.hovered = over;
        }
        let pointed = frame.hovered || frame.tools_hovered;
        if was && !pointed {
            // It stays a moment, so the pointer can cross the gap from the
            // widget to the buttons.
            frame.linger_until = Some(Instant::now() + LINGER);
            self._linger = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(LINGER).await;
                this.update(cx, |_, cx| cx.notify()).ok();
            }));
        }
        if was != pointed {
            cx.notify();
        }
    }

    /// The pointer went down on a widget or its corner.
    pub(crate) fn grab(
        &mut self,
        id: &str,
        grab: Grab,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (width, height) = self.size;
        let cell = self.layout.cell;
        let Some((_, frame)) = self.frames.iter_mut().find(|(key, _)| key == id) else {
            return;
        };
        let from = frame.placed(cell, width, height);
        frame.begin(frame.shown(cell, width, height));
        self.drag = Some(Drag {
            id: id.to_owned(),
            grab,
            start: at,
            from,
        });
        self.take_keys(window, cx);
        cx.notify();
    }

    fn dragged(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(drag) = &self.drag else {
            return;
        };
        let (id, grab, from) = (drag.id.clone(), drag.grab, drag.from);
        let dx = f32::from(at.x - drag.start.x);
        let dy = f32::from(at.y - drag.start.y);
        let others = self.others(&id, cx);
        let (width, height) = self.size;
        let cell = self.layout.cell;
        let Some((_, frame)) = self.frames.iter_mut().find(|(key, _)| *key == id) else {
            return;
        };
        self.guides = match grab {
            Grab::Move => frame.move_to(from.x + dx, from.y + dy, &others, cell, width, height),
            Grab::Resize => frame.size_to(
                from.width + dx,
                from.height + dy,
                &others,
                cell,
                width,
                height,
            ),
        };
        cx.notify();
    }

    fn released(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.take() else {
            return;
        };
        self.guides.clear();
        let (width, height) = self.size;
        let cell = self.layout.cell;
        let Some((_, frame)) = self.frames.iter_mut().find(|(key, _)| *key == drag.id) else {
            return;
        };
        if drag.grab == Grab::Move && frame.live.x == drag.from.x && frame.live.y == drag.from.y {
            // A click: open its settings.
            frame.moving = false;
            self.toggle_selected(&drag.id, cx);
            cx.notify();
            return;
        }
        for (action, args) in frame.commit(&self.output, cell, width, height) {
            cx.daemon().command(MODULE, action, args);
        }
        cx.notify();
    }

    /// Escape closes the drawer, and then stops arranging.
    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key != "escape" || !self.layout.editing {
            return;
        }
        if self.layout.drawer {
            cx.daemon().command(MODULE, "drawer", ["off"]);
        } else {
            cx.daemon().command(MODULE, "edit", ["off"]);
        }
    }

    /// Keeps the frames in line with the layout, and their views fed.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let keys: Vec<String> = self
            .layout
            .widgets
            .iter()
            .map(|widget| widget.id.clone())
            .collect();
        let widgets: HashMap<&str, &frame::Widget> = self
            .layout
            .widgets
            .iter()
            .map(|widget| (widget.id.as_str(), widget))
            .collect();
        place::sync(&mut self.frames, &keys, |key| {
            Frame::new(widgets.get(key).map(|w| (*w).clone()).unwrap_or_default())
        });
        let mut modules = Vec::new();
        for (key, frame) in &mut self.frames {
            if let Some(widget) = widgets.get(key.as_str()) {
                frame.set_widget((*widget).clone());
            }
            if !self.watched.contains(&frame.widget.module) {
                modules.push(frame.widget.module.clone());
            }
        }
        for module in modules {
            Daemon::watch_state(&module, cx);
            self.watched.insert(module);
        }
        let output = self.output.clone();
        let info = self.info.clone();
        for (_, frame) in &mut self.frames {
            frame.sync_content(&output, &info, window, cx);
        }
        // A drag whose widget went away ends.
        if let Some(drag) = &self.drag
            && !self.frames.iter().any(|(key, _)| *key == drag.id)
        {
            self.drag = None;
            self.guides.clear();
        }
    }

    /// The drawer while arranging, and the settings once a widget is
    /// selected, through the registry.
    fn sync_hosted(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.layout.editing {
            self.drawer = None;
            self.settings = None;
            return;
        }
        let init = |view: &str| ViewInit {
            module: MODULE.into(),
            view: view.to_owned().into(),
            slot: Slot::Embedded,
            output: Some(self.output.clone()),
            window: self.info.clone(),
        };
        if self.drawer.is_none() {
            let value = json!({ "output": self.output.as_ref() });
            self.drawer = Some(build_view(
                MODULE,
                "Drawer",
                &value,
                init("Drawer"),
                window,
                cx,
            ));
        }
        let value = json!({ "output": self.output.as_ref(), "id": self.selected });
        let selected = self.selected.clone();
        match self.settings.as_mut() {
            Some((id, view)) => {
                if *id != selected {
                    view.clone().set_payload(&value, window, cx);
                    *id = selected;
                }
            }
            None => {
                let view = build_view(MODULE, "Settings", &value, init("Settings"), window, cx);
                self.settings = Some((self.selected.clone(), view));
            }
        }
    }
}

impl MochiView for Desktop {
    fn new(value: &Value, init: ViewInit, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        Daemon::watch_session(cx);
        Daemon::watch_state(MODULE, cx);
        Daemon::watch_state("lock", cx);
        let output: SharedString = value
            .get("output")
            .and_then(Value::as_str)
            .map(|output| output.to_owned().into())
            .or(init.output.clone())
            .unwrap_or_default();
        let this = cx.entity().downgrade();
        cx.default_global::<Desks>()
            .0
            .insert(output.to_string(), this.clone());
        cx.on_release(|desktop: &mut Desktop, cx| {
            if let Some(desks) = cx.try_global::<Desks>()
                && desks
                    .0
                    .get(desktop.output.as_ref())
                    .is_some_and(|weak| weak.upgrade().is_none())
            {
                cx.global_mut::<Desks>().0.remove(desktop.output.as_ref());
            }
        })
        .detach();
        Self {
            output,
            info: init.window,
            this,
            layout: Layout::default(),
            frames: Vec::new(),
            watched: HashSet::new(),
            selected: String::new(),
            guides: Vec::new(),
            drag: None,
            size: (0., 0.),
            covered: (0., 0.),
            report: None,
            drawer: None,
            settings: None,
            typing: false,
            focus: cx.focus_handle(),
            _linger: None,
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(output) = value.get("output").and_then(Value::as_str)
            && output != self.output.as_ref()
        {
            self.output = output.to_owned().into();
            cx.default_global::<Desks>()
                .0
                .insert(output.to_owned(), self.this.clone());
        }
        cx.notify();
    }

    fn wants_keyboard(&self) -> bool {
        self.typing
    }
}

/// The grid widgets snap to, as faint dots every two cells.
fn grid(step: f32, color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let width = f32::from(bounds.size.width);
            let height = f32::from(bounds.size.height);
            if step < 2. {
                return;
            }
            let mut x = step;
            while x < width {
                let mut y = step;
                while y < height {
                    let at = point(
                        bounds.origin.x + px(x - DOT / 2.),
                        bounds.origin.y + px(y - DOT / 2.),
                    );
                    window.paint_quad(fill(Bounds::new(at, size(px(DOT), px(DOT))), color));
                    y += step;
                }
                x += step;
            }
        },
    )
    .absolute()
    .inset_0()
}

impl Render for Desktop {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let viewport = window.viewport_size();
        self.size = (viewport.width.into(), viewport.height.into());
        let layout = Layout::read(cx.daemon().state(MODULE), &self.output);
        let started = layout.editing && !self.layout.editing;
        let stopped = !layout.editing && self.layout.editing;
        self.layout = layout;
        if stopped {
            self.selected.clear();
            self.drag = None;
            self.guides.clear();
        }
        if started {
            // A widget just sent here from another monitor keeps its
            // settings open.
            self.selected = self.layout.selected.clone();
            window.focus(&self.focus, cx);
        }
        self.sync(window, cx);
        self.sync_hosted(window, cx);
        self.typing = self.frames.iter().any(|(_, frame)| frame.typing(cx));

        let t = cx.theme();
        let (width, height) = self.size;
        let hole = hole(
            width,
            height,
            t.margin.into(),
            t.idle_height.into(),
            t.island_area,
            t.anchor,
        );
        let ready = cx.daemon().ready();
        if ready && !self.output.is_empty() && width > 0. {
            let next = report(
                &self.output,
                self.size,
                self.covered,
                hole,
                t.anchor == Anchor::Bottom,
            );
            if self.report.as_ref() != Some(&next) {
                cx.daemon().command(MODULE, "screen", next.clone());
                self.report = Some(next);
            }
        }

        let editing = self.layout.editing;
        let cell = self.layout.cell;
        let entity = cx.entity();
        let now = Instant::now();

        // The lock screen's background, while arranging it. Only while it
        // shows: it's the whole wallpaper, on every monitor.
        let background = self.layout.lock_screen.then(|| {
            let path = cx
                .daemon()
                .state("lock")
                .and_then(|lock| lock.get("background"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            div()
                .absolute()
                .inset_0()
                .bg(t.background)
                .when(!path.is_empty(), |el| {
                    el.child(
                        img(std::path::PathBuf::from(path))
                            .size_full()
                            .object_fit(ObjectFit::Cover),
                    )
                })
        });
        let dim = div().absolute().inset_0().transition(
            "dim",
            if editing { DIM } else { 0. },
            t.move_,
            ease::out_cubic,
            |el, opacity| el.when(opacity > 0., |el| el.bg(black().opacity(opacity))),
        );

        // Their layers order them among themselves; the one moving or
        // with its settings open goes over everything.
        let mut order: Vec<usize> = (0..self.frames.len()).collect();
        let top = |frame: &Frame| {
            frame.moving || (!self.selected.is_empty() && self.selected == frame.widget.id)
        };
        order.sort_by(|a, b| {
            let (a, b) = (&self.frames[*a].1, &self.frames[*b].1);
            let za = if top(a) { f64::MAX } else { a.widget.z };
            let zb = if top(b) { f64::MAX } else { b.widget.z };
            za.total_cmp(&zb)
        });
        let grabbed = self.drag.as_ref().map(|drag| drag.id.clone());
        let mut frames = Vec::new();
        for index in order {
            let frame = &self.frames[index].1;
            if !frame.visible(editing, cx) {
                continue;
            }
            let selected = !self.selected.is_empty() && self.selected == frame.widget.id;
            let pointed = frame.hovered
                || frame.tools_hovered
                || frame.linger_until.is_some_and(|until| until > now);
            let look = Look {
                index,
                rect: frame.shown(cell, width, height),
                slide: !frame.moving,
                editing,
                selected,
                tools: editing && (pointed || selected),
                grabbed: grabbed.as_deref() == Some(frame.widget.id.as_str()),
            };
            frames.push(frame.element(look, &entity, cx));
        }

        let guides = self.guides.iter().map(|guide| {
            let (x, y, w, h) = if guide.axis == 0 {
                (place::js_round(guide.x), guide.y, 1., guide.length)
            } else {
                (guide.x, place::js_round(guide.y), guide.length, 1.)
            };
            div()
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(w))
                .h(px(h))
                .bg(t.accent)
        });

        let tracker = self.drag.is_some().then(|| {
            let moved = entity.clone();
            let released = entity.clone();
            canvas(
                |_, _, _| {},
                move |_, _, window, _| {
                    let moved = moved.clone();
                    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                        if !phase.bubble() {
                            return;
                        }
                        moved.update(cx, |desk, cx| {
                            if event.pressed_button == Some(MouseButton::Left) {
                                desk.dragged(event.position, cx);
                            } else {
                                desk.released(cx);
                            }
                        });
                    });
                    let released = released.clone();
                    window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                        if phase.bubble() {
                            released.update(cx, |desk, cx| desk.released(cx));
                        }
                    });
                },
            )
            .absolute()
            .inset_0()
        });

        div()
            .id("desktop")
            .size_full()
            .relative()
            .track_focus(&self.focus)
            .key_context("WidgetsDesktop")
            .on_key_down(cx.listener(Self::key_down))
            .children(background)
            .child(dim)
            .when(editing, |el| {
                let deselect = entity.clone();
                el.child(grid(cell * 2., white().opacity(GRID_ALPHA)))
                    // A click beside the widgets closes the settings; the
                    // drawer stays, to add more.
                    .child(div().id("beside").absolute().inset_0().on_mouse_down(
                        MouseButton::Left,
                        move |_, window, cx| {
                            deselect.update(cx, |desk, cx| {
                                desk.select("", cx);
                                desk.take_keys(window, cx);
                            });
                        },
                    ))
            })
            .child(div().absolute().inset_0().children(frames))
            .when(editing, |el| {
                el.children(guides).child(
                    // Over the island's notice: opens the drawer.
                    div()
                        .id("hole")
                        .absolute()
                        .left(px(hole.x))
                        .top(px(hole.y))
                        .w(px(hole.width))
                        .h(px(hole.height))
                        .occlude()
                        .cursor_pointer()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                            cx.stop_propagation();
                            cx.daemon().command(MODULE, "drawer", ["on"]);
                        }),
                )
            })
            // Over the widgets: they're what was opened last, the settings
            // over the drawer.
            .when_some(self.drawer.clone(), |el, drawer| {
                el.child(div().absolute().inset_0().child(drawer))
            })
            .when_some(
                self.settings.as_ref().map(|(_, view)| view.clone()),
                |el, settings| el.child(div().absolute().inset_0().child(settings)),
            )
            .children(tracker)
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Desktop>(MODULE, "Desktop");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_this_monitors_layout() {
        let state = json!({
            "grid": 16,
            "editing": true,
            "output": "HEADLESS-1",
            "drawer": false,
            "selected": "w2",
            "target": "desktop",
            "widgets": [
                { "id": "w1", "output": "HEADLESS-1", "view": "Clock", "module": "widgets" },
                { "id": "w2", "output": "HEADLESS-2", "view": "Clock", "module": "widgets" },
                { "id": "w3", "output": "HEADLESS-1", "view": null, "module": "gone" }
            ]
        });
        let here = Layout::read(Some(&state), "HEADLESS-1");
        assert!(here.editing);
        assert!(!here.lock_screen);
        assert_eq!(here.selected, "w2");
        assert_eq!(
            here.widgets
                .iter()
                .map(|w| w.id.as_str())
                .collect::<Vec<_>>(),
            vec!["w1"]
        );
        let there = Layout::read(Some(&state), "HEADLESS-2");
        assert!(!there.editing);
        assert_eq!(there.widgets.len(), 1);
        let none = Layout::read(None, "HEADLESS-1");
        assert_eq!(none.cell, 16.);
        let lock = json!({ "editing": true, "output": "A", "target": "lock" });
        assert!(Layout::read(Some(&lock), "A").lock_screen);
    }

    #[test]
    fn the_hole_follows_the_island() {
        let top = hole(1600., 900., 8., 30., Area::Center, Anchor::Top);
        assert_eq!(top, Rect::new(560., 0., 480., 44.));
        let bottom = hole(1600., 900., 8., 30., Area::Right, Anchor::Bottom);
        assert_eq!(bottom, Rect::new(1120., 856., 480., 44.));
        let left = hole(1600., 900., 8., 30., Area::CenterLeft, Anchor::Top);
        assert_eq!(left.x, 320.);
    }

    #[test]
    fn the_report_is_whole_numbers() {
        let strip = Rect::new(560., 0., 480., 44.4);
        assert_eq!(
            report("HEADLESS-1", (1600., 900.), (0., 412.5), strip, false),
            vec!["HEADLESS-1", "1600", "900", "0", "413", "44", "0"]
        );
        assert_eq!(
            report("HEADLESS-1", (1600., 900.), (0., 0.), strip, true)[5..],
            ["0".to_owned(), "44".to_owned()]
        );
    }
}
