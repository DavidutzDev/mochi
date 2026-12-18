//! `Overlay.qml`: the picker over one monitor, under the island. For a
//! screenshot it shows the screen frozen the moment the picker opened, and
//! saves that frame for the module to cut from; a recording picks over the
//! live screen. Outside what's picked, the screen dims.
//!
//! Positions sent to the module are in the global layout, in logical pixels:
//! this screen's own position plus the point on it.

use std::time::{Duration, Instant};

use gpui::AppContext as _;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    App, Context, CursorStyle, DispatchPhase, Entity, FocusHandle, FontWeight,
    InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ObjectFit, ParentElement as _, Pixels, Point, Render,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Task, TextRun,
    Window, canvas, div, font, px,
};
use mochi_ui_kit::button::{Tone, button};
use mochi_ui_kit::outputs::is_virtual;
use mochi_ui_kit::rolling_text::tabular;
use mochi_ui_kit::screencopy::{Screencopy, Source, screencopy_view_of};
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, Theme, Value, ViewInit, payload,
};
use serde::Deserialize;

use crate::MODULE;

/// A rectangle, as the module sends a region or a window.
#[derive(Debug, Default, Deserialize, Clone, Copy, PartialEq)]
#[serde(default)]
pub(crate) struct Area {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
}

impl Area {
    const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.width && y >= self.y && y < self.y + self.height
    }

    fn moved(self, dx: f32, dy: f32) -> Self {
        Self::new(self.x + dx, self.y + dy, self.width, self.height)
    }

    /// The rectangle with corners `a` and `b`.
    fn spanning(a: (f32, f32), b: (f32, f32)) -> Self {
        Self::new(
            a.0.min(b.0),
            a.1.min(b.1),
            (b.0 - a.0).abs(),
            (b.1 - a.1).abs(),
        )
    }

    /// Big enough to send: a click without a drag keeps the region there was.
    fn drawn(&self) -> bool {
        self.width >= 4. && self.height >= 4.
    }
}

/// A window the module listed, for the window mode.
#[derive(Debug, Default, Deserialize, Clone, PartialEq)]
#[serde(default)]
struct Win {
    title: Option<String>,
    app_id: Option<String>,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

impl Win {
    fn area(&self) -> Area {
        Area::new(self.x, self.y, self.width, self.height)
    }

    fn name(&self) -> String {
        [&self.title, &self.app_id]
            .into_iter()
            .flatten()
            .find(|name| !name.is_empty())
            .cloned()
            .unwrap_or_default()
    }
}

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Payload {
    session: Option<i64>,
    stage: String,
    kind: String,
    mode: String,
    modes: Vec<String>,
    /// The screens whose overlays save their frames, once picked.
    picked: Option<Vec<String>>,
    /// The folder the frames go to.
    frames: String,
    windows: Option<Vec<Win>>,
    region: Option<Area>,
}

impl Payload {
    fn screenshot(&self) -> bool {
        self.kind == "screenshot"
    }

    fn picking(&self) -> bool {
        self.stage == "select"
    }

