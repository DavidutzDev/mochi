//! `mochi-ui --lock-face`: `lock/LockScreen.qml`, the lock screen as the
//! renderer draws it on mochi-lock's private display. One panel on each
//! monitor, with the widgets arranged for it over the background. It never
//! sees a key: the field shows how many characters mochi-lock holds, from
//! the `lock` state, and what went wrong. Without a layout, a fixed one: the
//! clock, the date and the weather on the left, what's playing and the field
//! on the right, the battery in the corner.
//!
//! The private display has only `wl_shm`, so GPUI draws in software
//! (`docs/gpui-port/lock-spike.md`), and every frame is a full redraw. The
//! face is static: it redraws when the minute turns, when a state it shows
//! changes and when the pointer moves over a button, never in a loop. The
//! only animation is the one-shot fade of the widgets once mochi-lock shows
//! the renderer.
//!
//! The launch contract is Quickshell's as `crates/mochi-lock/src/renderer.rs`
//! starts it: `--path <shell> --no-color` plus `--lock-face`, `WAYLAND_DISPLAY`
//! naming the private display, `MOCHI_SOCKET` the lock's control socket, a
//! cleared environment. The control socket speaks the daemon's protocol:
//! `hello`, `theme`, `modules` and `state` in; `command` out, of which the
//! lock passes on only `lock ready <monitor>` and the media buttons.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use gpui::layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    Animation, AnimationExt as _, AnyElement, App, AppContext as _, Bounds, Context, DisplayId,
    Global, ImageSource, IntoElement, ObjectFit, ParentElement as _, Pixels, Render, RenderImage,
    SharedString, Styled as _, StyledImage as _, Subscription, Task, Window,
    WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind, WindowOptions, div, img,
    point, px,
};
use mochi_ui_kit::button::{Tone, icon_button};
use mochi_ui_kit::clock_time::{self, ClockTime};
use mochi_ui_kit::outputs::Outputs;
use mochi_ui_kit::stacked_time::{Align, stacked_time};
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{
    ActiveTheme as _, AnyMochiView, Daemon, DaemonExt as _, Slot, Value, ViewInit, WindowInfo,
    ease, payload,
};
use serde::Deserialize;

use crate::{Views, build_view};

/// The lock's own state, as mochi-lock's `Lock::push` sends it. The field
/// reads the rest through `lock/Field`.
#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct LockState {
    /// "24" or "12".
    hours: String,
    /// The wallpaper, blurred, for every monitor.
    background: Option<String>,
    /// Each monitor's screenshot, blurred, by monitor.
    backgrounds: Option<HashMap<String, String>>,
}

impl LockState {
    /// What's behind the face on `output`: its own screenshot, or the one
    /// image for every monitor, or nothing.
    fn backdrop(&self, output: &str) -> Option<String> {
        self.backgrounds
            .as_ref()
            .and_then(|backgrounds| backgrounds.get(output))
            .or(self.background.as_ref())
            .filter(|path| !path.is_empty())
            .cloned()
    }
}

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Media {
    title: String,
    artist: String,
    art: String,
    status: String,
    can_previous: bool,
    can_next: bool,
}

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Battery {
    present: bool,
    charging: bool,
    critical: bool,
    level: f64,
}

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Weather {
    current: Option<Current>,
    unit: Option<String>,
}

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Current {
    icon: Option<String>,
    temperature: Option<f64>,
    text: Option<String>,
}

/// The hour as the clock shows it, two digits, on a 12 or 24 hour clock.
fn hour(hour: u32, hours: &str) -> String {
    let shown = if hours == "12" {
        match hour % 12 {
            0 => 12,
            other => other,
        }
    } else {
        hour
    };
    clock_time::pad(shown)
}

/// `Math.round`: halves go up, and never a negative zero.
fn js_round(value: f64) -> f64 {
    (value + 0.5).floor() + 0.
}

