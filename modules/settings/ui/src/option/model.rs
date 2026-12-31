//! What `Option.qml` works out from its field and value, without drawing:
//! the menus' choices, which one is picked, what a pick sends, a command's
//! parts, a map's entries. Plain functions over JSON so the tests can feed
//! them the fields the settings module publishes.

use mochi_ui_kit::Value;
use serde_json::{Map, json};

use super::units;

/// The entry of a menu of ready-made values that lets someone write one.
pub(crate) const OWN: &str = "\u{1}own";

/// One value a menu offers, as `valuesFor` builds them:
/// `{value, label, detail, icon, colors}`.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Choice {
    pub value: String,
    pub label: String,
    pub detail: String,
    pub icon: String,
    /// A theme preset's swatches.
    pub colors: Vec<String>,
}

impl Choice {
    pub fn new(value: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
            ..Self::default()
        }
    }

    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = detail.into();
        self
    }

    pub fn icon(mut self, icon: impl Into<String>) -> Self {
        self.icon = icon.into();
        self
    }
}

/// Something one module offers another, like a control center card.
#[derive(Clone, Debug, Default)]
pub(crate) struct Offer {
    pub module: String,
    pub id: String,
    pub title: String,
    pub icon: String,
}

/// An installed app, from its desktop entry.
#[derive(Clone, Debug, Default)]
pub(crate) struct AppEntry {
    /// The id without `.desktop`.
    pub id: String,
    pub name: String,
    pub icon: String,
}

/// What the menus read besides the field: the daemon's states, what modules
/// offer, the outputs and the installed apps.
pub(crate) trait Known {
    fn state(&self, module: &str) -> Option<&Value>;
    fn offered(&self, target: &str, kind: &str) -> Vec<Offer>;
    /// The real outputs' names, with their model when known.
    fn screens(&self) -> Vec<(String, String)>;
    fn apps(&self) -> Vec<AppEntry>;
}

/// The control a field's kind calls for: `Option.qml`'s `sourceComponent`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Control {
    Toggle,
    Segments,
    Dropdown,
    /// Theme presets as cards in their colors.
    Themes,
    /// A few choices drawn small, like the island's shapes.
    Pictures,
    Slider,
    Number,
    Color,
    Font,
    /// A module's action, picked by name or part by part.
    Command,
    List,
    /// A list of a few known values, each on or off.
    Chips,
    Time,
    /// Ready-made values, or one of your own: a text, or a program with
    /// its arguments.
    Preset,
    File,
    Pick,
    Text,
    Table,
    /// A map draws its entries instead.
    None,
}

/// What a pick from a menu does.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Picked {
    /// `sendNow(value)`.
    Send(Value),
    /// `addKey(name)`.
    AddKey(String),
    /// A value of one's own, to write.
    Own,
}

/// The longest label side by side choices take, and all of them together.
const SEGMENT_LETTERS: usize = 14;
const SEGMENTS_LETTERS: usize = 36;

/// Sources whose menus hold every value there is: nothing else is typed.
const CLOSED: [&str; 8] = [
    "module",
    "control-center-card",
    "control-center-page",
    "control-center-icon",
    "settings-section",
    "power-profile",
    "duration",
    "place",
];

/// `String(value)` as JavaScript writes it.
pub(crate) fn js_string(value: &Value) -> String {
    match value {
        Value::Null => "null".into(),
        Value::String(text) => text.clone(),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(number) => match number.as_f64() {
            Some(float) if number.is_f64() => js_float(float),
            _ => number.to_string(),
        },
        Value::Array(items) => items
            .iter()
            .map(|item| match item {
                Value::Null => String::new(),
                other => js_string(other),
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".into(),
    }
}

fn js_float(float: f64) -> String {
    if float.fract() == 0. && float.abs() < 1e21 {
        format!("{}", float as i64)
    } else {
        format!("{float}")
    }
}

/// A JavaScript number as JSON: whole numbers without `.0`, as
/// `JSON.stringify` writes them. Not finite is `null`.
pub(crate) fn js_number(number: f64) -> Value {
    if !number.is_finite() {
        return Value::Null;
    }
    if number.fract() == 0. && number.abs() < 9_007_199_254_740_992. {
        return json!(number as i64);
    }
    json!(number)
}

/// `Number(text)` for what a person types: empty is 0, anything else not a
/// number is `None`.
pub(crate) fn js_parse_number(text: &str) -> Option<f64> {
    let text = text.trim();
    if text.is_empty() {
        return Some(0.);
    }
    let lower = text.to_ascii_lowercase();
    // JavaScript knows "Infinity" but not Rust's "inf" or "nan".
    if lower.contains("inf") || lower.contains("nan") {
        return None;
    }
    text.parse::<f64>().ok().filter(|number| number.is_finite())
}

/// `JSON.stringify`.
pub(crate) fn stringify(value: &Value) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "null".into())
}

/// "focus" reads "Focus", "center-left" "Center left", "" "Auto".
pub(crate) fn label(value: &str) -> String {
    if value.is_empty() {
        return "Auto".into();
    }
    let words = value.replace(['-', '_'], " ");
    let mut chars = words.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// Two digits, as `pad` writes hours and minutes.
pub(crate) fn pad(number: u32) -> String {
    format!("{number:02}")
}

fn text(value: &Value, key: &str) -> String {
    match value.get(key) {
        None | Some(Value::Null) => String::new(),
        Some(other) => js_string(other),
    }
}

fn items<'a>(value: Option<&'a Value>, key: &str) -> &'a [Value] {
    value
        .and_then(|value| value.get(key))
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

/// Whether a value is unset: QML's `value ?? ...` takes the default for
/// `null` and `undefined` alike.
pub(crate) fn unset(value: &Value) -> bool {
    value.is_null()
}

