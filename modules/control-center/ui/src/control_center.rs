//! `ControlCenter.qml`: the panel. The home screen's cards on a grid of equal
//! rows, or one page, then a divider and the navbar. The control center takes
//! the height its content needs, up to its `height` setting and the screen;
//! what's taller scrolls. Each card sits in a frame the control center draws,
//! with its icon, title and a chevron when it opens a page. A card spans
//! `options.span` columns and `options.rows` rows; without `rows`, it gets as
//! many rows (one or two) as its view needs. A card whose view is `hidden`
//! leaves no gap. Every card and page comes from a module's contribution;
//! this view only lays them out.
//!
//! The pencil in the navbar edits the home: drag a card onto another to move
//! it there, take it off with its minus, and put it back from the list under
//! the cards. The navbar's pages work the same way. Done keeps the result
//! with the `arrange` and `arrange-pages` actions; Escape leaves it as it
//! was. A card offered as `spare` starts off the home until `order` lists it.

mod arrange;
mod measure;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, ClickEvent, Context, DispatchPhase, Entity, FocusHandle, Hsla,
    InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement as _, Pixels, Point, Render, ScrollHandle,
    StatefulInteractiveElement as _, Styled as _, TextRun, Window, canvas, div, point, px,
};
use mochi_ui_kit::button::{Tone, action_button, button, icon_button};
use mochi_ui_kit::scroll::scroll_area;
use mochi_ui_kit::small::section_label;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{
    ActiveTheme as _, AnyMochiView, Daemon, DaemonExt as _, MochiView, Registry, Slot,
    TransitionExt as _, Value, ViewInit, ease, payload,
};
use serde::Deserialize;

use self::arrange::{
    Arrangement, Entry, available, home_tab, moved, place, ranked, saved_hidden, shown, tab_key,
};
use self::measure::{Measure, measured};
use crate::MODULE;

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    /// `home`, or `module/id` for a page.
    page: Option<String>,
    editing: bool,
    width: Option<f32>,
    height: Option<f32>,
}

/// The grid's columns.
const COLUMNS: usize = 3;
// design: ControlCenter.qml's navbar is 52 pixels tall, its tabs 34, an open
// tab 28 wider than its icon and title, and a tab's icon 18
const NAVBAR: f32 = 52.;
const TAB: f32 = 34.;
const TAB_PADDING: f32 = 28.;
const TAB_ICON: f32 = 18.;
// design: the minus on a tab is an 18 pixel circle 5 pixels past its corner,
// clickable 4 pixels further out, with a 12 pixel icon
const MINUS: f32 = 18.;
const MINUS_OUT: f32 = 5.;
const MINUS_REACH: f32 = 4.;
const MINUS_ICON: f32 = 12.;
// design: how far a card grows while dragged (scale 1.03), and a tab while
// pressed (scale 1.08)
const CARD_LIFT: f32 = 0.03;
const TAB_LIFT: f32 = 0.08;
/// Qt's drag threshold: a card moves once the pointer went this far.
const DRAG_START: f32 = 10.;

/// A view a module contributed, with its module's state as payload.
struct Hosted {
    key: String,
    view: AnyMochiView,
    given: Value,
    /// The view's own height, for a card that doesn't declare its rows.
    measure: Measure,
}

struct CardDrag {
    key: String,
    from: Point<Pixels>,
    by: Point<Pixels>,
    active: bool,
}

struct TabDrag {
    key: String,
    movable: bool,
    from: f32,
    shift: f32,
}

/// What the daemon offers and keeps, read once per render.
struct Model {
    cards: Vec<Entry>,
    off_cards: Vec<Entry>,
    reachable: Vec<Entry>,
    off_pages: Vec<Entry>,
    arranged: Vec<Entry>,
    arranged_pages: Vec<Entry>,
    saved_hidden: Vec<String>,
    layout: Arrangement,
    current: Option<Entry>,
    tabs: Vec<Entry>,
}

