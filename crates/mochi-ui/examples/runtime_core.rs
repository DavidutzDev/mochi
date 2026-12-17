//! Exercises the kit's runtime core (unit W0-B) on a live compositor and
//! daemon: the theme with the shell's fonts, the daemon client, `Transition`,
//! `Ticker` and the outputs.
//!
//! ```sh
//! . /tmp/mg-NAME/env      # a tools/ui session with mochid running
//! target/debug/examples/runtime_core /tmp/mg-NAME/mochi/shell HEADLESS-1
//! ```
//!
//! It opens a layer surface at the top left of the output, connects to
//! `$MOCHI_SOCKET`, and shows what the daemon said, every color role, a bar
//! that eases between two widths every 1.5 s with `t.overshoot()`, and dots
//! that drift with a `Ticker`. From 6 s to 9 s the window says it can't be
//! seen, which stops the ticker and the bar. It prints how many times it
//! rendered each second, and sends `command nope x` once ready, which the
//! daemon answers with an error the log shows.

#![allow(clippy::print_stdout)]

use std::path::PathBuf;
use std::time::Duration;

use gpui::layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions};
use gpui::{
    App, Bounds, Context, FontWeight, IntoElement, Render, SharedString, Window,
    WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, div, point, prelude::*,
    px, size,
};
use mochi_ui_kit::daemon::{Daemon, DaemonEvent, DaemonExt as _};
use mochi_ui_kit::outputs::Outputs;
use mochi_ui_kit::theme::ActiveTheme as _;
use mochi_ui_kit::{Ticker, TransitionExt as _, WindowInfo, payload};
use serde::Deserialize;

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Clock {
    world: Vec<String>,
    hours: String,
}

struct Probe {
    info: WindowInfo,
    wide: bool,
    ticker: Ticker,
    renders: u32,
}

