//! The menus the settings' rows ask for, drawn over the panel: choices with
//! a search, the time zones, the fonts and the color picker. The arrows
//! move in them, Enter picks, Escape or a click beside them closes them,
//! and the row that opened one gets the keyboard back.

use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Bounds, Context, Entity, Focusable as _, FontWeight, Hsla,
    InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton, ParentElement as _, Pixels,
    SharedString, StatefulInteractiveElement as _, Styled as _, TextRun, Window, div, font, point,
    px, uniform_list,
};
use mochi_ui_kit::contrast::readable;
use mochi_ui_kit::measure::measured;
use mochi_ui_kit::scroll::scroll_area;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::theme::{Fonts, parse_color};
use mochi_ui_kit::zone_picker::{ZonePicker, ZonePickerEvent};
use mochi_ui_kit::zones::{Titles, Zone};
use mochi_ui_kit::{ActiveTheme as _, Theme, Value, payload};

use super::plan::{self, Hook};
use super::{Panel, WIDTH};
use crate::color_popover::{ColorPopover, Picked};
use crate::entry::EntryEvent;
use crate::keys;
use crate::option::OptionView;
use crate::shared::{MenuChoice, Popup, PopupKind, PopupOwner, Settings};

const CHOICE_WIDTH: f32 = 240.;
/// One with a second line per entry, or a search.
const WIDE_CHOICE_WIDTH: f32 = 320.;
const CHOICE_MAX_HEIGHT: f32 = 360.;
/// A menu entry with a second line, and one whose second line wraps.
const DETAIL_ROW: f32 = 46.;
const TALL_ROW: f32 = 62.;
const ZONES_SIZE: (f32, f32) = (320., 380.);
const FONTS_SIZE: (f32, f32) = (300., 340.);
const SWATCH: f32 = 14.;
const MENU_ICON: f32 = 18.;

/// An option row as the menus' owner.
struct OptionOwner(Entity<OptionView>);

impl PopupOwner for OptionOwner {
    fn choices(&self, cx: &App) -> Vec<MenuChoice> {
        self.0
            .read(cx)
            .choices(cx)
            .into_iter()
            .map(|choice| MenuChoice {
                value: choice.value,
                label: choice.label,
                detail: choice.detail,
                icon: choice.icon,
                colors: choice.colors,
            })
            .collect()
    }

    fn closed(&self, window: &mut Window, cx: &mut App) {
        self.0
            .update(cx, |option, cx| option.menu_closed(window, cx));
    }

    fn is_picked(&self, value: &str, cx: &App) -> bool {
        self.0.read(cx).is_picked(value, cx)
    }

    fn pick(&self, value: &str, _window: &mut Window, cx: &mut App) {
        self.0.update(cx, |option, cx| option.pick(value, cx));
    }

    fn multiple(&self, cx: &App) -> bool {
        self.0.read(cx).multiple()
    }

    fn searchable(&self, cx: &App) -> bool {
        self.0.read(cx).searchable(cx)
    }

    fn custom(&self, cx: &App) -> bool {
        self.0.read(cx).custom(cx)
    }

    fn filtered(&self, cx: &App) -> bool {
        self.0.read(cx).filtered(cx)
    }

    fn searched(&self, text: &str, _window: &mut Window, cx: &mut App) {
        self.0.update(cx, |option, cx| option.searched(text, cx));
    }

    fn value(&self, cx: &App) -> Value {
        self.0.read(cx).value().clone()
    }

    fn send_now(&self, value: Value, _window: &mut Window, cx: &mut App) {
        self.0.update(cx, |option, cx| option.send_now(value, cx));
    }

    fn send_soon(&self, value: Value, _window: &mut Window, cx: &mut App) {
        self.0.update(cx, |option, cx| option.send_soon(value, cx));
    }
}

/// A color option's value for the picker: black when it has none yet.
fn color_of(value: &Value) -> String {
    match value {
        Value::String(value) => value.clone(),
        _ => "#000000".to_owned(), // design: a value to edit, not a color to draw
    }
}

/// The settings' time zones for the picker, `None` while they're read.
fn zones_of(value: &Value) -> Option<Vec<Zone>> {
    match value {
        Value::Array(_) => Some(payload(value)),
        _ => None,
    }
}

/// The zones checked in the picker: a list's values, or the one value.
fn chosen_zones(popup: &Popup, cx: &App) -> Vec<String> {
    let value = popup.owner.value(cx);
    let text = |value: &Value| match value {
        Value::String(text) => text.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    };
    if popup.owner.multiple(cx) {
        value
            .as_array()
            .map(|values| values.iter().map(text).collect())
            .unwrap_or_default()
    } else {
        vec![text(&value)]
    }
}

