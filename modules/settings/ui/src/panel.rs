//! The settings panel. A sidebar with the places of Mochi, "Appearance",
//! "Notifications" and so on, each with a page or a few as tabs, and the
//! options of the open page beside it, in groups. Every change applies at
//! once; "Your changes" lists them all, with a way back for each. Typing in
//! the search finds pages and options by any word they're known by.
//!
//! The panel draws the menus its rows ask for over everything: a choice
//! menu with a search, the time zones, the fonts and the color picker. A
//! row hands it a [`Popup`] whose owner answers what the menu needs
//! (`shared.rs`).
//!
//! The keyboard: the search has it from the start. Up and Down there move
//! through the sidebar, or into the results; Enter opens the first result.
//! Tab goes on to the page's tabs and its options (`option.rs`), Ctrl+Tab
//! to the next tab, Ctrl+F back to the search. Escape closes what's on top:
//! a menu, the editor, the search, then the panel.
//!
//! What it shows is worked out in `panel/plan.rs`. `panel/parts.rs` draws
//! the sidebar and the header, `panel/pages.rs` the pages, and
//! `panel/menus.rs` the menus.

mod menus;
mod pages;
mod parts;
mod plan;

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnyElement, App, AppContext as _, Bounds, Context, Entity, FocusHandle, Focusable as _,
    InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Pixels, Render,
    ScrollHandle, SharedString, Styled as _, Subscription, Task, Window, canvas, div, point, px,
};
use mochi_ui_kit::daemon::EventKind;
use mochi_ui_kit::edge_light::edge_light;
use mochi_ui_kit::measure::Measure;
use mochi_ui_kit::outputs::Outputs;
use mochi_ui_kit::registry::build_view;
use mochi_ui_kit::scroll::scroll_area;
use mochi_ui_kit::text_field::{TextEvent, TextField};
use mochi_ui_kit::zone_picker::ZonePicker;
use mochi_ui_kit::{
    ActiveTheme as _, AnyMochiView, Daemon, DaemonExt as _, MochiView, Registry, Slot, Value,
    ViewInit, payload,
};
use serde::Deserialize;

use crate::MODULE;
use crate::about::About;
use crate::bento::{Bento, Go};
use crate::bubbles::Bubbles;
use crate::color_popover::ColorPopover;
use crate::editor::{Editor, EditorEvent};
use crate::entry::Entry;
use crate::option::{OptionEvent, OptionView};
use crate::shared::{Popup, Section, Settings};
use crate::skeleton::Skeleton;

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    /// The page to open, or a place of the sidebar; the one open, or the
    /// first, without one.
    section: String,
    /// An option to point at, by path.
    option: String,
}

const WIDTH: f32 = 1000.;
const SIDEBAR: f32 = 232.;
/// How long "Click again to undo them all" waits for the second click.
const DISARM: Duration = Duration::from_millis(3000);
/// How long the option pointed at stays lit.
const POINTED: Duration = Duration::from_millis(1800);

/// The pages that draw their own content, built while they show.
#[derive(Default)]
struct Pages {
    bento: Option<Entity<Bento>>,
    about: Option<Entity<About>>,
    bubbles: Option<Entity<Bubbles>>,
}

/// A section another module offers for its page: `module/id`, and the
/// view to build.
#[derive(Clone, Debug)]
struct Offer {
    key: String,
    module: String,
    view: String,
}

/// A view another module offers as a "section" of its page, built.
struct Hosted {
    view: AnyMochiView,
    given: Value,
}

/// An option's row, and the page its field came from.
struct Row {
    section: String,
    view: Entity<OptionView>,
    _events: Subscription,
}

