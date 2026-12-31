//! The settings panel's side of the daemon: `config.toml` and `theme.toml`
//! as read, the panel's changes over them (`changes.toml`), every option's
//! default, and the sections the panel shows.
//!
//! The daemon reads the files through here, at startup and on reload, so
//! the changes apply even when the settings module isn't enabled.

use std::path::{Path, PathBuf};

use mochi_core::changes::{self, Changes, File};
use mochi_core::options::page::shell;
use mochi_core::options::{self, Category, Comments, Field, Kind, Page, Section};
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
    pub description: String,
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
        // Or where a module's bubbles are.
        let known = self.sections.iter().any(|section| section.path == path)
            || path
                .strip_prefix("config.bubbles.")
                .is_some_and(|id| self.available.iter().any(|module| module.id == id));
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
        let own = own_look(&theme, &palette);
        // The files' look may be no theme's either: what undoing gives back.
        let own_before =
            own_look(&saved_theme, &self.palette(self.base.get(File::Theme))).is_some();
        let light = mochi_core::config::is_light(&theme, self.system_light);
        let enabled: Vec<String> = match changes::get(&config, &["modules"]) {
            Some(Value::Array(ids)) => ids
                .iter()
                .filter_map(|id| id.as_str().map(str::to_owned))
                .collect(),
            _ => Vec::new(),
        };
        let runs = |module: &str| enabled.iter().any(|id| id == module);
        let sections: Vec<Json> = self
            .sections
            .iter()
            .map(|section| {
                let fields: Vec<Json> = section
                    .fields
                    .iter()
                    // The basics leave out what belongs to a module that
                    // doesn't run.
                    .filter(|field| section.id != BASICS || module_of(&field.path).is_none_or(runs))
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
                        if field["path"] == "theme.preset" {
                            if light {
                                lighten(&mut field);
                            }
                            if let Some(own) = &own {
                                field["own_look"] = json!(own);
                            }
                            field["own_look_before"] = Json::Bool(own_before);
                        }
                        if field.get("suggestions").is_some() {
                            field["suggestions"] = installed(&field);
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
                    let on = runs(module);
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
                    "description": module.description,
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
        // The modules whose bubbles the bubble editor moved.
        let moved: Vec<&String> = match self.changes.config.get("bubbles") {
            Some(Value::Table(bubbles)) => bubbles
                .iter()
                .filter(|(_, value)| value.is_table())
                .map(|(module, _)| module)
                .collect(),
            _ => Vec::new(),
        };
        json!({
            "categories": categories(&self.sections),
            "sections": sections,
            "modules": modules,
            "moved": moved,
            "ignored": self.ignored,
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

/// The module whose option `path` is.
fn module_of(path: &str) -> Option<&str> {
    path.strip_prefix("config.module.")?.split('.').next()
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

/// A field's ready-made values: programs that are installed, Mochi's own
/// commands and plain values.
fn installed(field: &Json) -> Json {
    let programs = field["source"] != "command";
    let kept: Vec<Json> = field["suggestions"]
        .as_array()
        .into_iter()
        .flatten()
        // A command's program must be there; a plain value, like a time
        // format, always is.
        .filter(|suggestion| {
            let value = suggestion.get("value").unwrap_or(suggestion);
            match value.get(0).filter(|_| programs) {
                Some(program) => program.as_str().is_some_and(mochi_core::process::installed),
                None => true,
            }
        })
        .cloned()
        .collect();
    Json::Array(kept)
}

/// The panel's sidebar: each place with its icon and its pages, by section
/// id. The plugins come after them, see [`categories`].
const CATEGORIES: [(&str, &str, &str, &[&str]); 14] = [
    ("basics", "Basics", "home", &["basics"]),
    (
        "appearance",
        "Appearance",
        "palette",
        &["themes", "text", "layout", "motion"],
    ),
    (
        "shell",
        "Island and bubbles",
        "crop_16_9",
        &["island", "idle", "bubbles", "workspaces", "tray", "osd"],
    ),
    (
        "notifications",
        "Notifications",
        "notifications",
        &["notifications"],
    ),
    (
        "control-center",
        "Control center",
        "space_dashboard",
        &["control-center"],
    ),
    (
        "tools",
        "Launcher and tools",
        "search",
        &["launcher", "clipboard", "emoji", "colors", "drop"],
    ),
    ("sound", "Sound and music", "volume_up", &["audio", "media"]),
    (
        "connections",
        "Network and Bluetooth",
        "wifi",
        &["network", "bluetooth"],
    ),
    (
        "computer",
        "Screen and power",
        "light_mode",
        &[
            "brightness",
            "nightlight",
            "battery",
            "power",
            "performance",
        ],
    ),
    (
        "security",
        "Lock and privacy",
        "lock",
        &["lock", "auth", "privacy"],
    ),
    (
        "captures",
        "Capture and sharing",
        "screenshot_region",
        &["capture", "share"],
    ),
    (
        "time",
        "Time and weather",
        "schedule",
        &["clock", "timer", "weather"],
    ),
    ("desktop", "Desktop", "widgets", &["widgets", "notes"]),
    (
        "mochi",
        "About Mochi",
        "info",
        &["about", "updater", "modules", "tour"],
    ),
];

/// The heading over Bento's pages and the plugins'.
const PLUGINS: &str = "Plugins";

/// Where Bento's pages are in the sidebar: a place's id, and its page's.
/// `settings open plugins` opens the first.
const BENTO: [(&str, &str); 3] = [
    ("plugins", "bento"),
    ("bento-installed", "bento-installed"),
    ("bento-share", "bento-share"),
];

/// The sidebar, with the pages of the modules that are there: Mochi's own
/// places, then Bento's pages and each plugin under a heading.
fn categories(sections: &[Section]) -> Vec<Category> {
    let own = CATEGORIES.iter().map(|(id, title, icon, pages)| Category {
        id: (*id).to_owned(),
        title: (*title).to_owned(),
        group: String::new(),
        icon: (*icon).to_owned(),
        sections: pages
            .iter()
            .filter(|page| sections.iter().any(|section| section.id == **page))
            .map(|page| (*page).to_owned())
            .collect(),
    });
    let alone = |id: String, section: &Section| Category {
        id,
        title: section.title.clone(),
        group: PLUGINS.to_owned(),
        icon: section.icon.clone(),
        sections: vec![section.id.clone()],
    };
    let bento = BENTO.iter().filter_map(|(id, page)| {
        let section = sections.iter().find(|section| section.id == *page)?;
        Some(alone((*id).to_owned(), section))
    });
    // A plugin may be called like one of the places above.
    let plugins = sections
        .iter()
        .filter(|section| section.plugin)
        .map(|section| alone(format!("plugin-{}", section.id), section));
    own.chain(bento).chain(plugins).collect()
}

/// A page's words. A builtin's are checked in a test.
fn page(text: &str) -> Page {
    Page::parse(text).unwrap_or_else(|error| {
        tracing::warn!("a settings page doesn't parse: {error}");
        Page::default()
    })
}

/// A page of the panel, its fields as `page` words them. `root` is where
/// the page's keys start.
fn laid(id: &str, path: &str, icon: &str, page: &Page, root: &str, fields: Vec<Field>) -> Section {
    let (headings, fields) = page.lay(fields, root);
    Section {
        id: id.to_owned(),
        path: path.to_owned(),
        title: page.title.clone(),
        description: page.summary.clone(),
        note: page.note.clone(),
        find: page.find.clone(),
        icon: icon.to_owned(),
        headings,
        fields,
        ..Section::default()
    }
}

/// The swatches of `theme` when its own `[colors]` make it another look than
/// its preset's `palette`: the panel then doesn't say that preset is in use.
/// Another accent, or a clearer background, is still the preset.
fn own_look(theme: &Table, palette: &Table) -> Option<Vec<String>> {
    let swatches = |table: &Table| -> Option<Vec<String>> {
        mochi_core::palette::SWATCHES
            .iter()
            .map(|role| {
                changes::get(table, &["colors", role])
                    .and_then(Value::as_str)
                    .map(str::to_ascii_lowercase)
            })
            .collect()
    };
    // `#aarrggbb` without its alpha.
    let solid = |color: &str| color[color.len().saturating_sub(6)..].to_owned();
    let own = swatches(theme)?;
    let differ = own
        .iter()
        .zip(swatches(palette)?)
        .filter(|(own, preset)| solid(own) != solid(preset))
        .count();
    (differ > 1).then_some(own)
}

/// The themes to pick in their light version, as they'd look.
fn lighten(field: &mut Json) {
    let choices = field.get_mut("choices").and_then(Json::as_array_mut);
    for choice in choices.into_iter().flatten() {
        let id = choice["value"].as_str().unwrap_or_default();
        let colors = mochi_core::palette::swatches(id, true);
        if !colors.is_empty() {
            choice["colors"] = json!(colors);
        }
    }
}

/// The panel's pages.
fn sections(catalog: &Catalog) -> Vec<Section> {
    let theme_defaults = Table::try_from(Theme::default()).expect("the theme serializes");
    let theme_comments = Comments::parse(examples::THEME);
    let theme_fields = |schema: &Json, table: &str| {
        options::fields(schema, "theme", table, &theme_comments, &theme_defaults)
    };
    // The preset, its light or dark version, and the wallpaper are on the
    // Theme page, with the colors.
    let mut look: Vec<Field> = theme_fields(&options::schema_of::<Theme>(), "")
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
    look.extend(theme_fields(&options::schema_of::<Colors>(), "colors"));
    // The colors' page is "themes", since the color picker's module has
    // "colors".
    let mut out = vec![laid(
        "themes",
        "theme.colors",
        "palette",
        &page(shell::THEMES),
        "theme",
        look,
    )];
    for (id, icon, text, schema) in [
        (
            "text",
            "text_fields",
            shell::TEXT,
            options::schema_of::<Text>(),
        ),
        (
            "layout",
            "dashboard",
            shell::LAYOUT,
            options::schema_of::<Layout>(),
        ),
        (
            "motion",
            "animation",
            shell::MOTION,
            options::schema_of::<Motion>(),
        ),
    ] {
        let path = format!("theme.{id}");
        let fields = theme_fields(&schema, id);
        out.push(laid(id, &path, icon, &page(text), &path, fields));
    }

    let config_defaults = defaults(catalog).config;
    // Bento's first page holds the switch that turns Bento on, which the
    // page draws as its consent; search still finds it.
    for (id, icon, text, example, schema) in [
        (
            "island",
            "crop_16_9",
            shell::ISLAND,
            examples::ISLAND,
            options::schema_of::<IslandConfig>(),
        ),
        (
            "bubbles",
            "bubble_chart",
            shell::BUBBLES,
            examples::BUBBLES,
            options::schema_of::<BubblesConfig>(),
        ),
        (
            "bento",
            "storefront",
            shell::BENTO,
            examples::BENTO,
            options::schema_of::<mochi_core::BentoConfig>(),
        ),
    ] {
        let path = format!("config.{id}");
        let comments = Comments::parse(example);
        let fields = options::fields(&schema, "config", id, &comments, &config_defaults);
        out.push(laid(id, &path, icon, &page(text), &path, fields));
    }

    // The list of modules, which the panel shows as a switch per module.
    out.push(laid(
        "modules",
        "config.modules",
        "extension",
        &page(shell::MODULES),
        "config.modules",
        vec![Field {
            path: "config.modules".to_owned(),
            kind: Kind::List,
            items: Some(Kind::Text),
            source: Some("module".to_owned()),
            default: json!(mochi_core::config::DEFAULT_MODULES),
            ..Field::blank()
        }],
    ));

    for module in &catalog.modules {
        let id = module.id();
        let plugin = catalog.plugins.contains_key(id);
        let comments = Comments::parse(&example(catalog, module.as_ref()));
        let table = format!("module.{id}");
        let schema = module.settings_schema().unwrap_or_else(|| json!({}));
        let path = format!("config.{table}");
        let (_, icon) = called(catalog, id);
        let words = words(catalog, module.as_ref());
        let fields = options::fields(&schema, "config", &table, &comments, &config_defaults);
        out.push(Section {
            module: Some(id.to_owned()),
            plugin,
            ..laid(id, &path, &icon, &words, &path, fields)
        });
    }
    // The pages the panel draws itself: what Bento installed, sharing this
    // setup, the panel's changes, and which Mochi runs on what.
    for (id, icon, text) in [
        ("bento-installed", "inventory_2", shell::BENTO_INSTALLED),
        ("bento-share", "ios_share", shell::BENTO_SHARE),
        ("changes", "edit_note", shell::CHANGES),
        ("about", "info", shell::ABOUT),
    ] {
        out.push(laid(id, id, icon, &page(text), id, Vec::new()));
    }
    // The options most people change first, from their own pages.
    let basics = page(shell::BASICS);
    let picked: Vec<Field> = basics
        .keys()
        .filter_map(|key| {
            out.iter()
                .flat_map(|section| &section.fields)
                .find(|field| field.path == key)
                .cloned()
        })
        .collect();
    out.push(laid(BASICS, BASICS, "home", &basics, "", picked));
    out
}

/// The page with the options most people change first, each a copy of the
/// one on its own page.
const BASICS: &str = "basics";

/// How a module's page reads: its `panel.toml`, with the name and the
/// description a plugin gives elsewhere when it has none.
fn words(catalog: &Catalog, module: &dyn Module) -> Page {
    let id = module.id();
    let mut page = match catalog.plugins.get(id) {
        Some(plugin) => plugin.page().clone(),
        None => page(module.settings_page()),
    };
    if page.title.is_empty() || page.summary.is_empty() {
        let (title, description) = Comments::parse(&example(catalog, module))
            .heading(&format!("module.{id}"))
            .unwrap_or_default();
        if page.title.is_empty() {
            page.title = if title.is_empty() {
                called(catalog, id).0
            } else {
                title
            };
        }
        if page.summary.is_empty() {
            page.summary = description;
        }
    }
    // What its manifest says in one line, else.
    if page.summary.is_empty()
        && let Some(plugin) = catalog.plugins.get(id)
    {
        page.summary = plugin.manifest().plugin.description.clone();
    }
    page
}

fn available(catalog: &Catalog) -> Vec<Available> {
    catalog
        .modules
        .iter()
        .map(|module| {
            let id = module.id();
            let page = words(catalog, module.as_ref());
            Available {
                id: id.to_owned(),
                title: page.title,
                description: page.summary,
                icon: called(catalog, id).1,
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
        // As the example describes them, before the page's own words.
        let raw = catalog.modules.iter().map(|module| {
            options::fields(
                &module.settings_schema().unwrap_or_default(),
                "config",
                &format!("module.{}", module.id()),
                &Comments::parse(module.settings_example()),
                &Table::new(),
            )
        });
        for fields in raw {
            for field in &fields {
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
        const KNOWN: [&str; 17] = [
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
            "control-center-icon",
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
        assert_eq!(themes.path, "theme.colors");
        assert!(
            themes
                .fields
                .iter()
                .any(|field| field.path == "theme.colors.accent")
        );
    }

    /// The builtin pages with their words, as `(section, page, root)`.
    fn builtin_pages(catalog: &Catalog) -> Vec<(String, Page, String)> {
        let shell = [
            ("basics", shell::BASICS, ""),
            ("themes", shell::THEMES, "theme"),
            ("text", shell::TEXT, "theme.text"),
            ("layout", shell::LAYOUT, "theme.layout"),
            ("motion", shell::MOTION, "theme.motion"),
            ("island", shell::ISLAND, "config.island"),
            ("bubbles", shell::BUBBLES, "config.bubbles"),
            ("modules", shell::MODULES, "config.modules"),
            ("bento", shell::BENTO, "config.bento"),
            ("bento-installed", shell::BENTO_INSTALLED, ""),
            ("bento-share", shell::BENTO_SHARE, ""),
            ("changes", shell::CHANGES, ""),
            ("about", shell::ABOUT, ""),
        ]
        .map(|(id, text, root)| (id.to_owned(), text, root.to_owned()));
        let modules = catalog.modules.iter().map(|module| {
            let id = module.id().to_owned();
            let root = format!("config.module.{id}");
            (id, module.settings_page(), root)
        });
        shell
            .into_iter()
            .chain(modules)
            .map(|(id, text, root)| {
                let page = Page::parse(text).unwrap_or_else(|error| panic!("{id}: {error}"));
                (id, page, root)
            })
            .collect()
    }

    /// Someone who never opens the TOML files reads only these words, so
    /// every option has some, and none is left from an option that's gone.
    #[test]
    fn every_option_has_its_words() {
        let catalog = modules::catalog(Path::new("/nonexistent/config.toml")).unwrap();
        let sections = sections(&catalog);
        let ids: Vec<&str> = sections.iter().map(|section| section.id.as_str()).collect();
        for (id, page, root) in builtin_pages(&catalog) {
            let section = sections.iter().find(|section| section.id == id).unwrap();
            assert!(!page.title.is_empty() && !page.summary.is_empty(), "{id}");
            assert!(!section.fields.is_empty() || page.groups.is_empty(), "{id}");
            let mut named: Vec<String> = page
                .keys()
                .map(|key| match (root.as_str(), key) {
                    ("", path) => path.to_owned(),
                    (root, "") => root.to_owned(),
                    (root, key) => format!("{root}.{key}"),
                })
                .collect();
            let order: Vec<&str> = section
                .fields
                .iter()
                .map(|field| field.path.as_str())
                .collect();
            assert_eq!(named, order, "{id}: the page and its options differ");
            named.sort();
            named.dedup();
            assert_eq!(named.len(), order.len(), "{id}: an option is there twice");
            let mut titles = std::collections::BTreeSet::new();
            for heading in &section.headings {
                assert!(
                    titles.insert(&heading.title),
                    "{id}: {} twice",
                    heading.title
                );
                if let Some(more) = &heading.more {
                    assert!(ids.contains(&more.as_str()), "{id}: no page {more}");
                }
            }
        }
    }

    /// The words themselves: a name for every option and choice, and
    /// dependencies on options of the same page.
    #[test]
    fn the_words_fit_their_options() {
        const CONTROLS: [&str; 4] = ["themes", "pictures", "number", "order"];
        let catalog = modules::catalog(Path::new("/nonexistent/config.toml")).unwrap();
        let sections = sections(&catalog);
        for (id, page, _) in builtin_pages(&catalog) {
            let section = sections.iter().find(|section| section.id == id).unwrap();
            let looks = page.groups.iter().flat_map(|group| &group.options);
            for (look, field) in looks.zip(&section.fields) {
                let path = &field.path;
                assert!(!look.title.is_empty(), "{path} has no title");
                for value in look.choices.keys() {
                    // Ready-made commands go by their program.
                    let ready = field
                        .suggestions
                        .iter()
                        .any(|ready| ready["value"][0] == value.as_str());
                    assert!(
                        ready || field.choices.iter().any(|choice| choice.value == *value),
                        "{path} has no choice {value}"
                    );
                }
                for entry in &look.entry {
                    assert!(
                        field.entry.iter().any(|option| option.path == entry.key),
                        "{path} has no {} in its entries",
                        entry.key
                    );
                }
                for when in &field.when {
                    assert!(
                        section.fields.iter().any(|field| field.path == when.path),
                        "{path} depends on {}, which isn't on its page",
                        when.path
                    );
                }
                if let Some(control) = &field.control {
                    assert!(CONTROLS.contains(&control.as_str()), "{path}: {control}");
                }
                // Something to show in place of an empty field.
                let bare = field.kind == Kind::Text || field.kind == Kind::List;
                let empty = field.default == json!("") || field.default == json!([]);
                assert!(!bare || !empty || field.empty.is_some(), "{path}: empty");
                for text in [&field.title, &field.description] {
                    assert!(!text.contains('\u{2014}'), "{path}: {text}");
                    assert!(!text.contains('`'), "{path}: {text}");
                    assert!(text.chars().count() <= 130, "{path}: too long: {text}");
                }
            }
        }
    }

    /// Every page is somewhere in the sidebar, once.
    #[test]
    fn the_sidebar_has_every_page_once() {
        let catalog = modules::catalog(Path::new("/nonexistent/config.toml")).unwrap();
        let sections = sections(&catalog);
        let categories = categories(&sections);
        for section in &sections {
            let places = categories
                .iter()
                .flat_map(|category| &category.sections)
                .filter(|id| **id == section.id)
                .count();
            // The sidebar's own button opens the changes; these two have
            // nothing to set.
            let apart = ["changes", "settings", "demo"].contains(&section.id.as_str());
            assert_eq!(places, usize::from(!apart), "{}", section.id);
        }
        for category in &categories {
            assert!(!category.sections.is_empty(), "{} is empty", category.id);
        }
        for (_, title, _, pages) in &CATEGORIES {
            for page in *pages {
                assert!(
                    sections.iter().any(|section| section.id == *page),
                    "{title}: no page {page}"
                );
            }
        }
    }

    #[test]
    fn the_basics_leave_out_what_does_not_run() {
        let config = temp("basics");
        std::fs::write(&config, "modules = [\"idle\"]\n").unwrap();
        let (store, _) = Store::load(&config, None).unwrap();
        let snapshot = store.snapshot();
        let basics = snapshot["sections"]
            .as_array()
            .unwrap()
            .iter()
            .find(|section| section["id"] == "basics")
            .unwrap();
        let paths: Vec<&str> = basics["fields"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|field| field["path"].as_str())
            .collect();
        assert!(paths.contains(&"theme.preset"));
        assert!(paths.contains(&"config.module.idle.format"));
        assert!(!paths.contains(&"config.module.weather.place"), "{paths:?}");
        std::fs::remove_dir_all(config.parent().unwrap()).unwrap();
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
                     description = \"One line.\"\n\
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
        std::fs::write(
            home.join("meteo/panel.toml"),
            "summary = \"What's coming.\"\n[[group]]\ntitle = \"Days\"\n\
             [[group.option]]\nkey = \"count\"\ntitle = \"Show\"\nunit = \"days\"\n",
        )
        .unwrap();
        let catalog = modules::catalog(&config).unwrap();
        let sections = sections(&catalog);
        let categories = categories(&sections);
        // Each has its own place in the sidebar, after Bento's pages.
        let plugins: Vec<(&str, &str, &str)> = categories
            .iter()
            .filter(|place| place.group == PLUGINS)
            .map(|place| {
                (
                    place.id.as_str(),
                    place.title.as_str(),
                    place.sections[0].as_str(),
                )
            })
            .collect();
        assert_eq!(
            plugins,
            [
                ("plugins", "Discover", "bento"),
                ("bento-installed", "Installed", "bento-installed"),
                ("bento-share", "Share yours", "bento-share"),
                ("plugin-chrono", "The chrono", "chrono"),
                ("plugin-meteo", "Forecast", "meteo"),
            ]
        );
        assert_eq!(categories.last().unwrap().id, "plugin-meteo");
        let of = |id: &str| {
            let section = sections.iter().find(|section| section.id == id).unwrap();
            (section.title.as_str(), section.icon.as_str())
        };
        assert_eq!(of("chrono"), ("The chrono", "alarm"));
        // Its settings.toml names it.
        assert_eq!(of("meteo"), ("Forecast", "alarm"));
        // And says what it's for: its panel.toml, else its manifest.
        let about = |id: &str| {
            let section = sections.iter().find(|section| section.id == id).unwrap();
            section.description.clone()
        };
        assert_eq!(about("meteo"), "What's coming.");
        assert_eq!(about("chrono"), "One line.");
        // And its panel.toml words its options; without one, they keep their
        // keys and their comments.
        let field = |id: &str| {
            let section = sections.iter().find(|section| section.id == id).unwrap();
            let field = &section.fields[0];
            (
                field.title.as_str(),
                field.description.as_str(),
                field.group.as_str(),
            )
        };
        assert_eq!(field("meteo"), ("Show", "", "Days"));
        assert_eq!(field("chrono"), ("Count", "How many.", ""));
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
    fn themes_to_pick_show_their_light_version_when_the_look_is_light() {
        let config = temp("light-previews");
        let (mut store, _) = Store::load(&config, None).unwrap();
        let shown = |store: &Store| {
            let snapshot = store.snapshot();
            let fields = snapshot["sections"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|section| section["fields"].as_array())
                .flatten();
            let preset = fields
                .into_iter()
                .find(|field| field["path"] == "theme.preset")
                .unwrap();
            let choices = preset["choices"].as_array().unwrap();
            let nord = choices.iter().find(|choice| choice["value"] == "nord");
            nord.unwrap()["colors"].clone()
        };
        let swatches = |light: bool| json!(mochi_core::palette::swatches("nord", light));
        assert_ne!(swatches(false), swatches(true));
        assert_eq!(shown(&store), swatches(false));
        store
            .change(&set("theme.appearance", json!("light")))
            .unwrap();
        assert_eq!(shown(&store), swatches(true));

        // "auto" is what the system prefers.
        store
            .change(&set("theme.appearance", json!("auto")))
            .unwrap();
        assert_eq!(shown(&store), swatches(false));
        store.set_system_light(true);
        assert_eq!(shown(&store), swatches(true));
        std::fs::remove_dir_all(config.parent().unwrap()).unwrap();
    }

    #[test]
    fn colors_of_ones_own_are_a_look_of_their_own() {
        let config = temp("own-look");
        let theme = config.with_file_name("theme.toml");
        let look = |store: &Store| {
            let snapshot = store.snapshot();
            let page = snapshot["sections"]
                .as_array()
                .unwrap()
                .iter()
                .find(|section| section["id"] == "themes")
                .unwrap();
            let preset = page["fields"]
                .as_array()
                .unwrap()
                .iter()
                .find(|field| field["path"] == "theme.preset")
                .unwrap();
            let before = preset["own_look_before"].as_bool().unwrap();
            (preset.get("own_look").cloned(), before)
        };
        // An accent, and a clearer background: still the preset.
        std::fs::write(
            &theme,
            "[colors]\naccent = \"#cba6f7\"\nbackground = \"#e0000000\"\n",
        )
        .unwrap();
        let (mut store, _) = Store::load(&config, None).unwrap();
        assert_eq!(look(&store), (None, false));

        std::fs::write(
            &theme,
            "[colors]\naccent = \"#CBA6F7\"\nbackground = \"#f511111b\"\n",
        )
        .unwrap();
        store.reload().unwrap();
        let (own, before) = look(&store);
        assert!(before);
        let own = own.expect("a look of its own");
        assert_eq!(own[0], "#f511111b");
        assert_eq!(own[2], "#cba6f7");

        // A preset picked takes their place.
        store.change(&set("theme.preset", json!("nord"))).unwrap();
        assert_eq!(look(&store), (None, true));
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