pub(crate) struct ControlCenter {
    payload: Payload,
    init: ViewInit,
    page: String,
    editing: bool,
    draft: Arrangement,
    /// The arrangement as editing started, to tell what changed.
    start: Arrangement,
    cards: HashMap<String, Hosted>,
    page_view: Option<Hosted>,
    watched: HashSet<String>,
    focus: FocusHandle,
    /// Renders left in which the panel takes the keyboard if nothing in it
    /// has it, as QML's `forceActiveFocus` once it's shown.
    take_focus: u8,
    scroll: ScrollHandle,
    body: Measure,
    hovered_card: Option<String>,
    hovered_tab: Option<String>,
    hovered_minus: Option<String>,
    card_drag: Option<CardDrag>,
    tab_drag: Option<TabDrag>,
    /// Where each tab's place in the navbar was at the last layout.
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
    fn model(&self, cx: &App) -> Model {
        let daemon = cx.daemon();
        let offered = entries(cx, "card");
        let pages = entries(cx, "page");
        let layout: Arrangement = daemon.state(MODULE).map(payload).unwrap_or_default();
        let saved_hidden = saved_hidden(&layout, &offered);
        let (order, hidden_cards, page_order, hidden_pages) = if self.editing {
            (
                &self.draft.order,
                &self.draft.hidden,
                &self.draft.pages,
                &self.draft.hidden_pages,
            )
        } else {
            (
                &layout.order,
                &saved_hidden,
                &layout.pages,
                &layout.hidden_pages,
            )
        };
        let arranged = ranked(&offered, order);
        let (off_cards, cards): (Vec<Entry>, Vec<Entry>) = arranged
            .iter()
            .cloned()
            .partition(|entry| hidden_cards.contains(&entry.key()));
        let arranged_pages = ranked(&pages, page_order);
        let reachable: Vec<Entry> = arranged_pages
            .iter()
            .filter(|entry| available(daemon.state(&entry.module)))
            .cloned()
            .collect();
        let off_pages = reachable
            .iter()
            .filter(|entry| hidden_pages.contains(&entry.key()))
            .cloned()
            .collect();
        let current = pages.iter().find(|entry| entry.key() == self.page).cloned();
        let mut tabs = vec![home_tab()];
        tabs.extend(
            reachable
                .iter()
                .filter(|entry| {
                    !hidden_pages.contains(&entry.key())
                        || (!self.editing && entry.key() == self.page)
                })
                .cloned(),
        );
        Model {
            cards,
            off_cards,
            reachable,
            off_pages,
            arranged,
            arranged_pages,
            saved_hidden,
            layout,
            current,
            tabs,
        }
    }

    fn set_page(&mut self, page: String) {
        if page != self.page {
            // A new page starts at its top.
            self.scroll.set_offset(point(px(0.), px(0.)));
        }
        self.page = page;
    }

    fn start_editing(&mut self, cx: &App) {
        self.editing = false;
        let model = self.model(cx);
        self.draft = Arrangement {
            order: model.arranged.iter().map(Entry::key).collect(),
            hidden: model.saved_hidden.clone(),
            pages: model.arranged_pages.iter().map(Entry::key).collect(),
            hidden_pages: model.layout.hidden_pages.clone(),
        };
        self.start = self.draft.clone();
        self.set_page("home".to_owned());
        self.editing = true;
    }

    /// Keeps the cards and the pages, each only when it changed, so moving a
    /// card leaves the navbar's order unwritten and free to take new pages
    /// where they're offered.
    fn finish_editing(&mut self, cx: &App) {
        let daemon = cx.daemon();
        if (&self.draft.order, &self.draft.hidden) != (&self.start.order, &self.start.hidden) {
            daemon.command(
                MODULE,
                "arrange",
                [self.draft.order.join(","), self.draft.hidden.join(",")],
            );
        }
        if (&self.draft.pages, &self.draft.hidden_pages)
            != (&self.start.pages, &self.start.hidden_pages)
        {
            daemon.command(
                MODULE,
                "arrange-pages",
                [
                    self.draft.pages.join(","),
                    self.draft.hidden_pages.join(","),
                ],
            );
        }
        self.editing = false;
    }

    fn hide_card(&mut self, key: String) {
        self.draft.hidden.push(key);
    }