    /// The mode a Tab (`step` 1) or Shift+Tab (`step` -1) goes to.
    fn next_mode(&self, step: isize) -> Option<&str> {
        let count = self.modes.len() as isize;
        if count == 0 {
            return None;
        }
        let at = self
            .modes
            .iter()
            .position(|mode| *mode == self.mode)
            .map_or(-1, |at| at as isize);
        let next = (at + step + count).rem_euclid(count);
        self.modes.get(next as usize).map(String::as_str)
    }
}

/// A monitor in the global layout.
#[derive(Debug, Clone, PartialEq)]
struct Screen {
    name: SharedString,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

/// The real monitors from xdg-output, in registry order.
fn placed_screens(placed: Vec<xdg::Placed>) -> Vec<Screen> {
    placed
        .into_iter()
        .filter(|output| !output.name.is_empty() && !is_virtual(&output.name))
        .map(|output| Screen {
            name: output.name.into(),
            x: output.x as f32,
            y: output.y as f32,
            width: output.width as f32,
            height: output.height as f32,
        })
        .collect()
}

/// The real monitors as gpui knows them, while xdg-output hasn't answered
/// or when it can't: their sizes are right, their places may not be.
fn display_screens(cx: &App) -> Vec<Screen> {
    cx.displays()
        .into_iter()
        .filter_map(|display| {
            let name = display.name()?;
            if is_virtual(&name) {
                return None;
            }
            let bounds = display.bounds();
            Some(Screen {
                name,
                x: f32::from(bounds.origin.x),
                y: f32::from(bounds.origin.y),
                width: f32::from(bounds.size.width),
                height: f32::from(bounds.size.height),
            })
        })
        .collect()
}

/// The `layout` words: the session, then each screen as name x y width
/// height.
fn layout_words(session: i64, screens: &[Screen]) -> Vec<String> {
    let mut words = vec![session.to_string()];
    for screen in screens {
        words.extend([
            screen.name.to_string(),
            screen.x.to_string(),
            screen.y.to_string(),
            screen.width.to_string(),
            screen.height.to_string(),
        ]);
    }
    words
}

/// Where a drag may go, in this screen's coordinates: every screen for a
/// screenshot, which can join them, only this one for a recording.
fn drag_bounds(screenshot: bool, origin: (f32, f32), size: (f32, f32), screens: &[Screen]) -> Area {
    let (width, height) = size;
    if !screenshot {
        return Area::new(0., 0., width, height);
    }
    let (mut left, mut top, mut right, mut bottom) = (0f32, 0f32, width, height);
    for other in screens {
        left = left.min(other.x - origin.0);
        top = top.min(other.y - origin.1);
        right = right.max(other.x - origin.0 + other.width);
        bottom = bottom.max(other.y - origin.1 + other.height);
    }
    Area::new(left, top, right - left, bottom - top)
}

/// Where the region's size and button go: under the region, over it,
/// right of it, left of it, where they first fit; inside near its bottom
/// when nothing fits. `wide` is the line's size lying, `tall` upright.
/// Returns the top left corner and whether it stands upright.
#[allow(clippy::too_many_arguments)]
fn place_bar(
    area: Area,
    screen: (f32, f32),
    gap: f32,
    highest: f32,
    lowest: f32,
    wide: (f32, f32),
    tall: (f32, f32),
) -> (f32, f32, bool) {
    let (width, _) = screen;
    let across = |x: f32, w: f32| gap.max((width - w - gap).min(x));
    let down = |y: f32, h: f32| highest.max((lowest - h).min(y));
    let center_x = |w: f32| across(area.x + (area.width - w) / 2., w);
    let center_y = |h: f32| down(area.y + (area.height - h) / 2., h);
    let below = area.y + area.height + gap;
    if below + wide.1 <= lowest {
        return (center_x(wide.0), below, false);
    }
    if area.y - gap - wide.1 >= highest {
        return (center_x(wide.0), area.y - gap - wide.1, false);
    }
    if area.x + area.width + gap + tall.0 <= width - gap {
        return (area.x + area.width + gap, center_y(tall.1), true);
    }
    if area.x - gap - tall.0 >= gap {
        return (area.x - gap - tall.0, center_y(tall.1), true);
    }
    (
        center_x(wide.0),
        down(area.y + area.height - gap - wide.1, wide.1),
        false,
    )
}

/// `value` kept between `low` and `high`, as `Math.max(low, Math.min(..))`.
fn clamp(value: f32, low: f32, high: f32) -> f32 {
    low.max(value.min(high))
}

/// What a drag is doing.
#[derive(Debug, Clone, Copy)]
enum Drag {
    /// Drawing a new region from `start`.
    Draw { start: (f32, f32) },
    /// Moving `from` by the pointer's way from `start`.
    Move { start: (f32, f32), from: Area },
    /// Resizing from a corner; the corner opposite stays at `anchor`.
    Corner { anchor: (f32, f32) },
}

// design: Overlay.qml's sizes: handles, the size chip, the window name chip
const HANDLE: f32 = 12.;
const HANDLE_REACH: f32 = 6.;
const CHIP_HEIGHT: f32 = 30.;
const CHIP_PADDING: f32 = 20.;
const NAME_HEIGHT: f32 = 34.;
const NAME_PADDING: f32 = 28.;
const NAME_MAX: f32 = 420.;
const NAME_MARGIN: f32 = 8.;
/// While dragging, the region goes to the module this often.
const SHARE_EVERY: Duration = Duration::from_millis(30);
// design: the kit Button's height, side padding and icon size (Button.qml)
const BUTTON_HEIGHT: f32 = 30.;
const BUTTON_PADDING: f32 = 12.;
const BUTTON_ICON: f32 = 15.;

pub(crate) struct Overlay {
    payload: Payload,
    output: SharedString,
    /// The screen frozen the moment the picker opened, for a screenshot.
    frozen: Option<Entity<Screencopy>>,
    /// Whether the frozen copy came (or failed, which shows the live screen
    /// instead of holding the island forever).
    frozen_ready: bool,
    _frozen_changed: Option<Subscription>,
    /// The picker whose layout this overlay sent.
    layout_sent: Option<i64>,
    /// The picker whose frame this overlay saved.
    saved: Option<i64>,
    /// While dragging: the region being drawn or moved, before the module
    /// hears of it.
    dragged: Option<Area>,
    drag: Option<Drag>,
    /// Whether the left button went down on the overlay, for a click.
    pressed: bool,
    /// The pointer over the overlay, in its coordinates.
    pointer: Option<(f32, f32)>,
    last_sent: Option<Instant>,
    /// The window's size when it last drew.
    size: (f32, f32),
    focus: FocusHandle,
    /// Where every monitor is, once xdg-output answered.
    layout: Option<Vec<Screen>>,
    _layout_query: Option<Task<()>>,
}

impl Overlay {
    /// The real monitors, as `Daemon.screens`.
    fn screens(&self, cx: &App) -> Vec<Screen> {
        self.layout.clone().unwrap_or_else(|| display_screens(cx))
    }

    /// This screen's place in the layout.
    fn origin(&self, cx: &App) -> (f32, f32) {
        self.screens(cx)
            .iter()
            .find(|screen| screen.name == self.output)
            .map_or((0., 0.), |screen| (screen.x, screen.y))
    }

