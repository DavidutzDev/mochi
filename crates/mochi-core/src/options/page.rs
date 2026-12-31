//! How a page of the settings panel reads: its title, what its options are
//! called, the groups they sit in and when they apply.
//!
//! The comments in an example file are for people who edit TOML. A page's
//! words are for everyone else, so they live apart, in a `panel.toml` next
//! to the module's `settings.toml`:
//!
//! ```toml
//! title = "Notifications"
//! summary = "Pop-ups from your apps, and a history of the ones you missed."
//!
//! [[group]]
//! title = "Pop-ups"
//!
//! [[group.option]]
//! key = "timeout_ms"
//! title = "Stay on screen for"
//! help = "Unless the app asks for another time."
//! ```
//!
//! An option the page leaves out keeps its name from its key and its
//! comment as help, after the others. A plugin may bring a `panel.toml` too.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use super::{Choice, Field, Kind};

/// The pages of the shell itself.
pub mod shell {
    pub const BASICS: &str = include_str!("../../defaults/panel/basics.toml");
    pub const THEMES: &str = include_str!("../../defaults/panel/themes.toml");
    pub const TEXT: &str = include_str!("../../defaults/panel/text.toml");
    pub const LAYOUT: &str = include_str!("../../defaults/panel/layout.toml");
    pub const MOTION: &str = include_str!("../../defaults/panel/motion.toml");
    pub const ISLAND: &str = include_str!("../../defaults/panel/island.toml");
    pub const BUBBLES: &str = include_str!("../../defaults/panel/bubbles.toml");
    pub const MODULES: &str = include_str!("../../defaults/panel/modules.toml");
    pub const BENTO: &str = include_str!("../../defaults/panel/bento.toml");
    pub const BENTO_INSTALLED: &str = include_str!("../../defaults/panel/bento-installed.toml");
    pub const BENTO_SHARE: &str = include_str!("../../defaults/panel/bento-share.toml");
    pub const CHANGES: &str = include_str!("../../defaults/panel/changes.toml");
    pub const ABOUT: &str = include_str!("../../defaults/panel/about.toml");
}

/// A page's words, from its `panel.toml`.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Page {
    pub title: String,
    /// What it's for, in a sentence.
    pub summary: String,
    /// Shown in place of options on a page that has none.
    pub note: String,
    /// Other words a search finds it by.
    pub find: String,
    #[serde(rename = "group")]
    pub groups: Vec<PageGroup>,
}

/// Options that belong together, under a heading.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PageGroup {
    pub title: String,
    pub help: String,
    /// Folded at the bottom of the page, for options few people change.
    pub advanced: bool,
    /// The page with more options like these, by its id.
    pub more: Option<String>,
    #[serde(rename = "option")]
    pub options: Vec<Look>,
}

/// How one option reads.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Look {
    /// Its key in the page's table, like `timeout_ms` or `cpu.notice`;
    /// empty for the page's own value.
    pub key: String,
    pub title: String,
    pub help: String,
    /// What a number counts: `ms`, `s`, `min`, `h`, `%`, `px` and so on.
    /// From the key's ending without one.
    pub unit: Option<String>,
    /// What an empty value or a 0 means, like "Never" or "Automatic".
    pub empty: Option<String>,
    pub find: String,
    /// A control in place of the one its kind calls for: `number` for a
    /// number with bounds that a slider suits badly, `themes` or `pictures`
    /// for choices, and `order` for a list whose order counts.
    pub control: Option<String>,
    pub advanced: bool,
    /// The options it depends on, by key: it shows when each has the value
    /// here, or one of them. `"*"` is any value but an empty one.
    pub when: BTreeMap<String, Wanted>,
    /// What its choices are called, by value; ready-made commands by their
    /// program.
    pub choices: BTreeMap<String, Wording>,
    /// The options of a map's entries, by their keys.
    pub entry: Vec<Look>,
    /// Bounds the settings type doesn't give.
    pub min: Option<f64>,
    pub max: Option<f64>,
}

/// A value, or any of several.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum Wanted {
    Any(Vec<Json>),
    One(Json),
}

