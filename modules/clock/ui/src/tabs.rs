//! The tabs the clock panel and the Clock page share, as QML's `Loader`
//! with one `Component` per tab: the current one is built when it's picked
//! and dropped when another is, and gets the clock module's state (and
//! Today the weather module's) as it changes.
//!
//! Calendar, Focus and Stopwatch belong to unit U10b. Until their views
//! land, [`Tabs`] shows a "not ported" marker for them in debug builds, as
//! the registry does for a missing view; see [`Tabs::build`] for where they
//! go.

use gpui::{
    AnyView, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render,
    SharedString, Styled as _, Subscription, Window, div, px,
};
use mochi_ui_kit::{ActiveTheme as _, Value, payload};

use crate::state::{Clock, Weather};
use crate::today::{Today, TodayEvent};
use crate::world::World;

/// The room every tab gets: the calendar's six weeks and the day beside
/// them, the tallest of the five.
pub(crate) const ROOM: f32 = 340.; // design: Panel.qml's and Page.qml's room

/// What the tabs read: the clock module's state, the weather module's and
/// whether it runs.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Inputs {
    pub state: Value,
    pub weather: Option<Weather>,
    pub weather_on: bool,
}

enum Built {
    Today(Entity<Today>),
    World(Entity<World>),
    /// A tab another unit ports.
    Other(AnyView),
}

/// A view that hosts the tabs.
pub(crate) trait HostsTabs: Sized + 'static {
    fn tabs(&mut self) -> &mut Tabs;
}

pub(crate) struct Tabs {
    tab: SharedString,
    /// Today's "Add a reminder" opens the calendar on today, ready to type.
    adding: bool,
    built: Option<(SharedString, Built)>,
    _events: Option<Subscription>,
}

impl Tabs {
    pub(crate) fn new(tab: impl Into<SharedString>) -> Self {
        Self {
            tab: tab.into(),
            adding: false,
            built: None,
            _events: None,
        }
    }

    pub(crate) fn tab(&self) -> &str {
        &self.tab
    }

    /// Picks a tab, like `pick(id)` in Panel.qml and Page.qml.
    pub(crate) fn pick(&mut self, id: &str) {
        if id != "calendar" {
            self.adding = false;
        }
        self.tab = SharedString::from(id.to_owned());
    }

    /// The current tab's view, built when it changed, with the latest
    /// inputs. `known` lists the host's tab ids; any other is Today.
    pub(crate) fn view<V: HostsTabs>(
        &mut self,
        known: &[&str],
        inputs: &Inputs,
        window: &mut Window,
        cx: &mut Context<V>,
    ) -> AnyView {
        let tab: SharedString = if known.contains(&self.tab.as_ref()) {
            self.tab.clone()
        } else {
            "today".into()
        };
        let clock: Clock = payload(&inputs.state);
        if self.built.as_ref().is_none_or(|(built, _)| *built != tab) {
            let built = self.build(&tab, &clock, inputs, window, cx);
            self.built = Some((tab, built));
        }
        match self.built.as_ref().map(|(_, built)| built) {
            Some(Built::Today(today)) => {
                today.update(cx, |today, cx| {
                    today.update(&clock, inputs.weather.as_ref(), inputs.weather_on, cx);
                });
                today.clone().into()
            }
            Some(Built::World(world)) => {
                world.update(cx, |world, cx| world.update(&inputs.state, window, cx));
                world.clone().into()
            }
            Some(Built::Other(view)) => view.clone(),
            None => cx.new(|_| Pending("Today".into())).into(),
        }
    }

    fn build<V: HostsTabs>(
        &mut self,
        tab: &str,
        clock: &Clock,
        inputs: &Inputs,
        window: &mut Window,
        cx: &mut Context<V>,
    ) -> Built {
        self._events = None;
        match tab {
            "world" => Built::World(cx.new(|cx| World::new(&inputs.state, window, cx))),
            // U10b's tabs. Each gets the clock module's state; Calendar
            // also `adding` (`self.adding`), and Focus nothing. Replace the
            // marker with the view's entity, like World's above.
            "calendar" => Built::Other(cx.new(|_| Pending("Calendar".into())).into()),
            "timer" => Built::Other(cx.new(|_| Pending("Focus".into())).into()),
            "stopwatch" => Built::Other(cx.new(|_| Pending("Stopwatch".into())).into()),
            _ => {
                let today = cx.new(|cx| {
                    Today::new(clock.clone(), inputs.weather.clone(), inputs.weather_on, cx)
                });
                self._events = Some(cx.subscribe(
                    &today,
                    |host: &mut V, _, event, cx| match event {
                        TodayEvent::AddReminder => {
                            let tabs = host.tabs();
                            tabs.adding = true;
                            tabs.pick("calendar");
                            cx.notify();
                        }
                    },
                ));
                Built::Today(today)
            }
        }
    }
}

/// A tab not ported yet: its name in debug builds, as the registry's
/// placeholder; nothing in release builds.
struct Pending(SharedString);

impl Render for Pending {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let root = div().size_full();
        if cfg!(debug_assertions) {
            root.flex().items_center().justify_center().child(
                // design: a debug-only marker, like the registry's
                div()
                    .px(px(8.))
                    .py(px(4.))
                    .bg(gpui::rgba(0x80202aee))
                    .text_color(gpui::white())
                    .text_size(px(12.))
                    .font_family(t.font_family.clone())
                    .child(format!("not ported: clock/{}", self.0)),
            )
        } else {
            root
        }
    }
}