/// How wide `text` is as a caption.
fn caption_width(text: &str, t: &Theme, window: &Window) -> f32 {
    let mut face = font(t.font_family.clone());
    face.weight = FontWeight::NORMAL;
    let run = TextRun {
        len: text.len(),
        font: face,
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window.text_system().shape_line(
        SharedString::from(text.to_owned()),
        t.text_caption,
        &[run],
        None,
    );
    f32::from(line.width)
}

impl Panel {
    /// A row asks for a menu.
    pub(super) fn popup_for(
        &mut self,
        kind: &str,
        owner: Entity<OptionView>,
        anchor: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(kind) = PopupKind::parse(kind) else {
            return;
        };
        let popup = Popup {
            kind,
            owner: Rc::new(OptionOwner(owner)),
            anchor,
        };
        self.open_popup(popup, window, cx);
    }

    pub(super) fn open_popup(&mut self, popup: Popup, window: &mut Window, cx: &mut Context<Self>) {
        self.close_popup(window, cx);
        self.menu_query.clear();
        self.font_query.clear();
        self.menu_at = None;
        self.menu_list.set_offset(point(px(0.), px(0.)));
        match popup.kind {
            PopupKind::Choice => {
                let custom = popup.owner.custom(cx);
                self.menu_search.update(cx, |entry, cx| {
                    entry.clear(cx);
                    entry.set_placeholder(
                        if custom {
                            "Search, or type one…"
                        } else {
                            "Search…"
                        },
                        cx,
                    );
                });
                // From the one in use, unless the menu picks several.
                if !popup.owner.multiple(cx) {
                    self.menu_at = popup
                        .owner
                        .choices(cx)
                        .iter()
                        .position(|choice| popup.owner.is_picked(&choice.value, cx));
                }
                let focus = if popup.owner.searchable(cx) {
                    self.menu_search.focus_handle(cx)
                } else {
                    self.menu_focus.clone()
                };
                window.focus(&focus, cx);
            }
            PopupKind::Zones => {
                let settings = Settings::read(cx);
                let zones = zones_of(&settings.timezones);
                let picker = cx.new(|cx| {
                    let mut picker = ZonePicker::new(window, cx);
                    picker.set_zones(zones, cx);
                    picker.set_custom(true, cx);
                    picker.set_field_color(cx.theme().highlight, cx);
                    picker.set_titles(
                        Titles {
                            chosen: "Chosen".into(),
                            suggested: String::new(),
                            all: "Every zone, west to east".into(),
                        },
                        cx,
                    );
                    picker
                });
                picker.update(cx, |picker, cx| picker.focus_search(window, cx));
                let events = cx.subscribe_in(&picker, window, |this, _, event, window, cx| {
                    let Some(popup) = this.popup.clone() else {
                        return;
                    };
                    match event {
                        ZonePickerEvent::Picked(value) => {
                            popup.owner.pick(value, window, cx);
                            if !popup.owner.multiple(cx) {
                                this.close_popup(window, cx);
                            }
                        }
                        ZonePickerEvent::Closed => this.close_popup(window, cx),
                    }
                    cx.notify();
                });
                self.zone_picker = Some((picker, events));
            }
            PopupKind::Font => {
                self.font_search.update(cx, |entry, cx| entry.clear(cx));
                let focus = self.font_search.focus_handle(cx);
                window.focus(&focus, cx);
            }
            PopupKind::Color => {
                let value = color_of(&popup.owner.value(cx));
                let popover = cx.new(|cx| ColorPopover::new(&value, window, cx));
                let owner = popup.owner.clone();
                let picked =
                    cx.subscribe_in(&popover, window, move |_, _, Picked(value), window, cx| {
                        owner.send_soon(Value::String(value.clone()), window, cx);
                    });
                self.color = Some((popover, picked));
            }
        }
        self.popup = Some(popup);
        cx.notify();
    }

    pub(super) fn close_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(popup) = self.popup.take() {
            self.zone_picker = None;
            self.color = None;
            popup.owner.closed(window, cx);
            cx.notify();
        }
    }

    /// What the open menu lists for what's typed in its search.
    fn menu_entries(&self, popup: &Popup, cx: &App) -> Vec<MenuChoice> {
        let owner = &popup.owner;
        plan::entries(
            &owner.choices(cx),
            &self.menu_query,
            owner.filtered(cx),
            owner.custom(cx),
        )
    }

    pub(super) fn on_menu_search(
        &mut self,
        event: &EntryEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(popup) = self.popup.clone() else {
            return;
        };
        match event {
            EntryEvent::Edited(text) => {
                self.menu_query = text.clone();
                // The first match, for Enter.
                self.menu_at = (!text.trim().is_empty()).then_some(0);
                self.menu_list.set_offset(point(px(0.), px(0.)));
                // A search that asks someone, like the weather's places.
                popup.owner.searched(text, window, cx);
            }
            EntryEvent::Accepted(_) => self.pick_at(window, cx),
            EntryEvent::Up => self.move_in_menu(-1, cx),
            EntryEvent::Down => self.move_in_menu(1, cx),
            EntryEvent::Done => {}
        }
        cx.notify();
    }

    fn move_in_menu(&mut self, by: isize, cx: &mut Context<Self>) {
        if let Some(popup) = self.popup.clone() {
            let count = self.menu_entries(&popup, cx).len();
            self.menu_at = plan::next_entry(self.menu_at, by, count);
            cx.notify();
        }
    }

    /// Picks the entry the arrows are on.
    fn pick_at(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let entry = self
            .popup
            .clone()
            .and_then(|popup| self.menu_entries(&popup, cx).into_iter().nth(self.menu_at?));
        if let Some(entry) = entry {
            self.pick_choice(&entry.value, window, cx);
        }
    }

    fn pick_choice(&mut self, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(popup) = self.popup.clone() else {
            return;
        };
        popup.owner.pick(value, window, cx);
        // A list picks several, maybe from the same search: the menu and
        // the search stay.
        if !popup.owner.multiple(cx) {
            self.close_popup(window, cx);
        }
        cx.notify();
    }

    /// The keys of a menu without a search.
    fn on_menu_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.menu_focus.is_focused(window) {
            return;
        }
        match event.keystroke.key.as_str() {
            "up" => self.move_in_menu(-1, cx),
            "down" => self.move_in_menu(1, cx),
            "enter" | "space" => self.pick_at(window, cx),
            "tab" => self.close_popup(window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    pub(super) fn on_font_search(
        &mut self,
        event: &EntryEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            EntryEvent::Edited(text) => self.font_query = text.clone(),
            EntryEvent::Accepted(_) => {
                if let Some(first) = self.fonts.first().cloned() {
                    self.pick_font(first.as_ref(), window, cx);
                }
            }
            EntryEvent::Done | EntryEvent::Up | EntryEvent::Down => {}
        }
        cx.notify();
    }

    fn pick_font(&mut self, family: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(popup) = self.popup.clone() {
            popup
                .owner
                .send_now(Value::String(family.to_owned()), window, cx);
        }
        self.close_popup(window, cx);
    }

    /// The open menu, over a layer that closes it on a click beside it.
    pub(super) fn menus(
        &mut self,
        popup: &Popup,
        height: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let t = cx.theme().legible();
        let origin = self.bounds.get().origin;
        let hook = Hook {
            left: f32::from(popup.anchor.left() - origin.x),
            right: f32::from(popup.anchor.right() - origin.x),
            top: f32::from(popup.anchor.top() - origin.y),
            bottom: f32::from(popup.anchor.bottom() - origin.y),
        };
        let margin = f32::from(t.space_medium);
        let at = |size: (f32, f32)| plan::place(hook, size, (WIDTH, height), margin);
        let catcher = div()
            .id("settings-menu-catcher")
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.close_popup(window, cx);
                    // The click closes the menu and does nothing else.
                    window.prevent_default();
                }),
            )
            .into_any_element();
        let menu = match popup.kind {
            PopupKind::Choice => self.choice_menu(popup, &at, window, cx),
            PopupKind::Zones => {
                let (x, y) = at(ZONES_SIZE);
                let chosen = chosen_zones(popup, cx);
                let picker = self.zone_picker.as_ref().map(|(picker, _)| picker.clone());
                if let Some(picker) = &picker {
                    picker.update(cx, |picker, cx| picker.set_chosen(chosen, cx));
                }
                div()
                    .id("settings-zones")
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .w(px(ZONES_SIZE.0))
                    .h(px(ZONES_SIZE.1))
                    .p(t.space_tiny)
                    .rounded(t.radius_field)
                    .bg(t.raised)
                    .occlude()
                    .when_some(picker, |el, picker| el.child(picker))
                    .into_any_element()
            }
            PopupKind::Font => self.font_menu(popup, at(FONTS_SIZE), cx),
            PopupKind::Color => {
                let size = self.color_size.get().map_or((0., 0.), |size| {
                    (f32::from(size.width), f32::from(size.height))
                });
                let (x, y) = at(size);
                let value = color_of(&popup.owner.value(cx));
                let popover = self.color.as_ref().map(|(popover, _)| popover.clone());
                if let Some(popover) = &popover {
                    popover.update(cx, |popover, cx| popover.set_value(&value, window, cx));
                }
                div()
                    .id("settings-color")
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .occlude()
                    .child(measured(
                        div()
                            .flex_none()
                            .when_some(popover, |el, popover| el.child(popover)),
                        &self.color_size,
                    ))
                    .into_any_element()
            }
        };
        vec![catcher, menu]
    }

    fn choice_menu(
        &mut self,
        popup: &Popup,
        at: &dyn Fn((f32, f32)) -> (f32, f32),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = cx.theme().legible();
        let owner = popup.owner.clone();
        let searching = owner.searchable(cx);
        let items = self.menu_entries(popup, cx);
        let control = f32::from(t.control_height);
        let tiny = f32::from(t.space_tiny);
        let width = if searching || items.iter().any(|item| !item.detail.is_empty()) {
            WIDE_CHOICE_WIDTH
        } else {
            CHOICE_WIDTH
        };
        // Never narrower than its button.
        let width = width.max(f32::from(popup.anchor.size.width));
        // The room for an entry's words, beside its icon and its check.
        let words = |item: &MenuChoice| {
            let icon = if item.icon.is_empty() {
                0.
            } else {
                MENU_ICON + f32::from(t.space_small)
            };
            width - tiny * 2. - f32::from(t.space_medium) - f32::from(t.space_huge) - icon
        };
        let heights: Vec<f32> = items
            .iter()
            .map(|item| {
                if item.detail.is_empty() {
                    control
                } else if caption_width(&item.detail, &t, window) > words(item) {
                    TALL_ROW
                } else {
                    DETAIL_ROW
                }
            })
            .collect();
        let rows_height = if items.is_empty() {
            control
        } else {
            heights.iter().sum()
        };
        let search_height = if searching { control + tiny } else { 0. };
        let height = (rows_height + search_height + tiny * 2.).min(CHOICE_MAX_HEIGHT);
        let (x, y) = at((width, height));

        // Details read on the entry the pointer or the arrows are on too.
        let quiet = readable(t.muted, t.highlight, t.foreground);
        let mut rows = Vec::new();
        for (index, (item, tall)) in items.iter().zip(heights).enumerate() {
            let picked = owner.is_picked(&item.value, cx);
            let here = self.menu_at == Some(index);
            let reveal = keys::reveal(
                &("settings-choice", index).into(),
                here,
                &self.menu_list,
                window,
                cx,
            );
            let value = item.value.clone();
            rows.push(
                div()
                    .id(("settings-choice", index))
                    .flex_none()
                    .relative()
                    .w_full()
                    .h(px(tall))
                    .rounded(t.radius_control)
                    .when(here, |el| el.bg(t.highlight))
                    .hover(|style| style.bg(t.highlight))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .children(reveal)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.pick_choice(&value, window, cx);
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .ml(t.space_medium)
                            .mr(t.space_huge)
                            .flex()
                            .items_center()
                            .gap(t.space_small)
                            // A theme's colors, overlapping a little.
                            .when(!item.colors.is_empty(), |el| {
                                el.child(div().flex_none().flex().children(
                                    item.colors.iter().enumerate().map(|(i, color)| {
                                        let fill =
                                            parse_color(color).map(Hsla::from).unwrap_or(t.muted);
                                        div()
                                            .when(i > 0, |el| el.ml(px(-4.))) // design: the swatches' overlap
                                            .size(px(SWATCH))
                                            .rounded_full()
                                            .bg(fill)
                                            .border_1()
                                            .border_color(t.highlight)
                                    }),
                                ))
                            })
                            .when(!item.icon.is_empty(), |el| {
                                el.child(symbol(item.icon.clone()).size(MENU_ICON).color(t.muted))
                            })
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        t.text(item.label.clone())
                                            .overflow_hidden()
                                            .text_ellipsis()
                                            .whitespace_nowrap()
                                            .font_weight(if picked {
                                                t.weight_title
                                            } else {
                                                t.weight_body
                                            }),
                                    )
                                    .when(!item.detail.is_empty(), |el| {
                                        el.child(
                                            t.text(item.detail.clone())
                                                .whitespace_normal()
                                                .line_clamp(2)
                                                .text_size(t.text_caption)
                                                .text_color(quiet),
                                        )
                                    }),
                            ),
                    )
                    .when(picked, |el| {
                        el.child(
                            div()
                                .absolute()
                                .right(t.space_small)
                                .top_0()
                                .bottom_0()
                                .flex()
                                .items_center()
                                .child(
                                    symbol("check")
                                        .size(f32::from(t.text_body))
                                        .color(t.foreground),
                                ),
                        )
                    })
                    .into_any_element(),
            );
        }
        let empty = items.is_empty().then(|| {
            t.text(if self.menu_query.trim().is_empty() {
                "Nothing to pick from right now"
            } else if owner.filtered(cx) {
                "No match"
            } else {
                "Keep typing…"
            })
            .flex_none()
            .w_full()
            .h(t.control_height)
            .flex()
            .items_center()
            .justify_center()
            .text_size(t.text_caption)
            .text_color(t.muted)
        });

        div()
            .id("settings-choices")
            .track_focus(&self.menu_focus)
            .on_key_down(cx.listener(Self::on_menu_key))
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(width))
            .h(px(height))
            .p(t.space_tiny)
            .rounded(t.radius_field)
            .bg(t.raised)
            .occlude()
            .flex()
            .flex_col()
            .gap(t.space_tiny)
            .when(searching, |el| {
                el.child(div().flex_none().w_full().child(self.menu_search.clone()))
            })
            .child(
                scroll_area("settings-choice-list")
                    .track(&self.menu_list)
                    .flex_1()
                    .min_h_0()
                    .fade_color(t.raised)
                    .children(rows)
                    .when_some(empty, |el, empty| el.child(empty)),
            )
            .into_any_element()
    }

    fn font_menu(
        &mut self,
        popup: &Popup,
        (x, y): (f32, f32),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = cx.theme().legible();
        let found = Fonts::search(&self.font_query, cx);
        let count = Fonts::families(cx).len();
        let found_any = !found.is_empty();
        // The default first, while nothing is typed.
        let mut list: Vec<SharedString> = Vec::new();
        if self.font_query.is_empty() {
            list.push(SharedString::default());
        }
        list.extend(found);
        self.fonts = Rc::new(list.clone());
        self.font_search.update(cx, |entry, cx| {
            entry.set_placeholder(format!("Search {count} fonts"), cx)
        });
        let picked = match popup.owner.value(cx) {
            Value::String(value) => value,
            _ => String::new(),
        };
        let rows = uniform_list(
            "settings-fonts",
            list.len(),
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                let t = cx.theme().legible();
                range
                    .filter_map(|index| {
                        let family = this.fonts.get(index)?.clone();
                        let shown = if family.is_empty() {
                            SharedString::from("Mochi's own")
                        } else {
                            family.clone()
                        };
                        let face = if family.is_empty() {
                            t.font_family.clone()
                        } else {
                            family.clone()
                        };
                        let is_picked = picked == family.as_ref();
                        Some(
                            div()
                                .id(("settings-font", index))
                                .relative()
                                .w_full()
                                .h(t.control_height)
                                .rounded(t.radius_control)
                                .hover(|style| style.bg(t.highlight))
                                .cursor_pointer()
                                .flex()
                                .items_center()
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.pick_font(family.as_ref(), window, cx);
                                }))
                                .child(
                                    t.text(shown)
                                        .flex_1()
                                        .min_w_0()
                                        .ml(t.space_medium)
                                        .mr(t.space_huge)
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .font_family(face),
                                )
                                .when(is_picked, |el| {
                                    el.child(
                                        div()
                                            .absolute()
                                            .right(t.space_small)
                                            .top_0()
                                            .bottom_0()
                                            .flex()
                                            .items_center()
                                            .child(
                                                symbol("check")
                                                    .size(f32::from(t.text_body))
                                                    .color(t.foreground),
                                            ),
                                    )
                                })
                                .into_any_element(),
                        )
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .flex_1()
        .min_h_0();
        div()
            .id("settings-font-menu")
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(FONTS_SIZE.0))
            .h(px(FONTS_SIZE.1))
            .p(t.space_tiny)
            .rounded(t.radius_field)
            .bg(t.raised)
            .occlude()
            .flex()
            .flex_col()
            .gap(t.space_tiny)
            .child(div().flex_none().w_full().child(self.font_search.clone()))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(rows)
                    .when(!found_any, |el| {
                        el.child(
                            div()
                                .absolute()
                                .inset_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(t.text("No font by that name").text_color(t.muted)),
                        )
                    }),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn time_zones_wait_for_the_module() {
        assert_eq!(zones_of(&Value::Null), None);
        assert_eq!(
            zones_of(
                &json!([{ "value": "Asia/Tokyo", "label": "Tokyo, Asia", "detail": "UTC+9" }])
            ),
            Some(vec![Zone::new("Asia/Tokyo", "Tokyo, Asia", "UTC+9")])
        );
    }
}
