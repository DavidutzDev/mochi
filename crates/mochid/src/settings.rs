//! The settings panel's side of the daemon: `config.toml` and `theme.toml`
//! as read, the panel's changes over them (`changes.toml`), every option's
//! default, and the sections the panel shows.
//!
//! The daemon reads the files through here, at startup and on reload, so
//! the changes apply even when the settings module isn't enabled.

use std::path::{Path, PathBuf};

use mochi_core::changes::{self, Changes, File};
use mochi_core::options::{self, Comments, Field, Group, Kind, Section};
use mochi_core::toml::{self, Table, Value};
use mochi_core::{BubblesConfig, Config, ConfigError, IslandConfig, Module, examples};
use mochi_protocol::{Colors, Layout, Motion, Text, Theme};
use serde_json::{Value as Json, json};

use crate::modules::{self, Catalog};

/// The files' tables, or their defaults.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tables {
    pub config: Table,
    pub theme: Table,
}

impl Tables {
    fn get(&self, file: File) -> &Table {
        match file {
            File::Config => &self.config,
            File::Theme => &self.theme,
        }
    }
}

/// A module the panel can turn on and off.
#[derive(Debug, Clone, PartialEq)]
pub struct Available {
    pub id: String,
    pub title: String,
    pub icon: String,
    pub plugin: bool,
    /// Where its bubbles go by default, for one that shows some.
    pub bubbles: Option<mochi_core::BubbleHome>,
}

#[derive(Debug)]
pub struct Store {
    config_file: PathBuf,
    theme_file: PathBuf,
    changes_file: PathBuf,
    /// `--modules`, which replaces the list in the files and the changes.
    modules: Option<Vec<String>>,
    base: Tables,
    changes: Changes,
    /// Why the changes in the file don't apply, when they don't.
    ignored: Option<String>,
    /// The system prefers light colors, for `appearance = "auto"`.
    system_light: bool,
    /// Changes being tried, over `changes`: the settings panel's preview,
    /// or the tour showing a look. Never saved, and gone on reload.
    preview: Changes,
    defaults: Tables,
    sections: Vec<Section>,
    available: Vec<Available>,
    /// Each module's actions, by module, for options that run one.
    actions: Json,
}

/// What the daemon runs with.
#[derive(Debug)]
pub struct Loaded {
    pub config: Config,
    pub theme: Theme,
}

impl Store {
    /// Reads the files and the changes. A file with an error is an error;
    /// changes that no longer fit, say after an update renamed an option,
    /// are set aside with a warning so Mochi still starts. Changes for a
    /// module that isn't there, like a plugin that was removed, are skipped
    /// on their own.
    pub fn load(
        config_file: &Path,
        modules: Option<Vec<String>>,
    ) -> Result<(Self, Loaded), ConfigError> {
        let catalog = modules::catalog(config_file)?;
        let theme_file = config_file.with_file_name("theme.toml");
        let sections = sections(&catalog);
        let mut store = Self {
            config_file: config_file.to_owned(),
            changes_file: Changes::path(config_file),
            theme_file,
            modules,
            base: Tables::default(),
            changes: Changes::default(),
            ignored: None,
            system_light: false,
            preview: Changes::default(),
            defaults: complete(defaults(&catalog), &sections),
            sections,
            available: available(&catalog),
            actions: actions(&catalog),
        };
        store.base = Tables {
            config: mochi_core::config::read_table(&store.config_file)?,
            theme: mochi_core::config::read_table(&store.theme_file)?,
        };
        for note in mochi_core::config::migrate(&mut store.base.config) {
            tracing::warn!(file = %store.config_file.display(), "{note}; the old name still works for now");
        }
        // Without changes first: their errors are only warnings.
        let plain = store.resolve(&Changes::default(), &catalog)?;
        let mut changes = match Changes::load(&store.changes_file) {
            Ok(changes) => changes,
            Err(error) => {
                tracing::warn!(%error, "ignoring the settings panel's changes");
                store.ignored = Some(error.to_string());
                return Ok((store, plain));
            }
        };
        mochi_core::config::migrate(&mut changes.config);
        let gone = skip_gone(&mut changes.config, &catalog.ids());
        let changes = store.pruned(changes);
        match store.resolve(&changes, &catalog) {
            Ok(loaded) if gone.is_empty() => {
                store.keep(changes);
                Ok((store, loaded))
            }
            // The file keeps them until the next change: the module may
            // only be missing from this version of Mochi.
            Ok(loaded) => {
                tracing::info!(modules = gone.join(", "), file = %store.changes_file.display(), "ignoring the settings panel's changes for modules that aren't there");
                store.changes = changes;
                Ok((store, loaded))
            }
            Err(error) => {
                tracing::warn!(%error, file = %store.changes_file.display(), "ignoring the settings panel's changes");
                store.ignored = Some(match error {
                    // Its path is config.toml's.
                    ConfigError::Invalid { message, .. } => message,
                    other => other.to_string(),
                });
                Ok((store, plain))
            }
        }
    }

    /// Why the panel's changes don't apply, when the file has some that
    /// no longer fit.
    pub fn ignored(&self) -> Option<&str> {
        self.ignored.as_deref()
    }

    /// Takes the changes for modules that aren't there out of the file.
    pub fn tidy(&mut self) {
        self.keep(self.changes.clone());
    }

    /// The settings panel has changes over the files.
    pub fn has_changes(&self) -> bool {
        !self.changes.is_empty()
    }

    /// Reads the files again, for `mochi reload`. Changes they now say go
    /// away.
    pub fn reload(&mut self) -> Result<Loaded, ConfigError> {
        // A copy: a reload that fails keeps `--modules` for the next one.
        let (store, loaded) = Self::load(&self.config_file, self.modules.clone())?;
        *self = store;
        Ok(loaded)
    }

    /// Checks `changes` over the files, as the daemon would run them.
    fn resolve(&self, changes: &Changes, catalog: &Catalog) -> Result<Loaded, ConfigError> {
        let table = changes::merged(&self.base.config, &changes.config);
        let mut config = Config::from_table(table, &self.config_file)?;
        if let Some(modules) = &self.modules {
            config.modules = modules.clone();
        }
        modules::check_config(&config, catalog, &self.config_file)?;
        let theme = mochi_core::config::theme_from_table(
            changes::laid(File::Theme, &self.base.theme, &changes.theme),
            &self.theme_file,
            self.system_light,
        )?;
        Ok(Loaded { config, theme })
    }

    fn pruned(&self, mut changes: Changes) -> Changes {
        for file in File::ALL {
            changes::prune_over(
                file,
                changes.table_mut(file),
                self.base.get(file),
                self.defaults.get(file),
            );
        }
        changes
    }

    /// Makes `changes` the current ones, and saves them when they differ.
    fn keep(&mut self, changes: Changes) {
        let saved = Changes::load(&self.changes_file).ok();
        if saved.as_ref() != Some(&changes)
            && let Err(error) = changes.save(&self.changes_file)
        {
            tracing::warn!(%error, file = %self.changes_file.display(), "cannot save the settings panel's changes");
        }
        self.changes = changes;
        self.ignored = None;
    }

