//! `shell.qml`: the same island on every monitor, the room it keeps free,
//! and the desktop layer under the windows; and on a monitor Mochi made for
//! a module, `MOCHI-<MODULE>`, that module's `Screen` view.
//!
//! The shell diffs the outputs by name whenever they change, opening the
//! windows of a new monitor and closing those of one that went away.

use std::collections::HashMap;
use std::time::Duration;

use gpui::{AnyWindowHandle, App, Global, SharedString, Subscription, WindowHandle};
use mochi_protocol::{Anchor, Mode};
use mochi_ui_kit::daemon::DaemonEvent;
use mochi_ui_kit::outputs::Outputs;
use mochi_ui_kit::{ActiveTheme as _, Daemon, DaemonExt as _};

use crate::Options;
use crate::desktop_window::{self, DesktopWindow, WIDGETS};
use crate::edge_reserve::{self, EdgeReserve};
use crate::island_window::{self, IslandWindow};
use crate::screen_window::{self, ScreenWindow};

/// One real monitor's windows, as they open.
#[derive(Default)]
struct Monitor {
    island: Option<WindowHandle<IslandWindow>>,
    reserve: Option<WindowHandle<EdgeReserve>>,
    desktop: Option<WindowHandle<DesktopWindow>>,
    /// The desktop window is opening or open.
    desktop_wanted: bool,
}

#[derive(Default)]
struct Shell {
    monitors: HashMap<SharedString, Monitor>,
    screens: HashMap<SharedString, Option<WindowHandle<ScreenWindow>>>,
    _subscriptions: Vec<Subscription>,
}

impl Global for Shell {}

/// Open the shell's windows and keep them in line with the outputs.
pub(crate) fn start(options: &Options, cx: &mut App) {
    log::info!("shell directory {:?}", options.shell_dir);
    mochi_ui_kit::text_field::init(cx);
    crate::island::bind_keys(cx);
    let subscriptions = vec![
        Outputs::on_change(cx, sync),
        // The desktop windows come and go with the widgets module.
        Daemon::observe_session(cx, sync),
        Daemon::subscribe(cx, |event, cx| {
            if *event == DaemonEvent::ReloadViews {
                // Builtin views don't change; declarative ones load anew
                // the next time a view is built.
                cx.refresh_windows();
            }
        }),
    ];
    cx.set_global(Shell {
        _subscriptions: subscriptions,
        ..Shell::default()
    });
    sync(cx);
}

/// Opens the windows of new outputs and closes those of gone ones.
fn sync(cx: &mut App) {
    let screens = Outputs::screens(cx);
    let virtuals = Outputs::virtual_screens(cx);
    let widgets = cx.daemon().has_module(WIDGETS);

    let gone: Vec<SharedString> = cx
        .global::<Shell>()
        .monitors
        .keys()
        .filter(|name| !screens.contains(name))
        .cloned()
        .collect();
    for name in gone {
        if let Some(monitor) = cx.global_mut::<Shell>().monitors.remove(&name) {
            log::info!("{name} went away: closing its windows");
            close(monitor.island.map(Into::into), cx);
            close(monitor.reserve.map(Into::into), cx);
            close(monitor.desktop.map(Into::into), cx);
        }
    }
    for name in &screens {
        if !cx.global::<Shell>().monitors.contains_key(name) {
            cx.global_mut::<Shell>()
                .monitors
                .insert(name.clone(), Monitor::default());
            open_monitor(name.clone(), cx);
        }
        let monitor = &cx.global::<Shell>().monitors[name];
        if widgets && !monitor.desktop_wanted {
            open_desktop(name.clone(), cx);
        } else if !widgets && monitor.desktop_wanted {
            let monitor = cx
                .global_mut::<Shell>()
                .monitors
                .get_mut(name)
                .map(|monitor| {
                    monitor.desktop_wanted = false;
                    monitor.desktop.take()
                });
            close(monitor.flatten().map(Into::into), cx);
        }
    }

    let gone: Vec<SharedString> = cx
        .global::<Shell>()
        .screens
        .keys()
        .filter(|name| !virtuals.contains(name))
        .cloned()
        .collect();
    for name in gone {
        if let Some(handle) = cx.global_mut::<Shell>().screens.remove(&name) {
            close(handle.map(Into::into), cx);
        }
    }
    for name in virtuals {
        if cx.global::<Shell>().screens.contains_key(&name) {
            continue;
        }
        let Some(display) = Outputs::display(&name, cx) else {
            continue;
        };
        cx.global_mut::<Shell>().screens.insert(name.clone(), None);
        let task = screen_window::open(name.clone(), display.id(), display.bounds(), cx);
        cx.spawn(async move |cx| match task.await {
            Ok(handle) => cx.update(|cx| match cx.global_mut::<Shell>().screens.get_mut(&name) {
                Some(slot) => *slot = Some(handle),
                None => close(Some(handle.into()), cx),
            }),
            Err(error) => log::warn!("could not open the screen window on {name}: {error}"),
        })
        .detach();
    }
}

