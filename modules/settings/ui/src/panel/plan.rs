//! What the settings panel shows, worked out from the settings alone: the
//! page a link names, the groups of a page's options, what a search finds,
//! what was changed. Nothing here draws.

use mochi_ui_kit::Value;

use crate::shared::{Category, Field, Heading, MenuChoice, Section, Settings, When};

/// Pages that draw their own content.
pub(super) const BASICS: &str = "basics";
pub(super) const BUBBLES: &str = "bubbles";
pub(super) const MODULES: &str = "modules";
pub(super) const ABOUT: &str = "about";
pub(super) const CHANGES: &str = "changes";
/// What searched for the changed options before they had a page.
const MODIFIED: &str = "@modified";
/// The option that says which modules run.
pub(super) const ENABLED: &str = "config.modules";

/// The most options a search lists.
const MOST: usize = 40;

/// One of Bento's pages.
pub(super) fn bento(section: &Section) -> bool {
    section.id == "bento" || section.id.starts_with("bento-")
}

/// Its options don't show as rows: it draws them itself, or has none.
pub(super) fn own_page(section: &Section) -> bool {
    bento(section) || [MODULES, ABOUT, CHANGES].contains(&section.id.as_str())
}

/// It can be edited as TOML: a table of its own in a file.
pub(super) fn has_table(section: &Section) -> bool {
    !own_page(section) && section.id != BASICS && section.path.contains('.')
}

/// The page `id` names: a page, or a place of the sidebar, which opens its
/// first one. The first page of all without either.
pub(super) fn page<'a>(settings: &'a Settings, id: &str) -> Option<&'a Section> {
    let id = if id == MODIFIED { CHANGES } else { id };
    let first = |category: &Category| {
        category
            .sections
            .iter()
            .find_map(|section| settings.section(section))
    };
    settings
        .section(id)
        .or_else(|| {
            let category = settings.categories.iter().find(|entry| entry.id == id)?;
            first(category)
        })
        .or_else(|| settings.categories.iter().find_map(first))
        .or_else(|| settings.sections.first())
}

/// The place of the sidebar that has the page `section`.
pub(super) fn category_of<'a>(settings: &'a Settings, section: &str) -> Option<&'a Category> {
    settings
        .categories
        .iter()
        .find(|category| category.sections.iter().any(|id| id == section))
}

/// "Island and bubbles › Workspaces", or only the page where the place
/// says no more.
pub(super) fn whereabouts(settings: &Settings, section: &Section) -> String {
    match category_of(settings, &section.id) {
        Some(category)
            if category.place() != section.title
                && (category.sections.len() > 1 || !category.group.is_empty()) =>
        {
            format!("{} › {}", category.place(), section.title)
        }
        _ => section.title.clone(),
    }
}

/// The place `by` away from `at` in the sidebar, the changes last, around
/// the ends.
pub(super) fn step(settings: &Settings, at: &str, by: isize) -> Option<String> {
    let places: Vec<&str> = settings
        .categories
        .iter()
        .map(|category| category.id.as_str())
        .chain([CHANGES])
        .collect();
    around(&places, at, by)
}

/// The page `by` away from `at` among the tabs, around the ends.
pub(super) fn beside(category: &Category, at: &str, by: isize) -> Option<String> {
    let pages: Vec<&str> = category.sections.iter().map(String::as_str).collect();
    around(&pages, at, by)
}

fn around(ids: &[&str], at: &str, by: isize) -> Option<String> {
    if ids.is_empty() {
        return None;
    }
    let len = ids.len() as isize;
    // From before the first when it isn't there.
    let at = ids
        .iter()
        .position(|id| *id == at)
        .map_or(-1, |index| index as isize);
    Some(ids[(at + by).rem_euclid(len) as usize].to_owned())
}

/// The options of one group, by path.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Group {
    pub heading: Option<Heading>,
    pub paths: Vec<String>,
}

/// A page's options: the ones that show, and the ones folded at the bottom.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Options {
    pub groups: Vec<Group>,
    pub advanced: Vec<Group>,
}

impl Options {
    pub fn advanced_count(&self) -> usize {
        self.advanced.iter().map(|group| group.paths.len()).sum()
    }

    pub fn is_advanced(&self, path: &str) -> bool {
        self.advanced
            .iter()
            .any(|group| group.paths.iter().any(|have| have == path))
    }
}