pub(crate) struct Panel {
    init: ViewInit,
    /// The settings as last published, and which publication that was.
    settings: Rc<Settings>,
    version: u64,
    /// The open page, or what a link named: see [`plan::page`].
    section: String,
    /// The option a link points at, by path, and whether it's lit still.
    option: String,
    lit: Option<Task<()>>,
    query: String,
    /// The pages whose rare options are unfolded.
    unfolded: HashSet<String>,
    editing: bool,
    /// The editor closes once the daemon took what it saved: it saw the
    /// section's text, and then it went.
    editor_seen: bool,
    editor_was: bool,
    editor: Option<(Entity<Editor>, Subscription)>,
    search: Entity<TextField>,
    skeleton: Entity<Skeleton>,
    focus: FocusHandle,
    tabs: FocusHandle,
    focused: bool,
    /// "Click again to undo them all", for 3 s.
    armed: bool,
    disarm: Option<Task<()>>,
    hovered: Option<String>,
    body: ScrollHandle,
    /// The sidebar's places, to scroll to the open one.
    places: ScrollHandle,
    offered: HashMap<String, Hosted>,
    watched: HashSet<String>,
    /// The panel's place in the window, for the menus.
    bounds: Rc<Cell<Bounds<Pixels>>>,
    /// Where the header's menu hangs from.
    more: Rc<Cell<Bounds<Pixels>>>,
    // The menus.
    popup: Option<Popup>,
    menu_search: Entity<Entry>,
    menu_query: String,
    /// The entry the arrows are on.
    menu_at: Option<usize>,
    menu_list: ScrollHandle,
    /// Takes the keys of a menu without a search.
    menu_focus: FocusHandle,
    font_search: Entity<Entry>,
    font_query: String,
    fonts: Rc<Vec<SharedString>>,
    zone_picker: Option<(Entity<ZonePicker>, Subscription)>,
    /// One row per option shown, by path.
    options: HashMap<String, Row>,
    /// The color picker, while a color option has it open.
    color: Option<(Entity<ColorPopover>, Subscription)>,
    color_size: Measure,
    pages: Pages,
    _subscriptions: Vec<Subscription>,
}

impl Panel {
    /// The settings now. The state is large, so it's read again only when
    /// the daemon published a new one; the rows then get their fields.
    fn sync_settings(&mut self, cx: &mut Context<Self>) -> Rc<Settings> {
        let version = cx.daemon().state_version(MODULE);
        if version != self.version {
            self.version = version;
            self.settings = Rc::new(Settings::read(cx));
            for (path, row) in &self.options {
                if let Some(field) = raw_field(cx.daemon().state(MODULE), &row.section, path) {
                    row.view.update(cx, |view, cx| view.set_field(field, cx));
                }
            }
        }
        self.settings.clone()
    }

