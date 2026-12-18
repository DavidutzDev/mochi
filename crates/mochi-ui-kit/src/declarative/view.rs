//! [`DeclarativeView`]: a [`ViewFile`] shown as a [`MochiView`].

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    App, AppContext as _, Context, Entity, Global, IntoElement, Render, SharedString, Subscription,
    Window,
};
use mochi_protocol::EventKind;
use serde_json::{Map, Value};

use super::bind::Bind;
use super::expr::Env;
use super::node::{Action, EventName, ViewFile, modules};
use super::render::Build;
use crate::daemon::{Daemon, DaemonExt as _};
use crate::registry::{AnyMochiView, Views, build_view};
use crate::text_field::{TextEvent, TextField};
use crate::ticker::Ticker;
use crate::view::{MochiView, ViewInit};

/// A declarative view. Built by the loader [`super::loader`] installs, or
/// registered like a native view with
/// `reg.register::<DeclarativeView>(module, view)` once its file is
/// [`add`]ed.
pub struct DeclarativeView {
    pub(super) file: Rc<ViewFile>,
    pub(super) init: ViewInit,
    pub(super) payload: Value,
    pub(super) local: Map<String, Value>,
    /// The last passing value of each module the file reads with `live`.
    pub(super) live: HashMap<String, Value>,
    pub(super) fields: HashMap<SharedString, Field>,
    pub(super) embeds: HashMap<SharedString, Embed>,
    pub(super) ticker: Ticker,
}

/// A text field node's field, kept across renders by the node's id.
pub(super) struct Field {
    pub entity: Entity<TextField>,
    pub handlers: Rc<RefCell<FieldHandlers>>,
    /// What `text` gave last: the field is reset only when it changes.
    pub bound: Option<String>,
    pub placeholder: String,
    pub masked: bool,
    pub _subscription: Subscription,
}

/// What a text field's events run, updated every render.
#[derive(Default)]
pub(super) struct FieldHandlers {
    pub on_change: Option<Action>,
    pub on_submit: Option<Action>,
    pub vars: Vec<(String, Value)>,
    /// Set while the view itself changes the text, so that change doesn't
    /// run `on-change`.
    pub syncing: bool,
}

/// A `view` node's built view, kept across renders by the node's id.
pub(super) struct Embed {
    pub module: String,
    pub view: String,
    pub payload: Value,
    pub built: AnyMochiView,
}

/// Files registered by `(module, view)`, for [`DeclarativeView`]'s
/// [`MochiView::new`], and how `view` nodes build other views.
#[derive(Default)]
struct Declarations {
    files: HashMap<(String, String), Rc<ViewFile>>,
    host: Option<Rc<Host>>,
}

impl Global for Declarations {}

type Host = dyn Fn(&str, &str, &Value, ViewInit, &mut Window, &mut App) -> AnyMochiView;

/// Make `reg.register::<DeclarativeView>(module, view)` show `file`.
pub fn add(module: &str, view: &str, file: Rc<ViewFile>, cx: &mut App) {
    cx.default_global::<Declarations>()
        .files
        .insert((module.to_owned(), view.to_owned()), file);
}

/// How `view` nodes build the views they embed, in place of the shell's
/// registry ([`crate::registry::build_view`]). Without either, a `view` node
/// shows its name.
pub fn set_host(
    host: impl Fn(&str, &str, &Value, ViewInit, &mut Window, &mut App) -> AnyMochiView + 'static,
    cx: &mut App,
) {
    cx.default_global::<Declarations>().host = Some(Rc::new(host));
}

pub(super) fn host(cx: &App) -> Option<Rc<Host>> {
    let set = cx
        .try_global::<Declarations>()
        .and_then(|declarations| declarations.host.clone());
    set.or_else(|| {
        cx.has_global::<Views>()
            .then(|| Rc::new(build_view) as Rc<Host>)
    })
}

