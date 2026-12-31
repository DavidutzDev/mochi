//! Finds time zones by what people type: a city, a region, a country or an
//! offset, like "tok", "buenos aires", "japan" or "utc+9". A port of
//! `Zones.js`.
//!
//! The zones are what a module publishes as `timezones`, from
//! `mochi_core::zones`, west to east: `{value, label, detail}`, like
//! `{"value": "Asia/Tokyo", "label": "Tokyo, Asia", "detail": "UTC+9 ·
//! Japan"}`. ZonePicker lists what [`rows`] gives.

use serde::Deserialize;

/// A zone as a module publishes it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Zone {
    pub value: String,
    pub label: String,
    pub detail: String,
}

impl Zone {
    pub fn new(value: &str, label: &str, detail: &str) -> Self {
        Self {
            value: value.to_owned(),
            label: label.to_owned(),
            detail: detail.to_owned(),
        }
    }
}

/// A row of a zone picker: a heading, or a zone to pick.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ZoneRow {
    Heading(String),
    Zone {
        value: String,
        label: String,
        detail: String,
    },
}

impl ZoneRow {
    fn of(zone: &Zone) -> Self {
        Self::Zone {
            value: zone.value.clone(),
            label: zone.label.clone(),
            detail: zone.detail.clone(),
        }
    }

    /// The zone's name, for a zone row.
    pub fn value(&self) -> Option<&str> {
        match self {
            Self::Zone { value, .. } => Some(value),
            Self::Heading(_) => None,
        }
    }

    pub fn is_zone(&self) -> bool {
        matches!(self, Self::Zone { .. })
    }
}

/// The headings over the chosen zones, the suggested ones and the rest. An
/// empty one leaves its heading out.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Titles {
    pub chosen: String,
    pub suggested: String,
    pub all: String,
}

impl Default for Titles {
    fn default() -> Self {
        Self {
            chosen: "Chosen".to_owned(),
            suggested: "Suggested".to_owned(),
            all: "Every zone".to_owned(),
        }
    }
}

/// The letter under an accented Latin letter, for the letters a canonical
/// decomposition splits (NFD): "São" finds "Sao".
fn base(c: char) -> char {
    match c {
        'À'..='Å' => 'A',
        'Ç' => 'C',
        'È'..='Ë' => 'E',
        'Ì'..='Ï' => 'I',
        'Ñ' => 'N',
        'Ò'..='Ö' => 'O',
        'Ù'..='Ü' => 'U',
        'Ý' | 'Ÿ' => 'Y',
        'à'..='å' => 'a',
        'ç' => 'c',
        'è'..='ë' => 'e',
        'ì'..='ï' => 'i',
        'ñ' => 'n',
        'ò'..='ö' => 'o',
        'ù'..='ü' => 'u',
        'ý' | 'ÿ' => 'y',
        'Ā' | 'Ă' | 'Ą' => 'A',
        'ā' | 'ă' | 'ą' => 'a',
        'Ć' | 'Ĉ' | 'Ċ' | 'Č' => 'C',
        'ć' | 'ĉ' | 'ċ' | 'č' => 'c',
        'Ď' => 'D',
        'ď' => 'd',
        'Ē' | 'Ĕ' | 'Ė' | 'Ę' | 'Ě' => 'E',
        'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => 'e',
        'Ĝ' | 'Ğ' | 'Ġ' | 'Ģ' => 'G',
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => 'g',
        'Ĥ' => 'H',
        'ĥ' => 'h',
        'Ĩ' | 'Ī' | 'Ĭ' | 'Į' | 'İ' => 'I',
        'ĩ' | 'ī' | 'ĭ' | 'į' => 'i',
        'Ĵ' => 'J',
        'ĵ' => 'j',
        'Ķ' => 'K',
        'ķ' => 'k',
        'Ĺ' | 'Ļ' | 'Ľ' => 'L',
        'ĺ' | 'ļ' | 'ľ' => 'l',
        'Ń' | 'Ņ' | 'Ň' => 'N',
        'ń' | 'ņ' | 'ň' => 'n',
        'Ō' | 'Ŏ' | 'Ő' => 'O',
        'ō' | 'ŏ' | 'ő' => 'o',
        'Ŕ' | 'Ŗ' | 'Ř' => 'R',
        'ŕ' | 'ŗ' | 'ř' => 'r',
        'Ś' | 'Ŝ' | 'Ş' | 'Š' => 'S',
        'ś' | 'ŝ' | 'ş' | 'š' => 's',
        'Ţ' | 'Ť' => 'T',
        'ţ' | 'ť' => 't',
        'Ũ' | 'Ū' | 'Ŭ' | 'Ů' | 'Ű' | 'Ų' => 'U',
        'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => 'u',
        'Ŵ' => 'W',
        'ŵ' => 'w',
        'Ŷ' => 'Y',
        'ŷ' => 'y',
        'Ź' | 'Ż' | 'Ž' => 'Z',
        'ź' | 'ż' | 'ž' => 'z',
        'Ș' => 'S',
        'ș' => 's',
        'Ț' => 'T',
        'ț' => 't',
        other => other,
    }
}

