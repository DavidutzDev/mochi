//! Now playing, from any player that speaks MPRIS: Spotify, browsers, mpv
//! with mpv-mpris, VLC and most others.
//!
//! A new track takes the island: the expanded view with the cover, progress
//! and controls for a few seconds, then the compact view for a few more.
//! After that the island goes back to whatever it showed, and the music
//! stays as a bubble next to it. Clicking the bubble opens the player on the
//! island again. A pause dims the bubble, which leaves after a while.
//!
//! With several players, arrows next to the player's name switch between
//! them. The one picked stays shown until it stops, even when another starts
//! a new track.
//!
//! Players that report a volume of their own, like Spotify, get a slider for
//! it, apart from the app's volume in the mixer.
//!
//! Settings in `config.toml`, all optional:
//!
//! ```toml
//! [module.media]
//! expand_ms = 4000   # how long a new track shows the expanded view
//! island_ms = 3000   # then how long the compact view stays before the bubble
//! paused_ms = 3000   # how long a paused player's bubble stays
//! ignore = []        # players never shown, like ["firefox"]
//! wavy = true        # the progress line waves while a track plays
//! line_color = "foreground"  # or "accent"
//! card_seeks = false # the now playing card's line seeks too
//!
//! [bubbles.media]    # where the bubble goes; center-left by default
//! area = "left"
//! wide = true        # the title next to the cover, instead of the cover alone
//! ```

mod mpris;
mod notice;
mod tour;

use std::time::{Duration, Instant};

use mochi_core::{
    ActionSpec, ActivityId, ActivitySpec, Area, ArgSpec, Assets, BoxFuture, BubbleHome, BubbleId,
    BubbleSpec, ContributionSpec, Module, ModuleCommand, ModuleCtx, ModuleError, ModuleEvent,
    Priority,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::mpsc;
use zbus::Connection;

use crate::mpris::{Control, Status};
use crate::notice::{Notice, Tracker};

/// The views mochi-ui draws for this module.
pub const VIEWS: &[&str] = &[
    "Artwork",
    "Bubble",
    "BubbleWide",
    "Card",
    "Compact",
    "Cover",
    "Expanded",
];

/// One activity and one bubble, each replaced in place as playback changes.
const KEY: &str = "media";

#[derive(Debug, Default)]
pub struct Media;

#[derive(Debug, Deserialize, PartialEq, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
struct Settings {
    expand_ms: u64,
    island_ms: u64,
    paused_ms: u64,
    #[schemars(extend("x-source" = "player"))]
    ignore: Vec<String>,
    /// The progress line waves while a track plays. Off keeps it flat; the
    /// theme's `motion.waves` off keeps every wave flat, whatever this says.
    wavy: bool,
    /// The progress line's color.
    line_color: LineColor,
    /// The now playing card's line seeks on a click or a drag, in the
    /// control center and on the desktop, as the island's player does.
    card_seeks: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            expand_ms: 4000,
            island_ms: 3000,
            paused_ms: 3000,
            ignore: Vec::new(),
            wavy: true,
            line_color: LineColor::Foreground,
            card_seeks: false,
        }
    }
}

