//! Arranging a page of cards: the home, or one of the user's own. The page
//! shows as it is, and the cards it doesn't have are in a row under it. A
//! card moves while it's dragged, onto the page, along it or off it, and
//! the others make room; a click adds one, its cross takes one off, and
//! from the keyboard Enter, the arrows and Delete do the same. A page of
//! one's own also has a name and an icon, above its cards.
//!
//! The changes are the draft's until Done, which sends the daemon what
//! changed. Escape and Cancel leave the page as it was.

use std::time::Duration;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, AppContext as _, Bounds, ClickEvent, Context, Entity, FocusHandle,
    InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent,
    ParentElement as _, Pixels, Point, Size, StatefulInteractiveElement as _, Styled as _,
    Subscription, Task, Window, div, point, px, size,
};
use mochi_ui_kit::button::{Tone, action_button, icon_button};
use mochi_ui_kit::keys;
use mochi_ui_kit::scroll::scroll_area;
use mochi_ui_kit::small::{look, section_label};
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::text_field::{TextEvent, TextField};
use mochi_ui_kit::{ActiveTheme as _, Theme, TransitionExt as _, ease};

use super::arrange::{
    BOARD, Board, Entry, HOME, Target, dropped, named, others, ranked, typed_name,
};
use super::{ControlCenter, DRAG_START, Face, Grid, Model, NAVBAR, Placed, keyed, located};

/// How far a card grows while it's dragged.
const LIFT: f32 = 0.02;
/// How close to an edge of the page a dragged card scrolls it, and how fast
/// at most, in pixels a second.
const EDGE: f32 = 56.;
const EDGE_SPEED: f32 = 700.;
/// The name field's width, and an icon to pick.
const NAME_WIDTH: f32 = 220.;
const ICON: f32 = 32.;
/// What a page is called until it has a name.
const UNNAMED: &str = "My page";

/// Pages to start from: a name, an icon, and the cards of it there are.
const STARTS: [(&str, &str, &[&str]); 3] = [
    (
        "Games",
        "sports_esports",
        &[
            "audio/volume",
            "battery/level",
            "media/now-playing",
            "network/status",
            "bluetooth/status",
        ],
    ),
    (
        "Work",
        "work",
        &[
            "clock/clock",
            "timer/timer",
            "notifications/missed",
            "weather/current",
            "clipboard/history",
        ],
    ),
    (
        "Music",
        "headphones",
        &["media/now-playing", "audio/volume", "bluetooth/status"],
    ),
];

/// A page of cards being arranged.
pub(super) struct Draft {
    /// Its cards, in order, those of modules that are off too.
    pub(super) on: Vec<String>,
    /// They as they were, to tell what changed.
    start: Vec<String>,
    /// Those taken off since, the last one first: they lead the ones to
    /// add.
    off: Vec<String>,
    /// The name and the icon, for a page of the user's own.
    board: Option<BoardDraft>,
    /// The page to show again when it's cancelled.
    back: String,
    /// Delete was pressed once.
    deleting: bool,
}

struct BoardDraft {
    /// The page as it was, unless it's new.
    was: Option<Board>,
    name: Entity<TextField>,
    /// What it's called when the name is left empty.
    unnamed: String,
    icon: String,
    /// The name and the icon a page to start from gave it: another one
    /// replaces them, not what the user picked.
    given: (String, String),
    _events: Subscription,
}

impl BoardDraft {
    fn name(&self, cx: &gpui::App) -> String {
        let typed = typed_name(self.name.read(cx).text());
        let typed = typed.trim();
        if typed.is_empty() {
            self.unnamed.clone()
        } else {
            typed.to_owned()
        }
    }

    fn was(&self) -> Option<&str> {
        self.was.as_ref().map(|board| board.name.as_str())
    }
}

/// A card being dragged.
pub(super) struct CardDrag {
    key: String,
    /// Where the card was pressed, from its corner.
    grab: Point<Pixels>,
    from: Point<Pixels>,
    pointer: Point<Pixels>,
    size: Size<Pixels>,
    /// The pointer went far enough for it to be a drag and not a click.
    active: bool,
    /// The page's cards before it, for Escape.
    before: Vec<String>,
    /// What it last went over, which makes room once until it's left.
    over: Option<Target>,
    /// Let go, it goes to its place; the task ends the drag.
    landing: Option<Task<()>>,
}