    /// Runs an op that changes something: checks the result, keeps it and
    /// returns what the daemon now runs with.
    pub fn change(&mut self, op: &Op) -> Result<Loaded, String> {
        let mut changes = self.changes.clone();
        let mut preview = self.preview.clone();
        match op {
            Op::Set { path, value } => {
                let (file, parts, value) = self.value(path, value)?;
                let value = self.taken_out(path, &parts, value);
                // What's kept wins over what's tried.
                changes::remove(preview.table_mut(file), &parts);
                // A preset picked here replaces the colors picked before.
                if file == File::Theme && parts == ["preset"] && value.is_some() {
                    changes::remove(changes.table_mut(file), &["colors"]);
                }
                match value {
                    Some(value) => changes::set(changes.table_mut(file), &parts, value),
                    None => changes::remove(changes.table_mut(file), &parts),
                }
            }
            Op::Reset { path } => {
                self.reset(&mut changes, path)?;
                self.reset(&mut preview, path)?;
            }
            Op::Arrange(placements) => {
                for (module, key, value) in arranged(placements)? {
                    let parts = ["bubbles", module, key];
                    changes::remove(preview.table_mut(File::Config), &parts);
                    // Unset means the module's default: the change goes,
                    // unless the file sets the key, which the default must
                    // then override.
                    let value = value.or_else(|| {
                        changes::get(&self.base.config, &parts)
                            .and_then(|_| self.placement_default(module, key))
                    });
                    match value {
                        Some(value) => changes::set(changes.table_mut(File::Config), &parts, value),
                        None => changes::remove(changes.table_mut(File::Config), &parts),
                    }
                }
            }
            Op::Discard => {
                changes = Changes::default();
                preview = Changes::default();
            }
            Op::Edit { path, text } => {
                let (file, parts) = self.section_path(path)?;
                let table: Table = toml::from_str(text).map_err(|error| error.to_string())?;
                changes::remove(preview.table_mut(file), &parts);
                let target = changes.table_mut(file);
                changes::remove(target, &parts);
                changes::set(target, &parts, Value::Table(table));
            }
            Op::Preview { values, replace } => {
                if *replace {
                    preview = Changes::default();
                }
                for (path, value) in values {
                    let (file, parts, value) = self.value(path, value)?;
                    match value {
                        Some(value) => changes::set(preview.table_mut(file), &parts, value),
                        None => changes::remove(preview.table_mut(file), &parts),
                    }
                }
            }
            Op::Keep => {
                for file in File::ALL {
                    changes::lay(file, changes.table_mut(file), preview.table(file));
                }
                preview = Changes::default();
            }
            Op::Drop => preview = Changes::default(),
            Op::Merge(over) => {
                for file in File::ALL {
                    let table = over.table(file);
                    changes::lay(file, changes.table_mut(file), table);
                    // What's kept wins over what's tried.
                    let mut paths = Vec::new();
                    leaf_paths(table, &mut Vec::new(), &mut paths);
                    for path in paths {
                        let parts: Vec<&str> = path.iter().map(String::as_str).collect();
                        changes::remove(preview.table_mut(file), &parts);
                    }
                }
            }
            Op::Try(tried) => preview = tried.clone(),
        }
        let changes = self.pruned(changes);
        let preview = self.pruned_over(preview, &changes);
        let catalog = modules::catalog(&self.config_file).map_err(|error| error.to_string())?;
        let loaded = self
            .resolve(&layered(&changes, &preview), &catalog)
            .map_err(|error| match error {
                ConfigError::Invalid { message, .. } => message,
                other => other.to_string(),
            })?;
        self.keep(changes);
        self.preview = preview;
        Ok(loaded)
    }

    /// An option's file, its path in the file, and the value the panel
    /// sent as that option's TOML; `None` unsets it.
    fn value<'a>(
        &self,
        path: &'a str,
        value: &Json,
    ) -> Result<(File, Vec<&'a str>, Option<Value>), String> {
        let field = self.field(path)?;
        let (file, parts) = File::split(path).ok_or("no such option")?;
        Ok((
            file,
            parts,
            options::from_json(value, field.kind, field.items)?,
        ))
    }

    /// The preview without what the files and the changes already say.
    fn pruned_over(&self, mut preview: Changes, changes: &Changes) -> Changes {
        for file in File::ALL {
            let under = changes::laid(file, self.base.get(file), changes.table(file));
            changes::prune_over(
                file,
                preview.table_mut(file),
                &under,
                self.defaults.get(file),
            );
        }
        preview
    }

    /// What an entry of a map, like a launcher engine, becomes when the
    /// panel takes it out, or empties a plain one like a monitor's label:
    /// gone from the changes, or, when the file has it, the map's
    /// `x-remove`, which its module reads as off.
    fn taken_out(&self, path: &str, parts: &[&str], value: Option<Value>) -> Option<Value> {
        let Some(map) = self.map_of(path) else {
            return value;
        };
        let emptied = matches!(&value, Some(Value::String(text)) if text.is_empty());
        if value.is_some() && !emptied {
            return value;
        }
        changes::get(&self.base.config, parts)?;
        map.remove
            .as_ref()
            .and_then(|remove| Value::try_from(remove.clone()).ok())
    }

    /// The map whose entry `path` is, like `config.module.launcher.engines`
    /// for `config.module.launcher.engines.crates`.
    fn map_of(&self, path: &str) -> Option<&Field> {
        self.sections
            .iter()
            .flat_map(|section| &section.fields)
            .filter(|field| field.kind == Kind::Map)
            .find(|map| {
                path.strip_prefix(&map.path)
                    .and_then(|rest| rest.strip_prefix('.'))
                    .is_some_and(|key| !key.contains('.'))
            })
    }

    /// What `[bubbles.<module>] <key>` is when nothing sets it: the
    /// module's own placement for its area, group and order.
    fn placement_default(&self, module: &str, key: &str) -> Option<Value> {
        let home = self
            .available
            .iter()
            .find(|entry| entry.id == module)
            .and_then(|entry| entry.bubbles);
        match key {
            "show" | "merge" => Some(Value::Boolean(true)),
            "wide" => Some(Value::Boolean(false)),
            "area" => serde_json::to_value(home?.area)
                .ok()
                .and_then(|area| area.as_str().map(|area| Value::String(area.to_owned()))),
            "group" => Some(Value::String(home?.group.unwrap_or_default().to_owned())),
            "order" => Some(Value::Integer(home?.order.into())),
            _ => None,
        }
    }

    /// Drops the panel's change to an option, or to every option of a
    /// section, so it's back to what the files say: their value, or the
    /// default where they say nothing.
    fn reset(&self, changes: &mut Changes, path: &str) -> Result<(), String> {
        let known = self.sections.iter().any(|section| section.path == path);
        if !known {
            self.field(path)?;
        }
        let (file, parts) = File::split(path).ok_or_else(|| format!("no option {path}"))?;
        changes::remove(changes.table_mut(file), &parts);
        Ok(())
    }

    /// The option at `path`. Under a map, like
    /// `config.module.launcher.engines.crates.url`, it's the entry's option
    /// of that name; a path that ends at an entry is the map itself, which
    /// takes a whole entry, or `null` to remove it.
    fn field(&self, path: &str) -> Result<&Field, String> {
        let fields = || self.sections.iter().flat_map(|section| &section.fields);
        if let Some(field) = fields().find(|field| field.path == path && field.kind != Kind::Group)
        {
            return Ok(field);
        }
        fields()
            .filter(|field| field.kind == Kind::Map)
            .find_map(|map| {
                let rest = path.strip_prefix(&map.path)?.strip_prefix('.')?;
                let (_, option) = rest.split_once('.').unwrap_or((rest, ""));
                match map.entry.iter().find(|field| field.path == option) {
                    Some(field) => Some(field),
                    None if option.is_empty() => Some(map),
                    None => None,
                }
            })
            .ok_or_else(|| format!("no option {path}"))
    }

    fn section_path<'a>(&self, path: &'a str) -> Result<(File, Vec<&'a str>), String> {
        if !self.sections.iter().any(|section| section.path == path) {
            return Err(format!("no section {path}"));
        }
        File::split(path).ok_or_else(|| format!("no section {path}"))
    }

    /// A file as it applies: the defaults, the file over them, the changes
    /// over that, and what's being tried on top.
    fn effective(&self, file: File) -> Table {
        let mut table = self.defaults.get(file).clone();
        let mut layers = self.base.get(file).clone();
        changes::lay(file, &mut layers, self.changes.table(file));
        changes::lay(file, &mut layers, self.preview.table(file));
        if file == File::Theme {
            changes::merge(&mut table, &self.palette(&layers));
        }
        changes::merge(&mut table, &layers);
        table
    }

    /// What the preset in `theme` gives: its colors as `[colors]`, and its
    /// theme's `text`, `layout` and `motion`. What the options show where
    /// nothing else sets them.
    fn palette(&self, theme: &Table) -> Table {
        let colors = mochi_core::config::palette_of(theme, self.system_light).unwrap_or_default();
        let mut table = mochi_core::config::preset_look(theme);
        table.insert("colors".to_owned(), Value::Table(colors));
        table
    }

    /// The system's light or dark preference changed, for
    /// `appearance = "auto"`: what the daemon now runs with.
    pub fn set_system_light(&mut self, light: bool) -> Option<Loaded> {
        if self.system_light == light {
            return None;
        }
        self.system_light = light;
        let catalog = modules::catalog(&self.config_file).ok()?;
        self.resolve(&layered(&self.changes, &self.preview), &catalog)
            .ok()
    }

    /// What the panel shows: every section with each field's value.
    pub fn snapshot(&self) -> Json {
        let config = self.effective(File::Config);
        let theme = self.effective(File::Theme);
        // What the files say, without the changes.
        let saved = |file: File| {
            let mut table = self.defaults.get(file).clone();
            if file == File::Theme {
                changes::merge(&mut table, &self.palette(self.base.get(file)));
            }
            changes::merge(&mut table, self.base.get(file));
            table
        };
        // A color's default is the preset's.
        let palette = self.palette(&theme);
        let (saved_config, saved_theme) = (saved(File::Config), saved(File::Theme));
        let enabled: Vec<String> = match changes::get(&config, &["modules"]) {
            Some(Value::Array(ids)) => ids
                .iter()
                .filter_map(|id| id.as_str().map(str::to_owned))
                .collect(),
            _ => Vec::new(),
        };
        let sections: Vec<Json> = self
            .sections
            .iter()
            .map(|section| {
                let fields: Vec<Json> = section
                    .fields
                    .iter()
                    .map(|field| {
                        let (file, parts) = File::split(&field.path).expect("a known file");
                        let table = if file == File::Config {
                            &config
                        } else {
                            &theme
                        };
                        let value = changes::get(table, &parts)
                            .map(options::to_json)
                            .unwrap_or(Json::Null);
                        // Changed here, not only different from the default.
                        let changed = changes::get(self.changes.table(file), &parts).is_some();
                        let previewed = changes::get(self.preview.table(file), &parts).is_some();
                        let saved = if file == File::Config {
                            &saved_config
                        } else {
                            &saved_theme
                        };
                        let saved = changes::get(saved, &parts)
                            .map(options::to_json)
                            .unwrap_or(Json::Null);
                        let mut field = serde_json::to_value(field).expect("serializes");
                        if file == File::Theme
                            && let Some(color) = changes::get(&palette, &parts)
                        {
                            field["default"] = options::to_json(color);
                        }
                        if field.get("suggestions").is_some() {
                            field["suggestions"] = installed(&field["suggestions"]);
                        }
                        field["value"] = value;
                        field["saved"] = saved;
                        field["changed"] = Json::Bool(changed || previewed);
                        field["previewed"] = Json::Bool(previewed);
                        field
                    })
                    .collect();
                let mut section = serde_json::to_value(section).expect("serializes");
                section["fields"] = Json::Array(fields);
                if let Some(module) = section.get("module").and_then(Json::as_str) {
                    let on = enabled.iter().any(|id| id == module);
                    section["enabled"] = Json::Bool(on);
                }
                section
            })
            .collect();
        let modules: Vec<Json> = self
            .available
            .iter()
            .map(|module| {
                json!({
                    "id": module.id,
                    "title": module.title,
                    "icon": module.icon,
                    "plugin": module.plugin,
                    "bubbles": module.bubbles,
                    "enabled": enabled.contains(&module.id),
                })
            })
            .collect();
        // Each module's `[bubbles.<module>]`, for the bubble editor.
        let placements: serde_json::Map<String, Json> = match changes::get(&config, &["bubbles"]) {
            Some(Value::Table(bubbles)) => bubbles
                .iter()
                .filter(|(_, value)| value.is_table())
                .map(|(module, value)| (module.clone(), options::to_json(value)))
                .collect(),
            _ => serde_json::Map::new(),
        };
        json!({
            "sections": sections,
            "modules": modules,
            "placements": placements,
            "enabled": enabled,
            // Ones that don't apply can still be undone.
            "changes": !self.changes.is_empty() || self.ignored.is_some(),
            "previewing": !self.preview.is_empty(),
            "fixed_modules": self.modules.is_some(),
            "actions": self.actions,
        })
    }

    /// A section as TOML, every option in it at its value.
    pub fn text(&self, path: &str) -> Result<String, String> {
        let (file, parts) = self.section_path(path)?;
        let table = self.effective(file);
        let section = changes::get(&table, &parts)
            .and_then(Value::as_table)
            .cloned()
            .unwrap_or_default();
        toml::to_string_pretty(&section).map_err(|error| error.to_string())
    }

    /// Every option that isn't at its default, as Nix for `programs.mochi`
    /// or as the two TOML files.
    /// What the files and the changes set that isn't the default, for
    /// `config.toml` and `theme.toml`, without what's being tried.
    pub fn exported(&self) -> (Table, Table) {
        let mut config = changes::merged(&self.base.config, &self.changes.config);
        let theme = changes::laid(File::Theme, &self.base.theme, &self.changes.theme);
        // The list is always worth writing down: it says what runs.
        let modules = config.remove("modules");
        let mut config = changes::diff(&config, &self.defaults.config);
        if let Some(modules) = modules {
            config.insert("modules".to_owned(), modules);
        }
        (config, changes::diff(&theme, &self.defaults.theme))
    }

    /// Where an option's values come from, like `audio-output`, when the
    /// panel offers them from a menu.
    pub fn source_of(&self, path: &str) -> Option<&str> {
        self.field(path).ok()?.source.as_deref()
    }

    pub fn export(&self, format: &str) -> Result<String, String> {
        let (config, theme) = self.exported();
        match format {
            "nix" => {
                let mut out = String::new();
                // What `mochi bento` installed, for `programs.mochi.plugins`.
                let installed = mochi_plugins::bento::Installed::load(
                    &mochi_plugins::bento::Installed::path(&self.config_file),
                )
                .unwrap_or_default();
                let plugins: Table = installed
                    .plugins
                    .into_iter()
                    .map(|(id, entry)| (id, Value::String(entry.source)))
                    .collect();
                for (name, table) in [("settings", config), ("theme", theme), ("plugins", plugins)]
                {
                    if !table.is_empty() {
                        out.push_str(&binding(name, table));
                    }
                }
                Ok(out)
            }
            "toml" => {
                let mut parts = Vec::new();
                for (name, table) in [("config.toml", config), ("theme.toml", theme)] {
                    if !table.is_empty() {
                        let text = toml::to_string_pretty(&table).map_err(|e| e.to_string())?;
                        parts.push(format!("# {name}\n{text}"));
                    }
                }
                Ok(parts.join("\n"))
            }
            other => Err(format!("unknown format {other:?}: nix or toml")),
        }
    }
}

