//! `Bento.qml`: Bento's pages in the settings. Discover, the registry's
//! packages with a page each; Installed, what Bento installed, with newer
//! releases and what the registry withdrew; Share, making a bento of this
//! setup. Installing first shows what it will do, as the terminal does,
//! and runs only on Install. The daemon does the work with `mochid bento`,
//! and its state says how it goes.
//!
//! A helper component of the settings panel, not a view the daemon names.
//! The panel (U15) builds it when a Bento page shows, as QML's `Loader`:
//!
//! ```ignore
//! let bento = cx.new(|cx| Bento::new(&page_id, window, cx));
//! // When the page changes: QML's `page` property.
//! bento.update(cx, |bento, cx| bento.set_page(&page_id, cx));
//! ```
//!
//! It reads `Daemon.state("settings")` itself, so it needs nothing else.
// Until the merge with U15, nothing in this crate builds these components:
// the panel's page view does. Drop this then.
#![allow(dead_code)]

use std::collections::{BTreeSet, HashSet};
use std::path::PathBuf;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Context, Div, ElementId, Entity, EventEmitter, FocusHandle,
    Focusable, InteractiveElement as _, IntoElement, ObjectFit, ParentElement as _, Render,
    SharedString, StatefulInteractiveElement as _, Styled as _, StyledImage as _, Subscription,
    Window, div, img, px,
};
use mochi_ui_kit::button::{Tone, button, icon_button};
use mochi_ui_kit::daemon::EventKind;
use mochi_ui_kit::list_row::list_row;
use mochi_ui_kit::scroll::scroll_area;
use mochi_ui_kit::segmented::{SegmentOption, segmented};
use mochi_ui_kit::switch::switch_row;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::text_field::{TextEvent, TextField};
use mochi_ui_kit::theme::parse_color;
use mochi_ui_kit::{ActiveTheme as _, Daemon, DaemonExt as _, Registry, Theme, Ticker, Value};

use crate::MODULE;
use crate::about::{spinner, spinner_degrees};

/// Reading the settings' state as QML does: a missing key or a wrong type
/// reads as nothing, never as an error.
pub(crate) mod js {
    use mochi_ui_kit::Value;

    /// A string, or "" (`value ?? ""`).
    pub(crate) fn text(value: &Value) -> &str {
        value.as_str().unwrap_or("")
    }

    /// The strings of a list, skipping anything else (`value ?? []`).
    pub(crate) fn strings(value: &Value) -> Vec<&str> {
        value
            .as_array()
            .map(|list| list.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default()
    }

    /// The items of a list (`value ?? []`).
    pub(crate) fn items(value: &Value) -> &[Value] {
        value.as_array().map(Vec::as_slice).unwrap_or_default()
    }

    /// `value === true`.
    pub(crate) fn yes(value: &Value) -> bool {
        value.as_bool() == Some(true)
    }

    /// `(value ?? null) !== null`.
    pub(crate) fn set(value: &Value) -> bool {
        !value.is_null()
    }

    /// JavaScript's truthiness.
    pub(crate) fn truthy(value: &Value) -> bool {
        match value {
            Value::Null => false,
            Value::Bool(on) => *on,
            Value::Number(number) => number.as_f64().is_some_and(|n| n != 0. && !n.is_nan()),
            Value::String(text) => !text.is_empty(),
            Value::Array(_) | Value::Object(_) => true,
        }
    }

    /// A number, or 0 (`value ?? 0`).
    pub(crate) fn number(value: &Value) -> f64 {
        value.as_f64().unwrap_or(0.)
    }

    /// A number as JavaScript prints it: no ".0" on whole numbers.
    pub(crate) fn show_number(number: f64) -> String {
        if number.fract() == 0. && number.abs() < 1e15 {
            format!("{}", number as i64)
        } else {
            format!("{number}")
        }
    }

    /// What `${value}` gives in a template string.
    pub(crate) fn show(value: Option<&Value>) -> String {
        match value {
            None => "undefined".into(),
            Some(Value::Null) => "null".into(),
            Some(Value::String(text)) => text.clone(),
            Some(Value::Number(number)) => number.as_f64().map(show_number).unwrap_or_default(),
            Some(Value::Bool(on)) => on.to_string(),
            Some(Value::Array(list)) => list
                .iter()
                .map(|item| match item {
                    Value::Null => String::new(),
                    other => show(Some(other)),
                })
                .collect::<Vec<_>>()
                .join(","),
            Some(Value::Object(_)) => "[object Object]".into(),
        }
    }
}

use js::{items, set, strings, text, truthy, yes};

/// The option that turns Bento on, once the user says they understand
/// what it installs.
pub(crate) const CONSENT: &str =
    "config.bento.i_really_understand_that_bento_can_harm_and_contain_malicious_content";

/// Discover's kinds, for the segmented filter.
const KINDS: [(&str, &str); 5] = [
    ("all", "All"),
    ("plugin", "Plugins"),
    ("widget", "Widgets"),
    ("theme", "Themes"),
    ("bento", "Bentos"),
];

/// The colors a theme's swatches show, in order.
const SWATCHES: [&str; 6] = [
    "background",
    "surface",
    "raised",
    "accent",
    "foreground",
    "muted",
];

// design: Bento.qml's sizes, which have no theme role
const KINDS_WIDTH: f32 = 360.;
const SHARE_KIND_WIDTH: f32 = 280.;
const FIELD_WIDTH: f32 = 280.;
const SHOTS_HEIGHT: f32 = 220.;
const SHOT_FALLBACK_WIDTH: f32 = 360.;
const CARD_HEIGHT: f32 = 196.;
const PICTURE_HEIGHT: f32 = 112.;
const CARD_ICON: f32 = 40.;
const SWATCH: f32 = 18.;
const SWATCH_OVERLAP: f32 = -4.;
const ROW_LEADING: f32 = 26.;
const WITHDRAWN_EXTRA: f32 = 16.;
const CARD_LINE_GAP: f32 = 2.;

/// `kindIcon`.
pub(crate) fn kind_icon(kind: &str) -> &'static str {
    match kind {
        "plugin" => "extension",
        "theme" => "palette",
        _ => "bento",
    }
}

/// `kindName`.
pub(crate) fn kind_name(kind: &str) -> &'static str {
    match kind {
        "plugin" => "Plugin",
        "theme" => "Theme",
        _ => "Bento",
    }
}

/// Whether Bento is on: the consent option's value in the settings'
/// `bento` section.
pub(crate) fn consent_given(settings: &Value) -> bool {
    items(&settings["sections"])
        .iter()
        .find(|section| section["id"] == "bento")
        .and_then(|section| {
            items(&section["fields"])
                .iter()
                .find(|field| field["path"] == CONSENT)
        })
        .is_some_and(|field| yes(&field["value"]))
}

/// `shown`: whether a registry entry fits Discover's kind and every word
/// of the search.
pub(crate) fn shown(entry: &Value, kind: &str, query: &str) -> bool {
    let tags = strings(&entry["tags"]);
    let fits = kind == "all"
        || if kind == "widget" {
            tags.contains(&"widget")
        } else {
            entry["kind"].as_str() == Some(kind)
        };
    let haystack = format!(
        "{} {} {} {}",
        js::show(entry.get("id")),
        js::show(entry.get("name")),
        js::show(entry.get("description")),
        tags.join(" ")
    )
    .to_lowercase();
    let query = query.trim().to_lowercase();
    fits && query.split_whitespace().all(|word| haystack.contains(word))
}