impl CardDrag {
    pub(super) fn landing(&self) -> bool {
        self.landing.is_some()
    }
}

impl ControlCenter {
    /// Starts arranging the page of cards shown.
    pub(super) fn edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let layout = self.layout(cx);
        let board = layout.board(&self.page).cloned();
        if board.is_none() {
            self.go(HOME);
        }
        // The pencil may have had the keyboard.
        self.take_focus = 3;
        let on = match &board {
            Some(board) => board.cards.clone(),
            None => layout.home(&super::entries(cx, "card")),
        };
        self.draft = Some(Draft {
            start: on.clone(),
            on,
            off: Vec::new(),
            board: board.map(|board| self.board_draft(Some(board), window, cx)),
            back: self.page.clone(),
            deleting: false,
        });
    }

    /// Starts a page of the user's own.
    pub(super) fn new_board(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let board = self.board_draft(None, window, cx);
        let name = board.name.clone();
        let back = self.page.clone();
        self.go(&format!("{BOARD}/"));
        // The name takes the keyboard.
        self.take_focus = 0;
        self.draft = Some(Draft {
            on: Vec::new(),
            start: Vec::new(),
            off: Vec::new(),
            board: Some(board),
            back,
            deleting: false,
        });
        cx.defer_in(window, move |_, window, cx| {
            name.update(cx, |name, cx| name.focus(window, cx));
        });
    }

    fn board_draft(
        &self,
        was: Option<Board>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> BoardDraft {
        let unnamed = match &was {
            Some(board) => board.name.clone(),
            None => self.layout(cx).free_name(UNNAMED),
        };
        let name = cx.new(|cx| {
            let mut name = TextField::new(cx);
            name.set_placeholder(unnamed.clone(), cx);
            if let Some(board) = &was {
                name.set_text(board.name.clone(), cx);
            }
            name
        });
        let events = cx.subscribe_in(&name, window, |this, name, event, _, cx| {
            match event {
                TextEvent::Changed => {
                    let text = name.read(cx).text().to_owned();
                    let kept = typed_name(&text);
                    if kept != text {
                        name.update(cx, |name, cx| name.set_text(kept, cx));
                    }
                }
                TextEvent::Submit => this.finish(cx),
                TextEvent::Escape => this.cancel(),
                TextEvent::Up | TextEvent::Down => {}
            }
            cx.notify();
        });
        let icon = was
            .as_ref()
            .map_or_else(|| "dashboard".to_owned(), |board| board.icon.clone());
        BoardDraft {
            given: match &was {
                // What it has is the user's.
                Some(_) => Default::default(),
                None => (String::new(), icon.clone()),
            },
            icon,
            was,
            name,
            unnamed,
            _events: events,
        }
    }

    fn board_edited(&mut self) -> Option<&mut BoardDraft> {
        self.draft.as_mut().and_then(|draft| draft.board.as_mut())
    }

    /// Why the page can't be kept as it is.
    fn problem(&self, model: &Model, cx: &gpui::App) -> Option<String> {
        let draft = self.draft.as_ref()?;
        let board = draft.board.as_ref()?;
        let name = board.name(cx);
        if model.layout.taken(&name, board.was()) {
            return Some(format!("There is a page called {name} already."));
        }
        None
    }

    /// Keeps the page, when something changed, and shows it.
    fn finish(&mut self, cx: &mut Context<Self>) {
        let model = self.model(cx);
        if self.problem(&model, cx).is_some() {
            return;
        }
        let Some(draft) = self.draft.take() else {
            return;
        };
        self.card_drag = None;
        self.take_focus = 3;
        let mut layout = model.layout;
        let Some(editing) = &draft.board else {
            if draft.on != draft.start {
                layout.keep_home(&model.offered, &draft.on);
                let args = [layout.order.join(","), layout.hidden.join(",")];
                self.send("arrange", &args, layout, cx);
            }
            return;
        };
        if draft.on.is_empty() {
            self.draft = Some(draft);
            return;
        }
        let board = Board {
            name: editing.name(cx),
            icon: editing.icon.clone(),
            cards: draft.on.clone(),
        };
        let page = board.key();
        if editing.was.as_ref() != Some(&board) {
            let args = [
                board.name.clone(),
                board.icon.clone(),
                board.cards.join(","),
                editing.was().unwrap_or_default().to_owned(),
            ];
            layout.keep_board(board, editing.was());
            self.send("save-page", &args, layout, cx);
        }
        self.go(&page);
    }

    /// Leaves the page as it was. While a card is dragged, only puts that
    /// back.
    pub(super) fn cancel(&mut self) {
        if let Some(drag) = self.card_drag.take()
            && drag.active
            && !drag.landing()
        {
            if let Some(draft) = &mut self.draft {
                draft.on = drag.before;
            }
            return;
        }
        if let Some(draft) = self.draft.take() {
            self.go(&draft.back);
            // The name had the keyboard.
            self.take_focus = 3;
        }
    }

    /// Deletes the page, when Delete is pressed again.
    fn delete(&mut self, cx: &mut Context<Self>) {
        let Some(draft) = &mut self.draft else {
            return;
        };
        if !draft.deleting {
            draft.deleting = true;
            return;
        }
        let Some(name) = draft
            .board
            .as_ref()
            .and_then(|board| board.was())
            .map(str::to_owned)
        else {
            return;
        };
        self.draft = None;
        self.card_drag = None;
        let mut layout = self.layout(cx);
        layout.delete_board(&name);
        self.send("delete-page", &[name], layout, cx);
        self.go(HOME);
    }

    /// Puts a card at `target` on the page, or takes it off.
    fn put(&mut self, key: &str, target: &Target) {
        if let Some(draft) = &mut self.draft {
            draft.on = dropped(&draft.on, key, target);
            draft.deleting = false;
            draft.off.retain(|other| other != key);
            // The card may have had the keyboard where it was.
            self.take_focus = 3;
            if *target == Target::Off {
                draft.off.insert(0, key.to_owned());
                self.tray_scroll.set_offset(point(px(0.), px(0.)));
            }
        }
    }

    // Dragging.

    /// The pointer moved with a card: the others make room where it would
    /// go.
    pub(super) fn card_moved(&mut self, position: Point<Pixels>) {
        let Some(drag) = &mut self.card_drag else {
            return;
        };
        if drag.landing() {
            return;
        }
        drag.pointer = position;
        let by = position - drag.from;
        drag.active |= f32::from(by.x).abs().max(f32::from(by.y).abs()) >= DRAG_START;
        if !drag.active {
            return;
        }
        let half = point(drag.size.width / 2., drag.size.height / 2.);
        let center = drag.pointer - drag.grab + half;
        let over = if position.y >= self.tray_zone.get().top() {
            Some(Target::Off)
        } else {
            target(&drag.key, center - self.page_box.get().origin, &self.placed)
        };
        if over == drag.over {
            return;
        }
        drag.over.clone_from(&over);
        let key = drag.key.clone();
        if let Some(over) = over {
            self.put(&key, &over);
        }
    }

    /// Lets go of a card, which goes to its place. Whether it was dragged.
    pub(super) fn card_released(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(drag) = &mut self.card_drag else {
            return false;
        };
        if !drag.active {
            self.card_drag = None;
            return false;
        }
        if drag.landing.is_none() {
            let time = cx.theme().fast;
            drag.landing = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(time).await;
                let _ = this.update(cx, |this, cx| {
                    this.card_drag = None;
                    cx.notify();
                });
            }));
        }
        true
    }

    /// Scrolls the page while a card is held near its top or bottom.
    pub(super) fn scroll_with_drag(&mut self, window: &mut Window) {
        let Some(drag) = self
            .card_drag
            .as_ref()
            .filter(|drag| drag.active && !drag.landing())
        else {
            return;
        };
        let view = self.scroll.bounds();
        let y = drag.pointer.y;
        if !(view.top()..view.bottom()).contains(&y) {
            return;
        }
        let near = |distance: Pixels| (1. - f32::from(distance) / EDGE).clamp(0., 1.);
        let speed = near(view.bottom() - y) - near(y - view.top());
        if speed == 0. {
            return;
        }
        let offset = self.scroll.offset();
        // About a frame's worth; the next one asks for the one after.
        let step = px(speed * EDGE_SPEED / 60.);
        let next = (offset.y - step).clamp(-self.scroll.max_offset().y, px(0.));
        if next != offset.y {
            self.scroll.set_offset(point(offset.x, next));
            window.request_animation_frame();
        }
    }

    // Drawing.

    /// The page being arranged, which scrolls.
    pub(super) fn editor(
        &mut self,
        model: &Model,
        on: &[String],
        grid: Grid,
        window: &mut Window,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (placed, bottom) = self.lay(named(&model.offered, on), grid, t, cx);
        self.placed.clone_from(&placed);
        if placed.is_empty() {
            return self.empty_page(model, window, t, cx);
        }
        let cards: Vec<AnyElement> = placed
            .iter()
            .map(|card| self.edit_card(card, card.bounds.size, true, window, t, cx))
            .collect();
        div()
            .relative()
            .flex_none()
            .w_full()
            .h(bottom)
            .children(cards)
            .child(located(&self.page_box))
            .into_any_element()
    }

    /// The cards to add, in a row under the page that's always there: a
    /// click adds one, and a card of the page dropped here is taken off.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn tray(
        &mut self,
        model: &Model,
        on: &[String],
        grid: Grid,
        margin: f32,
        window: &mut Window,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let off = self.draft.as_ref().map(|draft| draft.off.clone());
        let cards = ranked(&others(&model.offered, on), &off.unwrap_or_default());
        // One row of them, each as wide as it would be on the page.
        let mut left = px(0.);
        let mut placed = Vec::new();
        for entry in cards {
            let real = grid.bounds((0, 0), self.cells(&entry, grid, t, cx)).size;
            let place = Bounds::new(point(left, px(0.)), size(real.width, t.tile_height));
            left += real.width + px(grid.gap);
            placed.push((
                Placed {
                    entry,
                    bounds: place,
                },
                real,
            ));
        }
        self.tray.clear();
        self.tray
            .extend(placed.iter().map(|(card, _)| card.clone()));
        let dragging = self.card_drag.as_ref().is_some_and(|drag| drag.active);
        let row = if placed.is_empty() {
            div()
                .mx(px(margin))
                .h(t.tile_height)
                .flex()
                .items_center()
                .justify_center()
                .child(
                    t.text(if dragging {
                        "Drop it here to take it off the page."
                    } else {
                        "Every card is on this page."
                    })
                    .text_color(t.muted),
                )
                .into_any_element()
        } else {
            let cards: Vec<AnyElement> = placed
                .iter()
                .map(|(card, real)| self.edit_card(card, *real, false, window, t, cx))
                .collect();
            scroll_area("tray")
                .horizontal()
                .track(&self.tray_scroll)
                .mx(px(margin))
                .h(t.tile_height)
                .child(
                    div()
                        .relative()
                        .flex_none()
                        .w((left - px(grid.gap)).max(px(0.)))
                        .h_full()
                        .children(cards)
                        .child(located(&self.tray_box)),
                )
                .into_any_element()
        };
        div()
            .relative()
            .flex_none()
            .w_full()
            .flex()
            .flex_col()
            .child(located(&self.tray_zone))
            .child(
                div()
                    .mx(px(margin))
                    .mt(t.space_medium)
                    .mb(t.space_small)
                    .child(section_label("Add a card", cx)),
            )
            .child(row)
            .into_any_element()
    }

    /// The handle that takes the keyboard for a card, kept while the page is
    /// arranged.
    fn card_focus(&mut self, id: &str, cx: &mut Context<Self>) -> FocusHandle {
        self.card_focuses
            .entry(id.to_owned())
            .or_insert_with(|| cx.focus_handle())
            .clone()
    }

    /// A card while arranging: on the page, or among those to add. `real` is
    /// its size on the page.
    fn edit_card(
        &mut self,
        card: &Placed,
        real: Size<Pixels>,
        on_page: bool,
        window: &mut Window,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let key = card.entry.key();
        let kind = if on_page { "kept" } else { "offered" };
        let name = format!("{kind}:{key}");
        let id = keyed(kind, &key);
        let place = card.bounds;
        let slot = div().absolute().w(place.size.width).h(place.size.height);
        let focus = self.card_focus(&name, cx);
        // Its place stays open while it follows the pointer, and keeps the
        // keyboard, for Escape.
        if self
            .card_drag
            .as_ref()
            .is_some_and(|drag| drag.active && drag.key == key)
        {
            return slot
                .track_focus(&focus)
                .left(place.origin.x)
                .top(place.origin.y)
                .rounded(t.radius_surface)
                .border_1()
                .border_dashed()
                .border_color(t.accent)
                .into_any_element();
        }

        let lit = self.hovered_card.as_ref() == Some(&key);
        let face = if on_page {
            Face::Kept
        } else {
            Face::Offered { lit }
        };
        let frame = self.face(&card.entry, place.size, face, t, cx);
        let ringed = look::keyboard_focused(&id, &focus, window, cx);
        // Moving it with the arrows may take it past the edge.
        let at = keyed(&name, &format!("{:?}", place.origin));
        let (of, scroll) = if on_page {
            (self.page_box.clone(), self.scroll.clone())
        } else {
            (self.tray_box.clone(), self.tray_scroll.clone())
        };
        let reveal = keys::reveal(&at, ringed, &scroll, window, cx);

        // Over the card: its controls rest while it's arranged.
        let press_key = key.clone();
        let click_key = key.clone();
        let handle = div()
            .id(id)
            .absolute()
            .inset_0()
            // The wheel still scrolls what the card is in.
            .block_mouse_except_scroll()
            .track_focus(&focus.tab_stop(true))
            .cursor_grab()
            .on_hover(self.hover_card(key.clone(), cx))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    let before = this.draft.as_ref().map(|draft| draft.on.clone());
                    this.card_drag = Some(CardDrag {
                        key: press_key.clone(),
                        grab: event.position - of.get().origin - place.origin,
                        from: event.position,
                        pointer: event.position,
                        size: real,
                        active: false,
                        before: before.unwrap_or_default(),
                        over: None,
                        landing: None,
                    });
                    cx.notify();
                }),
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                // The click is the card's, not the island's.
                cx.stop_propagation();
                if !on_page && !this.released {
                    this.add(&click_key, window, cx);
                    cx.notify();
                }
            }))
            .on_key_down({
                let key = key.clone();
                cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                    if on_page && this.card_key(&key, &event.keystroke.key, window, cx) {
                        cx.stop_propagation();
                        cx.notify();
                    }
                })
            })
            .when(ringed, |el| el.child(keys::ring(t.radius_surface, 0., t)));

        let corner = div().absolute().top(t.space_tiny).right(t.space_tiny);
        let corner = if on_page {
            // The press is the cross's: it doesn't start a drag.
            corner
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    icon_button(keyed("remove", &key), "close")
                        .size(14.) // design: small in the card's corner, 28 pixels to click
                        .tone(Tone::Neutral)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.put(&key, &Target::Off);
                            cx.notify();
                        })),
                )
        } else {
            corner
                .size(px(28.)) // design: as large as the cross
                .rounded(px(14.))
                .flex()
                .items_center()
                .justify_center()
                .bg(if lit { t.accent } else { t.raised })
                .child(symbol("add").size(t.text_body.into()).color(if lit {
                    t.on_accent
                } else {
                    t.foreground
                }))
        };
        let slot = slot
            .child(frame)
            // The plus is a sign, under what takes the click; the cross is
            // a button over it.
            .map(|el| {
                if on_page {
                    el.child(handle).child(corner)
                } else {
                    el.child(corner).child(handle)
                }
            })
            // The others slide to make room.
            .transition(
                keyed("slot", &name),
                place.origin,
                t.move_,
                ease::out_cubic,
                |el, at| el.left(at.x).top(at.y),
            );
        let Some(reveal) = reveal else {
            return slot.into_any_element();
        };
        // Where it goes, not where it's sliding from.
        let goes = div()
            .absolute()
            .left(place.origin.x)
            .top(place.origin.y)
            .w(place.size.width)
            .h(place.size.height)
            .child(reveal);
        div()
            .absolute()
            .inset_0()
            .child(slot)
            .child(goes)
            .into_any_element()
    }

    /// Adds a card at the end of the page. The keyboard goes to the next
    /// one to add.
    fn add(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let tray: Vec<String> = self.tray.iter().map(|card| card.entry.key()).collect();
        let at = tray.iter().position(|other| other == key);
        let next = at.and_then(|at| tray.get(at + 1).or_else(|| tray.get(at.checked_sub(1)?)));
        let next = next.map(|key| format!("offered:{key}"));
        self.put(key, &Target::End);
        // It went after the others: show it.
        self.scroll
            .set_offset(point(px(0.), -self.scroll.max_offset().y));
        self.to_end = 2;
        self.keyboard_to(next, window, cx);
    }

    /// Moves the keyboard to a card, or to the panel without one.
    fn keyboard_to(&mut self, id: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let focus = match id {
            Some(id) => self.card_focus(&id, cx),
            None => self.focus.clone(),
        };
        window.focus(&focus, cx);
    }

    /// A key pressed on a card of the page. Whether it did something.
    fn card_key(
        &mut self,
        key: &str,
        pressed: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let shown: Vec<String> = self.placed.iter().map(|card| card.entry.key()).collect();
        let Some(at) = shown.iter().position(|other| other == key) else {
            return false;
        };
        let before = at.checked_sub(1).map(|at| shown[at].clone());
        let after = shown.get(at + 1).cloned();
        match pressed {
            "left" | "up" => {
                if let Some(before) = before {
                    self.put(key, &Target::At(before));
                }
            }
            "right" | "down" => {
                if let Some(after) = after {
                    self.put(key, &Target::At(after));
                }
            }
            "delete" | "backspace" => {
                self.put(key, &Target::Off);
                let next = after.or(before).map(|key| format!("kept:{key}"));
                self.keyboard_to(next, window, cx);
            }
            _ => return false,
        }
        true
    }

    /// The card that follows the pointer, or goes to its place once it's
    /// let go, over everything else.
    pub(super) fn floating(
        &self,
        model: &Model,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let drag = self.card_drag.as_ref().filter(|drag| drag.active)?;
        let entry = model.offered.iter().find(|entry| entry.key() == drag.key)?;
        let sheet = self.sheet.get().origin;
        let held = drag.pointer - drag.grab - sheet;
        let slot = |cards: &[Placed], of: Bounds<Pixels>| {
            let card = cards.iter().find(|card| card.entry.key() == drag.key)?;
            Some(of.origin - sheet + card.bounds.origin)
        };
        let landing = drag.landing();
        let at = if landing {
            slot(&self.placed, self.page_box.get())
                .or_else(|| slot(&self.tray, self.tray_box.get()))
                .unwrap_or(held)
        } else {
            held
        };
        let grow = if landing { 0. } else { LIFT / 2. };
        let (dx, dy) = (drag.size.width * grow, drag.size.height * grow);
        let frame = self.face(entry, drag.size, Face::Lifted, t, cx);
        Some(
            div()
                .absolute()
                .w(drag.size.width)
                .h(drag.size.height)
                .child(frame.left(-dx).right(-dx).top(-dy).bottom(-dy))
                // Its controls stay at rest under the pointer.
                .child(div().absolute().inset_0().occlude().cursor_grabbing())
                .transition(
                    "floating",
                    at,
                    if landing { t.fast } else { Duration::ZERO },
                    ease::out_cubic,
                    |el, at| el.left(at.x).top(at.y),
                )
                .into_any_element(),
        )
    }

    /// The page without a card yet: what to do, and pages to start from.
    fn empty_page(
        &self,
        model: &Model,
        window: &mut Window,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let board = self
            .draft
            .as_ref()
            .is_some_and(|draft| draft.board.is_some());
        let mut starts = Vec::new();
        if board {
            let home = model.layout.home(&model.offered);
            if !home.is_empty() {
                starts.push(("Home's cards".to_owned(), None, home));
            }
            for (name, icon, cards) in STARTS {
                let cards: Vec<String> = cards.iter().map(|card| (*card).to_owned()).collect();
                let cards: Vec<String> = named(&model.offered, &cards)
                    .iter()
                    .map(Entry::key)
                    .collect();
                // One card isn't worth a button.
                if cards.len() > 1 {
                    starts.push((name.to_owned(), Some(icon), cards));
                }
            }
        }
        let starts: Vec<AnyElement> = starts
            .into_iter()
            .map(|(name, icon, cards)| {
                let look = icon.unwrap_or("home");
                action_button(keyed("start", &name), window, cx)
                    .icon(look)
                    .text(name.clone())
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.start_from(icon.map(|icon| (name.as_str(), icon)), &cards, window, cx);
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();
        div()
            .relative()
            .flex_none()
            .w_full()
            .min_h(t.tile_height * 1.5)
            .py(t.space_large)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(t.space_medium)
            .rounded(t.radius_surface)
            .border_1()
            .border_dashed()
            .border_color(t.highlight)
            .child(
                t.text(if starts.is_empty() {
                    "Click a card below, or drag it here."
                } else {
                    "Click a card below, drag it here, or start from:"
                })
                .text_color(t.muted),
            )
            .when(!starts.is_empty(), |el| {
                el.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .justify_center()
                        .gap(t.space_small)
                        .children(starts),
                )
            })
            .child(located(&self.page_box))
            .into_any_element()
    }

    /// Fills the page with the cards of another, and takes its name and
    /// icon while it has none of its own.
    fn start_from(
        &mut self,
        named: Option<(&str, &str)>,
        cards: &[String],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let free = named.map(|(name, icon)| (self.layout(cx).free_name(name), icon.to_owned()));
        let Some(draft) = &mut self.draft else {
            return;
        };
        draft.on = cards.to_vec();
        if let Some(board) = &mut draft.board
            && let Some((name, icon)) = free
        {
            if board.name.read(cx).text() == board.given.0 {
                board.given.0.clone_from(&name);
                board.name.update(cx, |field, cx| field.set_text(name, cx));
            }
            if board.icon == board.given.1 {
                board.given.1.clone_from(&icon);
                board.icon = icon;
            }
        }
        // The button that was pressed is gone; the name comes next.
        if let Some(board) = &draft.board {
            board.name.update(cx, |field, cx| {
                field.focus(window, cx);
                field.select_all(cx);
            });
        }
    }

    /// The name and the icon of a page of the user's own, above its cards.
    pub(super) fn board_header(
        &self,
        model: &Model,
        window: &mut Window,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let board = self.draft.as_ref()?.board.as_ref()?;
        let input = board.name.clone();
        let focused = input.read(cx).is_focused(window);
        let name = div()
            .id("name")
            .flex_none()
            .w(px(NAME_WIDTH))
            .h(t.control_height)
            .flex()
            .items_center()
            .px(t.space_medium)
            .rounded(t.radius_field)
            .bg(t.surface)
            .border_1()
            .border_color(if focused { t.accent } else { t.highlight })
            .cursor_text()
            .on_click({
                let input = input.clone();
                move |_, window, cx| input.update(cx, |input, cx| input.focus(window, cx))
            })
            .child(div().flex_1().min_w_0().overflow_hidden().child(input));
        let icons: Vec<AnyElement> = model
            .layout
            .icons
            .iter()
            .map(|icon| {
                let picked = icon.value == board.icon;
                let id = keyed("icon", &icon.value);
                let el = div()
                    .id(id.clone())
                    .relative()
                    .flex_none()
                    .size(px(ICON))
                    .rounded(px(ICON / 2.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .map(|el| {
                        if picked {
                            el.bg(t.foreground)
                        } else {
                            el.hover(|el| el.bg(t.raised))
                        }
                    })
                    .tooltip(keys::tip(icon.label.clone()))
                    .child(
                        symbol(icon.value.clone())
                            .size(super::TAB_ICON)
                            .color(if picked { t.background } else { t.muted }),
                    );
                let this = cx.entity();
                let value = icon.value.clone();
                keys::pressable(el, id, px(ICON / 2.), t, window, cx, move |_, cx| {
                    this.update(cx, |this, cx| {
                        if let Some(board) = this.board_edited() {
                            board.icon.clone_from(&value);
                        }
                        cx.notify();
                    });
                })
                .into_any_element()
            })
            .collect();
        let header = div()
            .flex_none()
            .w_full()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(t.space_medium)
            .child(name)
            .child(div().flex().flex_wrap().gap(t.space_tiny).children(icons));
        Some(header.into_any_element())
    }

    /// In place of the navbar while arranging: what to do, and Done.
    pub(super) fn edit_bar(
        &self,
        model: &Model,
        margin: f32,
        window: &mut Window,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(draft) = &self.draft else {
            return gpui::Empty.into_any_element();
        };
        let problem = self.problem(model, cx);
        let bare = draft.board.is_some() && draft.on.is_empty();
        let old = draft
            .board
            .as_ref()
            .is_some_and(|board| board.was.is_some());
        let on_card = window.last_input_was_keyboard()
            && self
                .card_focuses
                .iter()
                .any(|(id, focus)| id.starts_with("kept:") && focus.is_focused(window));
        let wrong = problem.is_some();
        let hint = match problem {
            Some(problem) => problem,
            None if draft.deleting => "The other pages keep their cards.".to_owned(),
            None if bare => "A page needs at least one card.".to_owned(),
            None if on_card => "The arrows move the card, Delete takes it off.".to_owned(),
            None => "Drag a card to move it, click one below to add it.".to_owned(),
        };
        let delete = old.then(|| {
            action_button("delete-page", window, cx)
                .text(if draft.deleting {
                    "Delete it for good"
                } else {
                    "Delete page"
                })
                .tone(if draft.deleting {
                    Tone::Danger
                } else {
                    Tone::Ghost
                })
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.delete(cx);
                    cx.notify();
                }))
        });
        let cancel = action_button("cancel", window, cx)
            .text("Cancel")
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.card_drag = None;
                this.cancel();
                cx.notify();
            }));
        let done = action_button("done", window, cx)
            .text("Done")
            .tone(Tone::Accent)
            .disabled(wrong || bare)
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.finish(cx);
                cx.notify();
            }));
        div()
            .flex_none()
            .w_full()
            .h(px(NAVBAR))
            .px(px(margin))
            .flex()
            .items_center()
            .gap(t.space_small)
            .child(
                t.text(hint)
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(t.text_caption)
                    .text_color(if wrong { t.danger } else { t.muted }),
            )
            .children(delete)
            .child(cancel)
            .child(done)
            .into_any_element()
    }
}

