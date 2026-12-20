//! The control center's arrangement, as plain data: which cards and pages it
//! shows in which order, the edits to it, and where each card goes on the
//! grid. `ControlCenter.qml`'s functions, without the view.

use mochi_ui_kit::daemon::Contribution;
use mochi_ui_kit::{Value, payload};
use serde::Deserialize;

/// The arrangement the control center keeps in its state, or the one being
/// made while editing. Keys are `module/id`.
#[derive(Debug, Default, Clone, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub(crate) struct Arrangement {
    pub(crate) order: Vec<String>,
    pub(crate) hidden: Vec<String>,
    pub(crate) pages: Vec<String>,
    pub(crate) hidden_pages: Vec<String>,
}

/// What a card's `options` say.
#[derive(Debug, Default, Clone, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct CardOptions {
    /// Columns, 1 to 3.
    pub(crate) span: Option<f64>,
    /// Rows, 1 or 2; measured when not given.
    pub(crate) rows: Option<f64>,
    /// The page of its module the card opens, otherwise the module's first.
    pub(crate) page: Option<String>,
    /// Off the home until `order` lists it.
    pub(crate) spare: bool,
}

/// A card or a page a module offers.
#[derive(Debug, Default, Clone, PartialEq)]
pub(crate) struct Entry {
    pub(crate) module: String,
    pub(crate) id: String,
    pub(crate) view: String,
    pub(crate) title: String,
    pub(crate) icon: Option<String>,
    pub(crate) options: CardOptions,
}

impl Entry {
    pub(crate) fn from_contribution(contribution: &Contribution) -> Self {
        Self {
            module: contribution.module.clone(),
            id: contribution.id.clone(),
            view: contribution.view.clone(),
            title: contribution.title.clone(),
            icon: contribution.icon.clone(),
            options: if contribution.options.is_null() {
                CardOptions::default()
            } else {
                payload(&contribution.options)
            },
        }
    }

    /// `module/id`.
    pub(crate) fn key(&self) -> String {
        format!("{}/{}", self.module, self.id)
    }

    /// The columns it spans, 1 to `columns`.
    pub(crate) fn span(&self, columns: usize) -> usize {
        let span = self.options.span.unwrap_or(1.).trunc();
        span.clamp(1., columns as f64) as usize
    }

    /// The rows it declares, 1 or 2.
    pub(crate) fn declared_rows(&self) -> Option<usize> {
        self.options
            .rows
            .map(|rows| rows.trunc().clamp(1., 2.) as usize)
    }
}

/// The home tab, first in the navbar.
pub(crate) fn home_tab() -> Entry {
    Entry {
        module: String::new(),
        id: "home".to_owned(),
        view: String::new(),
        title: "Home".to_owned(),
        icon: Some("home".to_owned()),
        options: CardOptions::default(),
    }
}

/// A tab's key: `home`, or `module/id` for a page.
pub(crate) fn tab_key(entry: &Entry) -> String {
    if entry.module.is_empty() {
        "home".to_owned()
    } else {
        entry.key()
    }
}

/// Cards or pages in an arrangement's order: the listed ones first, then the
/// rest in the order they're offered.
pub(crate) fn ranked(entries: &[Entry], listed: &[String]) -> Vec<Entry> {
    let mut ranked: Vec<(usize, &Entry)> = entries
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            let key = entry.key();
            let rank = listed
                .iter()
                .position(|other| *other == key)
                .unwrap_or(listed.len() + index);
            (rank, entry)
        })
        .collect();
    // Stable, as JavaScript's sort is.
    ranked.sort_by_key(|(rank, _)| *rank);
    ranked.into_iter().map(|(_, entry)| entry.clone()).collect()
}

/// `list` with `key` put where `target` is, pushing `target` along.
pub(crate) fn moved(list: &[String], key: &str, target: &str) -> Vec<String> {
    let from = list.iter().position(|other| other == key);
    let to = list.iter().position(|other| other == target);
    let (Some(from), Some(to)) = (from, to) else {
        return list.to_vec();
    };
    if from == to {
        return list.to_vec();
    }
    let mut next: Vec<String> = list.iter().filter(|other| *other != key).cloned().collect();
    next.insert(to.min(next.len()), key.to_owned());
    next
}

/// `list` without `key`, and `key` at the end of `order`: back on the home
/// or in the navbar, last.
pub(crate) fn shown(hidden: &[String], order: &[String], key: &str) -> (Vec<String>, Vec<String>) {
    let hidden = hidden
        .iter()
        .filter(|other| *other != key)
        .cloned()
        .collect();
    let mut order: Vec<String> = order
        .iter()
        .filter(|other| *other != key)
        .cloned()
        .collect();
    order.push(key.to_owned());
    (hidden, order)
}

/// The cards kept off the home: the hidden ones, and the spare ones the
/// order doesn't list yet.
pub(crate) fn saved_hidden(layout: &Arrangement, offered: &[Entry]) -> Vec<String> {
    let mut hidden = layout.hidden.clone();
    hidden.extend(
        offered
            .iter()
            .filter(|entry| entry.options.spare && !layout.order.contains(&entry.key()))
            .map(Entry::key),
    );
    hidden
}

/// Whether a module's state says its page can't be reached, like Bluetooth
/// without an adapter.
pub(crate) fn available(state: Option<&Value>) -> bool {
    state
        .and_then(|state| state.get("available"))
        .is_none_or(|available| *available != Value::Bool(false))
}

