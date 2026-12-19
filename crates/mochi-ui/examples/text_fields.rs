//! The kit's text field in each of its modes, on a layer surface that takes
//! the keyboard on a click, at the top left of the output named by the first
//! argument (default: the first listed). Prints every `TextEvent` with the
//! field's text and, for `Submit`, the keys held. Drive it with
//! `tools/ui/pointer.sh` and `wtype`. Exits after the number of seconds in
//! the second argument (default 60).
//!
//! 1. A field with a caption-size placeholder that hides while focused.
//! 2. A read-only area in the theme's monospace family.
//! 3. A disabled field.

#![allow(clippy::print_stdout)]

use std::path::PathBuf;
use std::time::Duration;

use gpui::layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions};
use gpui::{
    App, Bounds, Context, Entity, IntoElement, Render, Window, WindowBackgroundAppearance,
    WindowBounds, WindowKind, WindowOptions, div, point, prelude::*, px, size,
};
use mochi_ui_kit::text_field::{self, TextEvent, TextField};
use mochi_ui_kit::theme::{self, ActiveTheme as _};

struct Fields {
    fields: Vec<Entity<TextField>>,
}

impl Fields {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let caption = f32::from(cx.theme().text_caption);
        let mono = cx.theme().mono_family.clone();
        let search = cx.new(|cx| {
            let mut field = TextField::new(cx);
            field.set_placeholder("Search, like 'weather'", cx);
            field.set_placeholder_size(caption, cx);
            field.set_placeholder_hides_on_focus(true, cx);
            field
        });
        let command = cx.new(|cx| {
            let mut field = TextField::area(cx);
            field.set_text("nix profile upgrade --all && mochi ipc updater check", cx);
            field.set_read_only(true, cx);
            field.set_font_family(mono, cx);
            field
        });
        let off = cx.new(|cx| {
            let mut field = TextField::new(cx);
            field.set_text("Checking...", cx);
            field.set_disabled(true, cx);
            field
        });
        let fields = vec![search, command, off];
        for (index, field) in fields.iter().enumerate() {
            cx.subscribe_in(field, window, move |_, field, event: &TextEvent, _, cx| {
                let field = field.read(cx);
                match event {
                    TextEvent::Submit => println!(
                        "field {index}: Submit {:?} shift={} alt={}",
                        field.text(),
                        field.submit_modifiers().shift,
                        field.submit_modifiers().alt
                    ),
                    other => println!("field {index}: {other:?} {:?}", field.text()),
                }
            })
            .detach();
        }
        Self { fields }
    }
}

impl Render for Fields {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let boxed = |field: &Entity<TextField>| {
            div()
                .w(px(520.))
                .p(px(10.))
                .rounded(px(10.))
                .bg(t.raised)
                .child(field.clone())
        };
        div()
            .size_full()
            .bg(t.surface)
            .p(px(20.))
            .flex()
            .flex_col()
            .gap(px(16.))
            .text_color(t.foreground)
            .font_family(t.font_family.clone())
            .children(self.fields.iter().map(boxed))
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
        .unwrap_or(60);
    gpui_platform::application().run(move |cx: &mut App| {
        theme::init(shell.as_deref(), cx);
        text_field::init(cx);
        println!("monospace {}", cx.theme().mono_family);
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
                size: size(px(600.), px(260.)),
            })),
            window_background: WindowBackgroundAppearance::Opaque,
            kind: WindowKind::LayerShell(LayerShellOptions {
                namespace: "mochi-text-fields".into(),
                anchor: Anchor::TOP | Anchor::LEFT,
                layer: Layer::Overlay,
                keyboard_interactivity: KeyboardInteractivity::OnDemand,
                ..Default::default()
            }),
            ..Default::default()
        };
        let window = cx.open_window(options, |window, cx| cx.new(|cx| Fields::new(window, cx)));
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