/// What the job line says: how the last install, removal, update or
/// switch goes or went.
pub(crate) fn job_text(job: &Value) -> String {
    let target = text(&job["target"]);
    let what = if target == "mine" {
        "your own setup"
    } else if target.is_empty() {
        "everything"
    } else {
        target
    };
    let (doing, done) = match text(&job["action"]) {
        "add" => ("Installing", "Installed"),
        "remove" => ("Removing", "Removed"),
        "update" => ("Updating", "Updated"),
        "use" => ("Switching to", "Switched to"),
        _ => ("Working on", "Done with"),
    };
    if truthy(&job["running"]) {
        format!("{doing} {what}\u{2026}")
    } else if truthy(&job["error"]) {
        format!("{what}: {}", js::show(job.get("error")))
    } else {
        format!("{done} {what}.")
    }
}

/// One fact about what installing does: an icon, a line, and whether
/// it warns.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Fact {
    pub(crate) icon: &'static str,
    pub(crate) text: String,
    pub(crate) warn: bool,
}

impl Fact {
    fn new(icon: &'static str, text: impl Into<String>) -> Self {
        Self {
            icon,
            text: text.into(),
            warn: false,
        }
    }

    fn warn(mut self, warn: bool) -> Self {
        self.warn = warn;
        self
    }
}

/// `PluginFacts`: what a plugin will run and read, from its plan.
pub(crate) fn plugin_facts(facts: &Value) -> Vec<Fact> {
    let mut out = Vec::new();
    if set(&facts["runs"]) {
        out.push(Fact::new(
            "build",
            format!("Builds with {}", js::show(facts.get("runs"))),
        ));
    }
    if yes(&facts["downloads"]) {
        out.push(Fact::new(
            "download",
            "Downloads its release, built already",
        ));
    }
    out.push(Fact::new(
        "play_arrow",
        if set(&facts["starts"]) {
            format!(
                "Starts {} with mochid, as you",
                js::show(facts.get("starts"))
            )
        } else {
            "Views only, no program of its own".into()
        },
    ));
    let needs = strings(&facts["needs"]);
    let missing = strings(&facts["missing"]);
    if !needs.is_empty() {
        let mut line = format!("Runs {}", needs.join(", "));
        if !missing.is_empty() {
            line.push_str(&format!(", and {} isn't installed", missing.join(", ")));
        }
        out.push(Fact::new("terminal", line).warn(!missing.is_empty()));
    }
    let reads = strings(&facts["reads"]);
    if !reads.is_empty() {
        out.push(Fact::new(
            "visibility",
            format!("Reads the state of {}", reads.join(", ")),
        ));
    }
    let replaces = strings(&facts["replaces"]);
    if !replaces.is_empty() {
        out.push(Fact::new(
            "swap_horiz",
            format!("Replaces {}", replaces.join(", ")),
        ));
    }
    let actions = strings(&facts["actions"]);
    if !actions.is_empty() {
        out.push(Fact::new("bolt", format!("Actions {}", actions.join(", "))));
    }
    out
}

/// The facts of a bento's plan, before the plugins it needs.
pub(crate) fn bento_facts(details: &Value) -> Vec<Fact> {
    let count = |key: &str| js::number(&details[key]);
    let mut out = vec![Fact::new(
        "tune",
        format!(
            "{} settings and {} of the theme go over yours",
            js::show_number(count("settings")),
            js::show_number(count("theme_settings"))
        ),
    )];
    let themes = strings(&details["themes"]);
    if !themes.is_empty() {
        let lead = if themes.len() == 1 {
            "Brings the theme "
        } else {
            "Brings the themes "
        };
        out.push(Fact::new("palette", format!("{lead}{}", themes.join(", "))));
    }
    if count("widgets") > 0. {
        let hidden = count("screens") > count("screens_here");
        let mut line = format!(
            "{} widgets replace yours, on {} screens",
            js::show_number(count("widgets")),
            js::show_number(count("screens"))
        );
        if hidden {
            line.push_str(&format!(
                "; {} are connected, so some stay hidden",
                js::show_number(count("screens_here"))
            ));
        }
        out.push(Fact::new("widgets", line).warn(hidden));
    }
    if yes(&details["wallpaper"]) {
        out.push(Fact::new(
            "wallpaper",
            "Sets its wallpaper, with awww or swww",
        ));
    }
    if yes(&details["installed"]) {
        out.push(Fact::new(
            "update",
            "It's installed already: this updates it",
        ));
    }
    if set(&details["problem"]) {
        out.push(Fact::new("error", js::show(details.get("problem"))).warn(true));
    }
    out.push(Fact::new(
        "undo",
        "It becomes the setup in use; the Installed page switches back to your own, as you left it",
    ));
    out
}

/// The line about a plugin a bento needs.
pub(crate) fn needed_plugin(plugin: &Value) -> Fact {
    match plugin.get("problem") {
        Some(problem) => Fact::new(
            "extension",
            format!(
                "Needs the plugin {}: {}",
                js::show(plugin.get("id")),
                js::show(Some(problem))
            ),
        )
        .warn(true),
        None => Fact::new(
            "extension",
            format!(
                "Needs the plugin {}, from {}",
                js::show(plugin.get("id")),
                js::show(plugin.get("source"))
            ),
        ),
    }
}

/// The line under a plan's name: its kind, id and authors.
pub(crate) fn plan_byline(plan: &Value) -> String {
    let mut line = format!("{} {}", kind_name(text(&plan["kind"])), text(&plan["id"]));
    let authors = strings(&plan["authors"]);
    if !authors.is_empty() {
        line.push_str(&format!(", by {}", authors.join(", ")));
    }
    line
}

/// Where a plan comes from, and the commit's date when it says.
pub(crate) fn plan_source(plan: &Value) -> String {
    let mut line = format!("From {}", text(&plan["source"]));
    let at = text(&plan["at"]);
    if !at.is_empty() {
        let day: String = at.chars().take(10).collect();
        line.push_str(&format!(" at {day}"));
    }
    line
}

/// The fact about what a theme sets beyond its colors.
pub(crate) fn theme_sets(sets: &[&str]) -> String {
    let names: Vec<&str> = sets
        .iter()
        .map(|section| match *section {
            "text" => "fonts",
            "layout" => "island shape and spacing",
            "motion" => "motion",
            other => other,
        })
        .collect();
    format!(
        "Sets its own {}, under what your theme.toml sets",
        names.join(", ")
    )
}

