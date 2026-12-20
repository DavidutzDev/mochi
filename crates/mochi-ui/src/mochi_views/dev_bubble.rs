//! `DevBubble.qml`: the bubble of `mochid --dev`, the revision it runs, so a
//! shell from the source tree is never mistaken for the installed one.

use gpui::{
    Context, FontWeight, IntoElement, ParentElement as _, Render, SharedString, Styled as _,
    Window, div, px, relative,
};
use mochi_ui_kit::small::look::LINE_HEIGHT;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, ViewInit};
use serde_json::Value;

use super::MODULE;

pub(crate) struct DevBubble {
    short: SharedString,
    tooltip: SharedString,
}

fn short(payload: &Value) -> SharedString {
    payload
        .get("short")
        .and_then(Value::as_str)
        .unwrap_or("dev")
        .to_owned()
        .into()
}

/// What the pointer resting on it shows beside it.
fn tooltip(payload: &Value) -> String {
    let text = |key: &str| payload.get(key).and_then(Value::as_str);
    // JavaScript's template strings print a missing value as "undefined".
    let shown = |value: Option<&Value>| match value {
        Some(Value::String(text)) => text.clone(),
        Some(value) if !value.is_null() => value.to_string(),
        Some(_) => "null".to_owned(),
        None => "undefined".to_owned(),
    };
    let branch = text("branch")
        .filter(|branch| !branch.is_empty())
        .map(|branch| format!(" on {branch}"))
        .unwrap_or_default();
    let mut lines = vec![
        format!(
            "Mochi dev, {}{branch}",
            text("revision").unwrap_or("unknown revision")
        ),
        format!(
            "{} build, pid {}",
            text("build").unwrap_or("debug"),
            shown(payload.get("pid"))
        ),
    ];
    if let Some(took_over) = payload.get("took_over").filter(|value| value.is_object()) {
        lines.push(format!(
            "Mochi {} (pid {}) starts again when this one stops",
            shown(took_over.get("version")),
            shown(took_over.get("pid"))
        ));
    }
    lines.join("\n")
}

impl MochiView for DevBubble {
    fn new(
        payload: &Value,
        _init: ViewInit,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Self {
        Self {
            short: short(payload),
            tooltip: tooltip(payload).into(),
        }
    }

    fn set_payload(&mut self, payload: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.short = short(payload);
        self.tooltip = tooltip(payload).into();
        cx.notify();
    }

    fn tooltip(&self) -> Option<SharedString> {
        Some(self.tooltip.clone())
    }
}

impl Render for DevBubble {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        div()
            // design: DevBubble.qml is 26 pixels tall, a small bubble's view
            .h(px(26.))
            .px(t.space_small)
            .flex()
            .items_center()
            .gap(t.space_tiny)
            // design: DevBubble.qml's 16 pixel symbol
            .child(symbol("code").size(16.).color(t.accent))
            .child(
                div()
                    .font_family(t.font_family.clone())
                    .line_height(relative(LINE_HEIGHT))
                    .text_size(t.text_caption)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.foreground)
                    .whitespace_nowrap()
                    .child(self.short.clone()),
            )
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<DevBubble>(MODULE, "DevBubble");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_tooltip_reads_like_qml() {
        let payload = json!({
            "revision": "abc1234",
            "branch": "main",
            "build": "release",
            "pid": 42,
            "took_over": {"version": "0.4.8", "pid": 7},
        });
        assert_eq!(
            tooltip(&payload),
            "Mochi dev, abc1234 on main\nrelease build, pid 42\n\
             Mochi 0.4.8 (pid 7) starts again when this one stops"
        );
        assert_eq!(
            tooltip(&json!({})),
            "Mochi dev, unknown revision\ndebug build, pid undefined"
        );
        assert_eq!(short(&json!({"short": "abc"})), "abc");
        assert_eq!(short(&json!({})), "dev");
    }
}
