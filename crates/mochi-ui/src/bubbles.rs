//! The five bubble areas (`BubbleArea.qml`), their pills (`Pill.qml`) and the
//! tooltip beside a bubble (`BubbleTip.qml`).
//!
//! An area is a row of pills, left to right, with room for the island when
//! it sits there. Consecutive bubbles with the same group share a pill. The
//! area lays its pills out apart, merged into one shape (drawn by the
//! window as a `Span`), stacked (the most important in front, two peeking
//! out behind it, fanned out under the pointer), or merged with the island.
//!
//! Pills and the views in them keep their place by key (`Lists.js`), so a
//! bubble's view gets new payloads in place, and pills and views animate in
//! and out. Divs can't scale, so a pill's grow-in and a stack's smaller
//! peeks scale only the pill's shape and shadow; the views in it fade
//! instead.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::anim::{Easing, QtSpring, Tween};
use crate::chrome::{self, Outline};
use crate::island_window::IslandWindow;
use crate::measured::{Measure, measured};
use gpui::{
    AnyElement, App, Bounds, Context, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, SharedString, StatefulInteractiveElement as _, Styled as _, Task,
    Window, div, point, px, size,
};
use mochi_ui_kit::daemon::{Area, Arrangement, Bubble};
use mochi_ui_kit::lists::{self, Row};
use mochi_ui_kit::{
    ActiveTheme as _, AnyMochiView, DaemonExt as _, Slot, Theme, ViewInit, WindowInfo,
};

/// How far the pills behind a stack's front one peek out.
const PEEK: f32 = 8.;
/// What a small bubble view is about as wide and tall as.
const SMALL_VIEW: f32 = 26.;
/// Leaving a stack folds it this much later.
const FOLDING: Duration = Duration::from_millis(400);

/// One pill as the daemon's bubbles make it: consecutive bubbles of an area
/// with the same group.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PillSpec {
    pub key: String,
    pub group: Option<String>,
    pub bubbles: Vec<Bubble>,
    pub apart: bool,
}

/// The pills of `area`, in order (`BubbleArea.pills`).
pub(crate) fn pills_for(area: Area, bubbles: &[Bubble]) -> Vec<PillSpec> {
    let mut pills: Vec<PillSpec> = Vec::new();
    for bubble in bubbles.iter().filter(|bubble| bubble.area == area) {
        if let Some(last) = pills.last_mut()
            && bubble.group.is_some()
            && last.group == bubble.group
        {
            last.bubbles.push(bubble.clone());
            continue;
        }
        let key = match &bubble.group {
            Some(group) => format!("group/{group}"),
            None => lists::bubble_key(bubble),
        };
        pills.push(PillSpec {
            key,
            group: bubble.group.clone(),
            bubbles: vec![bubble.clone()],
            apart: false,
        });
    }
    for pill in &mut pills {
        pill.apart = pill.bubbles.iter().all(|bubble| bubble.apart);
    }
    pills
}

/// One bubble's view in a pill.
struct ViewSlot {
    /// The bubble now, or the last one while it leaves.
    bubble: Bubble,
    view: AnyMochiView,
    measure: Measure,
    leaving: bool,
    width: Tween,
    opacity: Tween,
    /// When a leaving view's room has closed.
    closing_at: Option<Instant>,
}

/// One pill.
pub(crate) struct Pill {
    /// The last bubbles it had, shown while it leaves.
    bubbles: Vec<Bubble>,
    rows: Vec<Row>,
    slots: HashMap<String, ViewSlot>,
    width: QtSpring,
    /// Grows in and shrinks away.
    scale: Tween,
    opacity: Tween,
    exiting: bool,
    gone_at: Option<Instant>,
    /// In the deck, from the deck's left.
    x: Tween,
    placed: bool,
    /// Smaller behind the front of a stack.
    stack_scale: Tween,
    z: i32,
    hovered: bool,
    /// The highlight under the pointer in bar mode.
    highlight: Tween,
}

impl Pill {
    fn new(now: Instant, theme: &Theme, idle: f32) -> Self {
        let mut scale = Tween::new(0.6);
        scale.set(1., theme.fade_in, Easing::OutBack, now);
        let mut opacity = Tween::new(0.);
        opacity.set(1., theme.fade_in, Easing::Linear, now);
        Self {
            bubbles: Vec::new(),
            rows: Vec::new(),
            slots: HashMap::new(),
            width: QtSpring::new(idle, 0.25),
            scale,
            opacity,
            exiting: false,
            gone_at: None,
            x: Tween::new(0.),
            placed: false,
            stack_scale: Tween::new(1.),
            z: 0,
            hovered: false,
            highlight: Tween::new(0.),
        }
    }

    fn wide(&self) -> bool {
        self.bubbles.iter().any(|bubble| bubble.wide)
    }

    fn spacing(&self) -> f32 {
        // design: Pill.qml's row spacing, 12 between wide views and 4 between small ones
        if self.wide() { 12. } else { 4. }
    }

    fn inset(&self, theme: &Theme) -> f32 {
        let idle: f32 = theme.idle_height.into();
        if self.wide() {
            theme.padding.into()
        } else {
            ((idle - SMALL_VIEW) / 2.).max(4.)
        }
    }

