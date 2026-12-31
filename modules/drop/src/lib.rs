//! Drop: files dragged onto the island. While they hover, the island says
//! to drop them; once dropped, it names what came and offers what fits:
//! compress, extract, merge PDFs, convert images, copy the paths, open.
//! New files go next to the first dropped one, never over an old one. An
//! archive with a password has the panel ask for it.
//!
//! The island sends `hover on`, `hover off` and `files`; nothing else needs
//! to call it. `mochi ipc drop files` takes paths too, one a line.
//!
//! Settings in `config.toml`, all optional:
//!
//! ```toml
//! [module.drop]
//! actions = ["zip", "extract", "merge", "png", "jpg", "webp", "copy", "open"]
//! ```

mod actions;
mod archive;
mod files;
mod tour;
mod work;

use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use mochi_core::{
    ActionSpec, ActivityId, ActivitySpec, Area, ArgSpec, Assets, BoxFuture, BubbleHome, BubbleId,
    BubbleSpec, ContributionSpec, Module, ModuleCommand, ModuleCtx, ModuleError, ModuleEvent,
    Priority,
};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::files::Dropped;
use crate::work::{Ended, Stop, Work};

/// The views mochi-ui draws for this module.
pub const VIEWS: &[&str] = &["Actions", "Hint", "Notice", "Progress"];

/// The hint goes on its own if the drag never says it left.
const HINT_TIMEOUT: Duration = Duration::from_secs(10);
/// How long the panel stays after an action is done.
const DONE_TIMEOUT: Duration = Duration::from_secs(4);
/// How long the panel still asks for a password once it's given: a wrong one
/// fails sooner, and the actions don't flash in between.
const TRY: Duration = Duration::from_millis(300);

#[derive(Debug, Default)]
pub struct DropModule;

#[derive(Debug, Deserialize, PartialEq, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
struct Settings {
    /// The video encoder conversions start with; "" lets ffmpeg pick. The
    /// panel lists the ones ffmpeg has.
    #[schemars(extend("enum" = ["", "libx264", "libx265", "libsvtav1", "libaom-av1", "libvpx-vp9", "libvpx", "h264_nvenc", "hevc_nvenc", "av1_nvenc", "h264_amf"]))]
    video_encoder: String,
    /// The actions to offer, when they fit: zip, extract, merge, convert,
    /// copy and open.
    #[schemars(extend("items" = { "type": "string", "enum": ["zip", "extract", "merge", "convert", "copy", "open"] }))]
    actions: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            video_encoder: String::new(),
            actions: actions::IDS.iter().map(|id| (*id).to_owned()).collect(),
        }
    }
}

/// Earlier names for the conversions, which `convert` replaced.
const OLD_CONVERSIONS: [&str; 3] = ["png", "jpg", "webp"];

impl Settings {
    fn load(table: &mochi_core::toml::Table) -> Result<Self, String> {
        let mut settings: Self = mochi_core::settings(table).map_err(|error| error.to_string())?;
        if let Some(unknown) = settings.actions.iter().find(|id| {
            !actions::IDS.contains(&id.as_str()) && !OLD_CONVERSIONS.contains(&id.as_str())
        }) {
            return Err(format!(
                "actions has {unknown}; the actions are {}",
                actions::IDS.join(", ")
            ));
        }
        // The old names still turn the conversions on.
        if settings
            .actions
            .iter()
            .any(|id| OLD_CONVERSIONS.contains(&id.as_str()))
        {
            settings
                .actions
                .retain(|id| !OLD_CONVERSIONS.contains(&id.as_str()));
            if !settings.actions.iter().any(|id| id == "convert") {
                settings.actions.push("convert".to_owned());
            }
        }
        Ok(settings)
    }
}

/// Where its bubbles go unless the user moves them.
const BUBBLES: BubbleHome = BubbleHome::new(Area::CenterRight).order(-7);