/// The options of `section` that apply now, in their groups. `pointed`, the
/// one a link names, shows whether it applies or not.
pub(super) fn options(settings: &Settings, section: &Section, pointed: &str) -> Options {
    let mut out = Options::default();
    if own_page(section) {
        return out;
    }
    for field in &section.fields {
        if !applies(settings, field) && field.path != pointed {
            continue;
        }
        let groups = if field.advanced {
            &mut out.advanced
        } else {
            &mut out.groups
        };
        let title = groups
            .last()
            .map(|group| group.heading.as_ref().map_or("", |heading| &heading.title));
        if title != Some(field.group.as_str()) {
            groups.push(Group {
                heading: (!field.group.is_empty()).then(|| {
                    section
                        .headings
                        .iter()
                        .find(|heading| heading.title == field.group)
                        .cloned()
                        .unwrap_or_else(|| Heading {
                            title: field.group.clone(),
                            ..Heading::default()
                        })
                }),
                paths: Vec::new(),
            });
        }
        if let Some(group) = groups.last_mut() {
            group.paths.push(field.path.clone());
        }
    }
    out
}

/// What the option depends on is so: hidden otherwise, like the sound's
/// theme while sounds are off.
fn applies(settings: &Settings, field: &Field) -> bool {
    field.when.iter().all(|when| met(settings, when))
}

fn met(settings: &Settings, when: &When) -> bool {
    settings.field(&when.path).is_none_or(|other| {
        when.any
            .iter()
            .any(|want| *want == other.value || (want == "*" && !empty(&other.value)))
    })
}

/// What an option that doesn't apply waits for, in words, for where it
/// shows anyway: in a search, or behind a link.
pub(super) fn waits(settings: &Settings, field: &Field) -> String {
    let Some((when, other)) = field
        .when
        .iter()
        .find(|when| !met(settings, when))
        .and_then(|when| Some((when, settings.field(&when.path)?)))
    else {
        return String::new();
    };
    let values: Vec<String> = when
        .any
        .iter()
        .map(|want| match want {
            Value::Bool(true) => "on".into(),
            Value::Bool(false) => "off".into(),
            Value::String(any) if any == "*" => "set".into(),
            Value::String(value) => other
                .choices
                .iter()
                .find(|choice| choice.value == *value)
                .map(|choice| choice.label.clone())
                .filter(|label| !label.is_empty())
                .unwrap_or_else(|| value.clone()),
            other => other.to_string(),
        })
        .collect();
    format!(
        "Only counts while \"{}\" is {}.",
        other.title,
        values.join(" or ")
    )
}

fn empty(value: &Value) -> bool {
    match value {
        Value::Null | Value::Bool(false) => true,
        Value::Bool(true) => false,
        Value::Number(number) => number.as_f64() == Some(0.),
        Value::String(text) => text.is_empty(),
        Value::Array(items) => items.is_empty(),
        Value::Object(map) => map.is_empty(),
    }
}

// The search.

/// The search, as matched: trimmed and lower case.
pub(super) fn needle(query: &str) -> String {
    query.trim().to_lowercase()
}

/// What a search found on one page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Found {
    pub section: String,
    /// The page itself is what was looked for.
    pub named: bool,
    pub paths: Vec<String>,
}

/// What a search found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Results {
    /// The best page first.
    pub pages: Vec<Found>,
    /// There was more than it lists.
    pub more: bool,
    /// Nothing has every word: these have the most of them.
    pub partly: bool,
}

/// Words that name nothing, as in "how to move the island".
const FILLER: [&str; 24] = [
    "a", "an", "and", "are", "can", "change", "do", "does", "for", "how", "i", "in", "is", "it",
    "my", "of", "or", "set", "the", "to", "what", "when", "where", "with",
];

/// The words of a search that say what it looks for.
fn telling(needle: &str) -> Vec<&str> {
    let all: Vec<&str> = needle.split_whitespace().collect();
    let telling: Vec<&str> = all
        .iter()
        .copied()
        .filter(|word| !FILLER.contains(word))
        .collect();
    if telling.is_empty() { all } else { telling }
}

/// How far `word` is from naming something by `text`: 0 at its start, 1 at
/// a word's, 2 inside one. A hyphen or a plural doesn't count.
fn distance(text: &str, word: &str) -> Option<u32> {
    let text = text.to_lowercase();
    near(&text, word)
        // "wifi" is "Wi-Fi".
        .or_else(|| near(&text.replace('-', ""), &word.replace('-', "")))
        // "corners" finds "corner".
        .or_else(|| {
            let one = word.strip_suffix('s').filter(|one| one.len() > 3)?;
            near(&text, one)
        })
}