    fn show_card(&mut self, key: &str) {
        (self.draft.hidden, self.draft.order) = shown(&self.draft.hidden, &self.draft.order, key);
    }

    fn hide_page(&mut self, key: String) {
        self.draft.hidden_pages.push(key);
    }

    fn show_page(&mut self, key: &str) {
        (self.draft.hidden_pages, self.draft.pages) =
            shown(&self.draft.hidden_pages, &self.draft.pages, key);
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        // Escape leaves editing; otherwise the island closes the panel.
        if event.keystroke.key == "escape" && self.editing {
            cx.stop_propagation();
            self.editing = false;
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
        let modules: Vec<String> = model
            .arranged
            .iter()
            .chain(&model.arranged_pages)
            .map(|entry| entry.module.clone())
            .collect();
        for module in modules {
            if self.watched.insert(module.clone()) {
                Daemon::watch_state(&module, cx);
            }
        }
        let state = |module: &str, cx: &App| cx.daemon().state(module).cloned().unwrap_or_default();

        let home = model.current.is_none();
        self.cards
            .retain(|key, _| home && model.cards.iter().any(|entry| entry.key() == *key));
        if home {
            for entry in &model.cards {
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
        }

        // A page is built fresh each time it's picked.
        match &model.current {
            None => self.page_view = None,
            Some(entry) => {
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
        }
    }

    // Dragging.

    fn dragged(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        if let Some(drag) = &mut self.card_drag {
            drag.by = position - drag.from;
            let moved = f32::from(drag.by.x).abs().max(f32::from(drag.by.y).abs());
            drag.active |= moved >= DRAG_START;
            cx.notify();
        }
        if let Some(drag) = &mut self.tab_drag
            && drag.movable
        {
            drag.shift = f32::from(position.x) - drag.from;
            cx.notify();
        }
    }

    /// A card let go over another goes there; a tab let go over another
    /// movable one goes there.
    fn released(&mut self, cards: &[PlacedCard], cx: &mut Context<Self>) {
        if let Some(drag) = self.card_drag.take()
            && drag.active
            && let Some(card) = cards.iter().find(|card| card.key == drag.key)
        {
            let center = card.bounds.center() + drag.by;
            let target = cards
                .iter()
                .find(|other| other.key != drag.key && other.bounds.contains(&center));
            if let Some(target) = target {
                self.draft.order = moved(&self.draft.order, &drag.key, &target.key);
            }
        }
        if let Some(drag) = self.tab_drag.take()
            && drag.movable
        {
            let bounds = self.tab_bounds.borrow();
            if let Some(own) = bounds.get(&drag.key) {
                let center = f32::from(own.origin.x) + drag.shift + f32::from(own.size.width) / 2.;
                let target = self.movable_tabs().into_iter().find(|key| {
                    *key != drag.key
                        && bounds.get(key).is_some_and(|other| {
                            let left = f32::from(other.origin.x);
                            center >= left && center < left + f32::from(other.size.width)
                        })
                });
                if let Some(target) = target {
                    self.draft.pages = moved(&self.draft.pages, &drag.key, &target);
                }
            }
        }
        cx.notify();
    }

    /// While editing, every tab but home's moves.
    fn movable_tabs(&self) -> Vec<String> {
        if !self.editing {
            return Vec::new();
        }
        self.tab_bounds
            .borrow()
            .keys()
            .filter(|key| *key != "home")
            .cloned()
            .collect()
    }
}

/// An element id for `key` among its kind.
fn keyed(kind: &str, key: &str) -> gpui::ElementId {
    gpui::ElementId::Name(format!("{kind}:{key}").into())
}

/// Builds `(module, view)` through the shell's registry.
///
/// A view crate can't reach the registry `mochi-ui` keeps (its `Views`
/// global lives in `mochi-ui`, which depends on this crate), so until the kit
/// offers it (`docs/gpui-port/requests/U14.md`) an empty registry builds the
/// "not ported" placeholder. Every hosted view goes through here, so the
/// change is this one function.
fn host(
    module: &str,
    view: &str,
    payload: &Value,
    init: ViewInit,
    window: &mut Window,
    cx: &mut App,
) -> AnyMochiView {
    Registry::new().build(module, view, payload, init, window, cx)
}

/// A card's place on the grid, in the cards' box.
#[derive(Clone)]
struct PlacedCard {
    key: String,
    bounds: Bounds<Pixels>,
}

/// Listens to the pointer anywhere while something is dragged.
fn drag_listener(this: Entity<ControlCenter>, cards: Vec<PlacedCard>) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |_, _, window, _| {
            let moving = this.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase == DispatchPhase::Bubble {
                    moving.update(cx, |this, cx| this.dragged(event.position, cx));
                }
            });
            let releasing = this.clone();
            let cards = cards.clone();
            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Bubble && event.button == MouseButton::Left {
                    releasing.update(cx, |this, cx| this.released(&cards, cx));
                }
            });
        },
    )
    .absolute()
    .size_0()
}

