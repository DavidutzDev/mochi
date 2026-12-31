//! The settings' pages: a module's switch, its options in groups, the ones
//! few people change folded at the end, what a search found, the modules,
//! and everything that was changed.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Context, Div, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use mochi_ui_kit::button::{CopyFormat, Tone, action_button, copy_button};
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{ActiveTheme as _, DaemonExt as _, Theme, Value};

use super::plan::{self, Change, Group};
use super::{Offer, Panel, raw_field};
use crate::MODULE;
use crate::keys;
use crate::option::{said_before, said_now};
use crate::shared::{Heading, ModuleEntry, Section, Settings};

/// An icon in front of a page or a module.
const ICON: f32 = 20.;

/// Rows on a card, with a line between them.
fn card(rows: Vec<AnyElement>, t: &Theme) -> AnyElement {
    let mut card = div()
        .w_full()
        .flex()
        .flex_col()
        .rounded(t.radius_surface)
        .bg(t.surface);
    for (index, row) in rows.into_iter().enumerate() {
        card = card
            .when(index > 0, |el| {
                el.child(div().flex_none().h(px(1.)).mx(t.space_large).bg(t.raised))
            })
            .child(row);
    }
    card.into_any_element()
}

/// Small text in the muted color, over as many lines as it takes.
fn caption(text: impl Into<SharedString>, t: &Theme) -> Div {
    t.text(text)
        .whitespace_normal()
        .text_size(t.text_caption)
        .text_color(t.muted)
}

/// A card's row that isn't an option: an icon, a title, a line about it,
/// and what's at its end.
fn line(
    icon: Option<&str>,
    title: impl Into<SharedString>,
    about: impl Into<SharedString>,
    end: Option<AnyElement>,
    t: &Theme,
) -> Div {
    let about: SharedString = about.into();
    div()
        .w_full()
        .min_h(t.row_height)
        .px(t.space_large)
        .py(t.space_medium)
        .flex()
        .items_center()
        .gap(t.space_medium)
        .children(icon.map(|icon| {
            symbol(SharedString::from(icon.to_owned()))
                .size(ICON)
                .color(t.muted)
        }))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(t.space_tiny)
                .child(
                    t.text(title)
                        .whitespace_normal()
                        .font_weight(t.weight_label),
                )
                .when(!about.is_empty(), |el| el.child(caption(about, t))),
        )
        .children(end)
}

