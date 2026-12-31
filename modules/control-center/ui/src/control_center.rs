//! The control center's panel. A page of cards on a grid of equal rows, or
//! a page a module made, then a divider and the navbar. The control center
//! takes the height its content needs, up to its `height` setting and the
//! screen; what's taller scrolls. Each card sits in a frame the control
//! center draws, with its icon, title and a chevron when it opens a page. A
//! card spans `options.span` columns and `options.rows` rows; without
//! `rows`, it gets as many rows (one or two) as its view needs. A card
//! whose view is `hidden` leaves no gap. Every card and page comes from a
//! module's contribution; this view only lays them out.
//!
//! There are three kinds of pages. Those of cards are the home and the
//! user's own, the boards: the pencil edits the one shown, in `edit`. Those
//! of modules open from their card. All pages, in `all`, has every one, and
//! puts them in the navbar or takes them out. The navbar has the home, what
//! was put there, the page shown when it isn't among them, and All pages; a
//! tab moves by dragging it.

mod all;
mod arrange;
mod edit;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Bounds, ClickEvent, Context, DispatchPhase, Div, Entity, FocusHandle, Hsla,
    InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement as _, Pixels, Point, Render, ScrollHandle, Size,
    StatefulInteractiveElement as _, Styled as _, TextRun, Window, canvas, div, point, px, size,
};
use mochi_ui_kit::button::action_button;
use mochi_ui_kit::keys;
use mochi_ui_kit::measure::{Measure, measured};
use mochi_ui_kit::scroll::scroll_area;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{
    ActiveTheme as _, AnyMochiView, Daemon, DaemonExt as _, MochiView, Registry, Slot, Theme,
    TransitionExt as _, Value, ViewInit, ease, payload,
};
use serde::Deserialize;

use self::arrange::{
    ALL, Arrangement, Entry, HOME, Target, available, dropped, fitting, named, place,
};
use self::edit::{CardDrag, Draft};
use crate::MODULE;

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    /// `home`, `pages`, `board/name` for one of the user's own, or
    /// `module/id` for a module's.
    page: Option<String>,
    editing: bool,
    width: Option<f32>,
    height: Option<f32>,
}

/// The grid's columns.
const COLUMNS: usize = 3;
// design: the navbar is 52 pixels tall, its tabs 34, an open tab 28 wider
// than its icon and title, and a tab's icon 18
const NAVBAR: f32 = 52.;
const TAB: f32 = 34.;
const TAB_PADDING: f32 = 28.;
const TAB_ICON: f32 = 18.;
/// How far the pointer goes before a card or a tab moves with it.
const DRAG_START: f32 = 8.;

/// A view a module contributed, with its module's state as payload.
struct Hosted {
    key: String,
    view: AnyMochiView,
    given: Value,
    /// The view's own height, for a card that doesn't declare its rows.
    measure: Measure,
}

/// A tab being dragged along the navbar.
struct TabDrag {
    key: String,
    /// Where the tab was pressed, from its left edge.
    grab: f32,
    from: f32,
    pointer: f32,
    /// The pointer went far enough for it to be a drag and not a click.
    active: bool,
    /// The navbar's pages, with the tab where it would land.
    pages: Vec<String>,
    /// The tab it last went over, which moves once until it's left.
    over: Option<String>,
}

/// What the daemon offers and keeps, read once per render.
struct Model {
    /// Every card modules offer.
    offered: Vec<Entry>,
    /// Every page modules offer that can be reached now.
    pages: Vec<Entry>,
    layout: Arrangement,
    shown: Shown,
}

/// The page shown.
enum Shown {
    /// Cards: the home's or a board's, or those being arranged.
    Cards(Vec<String>),
    All,
    Module(Entry),
}

/// A card's place on the grid, in the cards' box.
#[derive(Clone)]
struct Placed {
    entry: Entry,
    bounds: Bounds<Pixels>,
}

/// The sizes the grid is made of.
#[derive(Clone, Copy)]
struct Grid {
    column: f32,
    tile: f32,
    gap: f32,
}

impl Grid {
    fn bounds(
        &self,
        (row, column): (usize, usize),
        (span, rows): (usize, usize),
    ) -> Bounds<Pixels> {
        let along = |cells: usize, each: f32| cells as f32 * each + (cells as f32 - 1.) * self.gap;
        Bounds::new(
            point(
                px(column as f32 * (self.column + self.gap)),
                px(row as f32 * (self.tile + self.gap)),
            ),
            size(px(along(span, self.column)), px(along(rows, self.tile))),
        )
    }
}

/// How a card looks.
#[derive(Clone, Copy, PartialEq)]
enum Face {
    /// On its page, with a chevron when it opens another.
    Rest { opens: bool, lit: bool },
    /// On the page being arranged.
    Kept,
    /// Below it, to add.
    Offered { lit: bool },
    /// Under the pointer.
    Lifted,
}

