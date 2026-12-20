//! The tabs the clock panel and the Clock page share, as QML's `Loader`
//! with one `Component` per tab: the current one is built when it's picked
//! and dropped when another is, and gets the clock module's state (and
//! Today the weather module's) as it changes.

use gpui::{
    AnyView, AppContext as _, Context, Entity, IntoElement, Render, SharedString, Styled as _,
    Subscription, Window, div,
};
use mochi_ui_kit::{Value, payload};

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
    Calendar(Entity<crate::calendar::Calendar>),
    Focus(Entity<crate::focus::Focus>),
    Stopwatch(Entity<crate::stopwatch::Stopwatch>),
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
            Some(Built::Calendar(calendar)) => {
                calendar.update(cx, |calendar, cx| calendar.update(&inputs.state, cx));
                calendar.clone().into()
            }
            Some(Built::Stopwatch(stopwatch)) => {
                stopwatch.update(cx, |stopwatch, cx| stopwatch.update(&inputs.state, cx));
                stopwatch.clone().into()
            }
            Some(Built::Focus(focus)) => focus.clone().into(),
            // Built just above.
            None => cx.new(|_| Blank).into(),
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
            // Each gets the clock module's state; Calendar also `adding`,
            // and Focus nothing.
            "calendar" => {
                let adding = self.adding;
                Built::Calendar(
                    cx.new(|cx| crate::calendar::Calendar::new(&inputs.state, adding, window, cx)),
                )
            }
            "timer" => Built::Focus(cx.new(|cx| crate::focus::Focus::new(window, cx))),
            "stopwatch" => {
                Built::Stopwatch(cx.new(|cx| crate::stopwatch::Stopwatch::new(&inputs.state, cx)))
            }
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

/// Nothing: what would show before a tab is built, which never outlasts
/// the line that builds it.
struct Blank;

impl Render for Blank {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full()
    }
}