    fn page<'a>(&self, settings: &'a Settings) -> Option<&'a Section> {
        plan::page(settings, &self.section)
    }

    /// Opens a page, on one of its options when `path` names one.
    fn go(&mut self, id: &str, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !id.is_empty() {
            self.section = id.to_owned();
        }
        self.option = path.to_owned();
        self.set_query("", cx);
        self.close_editor();
        self.close_popup(window, cx);
        self.armed = false;
        self.body.set_offset(point(px(0.), px(0.)));
        self.lit = (!path.is_empty()).then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(POINTED).await;
                let _ = this.update(cx, |this, cx| {
                    this.lit = None;
                    cx.notify();
                });
            })
        });
        // What had the keyboard may go with the page: Escape still closes.
        let kept = self.search.focus_handle(cx).is_focused(window) || self.tabs.is_focused(window);
        if self.focused && !kept {
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }

    fn set_query(&mut self, query: &str, cx: &mut Context<Self>) {
        self.query = query.to_owned();
        if self.search.read(cx).text() != query {
            let query = query.to_owned();
            self.search
                .update(cx, |search, cx| search.set_text(query, cx));
        }
    }

    /// Escape closes what's on top: a menu, the editor, the search, then
    /// the panel.
    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.popup.is_some() {
            self.close_popup(window, cx);
        } else if self.editing {
            self.close_editor();
        } else if !self.query.is_empty() {
            self.set_query("", cx);
        } else {
            cx.daemon().event(EventKind::Dismiss);
        }
        cx.notify();
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keys = &event.keystroke;
        if keys.key == "escape" {
            self.back(window, cx);
            cx.stop_propagation();
        } else if keys.key == "f" && keys.modifiers.control {
            let focus = self.search.focus_handle(cx);
            window.focus(&focus, cx);
            self.search.update(cx, |search, cx| search.select_all(cx));
            cx.stop_propagation();
        } else if keys.key == "tab" && keys.modifiers.control {
            self.next_tab(if keys.modifiers.shift { -1 } else { 1 }, window, cx);
            cx.stop_propagation();
        }
    }

    /// Up and Down go through what's on the page, as Tab does. What has a
    /// use of its own for them keeps them.
    fn on_page_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keys = &event.keystroke;
        if keys.modifiers.modified() {
            return;
        }
        match keys.key.as_str() {
            "up" => window.focus_prev(cx),
            "down" => window.focus_next(cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn on_search(&mut self, event: &TextEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            TextEvent::Changed => {
                let query = self.search.read(cx).text().to_owned();
                if query != self.query {
                    self.query = query;
                    self.body.set_offset(point(px(0.), px(0.)));
                }
            }
            TextEvent::Up if self.query.is_empty() => self.step(-1, window, cx),
            TextEvent::Down if self.query.is_empty() => self.step(1, window, cx),
            TextEvent::Up => {}
            // Into the results.
            TextEvent::Down => window.focus_next(cx),
            TextEvent::Escape => self.back(window, cx),
            TextEvent::Submit => {
                let settings = self.sync_settings(cx);
                let found = plan::search(&settings, &plan::needle(&self.query));
                if let Some(first) = found.pages.first() {
                    let path = if first.named {
                        ""
                    } else {
                        first.paths.first().map_or("", String::as_str)
                    };
                    self.go(&first.section.clone(), path, window, cx);
                }
            }
        }
        cx.notify();
    }

    /// Up and Down in the search box move through the sidebar.
    fn step(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        let settings = self.sync_settings(cx);
        let Some(page) = self.page(&settings) else {
            return;
        };
        let at = plan::category_of(&settings, &page.id)
            .map_or(page.id.as_str(), |category| category.id.as_str());
        if let Some(next) = plan::step(&settings, at, by) {
            self.go(&next, "", window, cx);
        }
    }

    fn next_tab(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        let settings = self.sync_settings(cx);
        let next = self.page(&settings).and_then(|page| {
            let category = plan::category_of(&settings, &page.id)?;
            plan::beside(category, &page.id, by)
        });
        if let Some(next) = next {
            self.go(&next, "", window, cx);
        }
    }

    fn toggle_module(id: &str, on: bool, cx: &App) {
        let settings = Settings::read(cx);
        let list = plan::toggled(&settings.enabled, id, on);
        let json = Value::from(list).to_string();
        cx.daemon()
            .command("settings", "set", [plan::ENABLED.to_owned(), json]);
    }

    /// Undoes everything changed here, at the second click.
    fn undo_all(&mut self, cx: &mut Context<Self>) {
        if self.armed {
            self.armed = false;
            self.disarm = None;
            cx.daemon()
                .command("settings", "discard", Vec::<String>::new());
        } else {
            self.armed = true;
            self.disarm = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(DISARM).await;
                let _ = this.update(cx, |this, cx| {
                    this.armed = false;
                    cx.notify();
                });
            }));
        }
        cx.notify();
    }

    // The editor.

    fn edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let settings = self.sync_settings(cx);
        let Some(page) = self.page(&settings) else {
            return;
        };
        let path = page.path.clone();
        self.editor_seen = false;
        self.editing = true;
        cx.daemon().command("settings", "text", [path.clone()]);
        let sent = settings.editor.clone();
        let editor = cx.new(|cx| Editor::new(path, sent.as_ref(), window, cx));
        let events = cx.subscribe(&editor, |this, _, event: &EditorEvent, cx| match event {
            EditorEvent::Closed => {
                this.close_editor();
                cx.notify();
            }
        });
        self.editor = Some((editor, events));
        cx.notify();
    }

    fn close_editor(&mut self) {
        self.editing = false;
        self.editor = None;
    }

    /// The editor closes once the daemon took what it saved, and hears
    /// what the module sent and what's wrong meanwhile.
    fn sync_editor(&mut self, settings: &Settings, cx: &mut Context<Self>) {
        let present = settings.editor.is_some();
        if present != self.editor_was {
            self.editor_was = present;
            if present {
                self.editor_seen = true;
            } else if self.editing && self.editor_seen && settings.error.is_none() {
                self.close_editor();
            }
        }
        if let Some((editor, _)) = &self.editor {
            let path = self
                .page(settings)
                .map(|page| page.path.clone())
                .unwrap_or_default();
            let error = settings.error_for(&path).to_owned();
            let sent = settings.editor.clone();
            editor.update(cx, |editor, cx| {
                editor.set_sent(sent.as_ref(), cx);
                editor.set_error(error, cx);
            });
        }
    }

    // The rows.

    /// The row for the option at `path` of the page `section`, made on
    /// first use.
    fn option_row(
        &mut self,
        settings: &Settings,
        section: &str,
        path: &str,
        prefix: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<OptionView>> {
        let view = match self.options.get(path) {
            Some(row) => row.view.clone(),
            None => {
                let field = raw_field(cx.daemon().state(MODULE), section, path)?;
                let view = cx.new(|cx| OptionView::new(field, window, cx));
                let events =
                    cx.subscribe_in(&view, window, |this, view, event, window, cx| match event {
                        OptionEvent::Popup { kind, anchor } => {
                            this.popup_for(kind, view.clone(), *anchor, window, cx)
                        }
                        OptionEvent::PopupFrom {
                            kind,
                            owner,
                            anchor,
                        } => this.popup_for(kind, owner.clone(), *anchor, window, cx),
                        OptionEvent::EditToml => this.edit(window, cx),
                    });
                self.options.insert(
                    path.to_owned(),
                    Row {
                        section: section.to_owned(),
                        view: view.clone(),
                        _events: events,
                    },
                );
                view
            }
        };
        let lit = self.lit.is_some() && self.option == path;
        let error = settings.error_for(path).to_owned();
        let note = settings
            .field(path)
            .map(|field| plan::waits(settings, field))
            .unwrap_or_default();
        view.update(cx, |view, cx| {
            view.set_note(note, cx);
            view.set_body(&self.body);
            view.set_prefix(prefix.to_owned(), cx);
            view.set_error(error, cx);
            view.set_highlighted(lit, cx);
        });
        Some(view)
    }

    /// Builds Bento, About and Bubbles while their page shows and nothing
    /// is searched, and drops them after.
    fn sync_pages(
        &mut self,
        page: Option<&Section>,
        searching: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let page = page.filter(|_| !searching);
        let id = page.map(|page| page.id.as_str()).unwrap_or_default();
        match (&self.pages.bento, page.is_some_and(plan::bento)) {
            (Some(bento), true) => bento.update(cx, |bento, cx| bento.set_page(id, cx)),
            (None, true) => {
                let body = self.body.clone();
                let bento = cx.new(|cx| Bento::new(id, body, window, cx));
                cx.subscribe_in(&bento, window, |this, _, Go(section), window, cx| {
                    this.go(section, "", window, cx);
                })
                .detach();
                self.pages.bento = Some(bento);
            }
            (_, false) => self.pages.bento = None,
        }
        if id != plan::ABOUT {
            self.pages.about = None;
        } else if self.pages.about.is_none() {
            self.pages.about = Some(cx.new(About::new));
        }
        if id != plan::BUBBLES {
            self.pages.bubbles = None;
        } else if self.pages.bubbles.is_none() {
            self.pages.bubbles = Some(cx.new(Bubbles::new));
        }
    }

    // Offered sections.

    /// The views the open module's page offers as a "section": those with
    /// `place: "bottom"` go under its options, the others above them.
    fn offered(
        &self,
        page: Option<&Section>,
        searching: bool,
        cx: &App,
    ) -> (Vec<Offer>, Vec<Offer>) {
        let Some(module) = page
            .filter(|_| !searching)
            .and_then(|page| page.module.as_deref())
        else {
            return (Vec::new(), Vec::new());
        };
        let mut above = Vec::new();
        let mut below = Vec::new();
        for offer in cx.daemon().offered(MODULE, "section") {
            if offer.module != module {
                continue;
            }
            let item = Offer {
                key: format!("{}/{}", offer.module, offer.id),
                module: offer.module.clone(),
                view: offer.view.clone(),
            };
            if offer.options.get("place").and_then(Value::as_str) == Some("bottom") {
                below.push(item);
            } else {
                above.push(item);
            }
        }
        (above, below)
    }

    /// Builds the offered views that show, hands the others their module's
    /// state when it changed, and drops what went.
    fn sync_offered(&mut self, wanted: &[Offer], window: &mut Window, cx: &mut Context<Self>) {
        self.offered
            .retain(|key, _| wanted.iter().any(|offer| offer.key == *key));
        for Offer { key, module, view } in wanted {
            if self.watched.insert(module.clone()) {
                Daemon::watch_state(module, cx);
            }
            let given = cx.daemon().state(module).cloned().unwrap_or_default();
            match self.offered.get_mut(key) {
                Some(hosted) => {
                    if hosted.given != given {
                        hosted.view.set_payload(&given, window, cx);
                        hosted.given = given;
                    }
                }
                None => {
                    let init = ViewInit {
                        module: module.clone().into(),
                        view: view.clone().into(),
                        slot: Slot::Section,
                        output: self.init.output.clone(),
                        window: self.init.window.clone(),
                    };
                    let built = build_view(module, view, &given, init, window, cx);
                    self.offered
                        .insert(key.clone(), Hosted { view: built, given });
                }
            }
        }
    }
}