/// "21°  Partly cloudy", or `None` without a current reading.
fn weather_line(weather: &Weather) -> Option<(String, String)> {
    let current = weather.current.as_ref()?;
    let unit = weather.unit.as_deref().unwrap_or("°");
    let temperature = format!("{}{unit}", js_round(current.temperature.unwrap_or(0.)));
    let line = match current.text.as_deref() {
        Some(text) if !text.is_empty() => format!("{temperature}  {text}"),
        _ => temperature,
    };
    let icon = current.icon.clone().unwrap_or_else(|| "cloud".into());
    Some((icon, line))
}

/// The cover, when it's a file here: the renderer has no network, and an
/// image that isn't there leaves no gap.
fn art_path(art: &str) -> Option<PathBuf> {
    let path = art.strip_prefix("file://").unwrap_or(art);
    let path = Path::new(path);
    (path.is_absolute() && path.is_file()).then(|| path.to_owned())
}

/// The window's widgets view, `widgets/Desktop`, when the widgets module
/// gave the lock screen a layout and the view is ported.
fn has_layout(cx: &App) -> bool {
    cx.daemon()
        .state(WIDGETS)
        .and_then(|state| state.get("widgets"))
        .and_then(Value::as_array)
        .is_some_and(|widgets| !widgets.is_empty())
}

const WIDGETS: &str = "widgets";
const LOCK: &str = "lock";

// design: LockScreen.qml's numbers
const GUTTER: f32 = 0.07;
const CLOCK_WIDTH: f32 = 0.32;
const CLOCK_HEIGHT: f32 = 0.46;
const SIDE_WIDTH: f32 = 380.;
const SIDE_SHARE: f32 = 0.3;
const ART: f32 = 64.;
const DIM: f32 = 0.45;
/// How far the background reaches past each edge.
const BLEED: f32 = 4.;
/// How long no layout may only mean it's still on its way.
const NO_LAYOUT_WAIT: Duration = Duration::from_millis(300);
/// A frame more, for the widgets' own views, before saying it's drawn.
const SETTLE: Duration = Duration::from_millis(60);

/// The background as it loads: the last one stays up until the next is
/// ready, so a screenshot that comes later replaces it without a flash.
#[derive(Default)]
struct Backdrop {
    /// The path asked for; `None` for no background.
    wanted: Option<String>,
    image: Option<Arc<RenderImage>>,
    /// The wanted path loaded or failed to.
    settled: bool,
    _load: Option<Task<()>>,
}

pub(crate) struct LockFace {
    output: SharedString,
    info: WindowInfo,
    backdrop: Backdrop,
    /// `widgets/Desktop` is registered.
    can_arrange: bool,
    arranged: Option<AnyMochiView>,
    field: Option<AnyMochiView>,
    /// The lock state last handed to the field.
    field_state: Value,
    /// No layout came within [`NO_LAYOUT_WAIT`] of the lock's state.
    waited: bool,
    told: bool,
    _clock: Task<()>,
    /// The no-layout wait, from the lock's first state.
    layout_wait: Option<Task<()>>,
    /// The frame more before saying it's drawn.
    settle: Option<Task<()>>,
}

impl LockFace {
    fn new(output: SharedString, cx: &mut Context<Self>) -> Self {
        for module in [LOCK, "media", "battery", "weather", WIDGETS] {
            Daemon::watch_state(module, cx);
        }
        Daemon::watch_session(cx);
        let can_arrange = cx.try_global::<Views>().is_some_and(|views| {
            views
                .0
                .names()
                .contains(&(WIDGETS.to_owned(), "Desktop".to_owned()))
        });
        Self {
            info: WindowInfo::new(output.clone()),
            output,
            // No background is a settled one.
            backdrop: Backdrop {
                settled: true,
                ..Backdrop::default()
            },
            can_arrange,
            arranged: None,
            field: None,
            field_state: Value::Null,
            waited: false,
            told: false,
            _clock: clock_time::tick_on_turn(cx, false),
            layout_wait: None,
            settle: None,
        }
    }