/// The values `source` offers now. `valuesFor` in `Option.qml`.
pub(crate) fn values_for(source: &str, known: &dyn Known) -> Vec<Choice> {
    let named = |names: Vec<String>, detail: &str| -> Vec<Choice> {
        names
            .into_iter()
            .map(|name| Choice::new(name.clone(), name).detail(detail))
            .collect()
    };
    let state = |module: &str| known.state(module);
    match source {
        "duration" => [
            "1m", "2m", "3m", "5m", "10m", "15m", "20m", "25m", "30m", "45m", "1h", "1h 30m", "2h",
            "3h",
        ]
        .iter()
        .map(|length| Choice::new(*length, duration_label(length)))
        .collect(),
        "place" => items(state("weather"), "places")
            .iter()
            .map(choice_from)
            .collect(),
        "launcher-provider" => [
            ("apps", "Apps"),
            ("calculator", "Calculator"),
            ("commands", "Commands"),
            ("files", "Files"),
        ]
        .iter()
        .map(|(value, name)| Choice::new(*value, *name))
        .chain(
            known
                .offered("launcher", "provider")
                .into_iter()
                .map(|offer| Choice::new(offer.id, offer.title).detail(label(&offer.module))),
        )
        .collect(),
        "output" => known
            .screens()
            .into_iter()
            .filter(|(name, _)| !name.starts_with("MOCHI-"))
            .map(|(name, model)| Choice::new(name.clone(), name).detail(model))
            .collect(),
        // The user's own first, as in the navbar.
        "control-center-page" => items(state("control-center"), "boards")
            .iter()
            .map(|board| {
                let name = text(board, "name");
                Choice::new(format!("board/{name}"), name)
                    .detail("Your page")
                    .icon(text(board, "icon"))
            })
            .chain(
                known
                    .offered("control-center", "page")
                    .into_iter()
                    .map(|page| {
                        let value = format!("{}/{}", page.module, page.id);
                        Choice::new(value.clone(), page.title)
                            .detail(value)
                            .icon(page.icon)
                    }),
            )
            .collect(),
        "control-center-icon" => items(state("control-center"), "icons")
            .iter()
            .map(choice_from)
            .collect(),
        "audio-output" | "audio-input" => {
            let key = if source == "audio-output" {
                "outputs"
            } else {
                "inputs"
            };
            items(state("audio"), key)
                .iter()
                .map(|device| {
                    Choice::new(text(device, "name"), text(device, "description"))
                        .detail(text(device, "name"))
                })
                .collect()
        }
        "audio-app" => named(
            items(state("audio"), "apps")
                .iter()
                .map(|app| text(app, "name"))
                .collect(),
            "Playing now",
        ),
        "audio-target" => {
            let mut all = vec![
                Choice::new("output", "Output").detail("The output in use"),
                Choice::new("input", "Input").detail("The microphone in use"),
            ];
            all.extend(values_for("audio-output", known));
            all.extend(values_for("audio-input", known));
            all.extend(values_for("audio-app", known));
            all.extend(items(state("audio"), "recorders").iter().map(|app| {
                Choice::new(text(app, "target"), text(app, "name")).detail("Recording now")
            }));
            all
        }
        "bluetooth-device" => {
            let bluetooth = state("bluetooth");
            items(bluetooth, "paired")
                .iter()
                .chain(items(bluetooth, "found"))
                .map(|device| {
                    Choice::new(text(device, "name"), text(device, "name"))
                        .detail(text(device, "address"))
                        .icon(text(device, "icon"))
                })
                .collect()
        }
        "brightness-display" => {
            let mut all = vec![
                Choice::new("all", "All").detail("Every display"),
                Choice::new("backlight", "Backlight").detail("The laptop's screen"),
                Choice::new("external", "External").detail("Monitors over DDC/CI"),
                Choice::new("keyboard", "Keyboard").detail("The keyboard's backlight"),
            ];
            all.extend(
                items(state("brightness"), "displays")
                    .iter()
                    .filter(|display| text(display, "id") != "backlight")
                    .map(|display| {
                        Choice::new(text(display, "id"), text(display, "name"))
                            .detail(text(display, "id"))
                    }),
            );
            all
        }
        "desktop-id" => values_for("app", known)
            .into_iter()
            .map(|app| Choice {
                value: format!("{}.desktop", app.value),
                ..app
            })
            .collect(),
        "power-profile" => named(
            items(state("power"), "profiles")
                .iter()
                .map(js_string)
                .collect(),
            "",
        ),
        "settings-section" => items(state("settings"), "sections")
            .iter()
            .map(|section| {
                Choice::new(text(section, "id"), text(section, "title")).icon(text(section, "icon"))
            })
            .collect(),
        "wifi-network" => {
            let network = state("network");
            items(network, "networks")
                .iter()
                .map(|wifi| {
                    let saved = wifi.get("saved").and_then(Value::as_bool) == Some(true);
                    Choice::new(text(wifi, "ssid"), text(wifi, "ssid")).detail(if saved {
                        "Saved"
                    } else {
                        "In range"
                    })
                })
                .chain(
                    items(network, "vpns")
                        .iter()
                        .map(|vpn| Choice::new(text(vpn, "id"), text(vpn, "id")).detail("VPN")),
                )
                .collect()
        }
        "vpn" => items(state("network"), "vpns")
            .iter()
            .map(|vpn| Choice::new(text(vpn, "id"), text(vpn, "id")))
            .collect(),
        "module" => items(state("settings"), "modules")
            .iter()
            .map(|module| {
                Choice::new(text(module, "id"), text(module, "title")).icon(text(module, "icon"))
            })
            .collect(),
        "app" => {
            let mut apps: Vec<Choice> = known
                .apps()
                .into_iter()
                .map(|app| {
                    Choice::new(app.id.clone(), app.name)
                        .detail(app.id)
                        .icon(app.icon)
                })
                .collect();
            apps.sort_by_key(|app| app.label.to_lowercase());
            apps
        }
        "audio-device" => {
            let audio = state("audio");
            let mut all = vec![
                Choice::new("default_output", "Default output").detail("What the speakers play"),
                Choice::new("default_input", "Default input").detail("The microphone in use"),
            ];
            all.extend(items(audio, "outputs").iter().map(|output| {
                Choice::new(
                    format!("{}.monitor", text(output, "name")),
                    text(output, "description"),
                )
                .detail("What it plays")
            }));
            all.extend(items(audio, "inputs").iter().map(|input| {
                Choice::new(text(input, "name"), text(input, "description")).detail("Microphone")
            }));
            all
        }
        "tray-app" => items(state("tray"), "apps")
            .iter()
            .map(|app| {
                Choice::new(text(app, "id"), text(app, "title"))
                    .detail(text(app, "id"))
                    .icon(text(app, "icon"))
            })
            .collect(),
        // West to east, like "Tokyo, Asia" with "UTC+9 · Japan" under it.
        "timezone" => items(state("settings"), "timezones")
            .iter()
            .map(choice_from)
            .collect(),
        "sound-theme" => items(state("notifications"), "soundThemes")
            .iter()
            .map(choice_from)
            .collect(),
        // The ones installed here that a lock screen can use.
        "pam-service" => items(state("lock"), "services")
            .iter()
            .map(choice_from)
            .collect(),
        "player" => items(state("media"), "players")
            .iter()
            .map(|player| Choice::new(text(player, "name"), text(player, "name")))
            .collect(),
        "control-center-card" => known
            .offered("control-center", "card")
            .into_iter()
            .map(|card| {
                Choice::new(format!("{}/{}", card.module, card.id), card.title)
                    .detail(card.module)
                    .icon(card.icon)
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// A choice the daemon already wrote as `{value, label, detail, icon}`.
fn choice_from(value: &Value) -> Choice {
    if let Some(plain) = value.as_str() {
        return Choice::new(plain, plain);
    }
    let raw = text(value, "value");
    let named = text(value, "label");
    Choice {
        label: if value.get("label").is_some() {
            named
        } else {
            raw.clone()
        },
        value: raw,
        detail: text(value, "detail"),
        icon: text(value, "icon"),
        colors: Vec::new(),
    }
}

/// "5m" reads "5 min", "1h 30m" "1 h 30 min".
fn duration_label(length: &str) -> String {
    let words = length.replacen('h', " h", 1).replacen('m', " min", 1);
    words.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// One option, and the menu it has open: what `Option.qml`'s functions read.
pub(crate) struct Model<'a> {
    pub field: &'a Value,
    /// What's on the way, or the daemon's.
    pub value: &'a Value,
    pub menu: &'a str,
    pub known: &'a dyn Known,
}

impl<'a> Model<'a> {
    pub fn kind(&self) -> String {
        text(self.field, "kind")
    }

    pub fn path(&self) -> String {
        text(self.field, "path")
    }

    pub fn source(&self) -> String {
        text(self.field, "source")
    }

    pub fn optional(&self) -> bool {
        self.field.get("optional").and_then(Value::as_bool) == Some(true)
    }

    /// What its number counts, like `ms`.
    pub fn unit(&self) -> String {
        text(self.field, "unit")
    }

    /// What an empty value or a 0 means, when that's something.
    pub fn empty(&self) -> Option<String> {
        Some(text(self.field, "empty"))
            .filter(|text| !text.is_empty())
            .or_else(|| (self.source() == "command").then(|| "Does nothing".into()))
    }

    /// What shows in place of an empty value.
    pub fn empty_label(&self) -> String {
        self.empty().unwrap_or_else(|| {
            if self.optional() || self.default() == &json!("") {
                "Automatic".into()
            } else {
                "None".into()
            }
        })
    }

    /// "auto" is what this one says for nothing: Mochi finds it.
    pub fn automatic(&self) -> bool {
        self.default() == &json!("auto") && self.empty().is_some()
    }

    /// Nothing is set: no text, no items.
    fn blank(&self, value: &Value) -> bool {
        match value {
            Value::Null => true,
            Value::String(text) if text == "auto" => self.automatic(),
            Value::String(text) => text.is_empty(),
            Value::Array(items) => items.is_empty(),
            _ => false,
        }
    }

    /// A number with its unit, "Never" for a 0 that means so, and nothing
    /// for one that isn't set.
    pub fn number_text(&self, value: &Value) -> String {
        match (value.as_f64(), self.empty()) {
            (None, _) => String::new(),
            (Some(0.), Some(empty)) => empty,
            (Some(number), _) => units::shown(number, &self.unit()),
        }
    }

    /// A value in a few words, for the list of changes.
    pub fn said(&self, value: &Value) -> String {
        if self.blank(value) {
            return self.empty_label();
        }
        match value {
            Value::Bool(true) => "On".into(),
            Value::Bool(false) => "Off".into(),
            Value::Number(_) => self.number_text(value),
            Value::Object(map) if map.len() == 1 => "1 entry".into(),
            Value::Object(map) => format!("{} entries", map.len()),
            _ => {
                let want = stringify(value);
                if let Some(ready) = self
                    .choices_for("suggest")
                    .into_iter()
                    .find(|choice| choice.value == want)
                {
                    return ready.label;
                }
                match value {
                    Value::Array(parts) if self.command_like() => {
                        let words: Vec<String> = parts.iter().map(js_string).collect();
                        units::line(words.iter().map(String::as_str))
                    }
                    Value::Array(items) => items
                        .iter()
                        .map(|item| self.label_for(item))
                        .collect::<Vec<_>>()
                        .join(", "),
                    other => self.label_for(other),
                }
            }
        }
    }

    /// Its words are one command, not a list of things.
    fn command_like(&self) -> bool {
        self.source() == "command" || (self.kind() == "list" && !self.suggestions().is_empty())
    }

    /// The value matches none of the ready-made ones, nor an empty one that
    /// means something: someone wrote it.
    pub fn own_value(&self) -> bool {
        if self.blank(self.value) {
            return false;
        }
        let want = stringify(self.value);
        !self
            .choices_for("suggest")
            .iter()
            .any(|choice| choice.value == want)
    }

    /// The value as one line to edit.
    pub fn own_text(&self) -> String {
        match self.value {
            Value::Array(parts) => {
                let words: Vec<String> = parts.iter().map(js_string).collect();
                units::line(words.iter().map(String::as_str))
            }
            Value::String(text) => text.clone(),
            _ => String::new(),
        }
    }

    /// The value for a line someone wrote.
    pub fn own_written(&self, line: &str) -> Value {
        if self.kind() == "list" {
            json!(units::words(line))
        } else {
            json!(line.trim())
        }
    }

    pub fn default(&self) -> &Value {
        self.field.get("default").unwrap_or(&Value::Null)
    }

    pub fn suggestions(&self) -> &[Value] {
        items(Some(self.field), "suggestions")
    }

    fn field_choices(&self) -> &[Value] {
        items(Some(self.field), "choices")
    }

    pub fn number(&self, key: &str) -> Option<f64> {
        self.field.get(key).and_then(Value::as_f64)
    }

    pub fn ranged(&self) -> bool {
        self.number("min").is_some() && self.number("max").is_some()
    }

    /// Picked from a menu rather than typed.
    pub fn picks(&self) -> bool {
        !self.source().is_empty() || (self.kind() == "list" && !self.field_choices().is_empty())
    }

    pub fn multiple(&self) -> bool {
        self.menu == "value" && self.kind() == "list"
    }

    /// The source of the menu open now: the field's, or a command's
    /// argument's.
    pub fn menu_source(&self) -> String {
        if self.menu == "value" {
            return self.source();
        }
        match self.menu.strip_prefix("arg:") {
            Some(index) => index
                .parse::<usize>()
                .ok()
                .and_then(|index| self.arg_at(index))
                .map(|arg| text(arg, "source"))
                .unwrap_or_default(),
            None => String::new(),
        }
    }

    pub fn searchable(&self) -> bool {
        !self.menu_source().is_empty() || self.choices().len() > 8
    }

    /// Something not in the menu may be typed too: names that change.
    pub fn custom(&self) -> bool {
        let source = self.menu_source();
        !source.is_empty() && !CLOSED.contains(&source.as_str())
    }

    /// The menu narrows to what's typed in its search; a place search asks
    /// Open-Meteo instead.
    pub fn filtered(&self) -> bool {
        self.menu_source() != "place"
    }

    pub fn map(&self) -> bool {
        self.kind() == "map"
    }

    fn entry_options(&self) -> &[Value] {
        items(Some(self.field), "entry")
    }

    /// A map of plain values, like monitors' labels: one row per entry.
    pub fn plain_map(&self) -> bool {
        let entry = self.entry_options();
        self.map() && entry.len() == 1 && text(&entry[0], "path").is_empty()
    }

    fn keys_source(&self) -> String {
        text(self.field, "keys")
    }

    fn set_keys(&self) -> Vec<String> {
        self.value
            .as_object()
            .map(|map| map.keys().cloned().collect())
            .unwrap_or_default()
    }

    /// A map's entries: the ones set, and for a plain map every name its
    /// source knows, like each monitor connected.
    pub fn map_keys(&self) -> Vec<String> {
        let set = self.set_keys();
        let keys = self.keys_source();
        if !self.plain_map() || keys.is_empty() {
            return set;
        }
        let mut known: Vec<String> = values_for(&keys, self.known)
            .into_iter()
            .map(|choice| choice.value)
            .collect();
        let extra: Vec<String> = set.into_iter().filter(|key| !known.contains(key)).collect();
        known.extend(extra);
        known
    }

    pub fn key_label(&self, key: &str) -> String {
        let keys = self.keys_source();
        if keys.is_empty() {
            return key.to_owned();
        }
        values_for(&keys, self.known)
            .into_iter()
            .find(|choice| choice.value == key)
            .map_or_else(|| key.to_owned(), |choice| choice.label)
    }

    /// One entry's option as a field of its own, at its path under the map.
    pub fn entry_field(&self, key: &str, option: &Value) -> Value {
        let entry = self.value.get(key);
        let option_path = text(option, "path");
        let plain = option_path.is_empty();
        let path = self.path();
        let mut out = option.as_object().cloned().unwrap_or_else(Map::new);
        let value = if plain {
            entry.cloned()
        } else {
            entry.and_then(|entry| entry.get(&option_path)).cloned()
        }
        .filter(|value| !value.is_null())
        .or_else(|| option.get("default").filter(|v| !v.is_null()).cloned())
        .unwrap_or(Value::Null);
        out.insert(
            "path".into(),
            json!(if plain {
                format!("{path}.{key}")
            } else {
                format!("{path}.{key}.{option_path}")
            }),
        );
        if plain {
            out.insert("title".into(), json!(self.key_label(key)));
        }
        out.insert("value".into(), value);
        out.insert("changed".into(), json!(false));
        Value::Object(out)
    }

    /// An entry set to what its map writes to take it out, like an engine
    /// with no address.
    pub fn entry_off(&self, key: &str) -> bool {
        let Some(off) = self.field.get("remove").and_then(Value::as_object) else {
            return false;
        };
        let Some(entry) = self.value.get(key) else {
            return false;
        };
        if !entry.is_object() && !entry.is_null() {
            return false;
        }
        off.iter().all(|(name, want)| entry.get(name) == Some(want))
    }

    /// `HH:MM` split for the time picker's two menus.
    pub fn time(&self) -> [String; 2] {
        let whole = if !unset(self.value) {
            js_string(self.value)
        } else if !unset(self.default()) {
            js_string(self.default())
        } else {
            "00:00".into()
        };
        let mut parts = whole.split(':');
        let hour = parts.next().unwrap_or("00").to_owned();
        let minute = parts.next().unwrap_or("00").to_owned();
        [hour, minute]
    }

    fn command_part(&self, index: usize) -> String {
        if self.source() != "command" {
            return String::new();
        }
        match self.value.get(index) {
            None | Some(Value::Null) => String::new(),
            Some(part) => js_string(part),
        }
    }

    pub fn command_module(&self) -> String {
        self.command_part(0)
    }

    pub fn command_action(&self) -> String {
        self.command_part(1)
    }

    fn module_actions(&self, module: &str) -> &'a [Value] {
        self.known
            .state("settings")
            .and_then(|settings| settings.get("actions"))
            .and_then(|actions| actions.get(module))
            .and_then(Value::as_array)
            .map_or(&[], Vec::as_slice)
    }

    pub fn command_args(&self) -> &'a [Value] {
        if self.source() != "command" {
            return &[];
        }
        let action = self.command_action();
        self.module_actions(&self.command_module())
            .iter()
            .find(|spec| text(spec, "name") == action)
            .map_or(&[], |spec| items(Some(spec), "args"))
    }

    pub fn arg_at(&self, index: usize) -> Option<&'a Value> {
        self.command_args().get(index)
    }

    /// What a command's argument is set to, "" when it isn't.
    pub fn arg_value(&self, index: usize) -> String {
        match self.value.get(2 + index) {
            None | Some(Value::Null) => String::new(),
            Some(part) => js_string(part),
        }
    }

    /// The command with one argument set, keeping the ones before it and
    /// dropping empty ones at the end, which are optional.
    pub fn with_arg(&self, index: usize, text: &str) -> Value {
        let mut parts: Vec<Value> = self.value.as_array().cloned().unwrap_or_default();
        while parts.len() < 2 + index + 1 {
            parts.push(json!(""));
        }
        parts[2 + index] = json!(text);
        while parts.len() > 2 && parts.last() == Some(&json!("")) {
            parts.pop();
        }
        Value::Array(parts)
    }

    /// What a value reads as: its label in the menu, or itself.
    pub fn label_for(&self, value: &Value) -> String {
        let shown = match value.as_f64() {
            Some(number) => units::shown(number, &self.unit()),
            None => js_string(value),
        };
        let all = if self.source().is_empty() {
            self.choices()
        } else {
            values_for(&self.source(), self.known)
        };
        all.into_iter()
            .find(|choice| choice.value == shown)
            .map_or(shown, |choice| choice.label)
    }

    pub fn choices(&self) -> Vec<Choice> {
        self.choices_for(self.menu)
    }

    /// The values of the menu `menu` names.
    pub fn choices_for(&self, menu: &str) -> Vec<Choice> {
        match menu {
            "module" => {
                let titles = values_for("module", self.known);
                let actions = self
                    .known
                    .state("settings")
                    .and_then(|settings| settings.get("actions"))
                    .and_then(Value::as_object);
                let mut modules: Vec<&String> = actions
                    .map(|actions| {
                        actions
                            .iter()
                            .filter(|(_, list)| list.as_array().is_some_and(|l| !l.is_empty()))
                            .map(|(module, _)| module)
                            .collect()
                    })
                    .unwrap_or_default();
                modules.sort();
                return modules
                    .into_iter()
                    .map(|module| {
                        titles
                            .iter()
                            .find(|choice| choice.value == *module)
                            .cloned()
                            .unwrap_or_else(|| Choice::new(module.clone(), label(module)))
                    })
                    .collect();
            }
            "action" => {
                return self
                    .module_actions(&self.command_module())
                    .iter()
                    .map(|action| {
                        let help = text(action, "help");
                        let detail = if help.is_empty() {
                            text(action, "description")
                        } else {
                            help
                        };
                        Choice::new(text(action, "name"), text(action, "name")).detail(detail)
                    })
                    .collect();
            }
            "suggest" => {
                // The empty value first, where it means something.
                let empty = self.empty().map(|label| {
                    let value = if self.kind() == "list" {
                        json!([])
                    } else {
                        json!("")
                    };
                    Choice::new(stringify(&value), label)
                });
                let ready = self
                    .suggestions()
                    .iter()
                    .map(|suggestion| match suggestion {
                        Value::Array(parts) => Choice::new(
                            stringify(suggestion),
                            parts.iter().map(js_string).collect::<Vec<_>>().join(" "),
                        ),
                        Value::Object(_) => {
                            let value = suggestion.get("value").cloned().unwrap_or(Value::Null);
                            let named = suggestion
                                .get("label")
                                .filter(|v| !v.is_null())
                                .map(js_string);
                            Choice::new(
                                stringify(&value),
                                named.unwrap_or_else(|| js_string(&value)),
                            )
                            .detail(match &value {
                                Value::String(text) => text.clone(),
                                // A program, as one would write it.
                                Value::Array(parts) if self.source() != "command" => {
                                    parts.iter().map(js_string).collect::<Vec<_>>().join(" ")
                                }
                                _ => String::new(),
                            })
                        }
                        other => Choice::new(stringify(other), js_string(other)),
                    });
                let own = if self.source() == "command" {
                    Choice::new(OWN, "Another action…").icon("tune")
                } else {
                    Choice::new(OWN, "Write your own…").icon("edit")
                };
                return empty.into_iter().chain(ready).chain([own]).collect();
            }
            "key" => {
                return values_for(&self.keys_source(), self.known)
                    .into_iter()
                    .filter(|choice| self.value.get(&choice.value).is_none())
                    .collect();
            }
            "hour" => {
                return (0..24)
                    .map(|hour| Choice::new(pad(hour), pad(hour)))
                    .collect();
            }
            "minute" => {
                return (0..12)
                    .map(|step| Choice::new(pad(step * 5), pad(step * 5)))
                    .collect();
            }
            _ => {}
        }
        if let Some(index) = menu.strip_prefix("arg:") {
            let arg = index.parse::<usize>().ok().and_then(|i| self.arg_at(i));
            let kind = arg.and_then(|arg| arg.get("kind"));
            let values: Vec<Choice> = if kind
                .and_then(|kind| kind.get("type"))
                .and_then(Value::as_str)
                == Some("choice")
            {
                items(kind, "values")
                    .iter()
                    .map(|word| Choice::new(js_string(word), js_string(word)))
                    .collect()
            } else {
                values_for(
                    &arg.map(|arg| text(arg, "source")).unwrap_or_default(),
                    self.known,
                )
            };
            let optional = arg
                .and_then(|arg| arg.get("optional"))
                .and_then(Value::as_bool)
                == Some(true);
            if optional {
                let mut all = vec![Choice::new("", "Leave out").detail("Its default")];
                all.extend(values);
                return all;
            }
            return values;
        }
        let source = self.source();
        if !source.is_empty() {
            return values_for(&source, self.known);
        }
        let options = self.field_choices().iter().map(|choice| {
            let value = text(choice, "value");
            let named = text(choice, "label");
            Choice {
                label: match (named.is_empty(), value.is_empty()) {
                    (false, _) => named,
                    (true, true) => self.empty_label(),
                    (true, false) => label(&value),
                },
                detail: text(choice, "description"),
                colors: items(Some(choice), "colors")
                    .iter()
                    .map(js_string)
                    .collect(),
                value,
                ..Choice::default()
            }
        });
        if self.optional() {
            std::iter::once(Choice::new("", self.empty_label()))
                .chain(options)
                .collect()
        } else {
            options.collect()
        }
    }

    pub fn is_picked(&self, choice: &str) -> bool {
        match self.menu {
            "module" => return self.command_module() == choice,
            "action" => return self.command_action() == choice,
            "suggest" => {
                let value = match self.value {
                    Value::Null if self.kind() == "list" => json!([]),
                    Value::Null => json!(""),
                    value => value.clone(),
                };
                return if choice == OWN {
                    self.own_value()
                } else {
                    stringify(&value) == choice
                };
            }
            "key" => return false,
            "hour" => return self.time()[0] == choice,
            "minute" => return self.time()[1] == choice,
            _ => {}
        }
        if let Some(index) = self.menu.strip_prefix("arg:") {
            return index
                .parse::<usize>()
                .is_ok_and(|index| self.arg_value(index) == choice);
        }
        if self.multiple() {
            return self
                .value
                .as_array()
                .is_some_and(|items| items.iter().any(|item| js_string(item) == choice));
        }
        match self.value {
            Value::Null => choice.is_empty(),
            Value::String(text) => text == choice,
            _ => false,
        }
    }

    /// A menu's choice: a list gains or loses it and the menu stays; the
    /// rest set it.
    pub fn pick(&self, choice: &str) -> Picked {
        match self.menu {
            "module" => {
                return Picked::Send(if choice == self.command_module() {
                    self.value.clone()
                } else {
                    json!([choice])
                });
            }
            "action" => return Picked::Send(json!([self.command_module(), choice])),
            "suggest" if choice == OWN => return Picked::Own,
            "suggest" => {
                return Picked::Send(serde_json::from_str(choice).unwrap_or(Value::Null));
            }
            "key" => return Picked::AddKey(choice.to_owned()),
            "hour" => return Picked::Send(json!(format!("{choice}:{}", self.time()[1]))),
            "minute" => return Picked::Send(json!(format!("{}:{choice}", self.time()[0]))),
            _ => {}
        }
        if let Some(index) = self.menu.strip_prefix("arg:") {
            let index = index.parse::<usize>().unwrap_or(0);
            return Picked::Send(self.with_arg(index, choice));
        }
        if self.multiple() {
            let mut list: Vec<Value> = self.value.as_array().cloned().unwrap_or_default();
            match list.iter().position(|item| js_string(item) == choice) {
                Some(at) => {
                    list.remove(at);
                }
                None => list.push(self.list_item(choice).unwrap_or_else(|| json!(choice))),
            }
            return Picked::Send(Value::Array(list));
        }
        Picked::Send(if choice.is_empty() {
            Value::Null
        } else {
            json!(choice)
        })
    }

    fn numeric_items(&self) -> bool {
        matches!(text(self.field, "items").as_str(), "int" | "float")
    }

    /// A list's new item from text: a number for a list of numbers, `None`
    /// when it isn't one.
    pub fn list_item(&self, text: &str) -> Option<Value> {
        if self.numeric_items() {
            units::parse(text, &self.unit(), 0.).map(js_number)
        } else {
            Some(json!(text))
        }
    }

    /// What the field that adds to a list says.
    pub fn list_hint(&self) -> String {
        if self.source() == "file" {
            "Or write its path".into()
        } else if self.numeric_items() {
            format!("Add one, like {}", units::shown(15., &self.unit()))
        } else {
            "Write one to add".into()
        }
    }

    /// A list's order counts, as the order of the control center's cards
    /// does.
    pub fn ordered(&self) -> bool {
        text(self.field, "control") == "order"
    }

    /// The control the field's kind calls for.
    pub fn control(&self) -> Control {
        match self.kind().as_str() {
            "bool" => Control::Toggle,
            "choice" => {
                let lengths: Vec<usize> = self
                    .choices_for("value")
                    .iter()
                    .map(|choice| choice.label.chars().count())
                    .collect();
                match text(self.field, "control").as_str() {
                    "themes" => Control::Themes,
                    "pictures" => Control::Pictures,
                    // Side by side when they fit next to the title.
                    _ if lengths.len() <= 4
                        && lengths.iter().all(|length| *length <= SEGMENT_LETTERS)
                        && lengths.iter().sum::<usize>() <= SEGMENTS_LETTERS =>
                    {
                        Control::Segments
                    }
                    _ => Control::Dropdown,
                }
            }
            "int" | "float" => {
                if self.ranged() && text(self.field, "control") != "number" {
                    Control::Slider
                } else {
                    Control::Number
                }
            }
            "color" => Control::Color,
            "font" => Control::Font,
            "list" => {
                if self.source() == "command" {
                    Control::Command
                } else if self.source().is_empty() && !self.field_choices().is_empty() {
                    Control::Chips
                } else if !self.suggestions().is_empty() {
                    Control::Preset
                } else {
                    Control::List
                }
            }
            "text" => {
                let source = self.source();
                if text(self.field, "format") == "time" {
                    Control::Time
                } else if !self.suggestions().is_empty() {
                    Control::Preset
                } else if source == "file" {
                    Control::File
                } else if !source.is_empty() {
                    Control::Pick
                } else {
                    Control::Text
                }
            }
            "map" => Control::None,
            _ => Control::Table,
        }
    }

    /// A slider's fraction as the value it sends: whole for an int, two
    /// decimals for a float.
    pub fn snap(&self, fraction: f32) -> Value {
        let min = self.number("min").unwrap_or(0.);
        let max = self.number("max").unwrap_or(1.);
        let whole = self.kind() == "int";
        let grain = units::grain(max - min, whole);
        let at = min + f64::from(fraction) * (max - min);
        self.number_value(((at / grain).round() * grain).clamp(min, max))
    }

    /// A number as the field takes it: whole for an int, two decimals for a
    /// float.
    fn number_value(&self, number: f64) -> Value {
        if self.kind() == "int" {
            js_number(number.round())
        } else {
            js_number((number * 100.).round() / 100.)
        }
    }

    /// A number kept in its field's range.
    fn kept(&self, number: f64) -> f64 {
        let min = self.number("min").unwrap_or(f64::NEG_INFINITY);
        let max = self.number("max").unwrap_or(f64::INFINITY);
        // A field without a range still counts something.
        let min = if min.is_infinite() && self.kind() == "int" {
            0.
        } else {
            min
        };
        number.clamp(min, max.max(min))
    }

    /// Where a number sits on the slider, 0 to 1.
    pub fn fraction(&self, value: &Value) -> f32 {
        let min = self.number("min").unwrap_or(0.);
        let max = self.number("max").unwrap_or(1.);
        let span = max - min;
        if span == 0. {
            return 0.;
        }
        let at = value.as_f64().unwrap_or(min);
        ((at - min) / span) as f32
    }

    /// A double click on the slider goes back to what the files say.
    pub fn reset_fraction(&self) -> f32 {
        let saved = self
            .field
            .get("saved")
            .filter(|v| !v.is_null())
            .or_else(|| Some(self.default()).filter(|v| !v.is_null()));
        match saved {
            Some(value) => self.fraction(value),
            None => 0.,
        }
    }

    /// A number typed in, with or without its unit, brought into the range.
    /// `None` sends nothing: it isn't one.
    pub fn typed(&self, text: &str) -> Option<Value> {
        let typed = text.trim();
        if typed.is_empty() {
            return self.optional().then_some(Value::Null);
        }
        if self
            .empty()
            .is_some_and(|empty| empty.to_lowercase() == typed.to_lowercase())
        {
            return Some(if self.optional() {
                Value::Null
            } else {
                json!(0)
            });
        }
        let now = [self.value, self.default()]
            .iter()
            .filter_map(|value| value.as_f64())
            .find(|number| *number != 0.)
            .unwrap_or(0.);
        let number = units::parse(typed, &self.unit(), now)?;
        Some(self.number_value(self.kept(number)))
    }

    /// The number one step down (`-1`) or up (`1`), kept inside the range.
    pub fn stepped(&self, direction: f64) -> Value {
        let now = self.value.as_f64().unwrap_or(0.);
        let next = if self.kind() == "float" {
            let span = self.number("max").unwrap_or(100.) - self.number("min").unwrap_or(0.);
            now + direction * if span <= 10. { 0.05 } else { 1. }
        } else {
            units::stepped(now, &self.unit(), direction)
        };
        self.number_value(self.kept(next))
    }

    /// The preset menu's button: the ready-made value's label, or that it's
    /// someone's own.
    pub fn preset_label(&self) -> String {
        if self.blank(self.value) {
            return self.empty_label();
        }
        let want = stringify(self.value);
        self.choices_for("suggest")
            .into_iter()
            .find(|choice| choice.value == want)
            .map_or_else(
                || {
                    if self.source() == "command" {
                        "Another action".into()
                    } else {
                        "Your own".into()
                    }
                },
                |choice| choice.label,
            )
    }

    /// The text a field shows and takes: nothing for "auto".
    pub fn plain_text(&self) -> String {
        match self.value {
            Value::String(text) if !self.blank(self.value) => text.clone(),
            _ => String::new(),
        }
    }

    pub fn text_written(&self, text: &str) -> Value {
        if text.trim().is_empty() && self.automatic() {
            self.default().clone()
        } else {
            json!(text)
        }
    }

    /// What a number is written like here, for one that wasn't understood.
    pub fn number_example(&self) -> String {
        match self.unit().as_str() {
            "ms" | "s" => "Write a time, like 5 s or 2 min.".into(),
            "min" | "h" => "Write a time, like 30 min or 2 h.".into(),
            _ => "Write a number.".into(),
        }
    }

    /// The choice before (`-1`) or after (`1`) the one picked, for the
    /// arrow keys. It stops at the ends.
    pub fn beside(&self, by: isize) -> Option<Value> {
        let all = self.choices_for("value");
        let current = self.value.as_str().unwrap_or_default();
        let at = all.iter().position(|choice| choice.value == current)?;
        let next = all.get(at.checked_add_signed(by)?)?;
        Some(if next.value.is_empty() {
            Value::Null
        } else {
            json!(next.value)
        })
    }

    /// The look in use when it's no theme's: colors of one's own, over the
    /// theme picked.
    pub fn own_look(&self) -> Option<Choice> {
        let colors = items(Some(self.field), "own_look");
        (!colors.is_empty()).then(|| Choice {
            label: "Yours".into(),
            colors: colors.iter().map(js_string).collect(),
            ..Choice::default()
        })
    }

    /// What the value picked does, under the title.
    pub fn choice_help(&self) -> String {
        let current = match self.value {
            Value::String(text) => text.clone(),
            _ => String::new(),
        };
        if self.own_look().is_some() {
            let theme = self.choices_for("value").into_iter();
            let theme = theme.filter(|choice| choice.value == current);
            return theme
                .map(|theme| format!("You use colors of your own, over {}'s.", theme.label))
                .collect();
        }
        self.field_choices()
            .iter()
            .find(|choice| text(choice, "value") == current)
            .map(|choice| text(choice, "description"))
            // A theme's or a plugin's may lack its full stop.
            .map(|help| match help.chars().last() {
                Some(last) if last.is_alphanumeric() => format!("{help}."),
                _ => help,
            })
            .unwrap_or_default()
    }

    /// A command argument's menu button.
    pub fn arg_label(&self, index: usize) -> String {
        let current = self.arg_value(index);
        let arg = self.arg_at(index);
        if current.is_empty() {
            let optional = arg
                .and_then(|arg| arg.get("optional"))
                .and_then(Value::as_bool)
                == Some(true);
            return if optional { "Default" } else { "Choose…" }.into();
        }
        let source = arg.map(|arg| text(arg, "source")).unwrap_or_default();
        values_for(&source, self.known)
            .into_iter()
            .find(|choice| choice.value == current)
            .map_or(current, |choice| choice.label)
    }

    /// The pick button's text, and whether it's muted.
    pub fn pick_label(&self) -> (String, bool) {
        if !unset(self.value) && self.value != &json!("") && self.value != &json!(false) {
            return (self.label_for(self.value), false);
        }
        let text = if self.empty().is_some() || self.optional() || self.default() == &json!("") {
            self.empty_label()
        } else {
            "Choose…".into()
        };
        (text, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Fake {
        states: Map<String, Value>,
        offers: Vec<(String, String, Offer)>,
        screens: Vec<(String, String)>,
        apps: Vec<AppEntry>,
    }

    impl Known for Fake {
        fn state(&self, module: &str) -> Option<&Value> {
            self.states.get(module)
        }

        fn offered(&self, target: &str, kind: &str) -> Vec<Offer> {
            self.offers
                .iter()
                .filter(|(t, k, _)| t == target && k == kind)
                .map(|(_, _, offer)| offer.clone())
                .collect()
        }

        fn screens(&self) -> Vec<(String, String)> {
            self.screens.clone()
        }

        fn apps(&self) -> Vec<AppEntry> {
            self.apps.clone()
        }
    }

    fn model<'a>(field: &'a Value, value: &'a Value, menu: &'a str, known: &'a Fake) -> Model<'a> {
        Model {
            field,
            value,
            menu,
            known,
        }
    }

    // Fields as the settings module publishes them (`mochi-core`'s
    // `options.rs`, with `value`, `saved` and `changed` added).
    fn preset() -> Value {
        json!({"path": "theme.preset", "title": "Preset", "description": "A theme", "kind": "choice",
            "choices": [
                {"value": "obsidian", "label": "Obsidian", "description": "Mochi's own",
                 "colors": ["#f5000000", "#1c1c1e", "#ff9f0a", "#ffffff"]},
                {"value": "catppuccin", "label": "Catppuccin"},
                {"value": "nord", "label": "Nord"},
                {"value": "gruvbox", "label": "Gruvbox"},
                {"value": "rose-pine", "label": "Rosé Pine"},
                {"value": "wallpaper"}],
            "optional": false, "default": "obsidian", "value": "obsidian", "saved": "obsidian",
            "changed": false})
    }

    fn click() -> Value {
        json!({"path": "config.module.idle.click", "title": "Click", "description": "",
            "kind": "list", "items": "text", "source": "command", "optional": false,
            "default": ["control-center", "toggle"], "value": ["control-center", "toggle"],
            "changed": false})
    }

    fn settings_state() -> Value {
        json!({"actions": {
            "control-center": [{"name": "toggle", "help": "Open or close it", "args": []}],
            "audio": [{"name": "volume", "help": "Set the volume", "args": [
                {"name": "target", "kind": {"type": "string"}, "source": "audio-target",
                 "optional": true, "help": "What"},
                {"name": "percent", "kind": {"type": "int"}, "optional": false, "help": "0-100"}]}],
            "empty": []
        }, "modules": [{"id": "audio", "title": "Audio", "icon": "volume"}],
        "timezones": [{"value": "Asia/Tokyo", "label": "Tokyo, Asia", "detail": "UTC+9 · Japan"}]})
    }

    /// The idle section and the workspaces' labels as `mochid` published
    /// them in a fresh session (`state` of `settings`).
    const IDLE: &str = include_str!("idle-fields.json");

    #[test]
    fn the_published_fields_parse() {
        let fixture: Value = serde_json::from_str(IDLE).unwrap_or_default();
        let mut known = Fake::default();
        known.states.insert(
            "settings".into(),
            json!({"actions": fixture["actions"].clone()}),
        );
        let fields = fixture["fields"].as_array().cloned().unwrap_or_default();
        let controls: Vec<Control> = fields
            .iter()
            .map(|field| model(field, &field["value"], "value", &known).control())
            .collect();
        assert_eq!(
            controls,
            [
                Control::Preset,
                Control::Command,
                Control::Command,
                Control::Number,
                Control::None
            ]
        );
        let format = model(&fields[0], &fields[0]["value"], "suggest", &known);
        assert_eq!(format.preset_label(), "24-hour, like 14:05");
        let click = model(&fields[1], &fields[1]["value"], "action", &known);
        assert_eq!(click.command_module(), "control-center");
        assert!(click.is_picked("toggle"));
        let hover = model(&fields[2], &fields[2]["value"], "value", &known);
        assert_eq!(hover.command_module(), "");
        let delay = model(&fields[3], &fields[3]["value"], "value", &known);
        assert_eq!(delay.stepped(1.), json!(400));
        let labels = model(&fields[4], &fields[4]["value"], "value", &known);
        assert!(labels.plain_map());
    }

    #[test]
    fn labels_read_like_words() {
        assert_eq!(label(""), "Auto");
        assert_eq!(label("focus"), "Focus");
        assert_eq!(label("center-left"), "Center left");
        assert_eq!(label("rose_pine"), "Rose pine");
    }

    #[test]
    fn numbers_print_as_javascript() {
        assert_eq!(js_number(5.), json!(5));
        assert_eq!(stringify(&js_number(1.5)), "1.5");
        assert_eq!(js_string(&json!(3)), "3");
        assert_eq!(js_string(&json!(2.0)), "2");
        assert_eq!(js_parse_number(" 12 "), Some(12.));
        assert_eq!(js_parse_number(""), Some(0.));
        assert_eq!(js_parse_number("abc"), None);
        assert_eq!(js_parse_number("inf"), None);
    }

    #[test]
    fn durations_read_in_words() {
        let known = Fake::default();
        let all = values_for("duration", &known);
        assert_eq!(all[0], Choice::new("1m", "1 min"));
        assert_eq!(all[10], Choice::new("1h", "1 h"));
        assert_eq!(all[11], Choice::new("1h 30m", "1 h 30 min"));
    }

    #[test]
    fn colors_of_ones_own_show_as_yours() {
        let known = Fake::default();
        let mut field = preset();
        let help = |field: &Value| model(field, &field["value"], "value", &known).choice_help();
        assert_eq!(help(&field), "Mochi's own.");
        field["own_look"] = json!(["#11111b", "#1e1e2e", "#cba6f7", "#cdd6f4"]);
        assert_eq!(help(&field), "You use colors of your own, over Obsidian's.");
        let own = model(&field, &field["value"], "value", &known).own_look();
        let own = own.expect("a look of its own");
        assert_eq!((own.label.as_str(), own.colors.len()), ("Yours", 4));
    }

    #[test]
    fn a_short_choice_is_segments_a_long_one_a_menu() {
        let known = Fake::default();
        let appearance = json!({"kind": "choice", "path": "theme.appearance", "choices": [
            {"value": "dark"}, {"value": "light"}, {"value": "auto"}], "value": "dark"});
        let m = model(&appearance, &appearance["value"], "value", &known);
        assert_eq!(m.control(), Control::Segments);
        assert_eq!(m.choices()[1], Choice::new("light", "Light"));
        let field = preset();
        let m = model(&field, &field["value"], "value", &known);
        assert_eq!(m.control(), Control::Dropdown);
        // The page may ask for cards instead.
        let mut cards = field.clone();
        cards["control"] = json!("themes");
        let cards = model(&cards, &field["value"], "value", &known).control();
        assert_eq!(cards, Control::Themes);
        assert_eq!(m.choices()[0].colors.len(), 4);
        assert_eq!(m.choices()[5].label, "Wallpaper");
        assert!(m.is_picked("obsidian"));
        assert_eq!(m.pick("nord"), Picked::Send(json!("nord")));
        assert!(!m.searchable());
        assert!(!m.custom());
        // Four short words, but too long together to sit beside a title.
        let long = json!({"kind": "choice", "choices": [
            {"value": "notifications"}, {"value": "control-center"}, {"value": "everything"}]});
        let m = model(&long, &Value::Null, "value", &known);
        assert_eq!(m.control(), Control::Dropdown);
    }

    #[test]
    fn an_optional_choice_offers_its_empty_value() {
        let known = Fake::default();
        let field = json!({"kind": "choice", "optional": true, "choices": [{"value": "a"}],
            "value": null});
        let m = model(&field, &field["value"], "value", &known);
        assert_eq!(m.choices()[0], Choice::new("", "Automatic"));
        assert!(m.is_picked(""));
        assert_eq!(m.pick(""), Picked::Send(Value::Null));
        // The arrows go through them and stop at the ends.
        assert_eq!(m.beside(-1), None);
        assert_eq!(m.beside(1), Some(json!("a")));
        let field = json!({"kind": "choice", "optional": true, "choices": [{"value": "a"}],
            "empty": "Same as the bar", "value": "a"});
        let m = model(&field, &field["value"], "value", &known);
        assert_eq!(m.choices()[0].label, "Same as the bar");
        assert_eq!(m.beside(-1), Some(Value::Null));
        assert_eq!(m.beside(1), None);
    }

    #[test]
    fn a_change_reads_in_words() {
        let known = Fake::default();
        let said = |field: Value, value: Value| model(&field, &value, "value", &known).said(&value);
        assert_eq!(said(json!({"kind": "bool"}), json!(true)), "On");
        let time = json!({"kind": "int", "unit": "ms", "empty": "Never"});
        assert_eq!(said(time.clone(), json!(5000)), "5 s");
        assert_eq!(said(time, json!(0)), "Never");
        assert_eq!(
            said(json!({"kind": "text", "default": ""}), json!("")),
            "Automatic"
        );
        let screens = json!({"kind": "list", "items": "text"});
        assert_eq!(said(screens.clone(), json!([])), "None");
        assert_eq!(said(screens, json!(["DP-1", "DP-2"])), "DP-1, DP-2");
        let click = json!({"kind": "list", "source": "command", "suggestions": [
            {"value": ["launcher", "toggle"], "label": "Open the launcher"}]});
        assert_eq!(
            said(click.clone(), json!(["launcher", "toggle"])),
            "Open the launcher"
        );
        assert_eq!(said(click.clone(), json!(["audio", "mute"])), "audio mute");
        assert_eq!(said(click, json!([])), "Does nothing");
        assert_eq!(said(json!({"kind": "map"}), json!({"a": 1})), "1 entry");
    }

    #[test]
    fn controls_follow_the_kind() {
        let known = Fake::default();
        let cases = [
            (json!({"kind": "bool"}), Control::Toggle),
            (json!({"kind": "int", "min": 8, "max": 64}), Control::Slider),
            (json!({"kind": "int"}), Control::Number),
            (json!({"kind": "color"}), Control::Color),
            (json!({"kind": "font"}), Control::Font),
            (
                json!({"kind": "list", "source": "command"}),
                Control::Command,
            ),
            (json!({"kind": "list", "source": "app"}), Control::List),
            (json!({"kind": "text", "format": "time"}), Control::Time),
            (
                json!({"kind": "text", "suggestions": ["HH:mm"]}),
                Control::Preset,
            ),
            (json!({"kind": "text", "source": "file"}), Control::File),
            (json!({"kind": "text", "source": "place"}), Control::Pick),
            (json!({"kind": "text"}), Control::Text),
            (json!({"kind": "map"}), Control::None),
            (json!({"kind": "table"}), Control::Table),
        ];
        for (field, control) in cases {
            let m = model(&field, &Value::Null, "value", &known);
            assert_eq!(m.control(), control, "{field}");
        }
    }

    #[test]
    fn a_command_picks_a_module_then_an_action_then_arguments() {
        let mut known = Fake::default();
        known.states.insert("settings".into(), settings_state());
        let field = click();
        let m = model(&field, &field["value"], "module", &known);
        assert_eq!(m.command_module(), "control-center");
        assert_eq!(m.command_action(), "toggle");
        let modules: Vec<String> = m.choices().into_iter().map(|c| c.value).collect();
        assert_eq!(modules, ["audio", "control-center"]);
        assert!(m.is_picked("control-center"));
        // The same module keeps the action; another starts over.
        assert_eq!(
            m.pick("control-center"),
            Picked::Send(field["value"].clone())
        );
        assert_eq!(m.pick("audio"), Picked::Send(json!(["audio"])));
        let m = model(&field, &field["value"], "action", &known);
        assert_eq!(m.choices()[0].detail, "Open or close it");
        assert_eq!(
            m.pick("toggle"),
            Picked::Send(json!(["control-center", "toggle"]))
        );

        let value = json!(["audio", "volume"]);
        let m = model(&field, &value, "arg:0", &known);
        assert_eq!(m.command_args().len(), 2);
        assert_eq!(m.menu_source(), "audio-target");
        assert!(m.custom());
        assert_eq!(
            m.choices()[0],
            Choice::new("", "Leave out").detail("Its default")
        );
        assert_eq!(m.choices()[1].value, "output");
        assert_eq!(m.arg_label(0), "Default");
        assert_eq!(m.with_arg(1, "50"), json!(["audio", "volume", "", "50"]));
        let set = json!(["audio", "volume", "output", "50"]);
        let m = model(&field, &set, "arg:0", &known);
        assert_eq!(m.arg_label(0), "Output");
        assert!(m.is_picked("output"));
        assert_eq!(m.with_arg(1, ""), json!(["audio", "volume", "output"]));
        assert_eq!(
            m.pick(""),
            Picked::Send(json!(["audio", "volume", "", "50"]))
        );
    }

    #[test]
    fn a_list_gains_and_loses_picks() {
        let known = Fake {
            apps: vec![
                AppEntry {
                    id: "org.gnome.Nautilus".into(),
                    name: "Files".into(),
                    icon: "org.gnome.Nautilus".into(),
                },
                AppEntry {
                    id: "firefox".into(),
                    name: "Firefox".into(),
                    icon: "firefox".into(),
                },
            ],
            ..Fake::default()
        };
        let field = json!({"kind": "list", "items": "text", "source": "app",
            "path": "config.module.clipboard.ignore", "value": ["firefox"]});
        let m = model(&field, &field["value"], "value", &known);
        assert!(m.multiple());
        assert!(m.searchable());
        assert!(m.custom());
        let apps = m.choices();
        assert_eq!(apps[0].label, "Files");
        assert_eq!(apps[0].detail, "org.gnome.Nautilus");
        assert_eq!(apps[0].icon, "org.gnome.Nautilus");
        assert!(m.is_picked("firefox"));
        assert_eq!(m.label_for(&json!("firefox")), "Firefox");
        assert_eq!(m.pick("firefox"), Picked::Send(json!([])));
        assert_eq!(
            m.pick("org.gnome.Nautilus"),
            Picked::Send(json!(["firefox", "org.gnome.Nautilus"]))
        );
        let desktop = values_for("desktop-id", &known);
        assert_eq!(desktop[1].value, "firefox.desktop");
    }

    #[test]
    fn a_list_of_numbers_keeps_numbers() {
        let known = Fake::default();
        let field = json!({"kind": "list", "items": "int", "choices": [{"value": "1"}],
            "value": [5]});
        let m = model(&field, &field["value"], "value", &known);
        assert!(m.is_picked("5"));
        assert_eq!(m.pick("1"), Picked::Send(json!([5, 1])));
        assert_eq!(m.list_item("x"), None);
        assert_eq!(m.list_item("7"), Some(json!(7)));
        let levels = json!({"kind": "list", "items": "int", "unit": "%", "value": [80]});
        let m = model(&levels, &levels["value"], "value", &known);
        assert_eq!(m.label_for(&json!(80)), "80%");
        assert_eq!(m.list_item("15%"), Some(json!(15)));
        assert_eq!(m.list_hint(), "Add one, like 15%");
    }

    #[test]
    fn suggestions_go_out_as_json() {
        let known = Fake::default();
        let field = json!({"kind": "text", "path": "config.module.idle.format", "suggestions": [
            {"value": "HH:mm", "label": "24-hour, like 14:05"}, "h:mm"], "value": "HH:mm"});
        let m = model(&field, &field["value"], "suggest", &known);
        let all = m.choices();
        assert_eq!(all[0].value, "\"HH:mm\"");
        assert_eq!(all[0].detail, "HH:mm");
        assert_eq!(all[1].label, "h:mm");
        // The last one writes a value of one's own.
        assert_eq!(all[2].value, OWN);
        assert_eq!(m.pick(OWN), Picked::Own);
        assert!(!m.is_picked(OWN));
        assert!(m.is_picked("\"HH:mm\""));
        assert_eq!(m.preset_label(), "24-hour, like 14:05");
        assert_eq!(m.pick("\"h:mm\""), Picked::Send(json!("h:mm")));
        let other = json!("H");
        assert_eq!(
            model(&field, &other, "suggest", &known).preset_label(),
            "Your own"
        );
        let m = model(&field, &other, "suggest", &known);
        assert!(m.is_picked(OWN));
        assert_eq!(m.own_text(), "H");
        assert_eq!(m.own_written(" HH "), json!("HH"));
        let lock = json!({"kind": "list", "suggestions": [["hyprlock"], ["swaylock", "-f"]]});
        let m = model(&lock, &Value::Null, "suggest", &known);
        assert_eq!(m.choices()[1].label, "swaylock -f");
        assert_eq!(m.choices()[1].value, "[\"swaylock\",\"-f\"]");
        assert!(m.choices().iter().all(|choice| !m.is_picked(&choice.value)));
        assert_eq!(
            m.own_written("swaylock -c '#00 0000'"),
            json!(["swaylock", "-c", "#00 0000"])
        );
    }

    #[test]
    fn a_time_picks_an_hour_and_a_minute() {
        let known = Fake::default();
        let field = json!({"kind": "text", "format": "time", "default": "20:00", "value": "07:30"});
        let m = model(&field, &field["value"], "hour", &known);
        assert_eq!(m.time(), ["07".to_owned(), "30".to_owned()]);
        assert_eq!(m.choices().len(), 24);
        assert!(m.is_picked("07"));
        assert_eq!(m.pick("09"), Picked::Send(json!("09:30")));
        let m = model(&field, &field["value"], "minute", &known);
        assert_eq!(m.choices()[11].value, "55");
        assert_eq!(m.pick("45"), Picked::Send(json!("07:45")));
        let m = model(&field, &Value::Null, "hour", &known);
        assert_eq!(m.time()[0], "20");
    }

    #[test]
    fn numbers_step_and_snap() {
        let known = Fake::default();
        let delay = json!({"kind": "int", "default": 350, "min": 0, "value": 350});
        let m = model(&delay, &delay["value"], "value", &known);
        assert_eq!(m.stepped(1.), json!(400));
        assert_eq!(m.stepped(-1.), json!(300));
        assert_eq!(m.typed("42.6"), Some(json!(43)));
        assert_eq!(m.typed("-5"), Some(json!(0)));
        assert_eq!(m.typed("x"), None);
        let timeout = json!({"kind": "int", "unit": "ms", "empty": "Never", "value": 5000});
        let m = model(&timeout, &timeout["value"], "value", &known);
        assert_eq!(m.number_text(&timeout["value"]), "5 s");
        assert_eq!(m.stepped(1.), json!(5500));
        assert_eq!(m.typed("8"), Some(json!(8000)));
        assert_eq!(m.typed("never"), Some(json!(0)));
        let speed = json!({"kind": "float", "default": 1.0, "min": 0.25, "max": 4.0, "value": 1.0});
        let m = model(&speed, &speed["value"], "value", &known);
        assert_eq!(m.stepped(1.), json!(1.05));
        assert_eq!(m.snap(0.5), json!(2.12));
        assert!((m.fraction(&json!(1.0)) - 0.2).abs() < 1e-6);
        let zero = json!({"kind": "int", "min": 0, "max": 10, "value": 0});
        assert_eq!(
            model(&zero, &zero["value"], "value", &known).stepped(-1.),
            json!(0)
        );
        let optional = json!({"kind": "int", "optional": true});
        assert_eq!(
            model(&optional, &Value::Null, "value", &known).typed(" "),
            Some(Value::Null)
        );
    }

    #[test]
    fn a_map_lists_its_entries_and_known_names() {
        let known = Fake {
            screens: vec![
                ("DP-1".into(), String::new()),
                ("MOCHI-1".into(), String::new()),
            ],
            ..Fake::default()
        };
        let labels = json!({"kind": "map", "path": "config.module.workspaces.labels",
            "keys": "output", "entry": [{"path": "", "kind": "text", "title": "", "default": ""}],
            "value": {"HDMI-A-1": "TV"}});
        let m = model(&labels, &labels["value"], "value", &known);
        assert!(m.plain_map());
        assert_eq!(m.map_keys(), ["DP-1", "HDMI-A-1"]);
        let entry = m.entry_field("HDMI-A-1", &labels["entry"][0]);
        assert_eq!(entry["path"], "config.module.workspaces.labels.HDMI-A-1");
        assert_eq!(entry["value"], "TV");
        assert_eq!(entry["title"], "HDMI-A-1");
        let empty = m.entry_field("DP-1", &labels["entry"][0]);
        assert_eq!(empty["value"], "");

        let engines = json!({"kind": "map", "path": "config.module.launcher.web",
            "entry": [{"path": "url", "kind": "text", "title": "Address", "default": null}],
            "remove": {"url": ""},
            "value": {"ddg": {"url": "https://duckduckgo.com/?q=%s"}, "old": {"url": ""}}});
        let m = model(&engines, &engines["value"], "value", &known);
        assert!(!m.plain_map());
        assert_eq!(m.map_keys(), ["ddg", "old"]);
        assert!(m.entry_off("old"));
        assert!(!m.entry_off("ddg"));
        let entry = m.entry_field("ddg", &engines["entry"][0]);
        assert_eq!(entry["path"], "config.module.launcher.web.ddg.url");
        assert_eq!(entry["title"], "Address");
    }

    #[test]
    fn sources_read_the_daemon() {
        let mut known = Fake::default();
        known.states.insert("settings".into(), settings_state());
        known.states.insert(
            "audio".into(),
            json!({"outputs": [{"name": "alsa.out", "description": "Speakers"}],
                   "inputs": [{"name": "alsa.in", "description": "Mic"}],
                   "apps": [{"name": "mpv"}], "recorders": []}),
        );
        known.offers.push((
            "control-center".into(),
            "card".into(),
            Offer {
                module: "weather".into(),
                id: "now".into(),
                title: "Weather".into(),
                icon: "sunny".into(),
            },
        ));
        let device = values_for("audio-device", &known);
        assert_eq!(device[2].value, "alsa.out.monitor");
        assert_eq!(device[3].detail, "Microphone");
        let target = values_for("audio-target", &known);
        assert_eq!(target.len(), 5);
        assert_eq!(target[4], Choice::new("mpv", "mpv").detail("Playing now"));
        let cards = values_for("control-center-card", &known);
        assert_eq!(cards[0].value, "weather/now");
        assert_eq!(cards[0].detail, "weather");
        known.states.insert(
            "control-center".into(),
            json!({"boards": [{"name": "Games", "icon": "work", "cards": ["weather/now"]}],
                   "icons": [{"value": "work", "label": "Work", "icon": "work"}]}),
        );
        let pages = values_for("control-center-page", &known);
        assert_eq!(
            pages[0],
            Choice::new("board/Games", "Games")
                .detail("Your page")
                .icon("work")
        );
        assert_eq!(values_for("control-center-icon", &known)[0].label, "Work");
        let zones = values_for("timezone", &known);
        assert_eq!(zones[0].detail, "UTC+9 · Japan");
        assert_eq!(values_for("module", &known)[0].icon, "volume");
        assert!(values_for("nothing", &known).is_empty());
    }

    #[test]
    fn a_field_shows_nothing_for_auto() {
        let known = Fake::default();
        let image = json!({"kind": "text", "source": "file", "default": "auto",
            "empty": "The one on your desktop", "value": "auto"});
        let m = model(&image, &image["value"], "value", &known);
        assert_eq!(m.plain_text(), "");
        assert_eq!(m.said(&image["value"]), "The one on your desktop");
        assert_eq!(m.text_written(" "), json!("auto"));
        assert_eq!(m.text_written("/tmp/a.png"), json!("/tmp/a.png"));
        let own = json!("/tmp/a.png");
        assert_eq!(
            model(&image, &own, "value", &known).plain_text(),
            "/tmp/a.png"
        );
    }

    #[test]
    fn a_pick_reads_its_label() {
        let mut known = Fake::default();
        known.states.insert(
            "weather".into(),
            json!({"places": [{"value": "Paris", "label": "Paris, France"}]}),
        );
        let place = json!({"kind": "text", "source": "place", "optional": true, "value": null});
        let m = model(&place, &place["value"], "value", &known);
        assert_eq!(m.pick_label(), ("Automatic".into(), true));
        assert!(!m.filtered());
        assert!(!m.custom());
        let set = json!("Paris");
        let m = model(&place, &set, "value", &known);
        assert_eq!(m.pick_label(), ("Paris, France".into(), false));
    }
}