    /// `implicitWidth`: the views' row and the inset on each side, never
    /// narrower than a circle.
    fn implicit_width(&self, theme: &Theme, now: Instant) -> f32 {
        let idle: f32 = theme.idle_height.into();
        let views: f32 = self
            .rows
            .iter()
            .filter_map(|row| self.slots.get(&row.key))
            .map(|slot| slot.width.value(now))
            .sum();
        let gaps = self.rows.len().saturating_sub(1) as f32 * self.spacing();
        let row = if self.rows.is_empty() {
            0.
        } else {
            views + gaps
        };
        idle.max(row + self.inset(theme) * 2.)
    }

    /// Keeps its own background in a merged area.
    fn apart(&self, merging: bool) -> bool {
        merging && !self.bubbles.is_empty() && self.bubbles.iter().all(|bubble| bubble.apart)
    }

    fn exit(&mut self, exiting: bool, theme: &Theme, now: Instant) {
        if exiting == self.exiting {
            return;
        }
        self.exiting = exiting;
        let easing = if exiting {
            Easing::InBack
        } else {
            Easing::OutBack
        };
        let to = if exiting { 0.6 } else { 1. };
        self.scale.set(to, theme.fade_in, easing, now);
        self.opacity.set(
            if exiting { 0. } else { 1. },
            theme.fade_in,
            Easing::Linear,
            now,
        );
        self.gone_at = exiting.then(|| now + theme.fade_in);
    }

    /// Brings the views in line with `bubbles`: new ones build, gone ones
    /// fade and close up, the rest get their payloads in place.
    fn sync(
        &mut self,
        bubbles: &[Bubble],
        build: &mut dyn FnMut(&Bubble, &mut Window, &mut App) -> AnyMochiView,
        theme: &Theme,
        now: Instant,
        window: &mut Window,
        cx: &mut App,
    ) {
        if !bubbles.is_empty() {
            self.bubbles = bubbles.to_vec();
        }
        let keys: Vec<String> = self.bubbles.iter().map(lists::bubble_key).collect();
        let live: Vec<&String> = if bubbles.is_empty() {
            Vec::new()
        } else {
            keys.iter().collect()
        };
        lists::sync(&mut self.rows, &live);
        for row in &self.rows {
            let bubble = self
                .bubbles
                .iter()
                .find(|bubble| lists::bubble_key(bubble) == row.key);
            match (self.slots.get_mut(&row.key), bubble) {
                (Some(slot), Some(bubble)) if !row.leaving => {
                    if slot.bubble.payload != bubble.payload {
                        slot.view.set_payload(&bubble.payload, window, cx);
                    }
                    slot.bubble = bubble.clone();
                    if slot.leaving {
                        slot.leaving = false;
                        slot.closing_at = None;
                        slot.opacity.set(1., theme.fade_in, Easing::Linear, now);
                    }
                }
                (Some(slot), _) => {
                    if !slot.leaving {
                        slot.leaving = true;
                        slot.opacity.set(0., theme.fade_in, Easing::Linear, now);
                        slot.closing_at = Some(now + theme.move_);
                    }
                }
                (None, Some(bubble)) => {
                    let view = build(bubble, window, cx);
                    let mut opacity = Tween::new(0.);
                    opacity.set(1., theme.fade_in, Easing::Linear, now);
                    self.slots.insert(
                        row.key.clone(),
                        ViewSlot {
                            bubble: bubble.clone(),
                            view,
                            measure: Measure::default(),
                            leaving: false,
                            width: Tween::new(0.),
                            opacity,
                            closing_at: None,
                        },
                    );
                }
                (None, None) => {}
            }
        }
    }

    /// Drops views whose room has closed and steps the animations.
    fn advance(&mut self, theme: &Theme, now: Instant) -> bool {
        let closed: Vec<String> = self
            .slots
            .iter()
            .filter(|(_, slot)| slot.leaving && slot.closing_at.is_some_and(|at| at <= now))
            .map(|(key, _)| key.clone())
            .collect();
        for key in closed {
            lists::remove_left(&mut self.rows, &key);
            self.slots.remove(&key);
        }
        let mut running = false;
        for slot in self.slots.values_mut() {
            // No overshoot: it would make the width negative on the way to 0.
            let target = if slot.leaving {
                0.
            } else {
                slot.measure.width().unwrap_or(0.)
            };
            slot.width.set(target, theme.move_, Easing::OutCubic, now);
            running |= slot.width.running(now) || slot.opacity.running(now);
            running |= slot.closing_at.is_some();
        }
        let target = self.implicit_width(theme, now);
        self.width.set(target, theme.reduced_motion, now);
        self.width.advance(theme.spring, theme.damping, now);
        running
            || self.width.running()
            || self.scale.running(now)
            || self.opacity.running(now)
            || self.x.running(now)
            || self.stack_scale.running(now)
            || self.highlight.running(now)
            || self.gone_at.is_some()
    }

    fn place(&mut self, x: f32, theme: &Theme, now: Instant) {
        if self.placed {
            self.x.set(
                x,
                theme.move_,
                Easing::Bezier(theme.overshoot_points()),
                now,
            );
        } else {
            self.x.jump(x);
            self.placed = true;
        }
    }
}