pub(crate) struct ControlCenter {
    payload: Payload,
    init: ViewInit,
    page: String,
    /// The page of cards being arranged.
    draft: Option<Draft>,
    /// The arrangement just sent, shown until the daemon's state has a
    /// version after this one.
    sent: Option<(u64, Arrangement)>,
    cards: HashMap<String, Hosted>,
    page_view: Option<Hosted>,
    watched: HashSet<String>,
    focus: FocusHandle,
    /// Renders left in which the panel takes the keyboard if nothing in it
    /// has it, as QML's `forceActiveFocus` once it's shown.
    take_focus: u8,
    scroll: ScrollHandle,
    body: Measure,
    /// What's above and below the body while arranging.
    above: Measure,
    below: Measure,
    /// What takes the keyboard for each card being arranged.
    card_focuses: HashMap<String, FocusHandle>,
    hovered_card: Option<String>,
    hovered_tab: Option<String>,
    card_drag: Option<CardDrag>,
    tab_drag: Option<TabDrag>,
    /// A drag just ended: the click of the same release isn't one.
    released: bool,
    /// Where the cards of the page are, from the last render.
    placed: Vec<Placed>,
    /// And the cards to add, while arranging.
    tray: Vec<Placed>,
    tray_scroll: ScrollHandle,
    /// Renders left in which the page scrolls to its end, where a card was
    /// just added.
    to_end: u8,
    /// Where the panel, the page's cards and those to add were drawn, and
    /// all the room of the latter.
    sheet: Rc<Cell<Bounds<Pixels>>>,
    page_box: Rc<Cell<Bounds<Pixels>>>,
    tray_box: Rc<Cell<Bounds<Pixels>>>,
    tray_zone: Rc<Cell<Bounds<Pixels>>>,
    /// Where the navbar and each of its tabs were drawn.
    bar_box: Rc<Cell<Bounds<Pixels>>>,
    tab_bounds: Rc<RefCell<HashMap<String, Bounds<Pixels>>>>,
}

fn entries(cx: &App, kind: &str) -> Vec<Entry> {
    cx.daemon()
        .offered(MODULE, kind)
        .into_iter()
        .map(Entry::from_contribution)
        .collect()
}

impl ControlCenter {
    /// The arrangement kept: the daemon's, or the one it was just sent.
    fn layout(&self, cx: &App) -> Arrangement {
        let daemon = cx.daemon();
        match &self.sent {
            Some((version, layout)) if *version == daemon.state_version(MODULE) => layout.clone(),
            _ => daemon.state(MODULE).map(payload).unwrap_or_default(),
        }
    }

    fn model(&self, cx: &App) -> Model {
        let offered = entries(cx, "card");
        let layout = self.layout(cx);
        let pages: Vec<Entry> = entries(cx, "page")
            .into_iter()
            .filter(|entry| available(cx.daemon().state(&entry.module)))
            .collect();
        let shown = if let Some(draft) = &self.draft {
            Shown::Cards(draft.on.clone())
        } else if self.page == ALL {
            Shown::All
        } else if let Some(board) = layout.board(&self.page) {
            Shown::Cards(board.cards.clone())
        } else if let Some(entry) = pages.iter().find(|entry| entry.key() == self.page) {
            Shown::Module(entry.clone())
        } else {
            Shown::Cards(layout.home(&offered))
        };
        Model {
            offered,
            pages,
            layout,
            shown,
        }
    }

    /// Shows a page, from its top.
    fn go(&mut self, page: &str) {
        if page != self.page {
            self.scroll.set_offset(point(px(0.), px(0.)));
            // What had the keyboard may go with the page it was on.
            self.take_focus = 3;
        }
        page.clone_into(&mut self.page);
        self.hovered_card = None;
    }

    /// Sends the daemon a change, and shows it already.
    fn send(&mut self, action: &str, args: &[String], layout: Arrangement, cx: &App) {
        let daemon = cx.daemon();
        self.sent = Some((daemon.state_version(MODULE), layout));
        daemon.command(MODULE, action, args.iter().cloned());
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let stroke = &event.keystroke;
        // Escape leaves editing; otherwise the island closes the panel.
        if stroke.key == "escape" && self.draft.is_some() {
            cx.stop_propagation();
            self.cancel();
            cx.notify();
        }
        // Ctrl+Tab goes along the navbar, and Ctrl+Shift+Tab back.
        if stroke.key == "tab" && stroke.modifiers.control && self.draft.is_none() {
            cx.stop_propagation();
            let tabs = self.tabs(&self.model(cx));
            let at = tabs.iter().position(|tab| tab.key() == self.page);
            let by = if stroke.modifiers.shift {
                tabs.len() - 1
            } else {
                1
            };
            let next = tabs[(at.unwrap_or(0) + by) % tabs.len()].key();
            self.go(&next);
            cx.notify();
        }
    }

    fn hosted_init(&self, entry: &Entry, slot: Slot) -> ViewInit {
        ViewInit {
            module: entry.module.clone().into(),
            view: entry.view.clone().into(),
            slot,
            output: self.init.output.clone(),
            window: self.init.window.clone(),
        }
    }