/// How far `word` is from one of the other words something goes by. Not
/// from the middle of one: "remove" isn't "move".
fn listed(find: &str, word: &str) -> Option<u32> {
    distance(find, word)
        .filter(|far| *far < 2)
        .map(|far| far + 3)
}

fn near(text: &str, word: &str) -> Option<u32> {
    let at = text.find(word)?;
    if at == 0 {
        return Some(0);
    }
    let starts = text
        .split(|c: char| !c.is_alphanumeric())
        .any(|part| part.starts_with(word));
    Some(if starts { 1 } else { 2 })
}

/// How well something answers a search, lower is better: how many words it
/// doesn't have, then how far the others are.
type Score = (usize, u32);

/// How well an option answers the search. One word must be in the option's
/// own words.
fn score(place: &str, section: &Section, field: &Field, words: &[&str]) -> Option<Score> {
    let mut missing = 0;
    let mut total = 0;
    let mut own = false;
    let choices: Vec<&str> = field
        .choices
        .iter()
        .flat_map(|choice| [choice.label.as_str(), choice.description.as_str()])
        .collect();
    let key = field
        .path
        .strip_prefix(&section.path)
        .unwrap_or(&field.path);
    for word in words {
        let said = distance(&field.title, word)
            .or_else(|| listed(&field.find, word))
            .or_else(|| distance(&field.description, word).map(|far| far + 6))
            .or_else(|| {
                choices
                    .iter()
                    .filter_map(|choice| distance(choice, word))
                    .min()
                    .map(|far| far + 6)
            })
            .or_else(|| distance(key, word).map(|far| far + 9))
            // The whole name, as the files have it.
            .or_else(|| (word.contains('.') && field.path.contains(word)).then_some(12));
        own |= said.is_some();
        let far = said.or_else(|| {
            [&field.group, &section.title, &section.find]
                .into_iter()
                .chain([&place.to_owned()])
                .filter_map(|text| distance(text, word))
                .min()
                .map(|far| far + 4)
        });
        match far {
            Some(far) => total += far,
            None => missing += 1,
        }
    }
    own.then_some((missing, total))
}

/// How well a page answers the search by its own name.
fn page_score(place: &str, section: &Section, words: &[&str]) -> Option<Score> {
    let mut own = false;
    let mut missing = 0;
    let mut total = 0;
    for word in words {
        let said = distance(&section.title, word).or_else(|| listed(&section.find, word));
        own |= said.is_some();
        match said.or_else(|| distance(place, word).map(|far| far + 4)) {
            Some(far) => total += far,
            None => missing += 1,
        }
    }
    own.then_some((missing, total))
}

/// What a search finds: what has every word, or else what has the most of
/// them. The basics have copies of other pages' options, so they are left
/// out.
pub(super) fn search(settings: &Settings, needle: &str) -> Results {
    let words = telling(needle);
    let scored = scored(settings, &words);
    let least = scored
        .iter()
        .flat_map(|(_, named, options)| {
            named
                .iter()
                .chain(options.iter().map(|(score, _)| score))
                .map(|(missing, _)| *missing)
        })
        .min();
    let Some(least) = least.filter(|least| least * 2 <= words.len()) else {
        return Results::default();
    };
    let mut pages: Vec<(Score, Found)> = Vec::new();
    for (section, named, mut options) in scored {
        let named = named.filter(|(missing, _)| *missing == least);
        options.retain(|((missing, _), _)| *missing == least);
        options.sort_by_key(|(score, _)| *score);
        let best = options.first().map(|(score, _)| *score);
        if let Some(best) = named.into_iter().chain(best).min() {
            let found = Found {
                section: section.id.clone(),
                named: named.is_some(),
                paths: options
                    .into_iter()
                    .map(|(_, field)| field.path.clone())
                    .collect(),
            };
            pages.push((best, found));
        }
    }
    pages.sort_by_key(|(best, _)| *best);
    let mut left = MOST;
    let mut results = Results {
        partly: least > 0,
        ..Results::default()
    };
    for (_, mut page) in pages {
        results.more |= page.paths.len() > left;
        page.paths.truncate(left);
        left -= page.paths.len();
        if page.named || !page.paths.is_empty() {
            results.pages.push(page);
        }
    }
    results
}

