//! The settings panel: every option of the theme, the island, the bubbles,
//! each module and each plugin, changed live. The daemon keeps the changes
//! in `changes.toml` over `config.toml` and `theme.toml`; Copy gives them
//! as the `settings` and `theme` of home-manager's `programs.mochi`, or as
//! TOML, to keep them in the files.
//!
//! `mochi ipc settings open` opens it, at a section with
//! `mochi ipc settings open themes`. The launcher finds sections and
//! options by name. An option whose source is `file` has a Choose button,
//! whose `choose-file` opens the desktop's file chooser, see [`files`], and
//! sets the option to the file picked.

mod about;
mod bento;
pub mod files;
mod jobs;
mod tour;

use std::path::{Path, PathBuf};

use mochi_core::{
    ActionSpec, ActivityId, ActivitySpec, ArgSpec, Assets, BoxFuture, CallError, ContributionSpec,
    Module, ModuleCommand, ModuleCtx, ModuleError, ModuleEvent, Priority, SettingsOp,
};
use serde_json::{Value, json};

/// The views mochi-ui draws for this module.
pub const VIEWS: &[&str] = &["Panel"];

/// The most results the launcher lists.
const RESULTS: usize = 8;

#[derive(Debug, Default)]
pub struct Settings;

impl Module for Settings {
    fn id(&self) -> &'static str {
        "settings"
    }

    fn assets(&self) -> Assets {
        Assets::Names(VIEWS)
    }

    fn settings_page(&self) -> &'static str {
        include_str!("../panel.toml")
    }

    fn actions(&self) -> Vec<ActionSpec> {
        let path = || ArgSpec::string("path", "From the file, like theme.colors.accent");
        let source = || {
            ArgSpec::string(
                "source",
                "An id in the registry, a directory, or a repository",
            )
        };
        vec![
            ActionSpec::new("toggle", "Open the settings, or close them when open"),
            ActionSpec::new("open", "Open the settings").arg(
                ArgSpec::string(
                    "section",
                    "A section, like themes, island or a module's id, or an option's path",
                )
                .optional()
                .source("settings-section"),
            ),
            ActionSpec::new("close", "Close the settings"),
            ActionSpec::new("set", "Change an option").arg(path()).arg(
                ArgSpec::string("value", "Its new value as JSON, like 2000 or \"#30d158\"")
                    .rest(),
            ),
            ActionSpec::new("arrange", "Move, sort, show or hide modules' bubbles").arg(
                ArgSpec::string(
                    "placements",
                    "As JSON, like {\"media\": {\"area\": \"left\", \"order\": 0}}",
                )
                .rest(),
            ),
            ActionSpec::new(
                "reset",
                "Undo the change to an option, or to each option of a section, back to what the files say",
            )
            .arg(path()),
            ActionSpec::new(
                "discard",
                "Drop every change made here, back to what the files say",
            ),
            ActionSpec::new(
                "preview",
                "Try an option without keeping it; a reload forgets it",
            )
            .arg(path())
            .arg(ArgSpec::string("value", "Its value as JSON").rest()),
            ActionSpec::new(
                "try",
                "Try whole tables of settings without keeping them, like a bento's",
            )
            .arg(
                ArgSpec::string("changes", "JSON like {\"config\": {...}, \"theme\": {...}}")
                    .rest(),
            ),
            ActionSpec::new("keep", "Keep what's being tried, as changes"),
            ActionSpec::new("drop", "Stop trying, back to the changes"),
            ActionSpec::new("text", "Print a section as TOML").arg(path()),
            ActionSpec::new("edit", "Replace a section with TOML")
                .arg(path())
                .arg(ArgSpec::string("text", "The section's TOML").rest()),
            ActionSpec::new(
                "export",
                "Print every option that isn't at its default, for home-manager or the files",
            )
            .arg(ArgSpec::choice("format", "nix or toml", ["nix", "toml"]).optional()),
            ActionSpec::new("copy", "Copy what export prints")
                .arg(ArgSpec::choice("format", "nix or toml", ["nix", "toml"]).optional()),
            ActionSpec::new(
                "search",
                "List the sections and options a query names, as JSON lines; the launcher sends this",
            )
            .arg(ArgSpec::string("query", "What to look for").optional().rest()),
            ActionSpec::new("pick-result", "Open what the launcher listed")
                .arg(ArgSpec::string("id", "A section or an option's path")),
            ActionSpec::new(
                "bento-catalog",
                "Read Bento's registry and what it installed, for the Bento pages",
            )
            .arg(ArgSpec::choice("refresh", "Download the registry again", ["refresh"]).optional()),
            ActionSpec::new("bento-plan", "Say what installing something would do")
                .arg(source()),
            ActionSpec::new("bento-show", "Open the Bento page on something to install")
                .arg(source()),
            ActionSpec::new("bento-add", "Install a bento, a theme or a plugin")
                .arg(source())
                .arg(ArgSpec::string("at", "The commit its plan showed").optional()),
            ActionSpec::new("bento-remove", "Take out what Bento installed")
                .arg(ArgSpec::string("id", "Its id")),
            ActionSpec::new("bento-update", "Move what Bento installed to newer releases")
                .arg(ArgSpec::string("id", "Only this").optional()),
            ActionSpec::new("bento-try", "Try a theme or a bento's look").arg(source()),
            ActionSpec::new(
                "bento-use",
                "Switch to a bento, back to your own setup with mine, or put a theme on",
            )
            .arg(ArgSpec::string("name", "A bento's or a theme's id, or mine")),
            ActionSpec::new("bento-share", "Make a bento of this setup")
                .arg(ArgSpec::string("dir", "The directory to write"))
                .arg(
                    ArgSpec::string(
                        "what",
                        "theme for a theme, or the parts by comma: theme, shell, modules, settings, module:<id>, widgets, wallpaper",
                    )
                    .optional(),
                )
                .arg(ArgSpec::string("name", "What it's called").optional().rest()),
            ActionSpec::new("bento-parts", "Say what this setup has to share, for the Share page"),
            ActionSpec::new("bento-forget", "Close what the Bento pages show about a plan or a share"),
            ActionSpec::new(
                "bento-cancel",
                "Stop an install or an update, or take one that waits off the list",
            )
            .arg(ArgSpec::string("job", "Its number in the settings' state")),
            ActionSpec::new("bento-dismiss", "Close what the Bento pages say about one that ended")
                .arg(ArgSpec::string("job", "Its number in the settings' state")),
            ActionSpec::new(
                "bento-repository",
                "Open where a package in the registry has its code, in the browser",
            )
            .arg(ArgSpec::string("id", "Its id in the registry")),
            ActionSpec::new("about", "Read what the About page shows"),
            ActionSpec::new("about-copy", "Copy the About page as text, for a bug report"),
            ActionSpec::new("open-link", "Open one of Mochi's pages in the browser").arg(
                ArgSpec::string("page", "repository, documentation, issue or mochi-clock"),
            ),
            ActionSpec::new(
                "choose-file",
                "Pick an option's file with the desktop's file chooser, and set the option to it",
            )
            .arg(path()),
        ]
    }

    fn needs(&self, _settings: &mochi_core::toml::Table) -> Vec<mochi_core::Need> {
        vec![
            mochi_core::Need::new(
                "wl-copy",
                "Copy as Nix or TOML, while the clipboard module is off",
            ),
            mochi_core::Need::new("xdg-open", "The links on the About and Bento pages"),
            mochi_core::Need::new(
                "zenity",
                "Choose buttons for files where there's no desktop portal; or kdialog",
            ),
        ]
    }

    fn contributions(&self) -> Vec<ContributionSpec> {
        let mut offers = vec![
            ContributionSpec::new("launcher", "provider", "settings", "", "Settings").options(
                json!({
                    "search": "search",
                    "pick": "pick-result",
                }),
            ),
            // The panel and the sections modules add to their pages.
            ContributionSpec::preload("Panel").options(json!({ "offered": ["section"] })),
        ];
        offers.extend(tour::steps());
        offers
    }

    fn run(self: Box<Self>, mut ctx: ModuleCtx) -> BoxFuture<'static, Result<(), ModuleError>> {
        Box::pin(async move {
            let mut panel = Panel::default();
            match ctx.settings_op(SettingsOp::Snapshot).await {
                Ok(snapshot) => panel.snapshot = snapshot,
                Err(error) => tracing::warn!(%error, "no settings to show"),
            }
            let (done, mut answers) = tokio::sync::mpsc::unbounded_channel();
            panel.done = Some(done.clone());
            let (read, mut abouts) = tokio::sync::mpsc::unbounded_channel();
            panel.read = Some(read);
            let (chosen, mut choices) = tokio::sync::mpsc::unbounded_channel();
            panel.chosen = Some(chosen);
            panel.publish(&ctx);
            loop {
                let event = tokio::select! {
                    event = ctx.next_event() => match event {
                        Some(event) => event,
                        None => break,
                    },
                    Some(answer) = answers.recv() => {
                        let news = panel.bento.finished(&ctx, &done, answer);
                        panel.heard(&ctx, news);
                        continue;
                    }
                    Some(about) = abouts.recv() => {
                        panel.about = Some(about);
                        panel.reading = false;
                        panel.publish(&ctx);
                        continue;
                    }
                    Some(choice) = choices.recv() => {
                        panel.chose(&ctx, choice).await;
                        continue;
                    }
                };
                match event {
                    ModuleEvent::Command(command) => panel.command(&ctx, command).await,
                    // A snapshot is large, and every view parses it, so it
                    // goes out only while the panel shows; opening it sends
                    // the latest.
                    ModuleEvent::Settings(snapshot) => {
                        panel.snapshot = snapshot;
                        if panel.shown.is_some() {
                            panel.publish(&ctx);
                        } else {
                            panel.stale = true;
                        }
                    }
                    ModuleEvent::Ended { activity, .. } if panel.shown == Some(activity) => {
                        panel.shown = None;
                        panel.bento.closed();
                        panel.editor = None;
                        panel.error = None;
                        panel.publish(&ctx);
                    }
                    _ => {}
                }
            }
            Ok(())
        })
    }
}

