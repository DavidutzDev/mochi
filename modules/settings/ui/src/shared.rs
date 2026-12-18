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
    pub sections: Vec<Section>,
    /// The ids of the modules that run.
    pub enabled: Vec<String>,
    /// Every module there is, for the Modules page.
    pub modules: Vec<ModuleEntry>,
    /// What the last change got wrong, by option path.
    pub error: Option<Problem>,
    /// What `settings text <path>` printed, for the TOML editor.
    pub editor: Option<Sent>,
    /// Something was changed in the panel: "Undo all changes" shows.
    pub changes: bool,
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

    /// Every option by path, nested groups included.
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
    /// appearance, shell, modules, plugins, bento or about.
    pub group: String,
    pub icon: String,
    /// The module it sets, for module and plugin pages.
    pub module: Option<String>,
    /// Whether that module runs; only set with `module`.
    pub enabled: Option<bool>,
    pub fields: Vec<Field>,
}

impl Section {
    /// A module's page whose module doesn't run.
    pub fn off(&self) -> bool {
        self.module.is_some() && self.enabled == Some(false)
    }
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
    /// group, bool, int, float, text, color, font, choice, list, map or
    /// table.
    pub kind: String,
    pub choices: Vec<FieldChoice>,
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

impl Field {
    pub fn group(&self) -> bool {
        self.kind == "group"
    }

    /// Changed in the panel: the row has a dot and a reset button.
    pub fn modified(&self) -> bool {
        !self.group() && self.changed
    }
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

/// `settings set <path> <json>`, as every row sends a value.
#[allow(dead_code)] // for Option.qml (U16)
pub(crate) fn set(path: &str, value: &Value, cx: &App) {
    cx.daemon()
        .command("settings", "set", [path.to_owned(), value.to_string()]);
}

// The panel's menus.

/// Which menu the panel draws: QML's `popupKind`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)] // for the rows that ask for a menu: Option.qml (U16), Bubbles.qml (U17)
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
    #[allow(dead_code)] // for the rows that ask for a menu: Option.qml (U16), Bubbles.qml (U17)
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

    /// Something not in the menu may be typed: "Use “typed”" comes first.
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

/// How a row reaches the panel: QML's `onPopup` and `onPopupFrom`.
pub(crate) type OnPopup = Rc<dyn Fn(Popup, &mut Window, &mut App)>;

/// What an Option row says besides a menu: QML's `onEditToml`.
pub(crate) type OnEditToml = Rc<dyn Fn(&mut Window, &mut App)>;

#[cfg(test)]
pub(crate) mod tests {
    use serde_json::json;

    use super::*;

    /// A trimmed state in the shape `crates/mochid/src/settings.rs` sends.
    pub(crate) fn state() -> Value {
        json!({
            "sections": [
                {
                    "id": "themes", "path": "theme", "title": "Themes",
                    "description": "", "group": "appearance", "icon": "palette",
                    "fields": [
                        { "path": "theme.preset", "title": "Preset", "description": "A theme",
                          "kind": "choice", "optional": false, "default": "obsidian",
                          "choices": [{ "value": "obsidian", "label": "Obsidian", "colors": ["#000000"] }],
                          "value": "obsidian", "saved": "obsidian", "changed": false, "previewed": false },
                        { "path": "theme.colors.accent", "title": "Accent", "description": "",
                          "kind": "color", "optional": false, "default": "#ff9f0a",
                          "value": "#30d158", "saved": "#ff9f0a", "changed": true, "previewed": true }
                    ]
                },
                {
                    "id": "modules", "path": "config", "title": "Modules",
                    "description": "What runs.", "group": "shell", "icon": "extension",
                    "fields": [
                        { "path": "config.modules", "title": "Modules", "description": "",
                          "kind": "list", "items": "text", "optional": false, "default": [],
                          "value": ["osd"], "saved": ["osd"], "changed": true, "previewed": false }
                    ]
                },
                {
                    "id": "osd", "path": "config.module.osd", "title": "OSD",
                    "description": "Shows volume.", "group": "modules", "icon": "tune",
                    "module": "osd", "enabled": true,
                    "fields": [
                        { "path": "config.module.osd.timeout_ms", "title": "Timeout (ms)",
                          "description": "How long a notice stays.", "kind": "int", "min": 500.0,
                          "max": 10000.0, "optional": false, "default": 2000,
                          "value": 2500, "saved": 2000, "changed": true, "previewed": false },
                        { "path": "config.module.osd.show", "title": "Show", "description": "",
                          "kind": "group", "optional": false, "default": null,
                          "value": null, "saved": null, "changed": false, "previewed": false },
                        { "path": "config.module.osd.show.volume", "title": "Volume",
                          "description": "Each kind of notice can be turned off.", "kind": "bool",
                          "optional": false, "default": true,
                          "value": true, "saved": true, "changed": false, "previewed": false }
                    ]
                },
                {
                    "id": "weather", "path": "config.module.weather", "title": "Weather",
                    "description": "Forecasts.", "group": "modules", "icon": "partly_cloudy_day",
                    "module": "weather", "enabled": false, "fields": []
                },
                {
                    "id": "bento", "path": "config.bento", "title": "Bento",
                    "description": "", "group": "bento", "icon": "storefront", "fields": []
                },
                {
                    "id": "about", "path": "", "title": "About",
                    "description": "", "group": "about", "icon": "info", "fields": []
                }
            ],
            "modules": [
                { "id": "osd", "title": "OSD", "icon": "tune", "plugin": false, "bubbles": [], "enabled": true },
                { "id": "pomodoro", "title": "Pomodoro", "icon": "timer", "plugin": true, "bubbles": [], "enabled": false }
            ],
            "placements": {},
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
        assert_eq!(settings.sections.len(), 6);
        assert_eq!(settings.enabled, ["osd"]);
        assert!(settings.changes && settings.previewing && !settings.fixed_modules);
        let osd = settings.section("osd").expect("osd");
        assert_eq!(osd.module.as_deref(), Some("osd"));
        assert!(!osd.off());
        assert!(settings.section("weather").expect("weather").off());
        let timeout = settings
            .field("config.module.osd.timeout_ms")
            .expect("timeout");
        assert_eq!(timeout.min, Some(500.));
        assert!(timeout.modified());
        assert_eq!(timeout.value, json!(2500));
        assert!(
            !settings
                .field("config.module.osd.show")
                .expect("group")
                .modified()
        );
        let preset = settings.field("theme.preset").expect("preset");
        assert_eq!(preset.choices[0].colors, ["#000000"]);
        assert_eq!(
            settings.error_for("config.module.osd.timeout_ms"),
            "too long"
        );
        assert_eq!(settings.error_for("theme.preset"), "");
        assert!(settings.modules[1].plugin);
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