/// The arguments of `bento-add`: the source and the commit, leaving out
/// empty ones.
pub(crate) fn add_args(plan: &Value) -> Vec<String> {
    [text(&plan["source"]), text(&plan["at"])]
        .into_iter()
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The Installed page's rows: your own setup first when there are
/// bentos to switch from, then what Bento installed.
pub(crate) fn installed_rows(catalog: &Value) -> Vec<Value> {
    let installed = items(&catalog["installed"]);
    let mut rows = Vec::new();
    if installed.iter().any(|entry| entry["kind"] == "bento") {
        rows.push(serde_json::json!({
            "id": "mine",
            "kind": "mine",
            "name": "Your own setup",
            "source": "Your files, and what you changed while using it",
            "in_use": !set(&catalog["active"]),
        }));
    }
    rows.extend(installed.iter().cloned());
    rows
}

/// The parts of this setup to share, by the names `share --only` takes,
/// in the order QML lists them.
pub(crate) fn share_keys(parts: &Value) -> Vec<String> {
    let mut keys = Vec::new();
    if truthy(&parts["theme"]) {
        keys.push("theme".to_owned());
    }
    if truthy(&parts["shell"]) {
        keys.push("shell".to_owned());
    }
    if !items(&parts["modules"]).is_empty() {
        keys.push("modules".to_owned());
    }
    for id in items(&parts["settings"]) {
        keys.push(format!("module:{}", js::show(Some(id))));
    }
    if js::number(&parts["widgets"]) > 0. {
        keys.push("widgets".to_owned());
    }
    if truthy(&parts["wallpaper"]) {
        keys.push("wallpaper".to_owned());
    }
    keys
}

/// The arguments of `bento-share`: the directory, what goes in, and the
/// name, leaving out empty ones.
pub(crate) fn share_args(folder: &str, what: &str, name: &str) -> Vec<String> {
    [folder.trim(), what, name.trim()]
        .into_iter()
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// A screenshot by URL or path.
fn picture(source: &str) -> gpui::Img {
    if let Some(path) = source.strip_prefix("file://") {
        img(PathBuf::from(path))
    } else if source.starts_with('/') {
        img(PathBuf::from(source))
    } else {
        img(SharedString::from(source.to_owned()))
    }
}

/// What a field tells its owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FieldEvent {
    Changed,
    Accepted,
}

/// Bento.qml's `Field`: a text input on the surface color, with a thin
/// ring while it has the keyboard. Escape clears it, or closes the panel
/// when it's empty.
pub(crate) struct Field {
    input: Entity<TextField>,
    _events: Subscription,
}

impl EventEmitter<FieldEvent> for Field {}

impl Focusable for Field {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle(cx)
    }
}

impl Field {
    pub(crate) fn new(
        hint: &str,
        value: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let hint = SharedString::from(hint.to_owned());
        let value = value.to_owned();
        let input = cx.new(|cx| {
            let mut input = TextField::new(cx);
            input.set_placeholder(hint, cx);
            input.set_text(value, cx);
            input
        });
        let events = cx.subscribe_in(&input, window, |_, input, event, _, cx| match event {
            TextEvent::Changed => cx.emit(FieldEvent::Changed),
            TextEvent::Submit => cx.emit(FieldEvent::Accepted),
            TextEvent::Escape => {
                if input.read(cx).text().is_empty() {
                    cx.daemon().event(EventKind::Dismiss);
                } else {
                    input.update(cx, |input, cx| input.set_text("", cx));
                }
            }
            TextEvent::Up | TextEvent::Down => {}
        });
        Self {
            input,
            _events: events,
        }
    }

    pub(crate) fn text(&self, cx: &App) -> String {
        self.input.read(cx).text().to_owned()
    }

    pub(crate) fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
        let text = text.to_owned();
        self.input.update(cx, |input, cx| input.set_text(text, cx));
    }
}

impl Render for Field {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let focused = self.input.read(cx).is_focused(window);
        let input = self.input.clone();
        div()
            .id("field")
            .w_full()
            .h(t.control_height)
            .flex()
            .items_center()
            .px(t.space_medium)
            .rounded(t.radius_field)
            .bg(t.surface)
            .when(focused, |d| d.border_1().border_color(t.raised))
            .cursor_text()
            .on_click(move |_, window, cx| {
                input.update(cx, |input, cx| input.focus(window, cx));
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .child(self.input.clone()),
            )
    }
}

pub(crate) struct Bento {
    /// The page shown: `bento` (Discover), `bento-installed` or
    /// `bento-share`.
    page: String,
    /// Discover's search and kind, and the package whose page is open.
    query: String,
    kind: String,
    selected: String,
    search: Entity<Field>,
    link: Entity<Field>,
    folder: Entity<Field>,
    title: Entity<Field>,
    /// Share's kind: `bento` or `theme`.
    share_kind: String,
    /// The parts left out, by the names `share --only` takes.
    off: BTreeSet<String>,
    /// Installed rows whose Remove asks again.
    confirming: HashSet<String>,
    /// Whether Bento was on at the last frame, to load the registry when
    /// it turns on.
    was_on: Option<bool>,
    ticker: Ticker,
    _subscriptions: Vec<Subscription>,
}

impl Bento {
    pub(crate) fn new(page: &str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Daemon::watch_state(MODULE, cx);
        let search = cx.new(|cx| Field::new("Search the registry", "", window, cx));
        let link = cx.new(|cx| Field::new("github.com/someone/cozy", "", window, cx));
        let folder = cx.new(|cx| Field::new("~/my-bento", "~/my-bento", window, cx));
        let title = cx.new(|cx| Field::new("Cozy desk", "", window, cx));
        let subscriptions = vec![
            cx.subscribe(&search, |this: &mut Self, field, event, cx| {
                if *event == FieldEvent::Changed {
                    this.query = field.read(cx).text(cx);
                    cx.notify();
                }
            }),
            cx.subscribe(&link, |this: &mut Self, _, event, cx| match event {
                FieldEvent::Accepted => this.look(cx),
                FieldEvent::Changed => cx.notify(),
            }),
            cx.subscribe(&folder, |_, _, _, cx| cx.notify()),
            cx.subscribe(&title, |_, _, _, cx| cx.notify()),
        ];
        let mut bento = Self {
            page: page.to_owned(),
            query: String::new(),
            kind: "all".into(),
            selected: String::new(),
            search,
            link,
            folder,
            title,
            share_kind: "bento".into(),
            off: BTreeSet::from(["wallpaper".to_owned()]),
            confirming: HashSet::new(),
            was_on: None,
            ticker: Ticker::new(),
            _subscriptions: subscriptions,
        };
        bento.arrive(cx);
        bento
    }

    /// QML's `page`: the Bento page the panel shows.
    pub(crate) fn set_page(&mut self, page: &str, cx: &mut Context<Self>) {
        if self.page != page {
            self.page = page.to_owned();
            self.arrive(cx);
            cx.notify();
        }
    }

    fn load(refresh: bool, cx: &App) {
        let args: &[&str] = if refresh { &["refresh"] } else { &[] };
        cx.daemon()
            .command(MODULE, "bento-catalog", args.iter().copied());
    }

    /// The registry is read when a page shows, not when the panel opens.
    fn arrive(&mut self, cx: &mut Context<Self>) {
        self.selected.clear();
        let settings = cx.daemon().state(MODULE).cloned().unwrap_or(Value::Null);
        let bento = &settings["bento"];
        let catalog = &bento["catalog"];
        let on = consent_given(&settings);
        let unread = catalog.get("packages").is_none() || catalog["on"] == false;
        if self.page == "bento-installed"
            || (self.page == "bento" && on && unread && !yes(&bento["loading"]))
        {
            Self::load(false, cx);
        }
        if self.page == "bento-share" {
            cx.daemon()
                .command(MODULE, "bento-parts", Vec::<String>::new());
        }
    }

    fn look(&mut self, cx: &mut Context<Self>) {
        let source = self.link.read(cx).text(cx).trim().to_owned();
        if !source.is_empty() {
            cx.daemon().command(MODULE, "bento-plan", [source]);
        }
    }

    fn command(
        action: &'static str,
        args: Vec<String>,
    ) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) {
        move |_, _, cx| cx.daemon().command(MODULE, action, args.clone())
    }
}

/// Bento.qml's `Note`: a wrapped caption in the muted color, a little in.
fn note(content: impl Into<SharedString>, t: &Theme) -> Div {
    t.text(content)
        .w_full()
        .px(t.space_medium)
        .whitespace_normal()
        .text_size(t.text_caption)
        .text_color(t.muted)
}

/// A body-sized note in the text color, like the consent page's.
fn body_note(content: impl Into<SharedString>, t: &Theme) -> Div {
    note(content, t)
        .text_size(t.text_body)
        .text_color(t.foreground)
}