fn close(handle: Option<AnyWindowHandle>, cx: &mut App) {
    if let Some(handle) = handle {
        let _ = handle.update(cx, |_, window, _| window.remove_window());
    }
}

/// How far windows stay from the edge, and which edge: from the theme, as
/// the island's window has it at rest.
fn reserve_for(cx: &App) -> (i32, bool) {
    let theme = cx.theme();
    let attached = matches!(theme.mode, Mode::Notch | Mode::Bar);
    let margin = if attached {
        0.
    } else {
        f32::from(theme.margin)
    };
    let zone = margin.round() as i32 + f32::from(theme.idle_height) as i32;
    (zone, theme.anchor == Anchor::Bottom)
}

fn open_monitor(name: SharedString, cx: &mut App) {
    let Some(display) = Outputs::display(&name, cx) else {
        log::warn!("no display named {name}");
        return;
    };
    log::info!("opening the island on {name}");
    let island = mochi_ui_kit::perf::time("opening the island window", Duration::ZERO, || {
        island_window::open(name.clone(), display.id(), display.bounds(), cx)
    });
    let (zone, at_bottom) = reserve_for(cx);
    let width = f32::from(display.bounds().size.width);
    let reserve =
        mochi_ui_kit::perf::time("opening the edge reserve window", Duration::ZERO, || {
            edge_reserve::open(display.id(), width, at_bottom, zone, cx)
        });
    cx.spawn(async move |cx| {
        let island = island.await;
        let reserve = reserve.await;
        cx.update(|cx| {
            let island = match island {
                Ok(handle) => Some(handle),
                Err(error) => {
                    log::warn!("could not open the island on {name}: {error}");
                    None
                }
            };
            let reserve = match reserve {
                Ok(handle) => Some(handle),
                Err(error) => {
                    log::warn!("could not open the edge reserve on {name}: {error}");
                    None
                }
            };
            let Some(monitor) = cx.global_mut::<Shell>().monitors.get_mut(&name) else {
                close(island.map(Into::into), cx);
                close(reserve.map(Into::into), cx);
                return;
            };
            monitor.island = island;
            monitor.reserve = reserve;
            if let (Some(island), Some(reserve)) = (island, reserve) {
                let _ = island.update(cx, |island, _, _| island.set_reserve(reserve));
            }
        });
    })
    .detach();
}

fn open_desktop(name: SharedString, cx: &mut App) {
    let Some(display) = Outputs::display(&name, cx) else {
        return;
    };
    if let Some(monitor) = cx.global_mut::<Shell>().monitors.get_mut(&name) {
        monitor.desktop_wanted = true;
    }
    let task = mochi_ui_kit::perf::time("opening the desktop window", Duration::ZERO, || {
        desktop_window::open(name.clone(), display.id(), display.bounds(), cx)
    });
    cx.spawn(async move |cx| match task.await {
        Ok(handle) => cx.update(
            |cx| match cx.global_mut::<Shell>().monitors.get_mut(&name) {
                Some(monitor) if monitor.desktop_wanted => monitor.desktop = Some(handle),
                _ => close(Some(handle.into()), cx),
            },
        ),
        Err(error) => log::warn!("could not open the desktop window on {name}: {error}"),
    })
    .detach();
}

/// The island of `output` moved to the other edge: its edge reserve moves
/// with it, as a new surface.
pub(crate) fn reopen_reserve(output: &SharedString, at_bottom: bool, zone: i32, cx: &mut App) {
    let Some(display) = Outputs::display(output, cx) else {
        return;
    };
    let old = cx
        .global_mut::<Shell>()
        .monitors
        .get_mut(output)
        .and_then(|monitor| monitor.reserve.take());
    close(old.map(Into::into), cx);
    let width = f32::from(display.bounds().size.width);
    let task = edge_reserve::open(display.id(), width, at_bottom, zone, cx);
    let output = output.clone();
    cx.spawn(async move |cx| {
        let Ok(reserve) = task.await else {
            log::warn!("could not open the edge reserve on {output}");
            return;
        };
        cx.update(|cx| {
            let island = match cx.global_mut::<Shell>().monitors.get_mut(&output) {
                Some(monitor) => {
                    monitor.reserve = Some(reserve);
                    monitor.island
                }
                None => {
                    close(Some(reserve.into()), cx);
                    return;
                }
            };
            if let Some(island) = island {
                let _ = island.update(cx, |island, _, _| island.set_reserve(reserve));
            }
        });
    })
    .detach();
}
