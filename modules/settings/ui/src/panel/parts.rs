//! What frames the settings' pages: the sidebar with the search, the
//! header with the page's tabs and its menu, and the bar that keeps or
//! drops what's being tried.

use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Context, ElementId, Entity, Focusable as _, Hsla, InteractiveElement as _,
    IntoElement, KeyDownEvent, ParentElement as _, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, canvas, div, point, px,
};
use mochi_ui_kit::button::{Tone, action_button};
use mochi_ui_kit::motion::ease;
use mochi_ui_kit::scroll::{edges, scroll_area};
use mochi_ui_kit::small::look;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{ActiveTheme as _, DaemonExt as _, Theme, TransitionExt as _, Value};

use super::{Panel, SIDEBAR, WIDTH, plan};
use crate::keys;
use crate::option::label_width;
use crate::shared::{
    BENTO_CONSENT, Category, MenuChoice, Popup, PopupKind, PopupOwner, Section, Settings,
};

const DOT: f32 = 6.;
/// The count of the changes, round for one digit.
const COUNT: f32 = 20.;
/// The button that clears the search, inside its field.
const CLEAR: f32 = 26.;
/// A tab, as high as the kit's buttons.
const TAB: f32 = 30.;
/// A row of the sidebar: Mochi's own places and Discover show at once.
const SIDE_ROW: f32 = 32.;
/// The arrow under the sidebar's list while there's more of it.
const MORE: f32 = 16.;

/// The header's menu for the open page.
struct PageMenu {
    panel: Entity<Panel>,
    /// The page has a table to edit.
    table: bool,
    /// Something on it was changed.
    changed: bool,
}

impl PopupOwner for PageMenu {
    fn choices(&self, _cx: &App) -> Vec<MenuChoice> {
        let entry = |value: &str, label: &str, detail: &str, icon: &str| MenuChoice {
            detail: detail.into(),
            icon: icon.into(),
            ..MenuChoice::new(value, label)
        };
        let mut out = Vec::new();
        if self.changed {
            out.push(entry(
                "undo",
                "Undo this page's changes",
                "Back to what your files say.",
                "undo",
            ));
        }
        if self.table {
            out.push(entry(
                "toml",
                "Edit as TOML",
                "Every option of the page as text.",
                "code",
            ));
        }
        out
    }

    fn pick(&self, value: &str, window: &mut Window, cx: &mut App) {
        let (panel, value) = (self.panel.clone(), value.to_owned());
        // The panel is asking: it does what was picked once it's done.
        window.defer(cx, move |window, cx| {
            panel.update(cx, |panel, cx| match value.as_str() {
                "toml" => panel.edit(window, cx),
                _ => panel.undo_page(cx),
            });
        });
    }
}

/// How wide the sidebar is: as wide as its longest name asks, in a big font
/// or for a plugin's page, and never more than a third of the panel.
pub(super) fn side_width(settings: &Settings, t: &Theme, window: &Window) -> f32 {
    let longest = settings
        .categories
        .iter()
        .map(|category| label_width(&category.title, t, window))
        .fold(0., f32::max);
    // Its margins, its padding and gaps, the icon and the dot.
    let around = f32::from(t.space_medium) * 2.
        + f32::from(t.space_small) * 4.
        + f32::from(t.text_title)
        + DOT;
    (longest + around).ceil().clamp(SIDEBAR, WIDTH / 3.)
}