/// Bento.qml's `Fact`: an icon and a line.
fn fact(item: &Fact, t: &Theme) -> Div {
    let color = if item.warn { t.danger } else { t.muted };
    div()
        .w_full()
        .flex()
        .items_start()
        .gap(t.space_small)
        .px(t.space_medium)
        .child(symbol(item.icon).size(f32::from(t.text_body)).color(color))
        .child(
            t.text(item.text.clone())
                .flex_1()
                .min_w_0()
                .whitespace_normal()
                .text_size(t.text_caption)
                .text_color(if item.warn { t.danger } else { t.foreground }),
        )
}

/// A column of facts, `space_tiny` apart, like `PluginFacts`.
fn facts(list: &[Fact], t: &Theme) -> Div {
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(t.space_tiny)
        .children(list.iter().map(|item| fact(item, t)))
}

/// A theme's colors, overlapping a little.
fn swatches(colors: &Value, t: &Theme) -> Div {
    div()
        .flex()
        .flex_none()
        .children(SWATCHES.iter().enumerate().map(|(index, key)| {
            let color =
                parse_color(text(&colors[*key])).map_or(gpui::transparent_black(), Into::into);
            div()
                .flex_none()
                .size(px(SWATCH))
                .rounded_full()
                .bg(color)
                .border_1()
                .border_color(t.highlight)
                .when(index > 0, |d| d.ml(px(SWATCH_OVERLAP)))
        }))
}

/// A row of buttons, `space_small` apart, a little in.
fn buttons(children: Vec<AnyElement>, t: &Theme) -> Div {
    div()
        .flex()
        .items_center()
        .gap(t.space_small)
        .px(t.space_medium)
        .pt(t.space_small)
        .children(children)
}

fn id(prefix: &str, key: &str) -> ElementId {
    ElementId::Name(SharedString::from(format!("bento-{prefix}-{key}")))
}

impl Bento {
    /// How the last install, removal, update or switch went.
    fn job(&mut self, job: &Value, busy: bool, cx: &mut Context<Self>) -> Div {
        let t = cx.theme().clone();
        let failed = set(&job["error"]);
        let degrees = spinner_degrees(&mut self.ticker, busy, cx);
        let mark: AnyElement = if busy {
            spinner(f32::from(t.text_title), degrees, t.accent).into_any_element()
        } else {
            symbol(if failed { "error" } else { "check_circle" })
                .size(f32::from(t.text_title))
                .color(if failed { t.danger } else { t.accent })
                .into_any_element()
        };
        div()
            .w_full()
            .flex()
            .items_center()
            .gap(t.space_small)
            .pl(t.space_medium)
            .pr(t.space_tiny)
            .py(t.space_small)
            .rounded(t.radius_field)
            .bg(t.surface)
            .child(mark)
            .child(t.text(job_text(job)).flex_1().min_w_0().whitespace_normal())
            .when(!busy, |d| {
                d.child(
                    icon_button("bento-job-close", "close")
                        .on_click(Self::command("bento-forget", Vec::new())),
                )
            })
    }

    /// Off until the user turns it on, knowing what it installs.
    fn consent(&self, t: &Theme) -> Div {
        let key = CONSENT.rsplit('.').next().unwrap_or(CONSENT);
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(t.space_medium)
            .child(
                t.text("Before you turn on Bento")
                    .px(t.space_medium)
                    .text_size(t.text_title)
                    .font_weight(t.weight_title),
            )
            .child(body_note("Bento lets you install what other people made for Mochi. Themes change how it looks. Plugins add features, like a new widget or a way to search from the launcher. A bento is someone's whole setup, ready to try.", t))
            .child(body_note("Themes and bentos are settings, so the most they can do is change how your desktop looks and behaves, and you can always switch back to your own setup. Plugins are programs. Once installed, a plugin runs with the same rights as you, so it could read your files or send them somewhere. A bento can bring plugins with it, and Bento shows you each one before it installs.", t))
            .child(body_note("Someone reads each plugin's code before the registry lists it, and the themes and bentos there are checked automatically. That stops a lot, but no review catches everything, and nothing you install from a link or a repository is checked at all. Install a plugin when you'd trust its author with any other program on your computer.", t))
            .child(note(format!("The switch at the top of this page turns Bento off again. That stops new installs and updates, and what you already installed stays until you remove it. In config.toml, the same switch is [bento] {key} = true."), t))
            .child(
                div().flex().px(t.space_medium).child(
                    button("bento-consent")
                        .text("I understand, turn on Bento")
                        .icon("check")
                        .tone(Tone::Accent)
                        .on_click(Self::command(
                            "set",
                            vec![CONSENT.to_owned(), "true".to_owned()],
                        )),
                ),
            )
    }