#[derive(Debug, Default)]
struct Panel {
    snapshot: Value,
    shown: Option<ActivityId>,
    /// How many times it was asked to open.
    opened: u64,
    /// The last change the daemon refused: `{path, message}`.
    error: Option<Value>,
    /// The section open in the TOML editor: `{path, text}`.
    editor: Option<Value>,
    /// The published state is older than the snapshot.
    stale: bool,
    bento: bento::Bento,
    /// Where Bento's commands send their answers.
    done: Option<tokio::sync::mpsc::UnboundedSender<bento::Done>>,
    /// What the About page shows, once read.
    about: Option<Value>,
    /// The About page is being read.
    reading: bool,
    /// Where reading the About page sends what it found.
    read: Option<tokio::sync::mpsc::UnboundedSender<Value>>,
    /// The system's time zones, as the `timezone` source's menu lists
    /// them: `{value, label, detail}`.
    zones: Value,
    /// When the zones were read, for their offsets.
    zones_read: Option<std::time::Instant>,
    /// The file chooser open now.
    chooser: Option<Chooser>,
    /// Where a file chooser sends what it got.
    chosen: Option<tokio::sync::mpsc::UnboundedSender<Chosen>>,
}

/// A file chooser open for an option, and the command waiting on it.
#[derive(Debug)]
struct Chooser {
    /// The option's path, like `config.module.timer.sound_file`.
    path: String,
    /// Which chooser this is, so a dropped one's answer is ignored.
    id: u64,
    task: tokio::task::JoinHandle<()>,
    command: Option<ModuleCommand>,
    /// For a list, what it holds now: the file chosen is added to it.
    list: Option<Vec<Value>>,
}

