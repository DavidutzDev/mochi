//! The view registry: `(module, view)` to a builder. The signatures are frozen
//! (PLAN.md section 2.2).
//!
//! Lookup order: a declarative file `<shell_dir>/modules/<module>/<View>.json`
//! through the loader [`Registry::set_declarative`] installs (unit U-D), then
//! a native plugin override while that plugin is loaded (by default, while
//! `Daemon.modules` has it), then the builtin. A declarative file that fails
//! to load falls through to the next. A missing view builds a visible "not
//! ported" placeholder in debug builds and an empty view in release builds.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;
use std::rc::Rc;

use gpui::{
    AnyView, App, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render,
    SharedString, Styled as _, Window, div,
};
use serde_json::Value;

use crate::daemon::Daemon;
use crate::view::{MochiView, Regions, ViewInit};

type Builder = Box<dyn Fn(&Value, ViewInit, &mut Window, &mut App) -> AnyMochiView>;
type PluginFilter = Box<dyn Fn(&str, &App) -> bool>;
type Declarative =
    Box<dyn Fn(&str, &str, &Value, ViewInit, &mut Window, &mut App) -> DeclarativeLoad>;

/// What a declarative loader found for `(module, view)`.
#[derive(Debug)]
pub enum DeclarativeLoad {
    /// No file for it: try the next source.
    Missing,
    /// The file's view.
    Loaded(AnyMochiView),
    /// A file that failed to load, and why: logged, then the next source.
    Failed(String),
}

/// Every view `mochi-ui` can build.
#[derive(Default)]
pub struct Registry {
    builtins: HashMap<(String, String), Builder>,
    /// By `(module, view)`, then by plugin id: the lowest id wins.
    overrides: HashMap<(String, String), BTreeMap<String, Builder>>,
    plugin_active: Option<PluginFilter>,
    declarative: Option<Declarative>,
    /// Native views that come before a declarative file of the same name: a
    /// plugin's own views, whose `.json` files only stand in for them in a
    /// `mochi-ui` built without them.
    native_first: BTreeSet<(String, String)>,
}

impl fmt::Debug for Registry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Registry")
            .field("builtins", &self.builtins.len())
            .field("overrides", &self.overrides.len())
            .finish_non_exhaustive()
    }
}

fn builder<V: MochiView>() -> Builder {
    Box::new(|payload, init, window, cx| {
        let entity = cx.new(|cx| V::new(payload, init, window, cx));
        AnyMochiView::new(entity)
    })
}

impl Registry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a builtin view. A second registration of the same name
    /// replaces the first and logs it.
    pub fn register<V: MochiView>(&mut self, module: &str, view: &str) {
        let key = (module.to_owned(), view.to_owned());
        if self.builtins.insert(key, builder::<V>()).is_some() {
            log::warn!("{module}/{view} is registered twice; the last one wins");
        }
    }

    /// Register a native plugin's override of a builtin view. It is used only
    /// while `plugin` is loaded; among several plugins the lowest id wins.
    pub fn override_view<V: MochiView>(&mut self, plugin: &str, module: &str, view: &str) {
        self.overrides
            .entry((module.to_owned(), view.to_owned()))
            .or_default()
            .insert(plugin.to_owned(), builder::<V>());
    }

    /// Decide which plugins count as loaded, for overrides. Without one, an
    /// override applies while `Daemon.modules` has its plugin.
    pub fn set_plugin_filter(&mut self, active: impl Fn(&str, &App) -> bool + 'static) {
        self.plugin_active = Some(Box::new(active));
    }

    /// Look in declarative view files first: `load` returns the file's view
    /// for `(module, view)`, or says there is none or it failed.
    pub fn set_declarative(
        &mut self,
        load: impl Fn(&str, &str, &Value, ViewInit, &mut Window, &mut App) -> DeclarativeLoad + 'static,
    ) {
        self.declarative = Some(Box::new(load));
    }

    /// Build `(module, view)` from its native view even when a declarative
    /// file for it exists. `mochi_ui::run` marks this way every view its
    /// `extra` registers, so a plugin's native views win over its own
    /// `.json` fallbacks, while a declarative override of a builtin still
    /// wins over the builtin.
    pub fn prefer_native(&mut self, module: &str, view: &str) {
        self.native_first
            .insert((module.to_owned(), view.to_owned()));
    }

    /// Build `(module, view)` with its first payload.
    pub fn build(
        &self,
        module: &str,
        view: &str,
        payload: &Value,
        init: ViewInit,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyMochiView {
        let key = (module.to_owned(), view.to_owned());
        let native_first = self.native_first.contains(&key) && self.builtins.contains_key(&key);
        if let Some(load) = self.declarative.as_ref().filter(|_| !native_first) {
            match load(module, view, payload, init.clone(), window, cx) {
                DeclarativeLoad::Loaded(built) => return built,
                DeclarativeLoad::Missing => {}
                DeclarativeLoad::Failed(error) => {
                    log::warn!("could not load {module}/{view}, trying the builtin: {error}");
                }
            }
        }
        if let Some(overrides) = self.overrides.get(&key) {
            let active = overrides
                .iter()
                .find(|(plugin, _)| match &self.plugin_active {
                    Some(active) => active(plugin, cx),
                    None => Daemon::plugin_loaded(plugin, cx),
                });
            if let Some((_, build)) = active {
                return build(payload, init, window, cx);
            }
        }
        if let Some(build) = self.builtins.get(&key) {
            return build(payload, init, window, cx);
        }
        log::debug!("{module}/{view} is not ported");
        let entity = cx.new(|cx| NotPorted::new(payload, init, window, cx));
        AnyMochiView::new(entity)
    }

    /// The builtin views, as `(module, view)`.
    pub fn names(&self) -> BTreeSet<(String, String)> {
        self.builtins.keys().cloned().collect()
    }
}