/// What a dragged card is over, its middle at `at` in the page's box: a card
/// of the page, or the room after them. Its own place, open for it, is
/// nothing.
fn target(key: &str, at: Point<Pixels>, placed: &[Placed]) -> Option<Target> {
    // The gaps between cards belong to the nearest.
    let near = |card: &Placed| {
        let gap = point(px(8.), px(8.)); // design: a little over half the gap between cards
        Bounds::from_corners(card.bounds.origin - gap, card.bounds.bottom_right() + gap)
            .contains(&at)
    };
    let own = |card: &&Placed| card.entry.key() == key;
    if placed.iter().filter(own).any(near) {
        return None;
    }
    match placed.iter().find(|card| near(card)) {
        Some(card) => Some(Target::At(card.entry.key())),
        None => Some(Target::End),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placed(module: &str, x: f32, y: f32) -> Placed {
        Placed {
            entry: Entry {
                module: module.to_owned(),
                id: "card".to_owned(),
                ..Entry::default()
            },
            bounds: Bounds::new(point(px(x), px(y)), size(px(100.), px(50.))),
        }
    }

    #[test]
    fn a_dragged_card_goes_where_its_middle_is() {
        // Two cards in a row and one under them.
        let cards = [
            placed("a", 0., 0.),
            placed("b", 110., 0.),
            placed("c", 0., 60.),
        ];
        let over = |key: &str, x: f32, y: f32| target(key, point(px(x), px(y)), &cards);
        let at = |module: &str| Some(Target::At(format!("{module}/card")));
        assert_eq!(over("a/card", 160., 25.), at("b"));
        assert_eq!(over("a/card", 50., 25.), None);
        assert_eq!(over("a/card", 160., 85.), Some(Target::End));
        assert_eq!(over("x/card", 50., 55.), at("a"));
    }

    #[test]
    fn pages_to_start_from_name_real_cards() {
        for (name, _, cards) in STARTS {
            assert_eq!(typed_name(name), name);
            assert!(cards.iter().all(|card| card.split('/').count() == 2));
        }
    }
}