/// What a file chooser got: its id, and the file or `None` when closed.
type Chosen = (u64, Result<Option<PathBuf>, String>);

impl Panel {
    async fn command(&mut self, ctx: &ModuleCtx, command: ModuleCommand) {
        let args = &command.args;
        let arg = |name: &str| args.str(name).unwrap_or_default().to_owned();
        let result = match command.action.as_str() {
            "toggle" if self.shown.is_some() => {
                self.close(ctx);
                Ok(())
            }
            "toggle" | "open" => {
                self.open(ctx, args.str("section"));
                Ok(())
            }
            "close" => {
                self.close(ctx);
                Ok(())
            }
            "set" => {
                let path = arg("path");
                match serde_json::from_str::<Value>(&arg("value")) {
                    Ok(value) => {
                        self.change(
                            ctx,
                            &path,
                            SettingsOp::Set {
                                path: path.clone(),
                                value,
                            },
                        )
                        .await
                    }
                    Err(error) => Err(format!("the value isn't JSON: {error}")),
                }
            }
            "arrange" => match serde_json::from_str::<Value>(&arg("placements")) {
                Ok(placements) => {
                    self.change(ctx, "config.bubbles", SettingsOp::Arrange { placements })
                        .await
                }
                Err(error) => Err(format!("the placements aren't JSON: {error}")),
            },
            "reset" => {
                let path = arg("path");
                self.change(ctx, &path, SettingsOp::Reset { path: path.clone() })
                    .await
            }
            "discard" => self.change(ctx, "", SettingsOp::Discard).await,
            "preview" => {
                let path = arg("path");
                match serde_json::from_str::<Value>(&arg("value")) {
                    Ok(value) => {
                        let op = SettingsOp::Preview {
                            values: vec![(path.clone(), value)],
                            replace: false,
                        };
                        self.change(ctx, &path, op).await
                    }
                    Err(error) => Err(format!("the value isn't JSON: {error}")),
                }
            }
            "try" => match tried(&arg("changes")) {
                Ok(changes) => self.change(ctx, "", SettingsOp::Try(changes)).await,
                Err(error) => Err(error),
            },
            "keep" => self.change(ctx, "", SettingsOp::Keep).await,
            "drop" => self.change(ctx, "", SettingsOp::Drop).await,
            "edit" => {
                let path = arg("path");
                let op = SettingsOp::Edit {
                    path: path.clone(),
                    text: arg("text"),
                };
                let result = self.change(ctx, &path, op).await;
                if result.is_ok() {
                    self.editor = None;
                    self.publish(ctx);
                }
                result
            }
            "text" => {
                let path = arg("path");
                let text = ctx
                    .settings_op(SettingsOp::Text { path: path.clone() })
                    .await;
                match text {
                    Ok(Value::String(text)) => {
                        self.editor = Some(json!({ "path": path, "text": text }));
                        self.error = None;
                        self.publish(ctx);
                        command.answer(Ok(text));
                        return;
                    }
                    Ok(_) => Err("no text".to_owned()),
                    Err(error) => Err(error),
                }
            }
            "export" | "copy" => {
                let format = args.str("format").unwrap_or("nix").to_owned();
                match ctx.settings_op(SettingsOp::Export { format }).await {
                    Ok(Value::String(text)) if command.action == "copy" => {
                        copy(ctx, text);
                        Ok(())
                    }
                    Ok(Value::String(text)) => {
                        command.answer(Ok(text));
                        return;
                    }
                    Ok(_) => Err("nothing to export".to_owned()),
                    Err(error) => Err(error),
                }
            }
            "search" => {
                let lines: Vec<String> = search(&self.snapshot, args.str("query").unwrap_or(""))
                    .iter()
                    .map(Value::to_string)
                    .collect();
                command.answer(Ok(lines.join("\n")));
                return;
            }
            "pick-result" => {
                self.open(ctx, args.str("id"));
                Ok(())
            }
            "bento-repository" => match self.bento.repository(&arg("id")) {
                Some(url) => open_url(url),
                None => Err(format!("the registry has no {:?}", arg("id"))),
            },
            action if action.starts_with("bento-") => {
                let text = |name: &str| args.str(name).unwrap_or_default().to_owned();
                let words: Vec<String> = match action {
                    "bento-catalog" => vec![text("refresh")],
                    "bento-add" => vec![text("source"), text("at")],
                    "bento-remove" | "bento-update" => vec![text("id")],
                    "bento-cancel" | "bento-dismiss" => vec![text("job")],
                    "bento-use" => vec![text("name")],
                    "bento-share" => vec![text("dir"), text("what"), text("name")],
                    "bento-parts" => Vec::new(),
                    _ => vec![text("source")],
                };
                // From a link: the Bento page, on what it names.
                let action = if action == "bento-show" {
                    self.open(ctx, Some("bento"));
                    "bento-plan"
                } else {
                    action
                };
                let result = match &self.done {
                    Some(done) => self.bento.command(ctx, done, action, &words),
                    None => Err("the settings aren't ready".to_owned()),
                };
                self.publish(ctx);
                result
            }
            "about" => {
                self.read_about(ctx);
                self.publish(ctx);
                Ok(())
            }
            "about-copy" => match &self.about {
                Some(about) => {
                    copy(ctx, about::text(about));
                    Ok(())
                }
                None => Err("the About page isn't read yet".to_owned()),
            },
            "open-link" => match about::link(&arg("page")) {
                Some(url) => open_url(url),
                None => Err(format!(
                    "no page {:?}: repository, documentation, issue or mochi-clock",
                    arg("page")
                )),
            },
            "choose-file" => {
                let path = arg("path");
                match self.choose_file(&path) {
                    // Answers with the file once the chooser closes.
                    Ok(()) => {
                        if let Some(chooser) = &mut self.chooser {
                            chooser.command = Some(command);
                        }
                        self.publish(ctx);
                        return;
                    }
                    Err(error) => {
                        self.error = Some(json!({ "path": path, "message": error }));
                        self.publish(ctx);
                        Err(error)
                    }
                }
            }
            other => Err(format!("settings has no action {other}")),
        };
        command.reply(result);
    }