/// Each page, with its score by its own name and its options'.
type Scored<'a> = (&'a Section, Option<Score>, Vec<(Score, &'a Field)>);

fn scored<'a>(settings: &'a Settings, words: &[&str]) -> Vec<Scored<'a>> {
    let mut out = Vec::new();
    for category in settings
        .categories
        .iter()
        .filter(|entry| entry.id != BASICS)
    {
        for section in category
            .sections
            .iter()
            .filter_map(|id| settings.section(id))
        {
            let named = page_score(category.place(), section, words);
            let options: Vec<(Score, &Field)> = if own_page(section) {
                Vec::new()
            } else {
                section
                    .fields
                    .iter()
                    .filter_map(|field| {
                        score(category.place(), section, field, words).map(|score| (score, field))
                    })
                    .collect()
            };
            out.push((section, named, options));
        }
    }
    out
}

// What was changed.

/// One change made in the panel.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Change {
    /// An option, by path.
    Option(String),
    /// A module turned on or off.
    Module { id: String, title: String, on: bool },
    /// A module's bubbles, moved or hidden.
    Bubbles { id: String, title: String },
}

/// The changes of one page.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Changed {
    pub section: String,
    pub changes: Vec<Change>,
}

/// Every change, page by page, in the sidebar's order. The basics show the
/// other pages' options, so they list none.
pub(super) fn changed(settings: &Settings) -> Vec<Changed> {
    let listed = settings
        .categories
        .iter()
        .filter(|category| category.id != BASICS)
        .flat_map(|category| &category.sections)
        .filter_map(|id| settings.section(id));
    let others = settings
        .sections
        .iter()
        .filter(|section| section.id != BASICS && category_of(settings, &section.id).is_none());
    listed
        .chain(others)
        .map(|section| Changed {
            section: section.id.clone(),
            changes: changed_on(settings, section),
        })
        .filter(|page| !page.changes.is_empty())
        .collect()
}

fn changed_on(settings: &Settings, section: &Section) -> Vec<Change> {
    let title = |id: &str| {
        settings
            .modules
            .iter()
            .find(|module| module.id == id)
            .map_or_else(|| id.to_owned(), |module| module.title.clone())
    };
    let mut out = Vec::new();
    for field in section.fields.iter().filter(|field| field.changed) {
        if field.path == ENABLED {
            let (now, before) = (strings(&field.value), strings(&field.saved));
            let turned = |from: &[String], than: &[String], on: bool| {
                from.iter()
                    .filter(|id| !than.contains(id))
                    .map(|id| Change::Module {
                        title: title(id),
                        id: id.clone(),
                        on,
                    })
                    .collect::<Vec<_>>()
            };
            out.extend(turned(&now, &before, true));
            out.extend(turned(&before, &now, false));
        } else {
            out.push(Change::Option(field.path.clone()));
        }
    }
    if section.id == BUBBLES {
        out.extend(settings.moved.iter().map(|id| Change::Bubbles {
            title: title(id),
            id: id.clone(),
        }));
    }
    out
}

pub(super) fn count(changed: &[Changed]) -> usize {
    changed.iter().map(|page| page.changes.len()).sum()
}