    /// Asks xdg-output where the monitors are, then sends the layout.
    fn query_layout(&mut self, cx: &mut Context<Self>) {
        self._layout_query = Some(cx.spawn(async move |this, cx| {
            let placed = cx
                .background_executor()
                .spawn(async { xdg::layout() })
                .await;
            let _ = this.update(cx, |this, cx| {
                match placed {
                    Ok(placed) => this.layout = Some(placed_screens(placed)),
                    Err(error) => {
                        log::warn!(
                            "capture: no xdg-output layout ({error}); using gpui's displays"
                        );
                        this.layout = Some(display_screens(cx));
                    }
                }
                this.send_layout(cx);
                cx.notify();
            });
        }));
    }

    /// The region the module has, in this screen's coordinates. It's
    /// global: it may lie partly or wholly on another screen.
    fn region(&self, cx: &App) -> Option<Area> {
        let (x, y) = self.origin(cx);
        self.payload.region.map(|region| region.moved(-x, -y))
    }

    fn shown_region(&self, cx: &App) -> Option<Area> {
        self.dragged.or_else(|| self.region(cx))
    }

    /// The topmost window under the pointer, in this screen's coordinates.
    fn hovered_window(&self, cx: &App) -> Option<Win> {
        if self.payload.mode != "window" {
            return None;
        }
        let (px, py) = self.pointer?;
        let (ox, oy) = self.origin(cx);
        let window = self
            .payload
            .windows
            .as_ref()?
            .iter()
            .find(|w| w.area().contains(px + ox, py + oy))?;
        Some(Win {
            x: window.x - ox,
            y: window.y - oy,
            ..window.clone()
        })
    }

    /// What stays bright.
    fn hole(&self, cx: &App) -> Option<Area> {
        if !self.payload.picking() {
            return None;
        }
        let (width, height) = self.size;
        match self.payload.mode.as_str() {
            "region" => self.shown_region(cx),
            "window" => self.hovered_window(cx).map(|w| w.area()),
            "screen" => self.pointer.map(|_| Area::new(0., 0., width, height)),
            "all" => Some(Area::new(0., 0., width, height)),
            _ => None,
        }
    }

    fn bounds(&self, cx: &App) -> Area {
        drag_bounds(
            self.payload.screenshot(),
            self.origin(cx),
            self.size,
            &self.screens(cx),
        )
    }

    fn send(&self, action: &str, area: Area, cx: &App) {
        let (x, y) = self.origin(cx);
        cx.daemon().command(
            MODULE,
            action,
            [
                self.output.to_string(),
                (area.x + x).to_string(),
                (area.y + y).to_string(),
                area.width.to_string(),
                area.height.to_string(),
            ],
        );
    }

    /// While dragging, the region goes to the module every 30 ms, so the
    /// other screens draw their part of it too.
    fn share(&mut self, area: Area, cx: &App) {
        let now = Instant::now();
        if self
            .last_sent
            .is_some_and(|last| now.duration_since(last) < SHARE_EVERY)
            || !area.drawn()
        {
            return;
        }
        self.last_sent = Some(now);
        self.send("region", area, cx);
    }

    fn cancel(cx: &App) {
        cx.daemon().command(MODULE, "cancel", [] as [&str; 0]);
    }

    fn confirm(cx: &App) {
        cx.daemon().command(MODULE, "confirm", [] as [&str; 0]);
    }

    fn switch_mode(&self, mode: Option<&str>, cx: &App) {
        if let Some(mode) = mode.filter(|mode| !mode.is_empty() && *mode != self.payload.mode) {
            cx.daemon().command(MODULE, "mode", [mode]);
        }
    }

    /// The first screen's overlay tells the module where every screen is,
    /// once per picker.
    fn send_layout(&mut self, cx: &App) {
        let Some(session) = self.payload.session else {
            return;
        };
        let Some(screens) = self.layout.clone() else {
            return;
        };
        if self.layout_sent == Some(session)
            || screens.first().map(|screen| &screen.name) != Some(&self.output)
        {
            return;
        }
        self.layout_sent = Some(session);
        cx.daemon()
            .command(MODULE, "layout", layout_words(session, &screens));
    }

    /// Nothing is saved while the picker opens, so its animation runs
    /// smoothly: only the picked monitor's frame, once it's picked.
    fn save_frame(&mut self, cx: &mut Context<Self>) {
        let p = &self.payload;
        let Some(session) = p.session else { return };
        let picked = p
            .picked
            .as_ref()
            .is_some_and(|picked| picked.iter().any(|name| *name == self.output));
        if p.stage != "saving" || !picked || self.saved == Some(session) {
            return;
        }
        let Some(frame) = self
            .frozen
            .as_ref()
            .and_then(|frozen| frozen.read(cx).frame().cloned())
        else {
            return;
        };
        self.saved = Some(session);
        let path = format!("{}/frame-{}.ppm", p.frames, self.output);
        let (x, y) = self.origin(cx);
        let (width, height) = self.size;
        let words = [
            session.to_string(),
            self.output.to_string(),
            x.to_string(),
            y.to_string(),
            width.to_string(),
            height.to_string(),
        ];
        let started = Instant::now();
        cx.spawn(async move |_, cx| {
            // PPM is raw pixels: quick to write. The module compresses.
            let written = cx
                .background_executor()
                .spawn({
                    let path = path.clone();
                    async move { std::fs::write(&path, frame.to_ppm()) }
                })
                .await;
            match written {
                Ok(()) => cx.update(|cx| cx.daemon().command(MODULE, "frame", words)),
                Err(error) => log::warn!("capture: could not save {path}: {error}"),
            }
            log::debug!(
                "capture: saved the frame in {} ms",
                started.elapsed().as_millis()
            );
        })
        .detach();
    }