/// Records where a tab's place is, for dropping another on it.
fn tab_place(
    key: String,
    bounds: Rc<RefCell<HashMap<String, Bounds<Pixels>>>>,
) -> impl IntoElement {
    canvas(
        move |place, _, _| {
            bounds.borrow_mut().insert(key, place);
        },
        |_, _, _, _| (),
    )
    .absolute()
    .inset_0()
}

impl MochiView for ControlCenter {
    fn new(value: &Value, init: ViewInit, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        Daemon::watch_session(cx);
        Daemon::watch_state(MODULE, cx);
        let payload: Payload = payload(value);
        let take_focus = if init.slot == Slot::Island { 3 } else { 0 };
        let mut view = Self {
            page: payload.page.clone().unwrap_or_else(|| "home".to_owned()),
            editing: false,
            payload,
            init,
            draft: Arrangement::default(),
            start: Arrangement::default(),
            cards: HashMap::new(),
            page_view: None,
            watched: HashSet::new(),
            focus: cx.focus_handle(),
            take_focus,
            scroll: ScrollHandle::new(),
            body: Measure::default(),
            hovered_card: None,
            hovered_tab: None,
            hovered_minus: None,
            card_drag: None,
            tab_drag: None,
            tab_bounds: Rc::default(),
        };
        if view.payload.editing {
            view.start_editing(cx);
        }
        view
    }