    /// Builds the views of new cards and of the page, hands the others their
    /// module's state when it changed, and drops what went.
    fn sync(&mut self, model: &Model, window: &mut Window, cx: &mut Context<Self>) {
        for entry in model.offered.iter().chain(&entries(cx, "page")) {
            if self.watched.insert(entry.module.clone()) {
                Daemon::watch_state(&entry.module, cx);
            }
        }
        let state = |module: &str, cx: &App| cx.daemon().state(module).cloned().unwrap_or_default();

        // While arranging a page every card shows, there or below.
        let wanted = match &model.shown {
            Shown::Cards(_) if self.draft.is_some() => model.offered.clone(),
            Shown::Cards(on) => named(&model.offered, on),
            _ => Vec::new(),
        };
        self.cards
            .retain(|key, _| wanted.iter().any(|entry| entry.key() == *key));
        for entry in &wanted {
            let given = state(&entry.module, cx);
            match self.cards.get_mut(&entry.key()) {
                Some(hosted) => {
                    if hosted.given != given {
                        hosted.view.set_payload(&given, window, cx);
                        hosted.given = given;
                    }
                }
                None => {
                    let init = self.hosted_init(entry, Slot::Card);
                    let view = host(&entry.module, &entry.view, &given, init, window, cx);
                    self.cards.insert(
                        entry.key(),
                        Hosted {
                            key: entry.key(),
                            view,
                            given,
                            measure: Measure::default(),
                        },
                    );
                }
            }
        }

        // A page is built fresh each time it's picked.
        let Shown::Module(entry) = &model.shown else {
            self.page_view = None;
            return;
        };
        let given = state(&entry.module, cx);
        match &mut self.page_view {
            Some(hosted) if hosted.key == entry.key() => {
                if hosted.given != given {
                    hosted.view.set_payload(&given, window, cx);
                    hosted.given = given;
                }
            }
            _ => {
                let init = self.hosted_init(entry, Slot::Page);
                let view = host(&entry.module, &entry.view, &given, init, window, cx);
                self.page_view = Some(Hosted {
                    key: entry.key(),
                    view,
                    given,
                    measure: Measure::default(),
                });
            }
        }
    }

    /// The columns and rows a card takes. One that has nothing to show while
    /// its page is arranged takes a single row.
    fn cells(&self, entry: &Entry, grid: Grid, t: &Theme, cx: &App) -> (usize, usize) {
        let hosted = self.cards.get(&entry.key());
        let rows = if hosted.is_some_and(|hosted| hosted.view.hidden(cx)) {
            1
        } else if let Some(rows) = entry.declared_rows() {
            rows
        } else {
            let view = hosted.and_then(|hosted| hosted.measure.height());
            let inset = f32::from(t.space_medium);
            if inset * 2. + heading(t) + view.unwrap_or(0.) > grid.tile {
                2
            } else {
                1
            }
        };
        (entry.span(COLUMNS), rows)
    }

    /// Places cards on the grid, each in the first place where its columns
    /// and rows are free, and says how tall they are in all.
    fn lay(&self, cards: Vec<Entry>, grid: Grid, t: &Theme, cx: &App) -> (Vec<Placed>, Pixels) {
        let sizes: Vec<(usize, usize)> = cards
            .iter()
            .map(|entry| self.cells(entry, grid, t, cx))
            .collect();
        let (cells, _) = place(&sizes, COLUMNS);
        let placed: Vec<Placed> = cards
            .into_iter()
            .zip(sizes)
            .zip(cells)
            .map(|((entry, size), cell)| Placed {
                entry,
                bounds: grid.bounds(cell, size),
            })
            .collect();
        let bottom = placed
            .iter()
            .map(|card| card.bounds.bottom())
            .fold(px(0.), Pixels::max);
        (placed, bottom)
    }

    // Dragging.

    fn pointer_moved(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        if self.card_drag.is_some() {
            self.card_moved(position);
            cx.notify();
        }
        if let Some(drag) = &mut self.tab_drag {
            drag.pointer = f32::from(position.x);
            drag.active |= (drag.pointer - drag.from).abs() >= DRAG_START;
            if drag.active {
                let bounds = self.tab_bounds.borrow();
                let width = bounds
                    .get(&drag.key)
                    .map_or(TAB, |own| own.size.width.into());
                let center = drag.pointer - drag.grab + width / 2.;
                let over = drag.pages.iter().find(|key| {
                    bounds.get(*key).is_some_and(|tab| {
                        (f32::from(tab.left())..f32::from(tab.right())).contains(&center)
                    })
                });
                let over = over.filter(|key| **key != drag.key).cloned();
                if let Some(target) = over.clone()
                    && over != drag.over
                {
                    drag.pages = dropped(&drag.pages, &drag.key, &Target::At(target));
                }
                drag.over = over;
            }
            cx.notify();
        }
    }

    fn pointer_released(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut dragged = false;
        if let Some(drag) = self.tab_drag.take()
            && drag.active
        {
            dragged = true;
            let mut layout = self.layout(cx);
            if layout.pages != drag.pages {
                layout.pages = drag.pages;
                self.send(
                    "arrange-pages",
                    &[layout.pages.join(",")],
                    layout.clone(),
                    cx,
                );
            }
        }
        dragged |= self.card_released(cx);
        if dragged {
            self.released = true;
            cx.defer_in(window, |this, _, _| this.released = false);
        }
        cx.notify();
    }
}