impl Panel {
    /// The sidebar: the search, the places, and the changes.
    pub(super) fn side(
        &mut self,
        settings: &Settings,
        page: Option<&Section>,
        searching: bool,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = cx.theme().legible();
        let focused = self.search.focus_handle(cx).is_focused(window);
        let search = div()
            .flex_none()
            .m(t.space_large)
            .mb(t.space_small)
            .h(t.control_height + t.space_tiny)
            .rounded_full()
            .bg(t.surface)
            .border_1()
            .border_color(if focused { t.accent } else { t.surface })
            .flex()
            .items_center()
            .child(
                div().flex_none().ml(t.space_medium).child(
                    symbol("search")
                        .size(f32::from(t.text_title))
                        .color(t.muted),
                ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .mx(t.space_small)
                    .overflow_hidden()
                    .child(self.search.clone()),
            )
            .when(searching, |el| {
                el.child(
                    div()
                        .id("settings-search-clear")
                        .flex_none()
                        .mr(t.space_tiny)
                        .size(px(CLEAR))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|style| style.bg(t.raised))
                        .tooltip(keys::tip("Clear the search"))
                        .child(symbol("close").size(14.).color(t.muted))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.set_query("", cx);
                            cx.notify();
                        })),
                )
            });

        // A search looks everywhere: no place is the open one meanwhile.
        let open = page.filter(|_| !searching);
        let selected = open
            .and_then(|page| plan::category_of(settings, &page.id))
            .map(|category| category.id.clone())
            .unwrap_or_default();
        let changed = plan::changed(settings);
        let heading = |title: &str| {
            t.text(title.to_owned())
                .flex_none()
                .px(t.space_small)
                .pt(t.space_medium)
                .pb(t.space_tiny)
                .text_size(t.text_caption)
                .text_color(t.muted)
                .into_any_element()
        };
        let mut rows: Vec<AnyElement> = Vec::new();
        let mut group = "";
        let mut before: Option<&Category> = None;
        for category in &settings.categories {
            if category.group != group {
                group = &category.group;
                rows.push(heading(group));
            }
            // Bento's pages, then the plugins it installed.
            let plugin = |place: &Category| {
                let page = place.sections.first().and_then(|id| settings.section(id));
                page.is_some_and(|page| page.plugin)
            };
            if plugin(category) && !before.is_some_and(plugin) {
                rows.push(div().flex_none().h(t.space_small).into_any_element());
            }
            before = Some(category);
            let row = {
                let dot = changed
                    .iter()
                    .any(|page| category.sections.contains(&page.section));
                let open = category.id == selected;
                let dot = dot.then(|| {
                    div()
                        .flex_none()
                        .size(px(DOT))
                        .rounded_full()
                        .bg(t.accent)
                        .into_any_element()
                });
                // A link may open one that's scrolled away on a small screen.
                let key = ElementId::from(format!("settings-side-at-{}", category.id));
                let reveal = keys::reveal(&key, open, &self.places, window, cx);
                // Its only page has no tab to say so.
                let off = match category.sections.as_slice() {
                    [page] => settings.section(page).is_some_and(Section::off),
                    _ => false,
                };
                let off = off.then(|| {
                    t.text("Off")
                        .flex_none()
                        .text_size(t.text_caption)
                        .text_color(t.muted)
                        .into_any_element()
                });
                self.side_row(
                    &category.id,
                    &category.title,
                    &category.icon,
                    open,
                    off.into_iter().chain(dot).chain(reveal).collect(),
                    cx,
                )
            };
            rows.push(row);
        }
        let list = scroll_area("settings-sidebar")
            .track(&self.places)
            .flex_1()
            .min_h_0()
            .mx(t.space_medium)
            .fade_color(t.background)
            .children(rows);

        // The plugins may start right where the list ends: says it goes on.
        let (_, below) = edges(self.places.offset().y, self.places.max_offset().y);
        let more = div()
            .flex_none()
            .h(px(MORE))
            .flex()
            .justify_center()
            .when(below, |el| {
                el.child(
                    div()
                        .id("settings-side-more")
                        .px(t.space_large)
                        .cursor_pointer()
                        .tooltip(keys::tip("Show the rest"))
                        .child(symbol("expand_more").size(MORE).color(t.muted))
                        .on_click(cx.listener(|this, _, _, cx| {
                            let end = this.places.max_offset().y;
                            this.places.set_offset(point(px(0.), -end));
                            cx.notify();
                        })),
                )
            });

        // What was changed, always at hand.
        let count = plan::count(&changed);
        let footer = settings.section(plan::CHANGES).map(|section| {
            let mark = (count > 0 || settings.ignored.is_some()).then(|| {
                let text = if settings.ignored.is_some() {
                    "!".to_owned()
                } else {
                    count.to_string()
                };
                t.text(text)
                    .flex_none()
                    .min_w(px(COUNT))
                    .px(t.space_tiny)
                    .rounded_full()
                    .bg(t.raised)
                    .text_size(t.text_caption)
                    .text_align(gpui::TextAlign::Center)
                    .into_any_element()
            });
            let selected = open.is_some_and(|page| page.id == section.id);
            let marks = mark.into_iter().collect();
            self.side_row(&section.id, &section.title, "undo", selected, marks, cx)
        });
        div()
            .flex_none()
            .w(px(width))
            .h_full()
            .flex()
            .flex_col()
            .child(search)
            .child(list)
            .child(more)
            .children(footer.map(|footer| {
                div()
                    .flex_none()
                    .mx(t.space_medium)
                    .pb(t.space_large)
                    .child(footer)
            }))
            .into_any_element()
    }

    fn side_row(
        &self,
        id: &str,
        title: &str,
        icon: &str,
        selected: bool,
        marks: Vec<AnyElement>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = cx.theme().legible();
        let id = id.to_owned();
        let hovered = self.hovered.as_deref() == Some(id.as_str());
        let fill: Hsla = if selected {
            t.raised
        } else if hovered {
            t.surface
        } else {
            t.surface.opacity(0.)
        };
        div()
            .id(SharedString::from(format!("settings-side-{id}")))
            .relative()
            .flex_none()
            .w_full()
            .h(px(SIDE_ROW))
            .px(t.space_small)
            .gap(t.space_small)
            .rounded(t.radius_field)
            .flex()
            .items_center()
            .cursor_pointer()
            .on_hover(cx.listener({
                let id = id.clone();
                move |this, hovered: &bool, _, cx| {
                    if *hovered {
                        this.hovered = Some(id.clone());
                    } else if this.hovered.as_deref() == Some(id.as_str()) {
                        this.hovered = None;
                    }
                    cx.notify();
                }
            }))
            .on_click(cx.listener({
                let id = id.clone();
                move |this, _, window, cx| this.go(&id, "", window, cx)
            }))
            .child(
                symbol(icon.to_owned())
                    .size(f32::from(t.text_title) + 2.) // design: a little over the title's size
                    .color(if selected { t.foreground } else { t.muted }),
            )
            .child(
                t.text(title.to_owned())
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .font_weight(if selected {
                        t.weight_label
                    } else {
                        t.weight_body
                    }),
            )
            .children(marks)
            .transition(
                SharedString::from(format!("settings-side-fill-{id}")),
                fill,
                t.fast,
                ease::linear,
                |el, fill| el.bg(fill),
            )
            .into_any_element()
    }

    /// Where one is: the place's name, its pages as tabs, and the page's
    /// menu.
    pub(super) fn header(
        &mut self,
        settings: &Settings,
        page: Option<&Section>,
        searching: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = cx.theme().legible();
        let category = page.and_then(|page| plan::category_of(settings, &page.id));
        let title = if searching {
            format!("Results for \"{}\"", self.query.trim())
        } else {
            category
                // The text is one page's, not the whole place's.
                .filter(|_| !self.editing)
                .map(|category| category.title.clone())
                .or_else(|| page.map(|page| page.title.clone()))
                .unwrap_or_default()
        };
        let shown = page.filter(|_| !searching);
        let trailing = match shown {
            Some(_) if self.editing => Some(
                action_button("settings-options", window, cx)
                    .text("Back to the options")
                    .icon("arrow_back")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.close_editor();
                        cx.notify();
                    }))
                    .into_any_element(),
            ),
            Some(page) if plan::bento(page) => Some(Self::consent(settings, &t, window, cx)),
            Some(page) => self.page_menu(page, &t, window, cx),
            None => None,
        };
        let tabs = category
            .filter(|category| !searching && !self.editing && category.sections.len() > 1)
            .map(|category| self.tabs(settings, &category.sections, page, &t, window, cx));
        div()
            .flex_none()
            .px(t.space_huge)
            .pt(t.space_large)
            .flex()
            .flex_col()
            .gap(t.space_medium)
            .child(
                div()
                    .h(t.control_height + t.space_tiny)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(t.space_medium)
                    .child(
                        t.text(title)
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .text_size(t.text_headline)
                            .font_weight(t.weight_title),
                    )
                    .children(trailing),
            )
            .children(tabs)
            .into_any_element()
    }

    /// Whether Bento is on, on its pages.
    fn consent(
        settings: &Settings,
        t: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let on = settings
            .field(BENTO_CONSENT)
            .is_some_and(|field| field.value == Value::Bool(true));
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(t.space_small)
            .child(
                t.text(if on { "Bento is on" } else { "Bento is off" })
                    .text_color(t.muted),
            )
            .child(keys::switch_stop(
                "settings-bento-switch",
                on,
                false,
                t,
                window,
                cx,
                move |_, cx| {
                    cx.daemon().command(
                        "settings",
                        "set",
                        [BENTO_CONSENT, if on { "false" } else { "true" }],
                    );
                },
            ))
            .into_any_element()
    }

    /// The button of the page's menu, when the menu has something.
    fn page_menu(
        &mut self,
        page: &Section,
        t: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let owner = PageMenu {
            panel: cx.entity(),
            table: plan::has_table(page),
            changed: !plan::own_page(page) && !plan::changed_paths(page).is_empty(),
        };
        if !owner.table && !owner.changed {
            return None;
        }
        let owner: Rc<dyn PopupOwner> = Rc::new(owner);
        let anchor = self.more.clone();
        let place = anchor.clone();
        Some(
            div()
                .id("settings-more-tip")
                .relative()
                .flex_none()
                // Not over the menu it opens.
                .when(self.popup.is_none(), |d| {
                    d.tooltip(keys::tip("More for this page"))
                })
                .child(
                    canvas(move |bounds, _, _| anchor.set(bounds), |_, _, _, _| {})
                        .absolute()
                        .size_full(),
                )
                .child(
                    action_button("settings-more", window, cx)
                        .icon("more_horiz")
                        .tone(Tone::Ghost)
                        .size(f32::from(t.text_headline))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            let popup = Popup {
                                kind: PopupKind::Choice,
                                owner: owner.clone(),
                                anchor: place.get(),
                            };
                            this.open_popup(popup, window, cx);
                        })),
                )
                .into_any_element(),
        )
    }

    /// Undoes what was changed on the open page.
    pub(super) fn undo_page(&mut self, cx: &mut Context<Self>) {
        let settings = self.sync_settings(cx);
        let Some(page) = self.page(&settings) else {
            return;
        };
        // One by one: the theme's page has options of more than one table.
        for path in plan::changed_paths(page) {
            cx.daemon().command("settings", "reset", [path]);
        }
    }

    /// The pages of the open place, side by side. One stop for Tab; Left
    /// and Right go to the page beside.
    fn tabs(
        &mut self,
        settings: &Settings,
        pages: &[String],
        page: Option<&Section>,
        t: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let open = page.map(|page| page.id.as_str()).unwrap_or_default();
        let focused = look::keyboard_focused(&"settings-tabs-row".into(), &self.tabs, window, cx);
        let tabs = pages
            .iter()
            .filter_map(|id| settings.section(id))
            .map(|section| {
                let id = section.id.clone();
                let selected = id == open;
                let off = section.off();
                let lit = if selected { t.raised } else { t.surface };
                div()
                    .id(SharedString::from(format!("settings-tab-{id}")))
                    .relative()
                    .flex_none()
                    .h(px(TAB))
                    .px(t.space_medium)
                    .gap(t.space_small)
                    .flex()
                    .items_center()
                    .rounded_full()
                    .cursor_pointer()
                    .when(selected, |el| el.bg(t.raised))
                    .hover(move |style| style.bg(lit))
                    .child(
                        t.text(section.title.clone())
                            .whitespace_nowrap()
                            .text_color(if selected { t.foreground } else { t.muted })
                            .font_weight(if selected {
                                t.weight_label
                            } else {
                                t.weight_body
                            }),
                    )
                    .when(off, |el| {
                        el.child(t.text("Off").text_size(t.text_caption).text_color(t.muted))
                    })
                    .when(focused && selected, |el| {
                        el.child(keys::ring(px(TAB / 2.), 2., t))
                    })
                    .on_click(cx.listener(move |this, _, window, cx| this.go(&id, "", window, cx)))
            })
            .collect::<Vec<_>>();
        div()
            .id("settings-tabs")
            .flex()
            .flex_wrap()
            // The first tab's edge lines up with the cards', away from the
            // sidebar.
            .gap(t.space_tiny)
            .track_focus(&self.tabs.clone().tab_stop(true))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let by = match event.keystroke.key.as_str() {
                    "left" => -1,
                    "right" => 1,
                    _ => return,
                };
                this.next_tab(by, window, cx);
                cx.stop_propagation();
            }))
            .children(tabs)
            .into_any_element()
    }

    /// What something else is trying, like `mochi ipc settings preview`:
    /// kept as changes, or dropped.
    pub(super) fn tried(&self, side: f32, t: &Theme) -> AnyElement {
        use mochi_ui_kit::button::button;
        div()
            .absolute()
            .left(px(side + 1.) + t.space_huge)
            .right(t.space_huge)
            .bottom(t.space_large)
            .h(t.control_height + t.space_small * 2.)
            .rounded(t.radius_field)
            .bg(t.surface)
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .ml(t.space_medium)
                    .flex()
                    .items_center()
                    .gap(t.space_small)
                    .child(
                        symbol("visibility")
                            .size(f32::from(t.text_title))
                            .color(t.accent),
                    )
                    .child(t.text("Trying changes. They apply, but aren't kept.")),
            )
            .child(
                div()
                    .mr(t.space_small)
                    .flex()
                    .items_center()
                    .gap(t.space_small)
                    .child(
                        button("settings-drop")
                            .text("Drop")
                            .tone(Tone::Ghost)
                            .on_click(|_, _, cx| {
                                cx.daemon()
                                    .command("settings", "drop", Vec::<String>::new())
                            }),
                    )
                    .child(
                        button("settings-keep")
                            .text("Keep")
                            .icon("check")
                            .tone(Tone::Accent)
                            .on_click(|_, _, cx| {
                                cx.daemon()
                                    .command("settings", "keep", Vec::<String>::new())
                            }),
                    ),
            )
            .into_any_element()
    }
}