    fn frozen_changed(&mut self, cx: &mut Context<Self>) {
        self.frozen_ready = self.frozen.as_ref().is_some_and(|frozen| {
            let copy = frozen.read(cx);
            copy.image().is_some() || copy.error().is_some()
        });
        self.save_frame(cx);
        cx.notify();
    }

    /// Freezes the screen for a screenshot, once.
    fn freeze(&mut self, cx: &mut Context<Self>) {
        if !self.payload.screenshot() || self.frozen.is_some() || self.output.is_empty() {
            return;
        }
        let source = Source::Output(self.output.to_string());
        let frozen = cx.new(|cx| Screencopy::new(source, cx));
        self._frozen_changed = Some(cx.observe(&frozen, |this, _, cx| this.frozen_changed(cx)));
        self.frozen = Some(frozen);
    }

    // The pointer.

    fn pressed(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let (x, y) = (f32::from(event.position.x), f32::from(event.position.y));
        self.pressed = true;
        if self.payload.picking() && self.payload.mode == "region" {
            let region = self.region(cx);
            let inside = region.filter(|region| region.contains(x, y));
            self.drag = Some(match inside {
                Some(from) => Drag::Move {
                    start: (x, y),
                    from,
                },
                None => Drag::Draw { start: (x, y) },
            });
            self.dragged = Some(inside.unwrap_or(Area::new(x, y, 0., 0.)));
            cx.notify();
        }
        if event.click_count == 2 && self.payload.mode == "region" && self.region(cx).is_some() {
            Self::confirm(cx);
        }
    }

    fn pressed_corner(&mut self, corner: usize, cx: &mut Context<Self>) {
        let Some(area) = self.region(cx) else { return };
        let (right, bottom) = (corner % 2 == 1, corner >= 2);
        let anchor = (
            if right { area.x } else { area.x + area.width },
            if bottom { area.y } else { area.y + area.height },
        );
        self.drag = Some(Drag::Corner { anchor });
        self.dragged = Some(area);
        cx.notify();
    }

    /// The pointer stays with this screen while the button is down, even
    /// over the next one, so a drag can cross into it.
    fn dragging(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(drag) = self.drag else { return };
        let (x, y) = (f32::from(position.x), f32::from(position.y));
        let bounds = self.bounds(cx);
        let clamped = || {
            (
                clamp(x, bounds.x, bounds.x + bounds.width),
                clamp(y, bounds.y, bounds.y + bounds.height),
            )
        };
        let area = match drag {
            Drag::Move { start, from } => Area::new(
                clamp(
                    from.x + x - start.0,
                    bounds.x,
                    bounds.x + bounds.width - from.width,
                ),
                clamp(
                    from.y + y - start.1,
                    bounds.y,
                    bounds.y + bounds.height - from.height,
                ),
                from.width,
                from.height,
            ),
            Drag::Draw { start } => Area::spanning(start, clamped()),
            Drag::Corner { anchor } => Area::spanning(anchor, clamped()),
        };
        self.dragged = Some(area);
        self.share(area, cx);
        cx.notify();
    }

    fn released(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let was_pressed = std::mem::take(&mut self.pressed);
        if self.drag.take().is_some() {
            if let Some(region) = self.dragged.take() {
                // A click without a drag keeps the region there was.
                if region.drawn() {
                    self.send("region", region, cx);
                }
            }
            cx.notify();
        }
        let inside = {
            let (x, y) = (f32::from(position.x), f32::from(position.y));
            Area::new(0., 0., self.size.0, self.size.1).contains(x, y)
        };
        if !was_pressed || !inside || !self.payload.picking() {
            return;
        }
        match self.payload.mode.as_str() {
            "window" => {
                if let Some(window) = self.hovered_window(cx) {
                    self.send("select", window.area(), cx);
                }
            }
            "screen" | "all" => {
                let (width, height) = self.size;
                self.send("select", Area::new(0., 0., width, height), cx);
            }
            _ => {}
        }
    }

    fn moved(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let at = (f32::from(event.position.x), f32::from(event.position.y));
        if self.pointer != Some(at) {
            self.pointer = Some(at);
            cx.notify();
        }
    }

