//! `Launcher.qml`: the search box and the results. Each keystroke goes to the
//! module, which answers with new results for that query, and again as slower
//! providers answer. The selection lives here: arrows or Tab move it, Enter
//! picks it, Shift+Enter does the other thing a result offers (runs a command
//! in a terminal, copies an emoji, opens a file's folder), Escape closes, the
//! pointer selects on hover and picks on click. The `compact` layout lists
//! more results, one line each, with the description only on the selected
//! one, at the end of its line.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Once;
use std::time::Duration;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    KeyBinding, ObjectFit, ParentElement as _, Render, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Styled as _, StyledImage as _, Subscription, Task, Window,
    actions, div, img, px,
};
use mochi_ui_kit::button::{Tone, icon_button};
use mochi_ui_kit::daemon::EventKind;
use mochi_ui_kit::edge_light::edge_light;
use mochi_ui_kit::list_row::list_row;
use mochi_ui_kit::scroll::scroll_area;
use mochi_ui_kit::small::section_label;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::text_field::{TextEvent, TextField};
use mochi_ui_kit::theme::LINE_HEIGHT;
use mochi_ui_kit::theme::parse_color;
use mochi_ui_kit::thumbnail::thumbnail;
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, Value, ViewInit, payload,
};
use serde::Deserialize;

use crate::MODULE;

actions!(mochi_launcher, [Next, Previous, PickOther]);

/// The key context the launcher sets, for the keys `TextField` leaves.
const CONTEXT: &str = "Launcher";

/// Tab and Shift+Tab move the selection instead of the focus, and
/// Shift+Enter picks the result's other action. Bound once per app.
fn bind_keys(cx: &mut App) {
    static BOUND: Once = Once::new();
    BOUND.call_once(|| {
        cx.bind_keys([
            KeyBinding::new("tab", Next, Some(CONTEXT)),
            KeyBinding::new("shift-tab", Previous, Some(CONTEXT)),
            KeyBinding::new("shift-enter", PickOther, Some(CONTEXT)),
        ]);
    });
}

/// One result, as `payload()` in `modules/launcher/src/lib.rs` writes it.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Hit {
    key: String,
    title: String,
    subtitle: Option<String>,
    icon: Option<String>,
    glyph: Option<String>,
    color: Option<String>,
    small: bool,
    file: Option<String>,
    section: Option<String>,
}

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    query: Option<String>,
    results: Vec<Hit>,
    layout: Option<String>,
    sections: bool,
    searching: bool,
    indexing: bool,
}

impl Payload {
    fn compact(&self) -> bool {
        self.layout.as_deref() == Some("compact")
    }
}

/// The sizes that change with the layout.
struct Metrics {
    rows: usize,
    row_height: f32,
    icon_size: f32,
}

fn metrics(compact: bool) -> Metrics {
    // design: Launcher.qml's rows, rowHeight and iconSize
    if compact {
        Metrics {
            rows: 9,
            row_height: 36.,
            icon_size: 22.,
        }
    } else {
        Metrics {
            rows: 7,
            row_height: 50.,
            icon_size: 32.,
        }
    }
}

/// design: a section heading's height in Launcher.qml
const HEADING: f32 = 26.;

/// Whether result `index` starts a section: the first, or a section other
/// than the one before.
fn starts_section(results: &[Hit], index: usize) -> bool {
    index == 0 || results[index].section != results[index - 1].section
}

/// The headings among the rows that fit, so the list makes room for them.
fn headings(results: &[Hit], sections: bool, rows: usize) -> usize {
    if !sections {
        return 0;
    }
    let shown = &results[..results.len().min(rows)];
    (0..shown.len())
        .filter(|&index| starts_section(shown, index))
        .count()
}

/// Where the selection goes after a slower provider answered: the result
/// that shows the same, or the first. The keys change with every query.
fn keep_selection(before: Option<&Hit>, results: &[Hit]) -> usize {
    before
        .and_then(|selected| {
            results
                .iter()
                .position(|hit| hit.section == selected.section && hit.title == selected.title)
        })
        .unwrap_or(0)
}

