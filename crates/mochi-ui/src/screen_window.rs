//! A monitor Mochi made for a module, `MOCHI-<MODULE>`, shows that module's
//! `Screen` view over all of it, with the module's state as payload
//! (`shell.qml`). The share module's switchable screen draws its copy this
//! way. Nothing there takes clicks.

use gpui::layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions};
use gpui::{
    App, AppContext as _, Bounds, Context, DisplayId, IntoElement, ParentElement as _, Render,
    SharedString, Styled as _, Window, WindowBackgroundAppearance, WindowBounds, WindowHandle,
    WindowKind, WindowOptions, div, point, px,
};
use mochi_ui_kit::{AnyMochiView, Daemon, DaemonExt as _, Slot, ViewInit, WindowInfo};
use serde_json::Value;

pub(crate) struct ScreenWindow {
    output: SharedString,
    module: String,
    info: WindowInfo,
    view: Option<(AnyMochiView, Value)>,
}

impl ScreenWindow {
    fn new(output: SharedString, cx: &mut Context<Self>) -> Self {
        let module = output
            .strip_prefix(mochi_ui_kit::outputs::VIRTUAL_PREFIX)
            .unwrap_or_default()
            .to_lowercase();
        Daemon::watch_session(cx);
        Daemon::watch_state(&module, cx);
        Self {
            info: WindowInfo::new(output.clone()),
            output,
            module,
            view: None,
        }
    }
}

impl Render for ScreenWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let enabled = cx.daemon().has_module(&self.module);
        let payload = cx
            .daemon()
            .state(&self.module)
            .cloned()
            .unwrap_or(Value::Null);
        match &mut self.view {
            _ if !enabled => self.view = None,
            Some((view, have)) => {
                if *have != payload {
                    view.set_payload(&payload, window, cx);
                    *have = payload;
                }
            }
            None => {
                let init = ViewInit {
                    module: self.module.clone().into(),
                    view: "Screen".into(),
                    slot: Slot::Screen,
                    output: Some(self.output.clone()),
                    window: self.info.clone(),
                };
                let view = crate::build_view(&self.module, "Screen", &payload, init, window, cx);
                self.view = Some((view, payload));
            }
        }
        // design: the virtual screen is black under its view, as in QML
        div()
            .size_full()
            .bg(gpui::black())
            .children(self.view.as_ref().map(|(view, _)| view.clone()))
    }
}

/// Opens the screen window on the virtual output `output`.
pub(crate) fn open(
    output: SharedString,
    display: DisplayId,
    bounds: Bounds<gpui::Pixels>,
    cx: &mut App,
) -> gpui::Task<anyhow::Result<WindowHandle<ScreenWindow>>> {
    let module = output
        .strip_prefix(mochi_ui_kit::outputs::VIRTUAL_PREFIX)
        .unwrap_or_default()
        .to_lowercase();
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
            namespace: format!("mochi-{module}"),
            layer: Layer::Overlay,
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
        cx.new(|cx| ScreenWindow::new(output, cx))
    })
}