impl Settings {
    /// How the views draw the progress line, which they read from the
    /// payload's `line`.
    fn line(&self) -> Value {
        json!({
            "wavy": self.wavy,
            "color": self.line_color,
            "card_seeks": self.card_seeks,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
enum LineColor {
    /// The text's color.
    Foreground,
    /// The theme's accent.
    Accent,
}

/// The tracker's payload, with how the settings draw the progress line.
fn payload(settings: &Settings, tracker: &Tracker) -> Value {
    let mut payload = tracker.payload();
    if let Some(fields) = payload.as_object_mut() {
        fields.insert("line".to_owned(), settings.line());
    }
    payload
}

/// Where its bubbles go unless the user moves them.
const BUBBLES: BubbleHome = BubbleHome::new(Area::CenterLeft).wide();

impl Module for Media {
    fn id(&self) -> &'static str {
        "media"
    }

    fn bubbles(&self) -> Option<BubbleHome> {
        Some(BUBBLES)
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

    fn settings_schema(&self) -> Option<Value> {
        Some(mochi_core::options::schema_of::<Settings>())
    }

    fn check_settings(&self, table: &mochi_core::toml::Table) -> Result<(), String> {
        mochi_core::settings::<Settings>(table)
            .map(drop)
            .map_err(|error| error.to_string())
    }

    fn contributions(&self) -> Vec<ContributionSpec> {
        let mut offers = vec![
            ContributionSpec::new(
                "control-center",
                "card",
                "now-playing",
                "Card",
                "Now playing",
            )
            .icon("music")
            .order(10)
            .options(json!({ "span": 2, "rows": 2 })),
            // The same card on the desktop; it steps aside when nothing plays.
            ContributionSpec::new("widgets", "widget", "now-playing", "Card", "Now playing")
                .icon("music")
                .options(json!({
                    "size": [24, 8],
                    "min": [18, 7],
                    "max": [40, 9],
                    // The card first: widgets placed before there were
                    // looks have it.
                    "variants": [
                        {
                            "id": "card",
                            "title": "Card",
                            "description": "The cover beside the track, with its controls",
                        },
                        {
                            "id": "artwork",
                            "title": "Artwork",
                            "description": "The cover big, the track and controls under it",
                            "view": "Artwork",
                            "size": [14, 23],
                            "min": [11, 19],
                            "max": [24, 36],
                        },
                        {
                            "id": "cover",
                            "title": "Cover",
                            "description": "Only the cover, with a button to play or pause",
                            "view": "Cover",
                            "size": [10, 10],
                            "min": [6, 6],
                            "max": [24, 24],
                            "frame": false,
                        },
                    ],
                })),
        ];
        offers.extend(tour::steps());
        offers
    }

    fn actions(&self) -> Vec<ActionSpec> {
        vec![
            ActionSpec::new("play-pause", "Toggle playback of the shown player"),
            ActionSpec::new("play", "Start playback of the shown player"),
            ActionSpec::new("pause", "Pause the shown player"),
            ActionSpec::new("next", "Skip to the next track"),
            ActionSpec::new("previous", "Go back to the previous track"),
            ActionSpec::new("seek", "Jump to a position in the current track").arg(ArgSpec::float(
                "position",
                "Seconds from the start of the track",
            )),
            ActionSpec::new("volume", "Set the shown player's own volume").arg(ArgSpec::string(
                "level",
                "A percent like 40, or +5 and -5 to move it",
            )),
            ActionSpec::new("next-player", "Show the next player, until it stops"),
            ActionSpec::new(
                "previous-player",
                "Show the previous player, until it stops",
            ),
            ActionSpec::new("player", "Show a player, until it stops").arg(
                ArgSpec::string("name", "The player's name, like spotify or firefox")
                    .source("player"),
            ),
        ]
    }

    fn run(self: Box<Self>, mut ctx: ModuleCtx) -> BoxFuture<'static, Result<(), ModuleError>> {
        Box::pin(async move {
            let settings: Settings = ctx.settings()?;
            let connection = Connection::session().await?;

            let (sender, mut updates) = mpsc::unbounded_channel();
            tokio::spawn(mpris::watch(connection.clone(), sender));

            let mut tracker = Tracker::new(&settings.ignore);
            let mut screen = Screen::default();
            loop {
                tokio::select! {
                    event = ctx.next_event() => match event {
                        None => return Ok(()),
                        Some(ModuleEvent::Command(command)) => {
                            let switch = match command.action.as_str() {
                                "next-player" => Some(tracker.step(1)),
                                "previous-player" => Some(tracker.step(-1)),
                                "player" => Some(tracker.pick(command.args.str("name").unwrap_or_default())),
                                _ => None,
                            };
                            match switch {
                                Some(Ok(notice)) => {
                                    command.reply(Ok(()));
                                    if let Some(notice) = notice {
                                        ctx.publish_state(payload(&settings, &tracker));
                                        screen.apply(&ctx, &settings, notice, &tracker);
                                    }
                                }
                                Some(Err(error)) => command.reply(Err(error)),
                                None => control(&connection, &tracker, command),
                            }
                        }
                        Some(ModuleEvent::Ended { activity, .. }) => {
                            screen.ended(&ctx, &settings, activity, &tracker);
                        }
                        Some(ModuleEvent::BubbleClicked(_)) => {
                            if tracker.chosen().is_some() {
                                screen.open(&ctx, &settings, &tracker);
                            }
                        }
                        Some(_) => {}
                    },
                    Some(update) = updates.recv() => {
                        let notice = tracker.apply(update);
                        // For views outside the island, like the control
                        // center's card.
                        ctx.publish_state(payload(&settings, &tracker));
                        let Some(notice) = notice else { continue };
                        tracing::debug!(?notice, "media");
                        screen.apply(&ctx, &settings, notice, &tracker);
                    }
                    () = sleep_until(screen.bubble_ends) => screen.hide_bubble(&ctx),
                }
            }
        })
    }
}

/// What the module has on screen: the player on the island after a track
/// change or a click, and the bubble the rest of the time, never both.
#[derive(Debug, Default)]
struct Screen {
    activity: Option<ActivityId>,
    bubble: Option<BubbleId>,
    /// When a paused player's bubble leaves.
    bubble_ends: Option<Instant>,
}

impl Screen {
    fn apply(&mut self, ctx: &ModuleCtx, settings: &Settings, notice: Notice, tracker: &Tracker) {
        if notice == Notice::Hide || tracker.chosen().is_none() {
            if let Some(id) = self.activity.take() {
                ctx.withdraw(id);
            }
            self.hide_bubble(ctx);
            return;
        };
        match (notice, self.activity, self.bubble) {
            (Notice::Track, ..) => self.open(ctx, settings, tracker),
            (_, Some(activity), _) => ctx.update(activity, payload(settings, tracker)),
            (Notice::Refresh, None, Some(bubble)) => {
                ctx.update_bubble(bubble, payload(settings, tracker));
            }
            (Notice::Refresh, None, None) => {}
            // Playing, paused or switched: the bubble shows it, and a paused
            // one starts its countdown.
            _ => self.show_bubble(ctx, settings, tracker),
        }
    }

    /// Puts the player on the island, opening on the expanded view.
    fn open(&mut self, ctx: &ModuleCtx, settings: &Settings, tracker: &Tracker) {
        self.hide_bubble(ctx);
        let spec = ActivitySpec::new("Compact")
            .expanded("Expanded")
            .key(KEY)
            .priority(Priority::LOW)
            .expand_for(Duration::from_millis(settings.expand_ms))
            .timeout(Duration::from_millis(settings.island_ms))
            .payload(payload(settings, tracker));
        self.activity = Some(ctx.present(spec));
    }

    /// The island is done with the player: the bubble takes over.
    fn ended(
        &mut self,
        ctx: &ModuleCtx,
        settings: &Settings,
        activity: ActivityId,
        tracker: &Tracker,
    ) {
        if self.activity != Some(activity) {
            return;
        }
        self.activity = None;
        self.show_bubble(ctx, settings, tracker);
    }

    fn show_bubble(&mut self, ctx: &ModuleCtx, settings: &Settings, tracker: &Tracker) {
        let Some((_, player)) = tracker.chosen() else {
            return;
        };
        let spec = BubbleSpec::new("Bubble")
            .wide("BubbleWide")
            .key(KEY)
            .at(&BUBBLES)
            .payload(payload(settings, tracker));
        self.bubble = Some(ctx.show_bubble(spec));
        self.bubble_ends = (player.status != Status::Playing)
            .then(|| Instant::now() + Duration::from_millis(settings.paused_ms));
    }

    fn hide_bubble(&mut self, ctx: &ModuleCtx) {
        if let Some(id) = self.bubble.take() {
            ctx.hide_bubble(id);
        }
        self.bubble_ends = None;
    }
}

/// Waits until `deadline`, or forever without one.
async fn sleep_until(deadline: Option<Instant>) {
    match deadline {
        Some(deadline) => tokio::time::sleep_until(deadline.into()).await,
        None => std::future::pending().await,
    }
}

/// Runs a command on the shown player. The reply comes once the player
/// answered, without holding up the module.
fn control(connection: &Connection, tracker: &Tracker, command: ModuleCommand) {
    let Some((bus, player)) = tracker.chosen() else {
        command.reply(Err("no media player is playing anything".into()));
        return;
    };
    let action = command.action.clone();
    let control = match action.as_str() {
        "play-pause" => Control::PlayPause,
        "play" => Control::Play,
        "pause" => Control::Pause,
        "next" => Control::Next,
        "previous" => Control::Previous,
        "seek" => {
            let seconds = command.args.float("position").unwrap_or_default();
            let Ok(position) = Duration::try_from_secs_f64(seconds) else {
                command.reply(Err(format!("cannot seek to {seconds} seconds")));
                return;
            };
            if !player.can_seek {
                command.reply(Err(format!("{} cannot seek", player.identity)));
                return;
            }
            Control::SeekTo(position)
        }
        "volume" => {
            let Some(now) = notice::volume(player) else {
                command.reply(Err(format!("{} has no volume of its own", player.identity)));
                return;
            };
            if !player.can_control {
                command.reply(Err(format!("{} takes no commands", player.identity)));
                return;
            }
            match level(command.args.str("level").unwrap_or_default(), now) {
                Ok(level) => Control::Volume(f64::from(level) / 100.0),
                Err(error) => {
                    command.reply(Err(error));
                    return;
                }
            }
        }
        other => {
            command.reply(Err(format!("unknown action {other}")));
            return;
        }
    };

    let connection = connection.clone();
    let bus = bus.to_owned();
    let player = player.clone();
    tokio::spawn(async move {
        let result = mpris::send(&connection, &bus, &player, control)
            .await
            .map_err(|error| format!("{}: {error}", player.identity));
        command.reply(result);
    });
}

/// Reads a volume as the audio module does: `40` sets it, `+5` and `-5` move
/// it from `now`. The result stays within 0 and 100, a player's full volume,
/// unless the player already went past it.
fn level(text: &str, now: u32) -> Result<u32, String> {
    let text = text.trim().trim_end_matches('%');
    let invalid = || format!("{text} is not a volume; give a percent like 40, +5 or -5");
    let value = if let Some(up) = text.strip_prefix('+') {
        now.saturating_add(up.parse().map_err(|_| invalid())?)
    } else if let Some(down) = text.strip_prefix('-') {
        now.saturating_sub(down.parse().map_err(|_| invalid())?)
    } else {
        text.parse().map_err(|_| invalid())?
    };
    Ok(value.min(now.max(100)))
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{Settings, Tracker, level, payload};

    #[test]
    fn the_line_follows_the_settings() {
        assert_eq!(
            Settings::default().line(),
            json!({ "wavy": true, "color": "foreground", "card_seeks": false })
        );
        let table =
            mochi_core::toml::from_str("wavy = false\nline_color = \"accent\"\ncard_seeks = true")
                .unwrap();
        let settings: Settings = mochi_core::settings(&table).unwrap();
        assert_eq!(
            settings.line(),
            json!({ "wavy": false, "color": "accent", "card_seeks": true })
        );
        // Nothing playing stays nothing, for the views to step aside.
        assert_eq!(payload(&settings, &Tracker::default()), Value::Null);
    }

    #[test]
    fn reads_volumes_and_steps() {
        assert_eq!(level("40", 10), Ok(40));
        assert_eq!(level("40%", 10), Ok(40));
        assert_eq!(level("+5", 98), Ok(100));
        assert_eq!(level("-5", 3), Ok(0));
        assert_eq!(level("150", 0), Ok(100));
        assert_eq!(level("-5", 120), Ok(115));
        assert!(level("loud", 0).is_err());
        assert!(level("+", 0).is_err());
    }
}

#[cfg(test)]
mod settings_example {
    #[test]
    fn shows_the_defaults() {
        mochi_core::examples::check_module::<super::Settings>(
            "media",
            include_str!("../settings.toml"),
        );
    }
}
