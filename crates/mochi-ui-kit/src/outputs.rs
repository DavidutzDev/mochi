//! The outputs gpui knows, by name, split like `Daemon.screens` and
//! `Daemon.virtualScreens`: real monitors get an island, and the monitors
//! Mochi makes itself, named `MOCHI-<MODULE>` (the share module's switchable
//! screen), get a screen window instead.
//!
//! [`init`] keeps the [`Outputs`] global current on every display change and
//! notifies whoever watches it.

use std::rc::Rc;

use gpui::{
    App, AppContext as _, Context, Entity, Global, PlatformDisplay, SharedString, Subscription,
};

/// The prefix of the outputs Mochi makes itself.
pub const VIRTUAL_PREFIX: &str = "MOCHI-";

/// Whether `name` is an output Mochi made itself (`Daemon.isVirtual`).
pub fn is_virtual(name: &str) -> bool {
    name.starts_with(VIRTUAL_PREFIX)
}

/// Every output gpui reports a name for, in gpui's order. That order is not
/// stable between runs: match outputs by name, never by index.
#[derive(Debug, Default)]
pub struct Outputs {
    names: Vec<SharedString>,
    changed: Option<Entity<Changed>>,
    _observer: Option<Subscription>,
}

/// Notified when the outputs change. Observe it through [`Outputs::watch`].
#[derive(Debug, Default)]
pub struct Changed;

impl Global for Outputs {}

impl Outputs {
    /// Every output's name.
    pub fn names(cx: &App) -> &[SharedString] {
        cx.try_global::<Self>()
            .map_or(&[], |outputs| &outputs.names)
    }

    /// The real monitors (`Daemon.screens`).
    pub fn screens(cx: &App) -> Vec<SharedString> {
        Self::names(cx)
            .iter()
            .filter(|name| !is_virtual(name))
            .cloned()
            .collect()
    }

    /// The outputs Mochi made (`Daemon.virtualScreens`).
    pub fn virtual_screens(cx: &App) -> Vec<SharedString> {
        Self::names(cx)
            .iter()
            .filter(|name| is_virtual(name))
            .cloned()
            .collect()
    }

    /// The display named `name`, to open a window on.
    pub fn display(name: &str, cx: &App) -> Option<Rc<dyn PlatformDisplay>> {
        cx.displays()
            .into_iter()
            .find(|display| display.name().is_some_and(|have| have == name))
    }

    /// Re-render `V` whenever the outputs change.
    pub fn watch<V: 'static>(cx: &mut Context<V>) {
        let changed = changed(cx);
        cx.observe(&changed, |_, _, cx| cx.notify()).detach();
    }

    /// Run `f` whenever the outputs change, for as long as the subscription
    /// is kept.
    pub fn on_change(cx: &mut App, f: impl Fn(&mut App) + 'static) -> Subscription {
        let changed = changed(cx);
        cx.observe(&changed, move |_, cx| f(cx))
    }
}

fn changed(cx: &mut App) -> Entity<Changed> {
    if let Some(changed) = cx.default_global::<Outputs>().changed.clone() {
        return changed;
    }
    let changed = cx.new(|_| Changed);
    cx.global_mut::<Outputs>().changed = Some(changed.clone());
    changed
}

/// Read the outputs now and on every display change.
pub fn init(cx: &mut App) {
    let observer = cx.observe_displays(|_, cx| refresh(cx));
    cx.default_global::<Outputs>()._observer = Some(observer);
    refresh(cx);
}

fn refresh(cx: &mut App) {
    let names: Vec<SharedString> = cx
        .displays()
        .into_iter()
        .filter_map(|display| display.name())
        .collect();
    if cx.default_global::<Outputs>().names == names {
        return;
    }
    log::info!("outputs: {names:?}");
    cx.global_mut::<Outputs>().names = names;
    let changed = changed(cx);
    changed.update(cx, |_, cx| cx.notify());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mochi_outputs_are_virtual() {
        assert!(is_virtual("MOCHI-SHARE"));
        assert!(!is_virtual("DP-1"));
        assert!(!is_virtual("HEADLESS-1"));
        assert!(!is_virtual(""));
    }
}
