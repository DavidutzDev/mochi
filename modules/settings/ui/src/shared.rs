//! What the settings views share: the settings module's state as the
//! daemon publishes it (`crates/mochid/src/settings.rs`, `snapshot`, plus
//! what `modules/settings/src/lib.rs` adds in `publish`), and the contract
//! between the panel and the rows that ask it for a menu.
//!
//! In QML an `Option` row (and a `Bubbles` pill) said `popup(kind, anchor)`
//! and the panel read the owner's `choices()`, `pick()`, `isPicked()`,
//! `multiple`, `searchable`, `custom`, `filtered`, `searched()`, `value`,
//! `sendNow()` and `sendSoon()` while it drew the menu over everything.
//! Here the owner hands the panel a [`Popup`] whose `owner` implements
//! [`PopupOwner`] with the same names.

use std::rc::Rc;

use gpui::{App, Bounds, Pixels, Window};
use mochi_ui_kit::{DaemonExt as _, Value, payload};
use serde::Deserialize;

/// Bento's switch: on the Bento pages' header, and read by Bento.qml.
pub(crate) const BENTO_CONSENT: &str =
    "config.bento.i_really_understand_that_bento_can_harm_and_contain_malicious_content";

/// `Daemon.state("settings")`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Settings {
    /// The sidebar, each place with its pages.
    pub categories: Vec<Category>,
    pub sections: Vec<Section>,
    /// The ids of the modules that run.
    pub enabled: Vec<String>,
    /// Every module there is, for the Modules page.
    pub modules: Vec<ModuleEntry>,
    /// What the last change got wrong, by option path.
    pub error: Option<Problem>,
    /// What `settings text <path>` printed, for the TOML editor.
    pub editor: Option<Sent>,
    /// Something was changed in the panel: "Undo everything" shows.
    pub changes: bool,
    /// The modules whose bubbles were moved in the panel.
    pub moved: Vec<String>,
    /// Why the changes don't apply, when they don't.
    pub ignored: Option<String>,
    /// Something is being tried (`settings preview`): Keep or Drop.
    pub previewing: bool,
    /// mochid runs with `--modules`, which decides what runs.
    pub fixed_modules: bool,
    /// The option whose file chooser is open.
    pub choosing: Option<String>,
    /// The system's time zones, for the zone picker; null while read.
    pub timezones: Value,
    /// Each module's actions, for a command's menus.
    pub actions: Value,
    /// Each module's `[bubbles.<module>]`, for the Bubbles page.
    pub placements: Value,
    /// Bento's catalog, plan and job, for the Bento pages.
    pub bento: Value,
    /// What the About page shows.
    pub about: Value,
    pub about_reading: bool,
}

impl Settings {
    /// The settings module's state now, defaults while it hasn't come.
    pub fn read(cx: &App) -> Self {
        cx.daemon()
            .state("settings")
            .map(payload)
            .unwrap_or_default()
    }

    pub fn section(&self, id: &str) -> Option<&Section> {
        self.sections.iter().find(|entry| entry.id == id)
    }

    /// An option by path. One that's on two pages is the same on both.
    pub fn field(&self, path: &str) -> Option<&Field> {
        self.sections
            .iter()
            .flat_map(|entry| &entry.fields)
            .find(|field| field.path == path)
    }

    /// The error for `path`, if the last change to it was refused.
    pub fn error_for(&self, path: &str) -> &str {
        match &self.error {
            Some(problem) if problem.path == path => &problem.message,
            _ => "",
        }
    }
}

/// A place in the sidebar (`mochi_core::options::Category`).
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Category {
    pub id: String,
    pub title: String,
    /// The heading it's under, like "Plugins". Empty for Mochi's own places.
    pub group: String,
    pub icon: String,
    /// Its pages, by section id.
    pub sections: Vec<String>,
}

impl Category {
    /// Where its pages are, in words: its heading, or the place itself.
    pub fn place(&self) -> &str {
        if self.group.is_empty() {
            &self.title
        } else {
            &self.group
        }
    }
}