    /// Something Bento ran finished, or a build of it said something.
    fn heard(&mut self, ctx: &ModuleCtx, news: bento::News) {
        match news {
            bento::News::State => self.publish(ctx),
            bento::News::Ended(title, body) => {
                self.publish(ctx);
                if self.shown.is_none() {
                    bento::notify(title, body);
                }
            }
            // A build's lines: only the panel shows them.
            bento::News::Live(line) => {
                if self.shown.is_some() {
                    ctx.publish_live(line);
                }
            }
            bento::News::Nothing => {}
        }
    }

    /// Opens a file chooser for the option at `path`, whose source is
    /// `file`, off the module's loop: someone may take their time.
    fn choose_file(&mut self, path: &str) -> Result<(), String> {
        let field = sections(&self.snapshot)
            .iter()
            .flat_map(|section| section["fields"].as_array().into_iter().flatten())
            .find(|field| field["path"] == path)
            .ok_or_else(|| format!("there's no option {path}"))?;
        if field["source"] != "file" {
            return Err(format!("{path} isn't a file"));
        }
        let list = (field["kind"] == "list")
            .then(|| field["value"].as_array().cloned().unwrap_or_default());
        let title = field["title"].as_str().unwrap_or("File").to_lowercase();
        let request = files::Request {
            title: format!("Choose the {title}"),
            filter: field["filter"].as_str().and_then(files::filter),
            folder: field["value"].as_str().and_then(files::folder_of),
            directory: field["filter"] == "folder",
        };
        let done = self.chosen.clone().ok_or("the settings aren't ready")?;
        // A second Choose drops the first, whose answer goes nowhere.
        if let Some(before) = self.chooser.take() {
            before.task.abort();
            if let Some(command) = before.command {
                command.reply(Err("another file chooser took its place".to_owned()));
            }
        }
        static IDS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let id = IDS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let task = tokio::spawn(async move {
            let bus = zbus::Connection::session().await.ok();
            let path = std::env::var_os("PATH");
            let answer = files::choose(&request, bus.as_ref(), path.as_deref()).await;
            let _ = done.send((id, answer));
        });
        self.chooser = Some(Chooser {
            path: path.to_owned(),
            id,
            task,
            command: None,
            list,
        });
        self.error = None;
        Ok(())
    }

