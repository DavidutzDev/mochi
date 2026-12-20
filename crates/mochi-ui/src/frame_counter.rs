//! `FrameCounter.qml`: while mochid profiles, a window counts the frames it
//! draws and says so each second with `frames`. Nothing runs otherwise.
//!
//! A frame here is a render of the window's root view, which gpui does once
//! per frame it draws.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{Context, SharedString, Task};
use mochi_ui_kit::DaemonExt as _;
use mochi_ui_kit::daemon::ClientMessage;

pub(crate) struct FrameCounter {
    /// Which of the shell's windows: `island` or `desktop`.
    surface: &'static str,
    frames: Rc<Cell<u32>>,
    task: Option<Task<()>>,
}

impl FrameCounter {
    pub(crate) fn new(surface: &'static str) -> Self {
        Self {
            surface,
            frames: Rc::default(),
            task: None,
        }
    }

    /// Call at the top of the root view's `render`.
    pub(crate) fn frame<V: 'static>(&mut self, output: &SharedString, cx: &mut Context<V>) {
        let profiling = cx.daemon().profiling();
        if profiling {
            self.frames.set(self.frames.get() + 1);
        }
        if profiling == self.task.is_some() {
            return;
        }
        if !profiling {
            self.task = None;
            return;
        }
        self.frames.set(0);
        let frames = self.frames.clone();
        let output = output.to_string();
        let surface = self.surface.to_owned();
        self.task = Some(cx.spawn(async move |_, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let message = ClientMessage::Frames {
                    output: output.clone(),
                    surface: surface.clone(),
                    frames: frames.replace(0),
                };
                cx.update(|cx| cx.daemon().send(&message));
            }
        }));
    }
}