/// An element id for `key` among its kind.
fn keyed(kind: &str, key: &str) -> gpui::ElementId {
    gpui::ElementId::Name(format!("{kind}:{key}").into())
}

/// A card's heading, from its top to its view.
fn heading(t: &Theme) -> f32 {
    f32::from(t.text_caption) + f32::from(t.space_small) * 2.
}

/// Builds `(module, view)` through the shell's registry.
fn host(
    module: &str,
    view: &str,
    payload: &Value,
    init: ViewInit,
    window: &mut Window,
    cx: &mut App,
) -> AnyMochiView {
    mochi_ui_kit::registry::build_view(module, view, payload, init, window, cx)
}

/// Listens to the pointer anywhere while something is dragged.
fn drag_listener(this: Entity<ControlCenter>) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |_, _, window, _| {
            let moving = this.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase == DispatchPhase::Bubble {
                    moving.update(cx, |this, cx| this.pointer_moved(event.position, cx));
                }
            });
            let releasing = this.clone();
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble && event.button == MouseButton::Left {
                    releasing.update(cx, |this, cx| this.pointer_released(window, cx));
                }
            });
        },
    )
    .absolute()
    .size_0()
}

/// Records where the element it's in is, in the window.
fn located(place: &Rc<Cell<Bounds<Pixels>>>) -> impl IntoElement + use<> {
    let place = place.clone();
    canvas(move |bounds, _, _| place.set(bounds), |_, (), _, _| ())
        .absolute()
        .inset_0()
}

impl MochiView for ControlCenter {
    fn new(value: &Value, init: ViewInit, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Daemon::watch_session(cx);
        Daemon::watch_state(MODULE, cx);
        let payload: Payload = payload(value);
        let take_focus = if init.slot == Slot::Island { 3 } else { 0 };
        let mut view = Self {
            page: payload.page.clone().unwrap_or_else(|| HOME.to_owned()),
            payload,
            init,
            draft: None,
            sent: None,
            cards: HashMap::new(),
            page_view: None,
            watched: HashSet::new(),
            focus: cx.focus_handle(),
            take_focus,
            scroll: ScrollHandle::new(),
            body: Measure::default(),
            above: Measure::default(),
            below: Measure::default(),
            card_focuses: HashMap::new(),
            hovered_card: None,
            hovered_tab: None,
            card_drag: None,
            tab_drag: None,
            released: false,
            placed: Vec::new(),
            tray: Vec::new(),
            tray_scroll: ScrollHandle::new(),
            to_end: 0,
            sheet: Rc::default(),
            page_box: Rc::default(),
            tray_box: Rc::default(),
            tray_zone: Rc::default(),
            bar_box: Rc::default(),
            tab_bounds: Rc::default(),
        };
        if view.payload.editing {
            view.edit(window, cx);
        }
        view
    }

    // `mochi ipc control-center open <page>` while it's open switches pages,
    // and `edit` starts arranging one.
    fn set_payload(&mut self, value: &Value, window: &mut Window, cx: &mut Context<Self>) {
        self.payload = payload(value);
        self.draft = None;
        self.card_drag = None;
        let page = self.payload.page.clone();
        self.go(page.as_deref().unwrap_or(HOME));
        if self.payload.editing {
            self.edit(window, cx);
        }
        cx.notify();
    }
}

impl Render for ControlCenter {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.take_focus > 0 {
            self.take_focus -= 1;
            if !self.focus.contains_focused(window, cx) {
                cx.defer_in(window, |this, window, cx| window.focus(&this.focus, cx));
            }
        }
        let model = self.model(cx);
        self.sync(&model, window, cx);
        self.scroll_with_drag(window);
        let this = cx.entity();
        let me = cx.entity_id();
        // The small grey text reads on the cards whatever the theme.
        let t = cx.theme().legible();

        let width = self.payload.width.unwrap_or(860.); // design: the panel's default width
        let margin = f32::from(t.space_large);
        let gap = f32::from(t.space_medium);
        let inner = width - margin * 2.;
        let grid = Grid {
            column: (inner - gap * (COLUMNS as f32 - 1.)) / COLUMNS as f32,
            tile: t.tile_height.into(),
            gap,
        };
        let screen = window
            .display(cx)
            .map_or(1080., |display| f32::from(display.bounds().size.height));
        let editing = self.draft.is_some();
        // While arranging, the page's name is above the body and the cards
        // to add are below.
        let around = if editing {
            let of = |measure: &Measure| measure.height().unwrap_or(0.);
            of(&self.above) + of(&self.below)
        } else {
            0.
        };
        // What the body shares the island's tallest size with.
        let rest = margin + f32::from(t.margin + t.space_medium) + 1. + NAVBAR + around;
        // design: the body is 240 pixels tall at least, or enough for a row
        // and the next one's start, 480 by default, and 220 pixels short of
        // the screen
        let least = if editing { grid.tile * 1.5 } else { 240. };
        let tallest = self
            .payload
            .height
            .unwrap_or(480.)
            .min(screen - 220. - around)
            .min(f32::from(t.surface_height) - rest)
            .max(least);
        if self.to_end > 0 {
            self.to_end -= 1;
            let end = -self.scroll.max_offset().y;
            self.scroll.set_offset(point(px(0.), end));
            window.request_animation_frame();
        }

