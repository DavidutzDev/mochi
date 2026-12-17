//! Exercises the vendor patches (vendor/PATCHES.md) on a live compositor.
//! It prints every display's name, then opens two overlapping layer surfaces
//! on the display named by the first argument (default: the first listed).
//! The blue one starts on the `Bottom` layer under the red `Top` one. After
//! 2 s it moves to `Overlay`, takes the keyboard, sets a blur region and
//! inhibits idle; after 4 s it drops the blur region and the inhibitor.
//! Screenshot at 1 s and 3 s to see the layer change; run with
//! `WAYLAND_DEBUG=1` to see the requests. Exits after 6 s.

#![allow(clippy::print_stdout)]

use std::time::Duration;

use gpui::layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions};
use gpui::{
    App, Bounds, Context, Hsla, IntoElement, Render, Window, WindowBackgroundAppearance,
    WindowBounds, WindowKind, WindowOptions, div, point, prelude::*, px, rgb, size,
};

struct Fill(Hsla);

impl Render for Fill {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().bg(self.0)
    }
}

fn options(
    display: Option<gpui::DisplayId>,
    layer: Layer,
    margin: f32,
    side: f32,
) -> WindowOptions {
    WindowOptions {
        titlebar: None,
        display_id: display,
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin: point(px(0.), px(0.)),
            size: size(px(side), px(side)),
        })),
        window_background: WindowBackgroundAppearance::Transparent,
        kind: WindowKind::LayerShell(LayerShellOptions {
            namespace: "mochi-patch-test".into(),
            anchor: Anchor::TOP | Anchor::LEFT,
            layer,
            margin: Some((px(margin), px(0.), px(0.), px(margin))),
            keyboard_interactivity: KeyboardInteractivity::None,
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn main() {
    gpui_platform::application().run(|cx: &mut App| {
        let displays = cx.displays();
        for display in &displays {
            println!(
                "display {:?} name={:?} bounds={:?}",
                display.id(),
                display.name(),
                display.bounds()
            );
        }
        // Picking the output by name proves the names match the outputs.
        let wanted = std::env::args().nth(1);
        let first = displays
            .iter()
            .find(|display| wanted.is_none() || display.name().as_deref() == wanted.as_deref())
            .map(|display| display.id());
        println!("opening on {first:?}");

        let red: Hsla = rgb(0xd03030).into();
        let blue: Hsla = rgb(0x3050d0).into();
        let top = cx.open_window(options(first, Layer::Top, 100., 300.), move |_, cx| {
            cx.new(|_| Fill(red))
        });
        let moving = cx.open_window(options(first, Layer::Bottom, 250., 300.), move |_, cx| {
            cx.new(|_| Fill(blue))
        });
        cx.spawn(async move |cx| {
            let (Ok(_top), Ok(moving)) = (top.await, moving.await) else {
                println!("could not open the test windows");
                cx.update(|cx| cx.quit());
                return;
            };
            let executor = cx.background_executor().clone();
            let wait = |ms| executor.timer(Duration::from_millis(ms));
            wait(2000).await;
            let _ = moving.update(cx, |_, window, _| {
                println!("set_layer(Overlay), keyboard Exclusive, blur region, idle inhibit");
                window.set_layer(Layer::Overlay);
                window.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
                window.set_blur_region(Some(&[(
                    Bounds::new(point(px(10.), px(10.)), size(px(200.), px(100.))),
                    px(20.),
                )]));
                window.set_idle_inhibit(true);
            });
            wait(2000).await;
            let _ = moving.update(cx, |_, window, _| {
                println!("blur region None, idle inhibit off, keyboard None");
                window.set_blur_region(None);
                window.set_idle_inhibit(false);
                window.set_keyboard_interactivity(KeyboardInteractivity::None);
            });
            wait(2000).await;
            println!("done");
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}
