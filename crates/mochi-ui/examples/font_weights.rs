//! Draws one line of text at the type scale's sizes and the weights views
//! ask for, in the theme's family, on a layer surface at the top left of the
//! output named by the first argument (default: the first listed), then two
//! letter-spaced labels. Compare
//! a screenshot with the same lines drawn by Quickshell to check that text
//! weights match QML (see `theme::init`). Exits after the number of seconds
//! in the second argument (default 30).
//!
//! The shell folder for the fonts is `$XDG_RUNTIME_DIR/mochi/shell` when it
//! exists, like `mochi-ui`'s default.

#![allow(clippy::print_stdout)]

use std::path::PathBuf;
use std::time::Duration;

use gpui::layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions};
use gpui::{
    App, Bounds, Context, FontWeight, IntoElement, Render, Window, WindowBackgroundAppearance,
    WindowBounds, WindowKind, WindowOptions, div, point, prelude::*, px, rgb, size,
};
use mochi_ui_kit::small;
use mochi_ui_kit::theme::{self, ActiveTheme as _, LINE_HEIGHT};

/// The sizes and weights drawn, one line each.
const LINES: [(f32, u16); 13] = [
    (11., 400),
    (11., 500),
    (11., 600),
    (13., 400),
    (13., 500),
    (13., 600),
    (15., 400),
    (15., 500),
    (15., 600),
    (15., 700),
    (20., 400),
    (20., 600),
    (42., 400),
];

struct Lines;

impl Render for Lines {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let family = cx.theme().font_family.clone();
        div()
            .size_full()
            .bg(rgb(0x1c1c1e))
            .pt(px(16.))
            .pl(px(20.))
            .flex()
            .flex_col()
            .gap(px(6.))
            .text_color(rgb(0xffffff))
            .font_family(family)
            .line_height(gpui::relative(LINE_HEIGHT))
            .children(LINES.iter().map(|&(size, weight)| {
                div()
                    .text_size(px(size))
                    .font_weight(FontWeight(f32::from(weight)))
                    .whitespace_nowrap()
                    .child(format!(
                        "{size}/{weight}  Lyon, France \u{b7} Today Sat 18\u{b0}C Partly cloudy"
                    ))
            }))
            // `font.letterSpacing: 1` and `6`, as notes and the Bluetooth
            // prompt set them.
            .child(
                div()
                    .flex()
                    .gap(px(24.))
                    .text_size(px(13.))
                    .child(small::letter_spaced("TO-DO", 1.))
                    .child(small::letter_spaced("482913", 6.)),
            )
    }
}

fn main() {
    // SAFETY: nothing else runs yet.
    unsafe { theme::use_qt_text_blending() };
    let shell = std::env::var_os("XDG_RUNTIME_DIR")
        .map(|dir| PathBuf::from(dir).join("mochi/shell"))
        .filter(|dir| dir.is_dir());
    let wanted = std::env::args().nth(1);
    let seconds: u64 = std::env::args()
        .nth(2)
        .and_then(|arg| arg.parse().ok())
        .unwrap_or(30);
    gpui_platform::application().run(move |cx: &mut App| {
        theme::init(shell.as_deref(), cx);
        println!("family {}", cx.theme().font_family);
        let display = cx
            .displays()
            .iter()
            .find(|display| wanted.is_none() || display.name().as_deref() == wanted.as_deref())
            .map(|display| display.id());
        let options = WindowOptions {
            titlebar: None,
            display_id: display,
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(0.), px(0.)),
                size: size(px(760.), px(420.)),
            })),
            window_background: WindowBackgroundAppearance::Opaque,
            kind: WindowKind::LayerShell(LayerShellOptions {
                namespace: "mochi-font-weights".into(),
                anchor: Anchor::TOP | Anchor::LEFT,
                layer: Layer::Overlay,
                keyboard_interactivity: KeyboardInteractivity::None,
                ..Default::default()
            }),
            ..Default::default()
        };
        let window = cx.open_window(options, |_, cx| cx.new(|_| Lines));
        cx.spawn(async move |cx| {
            if let Err(error) = window.await {
                println!("could not open the window: {error:#}");
                cx.update(|cx| cx.quit());
                return;
            }
            cx.background_executor()
                .timer(Duration::from_secs(seconds))
                .await;
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}
