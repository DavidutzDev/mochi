//! `IslandWindow.qml`: one fixed, transparent layer surface as big as its
//! monitor, holding the five bubble areas and the island in one of them.
//! The surface never resizes: everything animates inside it, and the input
//! region follows the island, the pills and the shapes so clicks anywhere
//! else reach the windows underneath.
//!
//! The window lays everything out itself, from the same numbers it draws
//! with, so the input and blur regions match the drawing. See
//! [`crate::bubbles`] and [`crate::island`].

use std::time::{Duration, Instant};

use gpui::layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions};
use gpui::{
    AnyElement, App, AppContext as _, Bounds, ClickEvent, Context, DisplayId, ExternalPaths,
    FocusHandle, Focusable, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _,
    Pixels, Point, Render, ScrollDelta, ScrollEvent, SharedString, StatefulInteractiveElement as _,
    Styled as _, Subscription, Task, Window, WindowBackgroundAppearance, WindowBounds,
    WindowHandle, WindowKind, WindowOptions, div, point, px, size,
};
use mochi_protocol::{Anchor as EdgeAnchor, Mode};
use mochi_ui_kit::daemon::{Activity, Area, Arrangement, Click, EventKind, Scroll};
use mochi_ui_kit::shapes::{BarGeometry, IslandBox, Region, SpanGeometry, bar_shape, span_shape};
use mochi_ui_kit::{ActiveTheme as _, Daemon, DaemonExt as _, Theme, WindowInfo};
use serde_json::Value;

use crate::anim::{Easing, Tween};
use crate::bubbles::{self, AreaInput, AreaState, PillLook, Tip};
use crate::chrome::{self, Outline};
use crate::drag::DragOut;
use crate::edge_reserve::EdgeReserve;
use crate::frame_counter::FrameCounter;
use crate::island::{self, Island};
use crate::overlay::{self, Overlay};

/// How long the window waits for its first frame on the overlay layer
/// before it lets the island go on anyway.
const STALLED: Duration = Duration::from_millis(100);
/// How long the window stays over a fullscreen window after the island
/// there closes, beyond `fade_in`.
const LINGER: Duration = Duration::from_millis(50);

/// The activity whose catch a scroll released.
#[derive(Clone, Debug)]
struct Released {
    id: mochi_ui_kit::daemon::ActivityId,
    module: String,
    key: Option<String>,
}

impl Released {
    /// A keyed replacement, like the media notice for the next track, stays
    /// released.
    fn releases(&self, activity: &Activity) -> bool {
        activity.id == self.id
            || (activity.key.is_some()
                && activity.module == self.module
                && activity.key == self.key)
    }
}

/// What the window decided this frame, for its click and scroll handlers.
#[derive(Clone, Debug, Default)]
struct Flags {
    activity: Option<Activity>,
    modal: bool,
    overlaid: bool,
    catching: bool,
    panel_elsewhere: Option<String>,
    covering: bool,
}

/// One merged shape (`Span.qml`): around the island and the areas that
/// join it, or around one area's merged pills.
struct SpanState {
    opacity: Tween,
    geometry: Option<SpanGeometry>,
}

/// The tooltip beside a bubble while the pointer rests on it.
#[derive(Default)]
struct TipState {
    /// (area index, pill key, view key, since)
    hovered: Option<(usize, String, String, Instant)>,
    rest: Option<Task<()>>,
    shown: Option<(String, WindowHandle<Tip>)>,
    opening: Option<Task<()>>,
}

pub(crate) struct IslandWindow {
    output: SharedString,
    info: WindowInfo,
    pub(crate) island: Island,
    pub(crate) areas: Vec<AreaState>,
    /// 0 floating, 1 attached to the edge in notch and bar modes.
    attached: Tween,
    /// 1 in bar mode.
    barred: Tween,
    /// 1 while the island is part of a Span.
    island_merged: Tween,
    spans: Vec<SpanState>,
    released: Option<Released>,
    flags: Flags,
    over_fullscreen: bool,
    /// Moving to the overlay layer, until the first frame there.
    moving: bool,
    lingering: bool,
    timers: Vec<Task<()>>,
    layer: Layer,
    keyboard: KeyboardInteractivity,
    modal_before: bool,
    shown_before: Option<mochi_ui_kit::daemon::ActivityId>,
    input_region: Option<Option<Vec<Bounds<Pixels>>>>,
    blur_region: Option<Vec<(Bounds<Pixels>, Pixels)>>,
    idle_inhibit: bool,
    overlay: Option<Overlay>,
    frames: FrameCounter,
    reserve: Option<WindowHandle<EdgeReserve>>,
    reserve_zone: Option<i32>,
    tip: TipState,
    /// The island's and the pills' boxes this frame, for `inside`.
    hits: Vec<Bounds<Pixels>>,
    size: gpui::Size<Pixels>,
    /// Follow the layer when the daemon changes something, not only in a
    /// frame: under a fullscreen window the compositor sends a surface on
    /// the top layer no frames, so it would never move to the overlay layer.
    _follow: Vec<Subscription>,
}

impl Focusable for IslandWindow {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.island.focus.clone()
    }
}

