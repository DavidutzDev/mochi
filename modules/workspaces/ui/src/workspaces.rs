//! `Workspaces.qml`: a monitor's workspaces as dots, the active one
//! stretched into a pill, with its name. Clicking a dot switches to that
//! workspace, and the scroll wheel to the previous or next one. A new switch
//! updates the payload in place, so the pill slides between dots.

use gpui::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _, Render, ScrollEvent,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use mochi_ui_kit::scroll::{Notches, wheel_angle};
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, TransitionExt as _, Value, ViewInit,
    ease, payload,
};
use serde::Deserialize;

use crate::MODULE;

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Workspace {
    name: String,
    active: bool,
    urgent: bool,
}

/// `notice::payload` in `modules/workspaces/src/notice.rs`.
#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    output: String,
    /// The monitor's label. Empty, it takes no room: a Row skips items of no width.
    label: Option<String>,
    active: Option<String>,
    workspaces: Vec<Workspace>,
}

impl Payload {
    /// The workspace `by` places from the active one, clamped to the ends,
    /// unless that is the active one.
    fn step(&self, by: i32) -> Option<&str> {
        let active = self
            .workspaces
            .iter()
            .position(|workspace| workspace.active)
            .map_or(-1, |index| index as i64);
        let last = self.workspaces.len() as i64 - 1;
        let next = (active + i64::from(by)).clamp(0, last.max(0));
        let next = self.workspaces.get(usize::try_from(next).ok()?)?;
        (!next.active).then_some(next.name.as_str())
    }
}

// design: Workspaces.qml's dots are 8 pixels, the active one 22 wide, in a
// 40 pixel tall row; the click target reaches 5 pixels past a dot
const DOT: f32 = 8.;
const PILL: f32 = 22.;
const HEIGHT: f32 = 40.;
const REACH: f32 = 5.;

pub(crate) struct Workspaces {
    payload: Payload,
    /// Scrolled distance not yet a whole notch, so a touchpad's small steps
    /// add up to one switch instead of many.
    wheel: Notches,
}

fn switch(output: &str, name: &str, cx: &mut gpui::App) {
    cx.daemon().command("workspaces", "switch", [output, name]);
}

impl Workspaces {
    fn scrolled(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        let notches = self.wheel.take(wheel_angle(&event.delta).y);
        // Each notch up goes one back, each down one on, as QML's loop.
        for _ in 0..notches.unsigned_abs() {
            let by = if notches > 0 { -1 } else { 1 };
            if let Some(name) = self.payload.step(by) {
                switch(&self.payload.output, name, cx);
            }
        }
    }
}

impl MochiView for Workspaces {
    fn new(value: &Value, _init: ViewInit, _window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {
            payload: payload(value),
            wheel: Notches::default(),
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.payload = payload(value);
        cx.notify();
    }
}

impl Render for Workspaces {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let p = &self.payload;
        let overshoot = t.overshoot();
        // Keyed by place, so a payload update keeps the same dots and their
        // transitions run.
        let dots = p.workspaces.iter().enumerate().map(|(index, workspace)| {
            let width = if workspace.active { PILL } else { DOT };
            let color = if workspace.active {
                t.foreground
            } else if workspace.urgent {
                t.accent
            } else {
                t.muted
            };
            let output = p.output.clone();
            let name = workspace.name.clone();
            div()
                .relative()
                .flex_none()
                .h(px(DOT))
                .child(div().size_full().rounded(px(DOT / 2.)).transition(
                    ("color", index),
                    color,
                    t.fast,
                    ease::linear,
                    |el, color| el.bg(color),
                ))
                .child(
                    div()
                        .id(("dot", index))
                        .absolute()
                        .top(px(-REACH))
                        .left(px(-REACH))
                        .right(px(-REACH))
                        .bottom(px(-REACH))
                        .cursor_pointer()
                        .on_click(move |_, _, cx| switch(&output, &name, cx)),
                )
                .transition(
                    ("width", index),
                    width,
                    t.move_,
                    overshoot.clone(),
                    |el, w| el.w(px(w)),
                )
        });
        div()
            .id("workspaces")
            .h(px(HEIGHT))
            .px(t.padding)
            .flex()
            .items_center()
            .justify_center()
            .gap(t.space_medium)
            .on_scroll(cx.listener(Self::scrolled))
            .when_some(
                p.label.clone().filter(|label| !label.is_empty()),
                |row, label| row.child(t.text(label).text_size(t.text_caption).text_color(t.muted)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(t.space_small)
                    .children(dots),
            )
            .when_some(
                p.active.clone().filter(|name| !name.is_empty()),
                |row, name| row.child(t.text(name).font_weight(t.weight_title)),
            )
    }
}

use gpui::prelude::FluentBuilder as _;

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Workspaces>(MODULE, "Workspaces");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The tour step's payload in `modules/workspaces/src/tour.rs`.
    fn tour() -> Payload {
        payload(&json!({
            "output": "", "label": "", "reason": "switch", "active": "2", "urgent": "4",
            "workspaces": [
                {"name": "1", "active": false, "urgent": false},
                {"name": "2", "active": true, "urgent": false},
                {"name": "3", "active": false, "urgent": false},
                {"name": "4", "active": false, "urgent": true},
                {"name": "5", "active": false, "urgent": false}
            ]
        }))
    }

    #[test]
    fn the_payload_parses() {
        let parsed = tour();
        assert_eq!(parsed.label.as_deref(), Some(""));
        assert_eq!(parsed.active.as_deref(), Some("2"));
        assert_eq!(parsed.workspaces.len(), 5);
        assert!(parsed.workspaces[3].urgent);
        // The module's own test payload, with a null `urgent`.
        let notice: Payload = payload(&json!({
            "output": "DP-3", "label": "Left", "reason": "switch", "active": "2", "urgent": null,
            "workspaces": [{"name": "1", "active": false, "urgent": false}]
        }));
        assert_eq!(notice.output, "DP-3");
        assert_eq!(notice.workspaces.len(), 1);
        let none: Payload = payload(&json!({"label": null}));
        assert_eq!(none.label, None);
    }

    #[test]
    fn the_wheel_steps_to_neighbours() {
        let parsed = tour();
        assert_eq!(parsed.step(-1), Some("1"));
        assert_eq!(parsed.step(1), Some("3"));
        let first = Payload {
            workspaces: vec![
                Workspace {
                    name: "1".into(),
                    active: true,
                    urgent: false,
                },
                Workspace::default(),
            ],
            ..Payload::default()
        };
        assert_eq!(first.step(-1), None);
        assert_eq!(Payload::default().step(1), None);
    }
}
