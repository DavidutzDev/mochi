//! `HiddenBubbles.qml`: the bubbles an area leaves out, which the daemon
//! shows when the user clicks its "+N". Each row draws the bubble's own
//! view, the wide one when the module has one, and a click on it does what
//! a click on the bubble does. Escape or a click outside closes it, as with
//! any panel.

use std::collections::HashMap;

use gpui::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, px, relative,
};
use mochi_ui_kit::daemon::BubbleId;
use mochi_ui_kit::small::look::LINE_HEIGHT;
use mochi_ui_kit::small::section_label;
use mochi_ui_kit::{
    ActiveTheme as _, AnyMochiView, DaemonExt as _, MochiView, Registry, Slot, TransitionExt as _,
    ViewInit, WindowInfo, ease, payload,
};
use serde::Deserialize;
use serde_json::Value;

use super::MODULE;

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Payload {
    bubbles: Vec<Hidden>,
}

#[derive(Debug, Default, Clone, PartialEq, Deserialize)]
#[serde(default)]
struct Hidden {
    id: u64,
    module: String,
    view: String,
    wide: bool,
    payload: Value,
}

pub(crate) struct HiddenBubbles {
    bubbles: Vec<Hidden>,
    views: HashMap<u64, (AnyMochiView, Value)>,
    output: Option<SharedString>,
    window: WindowInfo,
    hovered: Option<u64>,
}

impl HiddenBubbles {
    /// Builds the views of new rows, hands the others their payloads, and
    /// drops the views of rows that went.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.views
            .retain(|id, _| self.bubbles.iter().any(|bubble| bubble.id == *id));
        for bubble in &self.bubbles {
            match self.views.get_mut(&bubble.id) {
                Some((view, have)) => {
                    if *have != bubble.payload {
                        view.set_payload(&bubble.payload, window, cx);
                        *have = bubble.payload.clone();
                    }
                }
                None => {
                    let init = ViewInit {
                        module: bubble.module.clone().into(),
                        view: bubble.view.clone().into(),
                        slot: Slot::Bubble { wide: bubble.wide },
                        output: self.output.clone(),
                        window: self.window.clone(),
                    };
                    let view = crate::build_view(
                        &bubble.module,
                        &bubble.view,
                        &bubble.payload,
                        init,
                        window,
                        cx,
                    );
                    self.views.insert(bubble.id, (view, bubble.payload.clone()));
                }
            }
        }
    }
}

impl MochiView for HiddenBubbles {
    fn new(value: &Value, init: ViewInit, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            bubbles: payload::<Payload>(value).bubbles,
            views: HashMap::new(),
            output: init.output,
            window: init.window,
            hovered: None,
        };
        this.sync(window, cx);
        this
    }

    fn set_payload(&mut self, value: &Value, window: &mut Window, cx: &mut Context<Self>) {
        self.bubbles = payload::<Payload>(value).bubbles;
        self.sync(window, cx);
        cx.notify();
    }
}

impl Render for HiddenBubbles {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let count = self.bubbles.len();
        let title = if count == 1 {
            "1 more bubble".to_owned()
        } else {
            format!("{count} more bubbles")
        };
        let rows = self.bubbles.iter().filter_map(|bubble| {
            let (view, _) = self.views.get(&bubble.id)?;
            let id = bubble.id;
            let hovered = self.hovered == Some(id);
            let fill = if hovered { t.raised } else { t.surface };
            Some(
                div()
                    .id(("hidden", id))
                    .flex()
                    .items_center()
                    .justify_between()
                    // design: HiddenBubbles.qml's 12 pixel inset and gaps, and 8 pixels taller than the view
                    .gap(px(12.))
                    .pl(px(12.))
                    .pr(t.space_medium)
                    .py(px(4.))
                    .min_h(t.idle_height + px(8.))
                    .rounded(t.radius_field)
                    .cursor_pointer()
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        this.hovered = if *hovered { Some(id) } else { None };
                        cx.notify();
                    }))
                    .on_click(move |_, _, cx| cx.daemon().bubble_click(BubbleId(id)))
                    .child(div().flex_none().child(view.clone()))
                    .child(
                        div()
                            .font_family(t.font_family.clone())
                            .line_height(relative(LINE_HEIGHT))
                            .text_size(t.text_caption)
                            .text_color(t.muted)
                            .whitespace_nowrap()
                            .child(bubble.module.clone()),
                    )
                    .transition(
                        ("hidden-fill", id),
                        fill,
                        t.fast,
                        ease::linear,
                        |row, fill| row.bg(fill),
                    ),
            )
        });
        div()
            .p(t.padding)
            // design: HiddenBubbles.qml is at least 280 wide inside its padding
            .min_w(px(280.) + t.padding * 2.)
            .flex()
            .flex_col()
            .gap(t.space_tiny)
            .child(div().pb(px(4.)).child(section_label(title, cx)))
            .children(rows)
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<HiddenBubbles>(MODULE, "HiddenBubbles");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_payload_parses_the_daemon_s_list() {
        let value = json!({
            "area": "right",
            "bubbles": [{"id": 3, "module": "media", "view": "BubbleWide", "wide": true, "payload": {"title": "x"}}],
        });
        let parsed = payload::<Payload>(&value);
        assert_eq!(parsed.bubbles.len(), 1);
        assert_eq!(parsed.bubbles[0].view, "BubbleWide");
        assert!(parsed.bubbles[0].wide);
    }
}