        let content = match &model.shown {
            Shown::Module(_) => div()
                .flex_none()
                .w_full()
                .children(self.page_view.as_ref().map(|page| page.view.clone()))
                .into_any_element(),
            Shown::All => self.all(&model, grid, window, &t, cx),
            Shown::Cards(on) if editing => self.editor(&model, on, grid, window, &t, cx),
            Shown::Cards(on) => self.cards_page(&model, on, grid, window, &t, cx),
        };
        let header = self.board_header(&model, window, &t, cx);
        let headed = header.is_some();
        // Measured without them, the body has their room.
        let header = header.map_or_else(
            || div().flex_none(),
            |header| {
                div()
                    .flex_none()
                    .px(px(margin))
                    .pt(px(margin))
                    .child(header)
            },
        );
        let header = editing.then(|| measured(header, &self.above).notify(me));
        let tray = match &model.shown {
            Shown::Cards(on) if editing => {
                let tray = self.tray(&model, on, grid, margin, window, &t, cx);
                Some(measured(tray, &self.below).notify(me))
            }
            _ => None,
        };
        let floating = self.floating(&model, &t, cx);
        let body_height = self.body.height().unwrap_or(0.).min(tallest);
        let body = scroll_area("body")
            .track(&self.scroll)
            .flex_none()
            .mx(px(margin))
            .mt(if headed { t.space_medium } else { px(margin) })
            .h(px(body_height))
            .child(measured(div().flex_none().w(px(inner)).child(content), &self.body).notify(me));

        let divider = div()
            .flex_none()
            .mx(px(margin))
            .mt(t.space_medium)
            .h(px(1.))
            .bg(t.raised);

        let bar = if editing {
            self.edit_bar(&model, margin, window, &t, cx)
        } else {
            self.navbar(&model, width, margin, window, &t, cx)
        };

        let dragging =
            self.card_drag.as_ref().is_some_and(|drag| !drag.landing()) || self.tab_drag.is_some();
        div()
            .id("control-center")
            .relative()
            .w(px(width))
            .flex()
            .flex_col()
            .track_focus(&self.focus)
            .key_context("ControlCenter")
            .on_key_down(cx.listener(Self::key_down))
            .child(located(&self.sheet))
            .children(header)
            .child(body)
            .children(tray)
            .child(divider)
            .child(bar)
            .children(floating)
            .when(dragging, |el| el.child(drag_listener(this)))
    }
}

impl ControlCenter {
    /// A page of cards: the home, or one of the user's own.
    fn cards_page(
        &mut self,
        model: &Model,
        on: &[String],
        grid: Grid,
        window: &mut Window,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let shown: Vec<Entry> = named(&model.offered, on)
            .into_iter()
            .filter(|entry| {
                self.cards
                    .get(&entry.key())
                    .is_none_or(|hosted| !hosted.view.hidden(cx))
            })
            .collect();
        if shown.is_empty() {
            return self.no_cards(on, window, t, cx);
        }
        let (placed, bottom) = self.lay(shown, grid, t, cx);
        let cards: Vec<AnyElement> = placed
            .iter()
            .map(|card| self.card(card, model, window, t, cx))
            .collect();
        div()
            .relative()
            .flex_none()
            .w_full()
            .h(bottom)
            .children(cards)
            .into_any_element()
    }