    /// What installing something will do, before it does.
    fn planned(&self, bento: &Value, busy: bool, t: &Theme) -> Div {
        let plan = &bento["plan"];
        let mut column = div().w_full().flex().flex_col().gap(t.space_small);
        if plan.is_null() {
            return column.child(note(
                format!("Looking at {}\u{2026}", text(&bento["planning"])),
                t,
            ));
        }
        if let Some(problem) = plan.get("problem") {
            return column.child(note(js::show(Some(problem)), t).text_color(t.danger));
        }
        let details = &plan["bento"];
        let blocked = set(&details["problem"])
            || items(&details["plugins"])
                .iter()
                .any(|plugin| plugin.get("problem").is_some());
        let kind = text(&plan["kind"]);
        column = column.child(
            div()
                .flex()
                .items_center()
                .gap(t.space_small)
                .px(t.space_medium)
                .child(
                    symbol(kind_icon(kind))
                        .size(f32::from(t.text_headline))
                        .color(t.accent),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            t.text(format!(
                                "{} {}",
                                text(&plan["name"]),
                                text(&plan["version"])
                            ))
                            .text_size(t.text_title)
                            .font_weight(t.weight_title),
                        )
                        .child(
                            t.text(plan_byline(plan))
                                .text_size(t.text_caption)
                                .text_color(t.muted),
                        ),
                ),
        );
        let description = text(&plan["description"]);
        if !description.is_empty() {
            column = column.child(note(description.to_owned(), t).text_color(t.foreground));
        }
        column = column.child(fact(&Fact::new("link", plan_source(plan)), t));
        if kind == "plugin" {
            column = column.child(facts(&plugin_facts(&plan["plugin"]), t));
        }
        if kind == "theme" {
            column = column.child(
                div()
                    .flex()
                    .gap(t.space_large)
                    .px(t.space_medium)
                    .child(swatches(&plan["theme"]["dark"], t))
                    .child(swatches(&plan["theme"]["light"], t)),
            );
        }
        let sets = strings(&plan["theme"]["sets"]);
        if !sets.is_empty() {
            column = column.child(fact(&Fact::new("text_fields", theme_sets(&sets)), t));
        }
        if set(details) {
            let plugins = items(&details["plugins"]).iter().map(|plugin| {
                let mut block = div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(t.space_tiny)
                    .pt(t.space_small)
                    .child(fact(&needed_plugin(plugin), t));
                if plugin.get("plan").is_some() {
                    block = block.child(
                        div()
                            .w_full()
                            .pl(t.space_large)
                            .child(facts(&plugin_facts(&plugin["plan"]), t)),
                    );
                }
                block
            });
            column = column.child(facts(&bento_facts(details), t).children(plugins));
        }
        let mut row = vec![
            button("bento-install")
                .text("Install")
                .icon("download")
                .tone(Tone::Accent)
                .disabled(busy || blocked)
                .on_click(Self::command("bento-add", add_args(plan)))
                .into_any_element(),
        ];
        if kind != "plugin" {
            row.push(
                button("bento-try")
                    .text("Try")
                    .icon("visibility")
                    .disabled(busy)
                    .on_click(Self::command(
                        "bento-try",
                        vec![text(&plan["source"]).to_owned()],
                    ))
                    .into_any_element(),
            );
        }
        row.push(
            button("bento-cancel")
                .text("Cancel")
                .tone(Tone::Ghost)
                .on_click(Self::command("bento-forget", Vec::new()))
                .into_any_element(),
        );
        column.child(buttons(row, t))
    }

    /// Discover: a package's page.
    fn package(&self, chosen: &Value, busy: bool, cx: &mut Context<Self>) -> Div {
        let t = cx.theme();
        let shots = strings(&chosen["screenshots"]);
        let kind = text(&chosen["kind"]);
        let problem = set(&chosen["problem"]);
        let id_text = text(&chosen["id"]).to_owned();
        let mut column = div().w_full().flex().flex_col().gap(t.space_small).child(
            div().flex().child(
                button("bento-back")
                    .text("All packages")
                    .icon("arrow_back")
                    .tone(Tone::Ghost)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.selected.clear();
                        cx.notify();
                    })),
            ),
        );
        if !shots.is_empty() {
            column = column.child(
                scroll_area("bento-shots")
                    .horizontal()
                    .w_full()
                    .h(px(SHOTS_HEIGHT))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .gap(t.space_small)
                            .h(px(SHOTS_HEIGHT))
                            .children(shots.iter().map(|shot| {
                                picture(shot)
                                    .flex_none()
                                    .h(px(SHOTS_HEIGHT))
                                    .min_w(px(SHOTS_HEIGHT))
                                    .object_fit(ObjectFit::Contain)
                                    .with_fallback(|| {
                                        div().w(px(SHOT_FALLBACK_WIDTH)).into_any_element()
                                    })
                            })),
                    ),
            );
        }
        let mut lines = vec![
            Fact::new(
                kind_icon(kind),
                format!(
                    "{}, {}, looked after by {}",
                    kind_name(kind),
                    text(&chosen["license"]),
                    strings(&chosen["maintainers"]).join(", ")
                ),
            ),
            Fact::new("code", text(&chosen["repository"])),
        ];
        let tags = strings(&chosen["tags"]);
        if !tags.is_empty() {
            lines.push(Fact::new("sell", tags.join(", ")));
        }
        if problem {
            lines.push(Fact::new("error", js::show(chosen.get("problem"))).warn(true));
        }
        let mut row = vec![
            button("bento-package-install")
                .text(if truthy(&chosen["installed"]) {
                    "Install again"
                } else {
                    "Install"
                })
                .icon("download")
                .tone(Tone::Accent)
                .disabled(problem)
                .on_click(Self::command("bento-plan", vec![id_text.clone()]))
                .into_any_element(),
        ];
        if kind != "plugin" {
            row.push(
                button("bento-package-try")
                    .text("Try")
                    .icon("visibility")
                    .disabled(busy || problem)
                    .on_click(Self::command("bento-try", vec![id_text]))
                    .into_any_element(),
            );
        }
        column = column
            .child(
                t.text(format!(
                    "{} {}",
                    text(&chosen["name"]),
                    text(&chosen["version"])
                ))
                .px(t.space_medium)
                .text_size(t.text_headline)
                .font_weight(t.weight_title),
            )
            .child(note(text(&chosen["description"]).to_owned(), t).text_color(t.foreground))
            .children(lines.iter().map(|line| fact(line, t)))
            .child(buttons(row, t));
        column
    }

    /// A registry entry's card in Discover's grid.
    fn card(&self, entry: &Value, cx: &mut Context<Self>) -> AnyElement {
        let t = cx.theme();
        let key = text(&entry["id"]).to_owned();
        let shot = strings(&entry["screenshots"])
            .first()
            .map(|shot| (*shot).to_owned());
        let installed = truthy(&entry["installed"]);
        let kind = text(&entry["kind"]);
        let description = text(&entry["description"]);
        let picture_area = div()
            .w_full()
            .h(px(PICTURE_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded_t(t.radius_field)
            .bg(t.raised)
            .overflow_hidden()
            .map(|d| match &shot {
                Some(shot) => d.child(
                    picture(shot)
                        .size_full()
                        .rounded_t(t.radius_field)
                        .object_fit(ObjectFit::Cover),
                ),
                None => d.child(symbol(kind_icon(kind)).size(CARD_ICON).color(t.muted)),
            });
        let open = key.clone();
        div()
            .id(id("card", &key))
            .flex_1()
            .min_w_0()
            .h(px(CARD_HEIGHT))
            .flex()
            .flex_col()
            .rounded(t.radius_field)
            .bg(t.surface)
            .hover(|style| style.bg(t.raised))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.selected = open.clone();
                cx.notify();
            }))
            .child(picture_area)
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(CARD_LINE_GAP))
                    .pt(t.space_small)
                    .px(t.space_medium)
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .gap(t.space_small)
                            .child(
                                t.text(format!(
                                    "{} {}",
                                    js::show(entry.get("name")),
                                    text(&entry["version"])
                                ))
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .text_ellipsis()
                                .font_weight(t.weight_title),
                            )
                            .child(
                                t.text(if installed {
                                    "Installed"
                                } else {
                                    kind_name(kind)
                                })
                                .flex_none()
                                .text_size(t.text_caption)
                                .text_color(if installed {
                                    t.accent
                                } else {
                                    t.muted
                                }),
                            ),
                    )
                    .child(
                        t.text(if description.is_empty() {
                            key.clone()
                        } else {
                            description.to_owned()
                        })
                        .w_full()
                        .whitespace_normal()
                        .line_clamp(2)
                        .text_ellipsis()
                        .text_size(t.text_caption)
                        .text_color(t.muted),
                    ),
            )
            .into_any_element()
    }

    /// Discover: the registry.
    fn registry(&self, bento: &Value, cx: &mut Context<Self>) -> Div {
        let t = cx.theme().clone();
        let catalog = &bento["catalog"];
        let loading = yes(&bento["loading"]);
        let packages = items(&catalog["packages"]);
        let listed: Vec<&Value> = packages
            .iter()
            .filter(|entry| shown(entry, &self.kind, &self.query))
            .collect();
        let error = set(&catalog["error"]);
        let filter = div()
            .w_full()
            .flex()
            .items_center()
            .gap(t.space_small)
            .child(div().flex_1().min_w_0().child(self.search.clone()))
            .child(
                segmented(
                    "bento-kinds",
                    KINDS
                        .iter()
                        .map(|(value, label)| SegmentOption::new(*value, *label))
                        .collect(),
                    self.kind.clone(),
                )
                .w(px(KINDS_WIDTH))
                .h(t.control_height)
                .flex_none()
                .on_pick({
                    let this = cx.entity();
                    move |value, _, cx| {
                        let value = value.to_owned();
                        this.update(cx, |this, cx| {
                            this.kind = value;
                            cx.notify();
                        });
                    }
                }),
            )
            .child(
                icon_button("bento-reload", "refresh")
                    .disabled(loading)
                    .on_click(|_, _, cx| Self::load(true, cx)),
            );
        let mut column = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(t.space_medium)
            .child(filter);
        if loading && packages.is_empty() {
            column = column.child(note("Reading the registry\u{2026}", &t));
        }
        if error {
            column = column.child(
                note(
                    format!(
                        "The registry can't be read: {}",
                        js::show(catalog.get("error"))
                    ),
                    &t,
                )
                .text_color(t.danger),
            );
        }
        if !loading && catalog.get("packages").is_some() && listed.is_empty() && !error {
            column = column.child(note(
                if packages.is_empty() {
                    "The registry lists nothing yet."
                } else {
                    "Nothing in the registry matches."
                },
                &t,
            ));
        }
        if !listed.is_empty() {
            let rows: Vec<Div> = listed
                .chunks(2)
                .map(|pair| {
                    let mut row = div().w_full().flex().gap(t.space_small);
                    for entry in pair {
                        row = row.child(self.card(entry, cx));
                    }
                    if pair.len() == 1 {
                        row = row.child(div().flex_1().min_w_0());
                    }
                    row
                })
                .collect();
            column = column.child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(t.space_small)
                    .children(rows),
            );
        }
        let typed = !self.link.read(cx).text(cx).trim().is_empty();
        column.child(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(t.space_small)
                .child(note(
                    "Or install from a directory, a git repository or a gist's link:",
                    &t,
                ))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .gap(t.space_small)
                        .child(div().flex_1().min_w_0().child(self.link.clone()))
                        .child(
                            button("bento-look")
                                .text("Look")
                                .disabled(!typed)
                                .on_click(cx.listener(|this, _, _, cx| this.look(cx))),
                        ),
                ),
        )
    }

    /// Installed: the setups to switch between, your own first, then the
    /// themes and plugins.
    fn installed(&self, bento: &Value, on: bool, busy: bool, cx: &mut Context<Self>) -> Div {
        let t = cx.theme().clone();
        let catalog = &bento["catalog"];
        let installed = items(&catalog["installed"]);
        let loading = yes(&bento["loading"]);
        let error = set(&catalog["error"]);
        let mut column = div().w_full().flex().flex_col().gap(px(2.)); // design: Bento.qml's Installed column spacing
        if !on {
            column = column.child(
                note("Bento is off: you can switch back to your own setup, change themes and remove what's installed, but not install, update or switch to a bento.", &t)
                    .pb(t.space_small),
            );
        }
        if on && installed.iter().any(|entry| truthy(&entry["update"])) {
            column = column.child(
                div().flex().px(t.space_medium).pb(t.space_small).child(
                    button("bento-update-all")
                        .text("Update all")
                        .icon("update")
                        .tone(Tone::Accent)
                        .disabled(busy)
                        .on_click(Self::command("bento-update", Vec::new())),
                ),
            );
        }
        if installed.is_empty() && error && !loading {
            column = column.child(note(js::show(catalog.get("error")), &t).text_color(t.danger));
        }
        if installed.is_empty() && (!error || loading) {
            column = column.child(note(
                if loading {
                    "Reading what Bento installed\u{2026}"
                } else {
                    "Bento installed nothing yet. Discover has what the registry lists."
                },
                &t,
            ));
        }
        for entry in installed_rows(catalog) {
            column = column.child(self.installed_row(&entry, on, busy, cx));
        }
        column
    }

    fn installed_row(
        &self,
        entry: &Value,
        on: bool,
        busy: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = cx.theme().clone();
        let key = text(&entry["id"]).to_owned();
        let kind = text(&entry["kind"]);
        let mine = kind == "mine";
        let in_use = entry["in_use"] == true;
        let switchable = mine || kind == "theme" || (kind == "bento" && on);
        let confirming = self.confirming.contains(&key);
        let withdrawn = truthy(&entry["withdrawn"]);
        let source = js::show(entry.get("source"));
        let title = if mine {
            text(&entry["name"]).to_owned()
        } else {
            format!(
                "{} {}",
                js::show(entry.get("name")),
                text(&entry["version"])
            )
        };
        let mut trailing: Vec<AnyElement> = Vec::new();
        if in_use {
            trailing.push(
                t.text("In use")
                    .text_size(t.text_caption)
                    .text_color(t.accent)
                    .font_weight(t.weight_title)
                    .into_any_element(),
            );
        }
        if entry["in_use"] == false && switchable {
            trailing.push(
                button(id("use", &key))
                    .text("Use")
                    .disabled(busy)
                    .on_click(Self::command("bento-use", vec![key.clone()]))
                    .into_any_element(),
            );
        }
        if on && set(&entry["update"]) {
            trailing.push(
                button(id("update", &key))
                    .text(format!("Update to {}", js::show(entry.get("update"))))
                    .disabled(busy)
                    .on_click(Self::command("bento-update", vec![key.clone()]))
                    .into_any_element(),
            );
        }
        if !truthy(&entry["by"]) && !mine {
            let remove = key.clone();
            trailing.push(
                button(id("remove", &key))
                    .text(if confirming { "Remove it?" } else { "Remove" })
                    .tone(if confirming {
                        Tone::Danger
                    } else {
                        Tone::Ghost
                    })
                    .disabled(busy)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.confirming.contains(&remove) {
                            cx.daemon()
                                .command(MODULE, "bento-remove", [remove.clone()]);
                            this.confirming.remove(&remove);
                        } else {
                            this.confirming.insert(remove.clone());
                        }
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        let calm = key.clone();
        let mut row = list_row(id("row", &key))
            .w_full()
            .h(t.row_height
                + if withdrawn {
                    px(WITHDRAWN_EXTRA)
                } else {
                    px(0.)
                })
            .flat(true)
            .selected(in_use && kind != "theme")
            .leading_size(ROW_LEADING)
            .icon(if mine { "person" } else { kind_icon(kind) })
            .title(title)
            .on_click(cx.listener(move |this, _, _, cx| {
                if this.confirming.remove(&calm) {
                    cx.notify();
                }
            }));
        row = if withdrawn {
            // The QML subtitle is StyledText: the note in the danger color,
            // a line break, then the source.
            row.subtitle_element(
                div()
                    .flex()
                    .flex_col()
                    .text_size(t.text_caption)
                    .child(
                        div()
                            .text_color(t.danger)
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(js::show(entry.get("withdrawn"))),
                    )
                    .child(
                        div()
                            .text_color(t.muted)
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(source),
                    ),
            )
        } else if truthy(&entry["by"]) {
            row.subtitle(format!("{source}, with {}", js::show(entry.get("by"))))
        } else {
            row.subtitle(source)
        };
        for element in trailing {
            row = row.trailing(element);
        }
        row.into_any_element()
    }

    /// Share: a bento with the parts picked, or the look as a theme.
    fn share(&self, bento: &Value, settings: &Value, cx: &mut Context<Self>) -> Div {
        let t = cx.theme().clone();
        let parts = &bento["parts"];
        let theme = self.share_kind == "theme";
        let picked: Vec<String> = share_keys(parts)
            .into_iter()
            .filter(|key| !self.off.contains(key))
            .collect();
        let picked = picked.join(",");
        let this = cx.entity();
        let kinds = segmented(
            "bento-share-kind",
            vec![
                SegmentOption::new("bento", "A bento"),
                SegmentOption::new("theme", "A theme"),
            ],
            self.share_kind.clone(),
        )
        .w(px(SHARE_KIND_WIDTH))
        .h(t.control_height)
        .on_pick({
            let this = this.clone();
            move |value, _, cx| {
                let value = value.to_owned();
                this.update(cx, |this, cx| {
                    let folder = if value == "theme" {
                        "~/my-theme"
                    } else {
                        "~/my-bento"
                    };
                    this.folder
                        .update(cx, |field, cx| field.set_text(folder, cx));
                    this.share_kind = value;
                    cx.notify();
                });
            }
        });
        let mut column = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(t.space_small)
            .child(div().flex().px(t.space_medium).child(kinds))
            .child(note(
                if theme {
                    "Your colors, in their dark and light versions, and the fonts, shape and motion you set, as a theme others install with `mochi bento add`. Nothing else from your setup goes in."
                } else {
                    "Pick what goes in. Device names, where you are, secrets and paths in your home are left out, and listed. Push the directory to a git repository, or paste its mochi-bento.toml into a gist, and anyone installs it with `mochi bento add`."
                },
                &t,
            ));
        if set(&parts["error"]) {
            column = column.child(note(js::show(parts.get("error")), &t).text_color(t.danger));
        }
        if !theme {
            let mut list = div().w_full().flex().flex_col().gap(px(2.)); // design: Bento.qml's parts spacing
            let part = |key: String, icon: SharedString, title: String, subtitle: String| {
                let on = !self.off.contains(&key);
                let this = this.clone();
                switch_row(id("part", &key), title, on)
                    .icon(icon)
                    .subtitle(subtitle)
                    .w_full()
                    .on_toggle(move |_, _, cx| {
                        let key = key.clone();
                        this.update(cx, |this, cx| {
                            if !this.off.remove(&key) {
                                this.off.insert(key);
                            }
                            cx.notify();
                        });
                    })
            };
            if yes(&parts["theme"]) {
                list = list.child(part(
                    "theme".into(),
                    "palette".into(),
                    "The theme".into(),
                    format!(
                        "{}, with the colors and fonts you set",
                        text(&parts["preset"])
                    ),
                ));
            }
            if yes(&parts["shell"]) {
                list = list.child(part(
                    "shell".into(),
                    "crop_16_9".into(),
                    "The island and the bubbles".into(),
                    "Where they sit and how they behave".into(),
                ));
            }
            let modules = items(&parts["modules"]);
            if !modules.is_empty() {
                let plugins = strings(&parts["plugins"]);
                let mut subtitle = format!("{} modules", modules.len());
                if !plugins.is_empty() {
                    subtitle.push_str(&format!(", with the plugins {}", plugins.join(", ")));
                }
                list = list.child(part(
                    "modules".into(),
                    "extension".into(),
                    "Which modules run".into(),
                    subtitle,
                ));
            }
            for module in items(&parts["settings"]) {
                let module = js::show(Some(module));
                let section = items(&settings["sections"])
                    .iter()
                    .find(|section| section["module"].as_str() == Some(module.as_str()));
                let icon = section
                    .and_then(|section| section["icon"].as_str())
                    .unwrap_or("tune")
                    .to_owned();
                let title = section
                    .and_then(|section| section["title"].as_str())
                    .unwrap_or(module.as_str())
                    .to_owned();
                list = list.child(part(
                    format!("module:{module}"),
                    icon.into(),
                    format!("{title}'s settings"),
                    "What you changed in it".into(),
                ));
            }
            if js::number(&parts["widgets"]) > 0. {
                list = list.child(part(
                    "widgets".into(),
                    "widgets".into(),
                    "The widgets".into(),
                    format!(
                        "{} on the desktop, on screens named by size",
                        js::show_number(js::number(&parts["widgets"]))
                    ),
                ));
            }
            if yes(&parts["wallpaper"]) {
                list = list.child(part(
                    "wallpaper".into(),
                    "wallpaper".into(),
                    "The wallpaper".into(),
                    "The image awww, swww or hyprpaper shows".into(),
                ));
            }
            column = column.child(list);
        }
        let folder_text = self.folder.read(cx).text(cx);
        let name_text = self.title.read(cx).text(cx);
        let sharing = yes(&bento["sharing"]);
        let what = if theme {
            "theme".to_owned()
        } else {
            picked.clone()
        };
        let ready = !sharing && !folder_text.trim().is_empty() && (theme || !picked.is_empty());
        column = column
            .child(
                list_row("bento-folder")
                    .w_full()
                    .flat(true)
                    .leading_size(ROW_LEADING)
                    .icon("folder")
                    .title("Where to write it")
                    .subtitle("A new directory; its name becomes the id people install it by")
                    .trailing(div().w(px(FIELD_WIDTH)).child(self.folder.clone())),
            )
            .child(
                list_row("bento-name")
                    .w_full()
                    .flat(true)
                    .leading_size(ROW_LEADING)
                    .icon("badge")
                    .title("Its name")
                    .subtitle("What people see in lists; the directory's name without one")
                    .trailing(div().w(px(FIELD_WIDTH)).child(self.title.clone())),
            )
            .child(
                div().flex().px(t.space_medium).child(
                    button("bento-make")
                        .text(if sharing {
                            "Writing\u{2026}"
                        } else if theme {
                            "Make the theme"
                        } else {
                            "Make the bento"
                        })
                        .icon("ios_share")
                        .tone(Tone::Accent)
                        .disabled(!ready)
                        .on_click(Self::command(
                            "bento-share",
                            share_args(&folder_text, &what, &name_text),
                        )),
                ),
            );
        let shared = &bento["shared"];
        if set(&shared["error"]) {
            column = column.child(note(js::show(shared.get("error")), &t).text_color(t.danger));
        }
        if set(&shared["dir"]) {
            let mut lines = vec![Fact::new(
                "check_circle",
                format!("Wrote {}", js::show(shared.get("dir"))),
            )];
            lines.extend(
                strings(&shared["summary"])
                    .into_iter()
                    .map(|line| Fact::new("inventory_2", line)),
            );
            let left = strings(&shared["left"]);
            let mut block = facts(&lines, &t);
            if !left.is_empty() {
                block = block
                    .child(note("Left out:", &t).pt(t.space_small))
                    .children(
                        left.into_iter()
                            .map(|line| fact(&Fact::new("remove_circle", line), &t)),
                    );
            }
            let manifest = shared["manifest"].as_str().unwrap_or("mochi-bento.toml");
            column = column.child(block.child(note(
                format!("Add a description and screenshots in {manifest}, then push the directory to a git repository."),
                &t,
            ).pt(t.space_small)));
        }
        column
    }
}

impl Render for Bento {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let settings = cx.daemon().state(MODULE).cloned().unwrap_or(Value::Null);
        let bento = &settings["bento"];
        let job = &bento["job"];
        let busy = yes(&job["running"]);
        let planning = set(&bento["planning"]);
        let on = consent_given(&settings);
        // QML's onOnChanged: turning Bento on reads the registry.
        if self.was_on.is_some_and(|was| was != on) && on && self.page == "bento" {
            Self::load(false, cx);
        }
        self.was_on = Some(on);
        let chosen = items(&bento["catalog"]["packages"])
            .iter()
            .find(|entry| !self.selected.is_empty() && entry["id"] == self.selected.as_str())
            .cloned();

        let mut root = div().w_full().flex().flex_col().gap(t.space_medium);
        let spinning = set(job) && text(&job["action"]) != "try" && self.page != "bento-share";
        if spinning {
            root = root.child(self.job(job, busy, cx));
        } else {
            self.ticker.set_running(false, cx);
        }
        let discover = self.page == "bento";
        if discover && !on {
            root = root.child(self.consent(&t));
        }
        if discover && on && planning {
            root = root.child(self.planned(bento, busy, &t));
        }
        if discover && on && !planning {
            root = match &chosen {
                Some(chosen) => root.child(self.package(chosen, busy, cx)),
                None => root.child(self.registry(bento, cx)),
            };
        }
        if self.page == "bento-installed" {
            root = root.child(self.installed(bento, on, busy, cx));
        }
        if self.page == "bento-share" {
            root = root.child(self.share(bento, &settings, cx));
        }
        root
    }
}