/// `by` steps from `current`, around the ends.
fn step(current: usize, by: isize, count: usize) -> usize {
    if count == 0 {
        return current;
    }
    let count = count as isize;
    ((current as isize + by + count) % count) as usize
}

/// "Searching" with one to three dots.
fn searching_text(dots: usize) -> String {
    format!("Searching{}", ".".repeat(dots))
}

pub(crate) struct Launcher {
    payload: Payload,
    /// Results only count for what is typed now; older answers still on
    /// the way are ignored.
    results: Vec<Hit>,
    selected: usize,
    input: Entity<TextField>,
    scroll: ScrollHandle,
    /// Scrolls the selection into view at the next frame.
    reveal: bool,
    /// The keyboard goes to the field once it's drawn.
    want_focus: bool,
    /// The dots after "Searching", and the timer that counts them.
    dots: usize,
    dots_timer: Option<Task<()>>,
    /// The results' icon files by name. Finding one in the icon theme
    /// looks at many folders, so it happens off the main thread.
    icons: HashMap<String, Option<PathBuf>>,
    finding_icons: Option<Task<()>>,
    _input_events: Subscription,
}

impl Launcher {
    fn pick(&mut self, index: usize, terminal: bool, cx: &mut Context<Self>) {
        let Some(hit) = self.results.get(index) else {
            return;
        };
        let daemon = cx.daemon();
        if terminal {
            daemon.command(MODULE, "activate", [hit.key.as_str(), "true"]);
        } else {
            daemon.command(MODULE, "activate", [hit.key.as_str()]);
        }
    }

    fn move_by(&mut self, by: isize, cx: &mut Context<Self>) {
        if self.results.is_empty() {
            return;
        }
        self.selected = step(self.selected, by, self.results.len());
        self.reveal = true;
        cx.notify();
    }

    fn on_input(&mut self, input: Entity<TextField>, event: &TextEvent, cx: &mut Context<Self>) {
        match event {
            TextEvent::Changed => {
                let text = input.read(cx).text().to_owned();
                let args: Vec<String> = if text.is_empty() {
                    Vec::new()
                } else {
                    vec![text]
                };
                cx.daemon().command(MODULE, "search", args);
            }
            TextEvent::Up => self.move_by(-1, cx),
            TextEvent::Down => self.move_by(1, cx),
            TextEvent::Submit => self.pick(self.selected, false, cx),
            TextEvent::Escape => cx.daemon().event(EventKind::Dismiss),
        }
    }

    /// Looks up, off the main thread, the icons of the results not looked
    /// up yet. Their rows draw once they are found, as an icon still
    /// loading does.
    fn find_icons(&mut self, cx: &mut Context<Self>) {
        let mut names: Vec<String> = self
            .results
            .iter()
            .filter_map(|hit| hit.icon.clone())
            .filter(|name| !name.is_empty() && !self.icons.contains_key(name))
            .collect();
        names.sort_unstable();
        names.dedup();
        if names.is_empty() {
            return;
        }
        let finding = cx.background_executor().spawn(async move {
            names
                .into_iter()
                .map(|name| {
                    let file = mochi_ui_kit::icons::path(&name, 64);
                    (name, file)
                })
                .collect::<Vec<_>>()
        });
        self.finding_icons = Some(cx.spawn(async move |this, cx| {
            let found = finding.await;
            this.update(cx, |this, cx| {
                this.icons.extend(found);
                cx.notify();
            })
            .ok();
        }));
    }

    /// The "Searching" dots come one by one while providers answer, unless
    /// motion is reduced; at rest there are three.
    fn run_dots(&mut self, running: bool, cx: &mut Context<Self>) {
        if running == self.dots_timer.is_some() {
            return;
        }
        if !running {
            self.dots_timer = None;
            self.dots = 3;
            return;
        }
        self.dots = 1;
        self.dots_timer = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(350)) // design: Launcher.qml's dot timer
                    .await;
                let alive = this.update(cx, |this, cx| {
                    this.dots = this.dots % 3 + 1;
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
            }
        }));
    }
}