/// One page of the panel (`mochi_core::options::Section`).
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Section {
    /// What `settings open` takes: `themes`, `island`, `osd`.
    pub id: String,
    /// Where its fields live: `theme.colors`, `config.module.osd`.
    pub path: String,
    pub title: String,
    pub description: String,
    /// What it says when it has no options.
    pub note: String,
    /// Other words a search finds it by.
    pub find: String,
    pub icon: String,
    /// The module it sets, for module and plugin pages.
    pub module: Option<String>,
    /// That module comes from a plugin.
    pub plugin: bool,
    /// Whether that module runs; only set with `module`.
    pub enabled: Option<bool>,
    /// What its options' groups are called, in order.
    pub headings: Vec<Heading>,
    pub fields: Vec<Field>,
}

impl Section {
    /// A module's page whose module doesn't run.
    pub fn off(&self) -> bool {
        self.module.is_some() && self.enabled == Some(false)
    }
}

/// The heading over a group of options (`mochi_core::options::Heading`).
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Heading {
    pub title: String,
    pub help: String,
    /// The page with more options like these.
    pub more: Option<String>,
}

/// What another option must be for one to apply
/// (`mochi_core::options::When`).
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct When {
    pub path: String,
    /// Any of these; `"*"` is anything but an empty value.
    pub any: Vec<Value>,
}

/// One option (`mochi_core::options::Field`), with the value the panel
/// shows and whether it was changed here.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Field {
    /// `config.module.osd.timeout_ms`.
    pub path: String,
    pub title: String,
    pub description: String,
    /// The heading it sits under.
    pub group: String,
    /// Folded at the bottom of its page.
    pub advanced: bool,
    /// Other words a search finds it by.
    pub find: String,
    /// What must be so for it to apply.
    pub when: Vec<When>,
    /// bool, int, float, text, color, font, choice, list, map or table.
    pub kind: String,
    pub choices: Vec<FieldChoice>,
    /// The swatches of colors of one's own, when they make another look than
    /// the theme picked.
    pub own_look: Vec<String>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    /// What a list holds.
    pub items: Option<String>,
    /// Where its values come from, like `app` or `timezone`.
    pub source: Option<String>,
    /// The files a `file` source's chooser shows.
    pub filter: Option<String>,
    /// Ready-made values for a command.
    pub suggestions: Vec<Value>,
    /// `time` for `HH:MM`.
    pub format: Option<String>,
    /// A map's options for one entry.
    pub entry: Vec<Field>,
    /// Where a map's names come from, like `output`.
    pub keys: Option<String>,
    /// What an entry is set to when it's taken out.
    pub remove: Option<Value>,
    pub optional: bool,
    pub default: Value,
    pub value: Value,
    /// What the files say, without the changes.
    pub saved: Value,
    /// Changed or tried here, over what the files say.
    pub changed: bool,
    pub previewed: bool,
}

/// One of a choice field's values (`mochi_core::options::Choice`).
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct FieldChoice {
    pub value: String,
    pub label: String,
    pub description: String,
    pub colors: Vec<String>,
}

/// A module on the Modules page.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct ModuleEntry {
    pub id: String,
    pub title: String,
    pub description: String,
    pub icon: String,
    pub plugin: bool,
    pub bubbles: Value,
    pub enabled: bool,
}

/// `{path, message}`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Problem {
    pub path: String,
    pub message: String,
}

/// `{path, text}`: a section as TOML.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Sent {
    pub path: String,
    pub text: String,
}

// The panel's menus.

/// Which menu the panel draws: QML's `popupKind`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PopupKind {
    /// The owner's `choices()`, with a search when `searchable`.
    Choice,
    /// The ZonePicker.
    Zones,
    /// The installed fonts, each drawn in itself.
    Font,
    /// ColorPopover.
    Color,
}

impl PopupKind {
    /// From QML's strings: "choice", "zones", "font", "color".
    pub fn parse(kind: &str) -> Option<Self> {
        match kind {
            "choice" => Some(Self::Choice),
            "zones" => Some(Self::Zones),
            "font" => Some(Self::Font),
            "color" => Some(Self::Color),
            _ => None,
        }
    }
}