/// A helper component: the settings panel builds it (`Bento.qml`).
pub(crate) fn register(_reg: &mut Registry) {}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn bento_is_on_once_the_consent_is_given() {
        let state = |value: bool| {
            json!({ "sections": [
                { "id": "themes", "fields": [] },
                { "id": "bento", "fields": [{ "path": CONSENT, "value": value }] },
            ]})
        };
        assert!(consent_given(&state(true)));
        assert!(!consent_given(&state(false)));
        assert!(!consent_given(&json!({})));
        assert!(!consent_given(&Value::Null));
    }

    #[test]
    fn discover_filters_by_kind_and_every_word() {
        let cozy = json!({ "id": "cozy", "kind": "bento", "name": "Cozy desk",
            "description": "Warm colors", "tags": ["widget", "dark"] });
        let meteo = json!({ "id": "meteo", "kind": "plugin", "name": "Meteo",
            "description": "Weather", "tags": [] });
        assert!(shown(&cozy, "all", ""));
        assert!(shown(&cozy, "widget", ""));
        assert!(!shown(&meteo, "widget", ""));
        assert!(shown(&meteo, "plugin", "  WEATHER "));
        assert!(shown(&cozy, "bento", "warm dark"));
        assert!(!shown(&cozy, "bento", "warm light"));
        assert!(!shown(&cozy, "theme", ""));
        // A missing description reads as "undefined" in QML's template.
        assert!(shown(
            &json!({ "id": "x", "kind": "theme" }),
            "theme",
            "undefined"
        ));
    }

    #[test]
    fn the_job_line_follows_the_action() {
        assert_eq!(
            job_text(&json!({ "action": "add", "target": "cozy", "running": true })),
            "Installing cozy\u{2026}"
        );
        assert_eq!(
            job_text(
                &json!({ "action": "use", "target": "mine", "running": false, "error": null })
            ),
            "Switched to your own setup."
        );
        assert_eq!(
            job_text(
                &json!({ "action": "update", "target": "", "running": false, "error": "no network" })
            ),
            "everything: no network"
        );
        assert_eq!(
            job_text(&json!({ "action": "other", "target": "x", "running": false })),
            "Done with x."
        );
    }

    #[test]
    fn a_plugin_says_what_it_runs_and_reads() {
        let facts = plugin_facts(&json!({
            "runs": "cargo", "downloads": true, "starts": "meteo-backend",
            "needs": ["curl", "jq"], "missing": ["jq"], "reads": ["weather"],
            "replaces": [], "actions": ["refresh"],
        }));
        let lines: Vec<&str> = facts.iter().map(|fact| fact.text.as_str()).collect();
        assert_eq!(
            lines,
            [
                "Builds with cargo",
                "Downloads its release, built already",
                "Starts meteo-backend with mochid, as you",
                "Runs curl, jq, and jq isn't installed",
                "Reads the state of weather",
                "Actions refresh",
            ]
        );
        assert!(facts[3].warn);
        let none = plugin_facts(&json!({ "runs": null, "starts": null }));
        assert_eq!(none.len(), 1);
        assert_eq!(none[0].text, "Views only, no program of its own");
    }

    #[test]
    fn a_bento_plan_warns_about_screens_it_lacks() {
        let facts = bento_facts(&json!({
            "settings": 12, "theme_settings": 3, "themes": ["cozy-dark"],
            "plugins": [], "widgets": 4, "screens": 2, "screens_here": 1,
            "wallpaper": true, "installed": false, "problem": null,
        }));
        let lines: Vec<&str> = facts.iter().map(|fact| fact.text.as_str()).collect();
        assert_eq!(
            lines,
            [
                "12 settings and 3 of the theme go over yours",
                "Brings the theme cozy-dark",
                "4 widgets replace yours, on 2 screens; 1 are connected, so some stay hidden",
                "Sets its wallpaper, with awww or swww",
                "It becomes the setup in use; the Installed page switches back to your own, as you left it",
            ]
        );
        assert!(facts[2].warn);
        assert_eq!(
            needed_plugin(&json!({ "id": "meteo", "source": "registry:meteo" })).text,
            "Needs the plugin meteo, from registry:meteo"
        );
        let broken = needed_plugin(&json!({ "id": "meteo", "source": "x", "problem": "gone" }));
        assert_eq!(broken.text, "Needs the plugin meteo: gone");
        assert!(broken.warn);
    }

    #[test]
    fn a_plan_names_its_source_and_authors() {
        let plan = json!({ "kind": "theme", "id": "cozy", "authors": ["Ana", "Bo"],
            "source": "github.com/ana/cozy", "at": "2026-05-01T10:00:00Z" });
        assert_eq!(plan_byline(&plan), "Theme cozy, by Ana, Bo");
        assert_eq!(plan_source(&plan), "From github.com/ana/cozy at 2026-05-01");
        assert_eq!(
            add_args(&plan),
            ["github.com/ana/cozy", "2026-05-01T10:00:00Z"]
        );
        let bare = json!({ "kind": "plugin", "source": "/home/me/meteo" });
        assert_eq!(plan_byline(&bare), "Plugin ");
        assert_eq!(plan_source(&bare), "From /home/me/meteo");
        assert_eq!(add_args(&bare), ["/home/me/meteo"]);
        assert_eq!(
            theme_sets(&["text", "layout", "other"]),
            "Sets its own fonts, island shape and spacing, other, under what your theme.toml sets"
        );
    }

    #[test]
    fn installed_lists_your_own_setup_first_with_bentos() {
        let catalog = json!({ "active": null, "installed": [
            { "id": "cozy", "kind": "bento", "in_use": false },
            { "id": "nord", "kind": "theme", "in_use": true },
        ]});
        let rows = installed_rows(&catalog);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0]["id"], "mine");
        assert_eq!(rows[0]["in_use"], true);
        let themes = json!({ "active": "cozy", "installed": [{ "id": "nord", "kind": "theme" }] });
        assert_eq!(installed_rows(&themes).len(), 1);
        assert!(installed_rows(&Value::Null).is_empty());
    }

    #[test]
    fn share_picks_parts_by_their_share_names() {
        let parts = json!({ "theme": true, "preset": "obsidian", "shell": false,
            "modules": ["idle", "clock"], "settings": ["clock", "weather"],
            "plugins": [], "widgets": 2, "wallpaper": true });
        assert_eq!(
            share_keys(&parts),
            [
                "theme",
                "modules",
                "module:clock",
                "module:weather",
                "widgets",
                "wallpaper"
            ]
        );
        assert_eq!(
            share_args(" ~/my-bento ", "theme,modules", "  "),
            ["~/my-bento", "theme,modules"]
        );
        assert_eq!(
            share_args("~/cozy", "theme", "Cozy desk"),
            ["~/cozy", "theme", "Cozy desk"]
        );
    }

    #[test]
    fn values_print_as_javascript_does() {
        assert_eq!(js::show(None), "undefined");
        assert_eq!(js::show(Some(&json!(null))), "null");
        assert_eq!(js::show(Some(&json!(3.0))), "3");
        assert_eq!(js::show(Some(&json!(2.5))), "2.5");
        assert_eq!(js::show(Some(&json!(["a", "b"]))), "a,b");
        assert!(truthy(&json!("x")));
        assert!(!truthy(&json!("")));
        assert!(!truthy(&json!(0)));
    }
}