impl Module for DropModule {
    fn id(&self) -> &'static str {
        "drop"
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
        Settings::load(table).map(drop)
    }

    fn needs(&self, table: &mochi_core::toml::Table) -> Vec<mochi_core::Need> {
        let settings = Settings::load(table).unwrap_or_default();
        let wants = |id: &str| settings.actions.iter().any(|action| action == id);
        let mut needs = Vec::new();
        for (id, program, purpose) in [
            ("merge", "pdfunite", "Merging dropped PDFs"),
            ("convert", "ffmpeg", "Converting dropped videos and sound"),
            (
                "convert",
                "soffice",
                "Converting dropped documents, with LibreOffice",
            ),
            ("convert", "pandoc", "Converting dropped Markdown and HTML"),
            ("convert", "vtracer", "Converting dropped images to SVG"),
            (
                "convert",
                "magick",
                "Converting dropped HEIC and AVIF images, and images to PDF",
            ),
            ("copy", "wl-copy", "Copying dropped files' paths"),
            ("open", "xdg-open", "Opening dropped files"),
        ] {
            if wants(id) {
                needs.push(mochi_core::Need::new(program, purpose));
            }
        }
        needs
    }

    fn contributions(&self) -> Vec<ContributionSpec> {
        tour::steps()
    }

    fn actions(&self) -> Vec<ActionSpec> {
        vec![
            ActionSpec::new("files", "Offer what to do with these files").arg(ArgSpec::string(
                "files",
                "file:// URIs or paths, one a line",
            )),
            ActionSpec::new("hover", "Say to drop, or stop; the island sends this").arg(
                ArgSpec::choice(
                    "state",
                    "on while files hover over the island",
                    ["on", "off"],
                ),
            ),
            ActionSpec::new("run", "Do an action to the dropped files").arg(ArgSpec::string(
                "action",
                "zip, extract, merge, copy, open, or to- and a format, like to-png",
            )),
            ActionSpec::new("stop", "Stop the action running, and remove what it made"),
            ActionSpec::new(
                "password",
                "Try again with the password of the archive the panel asks about",
            )
            .arg(ArgSpec::string("password", "Its password").rest()),
            ActionSpec::new("encoder", "Pick the video encoder for conversions").arg(
                ArgSpec::string(
                    "encoder",
                    "Like libx264 or h264_nvenc, or auto for ffmpeg's pick",
                ),
            ),
            ActionSpec::new("show", "Show where the result went"),
            ActionSpec::new("close", "Close the panel"),
        ]
    }

    fn run(self: Box<Self>, mut ctx: ModuleCtx) -> BoxFuture<'static, Result<(), ModuleError>> {
        Box::pin(async move {
            // check_settings refused unknown actions; load renames the old.
            let table: mochi_core::toml::Table = ctx.settings()?;
            let settings = Settings::load(&table).unwrap_or_default();
            let (finished, mut results) = mpsc::unbounded_channel();
            let (progress, mut progressed) = mpsc::unbounded_channel();
            let mut state = State {
                enabled: settings.actions,
                hint: None,
                panel: None,
                files: Vec::new(),
                running: None,
                asking: None,
                runs: 0,
                message: None,
                failed: false,
                result: None,
                finished,
                closing: None,
                trying: None,
                progress,
                bubble: None,
                working: Value::Null,
                encoder: settings.video_encoder.clone(),
                encoders: None,
            };
            loop {
                tokio::select! {
                    event = ctx.next_event() => match event {
                        None => return Ok(()),
                        Some(ModuleEvent::Command(command)) => state.command(&ctx, command),
                        Some(ModuleEvent::Ended { activity, .. }) => {
                            if state.hint == Some(activity) {
                                state.hint = None;
                            }
                            if state.panel == Some(activity) {
                                state.panel = None;
                                state.closing = None;
                                state.asking = None;
                            }
                        }
                        // The progress bubble opens the panel again.
                        Some(ModuleEvent::BubbleClicked(bubble)) if state.bubble == Some(bubble) => {
                            state.open(&ctx);
                        }
                        Some(_) => {}
                    },
                    Some((id, work, ended)) = results.recv() => state.finish(&ctx, id, work, ended),
                    Some((id, fraction)) = progressed.recv() => state.progressed(&ctx, id, fraction),
                    _ = sleep_until(state.closing), if state.closing.is_some() => {
                        state.closing = None;
                        state.close(&ctx);
                    }
                    _ = sleep_until(state.trying), if state.trying.is_some() => state.show_running(&ctx),
                }
            }
        })
    }
}

async fn sleep_until(deadline: Option<tokio::time::Instant>) {
    match deadline {
        Some(deadline) => tokio::time::sleep_until(deadline).await,
        None => std::future::pending().await,
    }
}

/// The action running now. Dropping it stops the action, so one never
/// outlives the module.
#[derive(Debug)]
struct Running {
    /// Which run it is: what a stopped one still sends isn't the next one's.
    id: u64,
    action: String,
    stop: Arc<Stop>,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop.ask();
    }
}

/// An action waiting for an archive's password.
#[derive(Debug)]
struct Asking {
    work: Work,
    archive: String,
    /// The last one given didn't open it.
    wrong: bool,
}