impl IslandWindow {
    fn new(output: SharedString, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Daemon::watch_session(cx);
        Daemon::watch_activity(&output, cx);
        Daemon::watch_bubbles(cx);
        Daemon::watch_state("widgets", cx);
        Daemon::watch_state("power", cx);
        let theme = cx.theme().clone();
        let info = WindowInfo::new(output.clone());
        let (attached, barred) = mode_targets(&theme);
        let island = Island::new(output.clone(), info.clone(), cx);
        let handle = window.window_handle();
        let follow = move |cx: &mut App| {
            let _ = handle.update(cx, |root, window, cx| {
                if let Ok(this) = root.downcast::<Self>() {
                    this.update(cx, |this, cx| {
                        let flags = this.flags(cx);
                        this.follow_layer(&flags, window, cx);
                    });
                }
            });
        };
        let follow = std::rc::Rc::new(follow);
        let _follow = vec![
            Daemon::observe_activity(&output, cx, {
                let f = follow.clone();
                move |cx| f(cx)
            }),
            Daemon::observe_activity("", cx, {
                let f = follow.clone();
                move |cx| f(cx)
            }),
            Daemon::observe_session(cx, move |cx| follow(cx)),
        ];
        Self {
            areas: Area::ALL
                .iter()
                .map(|area| AreaState::new(*area, &theme))
                .collect(),
            attached: Tween::new(attached),
            barred: Tween::new(barred),
            island_merged: Tween::new(0.),
            spans: (0..6)
                .map(|_| SpanState {
                    opacity: Tween::new(0.),
                    geometry: None,
                })
                .collect(),
            released: None,
            flags: Flags::default(),
            over_fullscreen: false,
            moving: false,
            lingering: false,
            timers: Vec::new(),
            layer: Layer::Top,
            keyboard: KeyboardInteractivity::None,
            modal_before: false,
            shown_before: None,
            input_region: None,
            blur_region: None,
            idle_inhibit: false,
            overlay: None,
            frames: FrameCounter::new("island"),
            reserve: None,
            reserve_zone: None,
            tip: TipState::default(),
            hits: Vec::new(),
            size: window.viewport_size(),
            _follow,
            island,
            info,
            output,
        }
    }

    pub(crate) fn set_reserve(&mut self, reserve: WindowHandle<EdgeReserve>) {
        self.reserve = Some(reserve);
        self.reserve_zone = None;
    }