/// The path of every value in `table` that isn't a table, lists included.
/// A module, one of its `[bubbles.<module>]` keys, and its new value.
type Arranged<'a> = (&'a str, &'a str, Option<Value>);

/// What the bubble editor sends, as `[bubbles.<module>]` keys and their
/// TOML values, `None` to unset. Only the keys a placement has, each with
/// its kind; the config check after it catches a wrong area.
fn arranged(placements: &Json) -> Result<Vec<Arranged<'_>>, String> {
    let modules = placements
        .as_object()
        .ok_or("the placements aren't an object")?;
    let mut out = Vec::new();
    for (module, keys) in modules {
        let keys = keys
            .as_object()
            .ok_or_else(|| format!("{module}'s placement isn't an object"))?;
        for (key, value) in keys {
            let value = match (key.as_str(), value) {
                (_, Json::Null) => None,
                ("area" | "group", Json::String(text)) => Some(Value::String(text.clone())),
                ("order", Json::Number(number)) => Some(Value::Integer(
                    number.as_i64().ok_or("an order is a whole number")?,
                )),
                ("wide" | "show" | "merge", Json::Bool(on)) => Some(Value::Boolean(*on)),
                _ => return Err(format!("no bubble setting {key} = {value}")),
            };
            out.push((module.as_str(), key.as_str(), value));
        }
    }
    Ok(out)
}

fn leaf_paths(table: &Table, prefix: &mut Vec<String>, out: &mut Vec<Vec<String>>) {
    for (key, value) in table {
        prefix.push(key.clone());
        match value {
            Value::Table(inner) => leaf_paths(inner, prefix, out),
            _ => out.push(prefix.clone()),
        }
        prefix.pop();
    }
}

/// Takes what `config` says about modules that aren't among `known` out of
/// it, and names them.
fn skip_gone(config: &mut Table, known: &[&str]) -> Vec<String> {
    let mut gone = std::collections::BTreeSet::new();
    if let Some(Value::Array(ids)) = config.get_mut("modules") {
        ids.retain(|id| match id.as_str() {
            Some(id) if !known.contains(&id) => {
                gone.insert(id.to_owned());
                false
            }
            _ => true,
        });
    }
    for map in ["module", "bubbles"] {
        let Some(Value::Table(entries)) = config.get_mut(map) else {
            continue;
        };
        // Bubbles have options of their own beside the modules' tables.
        let ids: Vec<String> = entries
            .iter()
            .filter(|(id, value)| value.is_table() && !known.contains(&id.as_str()))
            .map(|(id, _)| id.clone())
            .collect();
        for id in ids {
            changes::remove(config, &[map, &id]);
            gone.insert(id);
        }
    }
    gone.into_iter().collect()
}

