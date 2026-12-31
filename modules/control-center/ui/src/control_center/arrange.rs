//! The control center's arrangement, as plain data: which cards its pages
//! show in which order, which pages the navbar has, the edits to them, and
//! where each card goes on the grid.

use mochi_ui_kit::daemon::Contribution;
use mochi_ui_kit::{Value, payload};
use serde::Deserialize;

/// The page of cards every control center has.
pub(crate) const HOME: &str = "home";
/// The page with every other page on it.
pub(crate) const ALL: &str = "pages";
/// What a page of one's own is called, before its name: `board/Games`.
pub(crate) const BOARD: &str = "board";
/// The most characters of a page's name, as the daemon keeps it.
const NAME: usize = 24;

/// A page of one's own: a home with other cards.
#[derive(Debug, Default, Clone, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub(crate) struct Board {
    pub(crate) name: String,
    pub(crate) icon: String,
    pub(crate) cards: Vec<String>,
}

impl Board {
    /// `board/<name>`.
    pub(crate) fn key(&self) -> String {
        format!("{BOARD}/{}", self.name)
    }
}

/// An icon a page of one's own can have, and what it's for.
#[derive(Debug, Default, Clone, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub(crate) struct Icon {
    pub(crate) value: String,
    pub(crate) label: String,
}

/// The arrangement the control center keeps in its state. Keys are
/// `module/id`, or `board/name` for a page of one's own.
#[derive(Debug, Default, Clone, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub(crate) struct Arrangement {
    /// The home's cards.
    pub(crate) order: Vec<String>,
    pub(crate) hidden: Vec<String>,
    /// The navbar's pages after Home.
    pub(crate) pages: Vec<String>,
    pub(crate) boards: Vec<Board>,
    pub(crate) icons: Vec<Icon>,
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

/// A card or a page a module offers, or a tab in the navbar.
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

    pub(crate) fn from_board(board: &Board) -> Self {
        Self {
            module: BOARD.to_owned(),
            id: board.name.clone(),
            title: board.name.clone(),
            icon: Some(board.icon.clone()),
            ..Self::default()
        }
    }

    /// One of the control center's own pages: the home, or All pages.
    pub(crate) fn own(id: &str, title: &str, icon: &str) -> Self {
        Self {
            id: id.to_owned(),
            title: title.to_owned(),
            icon: Some(icon.to_owned()),
            ..Self::default()
        }
    }

    /// `module/id`, or the id alone for the control center's own pages.
    pub(crate) fn key(&self) -> String {
        if self.module.is_empty() {
            self.id.clone()
        } else {
            format!("{}/{}", self.module, self.id)
        }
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

/// Cards in an arrangement's order: the listed ones first, then the rest in
/// the order they're offered.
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

/// The entries `keys` names, in that order. One a module that's off offers
/// is left out.
pub(crate) fn named(entries: &[Entry], keys: &[String]) -> Vec<Entry> {
    keys.iter()
        .filter_map(|key| entries.iter().find(|entry| entry.key() == *key))
        .cloned()
        .collect()
}

/// The entries `keys` doesn't name.
pub(crate) fn others(entries: &[Entry], keys: &[String]) -> Vec<Entry> {
    entries
        .iter()
        .filter(|entry| !keys.contains(&entry.key()))
        .cloned()
        .collect()
}

/// Where a dragged card goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Target {
    /// Where this one is, pushing it along.
    At(String),
    /// After the others.
    End,
    /// Off the page.
    Off,
}

/// `list` with `key` moved to, or put at, `target`.
pub(crate) fn dropped(list: &[String], key: &str, target: &Target) -> Vec<String> {
    let mut next: Vec<String> = list.iter().filter(|other| *other != key).cloned().collect();
    match target {
        Target::Off => {}
        Target::End => next.push(key.to_owned()),
        Target::At(other) => {
            // Its place in the list as it was: moving a card forward puts it
            // after the one it's dropped on, moving it back before it.
            let at = list
                .iter()
                .position(|listed| listed == other)
                .unwrap_or(next.len());
            next.insert(at.min(next.len()), key.to_owned());
        }
    }
    next
}

impl Arrangement {
    pub(crate) fn board(&self, key: &str) -> Option<&Board> {
        self.boards.iter().find(|board| board.key() == key)
    }

    /// The home's cards in order. A `spare` one waits until `order` lists
    /// it, and any other a module offers shows without being listed.
    pub(crate) fn home(&self, offered: &[Entry]) -> Vec<String> {
        ranked(offered, &self.order)
            .iter()
            .filter(|entry| {
                let key = entry.key();
                !self.hidden.contains(&key) && (!entry.options.spare || self.order.contains(&key))
            })
            .map(Entry::key)
            .collect()
    }