/// What the window tells an area each frame.
pub(crate) struct AreaInput<'a> {
    pub specs: Vec<PillSpec>,
    pub hidden: u32,
    pub arrangement: Arrangement,
    pub news: Duration,
    pub theme: &'a Theme,
    pub info: &'a WindowInfo,
    pub output: &'a SharedString,
}

/// Where an area's parts sit in its row, from the row's left.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct RowLayout {
    pub width: f32,
    pub height: f32,
    pub island_x: Option<f32>,
    pub deck_x: f32,
    pub more_x: Option<f32>,
}

/// One area's state. See the module docs.
pub(crate) struct AreaState {
    pub area: Area,
    specs: Vec<PillSpec>,
    rows: Vec<Row>,
    pills: HashMap<String, Pill>,
    pub hidden: u32,
    pub arrangement: Arrangement,
    deck_width: Tween,
    /// 1 while merging or absorbed: the merged pills' backgrounds fade into
    /// the Span.
    merged: Tween,
    merge_start: Tween,
    merge_end: Tween,
    news_key: Option<String>,
    news_until: Option<Instant>,
    seen_news: Option<u64>,
    deck_hovered: bool,
    folding_until: Option<Instant>,
    timer: Option<Task<()>>,
    /// The "+N" pill.
    more: Pill,
    more_text: Measure,
    /// Set by the window: the island's shape reaches past this area without
    /// it joining.
    pub absorbed: bool,
    /// The last place the island's slot had, kept while the island hides.
    island_x: f32,
    /// This frame's row, set by the window.
    pub x: f32,
    pub y: f32,
    pub layout: RowLayout,
}

impl AreaState {
    pub(crate) fn new(area: Area, theme: &Theme) -> Self {
        let idle: f32 = theme.idle_height.into();
        let now = Instant::now();
        let mut more = Pill::new(now, theme, idle);
        more.scale.jump(1.);
        more.opacity.jump(1.);
        Self {
            area,
            specs: Vec::new(),
            rows: Vec::new(),
            pills: HashMap::new(),
            hidden: 0,
            arrangement: Arrangement::Apart,
            deck_width: Tween::new(0.),
            merged: Tween::new(0.),
            merge_start: Tween::new(0.),
            merge_end: Tween::new(0.),
            news_key: None,
            news_until: None,
            seen_news: None,
            deck_hovered: false,
            folding_until: None,
            timer: None,
            more,
            more_text: Measure::default(),
            absorbed: false,
            island_x: 0.,
            x: 0.,
            y: 0.,
            layout: RowLayout::default(),
        }
    }

    pub(crate) fn merging(&self) -> bool {
        matches!(self.arrangement, Arrangement::Merged | Arrangement::Island)
    }

    pub(crate) fn stacking(&self) -> bool {
        self.arrangement == Arrangement::Stacked
    }

    /// Anything shows here.
    pub(crate) fn occupied(&self) -> bool {
        !self.specs.is_empty() || (self.hidden > 0 && !self.stacking())
    }

    pub(crate) fn has_merged(&self) -> bool {
        self.merging() && self.specs.iter().any(|pill| !pill.apart)
    }

    pub(crate) fn on_side(&self) -> bool {
        matches!(self.area, Area::Left | Area::Right)
    }

    /// The island sits at the screen edge in the side areas and next to the
    /// center otherwise.
    fn island_at_end(&self) -> bool {
        matches!(self.area, Area::CenterLeft | Area::Right)
    }

    /// Pills that keep their own go away from the island's side: to the
    /// left in the two left areas. Peeks spread that way too.
    fn leftward(&self) -> bool {
        matches!(self.area, Area::Left | Area::CenterLeft)
    }

    fn fanned(&self, now: Instant) -> bool {
        !self.stacking() || self.deck_hovered || self.folding_until.is_some_and(|at| at > now)
    }

    /// Where the merged pills are, in the row's coordinates.
    pub(crate) fn span(&self, now: Instant) -> (f32, f32) {
        (
            self.layout.deck_x + self.merge_start.value(now),
            self.layout.deck_x + self.merge_end.value(now),
        )
    }

    /// The pill with fresh news, while it lasts, or else the most important.
    fn front_key(&self, now: Instant) -> Option<String> {
        if let Some(key) = &self.news_key
            && self.news_until.is_some_and(|until| until > now)
            && self.specs.iter().any(|pill| &pill.key == key)
        {
            return Some(key.clone());
        }
        let mut best: Option<(&str, u8)> = None;
        for pill in &self.specs {
            let priority = pill
                .bubbles
                .iter()
                .map(|bubble| bubble.priority)
                .max()
                .unwrap_or(0);
            if best.is_none_or(|(_, have)| priority > have) {
                best = Some((&pill.key, priority));
            }
        }
        best.map(|(key, _)| key.to_owned())
    }