impl MochiView for Launcher {
    fn new(value: &Value, _init: ViewInit, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        bind_keys(cx);
        let payload: Payload = payload(value);
        let title = f32::from(cx.theme().text_title);
        let input = cx.new(|cx| {
            let mut field = TextField::new(cx);
            field.set_placeholder("Search…", cx);
            field.set_text_size(title, cx);
            field
        });
        let events = cx.subscribe(&input, Self::on_input);
        // Opened with something typed already, like ":" for emoji. As in
        // QML, setting it searches again.
        let query = payload.query.clone().unwrap_or_default();
        input.update(cx, |field, cx| field.set_text(query, cx));
        let mut launcher = Self {
            results: payload.results.clone(),
            payload,
            selected: 0,
            input,
            scroll: ScrollHandle::new(),
            reveal: false,
            want_focus: true,
            dots: 3,
            dots_timer: None,
            icons: HashMap::new(),
            finding_icons: None,
            _input_events: events,
        };
        launcher.find_icons(cx);
        launcher
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.payload = payload(value);
        if self.payload.query.as_deref().unwrap_or_default() == self.input.read(cx).text() {
            // A slower provider's answer keeps the selection where it was,
            // by what it shows.
            let before = self.results.get(self.selected).cloned();
            self.results = self.payload.results.clone();
            self.selected = keep_selection(before.as_ref(), &self.results);
            self.reveal = true;
            self.find_icons(cx);
        }
        cx.notify();
    }
}

impl Launcher {
    /// What leads a row: a color's swatch, a short text, an icon, or a
    /// symbol on a plain tile when the theme has no such icon.
    fn leading(&self, hit: &Hit, compact: bool, size: f32, cx: &App) -> AnyElement {
        let t = cx.theme();
        let tile = |name: Option<String>| {
            div()
                .absolute()
                .inset(if compact { px(0.) } else { t.space_tiny })
                .rounded(t.radius_control)
                .bg(t.raised)
                .flex()
                .items_center()
                .justify_center()
                .when_some(name, |el, name| {
                    el.child(
                        symbol(name)
                            .size(if compact {
                                f32::from(t.text_body)
                            } else {
                                f32::from(t.text_title + t.space_tiny)
                            })
                            .color(t.foreground),
                    )
                })
        };
        let frame = div()
            .relative()
            .size(px(size))
            .flex()
            .items_center()
            .justify_center();
        if let Some(color) = &hit.color {
            let fill = parse_color(color).map(gpui::Hsla::from).unwrap_or_default();
            return frame
                .child(
                    div()
                        .size(px(size - 6.)) // design: Launcher.qml's swatch, 6 pixels in
                        .rounded_full()
                        .bg(fill)
                        .border_1()
                        .border_color(t.border),
                )
                .into_any_element();
        }
        if let Some(glyph) = &hit.glyph {
            return frame
                .child(
                    div()
                        .font_family(t.font_family.clone())
                        .line_height(gpui::relative(LINE_HEIGHT))
                        .text_size(if compact {
                            t.text_title
                        } else {
                            t.text_headline
                        })
                        .text_color(t.foreground)
                        .whitespace_nowrap()
                        .child(SharedString::from(glyph.clone())),
                )
                .into_any_element();
        }
        let name = hit.icon.clone().unwrap_or_default();
        // A path draws only that file; a name may also be a symbol.
        let symbol_name = (!name.is_empty() && !name.starts_with('/')).then(|| name.clone());
        let file = match self.icons.get(&name) {
            Some(file) => file.clone(),
            // Still being looked up: nothing yet, as while an icon loads.
            None if !name.is_empty() => return frame.into_any_element(),
            None => None,
        };
        let Some(file) = file else {
            return frame.child(tile(symbol_name)).into_any_element();
        };
        // Actions get a smaller icon, a step in.
        let inset = match (hit.small, compact) {
            (false, _) => px(0.),
            (true, true) => t.space_tiny,
            (true, false) => t.space_small,
        };
        let fallback_tile = {
            let inset = if compact { px(0.) } else { t.space_tiny };
            let radius = t.radius_control;
            let raised = t.raised;
            let foreground = t.foreground;
            let size = if compact {
                f32::from(t.text_body)
            } else {
                f32::from(t.text_title + t.space_tiny)
            };
            move || {
                div()
                    .absolute()
                    .inset(inset)
                    .rounded(radius)
                    .bg(raised)
                    .flex()
                    .items_center()
                    .justify_center()
                    .when_some(symbol_name.clone(), |el, name| {
                        el.child(symbol(name).size(size).color(foreground))
                    })
                    .into_any_element()
            }
        };
        frame
            .child(
                div().absolute().inset(inset).child(
                    // Kept app-wide at twice the size, so the icons are there at once next time.
                    img(thumbnail(file, size * 2., size * 2.).contain())
                        .size_full()
                        .object_fit(ObjectFit::Contain)
                        .with_fallback(fallback_tile),
                ),
            )
            .into_any_element()
    }
}