impl DeclarativeView {
    /// The view of `file`, with its first payload.
    pub fn with_file(
        file: Rc<ViewFile>,
        payload: &Value,
        init: ViewInit,
        cx: &mut Context<Self>,
    ) -> Self {
        let (states, lives) = modules(&file);
        for module in &states {
            Daemon::watch_state(module, cx);
        }
        for module in lives {
            let key = module.clone();
            Daemon::on_live(&module, cx, move |view: &mut Self, value, cx| {
                view.live.insert(key.clone(), value.clone());
                cx.notify();
            });
        }
        Self {
            local: file.local.clone(),
            file,
            init,
            payload: payload.clone(),
            live: HashMap::new(),
            fields: HashMap::new(),
            embeds: HashMap::new(),
            ticker: Ticker::new(),
        }
    }

    /// The local values now, for tests and hosts.
    pub fn local(&self) -> &Map<String, Value> {
        &self.local
    }

    /// Run an action with `vars` (the `for` items where it was) and, for
    /// changes, the new `value`.
    pub(super) fn run(
        &mut self,
        action: &Action,
        vars: &[(String, Value)],
        value: Option<Value>,
        cx: &mut Context<Self>,
    ) {
        let mut vars = vars.to_vec();
        if let Some(value) = value {
            vars.push(("value".to_owned(), value));
        }
        self.run_with(action, &vars, cx);
    }

    fn run_with(&mut self, action: &Action, vars: &[(String, Value)], cx: &mut Context<Self>) {
        match action {
            Action::Command(parts) => {
                let texts: Vec<String> = {
                    let app: &App = cx;
                    let env = self.env(vars, app);
                    parts
                        .iter()
                        .map(|part| part.get(&env).unwrap_or_default())
                        .collect()
                };
                let [module, action, args @ ..] = texts.as_slice() else {
                    return;
                };
                if module.is_empty() || action.is_empty() {
                    log::warn!(
                        "{}/{}: a command without a module or action: {texts:?}",
                        self.init.module,
                        self.init.view
                    );
                    return;
                }
                cx.daemon().command(module, action, args.iter().cloned());
            }
            Action::Event(name) => cx.daemon().event(match name {
                EventName::Click => EventKind::Click,
                EventName::Dismiss => EventKind::Dismiss,
            }),
            Action::Set { name, value } => {
                let value = {
                    let app: &App = cx;
                    value.get(&self.env(vars, app)).unwrap_or(Value::Null)
                };
                self.local.insert(name.clone(), value);
                cx.notify();
            }
            Action::All(list) => {
                for action in list {
                    self.run_with(action, vars, cx);
                }
            }
        }
    }

    /// What expressions read, with `vars` in scope.
    pub(super) fn env<'a>(&'a self, vars: &'a [(String, Value)], cx: &'a App) -> EnvParts<'a> {
        EnvParts {
            payload: &self.payload,
            local: &self.local,
            live: &self.live,
            vars,
            cx,
        }
    }
}

/// The parts of an [`Env`], owned by the caller so the closures can borrow
/// them.
pub(super) struct EnvParts<'a> {
    pub payload: &'a Value,
    pub local: &'a Map<String, Value>,
    pub live: &'a HashMap<String, Value>,
    pub vars: &'a [(String, Value)],
    pub cx: &'a App,
}

impl EnvParts<'_> {
    /// Evaluate with the env these parts make.
    pub fn with<R>(&self, f: impl FnOnce(&Env<'_>) -> R) -> R {
        let state = |module: &str| self.cx.daemon().state(module).cloned();
        let live = |module: &str| self.live.get(module).cloned();
        f(&Env {
            payload: self.payload,
            local: self.local,
            vars: self.vars,
            state: &state,
            live: &live,
        })
    }
}

