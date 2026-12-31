//! `Bento.qml`: Bento's pages in the settings. Discover, the registry's
//! packages with a page each; Installed, what Bento installed, with newer
//! releases and what the registry withdrew; Share, making a bento of this
//! setup. A package of the registry installs from its card. A link, which
//! nobody approved, and a bento, which takes the place of the setup, first
//! show what they will do. The daemon does the work with `mochid bento`,
//! one thing after the other, and its state says how it goes: `store` turns
//! that into what the pages say.
//!
//! A helper component of the settings panel, not a view the daemon names.
//! The panel (U15) builds it when a Bento page shows, as QML's `Loader`:
//!
//! ```ignore
//! let bento = cx.new(|cx| Bento::new(&page_id, scroll, window, cx));
//! // When the page changes: QML's `page` property.
//! bento.update(cx, |bento, cx| bento.set_page(&page_id, cx));
//! ```
//!
//! It reads `Daemon.state("settings")` itself, and asks the panel to go to
//! another section with [`Go`].
mod store;

use std::collections::{BTreeSet, HashSet};
use std::path::PathBuf;
use std::time::Duration;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, ClipboardItem, Context, Div, ElementId, Entity, EventEmitter,
    FocusHandle, Focusable, Hsla, InteractiveElement as _, IntoElement, KeyDownEvent, ObjectFit,
    ParentElement as _, Pixels, Point, Render, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Styled as _, StyledImage as _, Subscription, Task, Window,
    div, img, px,
};
use mochi_ui_kit::button::{Button, Tone, action_button};
use mochi_ui_kit::daemon::EventKind;
use mochi_ui_kit::list_row::list_row;
use mochi_ui_kit::scroll::scroll_area;
use mochi_ui_kit::segmented::{SegmentOption, segmented};
use mochi_ui_kit::small::{look, section_label};
use mochi_ui_kit::switch::switch_row;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::text_field::{TextEvent, TextField};
use mochi_ui_kit::theme::parse_color;
use mochi_ui_kit::ticker::now_ms;
use mochi_ui_kit::{ActiveTheme as _, Daemon, DaemonExt as _, Registry, Theme, Ticker, Value};

use crate::MODULE;
use crate::about::{spinner, spinner_degrees};
use crate::keys::{focus_of, reveal, tip};
use crate::option::label_width;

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
use store::{Act, Mark, Offer, Release, Typed};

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