    /// A file chooser closed: the option takes the file it got.
    async fn chose(&mut self, ctx: &ModuleCtx, (id, answer): Chosen) {
        let Some(chooser) = self.chooser.take_if(|chooser| chooser.id == id) else {
            return;
        };
        let path = chooser.path;
        let result = match answer {
            Ok(Some(file)) => {
                let chosen = json!(file.to_string_lossy());
                let value = match chooser.list {
                    Some(mut items) => {
                        items.push(chosen);
                        Value::Array(items)
                    }
                    None => chosen,
                };
                let op = SettingsOp::Set {
                    path: path.clone(),
                    value,
                };
                self.change(ctx, &path, op)
                    .await
                    .map(|()| file.display().to_string())
            }
            Ok(None) => Ok(String::new()),
            Err(error) => {
                tracing::warn!(%error, path, "no file chosen");
                self.error = Some(json!({ "path": path, "message": error }));
                Err(error)
            }
        };
        self.publish(ctx);
        match (chooser.command, result) {
            (Some(command), Ok(file)) if file.is_empty() => command.reply(Ok(())),
            (Some(command), result) => command.answer(result),
            (None, _) => {}
        }
    }

    /// Runs a change. A refused one shows its message under the option
    /// until the next change.
    async fn change(&mut self, ctx: &ModuleCtx, path: &str, op: SettingsOp) -> Result<(), String> {
        let result = ctx.settings_op(op).await.map(drop);
        self.error = result
            .as_ref()
            .err()
            .map(|message| json!({ "path": path, "message": message }));
        // The new snapshot comes as an event; an error only changes this.
        if result.is_err() {
            self.publish(ctx);
        }
        result
    }

    fn open(&mut self, ctx: &ModuleCtx, target: Option<&str>) {
        let (section, option) = locate(&self.snapshot, target.unwrap_or(""));
        if let Some(id) = self.shown {
            // Already open: only go there.
            let payload = self.payload(ctx, &section, &option);
            ctx.update(id, payload);
            return;
        }
        ctx.close_other_panels();
        // The time zones' offsets move with daylight saving.
        let zones_old = self
            .zones_read
            .is_none_or(|read| read.elapsed() > mochi_core::zones::REFRESH);
        if zones_old {
            self.read_zones();
        }
        if self.stale || zones_old {
            self.publish(ctx);
        }
        let spec = ActivitySpec::new("Panel")
            .key("settings")
            .priority(Priority::URGENT)
            .uninterruptible()
            .modal()
            .payload(self.payload(ctx, &section, &option));
        self.shown = Some(ctx.present(spec));
    }