/// One entry of a choice menu, as `choices()` returns them.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct MenuChoice {
    pub value: String,
    pub label: String,
    /// A second line under the label.
    pub detail: String,
    /// A symbol before it.
    pub icon: String,
    /// Swatches, overlapping a little, like a preset's colors.
    pub colors: Vec<String>,
}

impl MenuChoice {
    pub fn new(value: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
            ..Self::default()
        }
    }
}

/// What a row that opened a menu answers, QML's `popupOwner`. Option.qml
/// and Bubbles.qml's pill picker implement it; the defaults are what a
/// missing property read as in QML.
pub(crate) trait PopupOwner {
    /// The menu's entries.
    fn choices(&self, _cx: &App) -> Vec<MenuChoice> {
        Vec::new()
    }

    /// The menu closed: whoever opened it gets the keyboard back.
    fn closed(&self, _window: &mut Window, _cx: &mut App) {}

    /// Whether `value` is checked in the menu.
    fn is_picked(&self, _value: &str, _cx: &App) -> bool {
        false
    }

    /// A menu entry was clicked, or Enter took the first.
    fn pick(&self, _value: &str, _window: &mut Window, _cx: &mut App) {}

    /// A list picks several: the menu stays open after a pick.
    fn multiple(&self, _cx: &App) -> bool {
        false
    }

    /// The menu has a search field.
    fn searchable(&self, _cx: &App) -> bool {
        false
    }

    /// Something not in the menu may be typed: "Use 'typed'" comes last.
    fn custom(&self, _cx: &App) -> bool {
        false
    }

    /// The menu narrows to what's typed; a place search asks Open-Meteo
    /// instead.
    fn filtered(&self, _cx: &App) -> bool {
        true
    }

    /// The search changed, for a search that asks someone.
    fn searched(&self, _text: &str, _window: &mut Window, _cx: &mut App) {}

    /// The option's value, for the zone, font and color menus.
    fn value(&self, _cx: &App) -> Value {
        Value::Null
    }

    /// Sends a value at once: a font picked.
    fn send_now(&self, _value: Value, _window: &mut Window, _cx: &mut App) {}

    /// Sends a value that moves, like a color being dragged.
    fn send_soon(&self, _value: Value, _window: &mut Window, _cx: &mut App) {}
}

/// A row asks the panel for a menu under `anchor`, in window coordinates.
#[derive(Clone)]
pub(crate) struct Popup {
    pub kind: PopupKind,
    pub owner: Rc<dyn PopupOwner>,
    pub anchor: Bounds<Pixels>,
}