/// A choice's name, with or without what it does.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum Wording {
    Title(String),
    Full {
        title: String,
        #[serde(default)]
        help: String,
    },
}

/// A group's heading on its page.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Heading {
    pub title: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub help: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub more: Option<String>,
}

/// The value another option must have for this one to apply.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct When {
    /// The other option's path.
    pub path: String,
    /// The values it may have; `"*"` is any but an empty one.
    pub any: Vec<Json>,
}

impl Page {
    /// Reads a `panel.toml`. The error says where it went wrong.
    pub fn parse(text: &str) -> Result<Self, String> {
        toml::from_str(text).map_err(|error| error.to_string())
    }

    /// Orders `fields` as the page has them, gives them its words and lists
    /// its headings. `root` is where its keys start, like
    /// `config.module.osd`. Options in a table the page doesn't name sit
    /// under that table's own title.
    pub fn lay(&self, fields: Vec<Field>, root: &str) -> (Vec<Heading>, Vec<Field>) {
        let mut rest: Vec<Option<Field>> = fields.into_iter().map(Some).collect();
        let mut headings: Vec<Heading> = self
            .groups
            .iter()
            .map(|group| Heading {
                title: group.title.clone(),
                help: group.help.clone(),
                more: group.more.clone(),
            })
            .collect();
        let mut out = Vec::new();
        for group in &self.groups {
            for look in &group.options {
                let path = joined(root, &look.key);
                let found = rest
                    .iter_mut()
                    .find(|field| field.as_ref().is_some_and(|field| field.path == path))
                    .and_then(Option::take);
                if let Some(mut field) = found {
                    look.dress(&mut field, root);
                    field.group.clone_from(&group.title);
                    field.advanced = group.advanced || look.advanced;
                    out.push(field);
                }
            }
        }
        // What the page doesn't name, those in a table after the others.
        let mut table: Option<(String, Heading)> = None;
        let mut inside = Vec::new();
        for mut field in rest.into_iter().flatten() {
            if field.kind == Kind::Group {
                table = Some((
                    format!("{}.", field.path),
                    Heading {
                        title: field.title,
                        help: field.description,
                        more: None,
                    },
                ));
                continue;
            }
            match &table {
                Some((path, heading)) if field.path.starts_with(path) => {
                    field.group.clone_from(&heading.title);
                    if !headings.iter().any(|known| known.title == heading.title) {
                        headings.push(heading.clone());
                    }
                    inside.push(field);
                }
                _ => out.push(field),
            }
        }
        out.extend(inside);
        (headings, out)
    }

    /// Every key the page names, for a test that it names them all.
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.groups
            .iter()
            .flat_map(|group| &group.options)
            .map(|look| look.key.as_str())
    }
}

/// `key` under `root`, either of which may be empty.
fn joined(root: &str, key: &str) -> String {
    match (root, key) {
        ("", path) | (path, "") => path.to_owned(),
        (root, key) => format!("{root}.{key}"),
    }
}

impl Look {
    fn dress(&self, field: &mut Field, root: &str) {
        if !self.title.is_empty() {
            field.title.clone_from(&self.title);
        }
        field.description.clone_from(&self.help);
        field.find.clone_from(&self.find);
        field.control.clone_from(&self.control);
        if self.unit.is_some() {
            field.unit.clone_from(&self.unit);
        }
        if self.empty.is_some() {
            field.empty.clone_from(&self.empty);
        }
        field.min = self.min.or(field.min);
        field.max = self.max.or(field.max);
        field.when = self
            .when
            .iter()
            .map(|(key, wanted)| When {
                path: joined(root, key),
                any: match wanted {
                    Wanted::Any(values) => values.clone(),
                    Wanted::One(value) => vec![value.clone()],
                },
            })
            .collect();
        for choice in &mut field.choices {
            if let Some(wording) = self.choices.get(&choice.value) {
                wording.dress(choice);
            }
        }
        for ready in &mut field.suggestions {
            let program = ready.get(0).and_then(Json::as_str);
            if let Some(wording) = program.and_then(|program| self.choices.get(program)) {
                *ready = serde_json::json!({ "value": ready, "label": wording.title() });
            }
        }
        for look in &self.entry {
            if let Some(option) = field.entry.iter_mut().find(|field| field.path == look.key) {
                look.dress(option, "");
            }
        }
    }
}

