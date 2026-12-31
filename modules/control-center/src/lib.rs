//! The control center: a wide panel that grows out of the island. Its home
//! shows cards and a navbar at the bottom switches to pages. Other modules
//! provide both through [`ContributionSpec`]s with `target = "control-center"`:
//!
//! - `card`: a tile on the home screen. `options.span` sets its width in
//!   columns, 1 to 3. Its heading, and a click beside its controls, open
//!   its module's page: `options.page` names one when it has several. A
//!   card with `options.spare` set to true starts off the home, under Add a
//!   card while arranging it, until `order` lists it.
//! - `page`: a page that fills the panel, from its card, from All pages, or
//!   from the navbar when `pages` lists it.
//!
//! Contributed views get their module's published state as `payload`, and fill
//! the space the control center gives them. The control center knows nothing
//! about them: a module that isn't enabled simply contributes nothing.
//!
//! `mochi ipc control-center toggle`, bound to a key, opens and closes it. The
//! control center takes the height its content needs, up to `height`; what's
//! taller scrolls.
//!
//! The home is editable: the pencil in the navbar, or `edit`, lets you drag
//! cards into another order, take them off and put them back. Beside the
//! home there can be pages of one's own, each with a name, an icon and its
//! cards: `boards`. The navbar has the home, then the pages `pages` lists,
//! and All pages has every one. The view sends `arrange`, `arrange-pages`,
//! `save-page` and `delete-page`, which keep the result as settings. Those
//! are live, so the control center stays open while they change.

mod tour;

use std::collections::BTreeMap;

use mochi_core::{
    ActionSpec, ActivityId, ActivitySpec, ArgSpec, Assets, BoxFuture, ContributionSpec, Module,
    ModuleCommand, ModuleCtx, ModuleError, ModuleEvent, Priority, SettingsOp,
};
use serde::Deserialize;
use serde_json::json;

/// The views mochi-ui draws for this module.
pub const VIEWS: &[&str] = &["ControlCenter"];

#[derive(Debug, Default)]
pub struct ControlCenter;

#[derive(Debug, Clone, Deserialize, PartialEq, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
struct Settings {
    /// The panel's width, in logical pixels.
    width: u32,
    /// The room for the cards or a page, above the navbar.
    height: u32,
    /// The home's cards in this order, as module/id like
    /// "network/status"; the ones not listed follow in their own order.
    #[schemars(extend("x-source" = "control-center-card"))]
    order: Vec<String>,
    /// Cards to leave off the home, as module/id.
    #[schemars(extend("x-source" = "control-center-card"))]
    hidden: Vec<String>,
    /// Pages of your own beside the home, by name, each with its cards.
    #[schemars(extend("x-remove" = {"cards": []}))]
    boards: BTreeMap<String, Board>,
    /// What the navbar has after Home, in this order: a module's page as
    /// module/id, like "network/page", or one of yours as board/name. The
    /// others are under All pages.
    #[schemars(extend("x-source" = "control-center-page"))]
    pages: Vec<String>,
}

/// A page of one's own: a home with other cards.
#[derive(Debug, Clone, Deserialize, PartialEq, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
struct Board {
    /// Its icon in the navbar, by its Material Symbols name.
    #[schemars(extend("x-source" = "control-center-icon"))]
    icon: String,
    /// Its cards in order, as module/id. Without any, the page is gone.
    #[schemars(extend("x-source" = "control-center-card"))]
    cards: Vec<String>,
}

impl Default for Board {
    fn default() -> Self {
        Self {
            icon: "dashboard".to_owned(),
            cards: Vec::new(),
        }
    }
}

/// The pages the navbar has until it's arranged.
const PAGES: [&str; 6] = [
    "network/page",
    "bluetooth/page",
    "audio/mixer",
    "notifications/history",
    "clock/clock",
    "power/power",
];

/// The icons a page of one's own can have, and their names in the pickers.
const ICONS: [(&str, &str); 14] = [
    ("dashboard", "Cards"),
    ("sports_esports", "Games"),
    ("work", "Work"),
    ("code", "Code"),
    ("terminal", "Terminal"),
    ("school", "Studies"),
    ("headphones", "Music"),
    ("movie", "Films"),
    ("palette", "Drawing"),
    ("photo_camera", "Photos"),
    ("chat", "Chat"),
    ("dark_mode", "Night"),
    ("coffee", "Break"),
    ("flight", "Travel"),
];

