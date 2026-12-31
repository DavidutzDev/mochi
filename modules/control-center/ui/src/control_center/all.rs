//! All pages: the user's own and those of every module, each opening its
//! page, with a pin that keeps it in the navbar.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use mochi_ui_kit::Theme;
use mochi_ui_kit::keys;
use mochi_ui_kit::small::section_label;
use mochi_ui_kit::symbol::symbol;

use super::arrange::{Entry, HOME};
use super::{COLUMNS, ControlCenter, Grid, Model, TAB_ICON, keyed};

/// A page's tile, and the pin at its right.
const TILE: f32 = 52.;
const PIN: f32 = 32.;
/// The narrowest a tile still shows a page's name in.
const NARROW: f32 = 200.;

impl ControlCenter {
    pub(super) fn all(
        &self,
        model: &Model,
        grid: Grid,
        window: &mut Window,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // As many columns as the cards have, or two in a narrow panel.
        let columns = if grid.column < NARROW {
            2
        } else {
            COLUMNS as u16
        };
        let home = Entry::own(HOME, "Home", "home");
        let count = model.layout.home(&model.offered).len();
        let mut yours = vec![self.page_tile(&home, Some(count), model, window, t, cx)];
        for board in &model.layout.boards {
            let entry = Entry::from_board(board);
            yours.push(self.page_tile(&entry, Some(board.cards.len()), model, window, t, cx));
        }
        yours.push(self.new_tile(window, t, cx));

        let mut pages = model.pages.clone();
        pages.sort_by_key(|page| page.title.to_lowercase());
        let pages: Vec<AnyElement> = pages
            .iter()
            .map(|page| self.page_tile(page, None, model, window, t, cx))
            .collect();

        let group = |label: &'static str, tiles: Vec<AnyElement>, cx: &gpui::App| {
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
                        .grid()
                        .grid_cols(columns)
                        .gap(t.space_small)
                        .children(tiles),
                )
        };
        div()
            .flex_none()
            .w_full()
            .flex()
            .flex_col()
            .gap(t.space_huge)
            .child(group("Your pages", yours, cx))
            .when(!pages.is_empty(), |el| {
                el.child(group("Modules and plugins", pages, cx))
            })
            .child(
                t.text("The pinned pages are in the bar below. Drag one along it to move it.")
                    .whitespace_normal()
                    .text_size(t.text_caption)
                    .text_color(t.muted),
            )
            .into_any_element()
    }

    /// A page: a click opens it, its pin keeps it in the navbar.
    fn page_tile(
        &self,
        entry: &Entry,
        cards: Option<usize>,
        model: &Model,
        window: &mut Window,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let key = entry.key();
        let id = keyed("page", &key);
        let pin = (!entry.module.is_empty()).then(|| {
            let pinned = model.layout.pages.contains(&key);
            let id = keyed("pin", &key);
            let el = div()
                .id(id.clone())
                .relative()
                .flex_none()
                .size(px(PIN))
                .rounded(px(PIN / 2.))
                .flex()
                .items_center()
                .justify_center()
                .hover(|el| el.bg(t.raised))
                .tooltip(keys::tip(if pinned {
                    "Take it out of the bar"
                } else {
                    "Pin it to the bar"
                }))
                .child(
                    symbol("pin")
                        .size(TAB_ICON)
                        .filled(pinned)
                        .color(if pinned { t.foreground } else { t.muted }),
                );
            let this = cx.entity();
            let key = key.clone();
            keys::pressable(el, id, px(PIN / 2.), t, window, cx, move |_, cx| {
                this.update(cx, |this, cx| {
                    let mut layout = this.layout(cx);
                    if pinned {
                        layout.unpin(&key);
                    } else {
                        layout.pin(&key);
                    }
                    this.send(
                        "arrange-pages",
                        &[layout.pages.join(",")],
                        layout.clone(),
                        cx,
                    );
                    cx.notify();
                });
            })
        });
        let count = cards.map(|cards| match cards {
            1 => "1 card".to_owned(),
            cards => format!("{cards} cards"),
        });
        let tile =
            div()
                .id(id.clone())
                .relative()
                .h(px(TILE))
                .pl(t.space_medium)
                .pr(t.space_small)
                .flex()
                .items_center()
                .gap(t.space_small)
                .rounded(t.radius_field)
                .bg(t.surface)
                .hover(|el| el.bg(t.raised))
                .child(
                    symbol(entry.icon.clone().unwrap_or_default())
                        .size(TAB_ICON)
                        .color(t.muted),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(t.text(entry.title.clone()).truncate())
                        .children(count.map(|count| {
                            t.text(count).text_size(t.text_caption).text_color(t.muted)
                        })),
                )
                .children(pin);
        let this = cx.entity();
        keys::pressable_in(
            tile,
            id,
            t.radius_field,
            &self.scroll,
            t,
            window,
            cx,
            move |_, cx| {
                this.update(cx, |this, cx| {
                    this.go(&key);
                    cx.notify();
                });
            },
        )
        .into_any_element()
    }

    /// Outlined, as a card that isn't on the page yet.
    fn new_tile(&self, window: &mut Window, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let id = keyed("page", "new");
        let tile = div()
            .id(id.clone())
            .relative()
            .h(px(TILE))
            .px(t.space_medium)
            .flex()
            .items_center()
            .gap(t.space_small)
            .rounded(t.radius_field)
            .border_1()
            .border_color(t.highlight)
            .hover(|el| el.bg(t.surface))
            .child(symbol("add").size(TAB_ICON).color(t.foreground))
            .child(t.text("New page"));
        let this = cx.entity();
        keys::pressable_in(
            tile,
            id,
            t.radius_field,
            &self.scroll,
            t,
            window,
            cx,
            move |window, cx| {
                this.update(cx, |this, cx| {
                    this.new_board(window, cx);
                    cx.notify();
                });
            },
        )
        .into_any_element()
    }
}