impl Render for Launcher {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.want_focus {
            self.want_focus = false;
            cx.on_next_frame(window, |this, window, cx| {
                let input = this.input.clone();
                input.update(cx, |field, cx| field.focus(window, cx));
            });
        }
        let t = cx.theme().clone();
        let compact = self.payload.compact();
        let m = metrics(compact);
        let empty = self.results.is_empty();
        let searching = self.payload.searching;
        self.run_dots(empty && searching && !t.reduced_motion, cx);
        if self.reveal {
            self.reveal = false;
            let headings_before = if self.payload.sections {
                (0..=self.selected.min(self.results.len().saturating_sub(1)))
                    .filter(|&index| starts_section(&self.results, index))
                    .count()
            } else {
                0
            };
            self.scroll.scroll_to_item(self.selected + headings_before);
        }

        let magnifier = div()
            .flex_none()
            .pl(t.padding + px(4.)) // design: Launcher.qml's magnifier x
            .child(symbol("search").size(18.).color(t.muted)); // design: Launcher.qml's magnifier
        let indexing = self.payload.indexing.then(|| {
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(t.space_tiny)
                .child(symbol("folder").size(14.).color(t.muted)) // design: Launcher.qml's indexing folder
                .child(
                    div()
                        .font_family(t.font_family.clone())
                        .line_height(gpui::relative(LINE_HEIGHT))
                        .text_size(t.text_caption)
                        .text_color(t.muted)
                        .child("Indexing"),
                )
        });
        let search = div()
            .flex_none()
            .w_full()
            .h(px(48.)) // design: Launcher.qml's search row
            .flex()
            .items_center()
            .child(magnifier)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .ml(t.space_medium)
                    .mr(t.padding)
                    .overflow_hidden()
                    .child(self.input.clone()),
            )
            .when_some(indexing, |el, indexing| el.child(indexing.mr(t.padding)));

        let separator = div().flex_none().w_full().h(px(1.)).bg(t.raised);

        let body: AnyElement = if empty {
            div()
                .flex_none()
                .w_full()
                .h(px(m.row_height))
                .pl(t.padding + px(4.)) // design: Launcher.qml indents rows 4 past the padding
                .flex()
                .items_center()
                .font_family(t.font_family.clone())
                .line_height(gpui::relative(LINE_HEIGHT))
                .text_size(t.text_body)
                .text_color(t.muted)
                .child(if searching {
                    searching_text(self.dots)
                } else {
                    "No results".to_owned()
                })
                .into_any_element()
        } else {
            let sections = self.payload.sections;
            let count = self.results.len();
            let height = count.min(m.rows) as f32 * m.row_height
                + headings(&self.results, sections, m.rows) as f32 * HEADING
                + 8.; // design: Launcher.qml's list, 8 pixels for its top margin
            let mut children: Vec<AnyElement> = Vec::new();
            for (index, hit) in self.results.iter().enumerate() {
                if sections && starts_section(&self.results, index) {
                    children.push(
                        div()
                            .flex_none()
                            .w_full()
                            .h(px(HEADING))
                            .pl(t.padding + px(4.)) // design: Launcher.qml indents headings 4 past the padding
                            .pb(t.space_tiny)
                            .flex()
                            .items_end()
                            .child(section_label(hit.section.clone().unwrap_or_default(), cx))
                            .into_any_element(),
                    );
                }
                children.push(self.row(index, hit, compact, &m, cx));
            }
            scroll_area("results")
                .track(&self.scroll)
                .flex_none()
                .w_full()
                .h(px(height))
                .content(|content| content.pt(px(8.))) // design: the list's topMargin, Theme.spaceSmall
                .children(children)
                .into_any_element()
        };

        div()
            .relative()
            .key_context(CONTEXT)
            // A click inside leaves the keyboard in the field, as QML's mouse
            // areas did: the island doesn't take the focus back.
            .on_any_mouse_down(|_, window, _| window.prevent_default())
            .on_action(cx.listener(|this, _: &Next, _, cx| this.move_by(1, cx)))
            .on_action(cx.listener(|this, _: &Previous, _, cx| this.move_by(-1, cx)))
            .on_action(cx.listener(|this, _: &PickOther, _, cx| {
                this.pick(this.selected, true, cx);
            }))
            .w(px(560.)) // design: Launcher.qml's implicitWidth
            .py(t.space_small)
            .flex()
            .flex_col()
            .child(edge_light("light").radius(f32::from(t.radius_surface)))
            .child(search)
            .child(separator)
            .child(body)
    }
}