#[derive(Debug)]
struct State {
    enabled: Vec<String>,
    hint: Option<ActivityId>,
    panel: Option<ActivityId>,
    files: Vec<Dropped>,
    running: Option<Running>,
    asking: Option<Asking>,
    /// How many ran so far, for their ids.
    runs: u64,
    /// What the last action did, or why it failed.
    message: Option<String>,
    failed: bool,
    result: Option<PathBuf>,
    finished: mpsc::UnboundedSender<(u64, Work, Ended)>,
    /// When the panel closes, after an action is done.
    closing: Option<tokio::time::Instant>,
    /// When a password given isn't wrong, and what goes on with it shows.
    trying: Option<tokio::time::Instant>,
    /// How far a run is, from 0 to 1.
    progress: mpsc::UnboundedSender<(u64, f64)>,
    /// The bubble while an action runs, and what it shows.
    bubble: Option<BubbleId>,
    working: Value,
    /// The video encoder picked, "" for ffmpeg's own, and the ones ffmpeg
    /// has, asked once.
    encoder: String,
    encoders: Option<Vec<&'static actions::Encoder>>,
}

impl State {
    fn command(&mut self, ctx: &ModuleCtx, command: ModuleCommand) {
        let result = match command.action.as_str() {
            "hover" => {
                if command.args.str("state") == Some("on") {
                    if self.hint.is_none() {
                        let spec = ActivitySpec::new("Hint")
                            .key("hint")
                            .priority(Priority::URGENT)
                            .timeout(HINT_TIMEOUT);
                        self.hint = Some(ctx.present(spec));
                    }
                } else if let Some(hint) = self.hint.take() {
                    ctx.withdraw(hint);
                }
                Ok(())
            }
            "files" => {
                if let Some(hint) = self.hint.take() {
                    ctx.withdraw(hint);
                }
                let files = files::parse(command.args.str("files").unwrap_or_default());
                if files.is_empty() {
                    Err("none of those are files here".to_owned())
                } else {
                    self.files = files;
                    // The encoders, once, when videos first come.
                    if self.encoders.is_none()
                        && self
                            .files
                            .iter()
                            .any(|file| file.kind == files::Kind::Video)
                    {
                        self.encoders = Some(ffmpeg_encoders());
                    }
                    self.message = None;
                    self.failed = false;
                    self.result = None;
                    self.closing = None;
                    self.asking = None;
                    self.open(ctx);
                    Ok(())
                }
            }
            "run" => self.start(ctx, command.args.str("action").unwrap_or_default()),
            "show" => match &self.result {
                Some(result) => {
                    let folder = if result.is_dir() {
                        result.clone()
                    } else {
                        result.parent().map(PathBuf::from).unwrap_or_default()
                    };
                    let argv = ["xdg-open".to_owned(), folder.display().to_string()];
                    mochi_core::process::spawn_detached(
                        &mochi_core::process::in_app_scope(&argv),
                        None,
                    )
                }
                None => Err("nothing to show yet".to_owned()),
            },
            "close" => {
                self.close(ctx);
                Ok(())
            }
            "stop" => self.stop(ctx),
            "password" => self.answer(command.args.str("password").unwrap_or_default()),
            "encoder" => {
                let asked = command.args.str("encoder").unwrap_or_default();
                if asked == "auto" || asked.is_empty() {
                    self.encoder.clear();
                    self.update(ctx);
                    Ok(())
                } else if actions::ENCODERS.iter().any(|encoder| encoder.id == asked) {
                    self.encoder = asked.to_owned();
                    self.update(ctx);
                    Ok(())
                } else {
                    Err(format!("no encoder {asked}"))
                }
            }
            other => Err(format!("drop has no action {other}")),
        };
        command.reply(result);
    }

    fn start(&mut self, ctx: &ModuleCtx, action: &str) -> Result<(), String> {
        if self.running.is_some() {
            return Err("an action is still running".into());
        }
        let setting = if action.starts_with("to-") {
            "convert"
        } else {
            action
        };
        if !self.enabled.iter().any(|id| id == setting) {
            return Err(format!("{setting} is off in the settings"));
        }
        let mut plan = actions::plan(action, &self.files, &mochi_core::process::installed)?;
        if !self.encoder.is_empty() {
            actions::use_encoder(&mut plan, &self.encoder);
        }
        self.asking = None;
        self.begin(Work::new(action, plan));
        self.show_running(ctx);
        Ok(())
    }