    /// Where the panel goes. `opened` counts, so a link to the page it
    /// already named goes there again after someone left it.
    fn payload(&mut self, ctx: &ModuleCtx, section: &str, option: &str) -> Value {
        self.opened += 1;
        json!({
            // Only the island on this monitor takes the keyboard.
            "output": ctx.compositor().state().focused_output,
            "section": section,
            "option": option,
            "opened": self.opened,
        })
    }

    /// Reads the About page again, off the module's loop: asking the
    /// daemon its status waits on it.
    fn read_about(&mut self, ctx: &ModuleCtx) {
        let Some(read) = self.read.clone() else {
            return;
        };
        self.reading = true;
        let socket = ctx.socket().map(Path::to_path_buf);
        let config = ctx.config_file().map(Path::to_path_buf);
        tokio::spawn(async move {
            let _ = read.send(about::gather(socket, config).await);
        });
    }

    fn close(&mut self, ctx: &ModuleCtx) {
        if let Some(id) = self.shown.take() {
            ctx.withdraw(id);
        }
    }

    fn publish(&mut self, ctx: &ModuleCtx) {
        self.stale = false;
        let mut state = self.snapshot.clone();
        if !state.is_object() {
            state = json!({});
        }
        state["error"] = self.error.clone().unwrap_or(Value::Null);
        state["editor"] = self.editor.clone().unwrap_or(Value::Null);
        state["bento"] = self.bento.state();
        state["about"] = self.about.clone().unwrap_or(Value::Null);
        state["about_reading"] = Value::Bool(self.reading);
        state["timezones"] = self.zones.clone();
        // The option a file chooser is open for, so its Choose button
        // waits.
        state["choosing"] = self
            .chooser
            .as_ref()
            .map_or(Value::Null, |chooser| json!(chooser.path));
        ctx.publish_state(state);
    }

    /// Reads the system's time zones, each with its offset now. A few
    /// hundred small files, read in a few milliseconds.
    fn read_zones(&mut self) {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_secs() as i64);
        let zones = mochi_core::zones::system(now);
        tracing::debug!(zones = zones.len(), "read the time zones");
        self.zones = zones.iter().map(mochi_core::zones::Zone::choice).collect();
        self.zones_read = Some(std::time::Instant::now());
    }
}

/// `try`'s JSON: a `config` and a `theme` table, either left out.
fn tried(text: &str) -> Result<mochi_core::changes::Changes, String> {
    let json: Value =
        serde_json::from_str(text).map_err(|error| format!("the changes aren't JSON: {error}"))?;
    let table = |name: &str| -> Result<mochi_core::toml::Table, String> {
        match json.get(name) {
            None | Some(Value::Null) => Ok(mochi_core::toml::Table::new()),
            Some(value) => mochi_core::toml::Table::try_from(value.clone())
                .map_err(|error| format!("`{name}` isn't a table: {error}")),
        }
    };
    if let Some(other) = json
        .as_object()
        .ok_or("the changes must be an object")?
        .keys()
        .find(|key| !["config", "theme"].contains(&key.as_str()))
    {
        return Err(format!("unknown part `{other}`: only `config` and `theme`"));
    }
    Ok(mochi_core::changes::Changes {
        config: table("config")?,
        theme: table("theme")?,
    })
}