/// An option as the daemon sent it, for [`OptionView`], which reads the
/// JSON itself.
fn raw_field(state: Option<&Value>, section: &str, path: &str) -> Option<Value> {
    let named = |entry: &&Value, key: &str, want: &str| {
        entry.get(key).and_then(Value::as_str) == Some(want)
    };
    state?
        .get("sections")?
        .as_array()?
        .iter()
        .find(|entry| named(entry, "id", section))?
        .get("fields")?
        .as_array()?
        .iter()
        .find(|field| named(field, "path", path))
        .cloned()
}

impl MochiView for Panel {
    fn new(value: &Value, init: ViewInit, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Daemon::watch_state(MODULE, cx);
        Daemon::watch_session(cx);
        let payload: Payload = payload(value);
        let search = cx.new(|cx| {
            let mut field = TextField::new(cx);
            field.set_placeholder("Search settings", cx);
            field
        });
        let search_events = cx.subscribe_in(&search, window, |this, _, event, window, cx| {
            this.on_search(event, window, cx)
        });
        let menu_search = cx.new(|cx| {
            let mut entry = Entry::new(window, cx);
            entry.set_live(true);
            entry.set_color(cx.theme().highlight, cx);
            entry
        });
        let menu_events = cx.subscribe_in(&menu_search, window, |this, _, event, window, cx| {
            this.on_menu_search(event, window, cx)
        });
        let font_search = cx.new(|cx| {
            let mut entry = Entry::new(window, cx);
            entry.set_live(true);
            entry.set_color(cx.theme().highlight, cx);
            entry
        });
        let font_events = cx.subscribe_in(&font_search, window, |this, _, event, window, cx| {
            this.on_font_search(event, window, cx)
        });
        let mut panel = Self {
            init,
            settings: Rc::default(),
            version: 0,
            section: String::new(),
            option: String::new(),
            lit: None,
            query: String::new(),
            unfolded: HashSet::new(),
            editing: false,
            editor_seen: false,
            editor_was: false,
            editor: None,
            search,
            skeleton: cx.new(Skeleton::new),
            focus: cx.focus_handle(),
            tabs: cx.focus_handle(),
            focused: false,
            armed: false,
            disarm: None,
            hovered: None,
            body: ScrollHandle::new(),
            places: ScrollHandle::new(),
            offered: HashMap::new(),
            watched: HashSet::new(),
            bounds: Rc::default(),
            more: Rc::default(),
            popup: None,
            menu_search,
            menu_query: String::new(),
            menu_at: None,
            menu_list: ScrollHandle::new(),
            menu_focus: cx.focus_handle(),
            font_search,
            font_query: String::new(),
            fonts: Rc::default(),
            zone_picker: None,
            options: HashMap::new(),
            color: None,
            color_size: Measure::default(),
            pages: Pages::default(),
            _subscriptions: vec![search_events, menu_events, font_events],
        };
        panel.go(&payload.section, &payload.option, window, cx);
        panel
    }