impl Wording {
    fn title(&self) -> &str {
        match self {
            Self::Title(title) | Self::Full { title, .. } => title,
        }
    }

    fn dress(&self, choice: &mut Choice) {
        match self {
            Self::Title(title) => choice.label.clone_from(title),
            Self::Full { title, help } => {
                choice.label.clone_from(title);
                choice.description.clone_from(help);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn field(path: &str, kind: Kind) -> Field {
        Field {
            path: format!("config.module.demo.{path}"),
            title: super::super::title(path),
            description: "From the comment.".into(),
            kind,
            ..Field::blank()
        }
    }

    const PAGE: &str = r#"
        title = "Demo"
        summary = "Shows things."

        [[group]]
        title = "Pop-ups"

        [[group.option]]
        key = "timeout_ms"
        title = "Stay for"
        when = { shown = true, mode = ["a", "b"] }

        [[group.option]]
        key = "mode"
        title = "Mode"
        choices = { a = "First", b = { title = "Second", help = "The other one." } }

        [[group]]
        title = "Rare"
        advanced = true

        [[group.option]]
        key = "cpu.notice"
        title = "Say when over"
        empty = "Never"
    "#;

    fn laid() -> (Vec<Heading>, Vec<Field>) {
        let mut mode = field("mode", Kind::Choice);
        mode.choices = ["a", "b"]
            .map(|value| Choice {
                value: value.into(),
                label: String::new(),
                description: "Its own.".into(),
                colors: Vec::new(),
            })
            .to_vec();
        Page::parse(PAGE).unwrap().lay(
            vec![
                field("cpu", Kind::Group),
                field("cpu.critical", Kind::Int),
                field("cpu.notice", Kind::Int),
                mode,
                field("shown", Kind::Bool),
                field("timeout_ms", Kind::Int),
            ],
            "config.module.demo",
        )
    }

    #[test]
    fn a_page_orders_and_words_its_options() {
        let (headings, fields) = laid();
        let order: Vec<&str> = fields
            .iter()
            .map(|field| field.path.trim_start_matches("config.module.demo."))
            .collect();
        assert_eq!(
            order,
            ["timeout_ms", "mode", "cpu.notice", "shown", "cpu.critical"]
        );
        let titles: Vec<&str> = headings
            .iter()
            .map(|heading| heading.title.as_str())
            .collect();
        assert_eq!(titles, ["Pop-ups", "Rare", "CPU"]);
        assert_eq!(fields[0].title, "Stay for");
        assert_eq!(fields[0].group, "Pop-ups");
        // Its help replaces the comment, even without any.
        assert_eq!(fields[0].description, "");
        assert!(!fields[0].advanced && fields[2].advanced);
        assert_eq!(fields[2].empty.as_deref(), Some("Never"));
        assert_eq!(
            fields[0].when,
            [
                When {
                    path: "config.module.demo.mode".into(),
                    any: vec![json!("a"), json!("b")],
                },
                When {
                    path: "config.module.demo.shown".into(),
                    any: vec![json!(true)],
                },
            ]
        );
    }

    #[test]
    fn choices_take_the_pages_names_and_keep_their_own_help() {
        let (_, fields) = laid();
        let choices = &fields[1].choices;
        assert_eq!(
            (choices[0].label.as_str(), choices[0].description.as_str()),
            ("First", "Its own.")
        );
        assert_eq!(
            (choices[1].label.as_str(), choices[1].description.as_str()),
            ("Second", "The other one.")
        );
    }

    #[test]
    fn what_a_page_leaves_out_keeps_its_comment_under_its_table() {
        let (_, fields) = laid();
        assert_eq!(fields[4].description, "From the comment.");
        assert_eq!(fields[4].group, "CPU");
        assert_eq!(fields[3].group, "");
    }

    #[test]
    fn a_wrong_page_says_so() {
        assert!(Page::parse("titel = \"x\"").is_err());
    }
}