impl Probe {
    fn new(info: WindowInfo, cx: &mut Context<Self>) -> Self {
        Daemon::watch_session(cx);
        Daemon::watch_activity(&info.output, cx);
        Daemon::watch_bubbles(cx);
        Daemon::watch_state("clock", cx);
        Outputs::watch(cx);
        cx.spawn(async move |this, cx| {
            let mut second = 0u32;
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
                second += 1;
                let alive = this.update(cx, |this, cx| {
                    if second.is_multiple_of(3) && this.info.visible() {
                        this.wide = !this.wide;
                        cx.notify();
                    }
                    if second.is_multiple_of(2) {
                        println!(
                            "t={}s renders={} visible={} tickers={}",
                            second / 2,
                            this.renders,
                            this.info.visible(),
                            mochi_ui_kit::ticker::running(cx)
                        );
                        this.renders = 0;
                    }
                    match second {
                        12 => this.info.set_visible(false),
                        18 => this.info.set_visible(true),
                        _ => {}
                    }
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
        Self {
            info,
            wide: false,
            ticker: Ticker::new(),
            renders: 0,
        }
    }
}

impl Render for Probe {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.renders += 1;
        let shows = cx.daemon().shows(&self.info) && !cx.theme().reduced_motion;
        self.ticker.set_running(shows, cx);
        let now = self.ticker.now(cx);

        let t = cx.theme().clone();
        let daemon = cx.daemon();
        let activity: SharedString = daemon
            .activity_for(&self.info.output)
            .map_or("nothing".into(), |a| {
                format!("{}/{}", a.module, a.view).into()
            });
        let clock: Clock = payload(daemon.state("clock").unwrap_or(&serde_json::Value::Null));
        let lines: Vec<SharedString> = vec![
            format!(
                "{} mochid {} on {}",
                if daemon.ready() {
                    "ready,"
                } else {
                    "waiting for"
                },
                daemon.version().unwrap_or("?"),
                self.info.output
            )
            .into(),
            format!(
                "{} modules, {} contributions, {} bubbles",
                daemon.modules().len(),
                daemon.contributions().len(),
                daemon.bubbles().len()
            )
            .into(),
            format!("island: {activity}").into(),
            format!("clock: {} h, world {:?}", clock.hours, clock.world).into(),
            format!(
                "screens {:?}, font {}, symbols {}",
                Daemon::screens(cx),
                t.font_family,
                t.has_symbols
            )
            .into(),
        ];

        let roles = [
            t.surface,
            t.raised,
            t.highlight,
            t.foreground,
            t.muted,
            t.accent,
            t.on_accent,
            t.danger,
            t.success,
            t.border,
            t.shadow,
        ];
        let width = if self.wide { px(400.) } else { px(60.) };
        let dots = (0..12).map(|i| {
            let phase = now / 1000. * 3. + f64::from(i) * 0.5;
            let lift = (phase.sin() * 8.) as f32;
            div()
                .size(px(8.))
                .rounded_full()
                .bg(t.accent)
                .mt(px(10. + lift))
        });

        div()
            .size_full()
            .bg(t.background)
            .rounded(t.radius_surface)
            .p(t.space_large)
            .flex()
            .flex_col()
            .gap(t.space_small)
            .font_family(t.font_family.clone())
            .text_color(t.foreground)
            .text_size(t.text_body)
            .child(
                div()
                    .flex()
                    .gap(t.space_small)
                    .items_center()
                    .child(
                        div()
                            .font_family(t.symbol_family.clone())
                            .text_size(t.text_headline)
                            .text_color(t.accent)
                            .child("bolt"),
                    )
                    .child(
                        div()
                            .text_size(t.text_title)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Runtime core"),
                    ),
            )
            .children(lines.into_iter().map(|line| div().child(line)))
            .child(
                div().flex().gap(t.space_tiny).children(
                    roles.map(|role| div().size(px(20.)).rounded(t.radius_control).bg(role)),
                ),
            )
            .child(div().h(px(10.)).rounded_full().bg(t.accent).transition(
                "bar",
                width,
                t.duration(700.),
                t.overshoot(),
                |el, w| el.w(w),
            ))
            .child(div().flex().gap(t.space_small).h(px(28.)).children(dots))
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let shell_dir = args.next().map(PathBuf::from);
    let wanted = args.next();
    let _ = tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .without_time()
        .try_init();
    gpui_platform::application().run(move |cx: &mut App| {
        mochi_ui_kit::theme::init(shell_dir.as_deref(), cx);
        mochi_ui_kit::outputs::init(cx);
        let socket = std::env::var_os("MOCHI_SOCKET").map(PathBuf::from);
        mochi_ui_kit::daemon::connect(socket.as_deref(), cx);
        Daemon::subscribe(cx, |event, cx| {
            println!("event {event:?}");
            if matches!(event, DaemonEvent::Ready { .. }) {
                cx.daemon().command("nope", "x", Vec::<String>::new());
            }
        })
        .detach();

        let output: SharedString = wanted
            .clone()
            .map(SharedString::from)
            .or_else(|| Outputs::screens(cx).first().cloned())
            .unwrap_or_default();
        let display = Outputs::display(&output, cx).map(|display| display.id());
        println!("outputs {:?}, opening on {output}", Outputs::names(cx));
        let options = WindowOptions {
            titlebar: None,
            display_id: display,
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(0.), px(0.)),
                size: size(px(560.), px(300.)),
            })),
            window_background: WindowBackgroundAppearance::Transparent,
            kind: WindowKind::LayerShell(LayerShellOptions {
                namespace: "mochi-runtime-core".into(),
                anchor: Anchor::TOP | Anchor::LEFT,
                layer: Layer::Top,
                margin: Some((px(40.), px(0.), px(0.), px(40.))),
                keyboard_interactivity: KeyboardInteractivity::None,
                ..Default::default()
            }),
            ..Default::default()
        };
        let info = WindowInfo::new(output);
        let opened = cx.open_window(options, move |_, cx| cx.new(|cx| Probe::new(info, cx)));
        cx.spawn(async move |cx| {
            if let Err(error) = opened.await {
                println!("could not open the window: {error}");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
    });
}