    /// Wakes the window after `wait`, then runs `f` on it.
    fn after(
        &mut self,
        wait: Duration,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
    ) {
        self.timers.retain(|task| !task.is_ready());
        self.timers.push(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update(cx, |this, cx| {
                f(this, cx);
                cx.notify();
            });
        }));
    }

    /// The flags of `IslandWindow.qml` for the activity on this monitor.
    fn flags(&self, cx: &App) -> Flags {
        let daemon = cx.daemon();
        let activity = daemon.activity_for(&self.output).cloned();
        let modal = activity.as_ref().is_some_and(|activity| activity.modal);
        let overlaid = activity
            .as_ref()
            .is_some_and(|activity| activity.overlay.is_some());
        let covered_here = self.covered_here(cx);
        let catching = activity.as_ref().is_some_and(|activity| {
            activity.outside
                && !self
                    .released
                    .as_ref()
                    .is_some_and(|released| released.releases(activity))
        }) && !covered_here;
        let panel_elsewhere = daemon
            .focused_output()
            .filter(|focused| *focused != self.output.as_ref())
            .map(str::to_owned);
        let covering = modal || overlaid || catching || panel_elsewhere.is_some();
        Flags {
            activity,
            modal,
            overlaid,
            catching,
            panel_elsewhere,
            covering,
        }
    }

    fn covered_here(&self, cx: &App) -> bool {
        cx.daemon()
            .covered_outputs()
            .iter()
            .any(|output| output == self.output.as_ref())
    }

    /// Moves the surface to the overlay layer over a fullscreen window, or
    /// back, and takes or gives back the keyboard.
    fn follow_layer(&mut self, flags: &Flags, window: &mut Window, cx: &mut Context<Self>) {
        let arranging = cx
            .daemon()
            .state("widgets")
            .and_then(|state| state.get("editing"))
            .and_then(Value::as_bool)
            == Some(true);
        let over = flags.modal
            || flags.overlaid
            || arranging
            || flags
                .activity
                .as_ref()
                .is_some_and(|activity| activity.over_fullscreen);
        if over != self.over_fullscreen {
            self.over_fullscreen = over;
            if over {
                // The island holds what it shows next until the first frame
                // on the overlay layer, so its opening morph plays from the
                // start instead of half of it passing out of sight.
                self.moving = true;
                self.lingering = false;
                // The compositor asks for a frame once the surface shows on
                // the new layer (`frameSwapped` in QML). The callback runs
                // before that frame draws, so the island starts moving in it.
                let this = cx.entity().downgrade();
                window.on_next_frame(move |_, cx| {
                    let _ = this.update(cx, |this, cx| {
                        if this.moving {
                            this.moving = false;
                            cx.notify();
                        }
                    });
                });
                self.after(STALLED, cx, |this, _| {
                    if this.moving {
                        log::debug!("no frame on the overlay layer yet; showing anyway");
                        this.moving = false;
                    }
                });
            } else {
                self.moving = false;
                // Closing over a fullscreen window: the surface stays over it
                // while the island shrinks and fades out.
                if self.covered_here(cx) {
                    self.lingering = true;
                    let wait = cx.theme().fade_in + LINGER;
                    self.after(wait, cx, |this, _| this.lingering = false);
                }
            }
        }
        self.info.set_over_fullscreen(self.over_fullscreen);
        let layer = if self.over_fullscreen || self.lingering {
            Layer::Overlay
        } else {
            Layer::Top
        };
        if layer != self.layer {
            self.layer = layer;
            window.set_layer(layer);
        }
        let keyboard = if flags.modal || flags.overlaid {
            KeyboardInteractivity::Exclusive
        } else {
            KeyboardInteractivity::None
        };
        if keyboard != self.keyboard {
            self.keyboard = keyboard;
            window.set_keyboard_interactivity(keyboard);
        }
    }

    /// A modal activity gets the keyboard's focus in the island, where
    /// Escape closes it, after the view's own setup; a panel's own buttons
    /// send their events to this island.
    fn follow_modal(&mut self, flags: &Flags, window: &mut Window, cx: &mut Context<Self>) {
        let shown = flags.activity.as_ref().map(|activity| activity.id);
        let changed = flags.modal != self.modal_before || shown != self.shown_before;
        if flags.modal != self.modal_before {
            if flags.modal {
                Daemon::set_focused_output(Some(&self.output), cx);
            } else {
                Daemon::release_focused_output(&self.output, cx);
            }
        }
        self.modal_before = flags.modal;
        self.shown_before = shown;
        if changed && flags.modal && !flags.overlaid {
            cx.defer_in(window, |this, window, cx| this.island.take_keys(window, cx));
        }
    }

    // Clicks and scrolls outside the island.

    /// Under everything: a click that misses the island closes what it
    /// shows. The daemon decides how.
    fn clicked_outside(&mut self, event: &ClickEvent, cx: &mut Context<Self>) {
        let flags = &self.flags;
        let daemon = cx.daemon();
        let here = self.output.to_string();
        if flags.overlaid {
            daemon.event_for(flags.activity.as_ref(), EventKind::Dismiss, &here);
            return;
        }
        let ClickEvent::Mouse(mouse) = event else {
            return;
        };
        let button = match mouse.up.button {
            MouseButton::Left => 1,
            MouseButton::Right => 2,
            MouseButton::Middle => 4,
            MouseButton::Navigate(gpui::NavigationDirection::Back) => 8,
            MouseButton::Navigate(gpui::NavigationDirection::Forward) => 16,
        };
        // Where it was, so the daemon passes it on to the window under it
        // once the island lets go: one click, not two.
        let click = self.click(mouse.up.position, button, None);
        if flags.modal || flags.catching {
            daemon.outside_click(flags.activity.as_ref(), &here, click);
        } else if let Some(elsewhere) = &flags.panel_elsewhere {
            daemon.outside_click(daemon.activity_for(elsewhere), elsewhere, click);
        }
    }

    fn click(&self, at: Point<Pixels>, button: u32, scroll: Option<Scroll>) -> Click {
        Click {
            output: self.output.to_string(),
            x: f32::from(at.x) as f64,
            y: f32::from(at.y) as f64,
            width: f32::from(self.size.width) as f64,
            height: f32::from(self.size.height) as f64,
            button,
            scroll,
        }
    }

    /// Whether a point is on the island or a pill.
    fn inside(&self, at: Point<Pixels>) -> bool {
        self.hits.iter().any(|bounds| bounds.contains(&at))
    }

    /// The catch takes the scroll wheel too, and a surface can't pass an
    /// event on to the window underneath, so the daemon scrolls there again
    /// once the island lets go.
    fn scrolled(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let flags = self.flags.clone();
        // A scroll over the island or a bubble that nothing there took is
        // the panel's own: it never counts as outside.
        if flags.overlaid || self.inside(event.position) {
            return;
        }
        let scroll = qt_angle(event.delta);
        let click = self.click(event.position, 0, Some(scroll));
        let daemon = cx.daemon();
        let here = self.output.to_string();
        let activity = flags.activity.as_ref();
        if flags.catching
            && !flags.modal
            && let Some(activity) = activity.filter(|activity| !activity.expanded)
        {
            // A notice the user didn't open lets go, and the scroll goes on
            // to the window under it; the notice stays.
            self.released = Some(Released {
                id: activity.id,
                module: activity.module.clone(),
                key: activity.key.clone(),
            });
            daemon.pass_on(click);
            cx.notify();
        } else if flags.modal || flags.catching {
            daemon.outside_click(activity, &here, click);
        } else if let Some(elsewhere) = &flags.panel_elsewhere {
            daemon.outside_click(daemon.activity_for(elsewhere), elsewhere, click);
        }
    }

    // Bubbles.

    pub(crate) fn deck_hovered(&mut self, index: usize, hovered: bool, cx: &mut Context<Self>) {
        if let Some(area) = self.areas.get_mut(index) {
            area.set_deck_hovered(hovered, cx);
        }
        cx.notify();
    }

    pub(crate) fn pill_hovered(
        &mut self,
        index: usize,
        key: &str,
        hovered: bool,
        cx: &mut Context<Self>,
    ) {
        let theme = cx.theme().clone();
        if let Some(area) = self.areas.get_mut(index) {
            area.set_pill_hovered(key, hovered, &theme);
        }
        cx.notify();
    }

    /// The pointer rests on a bubble's view: after `tooltip_ms`, its tooltip
    /// shows.
    pub(crate) fn view_hovered(
        &mut self,
        index: usize,
        pill: &str,
        view: &str,
        hovered: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let same = self
            .tip
            .hovered
            .as_ref()
            .is_some_and(|(i, p, v, _)| *i == index && p == pill && v == view);
        if hovered {
            if same {
                return;
            }
            self.tip.hovered = Some((index, pill.to_owned(), view.to_owned(), Instant::now()));
            self.close_tip(cx);
            let rest = cx.daemon().bubble_tooltip_ms();
            if rest > 0 {
                let wait = Duration::from_millis(rest);
                self.tip.rest = Some(cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor().timer(wait).await;
                    let _ = this.update_in(cx, |this, window, cx| this.open_tip(window, cx));
                }));
            }
        } else if same {
            self.tip.hovered = None;
            self.tip.rest = None;
            self.close_tip(cx);
        }
    }

    fn close_tip(&mut self, cx: &mut Context<Self>) {
        self.tip.opening = None;
        if let Some((_, handle)) = self.tip.shown.take() {
            let _ = handle.update(cx, |_, window, _| window.remove_window());
        }
    }

    /// Opens the tooltip of the view the pointer rests on: the view's own
    /// text, or its module's.
    fn open_tip(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((index, pill, view, _)) = self.tip.hovered.clone() else {
            return;
        };
        let Some(area) = self.areas.get(index) else {
            return;
        };
        let Some(text) = area
            .tooltip(&pill, &view, cx)
            .filter(|text| !text.is_empty())
        else {
            return;
        };
        let theme = cx.theme().clone();
        let Some(anchor) = area.view_bounds(&pill, &view, &theme, Instant::now()) else {
            return;
        };
        let below = theme.anchor != EdgeAnchor::Bottom;
        let small: f32 = theme.space_small.into();
        let center = f32::from(anchor.center().x);
        let (rect, popup_anchor, gravity) = if below {
            (
                bubbles::tip_anchor(
                    center - 0.5,
                    f32::from(anchor.bottom()) + small - 1.,
                    1.,
                    1.,
                ),
                gpui::popup::PopupAnchor::Bottom,
                gpui::popup::PopupGravity::Bottom,
            )
        } else {
            (
                bubbles::tip_anchor(center - 0.5, f32::from(anchor.top()) - small, 1., 1.),
                gpui::popup::PopupAnchor::Top,
                gpui::popup::PopupGravity::Top,
            )
        };
        let tip_size = bubbles::tip_size(&text, &theme, window);
        let options = WindowOptions {
            titlebar: None,
            focus: false,
            show: true,
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                point(px(0.), px(0.)),
                tip_size,
            ))),
            window_background: WindowBackgroundAppearance::Transparent,
            kind: WindowKind::AnchoredPopup(gpui::popup::PopupOptions {
                parent: window.window_handle(),
                anchor_rect: rect,
                anchor: popup_anchor,
                gravity,
                constraint_adjustment: gpui::popup::PopupConstraintAdjustment::SLIDE_X
                    | gpui::popup::PopupConstraintAdjustment::FLIP_Y,
                offset: point(px(0.), px(0.)),
                grab: false,
            }),
            // Shell surfaces never become the active window: without this gpui
            // would hold them to 30 frames a second.
            inactive_frame_interval: None,
            ..Default::default()
        };
        let shown_text = text.clone();
        let task = cx.open_window(options, move |window, cx| {
            window.set_input_region(Some(&[]));
            cx.new(|_| Tip::new(shown_text.into()))
        });
        self.tip.opening = Some(cx.spawn(async move |this, cx| {
            let Ok(handle) = task.await else {
                return;
            };
            let kept = this
                .update(cx, |this, _| {
                    if this.tip.hovered.is_some() {
                        this.tip.shown = Some((text, handle));
                        true
                    } else {
                        false
                    }
                })
                .unwrap_or(false);
            if !kept {
                let _ = handle.update(cx, |_, window, _| window.remove_window());
            }
        }));
    }

    // The frame.

    /// Brings every area in line with the daemon's bubbles, and steps them.
    fn follow_bubbles(
        &mut self,
        theme: &Theme,
        now: Instant,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let daemon = cx.daemon();
        let bubbles = daemon.bubbles().to_vec();
        let overflow = daemon.overflow().to_vec();
        let news = Duration::from_millis(daemon.bubble_stack().map_or(4000, |stack| stack.news_ms));
        let arrangements: Vec<Arrangement> = Area::ALL
            .iter()
            .map(|area| daemon.arrangement(*area))
            .collect();
        let mut running = false;
        let output = self.output.clone();
        let info = self.info.clone();
        for (index, area) in self.areas.iter_mut().enumerate() {
            let name = area.area;
            let input = AreaInput {
                specs: bubbles::pills_for(name, &bubbles),
                hidden: overflow
                    .iter()
                    .find(|entry| entry.area == name)
                    .map_or(0, |entry| entry.hidden),
                arrangement: arrangements[index],
                news,
                theme,
                info: &info,
                output: &output,
            };
            area.sync(input, now, window, cx);
            running |= area.advance(theme, now);
        }
        running
    }

    fn render_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let now = Instant::now();
        self.size = window.viewport_size();
        let (w, h) = (f32::from(self.size.width), f32::from(self.size.height));
        let flags = self.flags(cx);
        self.follow_layer(&flags, window, cx);
        self.follow_modal(&flags, window, cx);
        self.flags = flags.clone();
        let covered_here = self.covered_here(cx);

        // The overlay, then what the island shows once it is ready.
        overlay::sync(
            &mut self.overlay,
            flags.activity.as_ref().filter(|_| flags.overlaid),
            &self.output,
            &self.info,
            window,
            cx,
        );
        let overlay_ready = self
            .overlay
            .as_ref()
            .is_some_and(|overlay| overlay.ready(cx));
        self.island.follow(self.moving, overlay_ready, window, cx);
        if self.island.drop_hover && !cx.has_active_drag() {
            self.island.drop_hover = false;
            cx.daemon().command("drop", "hover", ["off"]);
        }

        // Mode changes morph every shape.
        let (attached_to, barred_to) = mode_targets(&theme);
        let morph = theme.duration(350.);
        self.attached.set(attached_to, morph, Easing::OutCubic, now);
        self.barred.set(barred_to, morph, Easing::OutCubic, now);
        let attached = self.attached.value(now);
        let barred = self.barred.value(now);
        let margin = f32::from(theme.margin) * (1. - attached);
        let spacing: f32 = theme.spacing.into();
        let idle: f32 = theme.idle_height.into();
        let side = margin + f32::from(theme.space_small) * barred;
        let at_bottom = theme.anchor == EdgeAnchor::Bottom;
        let edge_y = if at_bottom { h - margin } else { margin };

        let mut running = self.follow_bubbles(&theme, now, window, cx);
        running |= self.island.advance(&theme, now);
        if self.island.take_released() {
            crate::heap::trim_soon(cx);
        }

        // The areas' rows, then where each sits.
        let host = area_index(theme.island_area);
        let island_shown = self.island.shown();
        let island_size = (self.island.width(), self.island.height());
        for (index, area) in self.areas.iter_mut().enumerate() {
            let island = (index == host && island_shown).then_some(island_size);
            let row = area.row(island, &theme, now);
            area.y = if at_bottom {
                edge_y - row.height
            } else {
                edge_y
            };
        }
        let center_width = self.areas[2].layout.width;
        let center_x = (w - center_width) / 2.;
        for (index, area) in self.areas.iter_mut().enumerate() {
            let width = area.layout.width;
            area.x = match index {
                0 => side,
                1 => {
                    (if center_width > 0. {
                        center_x - spacing
                    } else {
                        (w - spacing) / 2.
                    }) - width
                }
                2 => center_x,
                3 => {
                    if center_width > 0. {
                        center_x + center_width + spacing
                    } else {
                        (w + spacing) / 2.
                    }
                }
                _ => w - width - side,
            };
        }
        let island_x = self.areas[host].x + self.areas[host].island_x();
        let island_y = if at_bottom {
            edge_y - island_size.1
        } else {
            edge_y
        };
        let island_box = IslandBox {
            x: island_x,
            y: island_y,
            width: island_size.0,
            height: island_size.1,
            radius: self.island.radius(&theme),
            shown: island_shown,
        };

        // The areas set to "island" that have bubbles to merge: the
        // island's shape reaches out to them.
        let joined: Vec<usize> = (0..5)
            .filter(|index| {
                let area = &self.areas[*index];
                area.arrangement == Arrangement::Island && area.has_merged()
            })
            .collect();
        self.island_merged.set(
            if !joined.is_empty() && island_shown {
                1.
            } else {
                0.
            },
            morph,
            Easing::OutCubic,
            now,
        );
        let island_flat = barred.max(self.island_merged.value(now));

        // The Spans: around the island and its areas, then around each
        // merged area that doesn't join it.
        let mut span_targets: Vec<(bool, f32, f32, Option<IslandBox>)> = Vec::new();
        {
            let mut starts: Vec<f32> = Vec::new();
            let mut ends: Vec<f32> = Vec::new();
            if island_shown {
                starts.push(island_x);
                ends.push(island_x + island_size.0);
            }
            for index in &joined {
                let (start, end) = self.areas[*index].span(now);
                starts.push(self.areas[*index].x + start);
                ends.push(self.areas[*index].x + end);
            }
            let shown = !joined.is_empty();
            let start = starts.iter().copied().fold(f32::INFINITY, f32::min);
            let end = ends.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            span_targets.push((
                shown,
                if shown { start } else { 0. },
                if shown { end } else { 0. },
                Some(island_box),
            ));
        }
        let island_span = (span_targets[0].0, span_targets[0].1, span_targets[0].2);
        for index in 0..5 {
            let area = &self.areas[index];
            let absorbed = island_span.0
                && !joined.contains(&index)
                && area.occupied()
                && area.x >= island_span.1 - 0.5
                && area.x + area.layout.width <= island_span.2 + 0.5;
            let (start, end) = area.span(now);
            span_targets.push((
                area.has_merged() && !absorbed && !joined.contains(&index),
                area.x + start,
                area.x + end,
                None,
            ));
            self.areas[index].absorbed = absorbed;
        }
        for (span, (shown, start, end, island)) in self.spans.iter_mut().zip(span_targets) {
            span.opacity.set(
                if shown { 1. - barred } else { 0. },
                morph,
                Easing::OutCubic,
                now,
            );
            running |= span.opacity.running(now);
            let geometry = SpanGeometry {
                start,
                end,
                strip_near: margin,
                thickness: idle,
                island,
                attached,
                left_side: if start < 0.5 {
                    attached * (1. - barred)
                } else {
                    0.
                },
                right_side: if end > w - 0.5 {
                    attached * (1. - barred)
                } else {
                    0.
                },
                flip_y: at_bottom,
                ear_radius: theme.ear_radius.into(),
                max_radius: theme.max_radius.into(),
                window_height: h,
            };
            let visible = !geometry.is_empty() && span.opacity.value(now) > 0. && !covered_here;
            span.geometry = visible.then_some(geometry);
        }

        // Under a fullscreen window the island draws only what belongs over
        // it: not the bar, the bubbles, or what it showed before.
        let shown = self.island.activity();
        let island_over_fullscreen = shown
            .is_some_and(|shown| shown.modal || shown.overlay.is_some() || shown.over_fullscreen)
            || cx
                .daemon()
                .state("widgets")
                .and_then(|state| state.get("editing"))
                .and_then(Value::as_bool)
                == Some(true);
        let island_visible = !covered_here || island_over_fullscreen || self.lingering;
        let island_opacity = self.island.opacity(now)
            * if covered_here && !island_over_fullscreen {
                0.
            } else {
                1.
            };
        let host_area = &self.areas[host];
        let island_outline = Outline {
            radius: island_box.radius,
            attached,
            side_attached: if host_area.on_side() {
                attached * (1. - barred)
            } else {
                0.
            },
            flip_x: theme.island_area == Area::Right,
            flip_y: at_bottom,
        };
        let look = PillLook {
            attached,
            flat: barred,
            at_bottom,
            max_radius: theme.max_radius.into(),
        };

        // Regions: what takes clicks, and what blurs.
        let bar_shown = theme.mode == Mode::Bar && !covered_here;
        let mut pills: Vec<(f32, f32, f32, f32, Outline)> = Vec::new();
        if !covered_here {
            for area in &self.areas {
                pills.extend(area.pill_boxes(&look, &theme, now));
            }
        }
        let island_geometry = island_outline.geometry(island_box.width, island_box.height, &theme);
        let island_region = (island_shown && island_visible)
            .then(|| island_geometry.region(island_box.x, island_box.y, 0.));
        let mut input: Vec<Bounds<Pixels>> = Vec::new();
        let mut blur: Vec<(Bounds<Pixels>, Pixels)> = Vec::new();
        if bar_shown {
            let y = if at_bottom { h - idle } else { 0. };
            input.push(Bounds::new(point(px(0.), px(y)), size(px(w), px(idle))));
            let blur_y = if at_bottom { y + 1. } else { 0. };
            blur.push((
                Bounds::new(point(px(0.), px(blur_y)), size(px(w), px(idle - 1.))),
                px(0.),
            ));
        }
        self.hits.clear();
        if let Some(region) = island_region.filter(|region| !region.is_empty()) {
            input.push(region.bounds());
            self.hits.push(region.bounds());
            let inset = island_geometry.region(island_box.x, island_box.y, 1.);
            blur.extend(inset.rounded_rects());
            for ear in island_geometry.ears() {
                for rect in ear.rects(point(island_box.x, island_box.y), 4) {
                    blur.push((rect, px(0.)));
                }
            }
        }
        for (x, y, pw, ph, outline) in &pills {
            let corners = outline.geometry(*pw, *ph, &theme).corners();
            let region = Region::new(*x, *y, *pw, *ph, corners, 0.);
            if region.is_empty() {
                continue;
            }
            input.push(region.bounds());
            self.hits.push(region.bounds());
            blur.extend(Region::new(*x, *y, *pw, *ph, corners, 1.).rounded_rects());
        }
        for span in &self.spans {
            if let Some(geometry) = &span.geometry {
                let region = geometry.strip_region(0.);
                if !region.is_empty() {
                    input.push(region.bounds());
                    blur.extend(geometry.strip_region(1.).rounded_rects());
                }
            }
        }
        let wanted = if flags.covering && !DragOut::active(cx) {
            None
        } else {
            Some(input)
        };
        if self.input_region.as_ref() != Some(&wanted) {
            window.set_input_region(wanted.as_deref());
            self.input_region = Some(wanted);
        }
        if self.blur_region.as_ref() != Some(&blur) {
            window.set_blur_region(Some(&blur));
            self.blur_region = Some(blur);
        }

        // Windows make room for the idle island and the bubbles.
        let zone = margin.round() as i32 + idle as i32;
        self.follow_reserve(zone, at_bottom, cx);
        let awake = cx
            .daemon()
            .state("power")
            .and_then(|state| state.get("awake"))
            .and_then(Value::as_bool)
            == Some(true);
        if awake != self.idle_inhibit {
            self.idle_inhibit = awake;
            window.set_idle_inhibit(awake);
        }

        running |= self.attached.running(now)
            || self.barred.running(now)
            || self.island_merged.running(now);
        if running {
            window.request_animation_frame();
        } else {
            mochi_ui_kit::perf::end_burst(window.window_handle().window_id());
        }

        // The drawing, back to front.
        let mut layers: Vec<AnyElement> = Vec::new();
        if flags.covering {
            layers.push(
                div()
                    .id("outside")
                    .absolute()
                    .inset_0()
                    .on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                        this.clicked_outside(event, cx);
                    }))
                    .on_aux_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                        this.clicked_outside(event, cx);
                    }))
                    .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                        this.scrolled(event, cx);
                    }))
                    .into_any_element(),
            );
        }
        if let Some(overlay) = &self.overlay {
            layers.push(
                div()
                    .id("overlay")
                    .absolute()
                    .inset_0()
                    .occlude()
                    .child(overlay.view())
                    .into_any_element(),
            );
        }
        if barred > 0. && !covered_here {
            let geometry = BarGeometry {
                width: w,
                height: h,
                thickness: idle,
                island: island_box,
                flip_y: at_bottom,
                ear_radius: theme.ear_radius.into(),
            };
            layers.push(
                bar_shape(geometry)
                    .color(theme.background.opacity(barred))
                    .border(theme.border.opacity(barred))
                    .shadow(theme.shadow.opacity(barred))
                    .into_any_element(),
            );
        }
        for span in &self.spans {
            if let Some(geometry) = span.geometry {
                let opacity = span.opacity.value(now);
                layers.push(
                    span_shape(geometry)
                        .color(theme.background.opacity(opacity))
                        .border(theme.border.opacity(opacity))
                        .shadow(theme.shadow.opacity(opacity))
                        .into_any_element(),
                );
            }
        }
        if !covered_here {
            for index in [0, 2, 1, 3, 4] {
                let elements = self.areas[index].render(index, &look, &theme, now, cx);
                layers.extend(elements);
            }
        }
        if island_visible {
            layers.push(self.render_island(
                island_box,
                island_outline,
                island_flat,
                island_opacity,
                &theme,
                now,
                cx,
            ));
        }
        div()
            .id("island-window")
            .relative()
            .size_full()
            .children(layers)
            .into_any_element()
    }

    /// The island: shadow, shape, the views, and its own clicks, hover,
    /// keys and file drops.
    #[allow(clippy::too_many_arguments)]
    fn render_island(
        &self,
        island_box: IslandBox,
        outline: Outline,
        flat: f32,
        opacity: f32,
        theme: &Theme,
        now: Instant,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let drop = self.island.drop_hover;
        let output = self.output.clone();
        let drop_enabled = cx.daemon().has_module("drop");
        let views = island::on_escape(
            div()
                .id("island-views")
                .key_context("Island")
                .track_focus(&self.island.focus)
                .absolute()
                .inset_0()
                .overflow_hidden()
                .children(self.island.slots(now)),
            output.clone(),
        );
        // In bar mode the shape shows only for files held over it.
        let shape_opacity = if drop { 1. } else { 1. - flat };
        let border = if drop { theme.accent } else { theme.border };
        let mut element = div()
            .id("island")
            .absolute()
            .left(px(island_box.x))
            .top(px(island_box.y))
            .w(px(island_box.width))
            .h(px(island_box.height))
            .opacity(opacity.clamp(0., 1.))
            .children(chrome::shadow(island_box.radius, 1. - flat, theme))
            .children(chrome::shape(
                outline,
                theme.background,
                border,
                shape_opacity,
                theme,
            ))
            .child(views)
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                this.island.set_hovered(*hovered, cx);
            }))
            // Left click expands or collapses, or goes to the module.
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                let daemon = cx.daemon();
                daemon.event_for(this.island.activity(), EventKind::Click, &this.output);
            }))
            // Right click closes the activity.
            .on_aux_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                cx.stop_propagation();
                if let ClickEvent::Mouse(mouse) = event
                    && mouse.up.button == MouseButton::Right
                {
                    let daemon = cx.daemon();
                    daemon.event_for(this.island.activity(), EventKind::Dismiss, &this.output);
                }
            }));
        if drop_enabled {
            // Files dragged over the island go to the drop module: it says
            // where to let go, then offers what to do with them.
            element = element
                .on_drag_move::<ExternalPaths>(cx.listener(
                    |this, event: &gpui::DragMoveEvent<ExternalPaths>, _, cx| {
                        let over = event.bounds.contains(&event.event.position);
                        if over != this.island.drop_hover {
                            this.island.drop_hover = over;
                            let state = if over { "on" } else { "off" };
                            cx.daemon().command("drop", "hover", [state]);
                            cx.notify();
                        }
                    },
                ))
                .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                    this.island.drop_hover = false;
                    let files: Vec<String> = paths
                        .paths()
                        .iter()
                        .map(|path| file_url(&path.to_string_lossy()))
                        .collect();
                    if files.is_empty() {
                        cx.daemon().command("drop", "hover", ["off"]);
                    } else {
                        cx.daemon().command("drop", "files", [files.join("\n")]);
                    }
                    cx.notify();
                }));
        }
        element.into_any_element()
    }

    /// Keeps the edge reserve's zone and edge in line with the island's.
    fn follow_reserve(&mut self, zone: i32, at_bottom: bool, cx: &mut Context<Self>) {
        let Some(reserve) = self.reserve else {
            return;
        };
        if self.reserve_zone == Some(zone) {
            return;
        }
        self.reserve_zone = Some(zone);
        let output = self.output.clone();
        cx.defer(move |cx| {
            let flipped = reserve
                .update(cx, |reserve, window, _| {
                    reserve.set_zone(zone, window);
                    reserve.at_bottom != at_bottom
                })
                .unwrap_or(false);
            if flipped {
                crate::shell::reopen_reserve(&output, at_bottom, zone, cx);
            }
        });
    }
}

