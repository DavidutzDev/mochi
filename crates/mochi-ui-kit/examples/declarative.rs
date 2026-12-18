//! One declarative view file on a layer surface, for screenshots of the
//! format and for trying a plugin's view without a daemon.
//!
//! ```sh
//! cargo run -p mochi-ui-kit --example declarative -- VIEW.json [PAYLOAD.json]
//! cargo run -p mochi-ui-kit --example declarative -- --schema   # the JSON schema
//! ```
//!
//! The view sits on the island's background at the top left of the output
//! named by `GALLERY_OUTPUT` (HEADLESS-1 by default). With `MOCHI_SOCKET`
//! set, its commands go to that daemon; without, they are dropped. `view`
//! nodes build through an empty registry, so they show "not ported" in a
//! debug build.

#![allow(clippy::print_stdout, clippy::print_stderr)]

use std::rc::Rc;

use gpui::layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions};
use gpui::{
    App, AppContext as _, Bounds, Context, Entity, IntoElement, ParentElement as _, Render,
    Styled as _, Window, WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, div,
    point, px, size,
};
use mochi_ui_kit::declarative::{self, DeclarativeView};
use mochi_ui_kit::view::Slot;
use mochi_ui_kit::{ActiveTheme as _, Registry, Value, ViewInit, WindowInfo};

struct Shown {
    view: Entity<DeclarativeView>,
}

impl Render for Shown {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        div().size_full().flex().items_start().child(
            div()
                .flex()
                .flex_none()
                .bg(t.background)
                .rounded(t.radius_large)
                .child(self.view.clone()),
        )
    }
}

fn read(path: &str) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|error| {
        eprintln!("could not read {path}: {error}");
        std::process::exit(2);
    })
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(file) = args.first() else {
        eprintln!("usage: declarative VIEW.json [PAYLOAD.json]");
        std::process::exit(2);
    };
    if file == "--schema" {
        let schema = declarative::schema();
        println!("{}", serde_json::to_string_pretty(&schema).unwrap_or_default());
        return;
    }
    let parsed = match declarative::parse(&read(file)) {
        Ok(parsed) => Rc::new(parsed),
        Err(error) => {
            eprintln!("{file}: {error}");
            std::process::exit(1);
        }
    };
    let payload: Value = match args.get(1) {
        Some(path) => serde_json::from_str(&read(path)).unwrap_or_else(|error| {
            eprintln!("{path}: {error}");
            std::process::exit(1);
        }),
        None => Value::Null,
    };

    gpui_platform::application().run(move |cx: &mut App| {
        mochi_ui_kit::theme::init(None, cx);
        mochi_ui_kit::text_field::init(cx);
        let socket = std::env::var_os("MOCHI_SOCKET").map(std::path::PathBuf::from);
        mochi_ui_kit::daemon::connect(socket.as_deref(), cx);
        declarative::set_host(
            |module, view, payload, init, window, cx| {
                Registry::new().build(module, view, payload, init, window, cx)
            },
            cx,
        );
        let wanted = std::env::var("GALLERY_OUTPUT").unwrap_or_else(|_| "HEADLESS-1".into());
        let display = cx
            .displays()
            .iter()
            .find(|d| d.name().as_deref() == Some(wanted.as_str()))
            .map(|d| d.id());
        let options = WindowOptions {
            titlebar: None,
            display_id: display,
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(0.), px(0.)),
                // design: room for the largest example.
                size: size(px(640.), px(860.)),
            })),
            window_background: WindowBackgroundAppearance::Transparent,
            kind: WindowKind::LayerShell(LayerShellOptions {
                namespace: "mochi-declarative".into(),
                anchor: Anchor::TOP | Anchor::LEFT,
                layer: Layer::Top,
                margin: Some((px(20.), px(0.), px(0.), px(20.))),
                keyboard_interactivity: KeyboardInteractivity::OnDemand,
                ..Default::default()
            }),
            ..Default::default()
        };
        let opened = cx.open_window(options, move |window, cx| {
            let init = ViewInit {
                module: "example".into(),
                view: "Declarative".into(),
                slot: Slot::Embedded,
                output: Some(wanted.clone().into()),
                window: WindowInfo::new(wanted),
            };
            let view = cx.new(|cx| DeclarativeView::with_file(parsed, &payload, init, cx));
            let _ = window;
            cx.new(|_| Shown { view })
        });
        cx.spawn(async move |cx| {
            if let Err(error) = opened.await {
                println!("could not open the window: {error}");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
        println!("declarative view open");
    });
}