    /// Why a page of cards is empty, and what fills it.
    fn no_cards(
        &self,
        on: &[String],
        window: &mut Window,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let why = if on.is_empty() {
            "Every card was taken off this page."
        } else {
            "The cards of this page have nothing to show, or their modules are off."
        };
        div()
            .flex_none()
            .w_full()
            .h(t.tile_height * 2.)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(t.space_medium)
            .child(t.text(why).text_color(t.muted))
            .child(
                action_button("add-cards", window, cx)
                    .icon("add")
                    .text("Add cards")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.edit(window, cx);
                        cx.notify();
                    })),
            )
            .into_any_element()
    }

    /// The page a card opens: the one it names of its module, or the
    /// module's first.
    fn opens(entry: &Entry, model: &Model) -> Option<String> {
        model
            .pages
            .iter()
            .find(|page| {
                page.module == entry.module
                    && entry.options.page.as_ref().is_none_or(|id| page.id == *id)
            })
            .map(Entry::key)
    }

    fn card(
        &self,
        card: &Placed,
        model: &Model,
        window: &mut Window,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let key = card.entry.key();
        let opens = Self::opens(&card.entry, model);
        let face = Face::Rest {
            opens: opens.is_some(),
            lit: self.hovered_card.as_ref() == Some(&key),
        };
        let frame = self.face(&card.entry, card.bounds.size, face, t, cx);
        let id = keyed("card", &key);
        let el = div()
            .id(id.clone())
            .absolute()
            .left(card.bounds.origin.x)
            .top(card.bounds.origin.y)
            .w(card.bounds.size.width)
            .h(card.bounds.size.height)
            .on_hover(self.hover_card(key, cx))
            .child(frame);
        let Some(page) = opens else {
            return el.into_any_element();
        };
        // A click on the card that misses its controls opens its page. The
        // press is the card's: the island behind it gets no click.
        let this = cx.entity();
        keys::pressable_in(
            el.occlude(),
            id,
            t.radius_surface,
            &self.scroll,
            t,
            window,
            cx,
            move |_, cx| {
                this.update(cx, |this, cx| {
                    this.go(&page);
                    cx.notify();
                });
            },
        )
        .into_any_element()
    }

    fn hover_card(
        &self,
        key: String,
        cx: &mut Context<Self>,
    ) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
        cx.listener(move |this, hovered: &bool, _, cx| {
            let next = hovered.then(|| key.clone());
            // Another card may have taken the pointer already.
            if *hovered || this.hovered_card.as_ref() == Some(&key) {
                this.hovered_card = next;
                cx.notify();
            }
        })
    }

    /// A card's frame, filling its place: the heading, and its view below.
    fn face(
        &self,
        entry: &Entry,
        size: Size<Pixels>,
        face: Face,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> Div {
        let inset = f32::from(t.space_medium);
        let heading_row = f32::from(t.text_caption) + f32::from(t.space_tiny);
        let body = f32::from(t.text_body);
        let width = size.width - px(inset * 2.);
        let height = size.height - px(inset * 2. + heading(t));

        // The view: filling what the declared rows leave, or as tall as it
        // needs, measured for the rows.
        let hosted = self.cards.get(&entry.key());
        let editing = !matches!(face, Face::Rest { .. });
        let view = match hosted {
            Some(hosted) if editing && hosted.view.hidden(cx) => t
                .text("Nothing to show right now")
                .text_size(t.text_caption)
                .text_color(t.muted)
                .into_any_element(),
            Some(hosted) if entry.declared_rows().is_some() => div()
                .flex_none()
                .w(width)
                .h(height)
                .flex()
                .flex_col()
                .child(hosted.view.clone())
                .into_any_element(),
            Some(hosted) => measured(
                div()
                    .flex_none()
                    .w(width)
                    .flex()
                    .flex_col()
                    .child(hosted.view.clone()),
                &hosted.measure,
            )
            .notify(cx.entity_id())
            .into_any_element(),
            None => gpui::Empty.into_any_element(),
        };

        // What the corner says: it opens a page, or a click adds it.
        let corner = |icon: &'static str, color: Hsla| {
            div()
                .absolute()
                .right(px(inset))
                .top(px(inset + (heading_row - body) / 2.))
                .child(symbol(icon).size(body).color(color))
        };
        let corner = match face {
            Face::Rest { opens: true, lit } => {
                Some(corner("chevron", if lit { t.foreground } else { t.muted }))
            }
            _ => None,
        };

        div()
            .absolute()
            .inset_0()
            .overflow_hidden()
            .rounded(t.radius_surface)
            .when(!matches!(face, Face::Offered { .. }), |el| el.bg(t.surface))
            .child(
                div()
                    .absolute()
                    .left(px(inset))
                    .top(px(inset))
                    .w(width)
                    .h(px(heading_row))
                    .flex()
                    .items_center()
                    .gap(t.space_tiny)
                    .when_some(entry.icon.clone(), |row, icon| {
                        row.child(symbol(icon).size(body).color(t.muted))
                    })
                    .child(
                        t.text(entry.title.clone())
                            .text_size(t.text_caption)
                            .text_color(t.muted)
                            .font_weight(t.weight_label),
                    ),
            )
            .children(corner)
            .child(
                div()
                    .absolute()
                    .left(px(inset))
                    .top(px(inset + heading(t)))
                    .child(view),
            )
            // Over the content, so the line moves nothing: a card to add is
            // outlined, one on the page is filled.
            .when_some(
                match face {
                    Face::Offered { lit: true } | Face::Lifted => Some(t.accent),
                    Face::Offered { lit: false } => Some(t.highlight),
                    Face::Rest { .. } | Face::Kept => None,
                },
                |el, line| {
                    el.child(
                        div()
                            .absolute()
                            .inset_0()
                            .rounded(t.radius_surface)
                            .border_1()
                            .border_color(line),
                    )
                },
            )
    }

    /// The navbar's tabs: the home, the pages put there, the one shown when
    /// it isn't among them, and All pages.
    fn tabs(&self, model: &Model) -> Vec<Entry> {
        let mut all: Vec<Entry> = model.layout.boards.iter().map(Entry::from_board).collect();
        all.extend(model.pages.iter().cloned());
        let pages = match &self.tab_drag {
            Some(drag) => &drag.pages,
            None => &model.layout.pages,
        };
        let mut tabs = vec![Entry::own(HOME, "Home", "home")];
        tabs.extend(named(&all, pages));
        if !pages.contains(&self.page) {
            tabs.extend(all.into_iter().find(|entry| entry.key() == self.page));
        }
        tabs.push(Entry::own(ALL, "All pages", "apps"));
        tabs
    }

    /// Like the workspace dots: icons in circles, the current one stretched
    /// into a pill with its name. The pencil and the settings on the right.
    fn navbar(
        &self,
        model: &Model,
        width: f32,
        margin: f32,
        window: &mut Window,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let cards = matches!(model.shown, Shown::Cards(_));
        let settings = cx.daemon().has_module("settings");
        let module = match &model.shown {
            Shown::Module(entry) => Some(entry.module.clone()),
            _ => None,
        };
        let tab_gap = f32::from(t.space_small);
        // The pencil and the settings, as wide as they are together.
        let icon = TAB_ICON + 14.; // design: an icon button is 14 pixels wider than its icon
        let actions_width = icon * 2. + f32::from(t.space_tiny);
        let actions = div()
            .absolute()
            .right(px(margin))
            .top_0()
            .bottom_0()
            .flex()
            .items_center()
            .gap(t.space_tiny)
            .when(cards, |el| {
                el.child(div().id("edit").tooltip(keys::tip("Edit this page")).child(
                    ghost("edit-button", "edit", window, cx).on_click(cx.listener(
                        |this, _: &ClickEvent, window, cx| {
                            this.edit(window, cx);
                            cx.notify();
                        },
                    )),
                ))
            })
            .when(settings, |el| {
                el.child(div().id("settings").tooltip(keys::tip("Settings")).child(
                    ghost("settings-button", "settings", window, cx).on_click(move |_, _, cx| {
                        cx.daemon().command("settings", "open", module.clone());
                    }),
                ))
            });

        // No more tabs than there's room for: the last ones put there wait
        // in All pages.
        let mut tabs = self.tabs(model);
        let shown = |entry: &Entry| entry.key() == self.shown_key(model);
        let titled = tabs
            .iter()
            .find(|entry| shown(entry))
            .map_or(0., |entry| tab_width(entry, window, t) - TAB);
        let room = width - (margin + actions_width + tab_gap) * 2.;
        let most = fitting(room, titled, TAB + tab_gap).max(3);
        while tabs.len() > most {
            let Some(last) = (1..tabs.len() - 1).rev().find(|at| !shown(&tabs[*at])) else {
                break;
            };
            tabs.remove(last);
        }

        let moving = self.tab_drag.as_ref().filter(|drag| drag.active);
        let mut lifted = None;
        let mut slots: Vec<AnyElement> = Vec::new();
        for entry in &tabs {
            let selected = shown(entry);
            if let Some(drag) = moving.filter(|drag| drag.key == entry.key()) {
                // Its place in the navbar stays open while it follows the
                // pointer.
                let width = tab_width_when(entry, selected, window, t);
                let left = drag.pointer - drag.grab - f32::from(self.bar_box.get().left());
                lifted = Some(
                    div()
                        .absolute()
                        .left(px(left))
                        .top(px((NAVBAR - TAB) / 2.))
                        .cursor_grabbing()
                        .child(tab_pill(entry, selected, true, window, t)),
                );
                slots.push(
                    div()
                        .flex_none()
                        .w(px(width))
                        .h(px(TAB))
                        .rounded(px(TAB / 2.))
                        .bg(t.surface)
                        .child(self.tab_place(entry.key()))
                        .into_any_element(),
                );
            } else {
                slots.push(self.tab(entry, selected, window, t, cx));
            }
        }
        div()
            .relative()
            .flex_none()
            .w_full()
            .h(px(NAVBAR))
            .child(located(&self.bar_box))
            .child(
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(t.space_small)
                    .children(slots),
            )
            .child(actions)
            .children(lifted)
            .into_any_element()
    }

    /// The key of the tab of the page shown, which is the home when the one
    /// asked for is gone.
    fn shown_key(&self, model: &Model) -> String {
        match &model.shown {
            Shown::Cards(_) if model.layout.board(&self.page).is_none() => HOME.to_owned(),
            _ => self.page.clone(),
        }
    }

    /// Records where a tab's place is, for dropping another on it.
    fn tab_place(&self, key: String) -> impl IntoElement + use<> {
        let bounds = self.tab_bounds.clone();
        canvas(
            move |place, _, _| {
                bounds.borrow_mut().insert(key, place);
            },
            |_, (), _, _| (),
        )
        .absolute()
        .inset_0()
    }

    fn tab(
        &self,
        entry: &Entry,
        selected: bool,
        window: &mut Window,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let key = entry.key();
        let hovered = self.hovered_tab.as_ref() == Some(&key);
        let movable = !entry.module.is_empty();
        let id = keyed("tab", &key);
        let el = div()
            .id(id.clone())
            .relative()
            .flex_none()
            // The press is the tab's: the island behind it gets no click.
            .occlude()
            .child(self.tab_place(key.clone()))
            .child(tab_pill(entry, selected, hovered, window, t))
            .on_hover({
                let key = key.clone();
                cx.listener(move |this, hovered: &bool, _, cx| {
                    if *hovered || this.hovered_tab.as_ref() == Some(&key) {
                        this.hovered_tab = hovered.then(|| key.clone());
                        cx.notify();
                    }
                })
            })
            .when(!selected, |el| el.tooltip(keys::tip(entry.title.clone())))
            .when(movable, |el| {
                let key = key.clone();
                el.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        let pages = this.layout(cx).pages;
                        // The page shown is in the navbar without being put
                        // there: there's no place to give it.
                        if !pages.contains(&key) {
                            return;
                        }
                        let left = this
                            .tab_bounds
                            .borrow()
                            .get(&key)
                            .map_or(px(0.), |tab| tab.left());
                        this.tab_drag = Some(TabDrag {
                            key: key.clone(),
                            grab: f32::from(event.position.x - left),
                            from: event.position.x.into(),
                            pointer: event.position.x.into(),
                            active: false,
                            pages,
                            over: None,
                        });
                        cx.notify();
                    }),
                )
            });
        let this = cx.entity();
        keys::pressable(el, id, px(TAB / 2.), t, window, cx, move |_, cx| {
            this.update(cx, |this, cx| {
                if this.released {
                    return;
                }
                this.go(&key);
                cx.notify();
            });
        })
        .into_any_element()
    }
}