/// The paths of a page's changed options, to undo them all.
pub(super) fn changed_paths(section: &Section) -> Vec<String> {
    section
        .fields
        .iter()
        .filter(|field| field.changed)
        .map(|field| field.path.clone())
        .collect()
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

/// The modules that run once `id` is turned on or off.
pub(super) fn toggled(enabled: &[String], id: &str, on: bool) -> Vec<String> {
    let mut list: Vec<String> = enabled
        .iter()
        .filter(|module| *module != id)
        .cloned()
        .collect();
    if on {
        list.push(id.to_owned());
    }
    list
}

// The menus.

/// A menu's entries for what's typed in its search: the ones that match,
/// then what's typed itself where any value goes.
pub(super) fn entries(
    all: &[MenuChoice],
    query: &str,
    filtered: bool,
    custom: bool,
) -> Vec<MenuChoice> {
    let typed = query.trim();
    let words = typed.to_lowercase();
    let mut out: Vec<MenuChoice> = if words.is_empty() || !filtered {
        all.to_vec()
    } else {
        all.iter()
            .filter(|choice| {
                format!("{} {} {}", choice.label, choice.value, choice.detail)
                    .to_lowercase()
                    .contains(&words)
            })
            .cloned()
            .collect()
    };
    if custom && !typed.is_empty() && !all.iter().any(|choice| choice.value == typed) {
        out.push(MenuChoice {
            icon: "add".into(),
            ..MenuChoice::new(typed, format!("Use \"{typed}\""))
        });
    }
    out
}

/// The entry the arrows go to from `at`, around the ends.
pub(super) fn next_entry(at: Option<usize>, by: isize, count: usize) -> Option<usize> {
    if count == 0 {
        return None;
    }
    let from = match at {
        Some(at) => at as isize,
        None if by < 0 => 0,
        None => -1,
    };
    Some((from + by).rem_euclid(count as isize) as usize)
}

/// How tall the panel is, within the island's room and the screen's.
pub(super) fn panel_height(surface_height: f32, margin: f32, screen_height: Option<f32>) -> f32 {
    /// Room left on the screen above and below the panel.
    const SCREEN_ROOM: f32 = 220.;
    const MIN_HEIGHT: f32 = 420.;
    const MAX_HEIGHT: f32 = 700.;
    let screen = screen_height.filter(|height| *height > 0.).unwrap_or(1080.);
    MAX_HEIGHT
        .min(surface_height - margin)
        .min(screen - SCREEN_ROOM)
        .max(MIN_HEIGHT)
}

/// What a menu hangs from: its edges, in the panel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Hook {
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
}

/// A menu's place: under what opened it, over it where there's no room
/// below, and inside the panel either way. One wider than what opened it
/// shares its right edge, as the controls sit on the right.
pub(super) fn place(hook: Hook, size: (f32, f32), room: (f32, f32), margin: f32) -> (f32, f32) {
    const GAP: f32 = 4.;
    let left = if size.0 > hook.right - hook.left {
        hook.right - size.0
    } else {
        hook.left
    };
    let x = left.min(room.0 - size.0 - margin).max(margin);
    let below = hook.bottom + GAP;
    let above = hook.top - GAP - size.1;
    let y = if below + size.1 <= room.1 - margin {
        below
    } else if above >= margin {
        above
    } else {
        (room.1 - size.1 - margin).max(margin)
    };
    (x, y)
}

#[cfg(test)]
mod tests {
    use mochi_ui_kit::payload;
    use serde_json::json;

    use super::*;
    use crate::shared::tests::state;

    fn settings() -> Settings {
        payload(&state())
    }

    fn id(section: Option<&Section>) -> &str {
        section.map(|section| section.id.as_str()).unwrap_or("none")
    }

    #[test]
    fn a_link_names_a_page_or_a_place() {
        let settings = settings();
        assert_eq!(id(page(&settings, "osd")), "osd");
        // A place opens its first page.
        assert_eq!(id(page(&settings, "shell")), "osd");
        assert_eq!(id(page(&settings, "appearance")), "themes");
        // What listed the changed options before.
        assert_eq!(id(page(&settings, "@modified")), "changes");
        // Nothing, or something that's gone, is the first page.
        assert_eq!(id(page(&settings, "")), "basics");
        assert_eq!(id(page(&settings, "gone")), "basics");
        assert!(page(&Settings::default(), "osd").is_none());
    }

    #[test]
    fn a_page_says_where_it_is() {
        let settings = settings();
        let at = |id| whereabouts(&settings, settings.section(id).expect("a page"));
        assert_eq!(
            at("osd"),
            "Island and bubbles › Volume and brightness notices"
        );
        // Alone in its place.
        assert_eq!(at("weather"), "Weather");
        // Under a heading.
        assert_eq!(at("pomodoro"), "Plugins › Pomodoro");
        assert_eq!(at("changes"), "Your changes");
        assert_eq!(
            category_of(&settings, "bubbles").map(|c| c.id.as_str()),
            Some("shell")
        );
    }

    #[test]
    fn the_arrows_go_around_the_sidebar_and_the_tabs() {
        let settings = settings();
        let next = |at, by| step(&settings, at, by).expect("a place");
        assert_eq!(next("basics", 1), "appearance");
        assert_eq!(next("mochi", 1), "plugins");
        assert_eq!(next("plugin-pomodoro", 1), "changes");
        assert_eq!(next("changes", 1), "basics");
        assert_eq!(next("basics", -1), "changes");
        assert_eq!(next("gone", 1), "basics");
        let shell = &settings.categories[2];
        assert_eq!(beside(shell, "osd", 1).as_deref(), Some("bubbles"));
        assert_eq!(beside(shell, "osd", -1).as_deref(), Some("bubbles"));
    }