impl Render for IslandWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.frames.frame(&self.output, cx);
        self.render_frame(window, cx)
    }
}

/// `attached` and `barred` for the theme's mode.
fn mode_targets(theme: &Theme) -> (f32, f32) {
    let attached = if matches!(theme.mode, Mode::Notch | Mode::Bar) {
        1.
    } else {
        0.
    };
    let barred = if theme.mode == Mode::Bar { 1. } else { 0. };
    (attached, barred)
}

fn area_index(area: Area) -> usize {
    Area::ALL.iter().position(|have| *have == area).unwrap_or(2)
}

/// A gpui scroll as Qt's wheel angles: 120 a notch, positive away from the
/// user. gpui gives 3 lines a notch, and touchpad pixels three times the
/// compositor's units, which Qt reports as 12 eighths of a degree each.
fn qt_angle(delta: ScrollDelta) -> Scroll {
    match delta {
        ScrollDelta::Lines(lines) => Scroll {
            x: (lines.x * 40.) as f64,
            y: (lines.y * 40.) as f64,
        },
        ScrollDelta::Pixels(pixels) => Scroll {
            x: (f32::from(pixels.x) * 4.) as f64,
            y: (f32::from(pixels.y) * 4.) as f64,
        },
    }
}

/// A path as a `file://` URL, each segment percent-encoded as
/// `encodeURIComponent` does.
fn file_url(path: &str) -> String {
    let segments: Vec<String> = path
        .split('/')
        .map(|segment| {
            let mut out = String::new();
            for byte in segment.bytes() {
                if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) {
                    out.push(byte as char);
                } else {
                    out.push_str(&format!("%{byte:02X}"));
                }
            }
            out
        })
        .collect();
    format!("file://{}", segments.join("/"))
}