    // Keys, on whichever monitor has the keyboard: Enter takes the region,
    // Tab or a number switch modes, A the desktop audio, M the microphone, F
    // the frame rate, Q the resolution, Escape cancels.
    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let recording = !self.payload.screenshot();
        let command = |action: &str| cx.daemon().command(MODULE, action, [] as [&str; 0]);
        match key {
            "escape" => Self::cancel(cx),
            "enter" | "kp_enter" => Self::confirm(cx),
            "tab" => {
                let step = if event.keystroke.modifiers.shift {
                    -1
                } else {
                    1
                };
                self.switch_mode(self.payload.next_mode(step), cx);
            }
            "a" if recording => command("audio"),
            "m" if recording => command("microphone"),
            "f" if recording => command("framerate"),
            "q" if recording => command("resolution"),
            _ => {
                let Some(digit) = key.parse::<usize>().ok().filter(|d| *d >= 1) else {
                    return;
                };
                let Some(mode) = self.payload.modes.get(digit - 1) else {
                    return;
                };
                self.switch_mode(Some(mode.as_str()), cx);
            }
        }
        cx.stop_propagation();
    }
}

impl MochiView for Overlay {
    fn new(value: &Value, init: ViewInit, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let output = init.output.unwrap_or_else(|| init.window.output.clone());
        let size = window.viewport_size();
        let mut this = Self {
            payload: payload(value),
            output,
            frozen: None,
            frozen_ready: false,
            _frozen_changed: None,
            layout_sent: None,
            saved: None,
            dragged: None,
            drag: None,
            pressed: false,
            pointer: None,
            last_sent: None,
            size: (f32::from(size.width), f32::from(size.height)),
            focus: cx.focus_handle(),
            layout: None,
            _layout_query: None,
        };
        this.freeze(cx);
        this.query_layout(cx);
        this
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.payload = payload(value);
        self.freeze(cx);
        self.send_layout(cx);
        self.save_frame(cx);
        cx.notify();
    }

    /// The island waits for the frozen frame, so the frame shows the screen
    /// as it was, not the picker. Not before it knows its screen and its
    /// picker either: until then it can't tell whether it has a frame to
    /// freeze.
    fn ready(&self) -> bool {
        !self.output.is_empty()
            && self.payload.session.is_some()
            && (!self.payload.screenshot() || self.frozen_ready)
    }
}

/// A line of text's width, for placing the bar before it's laid out.
fn text_width(
    text: &str,
    size: Pixels,
    weight: FontWeight,
    tnum: bool,
    t: &Theme,
    window: &Window,
) -> f32 {
    let mut look = font(t.font_family.clone());
    look.weight = weight;
    if tnum {
        look.features = tabular();
    }
    let run = TextRun {
        len: text.len(),
        font: look,
        color: t.foreground,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line =
        window
            .text_system()
            .shape_line(SharedString::from(text.to_owned()), size, &[run], None);
    f32::from(line.width)
}

impl Render for Overlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let viewport = window.viewport_size();
        self.size = (f32::from(viewport.width), f32::from(viewport.height));
        let (width, height) = self.size;
        let picking = self.payload.picking();
        let mode = self.payload.mode.clone();
        let region_mode = mode == "region";

        // Every monitor's overlay asks for the keyboard; the compositor
        // gives it to one.
        if picking && !self.focus.is_focused(window) {
            let focus = self.focus.clone();
            window.defer(cx, move |window, cx| window.focus(&focus, cx));
        }

        let ready = self.ready();
        let hole = self.hole(cx);
        let shown = self.shown_region(cx);
        let hovered = if picking {
            self.hovered_window(cx)
        } else {
            None
        };
        let this = cx.entity();
        let t = cx.theme();

        let mut root = div()
            .id("capture-overlay")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .relative()
            .size_full()
            .overflow_hidden()
            .cursor(if region_mode && picking {
                CursorStyle::Crosshair
            } else {
                CursorStyle::PointingHand
            })
            .on_mouse_down(MouseButton::Left, cx.listener(Self::pressed))
            .on_mouse_down(MouseButton::Right, |_, _, cx| Self::cancel(cx))
            .on_mouse_move(cx.listener(Self::moved))
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if !hovered && this.drag.is_none() {
                    this.pointer = None;
                    cx.notify();
                }
            }));

        // The frozen screen, at the monitor's size so it can't stretch.
        if let Some(frozen) = self.frozen.clone().filter(|_| self.payload.screenshot()) {
            root = root.child(
                screencopy_view_of(frozen)
                    .fit(ObjectFit::Fill)
                    .absolute()
                    .top_0()
                    .left_0()
                    .w(px(width))
                    .h(px(height)),
            );
        }

        // Drags follow the pointer outside the window too, while the
        // button is down.
        if self.drag.is_some() || self.pressed {
            let entity = this.clone();
            root = root.child(
                canvas(
                    |_, _, _| (),
                    move |_, _, window, _| {
                        let moving = entity.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                            if phase == DispatchPhase::Bubble {
                                moving.update(cx, |this, cx| this.dragging(event.position, cx));
                            }
                        });
                        let releasing = entity.clone();
                        window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                            if phase == DispatchPhase::Bubble && event.button == MouseButton::Left {
                                releasing.update(cx, |this, cx| this.released(event.position, cx));
                            }
                        });
                    },
                )
                .absolute()
                .size_full(),
            );
        }

        // The screen just stops: no shade until something is picked. Then
        // the rest dims at once, as four strips around it. A whole screen
        // gets only the outline.
        if let Some(cut) = hole.filter(|_| ready) {
            if mode != "screen" {
                // design: Overlay.qml's black shade at half opacity
                let black = gpui::black();
                let strip = |x: f32, y: f32, w: f32, h: f32| {
                    div()
                        .absolute()
                        .left(px(x))
                        .top(px(y))
                        .w(px(w.max(0.)))
                        .h(px(h.max(0.)))
                        .bg(black)
                };
                root = root.child(
                    div()
                        .absolute()
                        .inset_0()
                        .opacity(0.5)
                        .child(strip(0., 0., width, cut.y))
                        .child(strip(
                            0.,
                            cut.y + cut.height,
                            width,
                            height - cut.y - cut.height,
                        ))
                        .child(strip(0., cut.y, cut.x, cut.height))
                        .child(strip(
                            cut.x + cut.width,
                            cut.y,
                            width - cut.x - cut.width,
                            cut.height,
                        )),
                );
            }
            // The outline of what's picked.
            root = root.child(
                div()
                    .absolute()
                    .left(px(cut.x))
                    .top(px(cut.y))
                    .w(px(cut.width))
                    .h(px(cut.height))
                    .border_color(t.accent)
                    // design: Overlay.qml's 4 pixel outline for a screen, 2 otherwise
                    .map(|el| {
                        if mode == "screen" {
                            el.border_4()
                        } else {
                            el.border_2()
                        }
                    }),
            );
        }

        // Handles on the region's corners resize it.
        if let Some(area) = shown.filter(|_| region_mode && picking) {
            for corner in 0..4usize {
                let (right, bottom) = (corner % 2 == 1, corner >= 2);
                let x = if right { area.x + area.width } else { area.x };
                let y = if bottom { area.y + area.height } else { area.y };
                let reach = HANDLE / 2. + HANDLE_REACH;
                let entity = this.clone();
                root = root.child(
                    div()
                        .id(("handle", corner))
                        .absolute()
                        .left(px(x - reach))
                        .top(px(y - reach))
                        .size(px(reach * 2.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .occlude()
                        .cursor(if right == bottom {
                            CursorStyle::ResizeUpLeftDownRight
                        } else {
                            CursorStyle::ResizeUpRightDownLeft
                        })
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            cx.stop_propagation();
                            entity.update(cx, |this, cx| this.pressed_corner(corner, cx));
                        })
                        .child(
                            div()
                                .size(px(HANDLE))
                                .rounded_full()
                                .bg(t.foreground)
                                .border_2()
                                .border_color(t.accent),
                        ),
                );
            }
        }

        // By the region: its size and the button that takes it.
        let holds = shown.is_some_and(|area| {
            Area::new(0., 0., width, height)
                .contains(area.x + area.width / 2., area.y + area.height / 2.)
        });
        if let Some(area) = shown.filter(|_| region_mode && picking && holds) {
            root = root.child(self.bar(area, window, cx));
        }

        // The window's name under the pointer.
        if let Some(hovered) = hovered {
            let name = hovered.name();
            let text = text_width(&name, t.text_body, t.weight_body, false, t, window);
            let w = (text + NAME_PADDING).min(NAME_MAX);
            let x = NAME_MARGIN
                .max((width - w - NAME_MARGIN).min(hovered.x + (hovered.width - w) / 2.));
            let y = NAME_MARGIN.max(
                (height - NAME_HEIGHT - NAME_MARGIN)
                    .min(hovered.y + (hovered.height - NAME_HEIGHT) / 2.),
            );
            root = root.child(
                div()
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .w(px(w))
                    .h(px(NAME_HEIGHT))
                    .rounded(px(NAME_HEIGHT / 2.))
                    .bg(t.background)
                    .px(t.space_medium)
                    .flex()
                    .items_center()
                    .child(t.text(name).w_full().overflow_hidden().text_ellipsis()),
            );
        }

        root
    }
}