    fn set_payload(&mut self, value: &Value, window: &mut Window, cx: &mut Context<Self>) {
        let payload: Payload = payload(value);
        self.go(&payload.section, &payload.option, window, cx);
    }
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Once it is in the island, so the keys reach the search.
        if !self.focused {
            self.focused = true;
            let focus = self.search.focus_handle(cx);
            window.focus(&focus, cx);
        }
        let t = cx.theme().legible();
        let settings = self.sync_settings(cx);
        self.sync_editor(&settings, cx);
        let loading = settings.sections.is_empty();
        self.skeleton
            .update(cx, |skeleton, cx| skeleton.set_loading(loading, cx));

        let searching = !plan::needle(&self.query).is_empty();
        let page = self.page(&settings).cloned();
        self.sync_pages(page.as_ref(), searching, window, cx);
        let (above, below) = self.offered(page.as_ref(), searching, cx);
        let wanted: Vec<_> = above.iter().chain(&below).cloned().collect();
        self.sync_offered(&wanted, window, cx);

        let screen = self
            .init
            .output
            .as_ref()
            .and_then(|output| Outputs::display(output, cx))
            .map(|display| f32::from(display.bounds().size.height));
        let height = plan::panel_height(f32::from(t.surface_height), f32::from(t.margin), screen);