    /// Wakes the window at `at`, for the news and folding timers.
    fn wake_at(&mut self, at: Instant, cx: &mut Context<IslandWindow>) {
        let wait = at.saturating_duration_since(Instant::now());
        self.timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        }));
    }

    /// Brings the pills in line with the daemon's bubbles.
    pub(crate) fn sync(
        &mut self,
        input: AreaInput,
        now: Instant,
        window: &mut Window,
        cx: &mut Context<IslandWindow>,
    ) {
        let theme = input.theme;
        let idle: f32 = theme.idle_height.into();
        self.hidden = input.hidden;
        self.arrangement = input.arrangement;
        if input.specs != self.specs {
            self.specs = input.specs;
            let keys: Vec<&String> = self.specs.iter().map(|pill| &pill.key).collect();
            lists::sync(&mut self.rows, &keys);
            // The pill whose news went up since the last look comes forward.
            let mut latest = self.seen_news;
            let mut key = None;
            for pill in &self.specs {
                for bubble in &pill.bubbles {
                    if latest.is_none_or(|seen| bubble.news > seen) {
                        latest = Some(bubble.news);
                        key = Some(pill.key.clone());
                    }
                }
            }
            if let Some(key) = key
                && self.seen_news.is_some()
                && self.stacking()
            {
                let until = now + input.news;
                self.news_key = Some(key);
                self.news_until = Some(until);
                self.wake_at(until, cx);
            }
            self.seen_news = Some(self.seen_news.max(latest).unwrap_or(0));
        }
        let fanned = self.fanned(now);
        let info = input.info;
        let output = input.output;
        let mut build = |bubble: &Bubble, window: &mut Window, cx: &mut App| {
            let init = ViewInit {
                module: bubble.module.clone().into(),
                view: bubble.view.clone().into(),
                slot: Slot::Bubble { wide: bubble.wide },
                output: Some(output.clone()),
                window: info.clone(),
            };
            crate::build_view(
                &bubble.module,
                &bubble.view,
                &bubble.payload,
                init,
                window,
                cx,
            )
        };
        for row in &self.rows {
            let pill = self
                .pills
                .entry(row.key.clone())
                .or_insert_with(|| Pill::new(now, theme, idle));
            let current = self
                .specs
                .iter()
                .find(|spec| spec.key == row.key)
                .map(|spec| spec.bubbles.as_slice())
                .unwrap_or(&[]);
            let leaving = row.leaving;
            if leaving != pill.exiting {
                pill.exit(leaving, theme, now);
                // In a row it goes under the pills that slide over its
                // place; in a stack it stays on top while it shrinks.
                if leaving && fanned {
                    pill.z = -1;
                }
            }
            if current != pill.bubbles.as_slice() || current.is_empty() {
                pill.sync(current, &mut build, theme, now, window, cx);
            }
        }
    }

    /// Drops pills that finished leaving, lays the deck out (`deck.layout`),
    /// and steps the animations. Returns whether anything still moves.
    pub(crate) fn advance(&mut self, theme: &Theme, now: Instant) -> bool {
        let gone: Vec<String> = self
            .pills
            .iter()
            .filter(|(_, pill)| pill.gone_at.is_some_and(|at| at <= now))
            .map(|(key, _)| key.clone())
            .collect();
        for key in gone {
            lists::remove_left(&mut self.rows, &key);
            self.pills.remove(&key);
        }
        if self.news_until.is_some_and(|until| until <= now) {
            self.news_key = None;
            self.news_until = None;
        }
        if self.folding_until.is_some_and(|until| until <= now) {
            self.folding_until = None;
        }

        let mut running = false;
        for pill in self.pills.values_mut() {
            running |= pill.advance(theme, now);
        }
        self.lay_out(theme, now);

        let target = if self.merging() || self.absorbed {
            1.
        } else {
            0.
        };
        self.merged
            .set(target, theme.duration(350.), Easing::OutCubic, now);

        // The "+N" count.
        let idle: f32 = theme.idle_height.into();
        let text = self.more_text.width().unwrap_or(0.);
        // design: Pill.qml's "+N" pill, 8 pixels either side of the count
        self.more
            .width
            .set(idle.max(text + 16.), theme.reduced_motion, now);
        self.more.width.advance(theme.spring, theme.damping, now);

        running
            || self.more.width.running()
            || self.deck_width.running(now)
            || self.merged.running(now)
            || self.merge_start.running(now)
            || self.merge_end.running(now)
    }

    /// `deck.layout`: places the pills in a row or a stack and sets the
    /// deck's width and the merged run's ends.
    fn lay_out(&mut self, theme: &Theme, now: Instant) {
        let spacing: f32 = theme.spacing.into();
        let overshoot = Easing::Bezier(theme.overshoot_points());
        let merging = self.merging();
        let items: Vec<String> = self
            .rows
            .iter()
            .filter(|row| self.pills.get(&row.key).is_some_and(|pill| !pill.exiting))
            .map(|row| row.key.clone())
            .collect();
        if self.fanned(now) {
            let (merged, apart): (Vec<&String>, Vec<&String>) = items
                .iter()
                .partition(|key| !self.pills[*key].apart(merging));
            let row: Vec<&String> = if !merging {
                items.iter().collect()
            } else if self.leftward() {
                apart.into_iter().chain(merged).collect()
            } else {
                merged.into_iter().chain(apart).collect()
            };
            let mut x = 0.;
            let mut start: Option<f32> = None;
            let mut end = 0.;
            for key in row {
                let Some(pill) = self.pills.get_mut(key) else {
                    continue;
                };
                pill.place(x, theme, now);
                pill.z = 0;
                pill.stack_scale.set(1., theme.move_, Easing::OutCubic, now);
                pill.opacity.set(1., theme.fade_in, Easing::Linear, now);
                let width = pill.implicit_width(theme, now);
                if merging && !pill.apart(merging) {
                    start.get_or_insert(x);
                    end = x + width;
                }
                x += width + spacing;
            }
            self.deck_width
                .set((x - spacing).max(0.), theme.move_, overshoot, now);
            self.merge_start
                .set(start.unwrap_or(0.).max(0.), theme.move_, overshoot, now);
            self.merge_end.set(
                if start.is_none() { 0. } else { end },
                theme.move_,
                overshoot,
                now,
            );
            return;
        }
        let front_key = self.front_key(now);
        let Some(front) = items
            .iter()
            .find(|key| Some(*key) == front_key.as_ref())
            .or(items.first())
            .cloned()
        else {
            return;
        };
        let behind: Vec<&String> = items.iter().filter(|key| **key != front).collect();
        let peeking = behind.len().min(2) as f32;
        let front_width = self.pills[&front].implicit_width(theme, now);
        let total = front_width + PEEK * peeking;
        self.deck_width.set(total, theme.move_, overshoot, now);
        let sign = if self.leftward() { -1. } else { 1. };
        let centre = if self.leftward() {
            total - front_width / 2.
        } else {
            front_width / 2.
        };
        let count = behind.len() as i32;
        let placements: Vec<(String, f32, i32, f32, f32)> = behind
            .iter()
            .enumerate()
            .map(|(index, key)| {
                let depth = (index + 1).min(2) as f32;
                let width = self.pills[*key].implicit_width(theme, now);
                (
                    (*key).clone(),
                    centre + sign * PEEK * depth - width / 2.,
                    count - index as i32,
                    1. - 0.12 * depth,
                    if index < 2 { 1. - 0.3 * depth } else { 0. },
                )
            })
            .collect();
        if let Some(pill) = self.pills.get_mut(&front) {
            pill.place(centre - front_width / 2., theme, now);
            pill.z = count + 1;
            pill.stack_scale.set(1., theme.move_, Easing::OutCubic, now);
            pill.opacity.set(1., theme.fade_in, Easing::Linear, now);
        }
        for (key, x, z, scale, opacity) in placements {
            if let Some(pill) = self.pills.get_mut(&key) {
                pill.place(x, theme, now);
                pill.z = z;
                pill.stack_scale
                    .set(scale, theme.move_, Easing::OutCubic, now);
                pill.opacity
                    .set(opacity, theme.fade_in, Easing::Linear, now);
            }
        }
    }

    /// The row's parts, left to right: the island's slot, the deck, the
    /// "+N" pill. `island` is the island's size when it sits here.
    pub(crate) fn row(
        &mut self,
        island: Option<(f32, f32)>,
        theme: &Theme,
        now: Instant,
    ) -> RowLayout {
        let spacing: f32 = theme.spacing.into();
        let idle: f32 = theme.idle_height.into();
        let deck = self.deck_width.value(now);
        let more = (self.hidden > 0 && !self.stacking()).then(|| self.more.width.value());
        // (width, height, which part)
        let mut parts: Vec<(f32, f32, u8)> = Vec::new();
        let at_end = self.island_at_end();
        if let Some((w, h)) = island
            && !at_end
        {
            parts.push((w, h, 0));
        }
        if deck > 0.5 {
            parts.push((deck, idle, 1));
        }
        if let Some(width) = more {
            parts.push((width, idle, 2));
        }
        if let Some((w, h)) = island
            && at_end
        {
            parts.push((w, h, 0));
        }
        let mut layout = RowLayout::default();
        let mut x = 0.;
        for (width, height, part) in &parts {
            match part {
                0 => {
                    self.island_x = x;
                    layout.island_x = Some(x);
                }
                1 => layout.deck_x = x,
                _ => layout.more_x = Some(x),
            }
            layout.height = layout.height.max(*height);
            x += width + spacing;
        }
        layout.width = (x - spacing).max(0.);
        self.layout = layout;
        layout
    }

    /// Where the island's slot is in the row, or was when it last showed.
    pub(crate) fn island_x(&self) -> f32 {
        self.island_x
    }

    /// The pills' boxes in window coordinates, for the input and blur
    /// regions: (x, y, width, height, outline).
    pub(crate) fn pill_boxes(
        &self,
        look: &PillLook,
        theme: &Theme,
        now: Instant,
    ) -> Vec<(f32, f32, f32, f32, Outline)> {
        let idle: f32 = theme.idle_height.into();
        let y = self.pill_y(look.at_bottom, idle);
        let mut boxes: Vec<(f32, f32, f32, f32, Outline)> = self
            .rows
            .iter()
            .filter(|row| !row.leaving)
            .filter_map(|row| self.pills.get(&row.key))
            .map(|pill| {
                let x = self.x + self.layout.deck_x + pill.x.value(now);
                let w = pill.width.value();
                (
                    x,
                    y,
                    w,
                    idle,
                    self.outline(pill_x_in_row(self, pill, now), w, idle, look),
                )
            })
            .collect();
        if let Some(more_x) = self.layout.more_x {
            let w = self.more.width.value();
            boxes.push((
                self.x + more_x,
                y,
                w,
                idle,
                self.outline(more_x, w, idle, look),
            ));
        }
        boxes
    }

    fn pill_y(&self, at_bottom: bool, idle: f32) -> f32 {
        if at_bottom {
            self.y + self.layout.height - idle
        } else {
            self.y
        }
    }

    /// In notch mode, whatever is outermost in a side area touches that
    /// side of the screen too.
    fn touches_side(&self, x_in_row: f32, width: f32, attached: f32) -> f32 {
        if !self.on_side() {
            return 0.;
        }
        let outermost = match self.area {
            Area::Left => x_in_row < 0.5,
            _ => x_in_row + width > self.layout.width - 0.5,
        };
        if outermost { attached } else { 0. }
    }

    fn outline(&self, x_in_row: f32, width: f32, height: f32, look: &PillLook) -> Outline {
        let max = look.max_radius;
        Outline {
            radius: (height / 2.).min(width / 2.).min(max),
            attached: look.attached,
            side_attached: self.touches_side(x_in_row, width, look.attached),
            flip_x: self.area == Area::Right,
            flip_y: look.at_bottom,
        }
    }

    /// The pills, the deck's hover area and the "+N" pill, in window
    /// coordinates, back to front.
    pub(crate) fn render(
        &self,
        index: usize,
        look: &PillLook,
        theme: &Theme,
        now: Instant,
        cx: &mut Context<IslandWindow>,
    ) -> Vec<AnyElement> {
        let idle: f32 = theme.idle_height.into();
        let y = self.pill_y(look.at_bottom, idle);
        let mut out = Vec::new();
        let deck_width = self.deck_width.value(now);
        if self.stacking() && deck_width > 0.5 {
            out.push(
                div()
                    .id(("deck", index))
                    .absolute()
                    .left(px(self.x + self.layout.deck_x))
                    .top(px(y))
                    .w(px(deck_width))
                    .h(px(idle))
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        this.deck_hovered(index, *hovered, cx);
                    }))
                    .into_any_element(),
            );
        }
        let merging = self.merging();
        let mut order: Vec<(&String, &Pill)> = self
            .rows
            .iter()
            .filter_map(|row| self.pills.get_key_value(&row.key))
            .collect();
        order.sort_by_key(|(_, pill)| pill.z);
        for (key, pill) in order {
            let x_in_row = pill_x_in_row(self, pill, now);
            let width = pill.width.value();
            let flat = look.flat.max(if pill.apart(merging) && !self.absorbed {
                0.
            } else {
                self.merged.value(now)
            });
            let outline = self.outline(x_in_row, width, idle, look);
            out.push(render_pill(
                PillBox {
                    id: SharedString::from(format!("pill-{index}-{key}")),
                    x: self.x + x_in_row,
                    y,
                    width,
                    height: idle,
                    outline,
                    flat,
                    scale: pill.scale.value(now) * pill.stack_scale.value(now),
                    opacity: pill.opacity.value(now),
                    highlight: pill.highlight.value(now),
                },
                theme,
                pill_views(index, key, pill, now, cx),
                cx.listener({
                    let key = key.clone();
                    move |this, hovered: &bool, _, cx| this.pill_hovered(index, &key, *hovered, cx)
                }),
            ));
        }
        if let Some(more_x) = self.layout.more_x {
            let width = self.more.width.value();
            let area = self.area;
            let count = div()
                .text_color(theme.muted)
                .text_size(theme.text_body)
                .font_family(theme.font_family.clone())
                .font_weight(FontWeight::SEMIBOLD)
                .whitespace_nowrap()
                .child(format!("+{}", self.hidden));
            let content = div()
                .id(("more", index))
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    cx.daemon().overflow_click(area);
                })
                .child(measured(div().flex_none().child(count), &self.more_text))
                .into_any_element();
            out.push(render_pill(
                PillBox {
                    id: SharedString::from(format!("more-{index}")),
                    x: self.x + more_x,
                    y,
                    width,
                    height: idle,
                    outline: self.outline(more_x, width, idle, look),
                    flat: look.flat,
                    scale: 1.,
                    opacity: 1.,
                    highlight: 0.,
                },
                theme,
                vec![content],
                |_, _, _| {},
            ));
        }
        out
    }

    pub(crate) fn set_deck_hovered(&mut self, hovered: bool, cx: &mut Context<IslandWindow>) {
        if !self.stacking() || hovered == self.deck_hovered {
            return;
        }
        self.deck_hovered = hovered;
        if !hovered {
            let until = Instant::now() + FOLDING;
            self.folding_until = Some(until);
            self.wake_at(until, cx);
        }
    }

    /// The pointer came over a pill or left it.
    pub(crate) fn set_pill_hovered(&mut self, key: &str, hovered: bool, theme: &Theme) {
        let now = Instant::now();
        if let Some(pill) = self.pills.get_mut(key) {
            pill.hovered = hovered;
            pill.highlight.set(
                if hovered { 1. } else { 0. },
                theme.fast,
                Easing::Linear,
                now,
            );
        }
    }

    /// The bubble of view `view_key` in pill `pill_key`, while it is shown.
    pub(crate) fn bubble(&self, pill_key: &str, view_key: &str) -> Option<&Bubble> {
        let slot = self.pills.get(pill_key)?.slots.get(view_key)?;
        (!slot.leaving).then_some(&slot.bubble)
    }

    /// Where view `view_key` of pill `pill_key` is in the window: the
    /// views' row is centered in the pill.
    pub(crate) fn view_bounds(
        &self,
        pill_key: &str,
        view_key: &str,
        theme: &Theme,
        now: Instant,
    ) -> Option<Bounds<Pixels>> {
        let pill = self.pills.get(pill_key)?;
        let idle: f32 = theme.idle_height.into();
        let at_bottom = theme.anchor == mochi_protocol::Anchor::Bottom;
        let y = self.pill_y(at_bottom, idle);
        let spacing = pill.spacing();
        let widths: Vec<(&String, f32)> = pill
            .rows
            .iter()
            .filter_map(|row| Some((&row.key, pill.slots.get(&row.key)?.width.value(now))))
            .collect();
        let row: f32 = widths.iter().map(|(_, width)| width).sum::<f32>()
            + widths.len().saturating_sub(1) as f32 * spacing;
        let mut x = self.x + pill_x_in_row(self, pill, now) + (pill.width.value() - row) / 2.;
        for (key, width) in widths {
            if key == view_key {
                return Some(Bounds::new(point(px(x), px(y)), size(px(width), px(idle))));
            }
            x += width + spacing;
        }
        None
    }
}