impl Overlay {
    /// The size and the button, in a line under the region or over it, or
    /// stacked right of it or left of it, where they first fit; a region
    /// that leaves no room around it gets them inside, near its bottom.
    /// Never under the island, at its edge of the screen.
    fn bar(&self, area: Area, window: &Window, cx: &App) -> impl IntoElement + use<> {
        let t = cx.theme();
        let (width, height) = self.size;
        let gap = f32::from(t.space_medium);
        let spacing = f32::from(t.space_small);
        // The band the island takes at its edge, while picking.
        let band = f32::from(t.margin + t.idle_height + t.control_height);
        // The kit doesn't re-export `Anchor`: read it as the wire spells it.
        let at_bottom = serde_json::to_value(t.anchor)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .as_deref()
            == Some("bottom");
        let highest = if at_bottom { gap } else { band };
        let lowest = if at_bottom {
            height - band
        } else {
            height - gap
        };

        let size_text = format!("{} × {}", area.width.round(), area.height.round());
        let chip_width =
            text_width(&size_text, t.text_caption, t.weight_body, true, t, window) + CHIP_PADDING;
        let with_button = self.dragged.is_none();
        let (icon, label) = if self.payload.screenshot() {
            ("camera", "Capture")
        } else {
            ("record", "Record")
        };
        let button_width = BUTTON_PADDING * 2.
            + BUTTON_ICON
            + spacing
            + text_width(
                label,
                t.text_caption,
                FontWeight::SEMIBOLD,
                false,
                t,
                window,
            );
        let wide = if with_button {
            (
                chip_width + spacing + button_width,
                CHIP_HEIGHT.max(BUTTON_HEIGHT),
            )
        } else {
            (chip_width, CHIP_HEIGHT)
        };
        // Upright, the two stack: gpui can't turn text.
        let tall = if with_button {
            (
                chip_width.max(button_width),
                CHIP_HEIGHT + spacing + BUTTON_HEIGHT,
            )
        } else {
            (chip_width, CHIP_HEIGHT)
        };
        let (x, y, upright) = place_bar(area, (width, height), gap, highest, lowest, wide, tall);

        let chip = div()
            .flex_none()
            .w(px(chip_width))
            .h(px(CHIP_HEIGHT))
            .rounded(px(CHIP_HEIGHT / 2.))
            .bg(t.background)
            .flex()
            .items_center()
            .justify_center()
            .child(
                t.text(size_text)
                    .text_size(t.text_caption)
                    .font_features(tabular()),
            );
        div()
            .absolute()
            .left(px(x))
            .top(px(y))
            .occlude()
            .flex()
            .when(upright, |el| el.flex_col())
            .items_center()
            .gap(t.space_small)
            .child(chip)
            .when(with_button, |el| {
                el.child(
                    button("take")
                        .tone(Tone::Accent)
                        .icon(icon)
                        .text(label)
                        .on_click(|_, _, cx| Self::confirm(cx)),
                )
            })
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Overlay>(MODULE, "Overlay");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// `Session::payload` in `modules/capture/src/lib.rs`, while picking a
    /// region for a screenshot.
    #[test]
    fn the_payload_parses() {
        let parsed: Payload = payload(&json!({
            "session": 4,
            "stage": "select",
            "picked": null,
            "kind": "screenshot",
            "mode": "region",
            "modes": ["region", "window", "screen", "all"],
            "audio": false,
            "microphone": false,
            "framerate": 60,
            "resolution": "native",
            "codec": "Auto",
            "container": "mp4",
            "output": null,
            "frames": "/run/mochi/capture",
            "windows": [{"title": "foot", "app_id": "foot", "x": 10, "y": 20, "width": 300, "height": 200}],
            "region": {"x": 1.0, "y": 2.0, "width": 3.0, "height": 4.0},
        }));
        assert_eq!(parsed.session, Some(4));
        assert!(parsed.screenshot() && parsed.picking());
        assert_eq!(parsed.region, Some(Area::new(1., 2., 3., 4.)));
        let windows = parsed.windows.unwrap_or_default();
        assert_eq!(windows[0].area(), Area::new(10., 20., 300., 200.));
        assert_eq!(windows[0].name(), "foot");
        assert_eq!(parsed.frames, "/run/mochi/capture");

        let saving: Payload =
            payload(&json!({"session": 4, "stage": "saving", "picked": ["DP-3"]}));
        assert_eq!(saving.picked, Some(vec!["DP-3".to_owned()]));
    }

    #[test]
    fn tab_goes_round_the_modes() {
        let mut p: Payload =
            payload(&json!({"mode": "region", "modes": ["region", "window", "screen"]}));
        assert_eq!(p.next_mode(1), Some("window"));
        assert_eq!(p.next_mode(-1), Some("screen"));
        p.mode = "screen".into();
        assert_eq!(p.next_mode(1), Some("region"));
        // A mode not in the list: Tab goes to the first, as indexOf -1 + 1.
        p.mode = "all".into();
        assert_eq!(p.next_mode(1), Some("region"));
        p.modes.clear();
        assert_eq!(p.next_mode(1), None);
    }

    #[test]
    fn numbers_read_like_javascript() {
        let screens = [
            Screen {
                name: "DP-1".into(),
                x: 0.,
                y: 0.,
                width: 1600.,
                height: 900.,
            },
            Screen {
                name: "DP-2".into(),
                x: 1600.,
                y: 0.,
                width: 1280.,
                height: 720.,
            },
        ];
        assert_eq!(
            layout_words(7, &screens),
            [
                "7", "DP-1", "0", "0", "1600", "900", "DP-2", "1600", "0", "1280", "720"
            ]
        );
        assert_eq!(12.5f32.to_string(), "12.5");
    }

    #[test]
    fn a_screenshot_drags_over_every_screen() {
        let screens = [
            Screen {
                name: "A".into(),
                x: 0.,
                y: 0.,
                width: 1600.,
                height: 900.,
            },
            Screen {
                name: "B".into(),
                x: 1600.,
                y: 0.,
                width: 1280.,
                height: 720.,
            },
        ];
        assert_eq!(
            drag_bounds(true, (1600., 0.), (1280., 720.), &screens),
            Area::new(-1600., 0., 2880., 900.)
        );
        assert_eq!(
            drag_bounds(false, (1600., 0.), (1280., 720.), &screens),
            Area::new(0., 0., 1280., 720.)
        );
    }

    #[test]
    fn the_bar_goes_where_it_fits() {
        let screen = (1600., 900.);
        let (gap, highest, lowest) = (12., 80., 888.);
        let wide = (200., 30.);
        let tall = (120., 72.);
        // Room below.
        let (x, y, upright) = place_bar(
            Area::new(100., 100., 400., 300.),
            screen,
            gap,
            highest,
            lowest,
            wide,
            tall,
        );
        assert_eq!((x, y, upright), (200., 412., false));
        // No room below: above.
        let (_, y, upright) = place_bar(
            Area::new(100., 500., 400., 370.),
            screen,
            gap,
            highest,
            lowest,
            wide,
            tall,
        );
        assert_eq!((y, upright), (458., false));
        // Neither: right of it, upright.
        let (x, _, upright) = place_bar(
            Area::new(100., 90., 400., 790.),
            screen,
            gap,
            highest,
            lowest,
            wide,
            tall,
        );
        assert_eq!((x, upright), (512., true));
        // The whole screen: inside, near its bottom.
        let (_, y, upright) = place_bar(
            Area::new(0., 0., 1600., 900.),
            screen,
            gap,
            highest,
            lowest,
            wide,
            tall,
        );
        assert_eq!((y, upright), (lowest - 30., false));
    }

    #[test]
    fn regions_span_their_corners() {
        assert_eq!(
            Area::spanning((10., 50.), (4., 20.)),
            Area::new(4., 20., 6., 30.)
        );
        assert!(!Area::new(0., 0., 3., 10.).drawn());
        assert!(Area::new(0., 0., 4., 4.).drawn());
    }
}

/// Where the monitors are, from `xdg-output`, as Quickshell reads them:
/// gpui's displays take their place from `wl_output.geometry`, which
/// wlroots compositors send as 0,0 for every output.
mod xdg {
    use wayland_client::globals::{GlobalListContents, registry_queue_init};
    use wayland_client::protocol::{wl_output, wl_registry};
    use wayland_client::{Connection, Dispatch, QueueHandle};
    use wayland_protocols::xdg::xdg_output::zv1::client::zxdg_output_manager_v1::ZxdgOutputManagerV1;
    use wayland_protocols::xdg::xdg_output::zv1::client::zxdg_output_v1::{self, ZxdgOutputV1};