    // `mochi ipc control-center open <page>` while it's open switches pages,
    // and `edit` starts arranging the home.
    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.payload = payload(value);
        self.set_page(
            self.payload
                .page
                .clone()
                .unwrap_or_else(|| "home".to_owned()),
        );
        if self.payload.editing {
            self.start_editing(cx);
        } else {
            self.editing = false;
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
        let this = cx.entity();
        let me = cx.entity_id();
        let t = cx.theme().clone();

        let width = self.payload.width.unwrap_or(860.); // design: ControlCenter.qml's default width
        let margin = f32::from(t.space_large);
        let gap = f32::from(t.space_medium);
        let inner = width - margin * 2.;
        let column = (inner - gap * (COLUMNS as f32 - 1.)) / COLUMNS as f32;
        let inset = f32::from(t.space_medium);
        let heading = f32::from(t.text_caption) + f32::from(t.space_small) * 2.;
        let tile = f32::from(t.tile_height);
        let screen = window
            .display(cx)
            .map_or(1080., |display| f32::from(display.bounds().size.height));
        // design: ControlCenter.qml keeps the body 240 pixels tall at least,
        // 480 by default, and 220 pixels short of the screen
        let tallest = self
            .payload
            .height
            .unwrap_or(480.)
            .min(screen - 220.)
            .max(240.);

        // The cards, each in the first place on the grid where its columns
        // and rows are free.
        let visible: Vec<&Entry> = model
            .cards
            .iter()
            .filter(|entry| {
                self.cards
                    .get(&entry.key())
                    .is_none_or(|hosted| !hosted.view.hidden(cx))
            })
            .collect();
        let sizes: Vec<(usize, usize)> = visible
            .iter()
            .map(|entry| {
                let rows = entry.declared_rows().unwrap_or_else(|| {
                    let view = self
                        .cards
                        .get(&entry.key())
                        .and_then(|hosted| hosted.measure.height())
                        .unwrap_or(0.);
                    if inset * 2. + heading + view > tile {
                        2
                    } else {
                        1
                    }
                });
                (entry.span(COLUMNS), rows)
            })
            .collect();
        let (cells, _) = place(&sizes, COLUMNS);
        let placed: Vec<PlacedCard> = visible
            .iter()
            .zip(&sizes)
            .zip(&cells)
            .map(|((entry, (span, rows)), (row, col))| {
                let w = column * *span as f32 + gap * (*span as f32 - 1.);
                let h = tile * *rows as f32 + gap * (*rows as f32 - 1.);
                PlacedCard {
                    key: entry.key(),
                    bounds: Bounds::new(
                        point(
                            px(*col as f32 * (column + gap)),
                            px(*row as f32 * (tile + gap)),
                        ),
                        gpui::size(px(w), px(h)),
                    ),
                }
            })
            .collect();
        let bottom = placed
            .iter()
            .map(|card| f32::from(card.bounds.bottom()))
            .fold(0., f32::max);

        let dragging = self.card_drag.as_ref().map(|drag| drag.key.clone());
        let mut card_elements: Vec<(bool, AnyElement)> = Vec::new();
        for (entry, card) in visible.iter().zip(&placed) {
            let Some(hosted) = self.cards.get(&entry.key()) else {
                continue;
            };
            let lifted = self
                .card_drag
                .as_ref()
                .filter(|drag| drag.key == card.key && drag.active);
            let by = lifted.map_or(point(px(0.), px(0.)), |drag| drag.by);
            let opens = model
                .reachable
                .iter()
                .find(|tab| {
                    tab.module == entry.module
                        && entry
                            .options
                            .page
                            .as_ref()
                            .is_none_or(|page| tab.id == *page)
                })
                .map(Entry::key);
            let hovered = self.hovered_card.as_ref() == Some(&card.key);
            let element = self.card(
                entry,
                hosted,
                card,
                by,
                lifted.is_some(),
                opens,
                hovered,
                me,
                &t,
                cx,
            );
            card_elements.push((dragging.as_ref() == Some(&card.key), element));
        }
        // The card being dragged draws over the others.
        card_elements.sort_by_key(|(dragged, _)| *dragged);
        let cards = div()
            .relative()
            .flex_none()
            .w_full()
            .h(px(bottom))
            .children(card_elements.into_iter().map(|(_, element)| element))
            .into_any_element();

        let body_content = match &self.page_view {
            Some(page) => div()
                .flex_none()
                .w_full()
                .child(page.view.clone())
                .into_any_element(),
            None => self.home(cards, &model, window, &t, cx).into_any_element(),
        };
        let body_height = self.body.height().unwrap_or(0.).min(tallest);
        let body = scroll_area("body")
            .track(&self.scroll)
            .flex_none()
            .mx(px(margin))
            .mt(px(margin))
            .h(px(body_height))
            .child(measured(
                div().flex_none().w(px(inner)).child(body_content),
                &self.body,
                me,
            ));

        let divider = div()
            .flex_none()
            .mx(px(margin))
            .mt(t.space_medium)
            .h(px(1.))
            .bg(t.raised);

        let navbar = self.navbar(&model, margin, window, &t, cx);

        let dragging = self.card_drag.is_some() || self.tab_drag.is_some();
        div()
            .id("control-center")
            .w(px(width))
            .flex()
            .flex_col()
            .track_focus(&self.focus)
            .key_context("ControlCenter")
            .on_key_down(cx.listener(Self::key_down))
            .child(body)
            .child(divider)
            .child(navbar)
            .when(dragging, |el| el.child(drag_listener(this, placed)))
    }
}