/// How the window draws pills this frame.
pub(crate) struct PillLook {
    pub attached: f32,
    /// 1 in bar mode.
    pub flat: f32,
    pub at_bottom: bool,
    pub max_radius: f32,
}

fn pill_x_in_row(area: &AreaState, pill: &Pill, now: Instant) -> f32 {
    area.layout.deck_x + pill.x.value(now)
}

struct PillBox {
    id: SharedString,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    outline: Outline,
    flat: f32,
    scale: f32,
    opacity: f32,
    highlight: f32,
}

/// One pill: shadow, shape, the highlight under the pointer in bar mode,
/// and its views.
fn render_pill(
    pill: PillBox,
    theme: &Theme,
    views: Vec<AnyElement>,
    on_hover: impl Fn(&bool, &mut Window, &mut App) + 'static,
) -> AnyElement {
    // The shape scales about the pill's center.
    let scale = pill.scale.max(0.);
    let (w, h) = (pill.width * scale, pill.height * scale);
    let (dx, dy) = ((pill.width - w) / 2., (pill.height - h) / 2.);
    let flat = pill.flat.clamp(0., 1.);
    let shape = div()
        .absolute()
        .left(px(dx))
        .top(px(dy))
        .w(px(w))
        .h(px(h))
        .children(chrome::shadow(
            pill.outline.radius * scale,
            1. - flat,
            theme,
        ))
        .children(chrome::shape(
            Outline {
                radius: pill.outline.radius * scale,
                ..pill.outline
            },
            theme.background,
            theme.border,
            1. - flat,
            theme,
        ));
    let highlight = (pill.highlight * flat > 0.).then(|| {
        div()
            .absolute()
            .inset(theme.space_tiny)
            .rounded_full()
            .bg(theme.highlight)
            .opacity(pill.highlight * flat)
    });
    div()
        .id(pill.id)
        .absolute()
        .left(px(pill.x))
        .top(px(pill.y))
        .w(px(pill.width))
        .h(px(pill.height))
        .opacity(pill.opacity.clamp(0., 1.))
        .on_hover(on_hover)
        .child(shape)
        .children(highlight)
        .child(
            div()
                .absolute()
                .left(px(dx))
                .top(px(dy))
                .w(px(w))
                .h(px(h))
                .overflow_hidden()
                .child(
                    div()
                        .absolute()
                        .left(px(-dx))
                        .top(px(-dy))
                        .w(px(pill.width))
                        .h(px(pill.height))
                        .flex()
                        .items_center()
                        .justify_center()
                        .children(views),
                ),
        )
        .into_any_element()
}