/// The kinds' headings, when more than one shows.
const GROUPS: [(&str, &str); 3] = [
    ("plugin", "Plugins"),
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
/// The search keeps this much beside the kinds, which go under it else.
const SEARCH_WIDTH: f32 = 240.;
const SHARE_KIND_WIDTH: f32 = 280.;
const FIELD_WIDTH: f32 = 280.;
const SHOTS_HEIGHT: f32 = 220.;
const SHOT_FALLBACK_WIDTH: f32 = 360.;
const PICTURE_HEIGHT: f32 = 112.;
const PICTURE_ICON: f32 = 40.;
const COLUMNS: usize = 2;
const CARD_ICON: f32 = 36.;
const PAGE_ICON: f32 = 52.;
/// The symbol on a package's tile, to the tile.
const TILE_ICON: f32 = 0.55;
/// Room for a focus ring, 3 outside its button and 2 wide, at the edge of
/// the panel's scroll area, which would cut it.
const RING: f32 = 5.;
const STATUS_HEIGHT: f32 = 38.;
const LOG_HEIGHT: f32 = 180.;
/// About how many characters of a failure the status line has room for.
const LINE_FITS: usize = 60;
/// How many of a plugin's actions its page names.
const ACTIONS: usize = 4;
/// What the keyboard reaches shows with this much around it.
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

/// What a plugin adds to Mochi.
fn plugin_adds(facts: &Value) -> Vec<Fact> {
    store::adds(&strings(&facts["adds"]))
        .into_iter()
        .map(|(icon, said)| Fact::new(icon, said))
        .collect()
}

/// `PluginFacts`: what a plugin will run and read, from its plan or the
/// registry.
pub(crate) fn plugin_facts(facts: &Value) -> Vec<Fact> {
    let mut out = Vec::new();
    let nix = yes(&facts["nix"]);
    if yes(&facts["downloads"]) {
        out.push(Fact::new(
            "download",
            "Downloads its release, built already",
        ));
    } else if nix {
        out.push(Fact::new("build", "Nix builds it here, from its code"));
    } else if set(&facts["runs"]) {
        out.push(Fact::new(
            "build",
            format!("Builds here with {}", js::show(facts.get("runs"))),
        ));
    }
    let lacks = strings(&facts["lacks"]);
    if !lacks.is_empty() {
        out.push(
            Fact::new(
                "error",
                format!(
                    "Can't build here without {}: install that, or Nix, which brings what a build takes",
                    lacks.join(" and ")
                ),
            )
            .warn(true),
        );
    }
    out.push(Fact::new(
        "play_arrow",
        if set(&facts["starts"]) {
            format!(
                "Runs {} while Mochi runs, with the same rights as you",
                js::show(facts.get("starts"))
            )
        } else {
            "Views only, no program of its own".into()
        },
    ));
    let needs = strings(&facts["needs"]);
    let missing = strings(&facts["missing"]);
    if !needs.is_empty() {
        let mut line = format!("Uses {}", needs.join(", "));
        if !missing.is_empty() {
            let (is, brings) = if missing.len() == 1 {
                ("isn't", "it")
            } else {
                ("aren't", "them")
            };
            line.push_str(&format!(". {} {is} installed", missing.join(", ")));
            line.push_str(&if nix {
                format!(": Nix brings {brings} when nixpkgs has {brings}")
            } else {
                format!(": install {brings} for all of it to work")
            });
        }
        out.push(Fact::new("terminal", line).warn(!missing.is_empty() && !nix));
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
        let some = actions
            .iter()
            .take(ACTIONS)
            .copied()
            .collect::<Vec<_>>()
            .join(", ");
        out.push(Fact::new(
            "keyboard",
            if actions.len() > ACTIONS {
                format!(
                    "Has {} actions for shortcuts and scripts: {some} and others",
                    actions.len()
                )
            } else {
                format!("Has actions for shortcuts and scripts: {some}")
            },
        ));
    }
    out
}

/// What comes with a bento of the registry; its plan says the rest.
fn brings(bento: &Value, catalog: &Value) -> Vec<Fact> {
    [
        ("extension", "plugin", "plugins"),
        ("palette", "theme", "themes"),
    ]
    .into_iter()
    .filter_map(|(icon, one, many)| {
        let names: Vec<String> = strings(&bento[many])
            .into_iter()
            .map(|id| store::name_of(id, catalog))
            .collect();
        let what = if names.len() == 1 { one } else { many };
        (!names.is_empty()).then(|| Fact::new(icon, format!("The {what} {}", names.join(", "))))
    })
    .collect()
}

/// What to know about something from a link.
fn unlisted(kind: &str) -> Fact {
    if kind == "plugin" {
        Fact::new(
            "warning",
            "It isn't in the registry. It runs with the same rights as you, so install it only if you trust who made it",
        )
        .warn(true)
    } else {
        Fact::new("info", "It isn't in the registry")
    }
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

/// The line under a plan's name: its kind, version and authors.
pub(crate) fn plan_byline(plan: &Value) -> String {
    let mut line = kind_name(text(&plan["kind"])).to_owned();
    let version = text(&plan["version"]);
    if !version.is_empty() {
        line.push_str(&format!(" {version}"));
    }
    let authors = strings(&plan["authors"]);
    if !authors.is_empty() {
        line.push_str(&format!(", by {}", authors.join(", ")));
    }
    line
}

/// The line under a package's name on its page: its version, who looks
/// after it and its license.
fn package_byline(entry: &Value) -> String {
    let mut line = kind_name(text(&entry["kind"])).to_owned();
    let version = text(&entry["version"]);
    if !version.is_empty() {
        line.push_str(&format!(" {version}"));
    }
    let makers = strings(&entry["maintainers"]);
    if !makers.is_empty() {
        line.push_str(&format!(", by {}", makers.join(", ")));
    }
    let license = text(&entry["license"]);
    if !license.is_empty() {
        line.push_str(&format!(", {license} license"));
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

/// Bento.qml's `Field`: a text input a shade over what it's on, with a thin
/// ring while it has the keyboard. Escape clears it, or closes the panel
/// when it's empty.
pub(crate) struct Field {
    input: Entity<TextField>,
    /// It's on a card, not on the page.
    on_card: bool,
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
            on_card: false,
            _events: events,
        }
    }

    pub(crate) fn on_card(mut self) -> Self {
        self.on_card = true;
        self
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
            .bg(if self.on_card { t.raised } else { t.surface })
            .when(focused, |d| d.border_1().border_color(t.accent))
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

/// The panel goes to this section: a plugin's options, or another of
/// Bento's pages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Go(pub(crate) String);

pub(crate) struct Bento {
    /// The page shown: `bento` (Discover), `bento-installed` or
    /// `bento-share`.
    page: String,
    /// Discover's search and kind, and the package whose page is open.
    query: String,
    kind: String,
    selected: String,
    search: Entity<Field>,
    folder: Entity<Field>,
    title: Entity<Field>,
    /// Share's kind: `bento` or `theme`.
    share_kind: String,
    /// The parts left out, by the names `share --only` takes.
    off: BTreeSet<String>,
    /// What's installed whose Remove asks again.
    confirming: HashSet<String>,
    /// The failed job whose whole message shows.
    why: Option<u64>,
    /// The last line a build printed, and its job.
    building: Option<(u64, SharedString)>,
    /// Whether Bento was on at the last frame, to load the registry when
    /// it turns on.
    was_on: Option<bool>,
    ticker: Ticker,
    /// Draws the page again every so many seconds, for the times it says.
    clock: Option<(u64, Task<()>)>,
    log: ScrollHandle,
    /// The page's scroll area, the panel's, to bring what the keyboard
    /// reaches into view.
    body: ScrollHandle,
    /// The keyboard's place when nothing in the page has it.
    focus: FocusHandle,
    /// What Discover showed at the last frame: "" for the list, a
    /// package's page, or a plan.
    was: Option<String>,
    /// How far the list was scrolled when a page took its place.
    left: Point<Pixels>,
    _subscriptions: Vec<Subscription>,
}

/// What [`Bento::was`] says of a plan: no package's id has a space.
const PLAN: &str = "a plan";

impl EventEmitter<Go> for Bento {}

/// What a frame draws from: the settings' state, read once.
struct Now {
    t: Theme,
    settings: Value,
    /// Whether Bento is on.
    on: bool,
    /// The spinners' angle.
    degrees: f32,
    /// Seconds since the epoch.
    seconds: u64,
}

impl Now {
    fn bento(&self) -> &Value {
        &self.settings["bento"]
    }

    fn catalog(&self) -> &Value {
        &self.bento()["catalog"]
    }

    fn jobs(&self) -> &Value {
        &self.bento()["jobs"]
    }

    /// The button of a package, from the registry or a plan's source.
    fn offer(&self, entry: &Value, opened: bool) -> Offer {
        let key = text(&entry["id"]);
        let in_use = items(&self.catalog()["installed"])
            .iter()
            .find(|installed| installed["id"] == key)
            .and_then(|installed| installed["in_use"].as_bool());
        store::offer(
            entry,
            store::job_for(self.jobs(), key),
            store::section_of(&self.settings, key),
            in_use,
            opened,
        )
    }

    fn mark(&self, mark: Mark, size: f32) -> Option<AnyElement> {
        let t = &self.t;
        match mark {
            Mark::None => None,
            Mark::Waiting => Some(
                symbol("schedule")
                    .size(size)
                    .color(t.muted)
                    .into_any_element(),
            ),
            Mark::Busy => Some(spinner(size, self.degrees, t.accent).into_any_element()),
            Mark::Good => Some(
                symbol("check_circle")
                    .size(size)
                    .color(t.success)
                    .into_any_element(),
            ),
            Mark::New => Some(
                symbol("update")
                    .size(size)
                    .color(t.accent)
                    .into_any_element(),
            ),
            Mark::Bad => Some(
                symbol("error")
                    .size(size)
                    .color(t.danger)
                    .into_any_element(),
            ),
        }
    }
}

impl Bento {
    pub(crate) fn new(
        page: &str,
        body: ScrollHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Daemon::watch_state(MODULE, cx);
        Daemon::on_live(MODULE, cx, |this: &mut Self, value, cx| {
            if let (Some(job), Some(line)) = (value["job"].as_u64(), value["line"].as_str()) {
                this.building = Some((job, line.to_owned().into()));
                cx.notify();
            }
        });
        let search = cx.new(|cx| Field::new("Search, or paste a link", "", window, cx));
        let folder = cx.new(|cx| Field::new("~/my-bento", "~/my-bento", window, cx).on_card());
        let title = cx.new(|cx| Field::new("Cozy desk", "", window, cx).on_card());
        let subscriptions = vec![
            cx.subscribe(&search, |this: &mut Self, field, event, cx| {
                match event {
                    FieldEvent::Changed => this.query = field.read(cx).text(cx),
                    FieldEvent::Accepted => this.accept(cx),
                }
                cx.notify();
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
            folder,
            title,
            share_kind: "bento".into(),
            off: BTreeSet::from(["wallpaper".to_owned()]),
            confirming: HashSet::new(),
            why: None,
            building: None,
            was_on: None,
            ticker: Ticker::new(),
            clock: None,
            log: ScrollHandle::new(),
            body,
            focus: cx.focus_handle(),
            was: None,
            left: Point::default(),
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
        self.confirming.clear();
        self.was = None;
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

    /// Enter in Discover's field: a link says what it would install, and
    /// words open the first package they find.
    fn accept(&mut self, cx: &mut Context<Self>) {
        let first = {
            let settings = cx.daemon().state(MODULE);
            settings
                .map(|settings| items(&settings["bento"]["catalog"]["packages"]))
                .and_then(|packages| {
                    let listed = store::listed(packages, &self.kind, &self.query);
                    listed.first().copied()
                })
                .map(|entry| text(&entry["id"]).to_owned())
        };
        match (first, store::typed(&self.query)) {
            (Some(first), _) if !self.query.trim().is_empty() => self.open(first, cx),
            (None, Typed::Link(link)) => {
                cx.daemon().command(MODULE, "bento-plan", [link]);
            }
            _ => {}
        }
    }

    /// Opens a package's page, or goes back to the list with "".
    fn open(&mut self, key: String, cx: &mut Context<Self>) {
        self.selected = key;
        self.confirming.clear();
        cx.notify();
    }

    /// Closes a package's page or a plan.
    fn leave(&mut self, cx: &mut Context<Self>) {
        cx.daemon()
            .command(MODULE, "bento-forget", Vec::<String>::new());
        self.open(String::new(), cx);
    }

    /// When a page opens or closes: a page starts at its top, and the list
    /// comes back where it was. The keyboard goes to the way back, and to
    /// the package's card again, since what had it is gone.
    fn land(&mut self, shows: &str, window: &mut Window, cx: &mut Context<Self>) {
        let was = self.was.replace(shows.to_owned());
        if let Some(was) = was.as_deref().filter(|was| *was != shows) {
            if was.is_empty() {
                self.left = self.body.offset();
            }
            self.body.set_offset(if shows.is_empty() {
                self.left
            } else {
                Point::default()
            });
        }
        let on = match was.as_deref() {
            None => return,
            Some(was) if was == shows => return,
            Some(was) if shows.is_empty() && was != PLAN => id("card", was),
            Some(_) if shows.is_empty() => {
                window.focus(&self.focus, cx);
                return;
            }
            Some(_) => "bento-back".into(),
        };
        let focus = focus_of(&on, window, cx);
        window.focus(&focus, cx);
    }

    fn command(
        action: &'static str,
        args: Vec<String>,
    ) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) {
        move |_, _, cx| cx.daemon().command(MODULE, action, args.clone())
    }

    /// Does what a package's button offers.
    fn act(&mut self, key: &str, act: &Act, cx: &mut Context<Self>) {
        let send = |action: &str, word: &str| {
            cx.daemon().command(MODULE, action, [word.to_owned()]);
        };
        match act {
            Act::Add => send("bento-add", key),
            Act::Update => send("bento-update", key),
            Act::Use => send("bento-use", key),
            Act::Look => send("bento-plan", key),
            Act::Cancel(job) => send("bento-cancel", &job.to_string()),
            Act::Open => self.open(key.to_owned(), cx),
            Act::Settings(section) => cx.emit(Go(section.clone())),
            Act::Nothing => {}
        }
    }
}

/// Bento.qml's `Note`: a wrapped caption in the muted color.
fn note(content: impl Into<SharedString>, t: &Theme) -> Div {
    t.text(content)
        .w_full()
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

/// The color of a small line after a mark. The mark has the red of what
/// went wrong: letters this small in it are hard to read on a light theme.
fn ink(mark: Mark, t: &Theme) -> Hsla {
    if mark == Mark::Bad {
        t.foreground
    } else {
        t.muted
    }
}

/// Bento.qml's `Fact`: an icon and a line, the icon in red for a warning.
fn fact(item: &Fact, t: &Theme) -> Div {
    let color = if item.warn { t.danger } else { t.muted };
    div()
        .w_full()
        .flex()
        .items_start()
        .gap(t.space_small)
        .child(symbol(item.icon).size(f32::from(t.text_body)).color(color))
        .child(
            t.text(item.text.clone())
                .flex_1()
                .min_w_0()
                .whitespace_normal()
                .text_size(t.text_caption)
                .text_color(t.foreground),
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

/// Facts under a label that names them, or nothing without any.
fn group(label: &'static str, list: &[Fact], t: &Theme, cx: &App) -> Option<Div> {
    (!list.is_empty()).then(|| {
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(t.space_small)
            .child(section_label(label, cx))
            .child(facts(list, t))
    })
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

/// A theme's card without a screenshot: its colors side by side, the dark
/// ones over the light ones, for those it has. The corners are round by
/// `top` and `bottom`, since a box doesn't clip what's in it to its own.
fn bands(theme: &Value, top: Pixels, bottom: Pixels) -> Option<Div> {
    let rows: Vec<Vec<Hsla>> = [&theme["dark"], &theme["light"]]
        .into_iter()
        .map(|colors| {
            SWATCHES
                .iter()
                .filter_map(|key| parse_color(text(&colors[*key])))
                .map(Into::into)
                .collect::<Vec<_>>()
        })
        .filter(|bands| !bands.is_empty())
        .collect();
    let last = rows.len().checked_sub(1)?;
    Some(
        div()
            .size_full()
            .flex()
            .flex_col()
            .children(rows.into_iter().enumerate().map(|(row, colors)| {
                let end = colors.len() - 1;
                let bands = colors.into_iter().enumerate().map(|(index, color)| {
                    div()
                        .flex_1()
                        .h_full()
                        .bg(color)
                        .when(row == 0 && index == 0, |d| d.rounded_tl(top))
                        .when(row == 0 && index == end, |d| d.rounded_tr(top))
                        .when(row == last && index == 0, |d| d.rounded_bl(bottom))
                        .when(row == last && index == end, |d| d.rounded_br(bottom))
                });
                div().w_full().flex_1().flex().children(bands)
            })),
    )
}

/// A package's icon on a tile.
fn tile(entry: &Value, size: f32, t: &Theme) -> Div {
    let icon = match text(&entry["icon"]) {
        "" => kind_icon(text(&entry["kind"])),
        icon => icon,
    };
    div()
        .flex_none()
        .size(px(size))
        .flex()
        .items_center()
        .justify_center()
        .rounded(t.radius_control)
        .bg(t.raised)
        .child(
            symbol(SharedString::from(icon.to_owned()))
                .size(size * TILE_ICON)
                .color(t.foreground),
        )
}

/// Rows on one card, like the options' on the other pages.
fn card(t: &Theme) -> Div {
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(2.)) // design: as between the kit's rows elsewhere
        .p(t.space_tiny)
        .rounded(t.radius_surface)
        .bg(t.surface)
}

/// A row of buttons, `space_small` apart.
fn buttons(children: Vec<AnyElement>, t: &Theme) -> Div {
    div()
        .flex()
        .items_center()
        .gap(t.space_small)
        .children(children)
}

fn id(prefix: &str, key: &str) -> ElementId {
    ElementId::Name(SharedString::from(format!("bento-{prefix}-{key}")))
}

impl Bento {
    /// A package's button.
    fn button(
        &self,
        place: &str,
        entry: &Value,
        offer: Offer,
        tone: Tone,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Button {
        let key = text(&entry["id"]).to_owned();
        let act = offer.act;
        action_button(id(place, &key), window, cx)
            .text(offer.label)
            .icon(offer.icon)
            .tone(tone)
            .disabled(act == Act::Nothing)
            .on_click(cx.listener(move |this, _, _, cx| this.act(&key, &act, cx)))
    }

    /// The line on top of Discover and Installed: what's there, or how the
    /// last install, removal, update or switch goes. It keeps its height,
    /// so nothing under it moves when one starts.
    fn status(&mut self, now: &Now, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let t = &now.t;
        let mut row = div()
            .w_full()
            .h(px(STATUS_HEIGHT))
            .flex()
            .flex_none()
            .items_center()
            .gap(t.space_small);
        let Some(job) = store::job_now(now.jobs()) else {
            return self.idle(row, now, window, cx);
        };
        let number = store::job_id(job);
        let (mark, said) = store::job_text(job, now.catalog(), now.seconds);
        let busy = mark == Mark::Busy;
        let failed = mark == Mark::Bad;
        let line = self
            .building
            .clone()
            .filter(|(of, _)| busy && *of == number)
            .map(|(_, line)| line);
        let waiting = store::waiting(now.jobs());
        row = row
            .pl(t.space_medium)
            .pr(t.space_tiny)
            .rounded(t.radius_field)
            .bg(t.surface)
            .children(now.mark(mark, f32::from(t.text_title)))
            .child(
                t.text(said)
                    .when(line.is_none(), |d| d.flex_1())
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis(),
            );
        if let Some(line) = line {
            // What the build prints, so a long one doesn't look stuck.
            row = row.child(
                t.text(line)
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis()
                    .font_family(t.mono_family.clone())
                    .text_size(t.text_caption)
                    .text_color(t.muted),
            );
        }
        if waiting > 0 {
            row = row.child(
                t.text(format!("{waiting} waiting"))
                    .flex_none()
                    .text_size(t.text_caption)
                    .text_color(t.muted),
            );
        }
        if busy {
            let stops = matches!(text(&job["action"]), "add" | "update");
            return row.when(stops, |d| {
                d.child(
                    action_button("bento-stop", window, cx)
                        .text("Stop")
                        .icon("close")
                        .disabled(yes(&job["stopping"]))
                        .on_click(Self::command("bento-cancel", vec![number.to_string()])),
                )
            });
        }
        let mut column = div().w_full().flex().flex_col().gap(t.space_small);
        let mut why = None;
        if failed {
            let open = self.why == Some(number);
            why = open.then(|| self.failure(job, now, window, cx));
            row = row.child(
                action_button("bento-why", window, cx)
                    .text(if open { "Hide" } else { "See why" })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.why = (this.why != Some(number)).then_some(number);
                        this.log.scroll_to_bottom();
                        cx.notify();
                    })),
            );
        } else if let Some(section) = items(&job["done"])
            .last()
            .filter(|_| job["action"] == "add")
            .and_then(|done| store::section_of(&now.settings, text(&done["id"])))
        {
            let section = section.to_owned();
            row = row.child(
                action_button("bento-done-settings", window, cx)
                    .text("Settings")
                    .icon("tune")
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(Go(section.clone())))),
            );
        }
        row = row.child(
            action_button("bento-dismiss", window, cx)
                .icon("close")
                .tone(Tone::Ghost)
                .on_click(Self::command("bento-dismiss", vec![number.to_string()])),
        );
        column = column.child(row);
        column.children(why)
    }

    /// The status line when nothing happened.
    fn idle(&self, row: Div, now: &Now, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let t = &now.t;
        let catalog = now.catalog();
        let loading = yes(&now.bento()["loading"]);
        let packages = items(&catalog["packages"]);
        let updates = store::updates(catalog);
        let discover = self.page == "bento";
        let mut why = None;
        let (mark, said) = if loading {
            let what = match (discover, now.on) {
                (true, _) => "Reading the registry",
                (_, true) => "Looking for updates",
                _ => "Reading what Bento installed",
            };
            (Mark::Busy, what.to_owned())
        } else if set(&catalog["error"]) && now.on {
            why = Some(store::unread(text(&catalog["error"])));
            (Mark::Bad, "Can't read the registry".to_owned())
        } else if set(&catalog["stale"]) && now.on {
            // The lists are from the last time.
            why = Some(store::unread(text(&catalog["stale"])));
            let last = store::checked(catalog, now.seconds);
            let last = last.map_or_else(String::new, |last| format!(", last {last}"));
            (Mark::Bad, format!("Can't reach the registry{last}"))
        } else if discover {
            let found = store::listed(packages, &self.kind, &self.query).len();
            (
                Mark::None,
                store::count_text(found, packages.len(), updates),
            )
        } else {
            (Mark::None, store::installed_text(catalog, now.seconds))
        };
        // Each row of Installed has its own Update.
        let all = updates > if discover { 0 } else { 1 };
        let row = row
            .children(now.mark(mark, f32::from(t.text_title)))
            .child(
                t.text(said)
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis()
                    .text_size(t.text_caption)
                    .text_color(ink(mark, t)),
            )
            .when(now.on && all, |d| {
                d.child(
                    action_button("bento-update-all", window, cx)
                        .text(if updates == 1 {
                            "Update it"
                        } else {
                            "Update all"
                        })
                        .icon("update")
                        .tone(if discover {
                            Tone::Accent
                        } else {
                            Tone::Neutral
                        })
                        .on_click(Self::command("bento-update", Vec::new())),
                )
            })
            .when(now.on, |d| {
                d.child(
                    div()
                        .id("bento-reload-tip")
                        .tooltip(tip(if discover {
                            "Read the registry again"
                        } else {
                            "Look for updates"
                        }))
                        .child(
                            action_button("bento-reload", window, cx)
                                .icon("refresh")
                                .tone(Tone::Ghost)
                                .disabled(loading)
                                .on_click(|_, _, cx| Self::load(true, cx)),
                        ),
                )
            });
        div()
            .w_full()
            .flex()
            .flex_col()
            .child(row)
            .children(why.map(|why| note(why, t)))
    }

    /// All a failed job said: its message, and the end of the build's log.
    fn failure(&self, job: &Value, now: &Now, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let t = &now.t;
        let error = text(&job["error"]).to_owned();
        let log = text(&job["log"]).to_owned();
        let target = text(&job["target"]).to_owned();
        let listed = items(&now.catalog()["packages"])
            .iter()
            .any(|entry| entry["id"] == target.as_str());
        // The line above has the first line, as much as fits.
        let more = error.contains('\n') || error.len() > LINE_FITS || log.is_empty();
        let whole = if log.is_empty() {
            error.clone()
        } else {
            format!("{error}\n\n{log}")
        };
        let mut row = vec![
            action_button("bento-copy-log", window, cx)
                .text("Copy it all")
                .icon("content_copy")
                .on_click(move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(whole.clone()));
                })
                .into_any_element(),
        ];
        if listed {
            // Where a failure of the plugin itself is told.
            row.push(
                action_button("bento-tell", window, cx)
                    .text("Open its repository")
                    .icon("open_in_new")
                    .on_click(Self::command("bento-repository", vec![target]))
                    .into_any_element(),
            );
        }
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(t.space_small)
            .when(more, |d| d.child(note(error, t).text_color(t.foreground)))
            .when(!log.is_empty(), |d| {
                d.child(
                    scroll_area("bento-log")
                        .track(&self.log)
                        .fade_color(t.surface)
                        .w_full()
                        .h(px(LOG_HEIGHT))
                        .rounded(t.radius_field)
                        .bg(t.surface)
                        .overflow_hidden()
                        .child(
                            t.text(log)
                                .w_full()
                                .p(t.space_medium)
                                .whitespace_normal()
                                .font_family(t.mono_family.clone())
                                .text_size(t.text_caption),
                        ),
                )
            })
            .child(buttons(row, t))
    }

    /// Off until the user turns it on, knowing what it installs.
    fn consent(&self, t: &Theme, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let key = CONSENT.rsplit('.').next().unwrap_or(CONSENT);
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(t.space_medium)
            .p(t.space_large)
            .rounded(t.radius_surface)
            .bg(t.surface)
            .child(
                t.text("Before you turn on Bento")
                    .text_size(t.text_title)
                    .font_weight(t.weight_title),
            )
            .child(body_note("Bento lets you install what other people made for Mochi. Themes change how it looks. Plugins add features, like a new widget or a way to search from the launcher. A bento is someone's whole setup, ready to try.", t))
            .child(body_note("Themes and bentos are settings, so the most they can do is change how your desktop looks and behaves, and you can always switch back to your own setup. Plugins are programs. Once installed, a plugin runs with the same rights as you, so it could read your files or send them somewhere. A bento can bring plugins with it, and Bento shows you each one before it installs.", t))
            .child(body_note("Someone approves each package before the registry lists it. That isn't a code review, so nobody has checked what a plugin's code does, and nobody has looked at what you install from a link. Install on a plugin from the registry installs it at once, and its page says what it runs and links to its code. Install one when you'd trust its author with any other program on your computer.", t))
            .child(note(format!("The switch at the top of this page turns Bento off again. That stops new installs and updates, and what you already installed stays until you remove it. In config.toml, the same switch is [bento] {key} = true."), t))
            .child(
                div().flex().child(
                    action_button("bento-consent", window, cx)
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

    /// The way back to the list, with the page's focus.
    fn back(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        div().flex().pt(px(RING)).child(
            action_button("bento-back", window, cx)
                .text("All packages")
                .icon("arrow_back")
                .on_click(cx.listener(|this, _, _, cx| this.leave(cx))),
        )
    }

    /// The top of a package's page: its icon, name and who made it, with
    /// its buttons on the right.
    fn heading(entry: &Value, under: String, buttons: Vec<AnyElement>, t: &Theme) -> Div {
        div()
            .w_full()
            .flex()
            .items_center()
            .gap(t.space_medium)
            .child(tile(entry, PAGE_ICON, t))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(CARD_LINE_GAP))
                    .child(
                        t.text(text(&entry["name"]).to_owned())
                            .overflow_hidden()
                            .text_ellipsis()
                            .text_size(t.text_headline)
                            .font_weight(t.weight_title),
                    )
                    .child(
                        t.text(under)
                            .overflow_hidden()
                            .text_ellipsis()
                            .text_size(t.text_caption)
                            .text_color(t.muted),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(t.space_small)
                    .children(buttons),
            )
    }

    /// What installing something will do, before it does: for a link, and
    /// for a bento.
    fn planned(&self, now: &Now, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let t = &now.t;
        let bento = now.bento();
        let plan = &bento["plan"];
        let column = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(t.space_medium)
            .child(self.back(window, cx));
        if plan.is_null() {
            let source = store::name_of(text(&bento["planning"]), now.catalog());
            return column.child(
                div()
                    .flex()
                    .items_center()
                    .gap(t.space_small)
                    .children(now.mark(Mark::Busy, f32::from(t.text_title)))
                    .child(
                        t.text(format!("Reading {source}"))
                            .text_color(t.muted)
                            .overflow_hidden()
                            .text_ellipsis(),
                    ),
            );
        }
        if let Some(problem) = plan.get("problem") {
            return column.child(fact(
                &Fact::new("error", store::capital(&js::show(Some(problem)))).warn(true),
                t,
            ));
        }
        let details = &plan["bento"];
        let kind = text(&plan["kind"]);
        let undrawn = yes(&plan["plugin"]["undrawn"]);
        let lacks = strings(&plan["plugin"]["lacks"]);
        let blocked = set(&details["problem"])
            || !lacks.is_empty()
            || undrawn
            || items(&details["plugins"])
                .iter()
                .any(|plugin| plugin.get("problem").is_some());
        let source = text(&plan["source"]);
        // Its own job, by the source it was asked for.
        let job = store::job_for(now.jobs(), source).filter(|job| job["state"] != "failed");
        let mut row = Vec::new();
        if kind != "plugin" {
            row.push(
                action_button("bento-try", window, cx)
                    .text("Try")
                    .icon("visibility")
                    .disabled(job.is_some())
                    .on_click(Self::command("bento-try", vec![source.to_owned()]))
                    .into_any_element(),
            );
        }
        row.push(match job {
            Some(job) => action_button("bento-install", window, cx)
                .text("Stop")
                .icon("close")
                .disabled(yes(&job["stopping"]))
                .on_click(Self::command(
                    "bento-cancel",
                    vec![store::job_id(job).to_string()],
                ))
                .into_any_element(),
            None => action_button("bento-install", window, cx)
                .text("Install")
                .icon("download")
                .tone(Tone::Accent)
                .disabled(blocked)
                .on_click(Self::command("bento-add", add_args(plan)))
                .into_any_element(),
        });
        let entry = serde_json::json!({
            "name": plan["name"], "kind": kind, "icon": plan["plugin"]["icon"],
        });
        let mut column = column.child(Self::heading(&entry, plan_byline(plan), row, t));
        let description = text(&plan["description"]);
        if !description.is_empty() {
            column = column.child(body_note(description.to_owned(), t));
        }
        let mut from = vec![Fact::new("link", plan_source(plan))];
        if plan["listed"] == false {
            from.push(unlisted(kind));
        }
        if undrawn {
            from.push(
                Fact::new(
                    "error",
                    "Its views are for Mochi 0.4 and older, and this Mochi can't draw them until its author ports them",
                )
                .warn(true),
            );
        }
        column = column.child(facts(&from, t));
        if kind == "plugin" {
            column = column
                .children(group("What it adds", &plugin_adds(&plan["plugin"]), t, cx))
                .children(group(
                    "What it does on this computer",
                    &plugin_facts(&plan["plugin"]),
                    t,
                    cx,
                ));
        }
        if kind == "theme" {
            column = column.child(
                div()
                    .flex()
                    .gap(t.space_large)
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
        column
    }

    /// Discover: a package's page.
    fn package(
        &self,
        entry: &Value,
        now: &Now,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let t = &now.t;
        let key = text(&entry["id"]).to_owned();
        let kind = text(&entry["kind"]);
        let plugin = &entry["plugin"];
        let installed = yes(&entry["installed"]);
        let offer = now.offer(entry, true);
        let idle = !matches!(offer.act, Act::Cancel(_));
        let mut row = Vec::new();
        if installed && idle {
            row.push(self.remove("package-remove", &key, window, cx));
        }
        if kind != "plugin" && !set(&entry["problem"]) && !installed {
            row.push(
                action_button("bento-package-try", window, cx)
                    .text("Try")
                    .icon("visibility")
                    .on_click(Self::command("bento-try", vec![key.clone()]))
                    .into_any_element(),
            );
        }
        let tone = match offer.act {
            Act::Cancel(_) | Act::Settings(_) | Act::Nothing if installed || !idle => Tone::Neutral,
            _ => Tone::Accent,
        };
        row.push(
            self.button("package-act", entry, offer, tone, window, cx)
                .into_any_element(),
        );
        let shots = strings(&entry["screenshots"]);
        let mut column = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(t.space_large)
            .child(self.back(window, cx))
            .child(Self::heading(entry, package_byline(entry), row, t))
            .child(body_note(text(&entry["description"]).to_owned(), t));
        if set(&entry["problem"]) {
            column = column.child(fact(
                &Fact::new("error", js::show(entry.get("problem"))).warn(true),
                t,
            ));
        }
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
        if set(plugin) {
            column = column
                .children(group("What it adds", &plugin_adds(plugin), t, cx))
                .children(group(
                    "What it does on this computer",
                    &plugin_facts(plugin),
                    t,
                    cx,
                ));
        }
        if let Some(bands) = bands(&entry["theme"], t.radius_field, t.radius_field) {
            column = column.child(div().child(bands.h(px(PICTURE_HEIGHT))));
        }
        column = column.children(group(
            "What it brings",
            &brings(&entry["bento"], now.catalog()),
            t,
            cx,
        ));
        column.child(buttons(
            vec![
                action_button("bento-repository", window, cx)
                    .text("Open its repository")
                    .icon("open_in_new")
                    .on_click(Self::command("bento-repository", vec![key]))
                    .into_any_element(),
            ],
            t,
        ))
    }

    /// Remove, which asks once more.
    fn remove(
        &self,
        place: &str,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let confirming = self.confirming.contains(key);
        let remove = key.to_owned();
        action_button(id(place, key), window, cx)
            .text(if confirming { "Remove it?" } else { "Remove" })
            .tone(if confirming {
                Tone::Danger
            } else {
                Tone::Ghost
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                if this.confirming.remove(&remove) {
                    cx.daemon()
                        .command(MODULE, "bento-remove", [remove.clone()]);
                } else {
                    this.confirming.insert(remove.clone());
                }
                cx.notify();
            }))
            .into_any_element()
    }

    /// A registry entry's card in Discover's grid: its button installs it,
    /// the rest of it opens its page. A theme and a bento show how they
    /// look above it.
    fn card(
        &self,
        entry: &Value,
        now: &Now,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = &now.t;
        let key = text(&entry["id"]).to_owned();
        let kind = text(&entry["kind"]);
        let description = text(&entry["description"]);
        let look = match strings(&entry["screenshots"]).first() {
            _ if kind == "plugin" => None,
            Some(shot) => Some(
                picture(shot)
                    .size_full()
                    .rounded_t(t.radius_field)
                    .object_fit(ObjectFit::Cover)
                    .into_any_element(),
            ),
            None => Some(match bands(&entry["theme"], t.radius_field, px(0.)) {
                Some(bands) => bands.into_any_element(),
                // As tall as the ones beside it that have something to show.
                None => div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_t(t.radius_field)
                    .bg(t.raised)
                    .child(symbol(kind_icon(kind)).size(PICTURE_ICON).color(t.muted))
                    .into_any_element(),
            }),
        };
        let (mark, line) = store::line(entry, store::job_for(now.jobs(), &key), now.seconds);
        let offer = now.offer(entry, false);
        let tone = if offer.act == Act::Update {
            Tone::Accent
        } else {
            Tone::Neutral
        };
        let pictured = look.is_some();
        let button = self.button("act", entry, offer, tone, window, cx);
        let card = id("card", &key);
        let focus = focus_of(&card, window, cx);
        let ringed = look::keyboard_focused(&card, &focus, window, cx);
        let reached = focus.contains_focused(window, cx) && window.last_input_was_keyboard();
        let open = key.clone();
        div()
            .id(card.clone())
            .track_focus(&focus.tab_stop(true))
            .relative()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .rounded(t.radius_field)
            .border_1()
            .border_color(if ringed {
                t.accent
            } else {
                gpui::transparent_black()
            })
            .bg(t.surface)
            .when(!ringed, |d| {
                d.hover(|style| style.border_color(t.highlight))
            })
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.open(open.clone(), cx);
            }))
            .children(reveal(&card, reached, &self.body, window, cx))
            .children(look.map(|look| div().w_full().h(px(PICTURE_HEIGHT)).flex_none().child(look)))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(t.space_small)
                    .p(t.space_medium)
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .gap(t.space_medium)
                            .when(!pictured, |d| d.child(tile(entry, CARD_ICON, t)))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap(px(CARD_LINE_GAP))
                                    .child(
                                        t.text(js::show(entry.get("name")))
                                            .overflow_hidden()
                                            .text_ellipsis()
                                            .font_weight(t.weight_title),
                                    )
                                    .child(
                                        div()
                                            .w_full()
                                            .flex()
                                            .items_center()
                                            .gap(t.space_tiny)
                                            .children(now.mark(mark, f32::from(t.text_caption)))
                                            .child(
                                                t.text(line)
                                                    .flex_1()
                                                    .min_w_0()
                                                    .overflow_hidden()
                                                    .text_ellipsis()
                                                    .text_size(t.text_caption)
                                                    .text_color(ink(mark, t)),
                                            ),
                                    ),
                            )
                            .child(button),
                    )
                    .child(
                        t.text(if description.is_empty() {
                            key
                        } else {
                            description.to_owned()
                        })
                        .w_full()
                        // Two lines, whether it takes them or not: the cards
                        // of a row are as tall.
                        .h(t.text_caption * (mochi_ui_kit::theme::LINE_HEIGHT * 2.))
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
    fn registry(&self, now: &Now, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let t = &now.t;
        let catalog = now.catalog();
        let packages = items(&catalog["packages"]);
        let listed = store::listed(packages, &self.kind, &self.query);
        let mut column = div().w_full().flex().flex_col().gap(t.space_medium);
        if let (true, Typed::Link(link)) = (listed.is_empty(), store::typed(&self.query)) {
            return column.child(self.link(link, t, window, cx));
        }
        if listed.is_empty() {
            let read = catalog.get("packages").is_some() && !set(&catalog["error"]);
            return column.when(read && !yes(&now.bento()["loading"]), |d| {
                d.child(note(
                    store::nothing(packages.len(), &self.kind, &self.query),
                    t,
                ))
            });
        }
        let groups: Vec<(&str, Vec<&Value>)> = GROUPS
            .iter()
            .map(|(kind, label)| {
                let of = listed.iter().filter(|entry| entry["kind"] == *kind);
                (*label, of.copied().collect::<Vec<_>>())
            })
            .filter(|(_, of)| !of.is_empty())
            .collect();
        let named = groups.len() > 1;
        for (label, of) in groups {
            let mut rows = div().w_full().flex().flex_col().gap(t.space_medium);
            if named {
                rows = rows.child(section_label(label, cx));
            }
            for pair in of.chunks(COLUMNS) {
                let mut row = div().w_full().flex().gap(t.space_medium);
                for entry in pair {
                    row = row.child(self.card(entry, now, window, cx));
                }
                for _ in pair.len()..COLUMNS {
                    row = row.child(div().flex_1().min_w_0());
                }
                rows = rows.child(row);
            }
            column = column.child(rows);
        }
        column
    }

    /// What a pasted link that isn't in the registry gets.
    fn link(&self, link: String, t: &Theme, window: &mut Window, cx: &mut Context<Self>) -> Div {
        div()
            .w_full()
            .flex()
            .items_center()
            .gap(t.space_medium)
            .p(t.space_medium)
            .rounded(t.radius_field)
            .bg(t.surface)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(CARD_LINE_GAP))
                    .child(
                        t.text(store::name_of(&link, &Value::Null))
                            .overflow_hidden()
                            .text_ellipsis()
                            .font_weight(t.weight_title),
                    )
                    .child(
                        t.text(
                            "It isn't in the registry. Look at what it would do here, then choose.",
                        )
                        .whitespace_normal()
                        .text_size(t.text_caption)
                        .text_color(t.muted),
                    ),
            )
            .child(
                action_button("bento-look", window, cx)
                    .text("Look at it")
                    .icon("search")
                    .tone(Tone::Accent)
                    .on_click(Self::command("bento-plan", vec![link])),
            )
    }

    /// Discover's field and kinds.
    fn filter(&self, t: &Theme, window: &Window, cx: &mut Context<Self>) -> Div {
        // Each as wide as the longest, with air around it in any font.
        let kind = KINDS
            .iter()
            .map(|(_, label)| label_width(label, t, window))
            .fold(0., f32::max)
            + f32::from(t.space_medium) * 2.;
        div()
            .w_full()
            .pt(px(RING))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(t.space_medium)
            .child(
                div()
                    .flex_1()
                    .min_w(px(SEARCH_WIDTH))
                    .child(self.search.clone()),
            )
            .child(
                segmented(
                    "bento-kinds",
                    KINDS
                        .iter()
                        .map(|(value, label)| SegmentOption::new(*value, *label))
                        .collect(),
                    self.kind.clone(),
                )
                .w(px(kind * KINDS.len() as f32))
                .h(t.control_height)
                .flex_none()
                .keyboard(true)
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
    }

    /// Installed: the setups to switch between, your own first, then the
    /// themes and plugins.
    fn installed(&self, now: &Now, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let t = &now.t;
        let catalog = now.catalog();
        let installed = items(&catalog["installed"]);
        let loading = yes(&now.bento()["loading"]);
        let mut column = div().w_full().flex().flex_col().gap(t.space_small);
        if !now.on {
            column = column.child(
                note("Bento is off: you can switch back to your own setup, change themes and remove what's installed, but not install, update or switch to a bento.", t)
                    .pb(t.space_small),
            );
        }
        if installed.is_empty() && !loading {
            column = column
                .child(body_note("Nothing installed yet.", t).font_weight(t.weight_label))
                .child(
                    note(
                        "Themes and plugins you install are listed here, to update or remove.",
                        t,
                    )
                    .pb(t.space_medium),
                )
                .child(buttons(
                    vec![
                        action_button("bento-to-discover", window, cx)
                            .text("See what there is")
                            .icon("storefront")
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(Go("bento".into()))))
                            .into_any_element(),
                    ],
                    t,
                ));
        }
        let rows: Vec<AnyElement> = installed_rows(catalog)
            .iter()
            .map(|entry| self.installed_row(entry, now, window, cx))
            .collect();
        column.when(!rows.is_empty(), |d| d.child(card(t).children(rows)))
    }

    fn installed_row(
        &self,
        entry: &Value,
        now: &Now,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = &now.t;
        let on = now.on;
        let key = text(&entry["id"]).to_owned();
        let kind = text(&entry["kind"]);
        let mine = kind == "mine";
        let in_use = entry["in_use"] == true;
        let switchable = mine || kind == "theme" || (kind == "bento" && on);
        let withdrawn = truthy(&entry["withdrawn"]);
        let source = if mine {
            text(&entry["source"]).to_owned()
        } else {
            store::origin(entry, now.catalog())
        };
        let job = store::job_for(now.jobs(), &key);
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
        // What it's at takes the place of what it could do.
        let busy = job.filter(|job| job["state"] != "failed");
        if let Some(job) = busy {
            let installed = serde_json::json!({ "id": key, "kind": kind, "installed": true });
            let offer = store::offer(&installed, Some(job), None, None, false);
            trailing.push(
                self.button("row-act", entry, offer, Tone::Neutral, window, cx)
                    .into_any_element(),
            );
        } else {
            if in_use && kind != "plugin" {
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
                    action_button(id("use", &key), window, cx)
                        .text("Use")
                        .on_click(Self::command("bento-use", vec![key.clone()]))
                        .into_any_element(),
                );
            }
            let update = |label: String, window: &mut Window, cx: &mut Context<Self>| {
                action_button(id("row-act", &key), window, cx)
                    .text(label)
                    .icon("update")
                    .on_click(Self::command("bento-update", vec![key.clone()]))
            };
            match store::release(entry) {
                _ if !on => {}
                Release::Old(newer) => trailing.push(
                    update(format!("Update to {newer}"), window, cx)
                        .tone(Tone::Accent)
                        .into_any_element(),
                ),
                Release::Ask => trailing.push(
                    update("Look for an update".into(), window, cx)
                        .tone(Tone::Ghost)
                        .into_any_element(),
                ),
                Release::Newest => trailing.push(
                    div()
                        .flex()
                        .items_center()
                        .gap(t.space_tiny)
                        .pr(t.space_small)
                        .children(now.mark(Mark::Good, f32::from(t.text_body)))
                        .child(
                            t.text("Up to date")
                                .text_size(t.text_caption)
                                .text_color(t.muted),
                        )
                        .into_any_element(),
                ),
                Release::Unknown => {}
            }
            if let Some(section) = store::section_of(&now.settings, &key)
                .filter(|_| kind == "plugin")
                .map(str::to_owned)
            {
                trailing.push(
                    action_button(id("row-settings", &key), window, cx)
                        .text("Settings")
                        .icon("tune")
                        .tone(Tone::Ghost)
                        .on_click(cx.listener(move |_, _, _, cx| cx.emit(Go(section.clone()))))
                        .into_any_element(),
                );
            }
            if !truthy(&entry["by"]) && !mine {
                trailing.push(self.remove("remove", &key, window, cx));
            }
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
            .selected(in_use && kind != "theme" && kind != "plugin")
            .leading_size(ROW_LEADING)
            .icon(match text(&entry["icon"]) {
                _ if mine => "person".to_owned(),
                "" => kind_icon(kind).to_owned(),
                icon => icon.to_owned(),
            })
            .title(title)
            .on_click(cx.listener(move |this, _, _, cx| {
                if this.confirming.remove(&calm) {
                    cx.notify();
                }
            }));
        row = if let Some(job) = job {
            let (mark, line) = store::line(entry, Some(job), now.seconds);
            row.subtitle_element(
                div()
                    .flex()
                    .items_center()
                    .gap(t.space_tiny)
                    .children(now.mark(mark, f32::from(t.text_caption)))
                    .child(
                        t.text(line)
                            .text_size(t.text_caption)
                            .text_color(ink(mark, t)),
                    ),
            )
        } else if withdrawn {
            // The note after a red mark, then the source.
            row.subtitle_element(
                div()
                    .flex()
                    .flex_col()
                    .text_size(t.text_caption)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(t.space_tiny)
                            .children(now.mark(Mark::Bad, f32::from(t.text_caption)))
                            .child(
                                div()
                                    .text_color(t.foreground)
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .child(store::capital(text(&entry["withdrawn"]))),
                            ),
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
        } else {
            row.subtitle(source)
        };
        for element in trailing {
            row = row.trailing(element);
        }
        let whole = id("row-keys", &key);
        let focus = focus_of(&whole, window, cx);
        let reached = focus.contains_focused(window, cx) && window.last_input_was_keyboard();
        div()
            .id(whole.clone())
            .track_focus(&focus.tab_stop(false))
            .relative()
            .w_full()
            .children(reveal(&whole, reached, &self.body, window, cx))
            .child(row)
            .into_any_element()
    }

    /// Share: a bento with the parts picked, or the look as a theme.
    fn share(
        &self,
        bento: &Value,
        settings: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let t = cx.theme().legible();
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
            .gap(t.space_medium)
            .child(div().flex().child(kinds))
            .child(note(
                if theme {
                    "Your colors, in their dark and light versions, and the fonts, shape and motion you set, as a theme others install with `mochi bento add`. Nothing else from your setup goes in."
                } else {
                    "Pick what goes in. Device names, where you are, secrets and paths in your home are left out, and listed. Push the directory to a git repository, or paste its mochi-bento.toml into a gist, and anyone installs it with `mochi bento add`."
                },
                &t,
            ));
        if set(&parts["error"]) {
            column = column.child(fact(
                &Fact::new("error", js::show(parts.get("error"))).warn(true),
                &t,
            ));
        }
        if !theme {
            let mut list = card(&t);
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
        let place = card(&t)
            .child(
                list_row("bento-folder")
                    .w_full()
                    .flat(true)
                    .leading_size(ROW_LEADING)
                    .icon("folder")
                    .title("Where to write it")
                    .subtitle("A new directory. Its name is the id people install.")
                    .trailing(div().w(px(FIELD_WIDTH)).child(self.folder.clone())),
            )
            .child(
                list_row("bento-name")
                    .w_full()
                    .flat(true)
                    .leading_size(ROW_LEADING)
                    .icon("badge")
                    .title("Its name")
                    .subtitle("Shown in lists. Empty uses the directory's name.")
                    .trailing(div().w(px(FIELD_WIDTH)).child(self.title.clone())),
            );
        column = column.child(place).child(
            div().flex().child(
                action_button("bento-make", window, cx)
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
            column = column.child(fact(
                &Fact::new("error", js::show(shared.get("error"))).warn(true),
                &t,
            ));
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
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = cx.daemon().state(MODULE).cloned().unwrap_or(Value::Null);
        let on = consent_given(&settings);
        // QML's onOnChanged: turning Bento on reads the registry.
        if self.was_on.is_some_and(|was| was != on) && on && self.page == "bento" {
            Self::load(false, cx);
        }
        self.was_on = Some(on);

        let bento = &settings["bento"];
        let running = items(&bento["jobs"])
            .iter()
            .any(|job| job["state"] == "running");
        let share = self.page == "bento-share";
        let reading =
            yes(&bento["loading"]) || (set(&bento["planning"]) && bento["plan"].is_null());
        let degrees = spinner_degrees(&mut self.ticker, !share && (running || reading), cx);
        // The spinner's ticker stops under reduced motion; the seconds of a
        // job still count, and the minutes since the registry was read.
        let every = match self.page.as_str() {
            _ if running => Some(1),
            "bento-installed" => Some(30),
            _ => None,
        };
        if self.clock.as_ref().map(|(every, _)| *every) != every {
            self.clock = every.map(|seconds| {
                let pause = Duration::from_secs(seconds);
                let ticks = cx.spawn(async move |this, cx| {
                    loop {
                        cx.background_executor().timer(pause).await;
                        if this.update(cx, |_, cx| cx.notify()).is_err() {
                            break;
                        }
                    }
                });
                (seconds, ticks)
            });
        }
        if !running {
            self.building = None;
        }
        let now = Now {
            t: cx.theme().legible(),
            on,
            degrees,
            seconds: (now_ms() / 1000.) as u64,
            settings,
        };
        let root = div()
            .id("bento")
            .track_focus(&self.focus)
            .w_full()
            .flex()
            .flex_col()
            .gap(now.t.space_medium);
        if share {
            return root.child(self.share(now.bento(), &now.settings, window, cx));
        }
        if self.page == "bento-installed" {
            let bento = now.bento();
            let failed = on && set(&now.catalog()["error"]);
            // Nothing to count, and nothing going on.
            let quiet = items(&now.catalog()["installed"]).is_empty()
                && store::job_now(now.jobs()).is_none()
                && !yes(&bento["loading"])
                && !failed;
            let status = (!quiet).then(|| self.status(&now, window, cx));
            return root
                .children(status)
                .child(self.installed(&now, window, cx));
        }
        if !on {
            return root.child(self.consent(&now.t, window, cx));
        }
        let planning = set(&now.bento()["planning"]);
        let chosen = items(&now.catalog()["packages"])
            .iter()
            .find(|entry| !self.selected.is_empty() && entry["id"] == self.selected.as_str());
        let shows = match chosen {
            _ if planning => PLAN,
            Some(chosen) => text(&chosen["id"]),
            None => "",
        };
        self.land(shows, window, cx);
        if shows.is_empty() {
            let filter = self.filter(&now.t, window, cx);
            let status = self.status(&now, window, cx);
            return root
                .child(filter)
                .child(status)
                .child(self.registry(&now, window, cx));
        }
        let working = store::job_now(now.jobs())
            .is_some()
            .then(|| self.status(&now, window, cx));
        let page = match chosen {
            Some(chosen) if !planning => self.package(chosen, &now, window, cx),
            _ => self.planned(&now, window, cx),
        };
        root.on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
            if event.keystroke.key == "escape" {
                cx.stop_propagation();
                this.leave(cx);
            }
        }))
        .children(working)
        .child(page)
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
    fn a_plugin_says_what_it_runs_and_reads() {
        let lines = |facts: &Value| {
            let facts = plugin_facts(facts);
            facts.into_iter().map(|fact| fact.text).collect::<Vec<_>>()
        };
        let mut meteo = json!({
            "runs": "cargo build", "nix": false, "downloads": false, "starts": "meteo-backend",
            "needs": ["curl", "jq"], "missing": ["jq"], "lacks": ["cargo"],
            "reads": ["weather"], "replaces": [], "actions": ["refresh"],
        });
        assert_eq!(
            lines(&meteo),
            [
                "Builds here with cargo build",
                "Can't build here without cargo: install that, or Nix, which brings what a build takes",
                "Runs meteo-backend while Mochi runs, with the same rights as you",
                "Uses curl, jq. jq isn't installed: install it for all of it to work",
                "Reads the state of weather",
                "Has actions for shortcuts and scripts: refresh",
            ]
        );
        assert!(plugin_facts(&meteo)[3].warn);
        meteo["nix"] = true.into();
        meteo["lacks"] = json!([]);
        meteo["actions"] = json!(["a", "b", "c", "d", "e"]);
        let nix = plugin_facts(&meteo);
        assert_eq!(nix[0].text, "Nix builds it here, from its code");
        assert_eq!(
            nix[2].text,
            "Uses curl, jq. jq isn't installed: Nix brings it when nixpkgs has it"
        );
        assert!(!nix[2].warn);
        assert_eq!(
            nix[4].text,
            "Has 5 actions for shortcuts and scripts: a, b, c, d and others"
        );
        assert_eq!(
            lines(&json!({ "runs": null, "starts": null })),
            ["Views only, no program of its own"]
        );
        assert_eq!(
            lines(&json!({ "runs": null, "downloads": true, "starts": null }))[0],
            "Downloads its release, built already"
        );
    }

    #[test]
    fn a_bento_says_what_comes_with_it() {
        let catalog = json!({ "packages": [{ "id": "chrono", "name": "Clock" }] });
        let facts = brings(
            &json!({ "plugins": ["meteo", "chrono"], "themes": ["cozy"] }),
            &catalog,
        );
        let lines: Vec<&str> = facts.iter().map(|fact| fact.text.as_str()).collect();
        assert_eq!(lines, ["The plugins meteo, Clock", "The theme cozy"]);
        assert!(brings(&Value::Null, &catalog).is_empty());
        assert!(unlisted("plugin").warn && !unlisted("theme").warn);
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
            "version": "1.2",
            "source": "github.com/ana/cozy", "at": "2026-05-01T10:00:00Z" });
        assert_eq!(plan_byline(&plan), "Theme 1.2, by Ana, Bo");
        assert_eq!(plan_source(&plan), "From github.com/ana/cozy at 2026-05-01");
        assert_eq!(
            add_args(&plan),
            ["github.com/ana/cozy", "2026-05-01T10:00:00Z"]
        );
        let bare = json!({ "kind": "plugin", "source": "/home/me/meteo" });
        assert_eq!(plan_byline(&bare), "Plugin");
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