/// Lower case, without accents or underscores, so "sao" finds São Paulo
/// and "São" finds Sao_Paulo.
pub fn fold(text: &str) -> String {
    text.chars()
        // Combining marks, as typed after their letter.
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .map(|c| if c == '_' { ' ' } else { base(c) })
        .collect::<String>()
        .to_lowercase()
}

/// How well `zone` matches the typed `words`, all of `whole`: 0 when its
/// city starts with the whole query, 1 when a word of its city starts with
/// the first word, 2 when each word starts a word of it, 3 when each is
/// somewhere in it, and `None` when one isn't.
pub fn rank(zone: &Zone, words: &[String], whole: &str) -> Option<u8> {
    let city = fold(zone.label.split(',').next().unwrap_or_default());
    let text = fold(&format!("{} {} {}", zone.label, zone.value, zone.detail));
    if !words.iter().all(|word| text.contains(word.as_str())) {
        return None;
    }
    if city.starts_with(whole) {
        return Some(0);
    }
    let first = words.first().map(String::as_str).unwrap_or_default();
    if city
        .split(|c: char| c.is_whitespace() || c == '-' || c == '/')
        .any(|part| !part.is_empty() && part.starts_with(first))
    {
        return Some(1);
    }
    let parts: Vec<&str> = text
        .split(|c: char| c.is_whitespace() || ",/·()-".contains(c))
        .filter(|part| !part.is_empty())
        .collect();
    if words
        .iter()
        .all(|word| parts.iter().any(|part| part.starts_with(word.as_str())))
    {
        return Some(2);
    }
    Some(3)
}

/// The zones that match `query`, the best first, and west to east among
/// those that match as well. Every zone for an empty query.
pub fn search<'a>(zones: &'a [Zone], query: &str) -> Vec<&'a Zone> {
    let folded = fold(query);
    let whole = folded.trim();
    let words: Vec<String> = whole.split_whitespace().map(str::to_owned).collect();
    if words.is_empty() {
        return zones.iter().collect();
    }
    let mut matches: Vec<(u8, usize, &Zone)> = zones
        .iter()
        .enumerate()
        .filter_map(|(index, zone)| rank(zone, &words, whole).map(|rank| (rank, index, zone)))
        .collect();
    matches.sort_by_key(|(rank, index, _)| (*rank, *index));
    matches.into_iter().map(|(_, _, zone)| zone).collect()
}

/// Whether `text` reads like a zone's name: words of letters, digits, `_`,
/// `+` and `-`, joined by `/`.
fn named(text: &str) -> bool {
    text.split('/').all(|part| {
        !part.is_empty()
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '+' | '-'))
    })
}