fn sections(snapshot: &Value) -> &[Value] {
    snapshot["sections"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
}

/// The places of the sidebar, each with the ids of its pages.
fn categories(snapshot: &Value) -> &[Value] {
    snapshot["categories"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
}

fn fields(section: &Value) -> &[Value] {
    section["fields"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
}

/// The page with options of the others, for a start.
const BASICS: &str = "basics";
/// The page with everything that was changed, and what it was called.
const CHANGES: &str = "changes";
const MODIFIED: &str = "@modified";

/// The page and the option `target` names: a page's id or path, a place of
/// the sidebar, which has its pages open at the first, or an option's path.
/// An empty or unknown one opens the first page.
fn locate(snapshot: &Value, target: &str) -> (String, String) {
    let target = match target {
        "" => return Default::default(),
        MODIFIED => CHANGES,
        target => target,
    };
    let id = |section: &Value| section["id"].as_str().unwrap_or_default().to_owned();
    if let Some(section) = sections(snapshot)
        .iter()
        .find(|section| section["id"] == target || section["path"] == target)
    {
        return (id(section), String::new());
    }
    if let Some(first) = categories(snapshot)
        .iter()
        .find(|category| category["id"] == target)
        .and_then(|category| category["sections"][0].as_str())
    {
        return (first.to_owned(), String::new());
    }
    // The basics show other pages' options: a link opens their own page.
    let has = |section: &&Value| fields(section).iter().any(|field| field["path"] == target);
    sections(snapshot)
        .iter()
        .filter(|section| section["id"] != BASICS)
        .find(has)
        .map(|section| (id(section), target.to_owned()))
        .unwrap_or_default()
}

/// Words that name nothing, as in "how to move the island". The panel's
/// search leaves out the same ones.
const FILLER: [&str; 24] = [
    "a", "an", "and", "are", "can", "change", "do", "does", "for", "how", "i", "in", "is", "it",
    "my", "of", "or", "set", "the", "to", "what", "when", "where", "with",
];

/// How far `word` is from naming `text`: 0 at its start, 1 at a word's, 2
/// inside one. A hyphen or a plural doesn't count.
fn distance(text: &str, word: &str) -> Option<usize> {
    let text = text.to_lowercase();
    near(&text, word)
        .or_else(|| near(&text.replace('-', ""), &word.replace('-', "")))
        .or_else(|| {
            let one = word.strip_suffix('s').filter(|one| one.len() > 3)?;
            near(&text, one)
        })
}

fn near(text: &str, word: &str) -> Option<usize> {
    let at = text.find(word)?;
    let starts = text
        .split(|c: char| !c.is_alphanumeric())
        .any(|part| part.starts_with(word));
    Some(match (at, starts) {
        (0, _) => 0,
        (_, true) => 1,
        _ => 2,
    })
}

/// How well something answers the search, lower is better: every word is
/// in one of `own`, the nearest name first, or in what's `around` it, and
/// one of them is its own.
fn score(words: &[&str], own: &[&str], around: &[&str]) -> Option<usize> {
    let near = |texts: &[&str], word: &str| {
        texts
            .iter()
            .enumerate()
            .filter_map(|(at, text)| distance(text, word).map(|far| far + at * 3))
            .min()
    };
    let mut named = false;
    let mut total = 0;
    for word in words {
        let mine = near(own, word);
        named |= mine.is_some();
        total += mine.or_else(|| near(around, word).map(|far| far + 4))?;
    }
    named.then_some(total)
}

/// The launcher's results: the pages and options that answer the search by
/// name, the nearest first. "settings" alone lists the panel.
fn search(snapshot: &Value, query: &str) -> Vec<Value> {
    let query = query.trim().to_lowercase();
    if query.len() < 2 {
        return Vec::new();
    }
    let mut words: Vec<&str> = query.split_whitespace().collect();
    if words.iter().any(|word| !FILLER.contains(word)) {
        words.retain(|word| !FILLER.contains(word));
    }
    let mut found: Vec<(usize, Value)> = Vec::new();
    for category in categories(snapshot) {
        // A plugin is under a heading, and alone in its place.
        let place = category["group"]
            .as_str()
            .filter(|group| !group.is_empty())
            .or(category["title"].as_str())
            .unwrap_or_default();
        let pages = category["sections"].as_array().into_iter().flatten();
        for section in pages.filter_map(|id| {
            sections(snapshot)
                .iter()
                .find(|section| section["id"] == *id && *id != BASICS)
        }) {
            let text = |key: &str| section[key].as_str().unwrap_or_default();
            let (title, find) = (text("title"), text("find"));
            if let Some(far) = score(&words, &[title, find], &[place]) {
                let subtitle = if place == title {
                    "Settings".to_owned()
                } else {
                    format!("Settings › {place}")
                };
                let page = json!({
                    "title": title,
                    "subtitle": subtitle,
                    "icon": section["icon"],
                    "id": section["id"],
                });
                found.push((far, page));
            }
            for field in fields(section) {
                let text = |key: &str| field[key].as_str().unwrap_or_default();
                let around = [text("group"), title, find, place];
                if field["kind"] == "group" {
                    continue;
                }
                if let Some(far) = score(&words, &[text("title"), text("find")], &around) {
                    let option = json!({
                        "title": text("title"),
                        "subtitle": format!("Settings › {title}"),
                        "icon": section["icon"],
                        "id": field["path"],
                    });
                    // A page before an option as near.
                    found.push((far + 1, option));
                }
            }
        }
    }
    found.sort_by_key(|(far, _)| *far);
    let panel = ("settings".starts_with(&query) || "preferences".starts_with(&query)).then(|| {
        json!({
            "title": "Settings",
            "subtitle": "Mochi's options, changed live",
            "icon": "settings",
            "id": "",
        })
    });
    panel
        .into_iter()
        .chain(found.into_iter().map(|(_, result)| result))
        .take(RESULTS)
        .collect()
}

fn open_url(url: &str) -> Result<(), String> {
    mochi_core::process::spawn_detached(
        &mochi_core::process::in_app_scope(&["xdg-open".into(), url.into()]),
        None,
    )
}

fn copy(ctx: &ModuleCtx, text: String) {
    let call = ctx.call("clipboard", "copy-text", &[&text]);
    tokio::spawn(async move {
        match call.await {
            Ok(()) => {}
            Err(CallError::NotEnabled(_)) => {
                let copied = mochi_core::process::spawn_detached(
                    &["wl-copy".into(), "--".into(), text],
                    None,
                );
                if let Err(error) = copied {
                    tracing::warn!(%error, "can't copy: enable the clipboard module or install wl-copy");
                }
            }
            Err(error) => tracing::warn!(%error, "the clipboard module couldn't copy it"),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot() -> Value {
        json!({
            "categories": [
                { "id": "basics", "title": "Basics", "icon": "tune", "sections": ["basics"] },
                { "id": "appearance", "title": "Appearance", "icon": "palette",
                  "sections": ["themes", "shape"] },
                { "id": "sound", "title": "Sound", "icon": "volume_up", "sections": ["osd"] },
                { "id": "plugin-crosshair", "title": "Crosshair", "group": "Plugins",
                  "icon": "point_scan", "sections": ["crosshair"] },
            ],
            "sections": [
                {
                    "id": "basics",
                    "path": "config",
                    "title": "Basics",
                    "icon": "tune",
                    "fields": [
                        { "path": "theme.colors.accent", "title": "Accent", "kind": "color" },
                    ],
                },
                {
                    "id": "themes",
                    "path": "theme.colors",
                    "title": "Theme",
                    "find": "dark light",
                    "icon": "palette",
                    "fields": [
                        { "path": "theme.colors.accent", "title": "Accent", "kind": "color",
                          "group": "Colors", "find": "highlight" },
                    ],
                },
                { "id": "shape", "path": "theme.radius", "title": "Shape", "fields": [] },
                {
                    "id": "osd",
                    "path": "config.module.osd",
                    "title": "Volume notices",
                    "icon": "tune",
                    "fields": [
                        { "path": "config.module.osd.timeout_ms", "title": "Stay for", "kind": "int" },
                        { "path": "config.module.osd.show.volume", "title": "Volume", "kind": "bool" },
                    ],
                },
                { "id": "crosshair", "path": "config.module.crosshair", "title": "Crosshair",
                  "icon": "point_scan", "fields": [] },
                { "id": "changes", "path": "", "title": "Your changes", "fields": [] },
            ],
        })
    }

    #[test]
    fn targets_name_a_page_a_place_or_an_option() {
        let snapshot = snapshot();
        let page = |id: &str| (id.to_owned(), String::new());
        assert_eq!(locate(&snapshot, "osd"), page("osd"));
        assert_eq!(locate(&snapshot, "theme.colors"), page("themes"));
        assert_eq!(locate(&snapshot, "appearance"), page("themes"));
        assert_eq!(locate(&snapshot, "@modified"), page("changes"));
        // Its own page, not the basics' copy.
        assert_eq!(
            locate(&snapshot, "theme.colors.accent"),
            ("themes".into(), "theme.colors.accent".into())
        );
        assert_eq!(locate(&snapshot, "nope"), page(""));
        assert_eq!(locate(&snapshot, ""), page(""));
    }

    #[test]
    fn the_launcher_finds_pages_and_options() {
        let snapshot = snapshot();
        let results = |query| search(&snapshot, query);
        let titles = |query| {
            results(query)
                .iter()
                .map(|result| result["title"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(titles("sett"), ["Settings"]);
        // Once, from its own page.
        assert_eq!(titles("acc"), ["Accent"]);
        assert_eq!(results("acc")[0]["subtitle"], "Settings › Theme");
        // By other words for it, and by its page's name with its own.
        assert_eq!(titles("highlight"), ["Accent"]);
        assert_eq!(titles("theme accent"), ["Accent"]);
        assert_eq!(titles("dark"), ["Theme"]);
        assert_eq!(results("dark")[0]["subtitle"], "Settings › Appearance");
        // A plugin's place is the heading it's under.
        assert_eq!(titles("plugins crosshair"), ["Crosshair"]);
        assert_eq!(results("cross")[0]["subtitle"], "Settings › Plugins");
        assert_eq!(titles("volume"), ["Volume notices", "Volume"]);
        assert_eq!(titles("stay"), ["Stay for"]);
        assert!(titles("a").is_empty());
        assert!(titles("accent zzz").is_empty());
    }
}