/// An icon button without a fill, which the keyboard reaches.
fn ghost(
    id: &'static str,
    icon: &'static str,
    window: &mut Window,
    cx: &mut App,
) -> mochi_ui_kit::button::Button {
    action_button(id, window, cx)
        .icon(icon)
        .tone(mochi_ui_kit::button::Tone::Ghost)
        .size(TAB_ICON)
}

/// How wide an open tab is: its icon and title, and room around them.
fn tab_width(entry: &Entry, window: &mut Window, t: &Theme) -> f32 {
    let mut font = gpui::font(t.font_family.clone());
    font.weight = t.weight_title;
    let run = TextRun {
        len: entry.title.len(),
        font,
        color: t.background,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line =
        window
            .text_system()
            .shape_line(entry.title.clone().into(), t.text_body, &[run], None);
    TAB_ICON + f32::from(t.space_small) + f32::from(line.width) + TAB_PADDING
}

fn tab_width_when(entry: &Entry, selected: bool, window: &mut Window, t: &Theme) -> f32 {
    if selected {
        tab_width(entry, window, t)
    } else {
        TAB
    }
}

/// A tab as it looks: its icon, and its title when it's the page shown.
fn tab_pill(
    entry: &Entry,
    selected: bool,
    lit: bool,
    window: &mut Window,
    t: &Theme,
) -> impl IntoElement + use<> {
    let fill: Hsla = if selected {
        t.foreground
    } else if lit {
        t.raised
    } else {
        gpui::transparent_black()
    };
    let icon_color = if selected {
        t.background
    } else if lit {
        t.foreground
    } else {
        t.muted
    };
    let content = div()
        .flex()
        .items_center()
        .gap(t.space_small)
        .child(
            symbol(entry.icon.clone().unwrap_or_default())
                .size(TAB_ICON)
                .color(icon_color),
        )
        .when(selected, |el| {
            el.child(
                t.text(entry.title.clone())
                    .text_color(t.background)
                    .font_weight(t.weight_title)
                    .whitespace_nowrap(),
            )
        });
    let backdrop = div().absolute().inset_0().rounded(px(TAB / 2.)).transition(
        "fill",
        fill,
        t.fast,
        ease::linear,
        |el, fill| el.bg(fill),
    );
    let width = tab_width_when(entry, selected, window, t);
    div()
        .relative()
        .h(px(TAB))
        .flex()
        .items_center()
        .justify_center()
        .child(backdrop)
        .child(content)
        .transition("width", width, t.move_, t.overshoot(), |el, w| el.w(px(w)))
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<ControlCenter>(MODULE, "ControlCenter");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The tour step's payload in `modules/control-center/src/tour.rs`.
    #[test]
    fn the_tour_payload_parses() {
        let parsed: Payload = payload(&json!({"page": "home", "width": 860, "height": 420}));
        assert_eq!(
            parsed,
            Payload {
                page: Some("home".to_owned()),
                editing: false,
                width: Some(860.),
                height: Some(420.),
            }
        );
    }

    /// What `open` in `modules/control-center/src/lib.rs` sends.
    #[test]
    fn the_open_payload_parses() {
        let parsed: Payload = payload(&json!({
            "output": "DP-1",
            "page": "audio/mixer",
            "editing": true,
            "width": 900,
            "height": 520
        }));
        assert_eq!(parsed.page.as_deref(), Some("audio/mixer"));
        assert!(parsed.editing);
        assert_eq!(parsed.width, Some(900.));
        assert_eq!(parsed.height, Some(520.));
    }

    #[test]
    fn a_wide_card_spans_the_gap_between_its_columns() {
        let grid = Grid {
            column: 100.,
            tile: 50.,
            gap: 10.,
        };
        let wide = grid.bounds((1, 1), (2, 1));
        assert_eq!(wide.origin, point(px(110.), px(60.)));
        assert_eq!(wide.size, size(px(210.), px(50.)));
    }
}