/// `preview` laid over `changes`, as one set of changes.
fn layered(changes: &Changes, preview: &Changes) -> Changes {
    let mut out = changes.clone();
    for file in File::ALL {
        changes::lay(file, out.table_mut(file), preview.table(file));
    }
    out
}

fn binding(name: &str, table: Table) -> String {
    // A whole attribute set, even with one key: it pastes as one block.
    let mut out = format!("{name} = {{\n");
    for (key, value) in &table {
        out.push_str(&mochi_core::nix::binding(key, value, 2));
    }
    out.push_str("};\n");
    out
}

/// What changes the settings: [`SettingsOp`](mochi_core::SettingsOp)
/// without the ops that only read.
#[derive(Debug, Clone, PartialEq)]
pub enum Op {
    Set {
        path: String,
        value: Json,
    },
    Reset {
        path: String,
    },
    /// Changes `[bubbles.<module>]` keys: an object of module ids, each
    /// with the keys to change; `null` unsets one.
    Arrange(Json),
    Discard,
    Edit {
        path: String,
        text: String,
    },
    /// Tries values without keeping them; `replace` drops what was being
    /// tried first.
    Preview {
        values: Vec<(String, Json)>,
        replace: bool,
    },
    /// Keeps what's being tried, as changes.
    Keep,
    /// Stops trying, back to the changes.
    Drop,
    /// Lays whole tables over the changes and keeps them, like a bento's
    /// settings.
    Merge(Changes),
    /// Tries whole tables in place of what was being tried.
    Try(Changes),
}

/// Every option at its default: the theme's, and for `config.toml` each
/// example's `# key = value` lines.
fn defaults(catalog: &Catalog) -> Tables {
    let mut config = Table::new();
    config.insert(
        "modules".to_owned(),
        Value::Array(
            mochi_core::config::DEFAULT_MODULES
                .iter()
                .map(|id| Value::String((*id).to_owned()))
                .collect(),
        ),
    );
    let examples = [examples::ISLAND, examples::BUBBLES, examples::BENTO]
        .into_iter()
        .map(str::to_owned)
        .chain(
            catalog
                .modules
                .iter()
                .map(|module| example(catalog, module.as_ref())),
        );
    for example in examples {
        match toml::from_str::<Table>(&examples::uncommented(&example)) {
            Ok(table) => changes::merge(&mut config, &table),
            Err(error) => tracing::warn!(%error, "an example doesn't parse"),
        }
    }
    let theme = Table::try_from(Theme::default()).expect("the theme serializes");
    Tables { config, theme }
}

/// Adds the defaults only the settings types know, like options their
/// example shows as an indented sample instead of a `# key = value` line.
fn complete(mut defaults: Tables, sections: &[Section]) -> Tables {
    for field in sections.iter().flat_map(|section| &section.fields) {
        if field.kind == Kind::Group || field.default.is_null() {
            continue;
        }
        let (file, parts) = File::split(&field.path).expect("a known file");
        let table = match file {
            File::Config => &mut defaults.config,
            File::Theme => &mut defaults.theme,
        };
        if changes::get(table, &parts).is_none()
            && let Ok(Some(value)) = options::from_json(&field.default, field.kind, field.items)
        {
            changes::set(table, &parts, value);
        }
    }
    defaults
}

/// A module's example: a builtin's own, or a plugin's `settings.toml`.
fn example(catalog: &Catalog, module: &dyn Module) -> String {
    match catalog.plugins.get(module.id()) {
        Some(plugin) => plugin.example().to_owned(),
        None => module.settings_example().to_owned(),
    }
}

/// Each module's actions, for options that run one, like the idle clock's
/// click.
fn actions(catalog: &Catalog) -> Json {
    let map: serde_json::Map<String, Json> = catalog
        .modules
        .iter()
        .map(|module| {
            (
                module.id().to_owned(),
                serde_json::to_value(module.actions()).unwrap_or_default(),
            )
        })
        .collect();
    Json::Object(map)
}

/// A field's ready-made values: commands whose program is installed, and
/// plain values.
fn installed(suggestions: &Json) -> Json {
    let kept: Vec<Json> = suggestions
        .as_array()
        .into_iter()
        .flatten()
        // A command's program must be there; a plain value, like a time
        // format, always is.
        .filter(|suggestion| match suggestion.get(0) {
            Some(program) => program.as_str().is_some_and(mochi_core::process::installed),
            None => true,
        })
        .cloned()
        .collect();
    Json::Array(kept)
}

/// The panel's pages, in sidebar order.
fn sections(catalog: &Catalog) -> Vec<Section> {
    let theme_defaults = Table::try_from(Theme::default()).expect("the theme serializes");
    let theme_comments = Comments::parse(examples::THEME);
    let mut out = Vec::new();
    // The page's id, then its table in theme.toml. The colors page is
    // "themes", since the colors module has a page of its own.
    let appearance = [
        (
            "themes",
            "colors",
            "Themes",
            "palette",
            options::schema_of::<Colors>(),
        ),
        (
            "text",
            "text",
            "Text",
            "text_fields",
            options::schema_of::<Text>(),
        ),
        (
            "layout",
            "layout",
            "Layout",
            "dashboard",
            options::schema_of::<Layout>(),
        ),
        (
            "motion",
            "motion",
            "Motion",
            "animation",
            options::schema_of::<Motion>(),
        ),
    ];
    // The preset, its light or dark version, and the wallpaper go first on
    // the Themes page.
    let mut look: Vec<Field> = options::fields(
        &options::schema_of::<Theme>(),
        "theme",
        "",
        &theme_comments,
        &theme_defaults,
    )
    .into_iter()
    .filter(|field| {
        ["theme.preset", "theme.appearance", "theme.wallpaper"].contains(&field.path.as_str())
    })
    .collect();
    for field in &mut look {
        if field.path == "theme.preset" {
            // The themes Mochi brings and the installed ones, then the
            // wallpaper's.
            field.choices = mochi_core::themes::list()
                .into_iter()
                .map(|theme| options::Choice {
                    colors: mochi_core::palette::swatches(&theme.theme.id, false),
                    value: theme.theme.id,
                    label: theme.theme.name,
                    description: theme.theme.description,
                })
                .chain(
                    field
                        .choices
                        .iter()
                        .filter(|choice| choice.value == "wallpaper")
                        .cloned(),
                )
                .collect();
        }
    }
    for (id, table, title, icon, schema) in appearance {
        let description = theme_comments
            .heading(table)
            .map(|(_, description)| description)
            .unwrap_or_default();
        out.push(Section {
            id: id.to_owned(),
            path: format!("theme.{table}"),
            title: title.to_owned(),
            description,
            group: Group::Appearance,
            icon: icon.to_owned(),
            module: None,
            fields: if table == "colors" {
                look.drain(..)
                    .chain(options::fields(
                        &schema,
                        "theme",
                        table,
                        &theme_comments,
                        &theme_defaults,
                    ))
                    .collect()
            } else {
                options::fields(&schema, "theme", table, &theme_comments, &theme_defaults)
            },
        });
    }

    let config_defaults = defaults(catalog).config;
    let shell = [
        (
            "island",
            "Island",
            "crop_16_9",
            examples::ISLAND,
            options::schema_of::<IslandConfig>(),
        ),
        (
            "bubbles",
            "Bubbles",
            "bubble_chart",
            examples::BUBBLES,
            options::schema_of::<BubblesConfig>(),
        ),
    ];
    for (id, title, icon, example, schema) in shell {
        let comments = Comments::parse(example);
        let description = comments
            .heading(id)
            .map(|(_, description)| description)
            .unwrap_or_default();
        out.push(Section {
            id: id.to_owned(),
            path: format!("config.{id}"),
            title: title.to_owned(),
            description,
            group: Group::Shell,
            icon: icon.to_owned(),
            module: None,
            fields: options::fields(&schema, "config", id, &comments, &config_defaults),
        });
    }

    // The list of modules, which the panel shows as a switch per module.
    out.push(Section {
        id: "modules".to_owned(),
        path: "config.modules".to_owned(),
        title: "Modules".to_owned(),
        description: "What runs. A module turned off stops at once, and one turned on starts."
            .to_owned(),
        group: Group::Shell,
        icon: "extension".to_owned(),
        module: None,
        fields: vec![Field {
            path: "config.modules".to_owned(),
            title: "Modules".to_owned(),
            description: String::new(),
            kind: Kind::List,
            choices: Vec::new(),
            min: None,
            max: None,
            items: Some(Kind::Text),
            source: Some("module".to_owned()),
            filter: None,
            suggestions: Vec::new(),
            format: None,
            entry: Vec::new(),
            keys: None,
            remove: None,
            optional: false,
            default: json!(mochi_core::config::DEFAULT_MODULES),
        }],
    });

    for module in &catalog.modules {
        let id = module.id();
        let plugin = catalog.plugins.contains_key(id);
        let example = example(catalog, module.as_ref());
        let comments = Comments::parse(&example);
        let table = format!("module.{id}");
        let (title, description) = comments.heading(&table).unwrap_or_default();
        let (name, icon) = called(catalog, id);
        let title = if title.is_empty() { name } else { title };
        let schema = module.settings_schema().unwrap_or_else(|| json!({}));
        out.push(Section {
            id: id.to_owned(),
            path: format!("config.{table}"),
            title,
            description,
            group: if plugin {
                Group::Plugins
            } else {
                Group::Modules
            },
            icon,
            module: Some(id.to_owned()),
            fields: options::fields(&schema, "config", &table, &comments, &config_defaults),
        });
    }
    // Bento's pages, which the panel draws itself: the registry, what Bento
    // installed, and sharing this setup.
    for (id, title, icon, description) in [
        (
            "bento",
            "Discover",
            "storefront",
            "Plugins, themes and whole setups other people share, from Bento's registry or their own repositories.",
        ),
        (
            "bento-installed",
            "Installed",
            "inventory_2",
            "What Bento installed, with newer releases and what the registry withdrew.",
        ),
        (
            "bento-share",
            "Share",
            "ios_share",
            "Make a bento of this setup: its settings, theme, widgets and plugins, without what belongs to this machine or to you.",
        ),
    ] {
        // Discover holds the switch that turns Bento on, which the page draws
        // as its consent; search still finds it.
        let (path, fields) = if id == "bento" {
            let comments = Comments::parse(examples::BENTO);
            let schema = options::schema_of::<mochi_core::BentoConfig>();
            (
                "config.bento".to_owned(),
                options::fields(&schema, "config", "bento", &comments, &config_defaults),
            )
        } else {
            (id.to_owned(), Vec::new())
        };
        out.push(Section {
            id: id.to_owned(),
            path,
            title: title.to_owned(),
            description: description.to_owned(),
            group: Group::Bento,
            icon: icon.to_owned(),
            module: None,
            fields,
        });
    }
    // Which Mochi runs, on what, for a bug report.
    out.push(Section {
        id: "about".to_owned(),
        path: "about".to_owned(),
        title: "About".to_owned(),
        description:
            "The version, the system it runs on and how it's doing, to copy into a bug report."
                .to_owned(),
        group: Group::About,
        icon: "info".to_owned(),
        module: None,
        fields: Vec::new(),
    });
    out
}