/// What a page of one's own is called in `pages` and by `open`, before its
/// name.
const BOARD: &str = "board/";

/// The most characters of a page's name, which the navbar shows.
const NAME: usize = 24;

impl Default for Settings {
    fn default() -> Self {
        Self {
            width: 860,
            height: 480,
            order: Vec::new(),
            hidden: Vec::new(),
            boards: BTreeMap::new(),
            pages: PAGES.map(str::to_owned).to_vec(),
        }
    }
}

/// Applied while the control center runs, so arranging the home keeps it open.
const LIVE: [&str; 4] = ["order", "hidden", "boards", "pages"];

/// Whether a page can have this name: it's a key in the settings, and one
/// word of a list in `arrange-pages`.
fn check_name(name: &str) -> Result<(), String> {
    if name.trim().is_empty() || name.trim() != name {
        return Err("a page needs a name, without spaces around it".to_owned());
    }
    if name.chars().count() > NAME {
        return Err(format!("{name:?} is longer than {NAME} characters"));
    }
    if name.contains(['.', '/', ',', '"']) || name.chars().any(char::is_control) {
        return Err(format!(
            "{name:?} can't have a dot, a slash, a comma or a quote"
        ));
    }
    Ok(())
}

impl Settings {
    fn load(table: &mochi_core::toml::Table) -> Result<Self, String> {
        let settings: Self = mochi_core::settings(table).map_err(|error| error.to_string())?;
        if !(480..=2400).contains(&settings.width) {
            return Err(format!(
                "width is {}; it goes from 480 to 2400",
                settings.width
            ));
        }
        if !(240..=1600).contains(&settings.height) {
            return Err(format!(
                "height is {}; it goes from 240 to 1600",
                settings.height
            ));
        }
        for name in settings.boards.keys() {
            check_name(name).map_err(|error| format!("boards: {error}"))?;
        }
        Ok(settings)
    }

    /// The key of the page `text` names: `home`, `pages` for All pages, a
    /// module's page, or one of one's own, by its name alone too.
    fn page(&self, text: &str) -> String {
        if ["home", "pages"].contains(&text) {
            return text.to_owned();
        }
        let name = text.strip_prefix(BOARD).unwrap_or(text);
        let board = self.boards.keys().find(|board| *board == name).or_else(|| {
            let name = name.to_lowercase();
            self.boards
                .keys()
                .find(|board| board.to_lowercase() == name)
        });
        match board {
            Some(board) => format!("{BOARD}{board}"),
            None => text.to_owned(),
        }
    }
}

