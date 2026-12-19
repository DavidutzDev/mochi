//! `DesktopWindow.qml`: the desktop layer of one monitor, a surface over the
//! wallpaper and under every window, for the widgets module's `Desktop`
//! view. Only the widgets take clicks; everywhere else they reach whatever
//! is under the layer. While arranging, it comes over the windows and takes
//! every click and the keyboard, and the view dims the screen.
//!
//! The shell opens it only while the widgets module runs. The `Desktop`
//! view reports its widgets' boxes (`MochiView::regions`); outside arranging
//! the window takes clicks only there, and the compositor blurs behind the
//! framed ones.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions};
use gpui::{
    App, AppContext as _, Bounds, Context, DisplayId, IntoElement, ParentElement as _, Pixels,
    Render, SharedString, Styled as _, Window, WindowBackgroundAppearance, WindowBounds,
    WindowHandle, WindowKind, WindowOptions, canvas, div, point, px,
};
use mochi_ui_kit::{AnyMochiView, Daemon, DaemonExt as _, Regions, Slot, ViewInit, WindowInfo};
use serde_json::Value;

use crate::frame_counter::FrameCounter;

/// The input boxes the window was given (`None`: all of it) and the
/// regions they came from.
type Applied = (Option<Vec<Bounds<Pixels>>>, Regions);

/// The module whose `Desktop` view this window shows.
pub(crate) const WIDGETS: &str = "widgets";

pub(crate) struct DesktopWindow {
    output: SharedString,
    info: WindowInfo,
    view: Option<AnyMochiView>,
    editing: bool,
    layer: Layer,
    keyboard: KeyboardInteractivity,
    /// What the window was told last: the input boxes (`None` for the whole
    /// surface, while arranging) and the regions they came from.
    applied: Rc<RefCell<Option<Applied>>>,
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
            applied: Rc::default(),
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
        // Once the view has laid out this frame: the whole surface takes
        // clicks while arranging, else only the widgets' boxes. Told again
        // only when they change.
        let editing = self.editing;
        let applied = self.applied.clone();
        let reporter = view.clone();
        let regions = canvas(
            move |_, window, cx| {
                let regions = reporter.regions(cx);
                let input = (!editing).then(|| regions.input.iter().map(|(at, _)| *at).collect());
                let wanted = (input, regions);
                if applied.borrow().as_ref() != Some(&wanted) {
                    window.set_input_region(wanted.0.as_deref());
                    window.set_blur_region(Some(&wanted.1.blur));
                    *applied.borrow_mut() = Some(wanted);
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_0();
        div().size_full().child(view).child(regions)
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
        mochi_ui_kit::perf::watch_first_frame(
            window.window_handle().window_id(),
            format!("the desktop on {output}"),
        );
        window.set_input_region(Some(&[]));
        cx.new(|cx| DesktopWindow::new(output, cx))
    })
}
