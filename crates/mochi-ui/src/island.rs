//! The island (`Island.qml`, `IslandLoader.qml`): two view slots that take
//! turns, and a size that follows the view in front with Qt's spring.
//!
//! A new view loads into the hidden slot, the island springs to its size,
//! the old view fades out and the new one fades in after `fade_delay`. The
//! same activity, or a keyed replacement of it in the same view, only gets
//! the new payload, so a volume OSD moves its bar instead of reloading.
//!
//! The island is part of its window's model ([`crate::island_window`]): the
//! window places it and reads its size for the input and blur regions.
//! QML's 0.94 scale on the entering slot is dropped: divs have no transform.

use std::time::Instant;

use gpui::{
    AnyElement, App, Entity, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _,
    RetainAllImageCache, SharedString, Styled as _, Window, div, image_cache,
};
use mochi_ui_kit::daemon::{Activity, EventKind};
use mochi_ui_kit::{
    ActiveTheme as _, AnyMochiView, Daemon, DaemonExt as _, Slot, Theme, ViewInit, WindowInfo,
};

use crate::anim::{Easing, QtSpring, Tween};
use mochi_ui_kit::measure::{Measure, measured};

/// One of the two slots (`IslandLoader.qml`).
struct Loader {
    content: Option<Loaded>,
    /// 1 while it is the slot in front, after `fade_delay`; 0 behind.
    opacity: Tween,
}

struct Loaded {
    view: AnyMochiView,
    measure: Measure,
    /// The images the view draws (app icons, pictures), decoded for it
    /// alone: they leave memory and the GPU atlas with the view, instead of
    /// staying in GPUI's app-wide asset cache for the life of the process.
    images: Entity<RetainAllImageCache>,
}

/// The island's state. See the module docs.
pub(crate) struct Island {
    output: SharedString,
    info: WindowInfo,
    /// The activity on screen, or `None` when the daemon shows nothing.
    activity: Option<Activity>,
    loaders: [Loader; 2],
    front: usize,
    width: QtSpring,
    height: QtSpring,
    /// `shown ? 1 : 0`, over `fade_in`.
    opacity: Tween,
    /// The pointer is over the island.
    hovered: bool,
    /// Files are held over it, for the drop module.
    pub(crate) drop_hover: bool,
    /// The views' focus scope: Escape that no view takes closes the
    /// activity.
    pub(crate) focus: FocusHandle,
    /// A view was dropped since the window last asked: see
    /// [`Island::take_released`].
    released: bool,
}

impl Island {
    pub(crate) fn new(output: SharedString, info: WindowInfo, cx: &mut App) -> Self {
        let idle: f32 = cx.theme().idle_height.into();
        let loader = || Loader {
            content: None,
            opacity: Tween::new(0.),
        };
        Self {
            output,
            info,
            activity: None,
            loaders: [loader(), loader()],
            front: 0,
            width: QtSpring::new(idle, 0.25),
            height: QtSpring::new(idle, 0.25),
            opacity: Tween::new(0.),
            hovered: false,
            drop_hover: false,
            focus: cx.focus_handle(),
            released: false,
        }
    }

    /// Whether a view was dropped since the last call, so the window can
    /// give the memory it freed back to the system.
    pub(crate) fn take_released(&mut self) -> bool {
        std::mem::take(&mut self.released)
    }

    pub(crate) fn activity(&self) -> Option<&Activity> {
        self.activity.as_ref()
    }

    pub(crate) fn shown(&self) -> bool {
        self.activity.is_some()
    }

    /// Shows what the daemon shows on this monitor, unless it must wait:
    /// while the window moves over a fullscreen window (`holding`), or for
    /// the overlay of the next activity to be ready.
    pub(crate) fn follow(
        &mut self,
        holding: bool,
        overlay_ready: bool,
        window: &mut Window,
        cx: &mut App,
    ) {
        let assigned = cx.daemon().activity_for(&self.output).cloned();
        let waiting = holding
            || (assigned.as_ref().is_some_and(|next| next.overlay.is_some()) && !overlay_ready);
        if waiting || assigned == self.activity {
            return;
        }
        self.present(assigned, window, cx);
    }

