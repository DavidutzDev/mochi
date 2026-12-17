//! `DesktopWindow.qml`: the desktop layer of one monitor, a surface over the
//! wallpaper and under every window, for the widgets module's `Desktop`
//! view. Only the widgets take clicks; everywhere else they reach whatever
//! is under the layer. While arranging, it comes over the windows and takes
//! every click and the keyboard, and the view dims the screen.
//!
//! The shell opens it only while the widgets module runs. The widgets'
//! shapes for the input and blur regions need a way for the `Desktop` view
//! to report them (requests/W0-E.md); until then the surface takes no
//! clicks outside arranging.

use gpui::layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions};
use gpui::{
    App, AppContext as _, Bounds, Context, DisplayId, IntoElement, ParentElement as _, Pixels,
    Render, SharedString, Styled as _, Window, WindowBackgroundAppearance, WindowBounds,
    WindowHandle, WindowKind, WindowOptions, div, point, px,
};
use mochi_ui_kit::{AnyMochiView, Daemon, DaemonExt as _, Slot, ViewInit, WindowInfo};
use serde_json::Value;

use crate::frame_counter::FrameCounter;

/// The module whose `Desktop` view this window shows.
pub(crate) const WIDGETS: &str = "widgets";

pub(crate) struct DesktopWindow {
    output: SharedString,
    info: WindowInfo,
    view: Option<AnyMochiView>,
    editing: bool,
    layer: Layer,
    keyboard: KeyboardInteractivity,
    everywhere: Option<bool>,
    frames: FrameCounter,
}

impl DesktopWindow {
    fn new(output: SharedString, cx: &mut Context<Self>) -> Self {
        Daemon::watch_session(cx);
        Daemon::watch_state(WIDGETS, cx);
        let info = WindowInfo::new(output.clone());
        info.set_under_windows(true);
        Self {
            output,
            info,
            view: None,
            editing: false,
            layer: Layer::Bottom,
            keyboard: KeyboardInteractivity::None,
            everywhere: None,
            frames: FrameCounter::new("desktop"),
        }
    }
}

/// Whether the widgets are being arranged on `output`
/// (`Desktop.qml`'s `editing`).
fn editing(output: &str, cx: &App) -> bool {
    let Some(layout) = cx.daemon().state(WIDGETS) else {
        return false;
    };
    layout.get("editing").and_then(Value::as_bool) == Some(true)
        && layout.get("output").and_then(Value::as_str) == Some(output)
}

impl Render for DesktopWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.frames.frame(&self.output, cx);
        let view = match &self.view {
            Some(view) => view.clone(),
            None => {
                let init = ViewInit {
                    module: WIDGETS.into(),
                    view: "Desktop".into(),
                    slot: Slot::Widget,
                    output: Some(self.output.clone()),
                    window: self.info.clone(),
                };
                let payload = serde_json::json!({ "output": self.output.as_ref() });
                let view = crate::build_view(WIDGETS, "Desktop", &payload, init, window, cx);
                self.view = Some(view.clone());
                view
            }
        };

        self.editing = editing(&self.output, cx);
        // Under the windows, which may hide it: not while arranging.
        self.info.set_under_windows(!self.editing);
        // Over the windows while arranging, but under the island, which
        // goes to the overlay layer then.
        let layer = if self.editing {
            Layer::Top
        } else {
            Layer::Bottom
        };
        if layer != self.layer {
            self.layer = layer;
            window.set_layer(layer);
        }
        // A widget with a text field asks for the keyboard while focused.
        let keyboard = if self.editing {
            KeyboardInteractivity::Exclusive
        } else if view.wants_keyboard(cx) {
            KeyboardInteractivity::OnDemand
        } else {
            KeyboardInteractivity::None
        };
        if keyboard != self.keyboard {
            self.keyboard = keyboard;
            window.set_keyboard_interactivity(keyboard);
        }
        if self.everywhere != Some(self.editing) {
            self.everywhere = Some(self.editing);
            let none: [Bounds<Pixels>; 0] = [];
            window.set_input_region(if self.editing { None } else { Some(&none) });
        }
        div().size_full().child(view)
    }
}

/// Opens the desktop window on `display`.
pub(crate) fn open(
    output: SharedString,
    display: DisplayId,
    bounds: Bounds<Pixels>,
    cx: &mut App,
) -> gpui::Task<anyhow::Result<WindowHandle<DesktopWindow>>> {
    let options = WindowOptions {
        titlebar: None,
        display_id: Some(display),
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin: point(px(0.), px(0.)),
            size: bounds.size,
        })),
        window_background: WindowBackgroundAppearance::Transparent,
        focus: false,
        show: true,
        kind: WindowKind::LayerShell(LayerShellOptions {
            namespace: "mochi-widgets".into(),
            layer: Layer::Bottom,
            anchor: Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT,
            exclusive_zone: Some(px(-1.)),
            keyboard_interactivity: KeyboardInteractivity::None,
            ..Default::default()
        }),
        // Shell surfaces never become the active window: without this gpui
        // would hold them to 30 frames a second.
        inactive_frame_interval: None,
        ..Default::default()
    };
    cx.open_window(options, move |window, cx| {
        window.set_input_region(Some(&[]));
        cx.new(|cx| DesktopWindow::new(output, cx))
    })
}