impl Panel {
    /// A group's heading over what's under it.
    fn under(
        &self,
        heading: Option<&Heading>,
        settings: &Settings,
        rows: AnyElement,
        t: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(heading) = heading else {
            return rows;
        };
        let more = heading
            .more
            .as_deref()
            .and_then(|id| settings.section(id))
            .map(|page| {
                let id = page.id.clone();
                action_button(
                    SharedString::from(format!("settings-more-{}", heading.title)),
                    window,
                    cx,
                )
                .text(format!("More in {}", page.title))
                .on_click(cx.listener(move |this, _, window, cx| this.go(&id, "", window, cx)))
            });
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(t.space_small)
            .child(
                div()
                    .pl(t.space_large)
                    .flex()
                    .items_center()
                    .gap(t.space_medium)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.)) // design: a heading and its line read as one
                            .child(
                                t.text(heading.title.clone())
                                    .whitespace_normal()
                                    .font_weight(t.weight_title),
                            )
                            .when(!heading.help.is_empty(), |el| {
                                el.child(caption(heading.help.clone(), t))
                            }),
                    )
                    .children(more),
            )
            .child(rows)
            .into_any_element()
    }

    /// Options on a card.
    #[allow(clippy::too_many_arguments)]
    fn option_card(
        &mut self,
        settings: &Settings,
        section: &str,
        paths: &[String],
        searching: bool,
        t: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let rows = paths
            .iter()
            .filter_map(|path| {
                // Away from its page, an option says which group it's of.
                let group = settings
                    .section(section)
                    .and_then(|page| page.fields.iter().find(|field| field.path == *path))
                    .filter(|field| searching && field.group != field.title)
                    .map(|field| field.group.clone())
                    .unwrap_or_default();
                let row = self.option_row(settings, section, path, &group, window, cx)?;
                Some(div().w_full().child(row).into_any_element())
            })
            .collect();
        card(rows, t)
    }

    fn group(
        &mut self,
        settings: &Settings,
        section: &str,
        group: &Group,
        t: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let rows = self.option_card(settings, section, &group.paths, false, t, window, cx);
        self.under(group.heading.as_ref(), settings, rows, t, window, cx)
    }

    /// The parts of the open page, from top to bottom.
    pub(super) fn page_parts(
        &mut self,
        settings: &Settings,
        page: &Section,
        above: &[Offer],
        below: &[Offer],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let t = cx.theme().legible();
        let mut parts: Vec<AnyElement> = Vec::new();
        match page.id.as_str() {
            plan::MODULES => return self.modules(settings, page, &t, window, cx),
            plan::CHANGES => return self.changes(settings, page, &t, window, cx),
            _ => {}
        }
        if let Some(module) = &page.module {
            parts.push(self.module_card(settings, page, module, &t, window, cx));
        } else if !page.description.is_empty() && !plan::bento(page) {
            parts.push(caption(page.description.clone(), &t).into_any_element());
        }
        if let Some(bento) = self.pages.bento.clone() {
            parts.push(bento.into_any_element());
        }
        if let Some(about) = self.pages.about.clone() {
            parts.push(about.into_any_element());
        }
        if let Some(bubbles) = self.pages.bubbles.clone() {
            parts.push(bubbles.into_any_element());
        }
        let hosted = |this: &Self, offers: &[Offer]| -> Vec<AnyElement> {
            offers
                .iter()
                .filter_map(|offer| this.offered.get(&offer.key))
                .map(|hosted| div().w_full().child(hosted.view.view()).into_any_element())
                .collect()
        };
        parts.extend(hosted(self, above));

        let options = plan::options(settings, page, &self.option);
        for group in &options.groups {
            let group = self.group(settings, &page.id, group, &t, window, cx);
            parts.push(group);
        }
        let count = options.advanced_count();
        if count > 0 {
            // Unfolded for the option a link points at.
            if options.is_advanced(&self.option) {
                self.unfolded.insert(page.id.clone());
            }
            let open = self.unfolded.contains(&page.id);
            let id = page.id.clone();
            let fold = action_button("settings-advanced", window, cx)
                .text(if open {
                    "Hide advanced options".to_owned()
                } else {
                    format!("Advanced options ({count})")
                })
                .icon(if open { "expand_less" } else { "expand_more" })
                .on_click(cx.listener(move |this, _, _, cx| {
                    if !this.unfolded.remove(&id) {
                        this.unfolded.insert(id.clone());
                    }
                    cx.notify();
                }));
            parts.push(div().flex().child(fold).into_any_element());
            if open {
                for group in &options.advanced {
                    let group = self.group(settings, &page.id, group, &t, window, cx);
                    parts.push(group);
                }
            }
        }
        if !page.note.is_empty() && page.fields.is_empty() {
            parts.push(caption(page.note.clone(), &t).into_any_element());
        }
        parts.extend(hosted(self, below));
        self.keep_rows(
            options
                .groups
                .iter()
                .chain(&options.advanced)
                .flat_map(|group| &group.paths),
        );
        parts
    }

    /// Rows that went with the page or the search let go of their state.
    fn keep_rows<'a>(&mut self, shown: impl Iterator<Item = &'a String>) {
        let shown: std::collections::HashSet<&String> = shown.collect();
        self.options.retain(|path, _| shown.contains(path));
    }

    /// What a module is for, its switch, and what it can do from here.
    fn module_card(
        &mut self,
        settings: &Settings,
        page: &Section,
        module: &str,
        t: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let on = page.enabled == Some(true);
        let id = module.to_owned();
        let switch = div()
            .flex_none()
            .flex()
            .items_center()
            .gap(t.space_small)
            .child(t.text(if on { "On" } else { "Off" }).text_color(t.muted))
            .child(keys::switch_stop(
                "settings-module-switch",
                on,
                settings.fixed_modules,
                t,
                window,
                cx,
                move |_, cx| Self::toggle_module(&id, !on, cx),
            ))
            .into_any_element();
        let about = if settings.fixed_modules {
            "mochid runs with --modules, which decides what's on."
        } else if page.fields.is_empty() {
            "It has no options here."
        } else if on {
            ""
        } else {
            "It's off. What you set below applies once you turn it on."
        };
        let summary = if page.description.is_empty() {
            page.title.clone()
        } else {
            page.description.clone()
        };
        let mut rows =
            vec![line(Some(&page.icon), summary, about, Some(switch), t).into_any_element()];
        let error = settings.error_for(plan::ENABLED);
        if !error.is_empty() {
            rows.push(
                t.text(error.to_owned())
                    .px(t.space_large)
                    .py(t.space_medium)
                    .whitespace_normal()
                    .text_size(t.text_caption)
                    .text_color(t.danger)
                    .into_any_element(),
            );
        }
        if let Some(action) = Self::module_action(module, on, t, window, cx) {
            rows.push(action);
        }
        card(rows, t)
    }

    /// What a module does that isn't an option: take the tour, or place
    /// what's on the desktop and on the lock screen.
    fn module_action(
        module: &str,
        on: bool,
        t: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let widgets = cx.daemon().has_module("widgets");
        let (icon, title, about, label, ready) = match module {
            "tour" => (
                "tour",
                "See what Mochi does",
                "A few minutes, step by step.",
                "Take the tour",
                on,
            ),
            "widgets" => (
                "dashboard_customize",
                "Place your widgets",
                "Add, move and resize them on your desktop. The settings close meanwhile.",
                "Arrange widgets",
                on && widgets,
            ),
            "lock" => (
                "dashboard_customize",
                "Place what the lock screen shows",
                match (on, widgets) {
                    (true, true) => "The settings close meanwhile.",
                    (true, false) => "Turn on the desktop widgets first.",
                    (false, _) => "Turn on the lock screen first.",
                },
                "Arrange the lock screen",
                on && widgets,
            ),
            _ => return None,
        };
        let module = module.to_owned();
        let button = action_button("settings-action", window, cx)
            .text(label)
            .disabled(!ready)
            .on_click(move |_, _, cx| {
                let daemon = cx.daemon();
                match module.as_str() {
                    "tour" => daemon.command("tour", "start", Vec::<String>::new()),
                    // The editor takes the screen.
                    module => {
                        daemon.command("settings", "close", Vec::<String>::new());
                        let action = if module == "lock" {
                            "edit-lock"
                        } else {
                            "edit"
                        };
                        daemon.command("widgets", action, ["on"]);
                    }
                };
            })
            .into_any_element();
        Some(line(Some(icon), title, about, Some(button), t).into_any_element())
    }

    /// What a search found, page by page.
    pub(super) fn results(
        &mut self,
        settings: &Settings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let t = cx.theme().legible();
        let plan::Results {
            pages: found,
            more,
            partly,
        } = plan::search(settings, &plan::needle(&self.query));
        self.keep_rows(found.iter().flat_map(|page| &page.paths));
        if found.is_empty() && !settings.sections.is_empty() {
            return vec![
                div()
                    .flex()
                    .flex_col()
                    .gap(t.space_tiny)
                    .child(t.text("Nothing goes by that name."))
                    .child(caption(
                        "Try another word for it, or look through the places on the left.",
                        &t,
                    ))
                    .into_any_element(),
            ];
        }
        let mut parts = Vec::new();
        if partly {
            let note = "Nothing has all these words. These have some of them.";
            parts.push(caption(note, &t).into_any_element());
        }
        for page in &found {
            let Some(section) = settings.section(&page.section) else {
                continue;
            };
            let mut blocks = vec![self.page_link(settings, section, page.named, &t, window, cx)];
            if !page.paths.is_empty() {
                blocks.push(self.option_card(
                    settings,
                    &page.section,
                    &page.paths,
                    true,
                    &t,
                    window,
                    cx,
                ));
            }
            parts.push(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(t.space_small)
                    .children(blocks)
                    .into_any_element(),
            );
        }
        if more {
            parts
                .push(caption("There are more. Another word narrows them.", &t).into_any_element());
        }
        parts
    }

    /// A page, to open: with what it's for when it's what was looked for,
    /// and as a heading over its options otherwise.
    fn page_link(
        &mut self,
        settings: &Settings,
        section: &Section,
        named: bool,
        t: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = SharedString::from(format!("settings-found-{}", section.id));
        let title = plan::whereabouts(settings, section);
        let (radius, link) = if named {
            let end = symbol("chevron_right").size(ICON).color(t.muted);
            let row = line(
                Some(&section.icon),
                title,
                section.description.clone(),
                Some(end.into_any_element()),
                t,
            );
            (
                t.radius_surface,
                row.rounded(t.radius_surface).bg(t.surface),
            )
        } else {
            let row = div()
                .pl(t.space_large)
                .pr(t.space_small)
                .flex()
                .items_center()
                .gap(t.space_tiny)
                .rounded(t.radius_control)
                .child(
                    t.text(title)
                        .whitespace_normal()
                        .font_weight(t.weight_title),
                )
                .child(symbol("chevron_right").size(16.).color(t.muted));
            (t.radius_control, row)
        };
        let target = section.id.clone();
        let this = cx.weak_entity();
        let lit = if named { t.raised } else { t.surface };
        let link = keys::pressable(
            link.id(id.clone())
                .relative()
                .hover(move |style| style.bg(lit)),
            id,
            radius,
            t,
            window,
            cx,
            move |window, cx| {
                let _ = this.update(cx, |this, cx| this.go(&target, "", window, cx));
            },
        );
        // A heading is as wide as its words.
        if named {
            link.into_any_element()
        } else {
            div().flex().child(link).into_any_element()
        }
    }

    /// Every module with its switch, by the place its page is in.
    fn modules(
        &mut self,
        settings: &Settings,
        page: &Section,
        t: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        self.keep_rows([].iter());
        let mut parts = vec![caption(page.description.clone(), t).into_any_element()];
        if settings.fixed_modules {
            parts.push(
                caption("mochid runs with --modules, which decides what's on.", t)
                    .into_any_element(),
            );
        }
        let error = settings.error_for(plan::ENABLED);
        if !error.is_empty() {
            parts.push(
                t.text(error.to_owned())
                    .whitespace_normal()
                    .text_size(t.text_caption)
                    .text_color(t.danger)
                    .into_any_element(),
            );
        }
        let mut left: Vec<&ModuleEntry> = settings.modules.iter().collect();
        let mut groups: Vec<(String, Vec<&ModuleEntry>)> = Vec::new();
        for category in &settings.categories {
            let (here, others): (Vec<_>, Vec<_>) = left
                .into_iter()
                .partition(|module| category.sections.contains(&module.id));
            left = others;
            if here.is_empty() {
                continue;
            }
            // The plugins go together, each one having its own place.
            match groups.last_mut() {
                Some((title, group)) if title == category.place() => group.extend(here),
                _ => groups.push((category.place().to_owned(), here)),
            }
        }
        if !left.is_empty() {
            groups.push(("Mochi itself".into(), left));
        }
        for (title, modules) in groups {
            let mut rows = Vec::new();
            for module in modules {
                rows.push(self.module_line(settings, module, t, window, cx));
            }
            let heading = Heading {
                title,
                ..Heading::default()
            };
            let rows = card(rows, t);
            parts.push(self.under(Some(&heading), settings, rows, t, window, cx));
        }
        parts
    }

    fn module_line(
        &self,
        settings: &Settings,
        module: &ModuleEntry,
        t: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (id, on) = (module.id.clone(), module.enabled);
        let switch = keys::switch_stop(
            SharedString::from(format!("settings-module-{id}")),
            on,
            settings.fixed_modules,
            t,
            window,
            cx,
            move |_, cx| Self::toggle_module(&id, !on, cx),
        );
        let title = if module.title.is_empty() {
            module.id.clone()
        } else {
            module.title.clone()
        };
        let row = line(
            Some(&module.icon),
            title,
            module.description.clone(),
            Some(switch),
            t,
        );
        // Its page, when it has one of its own in the sidebar.
        if plan::category_of(settings, &module.id).is_none() {
            return row.into_any_element();
        }
        let id = module.id.clone();
        let lit = t.raised.opacity(0.5);
        row.id(SharedString::from(format!("settings-module-row-{id}")))
            .cursor_pointer()
            .rounded(t.radius_surface)
            .hover(move |style| style.bg(lit))
            .on_click(cx.listener(move |this, _, window, cx| this.go(&id, "", window, cx)))
            .into_any_element()
    }

    /// Everything that was changed, each with a way back.
    fn changes(
        &mut self,
        settings: &Settings,
        page: &Section,
        t: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        self.keep_rows([].iter());
        let pages = plan::changed(settings);
        let any = settings.changes || !pages.is_empty();
        let mut parts = Vec::new();
        if let Some(reason) = &settings.ignored {
            parts.push(card(
                vec![
                    line(
                        Some("error"),
                        "Your changes don't apply",
                        format!("Your files alone count until you undo them. {reason}"),
                        None,
                        t,
                    )
                    .into_any_element(),
                ],
                t,
            ));
        }
        if !any {
            parts.push(
                div()
                    .flex()
                    .flex_col()
                    .gap(t.space_tiny)
                    .child(t.text("Nothing is changed."))
                    .child(caption(
                        "What you change in the settings is listed here, with a way back.",
                        t,
                    ))
                    .into_any_element(),
            );
            return parts;
        }
        parts.push(
            div()
                .flex()
                .flex_col()
                .gap(t.space_medium)
                .child(caption(
                    format!(
                        "{} To put it in those files yourself, copy it as Nix or TOML.",
                        page.description
                    ),
                    t,
                ))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(t.space_small)
                        .child(
                            action_button("settings-undo-all", window, cx)
                                .text(if self.armed {
                                    "Click again to undo them all"
                                } else {
                                    "Undo everything"
                                })
                                .icon("undo")
                                .tone(if self.armed {
                                    Tone::Danger
                                } else {
                                    Tone::Neutral
                                })
                                .on_click(cx.listener(|this, _, _, cx| this.undo_all(cx))),
                        )
                        .child(
                            copy_button("settings-copy")
                                .formats(vec![
                                    CopyFormat::new("Copy as Nix", "nix"),
                                    CopyFormat::new("Copy as TOML", "toml"),
                                ])
                                .down(true)
                                .on_copy(|format, _, cx| {
                                    cx.daemon().command(MODULE, "copy", [format]);
                                }),
                        ),
                )
                .into_any_element(),
        );
        for changed in &pages {
            let Some(section) = settings.section(&changed.section) else {
                continue;
            };
            let mut rows = Vec::new();
            for change in &changed.changes {
                rows.push(self.change_line(section, change, t, window, cx));
            }
            let heading = Heading {
                title: plan::whereabouts(settings, section),
                ..Heading::default()
            };
            let rows = card(rows, t);
            parts.push(self.under(Some(&heading), settings, rows, t, window, cx));
        }
        parts
    }

    /// One change: what it was, what it is, and a button back.
    fn change_line(
        &self,
        section: &Section,
        change: &Change,
        t: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (key, title, about, undo, option) = match change {
            Change::Option(path) => {
                let field =
                    raw_field(cx.daemon().state(MODULE), &section.id, path).unwrap_or_default();
                let text = |key: &str| {
                    field
                        .get(key)
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned()
                };
                let (group, title) = (text("group"), text("title"));
                let title = if group.is_empty() || group == title {
                    title
                } else {
                    format!("{group} › {title}")
                };
                (
                    path.clone(),
                    title,
                    format!("{} → {}", said_before(&field, cx), said_now(&field, cx)),
                    ["reset".to_owned(), path.clone()],
                    path.clone(),
                )
            }
            Change::Module { id, title, on } => {
                let enabled = plan::toggled(&self.settings.enabled, id, !on);
                (
                    format!("module-{id}"),
                    title.clone(),
                    if *on { "Turned on" } else { "Turned off" }.to_owned(),
                    ["set".to_owned(), Value::from(enabled).to_string()],
                    String::new(),
                )
            }
            Change::Bubbles { id, title } => (
                format!("bubbles-{id}"),
                title.clone(),
                "Its bubbles were moved or hidden".to_owned(),
                ["reset".to_owned(), format!("config.bubbles.{id}")],
                String::new(),
            ),
        };
        let undo = action_button(
            SharedString::from(format!("settings-undo-{key}")),
            window,
            cx,
        )
        .text("Undo")
        .icon("undo")
        .tone(Tone::Ghost)
        .on_click(move |_, _, cx| {
            let [action, argument] = undo.clone();
            let args = if action == "set" {
                vec![plan::ENABLED.to_owned(), argument]
            } else {
                vec![argument]
            };
            cx.daemon().command("settings", &action, args);
        })
        .into_any_element();
        let target = section.id.clone();
        let lit = t.raised.opacity(0.5);
        line(None, title, about, Some(undo), t)
            .id(SharedString::from(format!("settings-change-{key}")))
            .cursor_pointer()
            .rounded(t.radius_surface)
            .hover(move |style| style.bg(lit))
            .on_click(cx.listener(move |this, _, window, cx| this.go(&target, &option, window, cx)))
            .into_any_element()
    }
}