    /// Loads `wanted` when it's not the background already asked for.
    fn want_backdrop(&mut self, wanted: Option<String>, cx: &mut Context<Self>) {
        if self.backdrop.wanted == wanted {
            return;
        }
        self.backdrop.wanted = wanted.clone();
        let Some(path) = wanted else {
            self.backdrop.settled = true;
            self.backdrop._load = None;
            if let Some(old) = self.backdrop.image.take() {
                cx.drop_image(old, None);
            }
            return;
        };
        self.backdrop.settled = false;
        let decode = cx
            .background_executor()
            .spawn(async move { load_image(Path::new(&path)) });
        self.backdrop._load = Some(cx.spawn(async move |this, cx| {
            let image = decode.await;
            let _ = this.update(cx, |face, cx| {
                match image {
                    Ok(image) => {
                        if let Some(old) = face.backdrop.image.replace(image) {
                            cx.drop_image(old, None);
                        }
                    }
                    Err(error) => log::warn!("can't load the lock screen's background: {error}"),
                }
                face.backdrop.settled = true;
                cx.notify();
            });
        }));
    }

    /// Drawn as it should be: the lock's state here, the background loaded
    /// and the layout built, or the fixed one when none came.
    fn loaded(&self, window: &Window, cx: &App) -> bool {
        cx.daemon().state(LOCK).is_some()
            && self.backdrop.settled
            && (self.arranged.is_some() || self.waited)
            && window.viewport_size().width > px(0.)
    }

    /// Once loaded, a frame more, then tells mochi-lock this monitor is
    /// drawn and fades the widgets in.
    fn tell_when_loaded(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.told || self.settle.is_some() || !self.loaded(window, cx) {
            return;
        }
        let output = self.output.clone();
        self.settle = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SETTLE).await;
            let _ = this.update(cx, |face, cx| {
                if face.told {
                    return;
                }
                face.told = true;
                cx.daemon().command(LOCK, "ready", [output.to_string()]);
                cx.notify();
            });
        }));
    }

    /// Starts the no-layout wait once the lock's state is here.
    fn wait_for_layout(&mut self, cx: &mut Context<Self>) {
        if self.layout_wait.is_some() || cx.daemon().state(LOCK).is_none() {
            return;
        }
        self.layout_wait = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(NO_LAYOUT_WAIT).await;
            let _ = this.update(cx, |face, cx| {
                face.waited = true;
                cx.notify();
            });
        }));
    }

    fn arranged(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyMochiView> {
        if !(self.can_arrange && has_layout(cx)) {
            self.arranged = None;
            return None;
        }
        if self.arranged.is_none() {
            let init = ViewInit {
                module: WIDGETS.into(),
                view: "Desktop".into(),
                slot: Slot::Widget,
                output: Some(self.output.clone()),
                window: self.info.clone(),
            };
            let payload = serde_json::json!({ "output": self.output.as_ref() });
            self.arranged = Some(build_view(
                WIDGETS, "Desktop", &payload, init, window, cx,
            ));
        }
        self.arranged.clone()
    }

    /// `lock/Field`, with the lock's state when it changed.
    fn field(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyMochiView {
        let state = cx.daemon().state(LOCK).cloned().unwrap_or(Value::Null);
        match &self.field {
            Some(field) => {
                let field = field.clone();
                if state != self.field_state {
                    field.set_payload(&state, window, cx);
                    self.field_state = state;
                }
                field
            }
            None => {
                let init = ViewInit {
                    module: LOCK.into(),
                    view: "Field".into(),
                    slot: Slot::Widget,
                    output: Some(self.output.clone()),
                    window: self.info.clone(),
                };
                let field = build_view(LOCK, "Field", &state, init, window, cx);
                self.field_state = state;
                self.field = Some(field.clone());
                field
            }
        }
    }

    /// The layout when there's none arranged.
    fn fixed(&mut self, lock: &LockState, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let field = self.field(window, cx);
        let t = cx.theme().clone();
        let size = window.viewport_size();
        let (width, height) = (f32::from(size.width), f32::from(size.height));
        let gutter = (width * GUTTER).round();

        let now = ClockTime::here().parts();
        let weather: Weather = payload_of("weather", cx);
        let media: Media = payload_of("media", cx);
        let battery: Battery = payload_of("battery", cx);

        let clock = div()
            .flex()
            .flex_col()
            .gap(t.space_large)
            .child(
                stacked_time(
                    "lock-time",
                    hour(now.hours, &lock.hours),
                    clock_time::pad(now.minutes),
                )
                .size((width * CLOCK_WIDTH).round(), (height * CLOCK_HEIGHT).round())
                .align(Align::Left)
                .animated(false),
            )
            .child(
                t.text(now.format("dddd d MMMM"))
                    .text_size(t.text_headline)
                    .font_weight(t.weight_label),
            )
            .when_some(weather_line(&weather), |el, (icon, line)| {
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(t.space_small)
                        .child(
                            symbol(icon)
                                .size(f32::from(t.text_headline))
                                .color(t.muted),
                        )
                        .child(t.text(line).text_size(t.text_title).text_color(t.muted)),
                )
            });

        let side_width = SIDE_WIDTH.min(width * SIDE_SHARE);
        let side = div()
            .w(px(side_width))
            .flex()
            .flex_col()
            .gap(t.space_huge)
            .when(!media.title.is_empty(), |el| el.child(playing(&media, cx)))
            .child(div().w_full().flex().flex_col().child(field));

        div()
            .absolute()
            .size_full()
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px(gutter))
                    .flex()
                    .items_center()
                    .child(clock),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .right(px(gutter))
                    .flex()
                    .items_center()
                    .child(side),
            )
            .when(battery.present, |el| {
                let icon = if battery.charging {
                    "battery_charging_full"
                } else {
                    "battery_full"
                };
                el.child(
                    div()
                        .absolute()
                        .top(t.space_huge)
                        .right(t.space_huge)
                        .flex()
                        .items_center()
                        .gap(t.space_tiny)
                        .child(
                            symbol(icon)
                                .size(f32::from(t.text_title))
                                .color(if battery.critical { t.danger } else { t.muted }),
                        )
                        .child(
                            t.text(format!("{}%", js_round(battery.level)))
                                .text_color(t.muted),
                        ),
                )
            })
            .into_any_element()
    }
}