/// The views of one pill in a row, each in a slot that closes up as it
/// leaves. A click on a slot, or half the gap beside it, clicks the bubble.
fn pill_views(
    index: usize,
    pill_key: &str,
    pill: &Pill,
    now: Instant,
    cx: &mut Context<IslandWindow>,
) -> Vec<AnyElement> {
    let spacing = pill.spacing();
    let row = div()
        .flex()
        .flex_row()
        .flex_none()
        .h_full()
        .gap(px(spacing))
        .children(pill.rows.iter().filter_map(|row| {
            let slot = pill.slots.get(&row.key)?;
            let bubble = slot.bubble.id;
            let leaving = slot.leaving;
            let hover_key = (pill_key.to_owned(), row.key.clone());
            Some(
                div()
                    .id(SharedString::from(format!("{pill_key}/{}", row.key)))
                    .relative()
                    .flex_none()
                    .w(px(slot.width.value(now)))
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .opacity(slot.opacity.value(now))
                    .on_hover(cx.listener(move |this, hovered: &bool, window, cx| {
                        this.view_hovered(index, &hover_key.0, &hover_key.1, *hovered, window, cx);
                    }))
                    .child(
                        div()
                            .id("click")
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .left(px(-spacing / 2.))
                            .right(px(-spacing / 2.))
                            .when_click(!leaving, move |element| {
                                element.cursor_pointer().on_click(move |_, _, cx| {
                                    cx.stop_propagation();
                                    cx.daemon().bubble_click(bubble);
                                })
                            }),
                    )
                    .child(measured(
                        div().flex_none().child(slot.view.clone()),
                        &slot.measure,
                    ))
                    .into_any_element(),
            )
        }));
    vec![row.into_any_element()]
}