/// Opens the island's window on `display`, as big as the monitor.
pub(crate) fn open(
    output: SharedString,
    display: DisplayId,
    bounds: Bounds<Pixels>,
    cx: &mut App,
) -> Task<anyhow::Result<WindowHandle<IslandWindow>>> {
    let options = WindowOptions {
        titlebar: None,
        display_id: Some(display),
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin: point(px(0.), px(0.)),
            size: bounds.size,
        })),
        window_background: WindowBackgroundAppearance::Transparent,
        focus: false,
        show: true,
        kind: WindowKind::LayerShell(LayerShellOptions {
            namespace: "mochi-island".into(),
            layer: Layer::Top,
            anchor: Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT,
            // Ignores reserved space: it starts at the screen edge even under
            // another bar, and covers the whole screen for an overlay.
            exclusive_zone: Some(px(-1.)),
            keyboard_interactivity: KeyboardInteractivity::None,
            ..Default::default()
        }),
        // Shell surfaces never become the active window: without this gpui
        // would hold them to 30 frames a second.
        inactive_frame_interval: None,
        ..Default::default()
    };
    cx.open_window(options, move |window, cx| {
        mochi_ui_kit::perf::watch_first_frame(
            window.window_handle().window_id(),
            format!("the island on {output}"),
        );
        window.set_input_region(Some(&[]));
        cx.new(|cx| IslandWindow::new(output, window, cx))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_urls_encode_like_qt() {
        assert_eq!(file_url("/home/me/a b.png"), "file:///home/me/a%20b.png");
        assert_eq!(file_url("/tmp/été"), "file:///tmp/%C3%A9t%C3%A9");
    }

    #[test]
    fn a_wheel_notch_is_120() {
        let scroll = qt_angle(ScrollDelta::Lines(point(0., 3.)));
        assert_eq!((scroll.x, scroll.y), (0., 120.));
    }
}