    /// Keeps `on` as the home's cards. The others go after them in the
    /// order, and what's offered and not on the home is hidden; a module
    /// that's off for now keeps what it had.
    pub(crate) fn keep_home(&mut self, offered: &[Entry], on: &[String]) {
        let offers = |key: &String| offered.iter().any(|entry| entry.key() == *key);
        let off: Vec<String> = others(&ranked(offered, &self.order), on)
            .iter()
            .map(Entry::key)
            .collect();
        let mut order = on.to_vec();
        order.extend(off.iter().cloned());
        order.extend(self.order.iter().filter(|key| !offers(key)).cloned());
        let mut hidden = off;
        hidden.extend(self.hidden.iter().filter(|key| !offers(key)).cloned());
        self.order = order;
        self.hidden = hidden;
    }

    /// Keeps a page of one's own, in place of the one called `was`; a new
    /// one joins the navbar. As `save_board` in the daemon's module does it.
    pub(crate) fn keep_board(&mut self, board: Board, was: Option<&str>) {
        let key = board.key();
        match was {
            Some(was) => {
                let old = format!("{BOARD}/{was}");
                self.boards.retain(|other| other.name != was);
                for page in self.pages.iter_mut().filter(|page| **page == old) {
                    page.clone_from(&key);
                }
            }
            None => self.pin(&key),
        }
        self.boards.retain(|other| other.name != board.name);
        self.boards.push(board);
        self.boards.sort_by(|a, b| a.name.cmp(&b.name));
    }

    pub(crate) fn delete_board(&mut self, name: &str) {
        let key = format!("{BOARD}/{name}");
        self.boards.retain(|board| board.name != name);
        self.pages.retain(|page| *page != key);
    }

    /// Puts a page in the navbar: one of one's own after the others of
    /// one's own, a module's last.
    pub(crate) fn pin(&mut self, key: &str) {
        self.pages.retain(|page| page != key);
        let own = format!("{BOARD}/");
        let at = if key.starts_with(&own) {
            self.pages
                .iter()
                .rposition(|page| page.starts_with(&own))
                .map_or(0, |last| last + 1)
        } else {
            self.pages.len()
        };
        self.pages.insert(at, key.to_owned());
    }

    pub(crate) fn unpin(&mut self, key: &str) {
        self.pages.retain(|page| page != key);
    }

    /// Whether a page is called `name` already, the control center's own
    /// included. `was` is the name of the one being renamed.
    pub(crate) fn taken(&self, name: &str, was: Option<&str>) -> bool {
        let name = name.to_lowercase();
        ["home", "pages", "all pages"].contains(&name.as_str())
            || self
                .boards
                .iter()
                .any(|board| Some(board.name.as_str()) != was && board.name.to_lowercase() == name)
    }

    /// `name`, with a number after it when a page is called that.
    pub(crate) fn free_name(&self, name: &str) -> String {
        std::iter::once(name.to_owned())
            .chain((2..).map(|number| format!("{name} {number}")))
            .find(|name| !self.taken(name, None))
            .unwrap_or_default()
    }
}

/// `text` as a page's name can be typed: without what the settings can't
/// keep in one, and no longer than the navbar shows.
pub(crate) fn typed_name(text: &str) -> String {
    text.trim_start()
        .chars()
        .filter(|c| !['.', '/', ',', '"'].contains(c) && !c.is_control())
        .take(NAME)
        .collect()
}

/// Whether a module's state says its page can't be reached, like Bluetooth
/// without an adapter.
pub(crate) fn available(state: Option<&Value>) -> bool {
    state
        .and_then(|state| state.get("available"))
        .is_none_or(|available| *available != Value::Bool(false))
}