fn payload_of<T: serde::de::DeserializeOwned + Default>(module: &str, cx: &App) -> T {
    cx.daemon().state(module).map(payload).unwrap_or_default()
}

/// What's playing, with its buttons, which go to the lock as commands it
/// lets through.
fn playing(media: &Media, cx: &App) -> impl IntoElement {
    let t = cx.theme();
    let send = |action: &'static str| {
        move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
            cx.daemon().command("media", action, Vec::<String>::new());
        }
    };
    let pause = media.status == "playing";
    div()
        .w_full()
        .flex_none()
        .h(t.space_medium * 2. + px(ART))
        .p(t.space_medium)
        .rounded(t.radius_surface)
        .bg(t.surface)
        .flex()
        .items_center()
        .gap(t.space_medium)
        .when_some(art_path(&media.art), |el, path| {
            el.child(
                img(ImageSource::from(path))
                    .flex_none()
                    .size(px(ART))
                    .object_fit(ObjectFit::Cover),
            )
        })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.)) // design: LockScreen.qml's spacing
                .child(
                    t.text(media.title.clone())
                        .font_weight(t.weight_title)
                        .overflow_hidden()
                        .text_ellipsis(),
                )
                .child(
                    t.text(media.artist.clone())
                        .text_size(t.text_caption)
                        .text_color(t.muted)
                        .overflow_hidden()
                        .text_ellipsis(),
                ),
        )
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .when(media.can_previous, |el| {
                    el.child(icon_button("lock-previous", "previous").on_click(send("previous")))
                })
                .child(
                    icon_button("lock-play", if pause { "pause" } else { "play" })
                        .tone(Tone::Accent)
                        .on_click(send("play-pause")),
                )
                .when(media.can_next, |el| {
                    el.child(icon_button("lock-next", "next").on_click(send("next")))
                }),
        )
}