    /// An output's name and logical place, in registry order.
    #[derive(Debug, Default, Clone, PartialEq)]
    pub(super) struct Placed {
        pub(super) name: String,
        pub(super) x: i32,
        pub(super) y: i32,
        pub(super) width: i32,
        pub(super) height: i32,
    }

    #[derive(Default)]
    struct State {
        outputs: Vec<Placed>,
    }

    impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
        fn event(
            _: &mut Self,
            _: &wl_registry::WlRegistry,
            _: wl_registry::Event,
            _: &GlobalListContents,
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }

    impl Dispatch<wl_output::WlOutput, usize> for State {
        fn event(
            state: &mut Self,
            _: &wl_output::WlOutput,
            event: wl_output::Event,
            index: &usize,
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
            if let (wl_output::Event::Name { name }, Some(output)) =
                (event, state.outputs.get_mut(*index))
                && output.name.is_empty()
            {
                output.name = name;
            }
        }
    }

    impl Dispatch<ZxdgOutputManagerV1, ()> for State {
        fn event(
            _: &mut Self,
            _: &ZxdgOutputManagerV1,
            _: <ZxdgOutputManagerV1 as wayland_client::Proxy>::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }

    impl Dispatch<ZxdgOutputV1, usize> for State {
        fn event(
            state: &mut Self,
            _: &ZxdgOutputV1,
            event: zxdg_output_v1::Event,
            index: &usize,
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
            let Some(output) = state.outputs.get_mut(*index) else {
                return;
            };
            match event {
                zxdg_output_v1::Event::LogicalPosition { x, y } => (output.x, output.y) = (x, y),
                zxdg_output_v1::Event::LogicalSize { width, height } => {
                    (output.width, output.height) = (width, height);
                }
                zxdg_output_v1::Event::Name { name } => output.name = name,
                _ => {}
            }
        }
    }