/// Where each card goes on a grid `columns` wide: in order, each in the
/// first place where its columns and rows are free, so wide and tall cards
/// leave no gaps. Takes `(span, rows)` and gives `(row, column)`, and the
/// rows taken in all.
pub(crate) fn place(cards: &[(usize, usize)], columns: usize) -> (Vec<(usize, usize)>, usize) {
    let mut taken: Vec<Vec<bool>> = Vec::new();
    let free = |taken: &Vec<Vec<bool>>, row: usize, column: usize, span: usize, rows: usize| {
        (row..row + rows)
            .all(|r| (column..column + span).all(|c| !taken.get(r).is_some_and(|cells| cells[c])))
    };
    let mut placed = Vec::with_capacity(cards.len());
    let mut bottom = 0;
    for &(span, rows) in cards {
        let span = span.clamp(1, columns);
        let rows = rows.max(1);
        let mut at = (0, 0);
        'search: for row in 0.. {
            for column in 0..=columns - span {
                if free(&taken, row, column, span, rows) {
                    at = (row, column);
                    break 'search;
                }
            }
        }
        let (row, column) = at;
        for r in row..row + rows {
            if taken.len() <= r {
                taken.resize(r + 1, vec![false; columns]);
            }
            for cell in &mut taken[r][column..column + span] {
                *cell = true;
            }
        }
        bottom = bottom.max(row + rows);
        placed.push(at);
    }
    (placed, bottom)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn entry(module: &str, id: &str) -> Entry {
        Entry {
            module: module.to_owned(),
            id: id.to_owned(),
            ..Entry::default()
        }
    }

    fn keys(entries: &[Entry]) -> Vec<String> {
        entries.iter().map(Entry::key).collect()
    }

    fn strings(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    /// The control center's state, as `publish` in
    /// `modules/control-center/src/lib.rs` sends it.
    #[test]
    fn the_state_parses() {
        let parsed: Arrangement = payload(&json!({
            "order": ["audio/volume", "network/wifi"],
            "hidden": ["weather/today"],
            "pages": ["media/player"],
            "hidden_pages": []
        }));
        assert_eq!(parsed.order, strings(&["audio/volume", "network/wifi"]));
        assert_eq!(parsed.hidden, strings(&["weather/today"]));
        assert_eq!(parsed.pages, strings(&["media/player"]));
        assert!(parsed.hidden_pages.is_empty());
    }

    #[test]
    fn card_options_parse() {
        let options: CardOptions = payload(&json!({"span": 2, "rows": 3, "page": "devices"}));
        let card = Entry {
            options,
            ..entry("audio", "volume")
        };
        assert_eq!(card.span(3), 2);
        assert_eq!(card.declared_rows(), Some(2));
        assert_eq!(card.options.page.as_deref(), Some("devices"));
        assert!(!card.options.spare);
        let wide: CardOptions = payload(&json!({"span": 7, "spare": true}));
        let wide = Entry {
            options: wide,
            ..entry("a", "b")
        };
        assert_eq!(wide.span(3), 3);
        assert_eq!(wide.declared_rows(), None);
        assert!(wide.options.spare);
    }

    #[test]
    fn listed_entries_come_first_then_the_rest_as_offered() {
        let offered = [
            entry("a", "1"),
            entry("b", "1"),
            entry("c", "1"),
            entry("d", "1"),
        ];
        let listed = strings(&["c/1", "a/1"]);
        assert_eq!(
            keys(&ranked(&offered, &listed)),
            strings(&["c/1", "a/1", "b/1", "d/1"])
        );
        assert_eq!(keys(&ranked(&offered, &[])), keys(&offered));
    }

    #[test]
    fn moving_puts_a_key_where_its_target_was() {
        let list = strings(&["a", "b", "c", "d"]);
        assert_eq!(moved(&list, "a", "c"), strings(&["b", "c", "a", "d"]));
        assert_eq!(moved(&list, "d", "b"), strings(&["a", "d", "b", "c"]));
        assert_eq!(moved(&list, "a", "a"), list);
        assert_eq!(moved(&list, "x", "a"), list);
        assert_eq!(moved(&list, "a", "d"), strings(&["b", "c", "d", "a"]));
    }

    #[test]
    fn a_card_put_back_goes_last() {
        let (hidden, order) = shown(&strings(&["b"]), &strings(&["a", "b", "c"]), "b");
        assert!(hidden.is_empty());
        assert_eq!(order, strings(&["a", "c", "b"]));
    }

    #[test]
    fn spare_cards_stay_off_until_listed() {
        let mut spare = entry("clock", "world");
        spare.options.spare = true;
        let offered = [entry("audio", "volume"), spare];
        let layout = Arrangement {
            hidden: strings(&["audio/volume"]),
            ..Arrangement::default()
        };
        assert_eq!(
            saved_hidden(&layout, &offered),
            strings(&["audio/volume", "clock/world"])
        );
        let layout = Arrangement {
            order: strings(&["clock/world"]),
            ..Arrangement::default()
        };
        assert!(saved_hidden(&layout, &offered).is_empty());
    }

    #[test]
    fn only_available_false_hides_a_page() {
        assert!(available(None));
        assert!(available(Some(&json!({}))));
        assert!(available(Some(&json!({"available": true}))));
        assert!(!available(Some(&json!({"available": false}))));
    }

    #[test]
    fn cards_fill_the_first_free_cells() {
        // A wide card, two small ones, a tall one, a small one.
        let (placed, rows) = place(&[(2, 1), (1, 1), (1, 1), (1, 2), (1, 1)], 3);
        assert_eq!(placed, vec![(0, 0), (0, 2), (1, 0), (1, 1), (1, 2)]);
        assert_eq!(rows, 3);
        // A tall card leaves room beside it for the next ones.
        let (placed, rows) = place(&[(1, 2), (2, 1), (2, 1)], 3);
        assert_eq!(placed, vec![(0, 0), (0, 1), (1, 1)]);
        assert_eq!(rows, 2);
        assert_eq!(place(&[], 3), (vec![], 0));
    }
}