impl Module for ControlCenter {
    fn id(&self) -> &'static str {
        "control-center"
    }

    fn assets(&self) -> Assets {
        Assets::Names(VIEWS)
    }

    fn settings_example(&self) -> &'static str {
        include_str!("../settings.toml")
    }

    fn settings_page(&self) -> &'static str {
        include_str!("../panel.toml")
    }

    fn settings_schema(&self) -> Option<serde_json::Value> {
        Some(mochi_core::options::schema_of::<Settings>())
    }

    fn check_settings(&self, table: &mochi_core::toml::Table) -> Result<(), String> {
        Settings::load(table).map(drop)
    }

    fn live_settings(&self) -> &'static [&'static str] {
        &LIVE
    }

    fn actions(&self) -> Vec<ActionSpec> {
        vec![
            ActionSpec::new("toggle", "Open the control center, or close it when open").arg(
                ArgSpec::string("page", "The page to open it on, as open takes it")
                    .optional()
                    .source("control-center-page"),
            ),
            ActionSpec::new("open", "Open the control center").arg(
                ArgSpec::string(
                    "page",
                    "A page as module/id, like notifications/history, one of yours by its name, or pages for all of them",
                )
                .optional()
                .source("control-center-page"),
            ),
            ActionSpec::new("close", "Close the control center"),
            ActionSpec::new("edit", "Open the control center arranging its cards").arg(
                ArgSpec::string("page", "One of your pages, by its name; the home without")
                    .optional(),
            ),
            ActionSpec::new(
                "arrange",
                "Keep the home's cards in an order, and hide some",
            )
            .arg(ArgSpec::string(
                "order",
                "Cards as module/id, separated by commas, like network/status,clock/clock",
            ))
            .arg(ArgSpec::string("hidden", "Cards to hide, the same way").optional()),
            ActionSpec::new("arrange-pages", "Keep these pages in the navbar, in this order").arg(
                ArgSpec::string(
                    "pages",
                    "Pages as module/id or board/name, separated by commas, like board/Games,network/page",
                ),
            ),
            ActionSpec::new("save-page", "Keep a page of your own, with its cards")
                .arg(ArgSpec::string("name", "Its name, like Games"))
                .arg(ArgSpec::string("icon", "Its icon, like sports_esports"))
                .arg(ArgSpec::string(
                    "cards",
                    "Its cards as module/id, separated by commas, like audio/volume,clock/clock",
                ))
                .arg(ArgSpec::string("was", "The name it had, to rename it").optional()),
            ActionSpec::new("delete-page", "Delete a page of your own")
                .arg(ArgSpec::string("name", "Its name")),
        ]
    }

    // Every card and page comes from a module; the time is the clock's.
    fn contributions(&self) -> Vec<ContributionSpec> {
        let mut offers = tour::steps();
        // With the cards and pages modules offer it.
        offers.push(
            ContributionSpec::preload("ControlCenter")
                .options(json!({ "offered": ["card", "page"] })),
        );
        offers
    }

    fn run(self: Box<Self>, mut ctx: ModuleCtx) -> BoxFuture<'static, Result<(), ModuleError>> {
        Box::pin(async move {
            // check_settings refused sizes out of range.
            let mut settings: Settings = ctx.settings()?;
            let mut shown: Option<ActivityId> = None;
            publish(&ctx, &settings);
            while let Some(event) = ctx.next_event().await {
                match event {
                    ModuleEvent::Command(incoming) => {
                        command(&ctx, &mut settings, &mut shown, incoming);
                    }
                    ModuleEvent::Ended { activity, .. } if shown == Some(activity) => {
                        shown = None;
                    }
                    ModuleEvent::Reconfigured(table) => match Settings::load(&table) {
                        Ok(new) => {
                            settings = new;
                            publish(&ctx, &settings);
                        }
                        Err(error) => tracing::warn!(%error, "the control center's new settings"),
                    },
                    _ => {}
                }
            }
            Ok(())
        })
    }
}

/// The arrangement, for the view and the settings' pickers.
fn publish(ctx: &ModuleCtx, settings: &Settings) {
    ctx.publish_state(state(settings));
}

fn state(settings: &Settings) -> serde_json::Value {
    let boards: Vec<_> = settings
        .boards
        .iter()
        .filter(|(_, board)| !board.cards.is_empty())
        .map(|(name, board)| json!({ "name": name, "icon": board.icon, "cards": board.cards }))
        .collect();
    let icons = ICONS.map(|(icon, label)| json!({ "value": icon, "label": label, "icon": icon }));
    json!({
        "order": settings.order,
        "hidden": settings.hidden,
        "boards": boards,
        "pages": settings.pages,
        "icons": icons,
    })
}