fn available(catalog: &Catalog) -> Vec<Available> {
    catalog
        .modules
        .iter()
        .map(|module| {
            let id = module.id();
            let (name, icon) = called(catalog, id);
            let comments = Comments::parse(&example(catalog, module.as_ref()));
            let title = comments
                .heading(&format!("module.{id}"))
                .map(|(title, _)| title)
                .filter(|title| !title.is_empty())
                .unwrap_or(name);
            Available {
                id: id.to_owned(),
                title,
                icon,
                plugin: catalog.plugins.contains_key(id),
                bubbles: module.bubbles(),
            }
        })
        .collect()
}

/// What the sidebar calls a module, and its icon: a plugin's are the ones
/// Discover shows, from its manifest.
fn called(catalog: &Catalog, id: &str) -> (String, String) {
    let Some(plugin) = catalog.plugins.get(id) else {
        return (options::title(id), icon(id).to_owned());
    };
    let manifest = plugin.manifest();
    let own = mochi_plugins::registry::Details::of_plugin(manifest, plugin.dir()).icon;
    (
        manifest.plugin.name.clone(),
        own.unwrap_or_else(|| icon(id).to_owned()),
    )
}

/// A builtin module's icon in the sidebar.
fn icon(module: &str) -> &'static str {
    match module {
        "audio" => "volume_up",
        "auth" => "key",
        "battery" => "battery_full",
        "brightness" => "light_mode",
        "bluetooth" => "bluetooth",
        "capture" => "screenshot_region",
        "clipboard" => "content_paste",
        "clock" => "schedule",
        "colors" => "colorize",
        "drop" => "place_item",
        "emoji" => "mood",
        "control-center" => "space_dashboard",
        "idle" => "bedtime",
        "launcher" => "search",
        "lock" => "lock",
        "media" => "music_note",
        "network" => "wifi",
        "nightlight" => "nightlight",
        "notes" => "sticky_note_2",
        "notifications" => "notifications",
        "osd" => "tune",
        "performance" => "monitor_heart",
        "power" => "power_settings_new",
        "privacy" => "privacy_tip",
        "settings" => "settings",
        "tour" => "tour",
        "timer" => "timer",
        "updater" => "system_update",
        "weather" => "partly_cloudy_day",
        "share" => "screen_share",
        "tray" => "apps",
        "widgets" => "widgets",
        "workspaces" => "view_carousel",
        _ => "extension",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("mochi-settings-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("config.toml")
    }

    fn set(path: &str, value: Json) -> Op {
        Op::Set {
            path: path.to_owned(),
            value,
        }
    }

    /// A text setting whose description lists its values in quotes, like
    /// `"wallpaper"` or `"none"`, is a choice in disguise: the panel would
    /// show a text field where a menu belongs. Make it an enum, or give it
    /// a source or suggestions.
    #[test]
    fn settings_with_a_few_values_are_menus_not_text() {
        let catalog = modules::catalog(Path::new("/nonexistent/config.toml")).unwrap();
        let mut disguised = Vec::new();
        for section in sections(&catalog) {
            for field in &section.fields {
                let free = field.kind == Kind::Text
                    && field.source.is_none()
                    && field.suggestions.is_empty();
                let quoted = field.description.matches('"').count() / 2;
                // Free text whose description quotes examples, not values.
                let examples = ["config.module.weather.place"];
                if free && quoted >= 2 && !examples.contains(&field.path.as_str()) {
                    disguised.push(field.path.clone());
                }
            }
        }
        assert!(
            disguised.is_empty(),
            "text fields that list their values: {disguised:?}"
        );
    }

    #[test]
    fn every_source_is_one_the_panel_knows() {
        const KNOWN: [&str; 16] = [
            "duration",
            "place",
            "output",
            "launcher-provider",
            "command",
            "pam-service",
            "sound-theme",
            "module",
            "app",
            "audio-device",
            "tray-app",
            "player",
            "control-center-card",
            "control-center-page",
            "timezone",
            "file",
        ];
        let catalog = modules::catalog(Path::new("/nonexistent/config.toml")).unwrap();
        let mut found = 0;
        let mut files = Vec::new();
        for section in sections(&catalog) {
            // A map's entries' options too, and where its names come from.
            let options = section
                .fields
                .iter()
                .chain(section.fields.iter().flat_map(|field| &field.entry));
            for field in options {
                if let Some(keys) = &field.keys {
                    assert!(KNOWN.contains(&keys.as_str()), "{}: {keys}", field.path);
                }
                if let Some(source) = &field.source {
                    assert!(KNOWN.contains(&source.as_str()), "{}: {source}", field.path);
                    found += 1;
                }
                // The settings module's chooser knows each filter.
                if let Some(filter) = &field.filter {
                    assert_eq!(field.source.as_deref(), Some("file"), "{}", field.path);
                    assert!(
                        filter == "folder"
                            || mochi_module_settings::files::filter(filter).is_some(),
                        "{}: {filter}",
                        field.path
                    );
                }
                if field.source.as_deref() == Some("file") {
                    files.push(field.path.as_str().to_owned());
                }
            }
        }
        // Idle's two commands, capture's devices, and the rest.
        assert!(found >= 12, "{found}");
        assert!(files.contains(&"config.module.timer.sound_file".to_owned()));
        assert!(files.contains(&"theme.wallpaper".to_owned()));
    }

    #[test]
    fn every_argument_source_is_one_the_panel_knows() {
        // As modules/settings/qml/Option.qml's valuesFor lists them.
        const KNOWN: [&str; 19] = [
            "module",
            "app",
            "audio-device",
            "tray-app",
            "player",
            "control-center-card",
            "output",
            "control-center-page",
            "audio-output",
            "audio-input",
            "audio-app",
            "audio-target",
            "bluetooth-device",
            "brightness-display",
            "desktop-id",
            "power-profile",
            "settings-section",
            "wifi-network",
            "vpn",
        ];
        let catalog = modules::catalog(Path::new("/nonexistent/config.toml")).unwrap();
        let mut found = 0;
        for module in &catalog.modules {
            for action in module.actions() {
                for arg in action.args {
                    if let Some(source) = arg.source {
                        assert!(
                            KNOWN.contains(&source.as_str()),
                            "{} {}: {source}",
                            module.id(),
                            action.name
                        );
                        found += 1;
                    }
                }
            }
        }
        assert!(found >= 15, "{found}");
    }

    #[test]
    fn sections_have_their_own_ids() {
        // The panel finds a page by its id: two with one id show the first
        // for both, as the theme's colors and the colors module once did.
        let catalog = modules::catalog(Path::new("/nonexistent/config.toml")).unwrap();
        let sections = sections(&catalog);
        let mut ids = std::collections::BTreeSet::new();
        for section in &sections {
            assert!(
                ids.insert(section.id.as_str()),
                "two sections are {}",
                section.id
            );
        }
        let themes = sections
            .iter()
            .find(|section| section.id == "themes")
            .unwrap();
        assert_eq!(themes.title, "Themes");
        assert_eq!(themes.path, "theme.colors");
        assert!(
            themes
                .fields
                .iter()
                .any(|field| field.path == "theme.colors.accent")
        );
    }

    #[test]
    fn a_plugins_section_goes_by_its_manifest() {
        let config = temp("plugin-name");
        let home = config.parent().unwrap();
        for (id, heading) in [("chrono", ""), ("meteo", "# Forecast: The next days.\n")] {
            let dir = home.join(id);
            std::fs::create_dir_all(dir.join("views")).unwrap();
            std::fs::write(
                dir.join("mochi-plugin.toml"),
                format!(
                    "[plugin]\nid = \"{id}\"\nname = \"The {id}\"\nversion = \"0.1.0\"\napi = 1\n\
                     [[contributions]]\ntarget = \"control-center\"\nkind = \"card\"\n\
                     id = \"card\"\ntitle = \"{id}\"\nicon = \"alarm\"\nview = \"Card\"\n"
                ),
            )
            .unwrap();
            std::fs::write(
                dir.join("settings.toml"),
                format!("{heading}[module.{id}]\n# How many.\n# count = 1\n"),
            )
            .unwrap();
        }
        std::fs::write(
            home.join("plugins.toml"),
            format!(
                "[plugins.chrono]\nsource = \"path:{0}/chrono\"\n\
                 [plugins.meteo]\nsource = \"path:{0}/meteo\"\n",
                home.display()
            ),
        )
        .unwrap();
        let catalog = modules::catalog(&config).unwrap();
        let sections = sections(&catalog);
        let of = |id: &str| {
            let section = sections.iter().find(|section| section.id == id).unwrap();
            (section.title.as_str(), section.icon.as_str())
        };
        assert_eq!(of("chrono"), ("The chrono", "alarm"));
        // Its settings.toml names it.
        assert_eq!(of("meteo"), ("Forecast", "alarm"));
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn every_module_has_a_section_with_fields() {
        let catalog = modules::catalog(Path::new("/nonexistent/config.toml")).unwrap();
        let sections = sections(&catalog);
        for module in &catalog.modules {
            let section = sections
                .iter()
                .find(|section| section.module.as_deref() == Some(module.id()))
                .unwrap_or_else(|| panic!("no section for {}", module.id()));
            if !module.settings_example().contains(" = ") {
                continue;
            }
            assert!(!section.fields.is_empty(), "{} has no fields", module.id());
        }
        let osd = sections.iter().find(|section| section.id == "osd").unwrap();
        assert_eq!(osd.title, "OSD");
        let timeout = osd
            .fields
            .iter()
            .find(|field| field.path == "config.module.osd.timeout_ms")
            .unwrap();
        assert_eq!(timeout.default, json!(1500));
        assert_eq!(timeout.kind, Kind::Int);
        let accent = sections
            .iter()
            .flat_map(|section| &section.fields)
            .find(|field| field.path == "theme.colors.accent")
            .unwrap();
        assert_eq!(accent.kind, Kind::Color);
        let family = sections
            .iter()
            .flat_map(|section| &section.fields)
            .find(|field| field.path == "theme.text.family")
            .unwrap();
        assert_eq!(family.kind, Kind::Font);
    }

    /// Every value of every example is a field, so nothing
    /// the docs show is missing from the panel.
    #[test]
    fn every_example_key_is_a_field() {
        let catalog = modules::catalog(Path::new("/nonexistent/config.toml")).unwrap();
        let sections = sections(&catalog);
        let paths: Vec<&str> = sections
            .iter()
            .flat_map(|section| &section.fields)
            .map(|field| field.path.as_str())
            .collect();
        let defaults = defaults(&catalog);
        for (file, table) in [("config", &defaults.config), ("theme", &defaults.theme)] {
            let mut missing = Vec::new();
            walk(table, file, &mut |path| {
                if path != "config.modules" && !paths.contains(&path) {
                    missing.push(path.to_owned());
                }
            });
            assert!(missing.is_empty(), "no field for {missing:?}");
        }
    }

    /// schemars puts an enum's undocumented variants ahead of its documented
    /// ones, so the panel would list them out of order: document all of an
    /// enum's variants, or none.
    #[test]
    fn enums_document_all_their_variants_or_none() {
        fn mixed(schema: &Json, path: &str, found: &mut Vec<String>) {
            match schema {
                Json::Object(map) => {
                    if let Some(Json::Array(branches)) = map.get("oneOf") {
                        let grouped = branches.iter().any(|branch| branch.get("enum").is_some());
                        let single = branches.iter().any(|branch| branch.get("const").is_some());
                        if grouped && single {
                            found.push(path.to_owned());
                        }
                    }
                    for (key, value) in map {
                        mixed(value, &format!("{path}.{key}"), found);
                    }
                }
                Json::Array(items) => {
                    for item in items {
                        mixed(item, path, found);
                    }
                }
                _ => {}
            }
        }
        let catalog = modules::catalog(Path::new("/nonexistent/config.toml")).unwrap();
        let mut schemas = vec![
            ("theme".to_owned(), options::schema_of::<Theme>()),
            ("island".to_owned(), options::schema_of::<IslandConfig>()),
            ("bubbles".to_owned(), options::schema_of::<BubblesConfig>()),
            (
                "bento".to_owned(),
                options::schema_of::<mochi_core::BentoConfig>(),
            ),
        ];
        for module in &catalog.modules {
            if let Some(schema) = module.settings_schema() {
                schemas.push((module.id().to_owned(), schema));
            }
        }
        let mut found = Vec::new();
        for (name, schema) in &schemas {
            mixed(schema, name, &mut found);
        }
        assert!(
            found.is_empty(),
            "enums with only some variants documented: {found:?}"
        );
    }

    fn walk(table: &Table, prefix: &str, visit: &mut impl FnMut(&str)) {
        for (key, value) in table {
            let path = format!("{prefix}.{key}");
            match value {
                Value::Table(inner) => walk(inner, &path, visit),
                _ => visit(&path),
            }
        }
    }

    #[test]
    fn the_bubble_editor_arranges_placements() {
        let config = temp("arrange");
        std::fs::write(
            &config,
            "modules = [\"idle\", \"network\", \"battery\"]\n\n[bubbles.battery]\nshow = false\n",
        )
        .unwrap();
        let (mut store, _) = Store::load(&config, None).unwrap();

        // The editor knows where each module's bubbles go by default.
        let snapshot = store.snapshot();
        let network = snapshot["modules"]
            .as_array()
            .unwrap()
            .iter()
            .find(|module| module["id"] == "network")
            .unwrap();
        assert_eq!(network["bubbles"]["area"], "right");
        assert_eq!(network["bubbles"]["group"], "status");
        assert_eq!(snapshot["placements"]["battery"], json!({ "show": false }));

        // A drag: network to the left, first, and battery shown again.
        let loaded = store
            .change(&Op::Arrange(json!({
                "network": { "area": "left", "order": 0 },
                "battery": { "show": null, "order": 1 },
            })))
            .unwrap();
        let network = &loaded.config.bubbles.modules["network"];
        assert_eq!(
            (network.area, network.order),
            (Some(mochi_protocol::Area::Left), Some(0))
        );
        // The file hides it, so showing it again takes a setting of its own.
        assert_eq!(loaded.config.bubbles.modules["battery"].show, Some(true));

        // Only placement keys, of their kinds, and real areas.
        for bad in [
            json!({ "network": { "colour": "red" } }),
            json!({ "network": { "show": "yes" } }),
            json!({ "network": { "area": "middle" } }),
        ] {
            assert!(store.change(&Op::Arrange(bad.clone())).is_err(), "{bad}");
        }
        assert_eq!(
            store.snapshot()["placements"]["network"],
            json!({ "area": "left", "order": 0 })
        );
    }

    #[test]
    fn taking_out_an_entry_the_file_has_turns_it_off() {
        let config = temp("take-out");
        std::fs::write(
            &config,
            "modules = [\"idle\", \"launcher\", \"workspaces\"]\n\n\
             [module.launcher.engines.crates]\nurl = \"https://crates.io/search?q=%s\"\n\n\
             [module.launcher.providers.calculator]\nprefix = \"c\"\n\n\
             [module.workspaces.labels]\nDP-3 = \"Main\"\n",
        )
        .unwrap();
        let (mut store, _) = Store::load(&config, None).unwrap();
        let changed = |store: &Store, parts: &[&str]| {
            changes::get(&store.changes.config, parts).map(options::to_json)
        };

        store
            .change(&set("config.module.launcher.engines.crates", Json::Null))
            .unwrap();
        assert_eq!(
            changed(&store, &["module", "launcher", "engines", "crates"]),
            Some(json!({ "url": "" }))
        );
        store
            .change(&set(
                "config.module.launcher.providers.calculator",
                Json::Null,
            ))
            .unwrap();
        assert_eq!(
            changed(&store, &["module", "launcher", "providers", "calculator"]),
            Some(json!({ "enabled": false }))
        );
        store
            .change(&set("config.module.workspaces.labels.DP-3", json!("")))
            .unwrap();
        assert_eq!(
            changed(&store, &["module", "workspaces", "labels", "DP-3"]),
            Some(json!(""))
        );

        // One the panel added goes with its change, and an emptied label
        // the file doesn't have leaves nothing behind.
        store
            .change(&set("config.module.launcher.engines.docs", json!({})))
            .unwrap();
        store
            .change(&set("config.module.launcher.engines.docs", Json::Null))
            .unwrap();
        assert_eq!(
            changed(&store, &["module", "launcher", "engines", "docs"]),
            None
        );
        store
            .change(&set("config.module.workspaces.labels.HDMI-A-1", json!("")))
            .unwrap();
        assert_eq!(
            changed(&store, &["module", "workspaces", "labels", "HDMI-A-1"]),
            None
        );
    }

    #[test]
    fn changes_apply_save_and_go_once_the_file_says_them() {
        let config = temp("apply");
        std::fs::write(&config, "modules = [\"idle\", \"osd\"]\n").unwrap();
        let (mut store, loaded) = Store::load(&config, None).unwrap();
        assert_eq!(loaded.theme, Theme::default());

        let loaded = store
            .change(&set("theme.colors.accent", json!("#30d158")))
            .unwrap();
        assert_eq!(loaded.theme.colors.accent.as_str(), "#30d158");
        store
            .change(&set("config.module.osd.timeout_ms", json!(2000)))
            .unwrap();
        let saved = Changes::load(&Changes::path(&config)).unwrap();
        assert_eq!(
            changes::get(&saved.config, &["module", "osd", "timeout_ms"]),
            Some(&Value::Integer(2000))
        );

        // A bad value changes nothing.
        let error = store
            .change(&set("theme.motion.damping", json!(3.0)))
            .unwrap_err();
        assert!(error.contains("damping"), "{error}");
        let error = store
            .change(&set("config.module.osd.timeout_ms", json!("soon")))
            .unwrap_err();
        assert!(error.contains("soon"), "{error}");

        // The user pastes the export into their files and reloads.
        let nix = store.export("nix").unwrap();
        assert!(nix.contains("osd.timeout_ms = 2000;"), "{nix}");
        assert!(
            nix.contains("theme = {\n  colors.accent = \"#30d158\";"),
            "{nix}"
        );
        let toml = store.export("toml").unwrap();
        let (config_part, theme_part) = toml.split_once("# theme.toml\n").unwrap();
        std::fs::write(&config, config_part.trim_start_matches("# config.toml\n")).unwrap();
        std::fs::write(config.with_file_name("theme.toml"), theme_part).unwrap();
        store.reload().unwrap();
        assert!(
            !Changes::path(&config).exists(),
            "the changes should be gone"
        );
        assert_eq!(store.snapshot()["changes"], json!(false));
        std::fs::remove_dir_all(config.parent().unwrap()).unwrap();
    }

    #[test]
    fn without_a_module_list_the_panel_shows_the_default_modules_on() {
        let config = temp("default-modules");
        std::fs::write(&config, "").unwrap();
        let (store, _) = Store::load(&config, None).unwrap();
        assert_eq!(
            store.snapshot()["enabled"],
            json!(mochi_core::config::DEFAULT_MODULES)
        );
        std::fs::remove_dir_all(config.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_failed_reload_keeps_the_modules_flag() {
        let config = temp("modules-flag");
        let (mut store, _) = Store::load(&config, Some(vec!["idle".into()])).unwrap();
        std::fs::write(&config, "modules = [\"nope\"]\n").unwrap();
        assert!(store.reload().is_ok(), "--modules replaces the list");
        std::fs::write(&config, "this isn't toml").unwrap();
        assert!(store.reload().is_err());
        std::fs::write(&config, "").unwrap();
        assert_eq!(store.reload().unwrap().config.modules, ["idle"]);
        std::fs::remove_dir_all(config.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_preset_picked_here_replaces_the_files_colors() {
        let config = temp("preset");
        let theme = config.with_file_name("theme.toml");
        std::fs::write(
            &theme,
            "[colors]\naccent = \"#b4befe\"\nsurface = \"#1e1e2e\"\n\n[text]\nfamily = \"Iosevka\"\n",
        )
        .unwrap();
        let (mut store, loaded) = Store::load(&config, None).unwrap();
        assert_eq!(loaded.theme.colors.accent.as_str(), "#b4befe");
        let palette = |preset: &str| mochi_core::palette::colors(preset, false, "auto").unwrap();
        let accent = |preset: &str| palette(preset)["accent"].as_str().unwrap().to_owned();

        // Tried, then picked: the preset's colors, not the file's.
        let loaded = store
            .change(&Op::Preview {
                values: vec![("theme.preset".into(), json!("nord"))],
                replace: true,
            })
            .unwrap();
        assert_eq!(loaded.theme.colors.accent.as_str(), accent("nord"));
        let loaded = store
            .change(&set("theme.preset", json!("gruvbox")))
            .unwrap();
        assert_eq!(loaded.theme.colors.accent.as_str(), accent("gruvbox"));
        assert_eq!(
            loaded.theme.colors.surface.as_str(),
            palette("gruvbox")["surface"].as_str().unwrap()
        );

        // A color picked after it goes on it, and a new preset replaces it.
        let loaded = store
            .change(&set("theme.colors.accent", json!("#30d158")))
            .unwrap();
        assert_eq!(loaded.theme.colors.accent.as_str(), "#30d158");
        let loaded = store
            .change(&set("theme.preset", json!("obsidian")))
            .unwrap();
        assert_eq!(loaded.theme.colors.accent.as_str(), accent("obsidian"));
        let saved = Changes::load(&Changes::path(&config)).unwrap();
        assert_eq!(
            saved.theme,
            toml::from_str("preset = \"obsidian\"").unwrap()
        );

        // The copy has none of the file's colors, and no preset since
        // obsidian is the default, so pasting it gives what the panel
        // shows, and the change goes.
        let nix = store.export("nix").unwrap();
        assert!(!nix.contains("colors"), "{nix}");
        assert!(nix.contains("text.family = \"Iosevka\";"), "{nix}");
        let toml = store.export("toml").unwrap();
        let (_, theme_part) = toml.split_once("# theme.toml\n").unwrap();
        std::fs::write(&theme, theme_part).unwrap();
        let loaded = store.reload().unwrap();
        assert_eq!(loaded.theme.colors.accent.as_str(), accent("obsidian"));
        assert!(!Changes::path(&config).exists());

        // Reset, the file's colors are back.
        std::fs::write(&theme, "[colors]\naccent = \"#b4befe\"\n").unwrap();
        store.reload().unwrap();
        store.change(&set("theme.preset", json!("nord"))).unwrap();
        let loaded = store
            .change(&Op::Reset {
                path: "theme.preset".into(),
            })
            .unwrap();
        assert_eq!(loaded.theme.colors.accent.as_str(), "#b4befe");
        std::fs::remove_dir_all(config.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_bento_is_tried_then_merged_and_its_plugins_export() {
        let config = temp("bento");
        std::fs::write(
            config.with_file_name("bento.toml"),
            "[plugins.hello]\nsource = \"git:github.com/User/hello\"\n",
        )
        .unwrap();
        let (mut store, _) = Store::load(&config, None).unwrap();
        let bento = Changes {
            config: toml::from_str(
                "modules = [\"idle\", \"hello\"]\n[module.osd]\ntimeout_ms = 2500\n",
            )
            .unwrap(),
            theme: toml::from_str("preset = \"nord\"").unwrap(),
        };

        // Tried, it applies without being saved.
        let loaded = store.change(&Op::Try(bento.clone())).unwrap();
        assert_eq!(loaded.config.modules, ["idle", "hello"]);
        assert!(!Changes::path(&config).exists());

        // Merged, it's kept, and what was tried of it goes.
        store.change(&Op::Merge(bento)).unwrap();
        let saved = Changes::load(&Changes::path(&config)).unwrap();
        assert_eq!(
            changes::get(&saved.theme, &["preset"]),
            Some(&Value::String("nord".into()))
        );
        assert_eq!(store.snapshot()["previewing"], json!(false));

        let nix = store.export("nix").unwrap();
        assert!(
            nix.contains("plugins = {\n  hello = \"git:github.com/User/hello\";"),
            "{nix}"
        );
        std::fs::remove_dir_all(config.parent().unwrap()).unwrap();
    }

    #[test]
    fn resetting_goes_back_to_the_file() {
        let config = temp("reset");
        std::fs::write(&config, "[module.osd]\ntimeout_ms = 900\n").unwrap();
        let (mut store, _) = Store::load(&config, None).unwrap();
        let timeout = |store: &Store| {
            store.snapshot()["sections"]
                .as_array()
                .unwrap()
                .iter()
                .flat_map(|section| section["fields"].as_array().unwrap())
                .find(|field| field["path"] == "config.module.osd.timeout_ms")
                .cloned()
                .unwrap()
        };
        assert_eq!(timeout(&store)["changed"], json!(false));
        store
            .change(&set("config.module.osd.timeout_ms", json!(2000)))
            .unwrap();
        store
            .change(&set("config.module.osd.volume", json!(false)))
            .unwrap();
        assert_eq!(timeout(&store)["changed"], json!(true));
        assert_eq!(timeout(&store)["saved"], json!(900));

        // The file's 900, not the default 1500.
        store
            .change(&Op::Reset {
                path: "config.module.osd.timeout_ms".to_owned(),
            })
            .unwrap();
        assert_eq!(timeout(&store)["value"], json!(900));
        assert_eq!(timeout(&store)["changed"], json!(false));
        assert!(!store.changes.is_empty(), "volume is still changed");

        // A whole section.
        store
            .change(&Op::Reset {
                path: "config.module.osd".to_owned(),
            })
            .unwrap();
        assert!(store.changes.is_empty());
        assert!(
            store
                .change(&Op::Reset {
                    path: "config.module.nope".to_owned()
                })
                .is_err()
        );
        std::fs::remove_dir_all(config.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_preview_applies_without_being_saved() {
        let config = temp("preview");
        let (mut store, _) = Store::load(&config, None).unwrap();
        let tried = |store: &mut Store, values: &[(&str, Json)], replace| {
            store.change(&Op::Preview {
                values: values
                    .iter()
                    .map(|(path, value)| ((*path).to_owned(), value.clone()))
                    .collect(),
                replace,
            })
        };
        let loaded = tried(&mut store, &[("theme.layout.mode", json!("notch"))], false).unwrap();
        assert_eq!(loaded.theme.layout.mode, mochi_protocol::Mode::Notch);
        assert!(!Changes::path(&config).exists(), "a preview is never saved");
        assert_eq!(store.snapshot()["previewing"], json!(true));

        // Replacing drops what was tried before.
        let loaded = tried(
            &mut store,
            &[("theme.colors.accent", json!("#30d158"))],
            true,
        )
        .unwrap();
        assert_eq!(loaded.theme.layout.mode, mochi_protocol::Mode::Island);
        assert_eq!(loaded.theme.colors.accent.as_str(), "#30d158");
        assert!(tried(&mut store, &[("theme.motion.damping", json!(5))], false).is_err());

        // Keeping saves it as a change.
        store.change(&Op::Keep).unwrap();
        assert_eq!(store.snapshot()["previewing"], json!(false));
        let saved = Changes::load(&Changes::path(&config)).unwrap();
        assert_eq!(
            changes::get(&saved.theme, &["colors", "accent"]),
            Some(&Value::String("#30d158".into()))
        );

        // A reload forgets what was tried.
        tried(
            &mut store,
            &[("theme.layout.anchor", json!("bottom"))],
            false,
        )
        .unwrap();
        let loaded = store.reload().unwrap();
        assert_eq!(loaded.theme.layout.anchor, mochi_protocol::Anchor::Top);
        assert_eq!(loaded.theme.colors.accent.as_str(), "#30d158");
        std::fs::remove_dir_all(config.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_section_edits_as_toml() {
        let config = temp("edit");
        let (mut store, _) = Store::load(&config, None).unwrap();
        let text = store.text("config.module.osd").unwrap();
        assert!(text.contains("timeout_ms = 1500"), "{text}");
        store
            .change(&Op::Edit {
                path: "config.module.osd".to_owned(),
                text: text.replace("1500", "2500"),
            })
            .unwrap();
        assert_eq!(
            store.changes.config,
            toml::from_str::<Table>("[module.osd]\ntimeout_ms = 2500").unwrap()
        );
        let error = store
            .change(&Op::Edit {
                path: "config.module.osd".to_owned(),
                text: "timeot_ms = 2".to_owned(),
            })
            .unwrap_err();
        assert!(error.contains("timeot_ms"), "{error}");
        std::fs::remove_dir_all(config.parent().unwrap()).unwrap();
    }

    #[test]
    fn changes_that_no_longer_fit_are_set_aside() {
        let config = temp("stale");
        std::fs::write(
            Changes::path(&config),
            "[config.module.osd]\nrenamed_option = 1\n",
        )
        .unwrap();
        let (mut store, loaded) = Store::load(&config, None).unwrap();
        assert_eq!(loaded.config, Config::default());
        assert!(store.changes.is_empty());
        assert!(store.ignored().unwrap().contains("renamed_option"));
        // The panel offers to undo them, and that drops them.
        assert_eq!(store.snapshot()["changes"], true);
        store.change(&Op::Discard).unwrap();
        assert_eq!(store.ignored(), None);
        assert_eq!(store.snapshot()["changes"], false);
        assert!(!Changes::path(&config).exists());

        std::fs::write(Changes::path(&config), "not toml").unwrap();
        let (mut store, _) = Store::load(&config, None).unwrap();
        assert!(store.ignored().is_some());
        store.change(&Op::Discard).unwrap();
        assert!(!Changes::path(&config).exists());
        std::fs::remove_dir_all(config.parent().unwrap()).unwrap();
    }

    /// A plugin's bubble was moved in the panel, then the plugin removed:
    /// the other changes still apply.
    #[test]
    fn changes_for_a_module_that_is_gone_are_skipped_alone() {
        let config = temp("gone");
        let file = Changes::path(&config);
        let text = "[config]\nmodules = [\"osd\", \"was-here\"]\n\
                    [config.bubbles]\nnews_ms = 100\n\
                    [config.bubbles.was-here]\narea = \"center-left\"\norder = 1\n\
                    [config.bubbles.media]\norder = 7\n\
                    [config.module.was-here]\nsize = 3\n";
        std::fs::write(&file, text).unwrap();
        let (mut store, loaded) = Store::load(&config, None).unwrap();
        assert_eq!(store.ignored(), None);
        assert_eq!(loaded.config.modules, ["osd"]);
        assert_eq!(loaded.config.bubbles.news_ms, 100);
        assert_eq!(loaded.config.bubbles.modules["media"].order, Some(7));
        // Reading them leaves the file alone; Bento's remove tidies it.
        assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
        store.tidy();
        assert_eq!(
            Changes::load(&file).unwrap().config,
            toml::from_str::<Table>(
                "modules = [\"osd\"]\nbubbles.news_ms = 100\nbubbles.media.order = 7"
            )
            .unwrap()
        );
        std::fs::remove_dir_all(config.parent().unwrap()).unwrap();
    }
}