/// A PNG or JPEG as GPUI draws it, in BGRA.
fn load_image(path: &Path) -> anyhow::Result<Arc<RenderImage>> {
    let mut pixels = image::open(path)?.to_rgba8();
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Ok(Arc::new(RenderImage::new(vec![image::Frame::new(pixels)])))
}

impl Render for LockFace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let lock: LockState = payload_of(LOCK, cx);
        self.want_backdrop(lock.backdrop(&self.output), cx);
        self.wait_for_layout(cx);
        let arranged = self.arranged(window, cx);
        self.tell_when_loaded(window, cx);

        let viewport = window.viewport_size();
        let t = cx.theme().clone();
        let content = match arranged {
            Some(view) => div().absolute().size_full().child(view).into_any_element(),
            None => self.fixed(&lock, window, cx),
        };
        // The widgets fade in over the background once mochi-lock shows
        // this renderer, which until then shows the same background alone.
        let content = if !self.told {
            div().absolute().size_full().opacity(0.).child(content).into_any_element()
        } else if t.fade_in.is_zero() {
            content
        } else {
            div()
                .absolute()
                .size_full()
                .child(content)
                .with_animation(
                    "lock-shown",
                    Animation::new(t.fade_in).with_easing(ease::out_cubic),
                    |el, shown| el.opacity(shown),
                )
                .into_any_element()
        };

        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(t.background)
            .font_family(t.font_family.clone())
            .text_color(t.foreground)
            .when_some(self.backdrop.image.clone(), |el, image| {
                el.child(
                    // design: past the edges by BLEED, so the scaled image's own
                    // soft border never shows as a dark line along the screen's.
                    img(ImageSource::Render(image))
                        .absolute()
                        .top(px(-BLEED))
                        .left(px(-BLEED))
                        .w(viewport.width + px(2. * BLEED))
                        .h(viewport.height + px(2. * BLEED))
                        .object_fit(ObjectFit::Cover),
                )
            })
            .when(self.backdrop.wanted.is_some(), |el| {
                el.child(
                    div()
                        .absolute()
                        .size_full()
                        .bg(t.background.opacity(DIM)),
                )
            })
            .child(content)
    }
}

/// The lock face's windows, by output.
#[derive(Default)]
struct Faces {
    windows: HashMap<SharedString, Option<WindowHandle<LockFace>>>,
    _subscriptions: Vec<Subscription>,
}

impl Global for Faces {}

/// Open a face on every monitor of the private display, and keep them in
/// line with its outputs.
pub(crate) fn start(cx: &mut App) {
    let subscriptions = vec![Outputs::on_change(cx, sync)];
    cx.set_global(Faces {
        _subscriptions: subscriptions,
        ..Faces::default()
    });
    sync(cx);
}

fn sync(cx: &mut App) {
    let names: Vec<SharedString> = Outputs::names(cx).to_vec();
    let gone: Vec<SharedString> = cx
        .global::<Faces>()
        .windows
        .keys()
        .filter(|name| !names.contains(name))
        .cloned()
        .collect();
    for name in gone {
        if let Some(Some(handle)) = cx.global_mut::<Faces>().windows.remove(&name) {
            let _ = handle.update(cx, |_, window, _| window.remove_window());
        }
    }
    for name in names {
        if cx.global::<Faces>().windows.contains_key(&name) {
            continue;
        }
        let Some(display) = Outputs::display(&name, cx) else {
            continue;
        };
        log::info!("opening the lock face on {name}");
        cx.global_mut::<Faces>().windows.insert(name.clone(), None);
        let task = open(name.clone(), display.id(), display.bounds(), cx);
        cx.spawn(async move |cx| match task.await {
            Ok(handle) => cx.update(|cx| match cx.global_mut::<Faces>().windows.get_mut(&name) {
                Some(slot) => *slot = Some(handle),
                None => {
                    let _ = handle.update(cx, |_, window, _| window.remove_window());
                }
            }),
            Err(error) => log::warn!("could not open the lock face on {name}: {error}"),
        })
        .detach();
    }
}