    /// Runs `work` from where it is.
    fn begin(&mut self, mut work: Work) {
        self.runs += 1;
        let (id, stop) = (self.runs, Arc::new(Stop::default()));
        let action = work.action.clone();
        self.running = Some(Running {
            id,
            action: action.clone(),
            stop: Arc::clone(&stop),
        });
        self.message = None;
        self.failed = false;
        self.closing = None;
        let label = actions::offered(&self.files, &self.enabled, &mochi_core::process::installed)
            .into_iter()
            .find(|offered| offered.id == action)
            .map(|offered| offered.label)
            .unwrap_or_else(|| action.clone());
        self.working = json!({
            "icon": actions::icon(&action, &self.files),
            "doing": if action.starts_with("to-") { format!("Converting to {label}") } else { label },
            "files": files::summary(&self.files),
            "progress": 0.0,
        });
        let finished = self.finished.clone();
        let progress = self.progress.clone();
        tokio::spawn(async move {
            let ended = work
                .go(&stop, move |fraction| {
                    let _ = progress.send((id, fraction));
                })
                .await;
            let _ = finished.send((id, work, ended));
        });
    }

    /// Shows that an action runs, in the panel and in a bubble that follows
    /// it, so the panel can close meanwhile.
    fn show_running(&mut self, ctx: &ModuleCtx) {
        self.trying = None;
        self.update(ctx);
        self.bubble = Some(ctx.show_bubble(self.bubble_spec()));
    }

    /// Stops the running action, which then removes what it made; or gives
    /// up on an archive whose password isn't known, and keeps the ones
    /// before it.
    fn stop(&mut self, ctx: &ModuleCtx) -> Result<(), String> {
        if let Some(asking) = self.asking.take() {
            self.message = asking.work.so_far();
            self.failed = false;
            self.result = asking.work.kept().pop();
            self.update(ctx);
            return Ok(());
        }
        let running = self.running.take().ok_or("nothing is running")?;
        running.stop.ask();
        self.trying = None;
        if let Some(bubble) = self.bubble.take() {
            ctx.hide_bubble(bubble);
        }
        tracing::info!(action = running.action, "stopped");
        self.message = Some("Stopped".to_owned());
        self.failed = false;
        self.result = None;
        self.update(ctx);
        Ok(())
    }

    /// Goes on with the password of the archive asked about.
    fn answer(&mut self, password: &str) -> Result<(), String> {
        if password.is_empty() {
            return Err("type the archive's password".to_owned());
        }
        let mut asking = self
            .asking
            .take()
            .ok_or("no archive asked for a password")?;
        asking.work.unlock(password);
        self.begin(asking.work);
        self.trying = Some(tokio::time::Instant::now() + TRY);
        Ok(())
    }

    fn bubble_spec(&self) -> BubbleSpec {
        BubbleSpec::new("Progress")
            .key("progress")
            .at(&BUBBLES)
            .payload(self.working.clone())
    }

    /// The running action moved on.
    fn progressed(&mut self, ctx: &ModuleCtx, id: u64, fraction: f64) {
        if self.running.as_ref().is_none_or(|run| run.id != id) {
            return;
        }
        self.working["progress"] = json!(fraction.clamp(0.0, 1.0));
        if let Some(bubble) = self.bubble {
            ctx.update_bubble(bubble, self.working.clone());
        }
    }

    fn finish(&mut self, ctx: &ModuleCtx, id: u64, work: Work, ended: Ended) {
        if self.running.as_ref().is_none_or(|run| run.id != id) {
            // Stopped as it was done: it goes all the same.
            tokio::spawn(work.undo());
            return;
        }
        self.running = None;
        self.trying = None;
        if let Some(bubble) = self.bubble.take() {
            ctx.hide_bubble(bubble);
        }
        let action = work.action.clone();
        let outcome = match ended {
            Ended::Done => Ok(work.plan),
            Ended::Failed(error) => Err(error),
            // Stopping made it no longer the current one.
            Ended::Stopped => return self.update(ctx),
            Ended::Locked => {
                let archive = work.archive().map(actions::name).unwrap_or_default();
                let wrong = work.answered();
                tracing::info!(action, wrong, "an archive has a password");
                self.asking = Some(Asking {
                    work,
                    archive,
                    wrong,
                });
                // To ask, even closed meanwhile.
                self.open(ctx);
                return;
            }
        };
        // Closed meanwhile: say how it went on the island.
        if self.panel.is_none() {
            let (icon, text) = match &outcome {
                Ok(plan) => ("check_circle", plan.done.clone()),
                Err(error) => ("error", error.clone()),
            };
            ctx.present(
                ActivitySpec::new("Notice")
                    .key("notice")
                    .priority(Priority::HIGH)
                    .timeout(DONE_TIMEOUT)
                    .payload(json!({ "icon": icon, "text": text, "failed": outcome.is_err() })),
            );
        }
        match outcome {
            Ok(plan) => {
                tracing::info!(action, done = %plan.done, "drop");
                self.message = Some(plan.done);
                self.failed = false;
                self.result = plan.result;
                self.closing = Some(tokio::time::Instant::now() + DONE_TIMEOUT);
            }
            Err(error) => {
                tracing::warn!(action, %error, "drop action failed");
                self.message = Some(error);
                self.failed = true;
            }
        }
        self.update(ctx);
    }