    fn present(&mut self, next: Option<Activity>, window: &mut Window, cx: &mut App) {
        let previous = self.activity.take();
        let since = cx.daemon().presented_at().unwrap_or_else(Instant::now);
        let Some(next) = next else {
            self.leave(previous.as_ref(), None, cx);
            if mochi_ui_kit::perf::enabled() {
                let window_id = window.window_handle().window_id();
                mochi_ui_kit::perf::begin_burst(
                    window_id,
                    format!("{} closes", self.output),
                    since,
                );
            }
            return;
        };
        let front = &self.loaders[self.front];
        let continues = previous
            .as_ref()
            .is_some_and(|previous| continues(previous, &next));
        let started = Instant::now();
        let how = match (&front.content, continues) {
            (Some(loaded), true) => {
                loaded.view.set_payload(&next.payload, window, cx);
                "new payload"
            }
            _ => {
                self.load(&next, window, cx);
                "built"
            }
        };
        if mochi_ui_kit::perf::enabled() {
            let label = format!(
                "{} {}/{} ({how} in {:.2} ms)",
                self.output,
                next.module,
                next.view,
                mochi_ui_kit::perf::ms(started.elapsed())
            );
            mochi_ui_kit::perf::begin_burst(window.window_handle().window_id(), label, since);
        }
        self.activity = Some(next.clone());
        // The daemon ignores events for activities that are gone, so a new
        // one has to hear that the pointer is already over the island.
        self.leave(previous.as_ref(), Some(&next), cx);
        if self.hovered
            && previous
                .as_ref()
                .is_none_or(|previous| previous.id != next.id)
        {
            cx.daemon()
                .event_for(Some(&next), EventKind::HoverEnter, &self.output);
        }
    }

    /// An activity the island stops showing while the pointer is over it
    /// is no longer hovered.
    fn leave(&self, previous: Option<&Activity>, next: Option<&Activity>, cx: &App) {
        let Some(previous) = previous else {
            return;
        };
        if self.hovered && next.is_none_or(|next| next.id != previous.id) {
            cx.daemon()
                .event_for(Some(previous), EventKind::HoverLeave, &self.output);
        }
    }

    /// Builds the next view in the hidden slot and swaps the slots. The
    /// registry never fails: a view it can't build is a placeholder.
    fn load(&mut self, next: &Activity, window: &mut Window, cx: &mut App) {
        let init = ViewInit {
            module: next.module.clone().into(),
            view: next.view.clone().into(),
            slot: Slot::Island,
            output: Some(self.output.clone()),
            window: self.info.clone(),
        };
        let view = crate::build_view(&next.module, &next.view, &next.payload, init, window, cx);
        let images = RetainAllImageCache::new(cx);
        let theme = cx.theme();
        let now = Instant::now();
        let back = 1 - self.front;
        self.loaders[back].content = Some(Loaded {
            view,
            measure: Measure::default(),
            images,
        });
        self.loaders[back].opacity.set_after(
            1.,
            theme.fade_delay,
            theme.fade_in,
            Easing::OutCubic,
            now,
        );
        self.loaders[self.front]
            .opacity
            .set(0., theme.fade_out, Easing::OutCubic, now);
        self.front = back;
    }

    /// Steps the animations to `now` and drops a slot that faded out.
    /// Returns whether anything still moves.
    pub(crate) fn advance(&mut self, theme: &Theme, now: Instant) -> bool {
        let idle: f32 = theme.idle_height.into();
        let surface: f32 = theme.surface_height.into();
        let front = &self.loaders[self.front];
        let size = match &front.content {
            Some(loaded) => loaded
                .measure
                .get()
                .map(|size| (f32::from(size.width), f32::from(size.height))),
            None => Some((idle, idle)),
        };
        // A view not measured yet keeps the island where it is for a frame.
        if let Some((width, height)) = size {
            self.width.set(width, theme.reduced_motion, now);
            self.height
                .set(height.min(surface), theme.reduced_motion, now);
        }
        self.width.advance(theme.spring, theme.damping, now);
        self.height.advance(theme.spring, theme.damping, now);
        self.opacity.set(
            if self.shown() { 1. } else { 0. },
            theme.fade_in,
            Easing::Linear,
            now,
        );
        let back = 1 - self.front;
        if self.loaders[back].content.is_some() && self.loaders[back].opacity.value(now) <= 0. {
            self.loaders[back].content = None;
            self.released = true;
        }
        self.width.running()
            || self.height.running()
            || self.opacity.running(now)
            || self
                .loaders
                .iter()
                .any(|loader| loader.content.is_some() && loader.opacity.running(now))
    }

    pub(crate) fn width(&self) -> f32 {
        self.width.value()
    }

    pub(crate) fn height(&self) -> f32 {
        self.height.value()
    }

    /// `shown ? 1 : 0`, eased.
    pub(crate) fn opacity(&self, now: Instant) -> f32 {
        self.opacity.value(now)
    }