impl Launcher {
    fn row(
        &self,
        index: usize,
        hit: &Hit,
        compact: bool,
        m: &Metrics,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = cx.theme().clone();
        let selected = index == self.selected;
        let file = hit.file.clone().unwrap_or_default();
        let subtitle = hit.subtitle.clone().unwrap_or_default();
        let mut row = list_row(("result", index))
            .flat(true)
            .marker(true)
            .selected(selected)
            .leading_size(m.icon_size)
            .leading(self.leading(hit, compact, m.icon_size, cx))
            .title(hit.title.clone())
            .w_full()
            .h(px(m.row_height))
            .on_click(cx.listener(move |this, _, _, cx| this.pick(index, false, cx)));
        if !compact {
            row = row.subtitle(subtitle.clone());
        }
        // Compact: the description at the end of the line, on the selected
        // row only, given at most half the row.
        if compact && selected && !subtitle.is_empty() {
            row = row.trailing(
                div()
                    // design: at most half of Launcher.qml's 544 pixel row
                    .max_w(px((560. - 2. * f32::from(t.space_small)) / 2.))
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .text_ellipsis()
                    .font_family(t.font_family.clone())
                    .line_height(gpui::relative(LINE_HEIGHT))
                    .text_size(t.text_caption)
                    .text_color(t.muted)
                    .child(subtitle),
            );
        }
        // A file's folder, with it selected, as Shift+Enter.
        if selected && !file.is_empty() {
            row = row.trailing(
                icon_button(("folder", index), "folder_open")
                    .size(14.) // design: Launcher.qml's folder button
                    .tone(Tone::Neutral)
                    .on_click(cx.listener(move |this, _, _, cx| this.pick(index, true, cx))),
            );
        }
        div()
            .id(("hover", index))
            .flex_none()
            .w_full()
            // ListView puts its rows at x 0 whatever their x says, so the
            // row keeps both margins on the right, as in Quickshell.
            .pr(t.space_small * 2.)
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if *hovered && this.selected != index {
                    this.selected = index;
                    cx.notify();
                }
            }))
            .child(row)
            .into_any_element()
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Launcher>(MODULE, "Launcher");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn hit(title: &str, section: &str) -> Hit {
        Hit {
            title: title.into(),
            section: Some(section.into()),
            ..Hit::default()
        }
    }

    /// The first tour step's payload in `modules/launcher/src/tour.rs`.
    #[test]
    fn the_apps_step_parses() {
        let parsed: Payload = payload(&json!({
            "query": "fi",
            "results": [
                {
                    "key": "1",
                    "title": "Firefox",
                    "subtitle": "Web Browser",
                    "icon": "firefox",
                    "glyph": null,
                    "color": null,
                    "small": false,
                    "section": "Apps"
                },
                {
                    "key": "2",
                    "title": "Files",
                    "subtitle": "Access and organize files",
                    "icon": "org.gnome.Nautilus",
                    "glyph": null,
                    "color": null,
                    "small": false,
                    "section": "Apps"
                }
            ],
            "sections": false,
            "searching": false
        }));
        assert_eq!(parsed.query.as_deref(), Some("fi"));
        assert_eq!(parsed.results.len(), 2);
        assert_eq!(parsed.results[0].key, "1");
        assert_eq!(parsed.results[0].icon.as_deref(), Some("firefox"));
        assert_eq!(
            parsed.results[1].subtitle.as_deref(),
            Some("Access and organize files")
        );
        assert!(parsed.results[0].glyph.is_none());
        assert!(!parsed.compact());
        assert!(!parsed.sections);
    }

    /// The second tour step: a glyph, a color and sections.
    #[test]
    fn the_providers_step_parses() {
        let parsed: Payload = payload(&json!({
            "query": "=12*7",
            "results": [
                {"key": "1", "title": "84", "subtitle": "12 × 7", "icon": null, "glyph": "=",
                 "color": null, "small": false, "section": "Calculator"},
                {"key": "2", "title": "#7aa2f7", "subtitle": "rgb(122, 162, 247)", "icon": null,
                 "glyph": null, "color": "#7aa2f7", "small": false, "section": "Colors"},
                {"key": "3", "title": "Search DuckDuckGo for mochi", "subtitle": "!w",
                 "icon": "web", "glyph": null, "color": null, "small": false, "section": "Web"}
            ],
            "sections": true,
            "searching": false
        }));
        assert_eq!(parsed.results[0].glyph.as_deref(), Some("="));
        assert_eq!(parsed.results[1].color.as_deref(), Some("#7aa2f7"));
        assert!(parsed.sections);
        assert_eq!(headings(&parsed.results, parsed.sections, 7), 3);
    }

    /// What the module sends: a file, the compact layout, the indexing flag.
    #[test]
    fn a_module_payload_parses() {
        let parsed: Payload = payload(&json!({
            "output": "DP-1",
            "query": "/notes",
            "layout": "compact",
            "results": [{"key": "4/files/0", "title": "notes.md", "subtitle": "~/docs",
                         "icon": "text-markdown", "glyph": null, "color": null, "small": false,
                         "file": "/home/me/docs/notes.md", "section": "Files"}],
            "sections": false,
            "searching": true,
            "indexing": true
        }));
        assert!(parsed.compact());
        assert!(parsed.searching && parsed.indexing);
        assert_eq!(
            parsed.results[0].file.as_deref(),
            Some("/home/me/docs/notes.md")
        );
    }

    #[test]
    fn headings_count_only_the_rows_that_fit() {
        let results = vec![
            hit("a", "Apps"),
            hit("b", "Apps"),
            hit("c", "Files"),
            hit("d", "Web"),
        ];
        assert_eq!(headings(&results, false, 7), 0);
        assert_eq!(headings(&results, true, 7), 3);
        assert_eq!(headings(&results, true, 2), 1);
        assert_eq!(headings(&results, true, 3), 2);
    }

    #[test]
    fn the_selection_follows_what_it_shows() {
        let results = vec![hit("a", "Apps"), hit("b", "Apps"), hit("b", "Files")];
        assert_eq!(keep_selection(Some(&hit("b", "Files")), &results), 2);
        assert_eq!(keep_selection(Some(&hit("z", "Apps")), &results), 0);
        assert_eq!(keep_selection(None, &results), 0);
    }

    #[test]
    fn moving_wraps_around() {
        assert_eq!(step(0, -1, 3), 2);
        assert_eq!(step(2, 1, 3), 0);
        assert_eq!(step(1, 1, 3), 2);
        assert_eq!(step(0, 1, 0), 0);
    }

    #[test]
    fn dots_count_up_to_three() {
        assert_eq!(searching_text(1), "Searching.");
        assert_eq!(searching_text(3), "Searching...");
    }
}