    fn payload(&self) -> Value {
        let offered = actions::offered(&self.files, &self.enabled, &mochi_core::process::installed);
        json!({
            "summary": files::summary(&self.files),
            "count": self.files.len(),
            "actions": offered
                .iter()
                .map(|action| json!({
                    "id": action.id,
                    "label": action.label,
                    "icon": action.icon,
                    "convert": action.convert,
                }))
                .collect::<Vec<_>>(),
            "missing": actions::missing(&self.files, &self.enabled, &mochi_core::process::installed),
            // For videos: the encoders ffmpeg has, and the one picked.
            "encoders": if self.files.iter().any(|file| file.kind == files::Kind::Video) {
                self.encoders
                    .as_deref()
                    .unwrap_or_default()
                    .iter()
                    .map(|encoder| json!({ "id": encoder.id, "label": encoder.label }))
                    .collect::<Vec<_>>()
            } else {
                Vec::new()
            },
            "encoder": self.encoder,
            "running": self.running.as_ref().map(|running| &running.action),
            // An archive to ask the password of, before anything else.
            "password": self.asking.as_ref().map(|asking| json!({
                "archive": asking.archive,
                "wrong": asking.wrong,
                "converting": asking.work.action != "extract",
                "tries": self.runs,
            })),
            "message": self.message,
            "failed": self.failed,
            "result": self.result.is_some(),
        })
    }

    fn open(&mut self, ctx: &ModuleCtx) {
        if let Some(panel) = self.panel {
            ctx.update(panel, self.payload());
            return;
        }
        ctx.close_other_panels();
        let spec = ActivitySpec::new("Actions")
            .key("drop")
            .priority(Priority::URGENT)
            .uninterruptible()
            .modal()
            .payload(self.payload());
        self.panel = Some(ctx.present(spec));
    }

    fn update(&self, ctx: &ModuleCtx) {
        if let Some(panel) = self.panel {
            ctx.update(panel, self.payload());
        }
    }

    fn close(&mut self, ctx: &ModuleCtx) {
        // With the passwords given so far.
        self.asking = None;
        if let Some(panel) = self.panel.take() {
            ctx.withdraw(panel);
        }
    }
}

/// The video encoders this ffmpeg has, among the ones offered; none
/// without ffmpeg.
fn ffmpeg_encoders() -> Vec<&'static actions::Encoder> {
    let listing = std::process::Command::new("ffmpeg")
        .args(["-hide_banner", "-encoders"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
        .unwrap_or_default();
    // ffmpeg lists NVENC and AMF whatever the hardware: only the GPUs'
    // makers here count.
    let vendors: Vec<String> = std::fs::read_dir("/sys/class/drm")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|card| std::fs::read_to_string(card.path().join("device/vendor")).ok())
        .map(|vendor| vendor.trim().to_lowercase())
        .collect();
    let has = |vendor: &str| vendors.iter().any(|found| found == vendor);
    actions::encoders(&listing)
        .into_iter()
        .filter(|encoder| {
            if encoder.id.ends_with("_nvenc") {
                has("0x10de")
            } else if encoder.id.ends_with("_amf") {
                has("0x1002")
            } else {
                true
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_the_defaults() {
        mochi_core::examples::check_module::<Settings>("drop", include_str!("../settings.toml"));
    }

    #[test]
    fn actions_must_exist() {
        let table = |text: &str| mochi_core::toml::from_str(text).unwrap();
        assert!(Settings::load(&table("actions = [\"zip\", \"merge\"]")).is_ok());
        assert!(Settings::load(&table("actions = [\"shred\"]")).is_err());
        // The old names of the conversions still turn them on.
        let old = Settings::load(&table("actions = [\"zip\", \"png\", \"webp\"]")).unwrap();
        assert_eq!(old.actions, ["zip", "convert"]);
    }
}
