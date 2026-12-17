//! The activity's overlay: a full-screen view under the bubbles and the
//! island, like the capture module's region picker. It stays built while
//! activities with the same overlay follow each other, and gets each one's
//! payload. The island waits for it to be `ready` before it shows the
//! activity, so the overlay can freeze the screen first.

use gpui::{App, SharedString, Window};
use mochi_ui_kit::daemon::Activity;
use mochi_ui_kit::{AnyMochiView, Slot, ViewInit, WindowInfo};
use serde_json::Value;

pub(crate) struct Overlay {
    module: String,
    view: String,
    payload: Value,
    built: AnyMochiView,
}

impl Overlay {
    pub(crate) fn view(&self) -> AnyMochiView {
        self.built.clone()
    }

    pub(crate) fn ready(&self, cx: &App) -> bool {
        self.built.ready(cx)
    }
}

/// Keeps `slot` in line with what `activity` overlays: built when it names
/// an overlay, given new payloads in place, dropped when it names none.
pub(crate) fn sync(
    slot: &mut Option<Overlay>,
    activity: Option<&Activity>,
    output: &SharedString,
    info: &WindowInfo,
    window: &mut Window,
    cx: &mut App,
) {
    let Some((activity, view)) =
        activity.and_then(|activity| Some((activity, activity.overlay.as_ref()?)))
    else {
        *slot = None;
        return;
    };
    if let Some(overlay) = slot
        && overlay.module == activity.module
        && &overlay.view == view
    {
        if overlay.payload != activity.payload {
            overlay.payload = activity.payload.clone();
            overlay.built.set_payload(&activity.payload, window, cx);
        }
        return;
    }
    let init = ViewInit {
        module: activity.module.clone().into(),
        view: view.clone().into(),
        slot: Slot::Overlay,
        output: Some(output.clone()),
        window: info.clone(),
    };
    let built = crate::build_view(&activity.module, view, &activity.payload, init, window, cx);
    *slot = Some(Overlay {
        module: activity.module.clone(),
        view: view.clone(),
        payload: activity.payload.clone(),
        built,
    });
}