/// A panel over the whole monitor, with no keyboard: the private display
/// has none to give, and sets the size itself.
fn open(
    output: SharedString,
    display: DisplayId,
    bounds: Bounds<Pixels>,
    cx: &mut App,
) -> Task<anyhow::Result<WindowHandle<LockFace>>> {
    let options = WindowOptions {
        titlebar: None,
        display_id: Some(display),
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin: point(px(0.), px(0.)),
            size: bounds.size,
        })),
        window_background: WindowBackgroundAppearance::Opaque,
        focus: false,
        show: true,
        kind: WindowKind::LayerShell(LayerShellOptions {
            namespace: "mochi-lock".into(),
            layer: Layer::Overlay,
            anchor: Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT,
            exclusive_zone: Some(px(-1.)),
            keyboard_interactivity: KeyboardInteractivity::None,
            ..Default::default()
        }),
        // Never the active window: without this gpui would hold it to 30
        // frames a second.
        inactive_frame_interval: None,
        ..Default::default()
    };
    cx.open_window(options, move |_, cx| cx.new(|cx| LockFace::new(output, cx)))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The state `Lock::push` in `crates/mochi-lock/src/lock.rs` sends.
    #[test]
    fn the_lock_state_parses_and_picks_a_backdrop() {
        let state: LockState = payload(&json!({
            "typed": 0,
            "phase": "typing",
            "wait": 0,
            "message": null,
            "capsLock": false,
            "failures": 0,
            "user": "mochi",
            "hours": "12",
            "background": "/tmp/blurred.png",
            "backgrounds": { "DP-1": "/tmp/shot-DP-1.png" },
        }));
        assert_eq!(state.hours, "12");
        assert_eq!(state.backdrop("DP-1").as_deref(), Some("/tmp/shot-DP-1.png"));
        assert_eq!(state.backdrop("HDMI-A-1").as_deref(), Some("/tmp/blurred.png"));
        // Before the screenshots, `backgrounds` is null.
        let early: LockState = payload(&json!({ "background": null, "backgrounds": null }));
        assert_eq!(early.backdrop("DP-1"), None);
    }

    #[test]
    fn hours_follow_the_clock_setting() {
        assert_eq!(hour(0, "24"), "00");
        assert_eq!(hour(9, "24"), "09");
        assert_eq!(hour(0, "12"), "12");
        assert_eq!(hour(13, "12"), "01");
        assert_eq!(hour(12, "12"), "12");
        assert_eq!(hour(23, ""), "23");
    }

    /// The weather module's state, as `modules/weather/src/tour.rs` has it.
    #[test]
    fn the_weather_line() {
        let weather: Weather = payload(&json!({
            "unit": "°C",
            "current": { "icon": "partly_cloudy_day", "temperature": 21.6, "text": "Partly cloudy" },
        }));
        assert_eq!(
            weather_line(&weather),
            Some(("partly_cloudy_day".into(), "22°C  Partly cloudy".into()))
        );
        let bare: Weather = payload(&json!({ "current": { "temperature": -0.4 } }));
        assert_eq!(weather_line(&bare), Some(("cloud".into(), "0°".into())));
        assert_eq!(weather_line(&Weather::default()), None);
    }

    #[test]
    fn media_and_battery_parse() {
        let media: Media = payload(&json!({
            "title": "Song", "artist": "Band", "art": "https://example.com/a.png",
            "status": "playing", "can_previous": true, "can_next": false,
        }));
        assert_eq!(media.title, "Song");
        assert!(media.can_previous && !media.can_next);
        assert_eq!(art_path(&media.art), None);
        let battery: Battery = payload(&json!({
            "present": true, "charging": false, "critical": true, "level": 7.6,
        }));
        assert!(battery.present && battery.critical);
        assert_eq!(js_round(battery.level), 8.);
        assert_eq!(js_round(-2.5), -2.);
    }
}