    #[test]
    fn options_sit_in_their_groups_and_the_rare_ones_apart() {
        let settings = settings();
        let osd = options(&settings, settings.section("osd").expect("osd"), "");
        assert_eq!(osd.groups.len(), 1);
        assert_eq!(
            osd.groups[0].paths,
            [
                "config.module.osd.timeout_ms",
                "config.module.osd.show.volume"
            ]
        );
        assert_eq!(osd.advanced_count(), 1);
        assert!(osd.is_advanced("config.module.osd.extra"));
        let heading = osd.advanced[0].heading.as_ref().expect("a heading");
        assert_eq!(heading.title, "Rare");
        // Pages that draw their own content have none.
        for own in ["modules", "about", "bento", "changes"] {
            let section = settings.section(own).expect(own);
            assert_eq!(options(&settings, section, ""), Options::default());
        }
    }

    #[test]
    fn an_option_waits_for_what_it_depends_on() {
        let mut state = state();
        let paths = |state: &Value, pointed: &str| {
            let settings: Settings = payload(state);
            options(
                &settings,
                settings.section("themes").expect("themes"),
                pointed,
            )
            .groups[0]
                .paths
                .clone()
        };
        assert_eq!(paths(&state, ""), ["theme.preset"]);
        let wallpaper = |state: &Value| {
            let settings: Settings = payload(state);
            waits(&settings, settings.field("theme.wallpaper").expect("it"))
        };
        assert_eq!(
            wallpaper(&state),
            "Only counts while \"Theme\" is Wallpaper."
        );
        // A link to it shows it anyway.
        assert_eq!(
            paths(&state, "theme.wallpaper"),
            ["theme.preset", "theme.wallpaper"]
        );
        state["sections"][1]["fields"][0]["value"] = json!("wallpaper");
        assert_eq!(paths(&state, ""), ["theme.preset", "theme.wallpaper"]);
        assert_eq!(wallpaper(&state), "");
        // Any value but an empty one.
        state["sections"][1]["fields"][1]["when"][0]["any"] = json!(["*"]);
        assert_eq!(paths(&state, "").len(), 2);
        state["sections"][1]["fields"][0]["value"] = json!("");
        assert_eq!(paths(&state, "").len(), 1);
    }

    #[test]
    fn a_search_finds_the_nearest_first() {
        let settings = settings();
        let look = |query: &str| search(&settings, &needle(query)).pages;
        // By title, help, the page's title or the key in the file; every
        // word counts.
        for query in [
            " STAY ",
            "how long",
            "notices stay",
            "timeout_ms",
            "config.module.osd.timeout",
        ] {
            let found = look(query);
            assert_eq!(found[0].section, "osd", "{query}");
            assert_eq!(found[0].paths, ["config.module.osd.timeout_ms"], "{query}");
        }
        assert!(look("zzz").is_empty());
        assert!(look("").is_empty());
        // What has the most of the words, when nothing has them all.
        let partly = search(&settings, &needle("stay zzz"));
        assert!(partly.partly);
        assert_eq!(partly.pages[0].paths, ["config.module.osd.timeout_ms"]);
        assert!(!search(&settings, &needle("stay")).partly);
        assert!(look("stay zzz yyy").is_empty());
        // Words that name nothing, plurals and hyphens don't count.
        assert_eq!(look("how to change the accent"), look("accent"));
        assert_eq!(look("accents"), look("accent"));
        assert_eq!(look("ac-cent"), look("accent"));
        // A page by its name, without all its options.
        assert_eq!(
            look("weather"),
            [Found {
                section: "weather".into(),
                named: true,
                paths: Vec::new(),
            }]
        );
        // "Volume" is the option's title and starts the page's.
        let found = look("volume");
        assert!(found[0].named && found[0].paths == ["config.module.osd.show.volume"]);
        // Other words for it, and never the basics' copy.
        assert_eq!(look("style")[0].paths, ["theme.preset"]);
        let accents: Vec<String> = look("accent")
            .into_iter()
            .map(|found| found.section)
            .collect();
        assert_eq!(accents, ["themes"]);
    }