impl ControlCenter {
    #[allow(clippy::too_many_arguments)]
    fn card(
        &self,
        entry: &Entry,
        hosted: &Hosted,
        card: &PlacedCard,
        by: Point<Pixels>,
        lifted: bool,
        opens: Option<String>,
        hovered: bool,
        me: gpui::EntityId,
        t: &mochi_ui_kit::Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let key = card.key.clone();
        let editing = self.editing;
        let inset = f32::from(t.space_medium);
        let heading = f32::from(t.text_caption) + f32::from(t.space_small) * 2.;
        let heading_row = f32::from(t.text_caption) + f32::from(t.space_tiny);
        let w = f32::from(card.bounds.size.width);
        let h = f32::from(card.bounds.size.height);
        let declared = entry.declared_rows().is_some();

        // The view: filling what the declared rows leave, or as tall as it
        // needs, measured for the rows.
        let view_width = w - inset * 2.;
        let view = if declared {
            div()
                .flex_none()
                .w(px(view_width))
                .h(px(h - inset * 2. - heading))
                .flex()
                .flex_col()
                .child(hosted.view.clone())
                .into_any_element()
        } else {
            measured(
                div()
                    .flex_none()
                    .w(px(view_width))
                    .flex()
                    .flex_col()
                    .child(hosted.view.clone()),
                &hosted.measure,
                me,
            )
            .into_any_element()
        };

        let chevron_color = if hovered { t.foreground } else { t.muted };
        let body = f32::from(t.text_body);
        let content = div()
            .absolute()
            .inset_0()
            .child(
                div()
                    .absolute()
                    .left(px(inset))
                    .top(px(inset))
                    .w(px(w - inset * 2.))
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
            .when(opens.is_some() && !editing, |el| {
                el.child(
                    div()
                        .absolute()
                        .right(px(inset))
                        .top(px(inset + (heading_row - body) / 2.))
                        .child(symbol("chevron").size(body).color(chevron_color)),
                )
            })
            .child(
                div()
                    .absolute()
                    .left(px(inset))
                    .top(px(inset + heading))
                    .child(view),
            );

        // While editing, the card's controls rest: a drag moves the card,
        // and dropping it on another puts it there.
        let mover = editing.then(|| {
            let key = key.clone();
            div()
                .id("mover")
                .absolute()
                .inset_0()
                .occlude()
                .when_else(lifted, |el| el.cursor_grabbing(), |el| el.cursor_grab())
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.card_drag = Some(CardDrag {
                            key: key.clone(),
                            from: event.position,
                            by: point(px(0.), px(0.)),
                            active: false,
                        });
                        cx.notify();
                    }),
                )
        });
        let remove = editing.then(|| {
            let key = key.clone();
            div()
                .absolute()
                .top(t.space_tiny)
                .right(t.space_tiny)
                .child(
                    icon_button(keyed("remove", &hosted.key), "remove")
                        .size(14.) // design: ControlCenter.qml's minus is 14 pixels
                        .tone(Tone::Neutral)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.hide_card(key.clone());
                            cx.notify();
                        })),
                )
        });

        let frame = div()
            .absolute()
            .inset_0()
            .overflow_hidden()
            .rounded(t.radius_surface)
            .bg(t.surface)
            .child(content)
            // Over the content, as a QML border is: it moves nothing.
            .when(editing, |el| {
                el.child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(t.radius_surface)
                        .border_1()
                        .border_color(t.accent),
                )
            })
            .children(mover)
            .children(remove);

        let lift = if lifted { 1. } else { 0. };
        let origin = card.bounds.origin + by;
        let hover_key = key.clone();
        div()
            .id(keyed("card", &key))
            .absolute()
            .left(origin.x)
            .top(origin.y)
            .w(px(w))
            .h(px(h))
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                let next = hovered.then(|| hover_key.clone());
                if this.hovered_card != next {
                    this.hovered_card = next;
                    cx.notify();
                }
            }))
            .when_some(opens.filter(|_| !editing), |el, opens| {
                // A click on the card that misses its controls opens its page.
                // The press is the card's: the island behind it gets no click.
                el.occlude().cursor_pointer().on_click(cx.listener(
                    move |this, _: &ClickEvent, _, cx| {
                        // The click is the card's, not the island's.
                        cx.stop_propagation();
                        this.set_page(opens.clone());
                        cx.notify();
                    },
                ))
            })
            .child(
                // Grown while dragged, around the same middle.
                div().absolute().inset_0().child(frame).transition(
                    "lift",
                    lift,
                    t.fast,
                    ease::linear,
                    move |el, l| {
                        let dx = px(w * CARD_LIFT / 2. * l);
                        let dy = px(h * CARD_LIFT / 2. * l);
                        el.left(-dx).right(-dx).top(-dy).bottom(-dy)
                    },
                ),
            )
            .into_any_element()
    }

    /// The home: the cards, and while editing what's off and a hint.
    fn home(
        &self,
        cards: AnyElement,
        model: &Model,
        window: &mut Window,
        t: &mochi_ui_kit::Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let editing = self.editing;
        let more = |label: &'static str,
                    entries: &[Entry],
                    pages: bool,
                    window: &mut Window,
                    cx: &mut Context<Self>| {
            div()
                .flex_none()
                .w_full()
                .flex()
                .flex_col()
                .gap(t.space_small)
                .child(section_label(label, cx))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_wrap()
                        .gap(t.space_small)
                        .children(entries.iter().map(|entry| {
                            let key = entry.key();
                            let id = (if pages { "page" } else { "card" }, key.clone());
                            action_button(keyed(id.0, &id.1), window, cx)
                                .icon("add")
                                .text(entry.title.clone())
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    if pages {
                                        this.show_page(&key);
                                    } else {
                                        this.show_card(&key);
                                    }
                                    cx.notify();
                                }))
                        })),
                )
        };
        let off_cards = (editing && !model.off_cards.is_empty())
            .then(|| more("More cards", &model.off_cards, false, window, cx));
        let off_pages = (editing && !model.off_pages.is_empty())
            .then(|| more("More pages", &model.off_pages, true, window, cx));
        div()
            .flex_none()
            .w_full()
            .flex()
            .flex_col()
            .gap(t.space_medium)
            .child(cards)
            .children(off_cards)
            .children(off_pages)
            .when(editing, |el| {
                el.child(
                    t.text(
                        "Drag a card onto another, or a page along the navbar, to move it. A minus takes one off.",
                    )
                    .whitespace_normal()
                    .text_size(t.text_caption)
                    .text_color(t.muted),
                )
            })
    }

    /// Like the workspace dots: icons in circles, the current one stretched
    /// into a pill with its name. The pencil and the settings on the right.
    fn navbar(
        &self,
        model: &Model,
        margin: f32,
        window: &mut Window,
        t: &mochi_ui_kit::Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let editing = self.editing;
        let home = model.current.is_none();
        let settings = cx.daemon().has_module("settings");
        let current_module = model.current.as_ref().map(|entry| entry.module.clone());

        let actions = div()
            .absolute()
            .right(px(margin))
            .top_0()
            .bottom_0()
            .flex()
            .items_center()
            .gap(t.space_tiny)
            .when(home && !editing, |el| {
                el.child(icon_button("edit", "edit").on_click(cx.listener(
                    |this, _: &ClickEvent, _, cx| {
                        this.start_editing(cx);
                        cx.notify();
                    },
                )))
            })
            .when(editing, |el| {
                el.child(
                    button("done")
                        .text("Done")
                        .tone(Tone::Accent)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.finish_editing(cx);
                            cx.notify();
                        })),
                )
            })
            .when(settings && !editing, |el| {
                el.child(
                    icon_button("settings", "settings").on_click(move |_, _, cx| {
                        cx.daemon()
                            .command("settings", "open", current_module.clone());
                    }),
                )
            });

        let tabs = model
            .tabs
            .iter()
            .map(|entry| self.tab(entry, window, t, cx))
            .collect::<Vec<_>>();
        let strip = div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(t.space_small)
                    .children(tabs),
            );

        div()
            .relative()
            .flex_none()
            .w_full()
            .h(px(NAVBAR))
            .child(strip)
            .child(actions)
    }

    fn tab(
        &self,
        entry: &Entry,
        window: &mut Window,
        t: &mochi_ui_kit::Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let key = tab_key(entry);
        let selected = self.page == key;
        let editing = self.editing;
        let movable = editing && !entry.module.is_empty();
        let enabled = !editing || movable;
        let hovered = enabled && self.hovered_tab.as_ref() == Some(&key);
        let drag = self.tab_drag.as_ref().filter(|drag| drag.key == key);
        let pressed = drag.is_some();
        let shift = drag.map_or(0., |drag| drag.shift);

        // An open tab is as wide as its icon and title, and 28 more.
        let title_width = if selected {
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
            let line = window.text_system().shape_line(
                entry.title.clone().into(),
                t.text_body,
                &[run],
                None,
            );
            f32::from(line.width)
        } else {
            0.
        };
        let width = if selected {
            TAB_ICON + f32::from(t.space_small) + title_width + TAB_PADDING
        } else {
            TAB
        };
        let fill: Hsla = if selected {
            t.foreground
        } else if hovered {
            t.raised
        } else {
            gpui::transparent_black()
        };
        let icon_color = if selected { t.background } else { t.muted };
        let lift = if pressed && movable { 1. } else { 0. };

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
                        .font_weight(t.weight_title),
                )
            });

        // Takes the page out of the navbar.
        let minus = movable.then(|| {
            let key = key.clone();
            let hover_key = key.clone();
            let lit = self.hovered_minus.as_ref() == Some(&key);
            div()
                .id("minus")
                .absolute()
                .top(px(-MINUS_OUT - MINUS_REACH))
                .right(px(-MINUS_OUT - MINUS_REACH))
                .size(px(MINUS + MINUS_REACH * 2.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                    this.hovered_minus = hovered.then(|| hover_key.clone());
                    cx.notify();
                }))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    this.hide_page(key.clone());
                    cx.notify();
                }))
                .child(
                    // A card's color with an outline, so it stands out from
                    // the navbar in light themes too.
                    div()
                        .size(px(MINUS))
                        .rounded(px(MINUS / 2.))
                        .bg(if lit { t.raised } else { t.surface })
                        .border_1()
                        .border_color(t.highlight)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(symbol("remove").size(MINUS_ICON).color(t.foreground)),
                )
        });

        // The fill grows while the tab is pressed, around the same middle.
        let backdrop = div()
            .absolute()
            .inset_0()
            .child(
                div()
                    .size_full()
                    .rounded(px(TAB / 2.))
                    .when(movable, |el| el.border_1().border_color(t.accent))
                    .transition("fill", fill, t.fast, ease::linear, |el, fill| el.bg(fill)),
            )
            .transition("lift", lift, t.fast, ease::linear, |el, l| {
                let grow = px(TAB * TAB_LIFT / 2. * l);
                el.left(-grow).right(-grow).top(-grow).bottom(-grow)
            });
        let pill = div()
            .relative()
            .h(px(TAB))
            .flex()
            .items_center()
            .justify_center()
            .child(backdrop)
            .child(content)
            .transition("width", width, t.move_, t.overshoot(), |el, w| el.w(px(w)));

        let press_key = key.clone();
        let click_key = key.clone();
        let hover_key = key.clone();
        div()
            .id(keyed("tab", &key))
            .relative()
            .flex_none()
            .child(tab_place(key.clone(), self.tab_bounds.clone()))
            .child(div().relative().left(px(shift)).child(pill).children(minus))
            .when(enabled, |el| {
                // The press is the tab's: the island behind it gets no click.
                el.occlude()
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        let next = hovered.then(|| hover_key.clone());
                        if this.hovered_tab != next {
                            this.hovered_tab = next;
                            cx.notify();
                        }
                    }))
                    .when_else(
                        editing,
                        |el| {
                            if pressed {
                                el.cursor_grabbing()
                            } else {
                                el.cursor_grab()
                            }
                        },
                        |el| el.cursor_pointer(),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                            this.tab_drag = Some(TabDrag {
                                key: press_key.clone(),
                                movable,
                                from: f32::from(event.position.x),
                                shift: 0.,
                            });
                            cx.notify();
                        }),
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        // The click is the tab's, not the island's.
                        cx.stop_propagation();
                        if this.editing {
                            return;
                        }
                        this.set_page(click_key.clone());
                        cx.notify();
                    }))
            })
            .into_any_element()
    }
}

use gpui::prelude::FluentBuilder as _;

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
}