impl std::fmt::Debug for Popup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Popup")
            .field("kind", &self.kind)
            .field("anchor", &self.anchor)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use serde_json::json;

    use super::*;

    /// A trimmed state in the shape `crates/mochid/src/settings.rs` sends.
    pub(crate) fn state() -> Value {
        json!({
            "categories": [
                { "id": "basics", "title": "Basics", "icon": "home", "sections": ["basics"] },
                { "id": "appearance", "title": "Appearance", "icon": "palette",
                  "sections": ["themes"] },
                { "id": "shell", "title": "Island and bubbles", "icon": "crop_16_9",
                  "sections": ["osd", "bubbles"] },
                { "id": "time", "title": "Time and weather", "icon": "schedule",
                  "sections": ["weather"] },
                { "id": "mochi", "title": "About Mochi", "icon": "info",
                  "sections": ["about", "modules"] },
                { "id": "plugins", "title": "Discover", "group": "Plugins",
                  "icon": "storefront", "sections": ["bento"] },
                { "id": "plugin-pomodoro", "title": "Pomodoro", "group": "Plugins",
                  "icon": "timer", "sections": ["pomodoro"] }
            ],
            "sections": [
                {
                    "id": "basics", "path": "", "title": "Basics", "description": "", "icon": "home",
                    "headings": [{ "title": "Look", "more": "themes" }],
                    "fields": [
                        { "path": "theme.colors.accent", "title": "Accent color",
                          "description": "", "group": "Look",
                          "kind": "color", "optional": false, "default": "#ff9f0a",
                          "value": "#30d158", "saved": "#ff9f0a", "changed": true, "previewed": true }
                    ]
                },
                {
                    "id": "themes", "path": "theme.colors", "title": "Theme and colors",
                    "description": "How Mochi looks.", "icon": "palette",
                    "find": "dark light",
                    "headings": [{ "title": "Theme" }, { "title": "Colors", "help": "Yours." }],
                    "fields": [
                        { "path": "theme.preset", "title": "Theme", "description": "",
                          "group": "Theme", "find": "style",
                          "kind": "choice", "optional": false, "default": "obsidian",
                          "choices": [
                              { "value": "obsidian", "label": "Obsidian", "colors": ["#000000"] },
                              { "value": "wallpaper", "label": "Wallpaper" }],
                          "value": "obsidian", "saved": "obsidian", "changed": false, "previewed": false },
                        { "path": "theme.wallpaper", "title": "Wallpaper to take colors from",
                          "description": "", "group": "Theme",
                          "when": [{ "path": "theme.preset", "any": ["wallpaper"] }],
                          "kind": "text", "source": "file", "optional": false, "default": "",
                          "value": "", "saved": "", "changed": false, "previewed": false },
                        { "path": "theme.colors.accent", "title": "Accent",
                          "description": "What is active.", "group": "Colors",
                          "kind": "color", "optional": false, "default": "#ff9f0a",
                          "value": "#30d158", "saved": "#ff9f0a", "changed": true, "previewed": true }
                    ]
                },
                {
                    "id": "osd", "path": "config.module.osd", "title": "Volume and brightness notices",
                    "description": "Shows the new level.", "icon": "tune",
                    "module": "osd", "enabled": true,
                    "headings": [{ "title": "Notices" }, { "title": "Rare" }],
                    "fields": [
                        { "path": "config.module.osd.timeout_ms", "title": "Stay on screen for",
                          "description": "How long a notice stays.", "group": "Notices",
                          "kind": "int", "min": 500.0, "max": 10000.0, "unit": "ms",
                          "optional": false, "default": 2000,
                          "value": 2500, "saved": 2000, "changed": true, "previewed": false },
                        { "path": "config.module.osd.show.volume", "title": "Volume",
                          "description": "", "group": "Notices", "kind": "bool",
                          "optional": false, "default": true,
                          "value": true, "saved": true, "changed": false, "previewed": false },
                        { "path": "config.module.osd.extra", "title": "Extra",
                          "description": "", "group": "Rare", "advanced": true, "kind": "bool",
                          "optional": false, "default": true,
                          "value": true, "saved": true, "changed": false, "previewed": false }
                    ]
                },
                {
                    "id": "bubbles", "path": "config.bubbles", "title": "Bubbles",
                    "description": "Beside the island.", "icon": "bubble_chart", "fields": []
                },
                {
                    "id": "weather", "path": "config.module.weather", "title": "Weather",
                    "description": "Forecasts.", "icon": "partly_cloudy_day",
                    "note": "Nothing to set here.",
                    "module": "weather", "enabled": false, "fields": []
                },
                {
                    "id": "bento", "path": "config.bento", "title": "Bento",
                    "description": "", "icon": "storefront", "fields": []
                },
                {
                    "id": "pomodoro", "path": "config.module.pomodoro", "title": "Pomodoro",
                    "description": "", "icon": "timer", "plugin": true,
                    "module": "pomodoro", "enabled": false, "fields": []
                },
                {
                    "id": "modules", "path": "config", "title": "Turn parts on or off",
                    "description": "What runs.", "icon": "toggle_on",
                    "fields": [
                        { "path": "config.modules", "title": "Modules", "description": "",
                          "kind": "list", "items": "text", "optional": false, "default": [],
                          "value": ["osd"], "saved": ["osd", "weather"], "changed": true,
                          "previewed": false }
                    ]
                },
                {
                    "id": "about", "path": "", "title": "About",
                    "description": "", "icon": "info", "fields": []
                },
                {
                    "id": "changes", "path": "", "title": "Your changes",
                    "description": "What you changed here.", "icon": "undo", "fields": []
                }
            ],
            "modules": [
                { "id": "osd", "title": "Volume and brightness notices", "description": "",
                  "icon": "tune", "plugin": false, "bubbles": [], "enabled": true },
                { "id": "weather", "title": "Weather", "description": "Forecasts.",
                  "icon": "partly_cloudy_day", "plugin": false, "bubbles": [], "enabled": false },
                { "id": "pomodoro", "title": "Pomodoro", "description": "",
                  "icon": "timer", "plugin": true, "bubbles": [], "enabled": false }
            ],
            "placements": {},
            "moved": ["osd"],
            "ignored": null,
            "enabled": ["osd"],
            "changes": true,
            "previewing": true,
            "fixed_modules": false,
            "actions": {},
            "error": { "path": "config.module.osd.timeout_ms", "message": "too long" },
            "editor": null,
            "bento": {},
            "about": null,
            "about_reading": false,
            "timezones": [],
            "choosing": null
        })
    }

    #[test]
    fn the_state_parses() {
        let settings: Settings = payload(&state());
        assert_eq!(settings.categories.len(), 7);
        assert_eq!(settings.categories[2].place(), "Island and bubbles");
        assert_eq!(settings.categories[6].place(), "Plugins");
        assert_eq!(settings.categories[2].sections, ["osd", "bubbles"]);
        assert_eq!(settings.sections.len(), 10);
        assert_eq!(settings.enabled, ["osd"]);
        assert!(settings.changes && settings.previewing && !settings.fixed_modules);
        assert_eq!(settings.moved, ["osd"]);
        assert_eq!(settings.ignored, None);
        let osd = settings.section("osd").expect("osd");
        assert_eq!(osd.module.as_deref(), Some("osd"));
        assert_eq!(osd.headings[1].title, "Rare");
        assert!(!osd.off() && osd.fields[2].advanced);
        assert!(settings.section("weather").expect("weather").off());
        let basics = settings.section("basics").expect("basics");
        assert_eq!(basics.headings[0].more.as_deref(), Some("themes"));
        let timeout = settings
            .field("config.module.osd.timeout_ms")
            .expect("timeout");
        assert_eq!(
            (timeout.min, timeout.group.as_str()),
            (Some(500.), "Notices")
        );
        assert!(timeout.changed);
        assert_eq!(timeout.value, json!(2500));
        let wallpaper = settings.field("theme.wallpaper").expect("wallpaper");
        assert_eq!(wallpaper.when[0].any, [json!("wallpaper")]);
        let preset = settings.field("theme.preset").expect("preset");
        assert_eq!(preset.choices[0].colors, ["#000000"]);
        assert_eq!(
            settings.error_for("config.module.osd.timeout_ms"),
            "too long"
        );
        assert_eq!(settings.error_for("theme.preset"), "");
        assert!(settings.modules[2].plugin);
        assert_eq!(settings.editor, None);
    }

    /// `settings text` leaves `{path, text}` in `editor`.
    #[test]
    fn the_editor_text_parses() {
        let mut state = state();
        state["editor"] = json!({ "path": "config.module.osd", "text": "timeout_ms = 2500\n" });
        let settings: Settings = payload(&state);
        assert_eq!(
            settings.editor,
            Some(Sent {
                path: "config.module.osd".into(),
                text: "timeout_ms = 2500\n".into()
            })
        );
    }

    #[test]
    fn popup_kinds_parse_from_qml_strings() {
        assert_eq!(PopupKind::parse("choice"), Some(PopupKind::Choice));
        assert_eq!(PopupKind::parse("zones"), Some(PopupKind::Zones));
        assert_eq!(PopupKind::parse("font"), Some(PopupKind::Font));
        assert_eq!(PopupKind::parse("color"), Some(PopupKind::Color));
        assert_eq!(PopupKind::parse(""), None);
    }
}
