//! Shows one output inside a GPUI layer surface on another, through the
//! kit's `screencopy_view`: live on the left (capped at 30 frames a second,
//! downscaled to 640x360), frozen on the right. A second surface animates
//! on the copied output so the stream always has damage. Every second it
//! prints the frames shown and the process's resident memory, which should
//! stay flat because each replaced frame goes through `cx.drop_image`.
//!
//! ```sh
//! . /tmp/mg-NAME/env
//! target/debug/examples/screencopy_view HEADLESS-1 HEADLESS-2 20
//! ```

#![allow(clippy::print_stdout)]

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use gpui::layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions};
use gpui::{
    App, Bounds, Context, DisplayId, Entity, Hsla, IntoElement, Render, Window,
    WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, div, hsla, point,
    prelude::*, px, rgb, size,
};
use mochi_ui_kit::screencopy::{Screencopy, Source, screencopy_view, screencopy_view_of};

fn options(display: Option<DisplayId>, width: f32, height: f32) -> WindowOptions {
    WindowOptions {
        titlebar: None,
        display_id: display,
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin: point(px(0.), px(0.)),
            size: size(px(width), px(height)),
        })),
        window_background: WindowBackgroundAppearance::Opaque,
        kind: WindowKind::LayerShell(LayerShellOptions {
            namespace: "mochi-screencopy-test".into(),
            anchor: Anchor::TOP | Anchor::LEFT,
            layer: Layer::Top,
            keyboard_interactivity: KeyboardInteractivity::None,
            ..Default::default()
        }),
        ..Default::default()
    }
}

/// Resident memory in kB, from /proc.
fn rss() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .unwrap_or_default()
        .lines()
        .find_map(|line| line.strip_prefix("VmRSS:"))
        .and_then(|rest| rest.trim().trim_end_matches("kB").trim().parse().ok())
        .unwrap_or_default()
}

/// A bar sweeping across the copied output, redrawn every frame.
struct Animator {
    started: Instant,
    renders: Arc<AtomicU64>,
}

impl Render for Animator {
    fn render(&mut self, window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        window.request_animation_frame();
        self.renders.fetch_add(1, Ordering::Relaxed);
        let t = self.started.elapsed().as_secs_f32();
        let x = (t * 400.) % 1180.;
        let hue = (t * 0.1) % 1.;
        div()
            .size_full()
            .bg(hsla(hue, 0.5, 0.25, 1.))
            .child(
                div()
                    .absolute()
                    .left(px(x))
                    .top(px(200.))
                    .w(px(100.))
                    .h(px(320.))
                    .bg(rgb(0xf0c040)),
            )
            .child(
                div()
                    .absolute()
                    .left(px(40.))
                    .top(px(40.))
                    .size(px(160.))
                    .bg(rgb(0x40c0f0)),
            )
    }
}

struct Demo {
    source: Source,
    live: Entity<Screencopy>,
}

impl Render for Demo {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let frame: Hsla = rgb(0x11131a).into();
        div()
            .size_full()
            .bg(rgb(0x303446))
            .flex()
            .gap(px(40.))
            .p(px(40.))
            .child(
                screencopy_view_of(self.live.clone())
                    .w(px(640.))
                    .h(px(360.))
                    .bg(frame),
            )
            .child(
                screencopy_view(self.source.clone())
                    .w(px(640.))
                    .h(px(360.))
                    .bg(frame),
            )
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let shown_on = args.first().cloned().unwrap_or_else(|| "HEADLESS-1".into());
    let copied = args.get(1).cloned().unwrap_or_else(|| "HEADLESS-2".into());
    let seconds: u64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(10);

    gpui_platform::application().run(move |cx: &mut App| {
        let find = |name: &str| {
            cx.displays()
                .iter()
                .find(|display| display.name().as_deref() == Some(name))
                .map(|display| display.id())
        };
        let (here, there) = (find(&shown_on), find(&copied));
        println!("showing {copied} on {shown_on} ({here:?}, {there:?}) for {seconds} s");
        let started = Instant::now();
        let renders = Arc::new(AtomicU64::new(0));
        let animator_renders = renders.clone();
        let animator = cx.open_window(options(there, 1280., 720.), move |_, cx| {
            cx.new(|_| Animator {
                started,
                renders: animator_renders,
            })
        });
        let source = Source::Output(copied.clone());
        let live = cx
            .new(|cx| Screencopy::with_options(source.clone(), true, false, Some((640, 360)), cx));
        let demo_live = live.clone();
        let demo = cx.open_window(options(here, 1600., 900.), move |_, cx| {
            cx.new(|_| Demo {
                source,
                live: demo_live,
            })
        });
        cx.spawn(async move |cx| {
            // The windows open only while their tasks are awaited.
            if let Err(error) = animator.await {
                println!("cannot open the animated surface: {error}");
            }
            if let Err(error) = demo.await {
                println!("cannot open the demo surface: {error}");
            }
            let mut last = 0;
            let mut last_renders = 0;
            for second in 1..=seconds {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let (frames, error) = live.read_with(cx, |live, _| {
                    (live.frames(), live.error().map(ToString::to_string))
                });
                let drawn = renders.load(Ordering::Relaxed);
                println!(
                    "t={second}s copied output redrawn {}/s, frames shown {}/s, rss {} kB{}",
                    drawn - last_renders,
                    frames - last,
                    rss(),
                    error
                        .map(|error| format!(" error: {error}"))
                        .unwrap_or_default()
                );
                last = frames;
                last_renders = drawn;
            }
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}