    /// The radius of the corners away from any edge.
    pub(crate) fn radius(&self, theme: &Theme) -> f32 {
        let max: f32 = theme.max_radius.into();
        (self.height() / 2.).min(self.width() / 2.).min(max)
    }

    /// The pointer came over the island or left it.
    pub(crate) fn set_hovered(&mut self, hovered: bool, cx: &mut App) {
        if hovered == self.hovered {
            return;
        }
        self.hovered = hovered;
        let kind = if hovered {
            EventKind::HoverEnter
        } else {
            EventKind::HoverLeave
        };
        cx.daemon()
            .event_for(self.activity.as_ref(), kind, &self.output);
        // Where a view's own buttons send their events.
        if hovered {
            Daemon::set_pointed_output(Some(&self.output), cx);
        } else {
            Daemon::release_pointed_output(&self.output, cx);
        }
    }

    /// While the island holds the keyboard: the focus goes into the views,
    /// unless a view already took it, so Escape always arrives.
    pub(crate) fn take_keys(&self, window: &mut Window, cx: &mut App) {
        if !self.focus.contains_focused(window, cx) {
            window.focus(&self.focus, cx);
        }
    }

    /// The two slots' views, the one behind first, each centered in the
    /// island and at its own opacity.
    pub(crate) fn slots(&self, now: Instant) -> Vec<AnyElement> {
        let back = 1 - self.front;
        [back, self.front]
            .into_iter()
            .filter_map(|index| {
                let loader = &self.loaders[index];
                let loaded = loader.content.as_ref()?;
                Some(
                    div()
                        .id(("island-slot", index))
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .opacity(loader.opacity.value(now))
                        .child(measured(
                            // In place of the plain `div().flex_none()` around
                            // the view: the same style, so the same layout.
                            image_cache(loaded.images.clone())
                                .flex_none()
                                .child(loaded.view.clone()),
                            &loaded.measure,
                        ))
                        .into_any_element(),
                )
            })
            .collect()
    }
}

/// The same activity, or a keyed replacement of it, in the same view.
pub(crate) fn continues(previous: &Activity, next: &Activity) -> bool {
    if previous.module != next.module || previous.view != next.view {
        return false;
    }
    previous.id == next.id || (next.key.is_some() && next.key == previous.key)
}

gpui::actions!(island, [FocusNext, FocusPrev]);

/// Tab and Shift+Tab move the keyboard focus through the island's controls,
/// as `activeFocusOnTab` items do in QML.
pub(crate) fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        gpui::KeyBinding::new("tab", FocusNext, Some("Island")),
        gpui::KeyBinding::new("shift-tab", FocusPrev, Some("Island")),
    ]);
}

/// Escape that no view used closes the activity, and Tab moves the focus.
pub(crate) fn on_escape(
    element: gpui::Stateful<gpui::Div>,
    output: SharedString,
) -> gpui::Stateful<gpui::Div> {
    element
        .on_action(|_: &FocusNext, window, cx| window.focus_next(cx))
        .on_action(|_: &FocusPrev, window, cx| window.focus_prev(cx))
        .on_key_down(move |event, _, cx| {
            if event.keystroke.key == "escape" {
                let daemon = cx.daemon();
                daemon.event_for(daemon.activity_for(&output), EventKind::Dismiss, &output);
                cx.stop_propagation();
            }
        })
}

#[cfg(test)]
mod tests {
    use mochi_ui_kit::daemon::{Activity, ActivityId};
    use serde_json::json;

    use super::*;

    fn activity(id: u64, module: &str, view: &str, key: Option<&str>) -> Activity {
        Activity {
            id: ActivityId(id),
            module: module.into(),
            view: view.into(),
            payload: json!({}),
            expanded: false,
            expandable: false,
            key: key.map(str::to_owned),
            modal: false,
            overlay: None,
            output: None,
            outside: false,
            over_fullscreen: false,
        }
    }

    #[test]
    fn a_keyed_replacement_continues_in_the_same_view() {
        let a = activity(1, "osd", "Volume", Some("volume"));
        assert!(continues(&a, &activity(1, "osd", "Volume", None)));
        assert!(continues(&a, &activity(2, "osd", "Volume", Some("volume"))));
        assert!(!continues(&a, &activity(2, "osd", "Volume", None)));
        assert!(!continues(
            &a,
            &activity(1, "osd", "Brightness", Some("volume"))
        ));
        assert!(!continues(
            &a,
            &activity(1, "media", "Volume", Some("volume"))
        ));
    }
}