    /// Every output's logical place, on a connection of its own. Blocks for
    /// two roundtrips: call it off the main thread.
    pub(super) fn layout() -> Result<Vec<Placed>, String> {
        let connection = Connection::connect_to_env().map_err(|error| error.to_string())?;
        let (globals, mut queue) =
            registry_queue_init::<State>(&connection).map_err(|error| error.to_string())?;
        let qh = queue.handle();
        let manager: ZxdgOutputManagerV1 = globals
            .bind(&qh, 2..=3, ())
            .map_err(|error| error.to_string())?;
        let mut state = State::default();
        let outputs: Vec<_> = globals.contents().with_list(|list| {
            list.iter()
                .filter(|global| global.interface == "wl_output")
                .map(|global| (global.name, global.version.min(4)))
                .collect()
        });
        let mut proxies = Vec::new();
        for (index, (name, version)) in outputs.into_iter().enumerate() {
            let output: wl_output::WlOutput = globals.registry().bind(name, version, &qh, index);
            proxies.push(manager.get_xdg_output(&output, &qh, index));
            state.outputs.push(Placed::default());
        }
        queue
            .roundtrip(&mut state)
            .map_err(|error| error.to_string())?;
        queue
            .roundtrip(&mut state)
            .map_err(|error| error.to_string())?;
        for proxy in proxies {
            proxy.destroy();
        }
        manager.destroy();
        Ok(state.outputs)
    }
}