/// How many tabs of `each` pixels fit in `room`, beside what `taken` takes.
pub(crate) fn fitting(room: f32, taken: f32, each: f32) -> usize {
    ((room - taken) / each).floor().max(0.) as usize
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

    fn board(name: &str, cards: &[&str]) -> Board {
        Board {
            name: name.to_owned(),
            icon: "work".to_owned(),
            cards: strings(cards),
        }
    }

    /// The control center's state, as `state` in
    /// `modules/control-center/src/lib.rs` sends it.
    #[test]
    fn the_state_parses() {
        let parsed: Arrangement = payload(&json!({
            "order": ["audio/volume", "network/wifi"],
            "hidden": ["weather/today"],
            "pages": ["board/Games", "media/player"],
            "boards": [{"name": "Games", "icon": "work", "cards": ["audio/volume"]}],
            "icons": [{"value": "work", "label": "Work", "icon": "work"}]
        }));
        assert_eq!(parsed.order, strings(&["audio/volume", "network/wifi"]));
        assert_eq!(parsed.hidden, strings(&["weather/today"]));
        assert_eq!(parsed.pages, strings(&["board/Games", "media/player"]));
        assert_eq!(
            parsed.board("board/Games"),
            Some(&board("Games", &["audio/volume"]))
        );
        assert_eq!(parsed.icons[0].label, "Work");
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
        let listed = strings(&["c/1", "x/1", "a/1"]);
        assert_eq!(
            keys(&ranked(&offered, &listed)),
            strings(&["c/1", "a/1", "b/1", "d/1"])
        );
        assert_eq!(keys(&ranked(&offered, &[])), keys(&offered));
        assert_eq!(keys(&named(&offered, &listed)), strings(&["c/1", "a/1"]));
        assert_eq!(keys(&others(&offered, &listed)), strings(&["b/1", "d/1"]));
    }

    #[test]
    fn a_dropped_card_goes_where_its_target_was() {
        let list = strings(&["a", "b", "c", "d"]);
        let at = |key: &str| Target::At(key.to_owned());
        assert_eq!(
            dropped(&list, "a", &at("c")),
            strings(&["b", "c", "a", "d"])
        );
        assert_eq!(
            dropped(&list, "d", &at("b")),
            strings(&["a", "d", "b", "c"])
        );
        assert_eq!(dropped(&list, "a", &at("a")), list);
        assert_eq!(
            dropped(&list, "a", &at("d")),
            strings(&["b", "c", "d", "a"])
        );
        assert_eq!(
            dropped(&list, "b", &Target::End),
            strings(&["a", "c", "d", "b"])
        );
        assert_eq!(dropped(&list, "b", &Target::Off), strings(&["a", "c", "d"]));
        // One that wasn't on the page yet.
        assert_eq!(
            dropped(&list, "x", &at("b")),
            strings(&["a", "x", "b", "c", "d"])
        );
        assert_eq!(dropped(&[], "x", &Target::End), strings(&["x"]));
    }

    #[test]
    fn the_home_keeps_what_was_taken_off_and_what_waits() {
        let mut spare = entry("clock", "world");
        spare.options.spare = true;
        let offered = [entry("audio", "volume"), spare, entry("power", "status")];
        let mut layout = Arrangement {
            hidden: strings(&["audio/volume", "gone/card"]),
            ..Arrangement::default()
        };
        assert_eq!(layout.home(&offered), strings(&["power/status"]));
        layout.keep_home(&offered, &strings(&["clock/world", "power/status"]));
        assert_eq!(
            layout.home(&offered),
            strings(&["clock/world", "power/status"])
        );
        // A card of a module that's off for now stays off when it's back.
        assert_eq!(layout.hidden, strings(&["audio/volume", "gone/card"]));
        // A card a module adds later shows by itself.
        let later = [offered.to_vec(), vec![entry("new", "card")]].concat();
        assert_eq!(
            layout.home(&later),
            strings(&["clock/world", "power/status", "new/card"])
        );
    }

    #[test]
    fn a_page_of_one_s_own_is_kept_renamed_and_deleted() {
        let mut layout = Arrangement {
            pages: strings(&["network/page"]),
            ..Arrangement::default()
        };
        layout.keep_board(board("Work", &["a/1"]), None);
        layout.keep_board(board("Games", &["a/1"]), None);
        assert_eq!(
            layout.pages,
            strings(&["board/Work", "board/Games", "network/page"])
        );
        assert_eq!(layout.boards[0].name, "Games");
        layout.keep_board(board("Play", &["b/1"]), Some("Games"));
        assert_eq!(
            layout.pages,
            strings(&["board/Work", "board/Play", "network/page"])
        );
        assert_eq!(layout.boards.len(), 2);
        // Taken out of the navbar, it stays out when its cards change.
        layout.unpin("board/Work");
        layout.keep_board(board("Work", &["b/1"]), Some("Work"));
        assert_eq!(layout.pages, strings(&["board/Play", "network/page"]));
        layout.delete_board("Play");
        assert_eq!(layout.pages, strings(&["network/page"]));
        layout.pin("audio/mixer");
        assert_eq!(layout.pages, strings(&["network/page", "audio/mixer"]));
    }

    #[test]
    fn a_page_s_name_is_its_own() {
        let layout = Arrangement {
            boards: vec![board("Games", &["a/1"])],
            ..Arrangement::default()
        };
        assert!(layout.taken("games", None));
        assert!(!layout.taken("games", Some("Games")));
        assert!(layout.taken("Home", None));
        assert_eq!(layout.free_name("Games"), "Games 2");
        assert_eq!(layout.free_name("Work"), "Work");
        assert_eq!(typed_name(" a.b/c, d\""), "abc d");
        assert_eq!(typed_name(&"é".repeat(40)).chars().count(), NAME);
    }

    #[test]
    fn only_available_false_hides_a_page() {
        assert!(available(None));
        assert!(available(Some(&json!({}))));
        assert!(available(Some(&json!({"available": true}))));
        assert!(!available(Some(&json!({"available": false}))));
    }

    #[test]
    fn the_navbar_has_no_more_tabs_than_fit() {
        assert_eq!(fitting(420., 100., 42.), 7);
        assert_eq!(fitting(100., 200., 42.), 0);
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
