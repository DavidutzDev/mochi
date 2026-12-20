//! `EdgeReserve.qml`: an invisible strip along the island's edge that keeps
//! windows out of the room the idle island and the bubbles use. The island's
//! own window ignores reserved space, so it always starts at the screen
//! edge and can cover the whole screen for an overlay without moving any
//! window.
//!
//! A layer surface can't change its anchor, so the shell opens a new one
//! when the island moves to the other edge.

use gpui::layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions};
use gpui::{
    App, AppContext as _, Bounds, Context, DisplayId, IntoElement, Render, Window,
    WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind, WindowOptions, div, point,
    px, size,
};

pub(crate) struct EdgeReserve {
    pub(crate) at_bottom: bool,
    zone: i32,
}

impl EdgeReserve {
    /// How far windows stay from the edge.
    pub(crate) fn set_zone(&mut self, zone: i32, window: &mut Window) {
        if zone != self.zone {
            self.zone = zone;
            window.set_exclusive_zone(px(zone as f32));
        }
    }
}

impl Render for EdgeReserve {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// Opens the strip on `display`, along the bottom edge or the top.
pub(crate) fn open(
    display: DisplayId,
    width: f32,
    at_bottom: bool,
    zone: i32,
    cx: &mut App,
) -> gpui::Task<anyhow::Result<WindowHandle<EdgeReserve>>> {
    let edge = if at_bottom {
        Anchor::BOTTOM
    } else {
        Anchor::TOP
    };
    let options = WindowOptions {
        titlebar: None,
        display_id: Some(display),
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin: point(px(0.), px(0.)),
            size: size(px(width), px(1.)),
        })),
        window_background: WindowBackgroundAppearance::Transparent,
        focus: false,
        show: true,
        kind: WindowKind::LayerShell(LayerShellOptions {
            namespace: "mochi-reserve".into(),
            layer: Layer::Bottom,
            anchor: edge | Anchor::LEFT | Anchor::RIGHT,
            exclusive_zone: Some(px(zone as f32)),
            keyboard_interactivity: KeyboardInteractivity::None,
            ..Default::default()
        }),
        // Shell surfaces never become the active window: without this gpui
        // would hold them to 30 frames a second.
        inactive_frame_interval: None,
        ..Default::default()
    };
    cx.open_window(options, move |window, cx| {
        // Nothing to click.
        window.set_input_region(Some(&[]));
        cx.new(|_| EdgeReserve { at_bottom, zone })
    })
}