    #[test]
    fn the_changes_are_listed_page_by_page() {
        let settings = settings();
        let pages = changed(&settings);
        assert_eq!(
            pages,
            [
                Changed {
                    section: "themes".into(),
                    changes: vec![Change::Option("theme.colors.accent".into())],
                },
                Changed {
                    section: "osd".into(),
                    changes: vec![Change::Option("config.module.osd.timeout_ms".into())],
                },
                Changed {
                    section: "bubbles".into(),
                    changes: vec![Change::Bubbles {
                        id: "osd".into(),
                        title: "Volume and brightness notices".into(),
                    }],
                },
                Changed {
                    section: "modules".into(),
                    changes: vec![Change::Module {
                        id: "weather".into(),
                        title: "Weather".into(),
                        on: false,
                    }],
                },
            ]
        );
        assert_eq!(count(&pages), 4);
        assert_eq!(
            changed_paths(settings.section("basics").expect("basics")),
            ["theme.colors.accent"]
        );
    }

    #[test]
    fn turning_a_module_on_or_off_rewrites_the_list() {
        let enabled = vec!["osd".to_owned(), "media".to_owned()];
        assert_eq!(toggled(&enabled, "osd", false), ["media"]);
        assert_eq!(toggled(&enabled, "osd", true), ["media", "osd"]);
        assert_eq!(toggled(&enabled, "clock", true), ["osd", "media", "clock"]);
    }

    #[test]
    fn a_menu_narrows_to_its_search_and_offers_what_is_typed() {
        let all = vec![
            MenuChoice::new("firefox", "Firefox"),
            MenuChoice {
                detail: "Terminal".into(),
                ..MenuChoice::new("foot", "Foot")
            },
        ];
        let values = |query: &str, filtered, custom| {
            entries(&all, query, filtered, custom)
                .into_iter()
                .map(|entry| entry.value)
                .collect::<Vec<_>>()
        };
        assert_eq!(values("", true, true), ["firefox", "foot"]);
        assert_eq!(values("terminal", true, false), ["foot"]);
        // What matches comes before what's typed, so Enter takes it.
        assert_eq!(values(" FIRE ", true, true), ["firefox", "FIRE"]);
        assert_eq!(values("foot", true, true), ["foot"]);
        assert_eq!(values("kitty", true, true), ["kitty"]);
        assert!(values("kitty", true, false).is_empty());
        // A place search isn't narrowed: Open-Meteo answers it.
        assert_eq!(values("zzz", false, false), ["firefox", "foot"]);
    }

    #[test]
    fn the_arrows_go_around_a_menu() {
        assert_eq!(next_entry(None, 1, 3), Some(0));
        assert_eq!(next_entry(None, -1, 3), Some(2));
        assert_eq!(next_entry(Some(2), 1, 3), Some(0));
        assert_eq!(next_entry(Some(0), -1, 3), Some(2));
        assert_eq!(next_entry(Some(1), 1, 0), None);
    }

    #[test]
    fn the_panel_fits_the_island_and_the_screen() {
        // A 720 pixel screen leaves 500.
        assert_eq!(panel_height(900., 6., Some(720.)), 500.);
        // Never over 700, nor under 420.
        assert_eq!(panel_height(900., 6., Some(1440.)), 700.);
        assert_eq!(panel_height(900., 6., Some(480.)), 420.);
        // The island's room.
        assert_eq!(panel_height(560., 6., Some(1440.)), 554.);
        // An unknown screen counts as 1080.
        assert_eq!(panel_height(900., 6., None), 700.);
    }

    #[test]
    fn menus_stay_inside_the_panel() {
        let hook = |left, top| Hook {
            left,
            right: left + 220.,
            top,
            bottom: top + 32.,
        };
        let room = (960., 500.);
        assert_eq!(place(hook(100., 50.), (220., 200.), room, 12.), (100., 86.));
        // A wider one ends where the button does.
        assert_eq!(place(hook(300., 50.), (320., 200.), room, 12.), (200., 86.));
        // Over it where there's no room below, and never past the edge.
        assert_eq!(
            place(hook(900., 400.), (220., 200.), room, 12.),
            (728., 196.)
        );
        // Neither fits: as low as it goes.
        assert_eq!(
            place(hook(100., 200.), (220., 380.), room, 12.),
            (100., 108.)
        );
    }
}