/// The shell's registry, as a gpui global that `mochi-ui` sets at startup.
/// Shared, so a view that builds others in its `new` (the hidden bubbles'
/// list, the control center, the tour) can reach it while the outer build
/// runs.
#[derive(Debug, Clone)]
pub struct Views(pub Rc<Registry>);

impl gpui::Global for Views {}

/// Build `(module, view)` from the shell's registry: what a QML `Loader` with
/// a URL did. Without a registry (in a kit example or a test) it builds the
/// "not ported" placeholder.
pub fn build_view(
    module: &str,
    view: &str,
    payload: &Value,
    init: ViewInit,
    window: &mut Window,
    cx: &mut App,
) -> AnyMochiView {
    let registry = match cx.try_global::<Views>() {
        Some(views) => views.0.clone(),
        None => Rc::new(Registry::new()),
    };
    registry.build(module, view, payload, init, window, cx)
}

/// A built view of any type, with the trait's methods kept.
#[derive(Clone)]
pub struct AnyMochiView {
    inner: Rc<dyn Erased>,
}

impl fmt::Debug for AnyMochiView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AnyMochiView").finish_non_exhaustive()
    }
}

trait Erased {
    fn view(&self) -> AnyView;
    fn set_payload(&self, payload: &Value, window: &mut Window, cx: &mut App);
    fn ready(&self, cx: &App) -> bool;
    fn hidden(&self, cx: &App) -> bool;
    fn wants_keyboard(&self, cx: &App) -> bool;
    fn tooltip(&self, cx: &App) -> Option<SharedString>;
    fn regions(&self, cx: &App) -> Regions;
}

impl<V: MochiView> Erased for Entity<V> {
    fn view(&self) -> AnyView {
        self.clone().into()
    }

    fn set_payload(&self, payload: &Value, window: &mut Window, cx: &mut App) {
        self.update(cx, |view, cx| view.set_payload(payload, window, cx));
    }

    fn ready(&self, cx: &App) -> bool {
        self.read(cx).ready()
    }

    fn hidden(&self, cx: &App) -> bool {
        self.read(cx).hidden()
    }

    fn wants_keyboard(&self, cx: &App) -> bool {
        self.read(cx).wants_keyboard()
    }

    fn tooltip(&self, cx: &App) -> Option<SharedString> {
        self.read(cx).tooltip()
    }

    fn regions(&self, cx: &App) -> Regions {
        self.read(cx).regions()
    }
}

impl AnyMochiView {
    pub fn new<V: MochiView>(entity: Entity<V>) -> Self {
        Self {
            inner: Rc::new(entity),
        }
    }

    /// The view to put in an element tree.
    pub fn view(&self) -> AnyView {
        self.inner.view()
    }

    pub fn set_payload(&self, payload: &Value, window: &mut Window, cx: &mut App) {
        self.inner.set_payload(payload, window, cx);
    }

    pub fn ready(&self, cx: &App) -> bool {
        self.inner.ready(cx)
    }

    pub fn hidden(&self, cx: &App) -> bool {
        self.inner.hidden(cx)
    }

    pub fn wants_keyboard(&self, cx: &App) -> bool {
        self.inner.wants_keyboard(cx)
    }

    /// The view's own tooltip, see [`MochiView::tooltip`].
    pub fn tooltip(&self, cx: &App) -> Option<SharedString> {
        self.inner.tooltip(cx)
    }

    /// Where a desktop view takes clicks and gets blur, see
    /// [`MochiView::regions`].
    pub fn regions(&self, cx: &App) -> Regions {
        self.inner.regions(cx)
    }
}

impl IntoElement for AnyMochiView {
    type Element = <AnyView as IntoElement>::Element;

    fn into_element(self) -> Self::Element {
        self.view().into_element()
    }
}

/// What a view that isn't ported yet shows: its name in debug builds, nothing
/// in release builds. Host views (control center, settings, the tour) can be
/// ported before the views they embed.
struct NotPorted {
    label: SharedString,
}

impl MochiView for NotPorted {
    fn new(
        _payload: &Value,
        init: ViewInit,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Self {
        Self {
            label: format!("not ported: {}/{}", init.module, init.view).into(),
        }
    }

    fn set_payload(&mut self, _payload: &Value, _window: &mut Window, _cx: &mut Context<Self>) {}
}

impl Render for NotPorted {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        if cfg!(debug_assertions) {
            // design: a debug-only marker, deliberately off-theme.
            div()
                .px(gpui::px(8.))
                .py(gpui::px(4.))
                .bg(gpui::rgba(0x80202aee))
                .text_color(gpui::white())
                .text_size(gpui::px(12.))
                .child(self.label.clone())
        } else {
            div()
        }
    }
}