        let wide = parts::side_width(&settings, &t, window);
        let side = self.side(&settings, page.as_ref(), searching, wide, window, cx);
        let content = self.content(
            &settings,
            page.as_ref(),
            searching,
            &above,
            &below,
            window,
            cx,
        );

        let bounds = self.bounds.clone();
        let mut root = div()
            .id("settings-panel")
            .key_context("SettingsPanel")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .relative()
            .w(px(WIDTH))
            .h(px(height))
            .flex()
            .child(
                canvas(move |at, _, _| bounds.set(at), |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            )
            .child(edge_light("settings-edge").radius(f32::from(t.radius_surface)))
            .child(side)
            .child(div().flex_none().w(px(1.)).my(t.space_large).bg(t.raised))
            .child(content);
        if settings.previewing {
            root = root.child(self.tried(wide, &t));
        }
        if let Some(popup) = self.popup.clone() {
            root = root.children(self.menus(&popup, height, window, cx));
        }
        root
    }
}

impl Panel {
    /// The open page, or what a search found.
    #[allow(clippy::too_many_arguments)]
    fn content(
        &mut self,
        settings: &Settings,
        page: Option<&Section>,
        searching: bool,
        above: &[Offer],
        below: &[Offer],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = cx.theme().legible();
        let header = self.header(settings, page, searching, window, cx);
        // "Trying changes" lies over the page's end.
        let bottom = if settings.previewing {
            t.control_height + t.space_small * 2. + t.space_medium * 2.
        } else {
            px(0.)
        };
        let main = div()
            .relative()
            .flex_1()
            .min_h_0()
            .mt(t.space_medium)
            .mb(bottom);
        let main = match &self.editor {
            Some((editor, _)) if self.editing && !searching => main.child(
                div()
                    .size_full()
                    .px(t.space_huge)
                    .pb(t.space_large)
                    .child(editor.clone()),
            ),
            _ => {
                let parts = match page {
                    _ if searching => self.results(settings, window, cx),
                    Some(page) => self.page_parts(settings, page, above, below, window, cx),
                    None => Vec::new(),
                };
                main.child(
                    scroll_area("settings-body")
                        .track(&self.body)
                        .size_full()
                        .fade_color(t.background)
                        .fade_corner(t.max_radius)
                        .child(
                            div()
                                .w_full()
                                .px(t.space_huge)
                                // Room for the ring on the first thing.
                                .pt(t.space_tiny)
                                .pb(t.space_huge)
                                .flex()
                                .flex_col()
                                .gap(t.space_huge)
                                .on_key_down(cx.listener(Self::on_page_key))
                                .children(parts),
                        ),
                )
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .px(t.space_large)
                        .child(self.skeleton.clone()),
                )
            }
        };
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .child(header)
            .child(main)
            .into_any_element()
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Panel>(MODULE, "Panel");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::shared::tests::state;

    /// The tour's Settings step (`modules/settings/src/tour.rs`) and what
    /// `settings open` sends (`modules/settings/src/lib.rs`, `payload`).
    #[test]
    fn the_payload_parses() {
        let tour: Payload = payload(&json!({ "section": "themes", "option": "" }));
        assert_eq!(tour.section, "themes");
        assert_eq!(tour.option, "");
        let opened: Payload = payload(&json!({
            "output": "DP-1",
            "section": "osd",
            "option": "config.module.osd.timeout_ms"
        }));
        assert_eq!(opened.section, "osd");
        assert_eq!(opened.option, "config.module.osd.timeout_ms");
        assert_eq!(payload::<Payload>(&Value::Null), Payload::default());
    }

    /// An option on two pages is found on the one that shows it.
    #[test]
    fn an_option_row_gets_its_field_as_the_daemon_sent_it() {
        let state = state();
        let field = |section, path| raw_field(Some(&state), section, path);
        let timeout = field("osd", "config.module.osd.timeout_ms").expect("the option");
        assert_eq!(timeout["value"], json!(2500));
        assert_eq!(timeout["kind"], json!("int"));
        let title =
            |section| field(section, "theme.colors.accent").expect("the option")["title"].clone();
        assert_eq!(title("basics"), "Accent color");
        assert_eq!(title("themes"), "Accent");
        assert_eq!(field("osd", "config.module.osd.gone"), None);
        assert_eq!(raw_field(None, "osd", "a"), None);
    }
}