/// `when` for a stateful div, without importing `FluentBuilder` everywhere.
trait WhenClick: Sized {
    fn when_click(self, condition: bool, f: impl FnOnce(Self) -> Self) -> Self {
        if condition { f(self) } else { self }
    }
}

impl WhenClick for gpui::Stateful<gpui::Div> {}

/// The tooltip beside a bubble (`BubbleTip.qml`): a line or two in a
/// rounded box, below the bubble or above it when the island sits at the
/// bottom.
pub(crate) struct Tip {
    text: SharedString,
}

impl Tip {
    pub(crate) fn new(text: SharedString) -> Self {
        Self { text }
    }
}

/// How wide a tooltip's text may get before it wraps.
pub(crate) const TIP_WIDTH: f32 = 300.;

impl gpui::Render for Tip {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        div()
            .size_full()
            .rounded(t.radius_field)
            .bg(t.background)
            .border_1()
            .border_color(t.border)
            .px(t.padding)
            .py(t.space_small)
            .text_color(t.foreground)
            .text_size(t.text_caption)
            .font_family(t.font_family.clone())
            .child(self.text.clone())
    }
}

/// The size a tooltip for `text` needs.
pub(crate) fn tip_size(text: &str, theme: &Theme, window: &mut Window) -> gpui::Size<Pixels> {
    let font = gpui::font(theme.font_family.clone());
    let font_size = theme.text_caption;
    let run = gpui::TextRun {
        len: text.len(),
        font,
        color: theme.foreground,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line_height = window.line_height();
    let lines = window
        .text_system()
        .shape_text(
            SharedString::from(text.to_owned()),
            font_size,
            &[run],
            Some(px(TIP_WIDTH)),
            None,
        )
        .map(|lines| lines.into_iter().collect::<Vec<_>>())
        .unwrap_or_default();
    let mut width = px(0.);
    let mut height = px(0.);
    for line in &lines {
        let size = line.size(line_height);
        width = width.max(size.width);
        height += size.height;
    }
    let padding: Pixels = theme.padding;
    let small: Pixels = theme.space_small;
    size(
        width.min(px(TIP_WIDTH)).ceil() + padding * 2. + px(2.),
        height.ceil() + small * 2. + px(2.),
    )
}

/// The anchor rectangle of a view's slot, for its tooltip.
pub(crate) fn tip_anchor(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
    Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
}

/// The payload a view's tooltip text comes from, for views of the `mochi`
/// module that say more than the bubble's own tooltip.
pub(crate) fn view_tooltip(bubble: &Bubble) -> Option<String> {
    if bubble.module == crate::mochi_views::MODULE && bubble.view == "DevBubble" {
        return Some(crate::mochi_views::dev_bubble_tooltip(&bubble.payload));
    }
    bubble.tooltip.clone()
}

#[cfg(test)]
mod tests {
    use mochi_ui_kit::daemon::BubbleId;
    use serde_json::json;

    use super::*;

    fn bubble(id: u64, area: Area, group: Option<&str>) -> Bubble {
        Bubble {
            id: BubbleId(id),
            module: "demo".into(),
            key: None,
            view: "Bubble".into(),
            wide: false,
            payload: json!({}),
            area,
            group: group.map(str::to_owned),
            priority: 0,
            news: 0,
            tooltip: None,
            apart: false,
        }
    }

    #[test]
    fn consecutive_bubbles_of_a_group_share_a_pill() {
        let bubbles = [
            bubble(1, Area::Left, Some("g")),
            bubble(2, Area::Left, Some("g")),
            bubble(3, Area::Left, None),
            bubble(4, Area::Left, Some("g")),
            bubble(5, Area::Right, None),
        ];
        let pills = pills_for(Area::Left, &bubbles);
        let keys: Vec<&str> = pills.iter().map(|pill| pill.key.as_str()).collect();
        assert_eq!(keys, ["group/g", "demo/#3/Bubble", "group/g"]);
        assert_eq!(pills[0].bubbles.len(), 2);
        assert!(!pills[0].apart);
    }

    #[test]
    fn a_pill_is_apart_when_every_bubble_is() {
        let mut a = bubble(1, Area::Center, Some("g"));
        a.apart = true;
        let mut b = bubble(2, Area::Center, Some("g"));
        b.apart = true;
        assert!(pills_for(Area::Center, &[a.clone(), b])[0].apart);
        assert!(!pills_for(Area::Center, &[a, bubble(3, Area::Center, Some("g"))])[0].apart);
    }
}