/// A list of cards or pages as the actions take it.
fn cards(text: &str) -> Vec<String> {
    text.split(',')
        .map(str::trim)
        .filter(|card| !card.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Shows an arrangement at once and writes what changed, one option after
/// the other, which come back as `Reconfigured`.
fn keep(ctx: &ModuleCtx, settings: &Settings, changed: Vec<(String, serde_json::Value)>) {
    publish(ctx, settings);
    let changes: Vec<_> = changed
        .into_iter()
        .map(|(key, value)| {
            ctx.settings_op(SettingsOp::Set {
                path: format!("config.module.control-center.{key}"),
                value,
            })
        })
        .collect();
    tokio::spawn(async move {
        for change in changes {
            if let Err(error) = change.await {
                tracing::warn!(%error, "can't keep the control center's arrangement");
            }
        }
    });
}

/// What to write, by option.
type Changed = Vec<(String, serde_json::Value)>;

impl Settings {
    /// Keeps a page of one's own, renamed when it `was` another. A new one
    /// joins the navbar.
    fn save_board(
        &mut self,
        name: &str,
        board: Board,
        was: Option<&str>,
    ) -> Result<Changed, String> {
        check_name(name)?;
        if board.cards.is_empty() {
            return Err("a page needs a card".to_owned());
        }
        let was = was.filter(|was| *was != name);
        if was.is_some() && self.boards.contains_key(name) {
            return Err(format!("there is a page called {name:?} already"));
        }
        let key = format!("{BOARD}{name}");
        let mut changed = Vec::new();
        let pages = self.pages.clone();
        match was {
            Some(was) => {
                if self.boards.remove(was).is_none() {
                    return Err(format!("there is no page called {was:?}"));
                }
                changed.push((format!("boards.{was}"), serde_json::Value::Null));
                let old = format!("{BOARD}{was}");
                for page in self.pages.iter_mut().filter(|page| **page == old) {
                    page.clone_from(&key);
                }
            }
            None if self
                .boards
                .get(name)
                .is_none_or(|board| board.cards.is_empty()) =>
            {
                self.pages.retain(|page| *page != key);
                // After the others of one's own, before the modules'.
                let at = self
                    .pages
                    .iter()
                    .rposition(|page| page.starts_with(BOARD))
                    .map_or(0, |last| last + 1);
                self.pages.insert(at, key);
            }
            None => {}
        }
        changed.push((
            format!("boards.{name}"),
            json!({ "icon": board.icon, "cards": board.cards }),
        ));
        self.boards.insert(name.to_owned(), board);
        if self.pages != pages {
            changed.push(("pages".to_owned(), json!(self.pages)));
        }
        Ok(changed)
    }

    fn delete_board(&mut self, name: &str) -> Result<Changed, String> {
        if self.boards.remove(name).is_none() {
            return Err(format!("there is no page called {name:?}"));
        }
        let mut changed = vec![(format!("boards.{name}"), serde_json::Value::Null)];
        let key = format!("{BOARD}{name}");
        if self.pages.contains(&key) {
            self.pages.retain(|page| *page != key);
            changed.push(("pages".to_owned(), json!(self.pages)));
        }
        Ok(changed)
    }
}

fn command(
    ctx: &ModuleCtx,
    settings: &mut Settings,
    shown: &mut Option<ActivityId>,
    command: ModuleCommand,
) {
    let result = match command.action.as_str() {
        "toggle" if shown.is_some() => {
            close(ctx, shown);
            Ok(())
        }
        "toggle" | "open" => {
            let page = settings.page(command.args.str("page").unwrap_or("home"));
            open(ctx, settings, shown, &page, false);
            Ok(())
        }
        "edit" => {
            let page = settings.page(command.args.str("page").unwrap_or("home"));
            if page == "home" || page.starts_with(BOARD) {
                open(ctx, settings, shown, &page, true);
                Ok(())
            } else {
                Err(format!("{page:?} isn't a page of yours"))
            }
        }
        "close" => {
            close(ctx, shown);
            Ok(())
        }
        "arrange" => {
            settings.order = cards(command.args.str("order").unwrap_or_default());
            settings.hidden = cards(command.args.str("hidden").unwrap_or_default());
            let changed = vec![
                ("order".to_owned(), json!(settings.order)),
                ("hidden".to_owned(), json!(settings.hidden)),
            ];
            keep(ctx, settings, changed);
            Ok(())
        }
        "arrange-pages" => {
            settings.pages = cards(command.args.str("pages").unwrap_or_default());
            keep(
                ctx,
                settings,
                vec![("pages".to_owned(), json!(settings.pages))],
            );
            Ok(())
        }
        "save-page" => {
            let board = Board {
                icon: command.args.str("icon").unwrap_or_default().to_owned(),
                cards: cards(command.args.str("cards").unwrap_or_default()),
            };
            settings
                .save_board(
                    command.args.str("name").unwrap_or_default(),
                    board,
                    command.args.str("was").filter(|was| !was.is_empty()),
                )
                .map(|changed| keep(ctx, settings, changed))
        }
        "delete-page" => settings
            .delete_board(command.args.str("name").unwrap_or_default())
            .map(|changed| keep(ctx, settings, changed)),
        other => Err(format!("control-center has no action {other}")),
    };
    command.reply(result);
}

/// Shows the control center on `page`, which is being arranged when
/// `editing`.
fn open(
    ctx: &ModuleCtx,
    settings: &Settings,
    shown: &mut Option<ActivityId>,
    page: &str,
    editing: bool,
) {
    ctx.close_other_panels();

    let spec = ActivitySpec::new("ControlCenter")
        .key("control-center")
        .priority(Priority::URGENT)
        .uninterruptible()
        .modal()
        .payload(json!({
            // Only the island on this monitor takes the keyboard.
            "output": ctx.compositor().state().focused_output,
            "page": page,
            "editing": editing,
            "width": settings.width,
            "height": settings.height,
        }));
    *shown = Some(ctx.present(spec));
}

fn close(ctx: &ModuleCtx, shown: &mut Option<ActivityId>) {
    if let Some(id) = shown.take() {
        ctx.withdraw(id);
    }
}

#[cfg(test)]
mod settings_example {
    #[test]
    fn shows_the_defaults() {
        mochi_core::examples::check_module::<super::Settings>(
            "control-center",
            include_str!("../settings.toml"),
        );
    }

    #[test]
    fn sizes_stay_in_range() {
        let table = |text: &str| mochi_core::toml::from_str(text).unwrap();
        assert!(super::Settings::load(&table("height = 600")).is_ok());
        assert!(super::Settings::load(&table("height = 100")).is_err());
        assert!(super::Settings::load(&table("width = 5000")).is_err());
    }

    #[test]
    fn arrangements_are_lists_of_cards() {
        assert_eq!(
            super::cards(" network/status, clock/clock,,"),
            ["network/status", "clock/clock"]
        );
        assert!(super::cards("").is_empty());
    }

    fn board(cards: &[&str]) -> super::Board {
        super::Board {
            icon: "work".to_owned(),
            cards: cards.iter().map(|card| (*card).to_owned()).collect(),
        }
    }

    #[test]
    fn a_page_of_your_own_is_kept_renamed_and_deleted() {
        let mut settings = super::Settings {
            pages: vec!["network/page".to_owned()],
            ..super::Settings::default()
        };
        let written = |changed: Vec<(String, serde_json::Value)>| {
            changed.into_iter().map(|(key, _)| key).collect::<Vec<_>>()
        };
        let changed = settings
            .save_board("Games", board(&["audio/volume"]), None)
            .unwrap();
        assert_eq!(written(changed), ["boards.Games", "pages"]);
        assert_eq!(settings.pages, ["board/Games", "network/page"]);
        assert_eq!(settings.page("home"), "home");
        assert_eq!(settings.page("games"), "board/Games");
        assert_eq!(settings.page("board/Games"), "board/Games");
        assert_eq!(settings.page("audio/mixer"), "audio/mixer");
        assert_eq!(super::state(&settings)["boards"][0]["name"], "Games");

        // Taken out of the navbar, it stays out when its cards change.
        settings.pages.remove(0);
        let changed = settings
            .save_board("Games", board(&["clock/clock"]), Some("Games"))
            .unwrap();
        assert_eq!(written(changed), ["boards.Games"]);

        settings.pages.insert(0, "board/Games".to_owned());
        let changed = settings
            .save_board("Late night", board(&["clock/clock"]), Some("Games"))
            .unwrap();
        assert_eq!(
            written(changed),
            ["boards.Games", "boards.Late night", "pages"]
        );
        assert_eq!(settings.pages, ["board/Late night", "network/page"]);

        settings
            .save_board("Work", board(&["clock/clock"]), None)
            .unwrap();
        assert!(
            settings
                .save_board("Work", board(&["clock/clock"]), Some("Late night"))
                .is_err()
        );
        assert!(settings.save_board("Empty", board(&[]), None).is_err());
        settings.delete_board("Late night").unwrap();
        assert_eq!(settings.pages, ["board/Work", "network/page"]);
        assert!(settings.delete_board("Late night").is_err());
    }

    #[test]
    fn a_page_needs_a_name_the_settings_can_keep() {
        for name in ["Games", "Late night", "Été"] {
            assert!(super::check_name(name).is_ok(), "{name}");
        }
        for name in ["", " ", "a.b", "a/b", "a,b", " a", "\"a", &"a".repeat(25)] {
            assert!(super::check_name(name).is_err(), "{name}");
        }
        let table = mochi_core::toml::from_str("[boards.\"a.b\"]\ncards = [\"clock/clock\"]");
        assert!(super::Settings::load(&table.unwrap()).is_err());
    }

    #[test]
    fn a_page_without_cards_is_gone() {
        let table = mochi_core::toml::from_str("[boards.Games]\ncards = []").unwrap();
        let settings = super::Settings::load(&table).unwrap();
        assert_eq!(super::state(&settings)["boards"], serde_json::json!([]));
    }
}