/// What a picker lists. With a query: the matches, and with `custom`
/// what's typed last, as itself, when it reads like a zone's name and none
/// has it. A plain word, like "paris", is a search as long as it finds
/// something. Without: the `chosen` zones, then the `suggested` ones not
/// chosen, then every other zone, each under its title. A chosen zone the
/// list doesn't have, like one typed in the settings, comes as its name.
pub fn rows(
    zones: &[Zone],
    query: &str,
    chosen: &[String],
    suggested: &[String],
    titles: &Titles,
    custom: bool,
) -> Vec<ZoneRow> {
    let typed = query.trim();
    let by_name = |name: &str| zones.iter().find(|zone| zone.value == name);
    if !typed.is_empty() {
        let mut found: Vec<ZoneRow> = search(zones, typed).into_iter().map(ZoneRow::of).collect();
        let name = typed.contains('/') || found.is_empty();
        if custom && name && named(typed) && by_name(typed).is_none() {
            found.push(ZoneRow::Zone {
                value: typed.to_owned(),
                label: format!("Use \"{typed}\""),
                detail: "Typed, not in the system's list".to_owned(),
            });
        }
        return found;
    }
    let mut out = Vec::new();
    let heading = |out: &mut Vec<ZoneRow>, label: &str| {
        if !label.is_empty() {
            out.push(ZoneRow::Heading(label.to_owned()));
        }
    };
    let mut shown: Vec<&str> = Vec::new();
    if !chosen.is_empty() {
        heading(&mut out, &titles.chosen);
        for value in chosen {
            shown.push(value);
            out.push(match by_name(value) {
                Some(zone) => ZoneRow::of(zone),
                None => ZoneRow::Zone {
                    value: value.clone(),
                    label: value.clone(),
                    detail: "Not in the system's list".to_owned(),
                },
            });
        }
    }
    let more: Vec<&Zone> = suggested
        .iter()
        .filter(|value| !shown.contains(&value.as_str()))
        .filter_map(|value| by_name(value))
        .collect();
    if !more.is_empty() {
        heading(&mut out, &titles.suggested);
        for zone in more {
            shown.push(&zone.value);
            out.push(ZoneRow::of(zone));
        }
    }
    let rest: Vec<&Zone> = zones
        .iter()
        .filter(|zone| !shown.contains(&zone.value.as_str()))
        .collect();
    if !rest.is_empty() {
        heading(&mut out, &titles.all);
        out.extend(rest.into_iter().map(ZoneRow::of));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zones() -> Vec<Zone> {
        vec![
            Zone::new(
                "America/Los_Angeles",
                "Los Angeles, America",
                "UTC-8 · United States",
            ),
            Zone::new("America/Sao_Paulo", "Sao Paulo, America", "UTC-3 · Brazil"),
            Zone::new(
                "America/Argentina/Buenos_Aires",
                "Buenos Aires, Argentina, America",
                "UTC-3 · Argentina",
            ),
            Zone::new("Europe/London", "London, Europe", "UTC+0 · United Kingdom"),
            Zone::new("Europe/Paris", "Paris, Europe", "UTC+1 · France"),
            Zone::new("Africa/Abidjan", "Abidjan, Africa", "UTC+0 · Côte d'Ivoire"),
            Zone::new("Asia/Tokyo", "Tokyo, Asia", "UTC+9 · Japan"),
            Zone::new("Asia/Seoul", "Seoul, Asia", "UTC+9 · South Korea"),
            Zone::new(
                "Pacific/Port_Moresby",
                "Port Moresby, Pacific",
                "UTC+10 · Papua New Guinea",
            ),
        ]
    }

    fn values(found: &[&Zone]) -> Vec<String> {
        found.iter().map(|zone| zone.value.clone()).collect()
    }

    fn strings(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    // The expected values below come from running Zones.js under Node on
    // the same zones; see docs/gpui-port/reports/W0-D.md.

    #[test]
    fn fold_strips_accents_underscores_and_case() {
        assert_eq!(fold("São_Paulo"), "sao paulo");
        assert_eq!(fold("Côte d'Ivoire"), "cote d'ivoire");
        assert_eq!(fold("Sa\u{303}o"), "sao");
        assert_eq!(fold("UTC+9"), "utc+9");
    }

    #[test]
    fn search_ranks_cities_first() {
        let zones = zones();
        assert_eq!(values(&search(&zones, "tok")), strings(&["Asia/Tokyo"]));
        assert_eq!(
            values(&search(&zones, "utc+9")),
            strings(&["Asia/Tokyo", "Asia/Seoul"])
        );
        assert_eq!(
            values(&search(&zones, "buenos aires")),
            strings(&["America/Argentina/Buenos_Aires"])
        );
        assert_eq!(values(&search(&zones, "japan")), strings(&["Asia/Tokyo"]));
        assert_eq!(
            values(&search(&zones, "são")),
            strings(&["America/Sao_Paulo"])
        );
        assert_eq!(
            values(&search(&zones, "a")),
            strings(&[
                "Africa/Abidjan",
                "America/Los_Angeles",
                "America/Argentina/Buenos_Aires",
                "America/Sao_Paulo",
                "Asia/Tokyo",
                "Asia/Seoul",
                "Europe/Paris",
                "Pacific/Port_Moresby",
            ])
        );
        assert_eq!(
            values(&search(&zones, "united")),
            strings(&["America/Los_Angeles", "Europe/London"])
        );
        assert_eq!(
            values(&search(&zones, "ivoire")),
            strings(&["Africa/Abidjan"])
        );
        assert_eq!(values(&search(&zones, "  ")).len(), zones.len());
        assert!(search(&zones, "zzz").is_empty());
    }

    #[test]
    fn ranks_follow_zones_js() {
        let zones = zones();
        let words = |q: &str| -> Vec<String> { q.split_whitespace().map(str::to_owned).collect() };
        assert_eq!(rank(&zones[6], &words("tok"), "tok"), Some(0));
        assert_eq!(rank(&zones[0], &words("angeles"), "angeles"), Some(1));
        assert_eq!(rank(&zones[8], &words("new guinea"), "new guinea"), Some(2));
        assert_eq!(rank(&zones[6], &words("apan"), "apan"), Some(3));
        assert_eq!(rank(&zones[6], &words("paris"), "paris"), None);
    }

    #[test]
    fn rows_without_a_query_group_chosen_suggested_and_the_rest() {
        let zones = zones();
        let rows = rows(
            &zones[..4],
            "",
            &strings(&["Europe/London", "Mars/Olympus"]),
            &strings(&["Europe/London", "America/Sao_Paulo", "Nowhere/Else"]),
            &Titles::default(),
            false,
        );
        let want = vec![
            ZoneRow::Heading("Chosen".into()),
            ZoneRow::of(&zones[3]),
            ZoneRow::Zone {
                value: "Mars/Olympus".into(),
                label: "Mars/Olympus".into(),
                detail: "Not in the system's list".into(),
            },
            ZoneRow::Heading("Suggested".into()),
            ZoneRow::of(&zones[1]),
            ZoneRow::Heading("Every zone".into()),
            ZoneRow::of(&zones[0]),
            ZoneRow::of(&zones[2]),
        ];
        assert_eq!(rows, want);
    }

    #[test]
    fn rows_leave_out_empty_titles() {
        let zones = zones();
        let titles = Titles {
            chosen: String::new(),
            suggested: String::new(),
            all: String::new(),
        };
        let rows = rows(
            &zones[..2],
            "",
            &strings(&["Europe/Paris"]),
            &[],
            &titles,
            false,
        );
        assert!(rows.iter().all(ZoneRow::is_zone));
        assert_eq!(rows.len(), 3);
    }

    #[test]
    fn a_typed_name_comes_last_when_custom() {
        let zones = zones();
        let rows = rows(&zones, "Etc/GMT+5", &[], &[], &Titles::default(), true);
        assert_eq!(
            rows,
            vec![ZoneRow::Zone {
                value: "Etc/GMT+5".into(),
                label: "Use \"Etc/GMT+5\"".into(),
                detail: "Typed, not in the system's list".into(),
            }]
        );
        // Enter after a city's name takes the city.
        let city = super::rows(&zones, "tokyo", &[], &[], &Titles::default(), true);
        assert_eq!(city, vec![ZoneRow::of(&zones[6])]);
        let part = super::rows(&zones, "Asia/Tok", &[], &[], &Titles::default(), true);
        assert_eq!(part.first(), Some(&ZoneRow::of(&zones[6])));
        assert_eq!(part.len(), 2);
        // A zone that exists, or a search with spaces, isn't offered as typed.
        let known = super::rows(&zones, "Asia/Tokyo", &[], &[], &Titles::default(), true);
        assert_eq!(known, vec![ZoneRow::of(&zones[6])]);
        let spaced = super::rows(&zones, "new guinea", &[], &[], &Titles::default(), true);
        assert_eq!(spaced, vec![ZoneRow::of(&zones[8])]);
        assert!(super::rows(&zones, "Etc/GMT+5", &[], &[], &Titles::default(), false).is_empty());
    }

    #[test]
    fn names_read_like_zone_names() {
        assert!(named("Etc/GMT+5"));
        assert!(named("UTC"));
        assert!(!named("Etc//GMT"));
        assert!(!named("/Etc"));
        assert!(!named("new york"));
    }
}