/// `Bind::value` on [`EnvParts`].
pub(super) trait GetIn<T> {
    fn get(&self, env: &EnvParts<'_>) -> Option<T>;
}

impl<T: super::bind::Coerce + Clone> GetIn<T> for Bind<T> {
    fn get(&self, env: &EnvParts<'_>) -> Option<T> {
        env.with(|env| self.value(env))
    }
}

impl<T: super::bind::Coerce + Clone> GetIn<T> for Option<Bind<T>> {
    fn get(&self, env: &EnvParts<'_>) -> Option<T> {
        self.as_ref().and_then(|bind| GetIn::get(bind, env))
    }
}

impl MochiView for DeclarativeView {
    fn new(payload: &Value, init: ViewInit, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let key = (init.module.to_string(), init.view.to_string());
        let file = cx
            .try_global::<Declarations>()
            .and_then(|declarations| declarations.files.get(&key).cloned())
            .unwrap_or_else(|| Rc::new(missing(&key.0, &key.1)));
        Self::with_file(file, payload, init, cx)
    }

    fn set_payload(&mut self, payload: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.payload = payload.clone();
        cx.notify();
    }

    fn hidden(&self) -> bool {
        let Some(hidden) = &self.file.hidden else {
            return false;
        };
        let none = |_: &str| None;
        let live = |module: &str| self.live.get(module).cloned();
        let env = Env {
            payload: &self.payload,
            local: &self.local,
            vars: &[],
            state: &none,
            live: &live,
        };
        hidden.value(&env).unwrap_or(false)
    }
}

/// What a view registered without a file shows.
fn missing(module: &str, view: &str) -> ViewFile {
    let text = format!("no declarative file for {module}/{view}");
    serde_json::from_value(serde_json::json!({
        "root": {"type": "text", "text": text, "color": "muted", "size": "caption"}
    }))
    .unwrap_or_else(|_| ViewFile {
        schema: None,
        local: Map::new(),
        hidden: None,
        root: super::node::Node {
            common: super::node::Common::default(),
            kind: super::node::Kind::Spacer { size: None },
        },
    })
}

impl Render for DeclarativeView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = self.ticker.now(cx);
        let file = self.file.clone();
        let mut fields = std::mem::take(&mut self.fields);
        let mut embeds = std::mem::take(&mut self.embeds);
        let (element, animating) = {
            let mut build = Build::new(self, &mut fields, &mut embeds, now, cx.entity());
            let element = build.root(&file.root, window, cx);
            (element, build.animating)
        };
        self.fields = fields;
        self.embeds = embeds;
        self.ticker.set_running(animating, cx);
        element
    }
}

/// Run a text field's handler for `event`.
pub(super) fn field_event(
    view: &mut DeclarativeView,
    field: &Entity<TextField>,
    handlers: &RefCell<FieldHandlers>,
    event: &TextEvent,
    cx: &mut Context<DeclarativeView>,
) {
    let (action, vars) = {
        let handlers = handlers.borrow();
        let action = match event {
            TextEvent::Changed if !handlers.syncing => handlers.on_change.clone(),
            TextEvent::Submit => handlers.on_submit.clone(),
            _ => None,
        };
        (action, handlers.vars.clone())
    };
    if let Some(action) = action {
        let text = field.read(cx).text().to_owned();
        view.run(&action, &vars, Some(Value::String(text)), cx);
    }
}

/// A new text field for a node, with its events wired to the view.
pub(super) fn new_field(area: bool, cx: &mut Context<DeclarativeView>) -> Field {
    let entity = cx.new(|cx| {
        if area {
            TextField::area(cx)
        } else {
            TextField::new(cx)
        }
    });
    let handlers = Rc::new(RefCell::new(FieldHandlers::default()));
    let subscription = cx.subscribe(&entity, {
        let handlers = handlers.clone();
        move |view, field, event: &TextEvent, cx| {
            field_event(view, &field, &handlers, event, cx);
        }
    });
    Field {
        entity,
        handlers,
        bound: None,
        placeholder: String::new(),
        masked: false,
        _subscription: subscription,
    }
}

impl std::fmt::Debug for DeclarativeView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeclarativeView")
            .field("module", &self.init.module)
            .field("view", &self.init.view)
            .field("local", &self.local)
            .finish_non_exhaustive()
    }
}
