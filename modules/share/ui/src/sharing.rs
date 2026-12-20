//! `Sharing.qml`: the bubble while something shares the screen: a screen in
//! the accent color, breathing, so it's hard to forget. The breathing is
//! decorative and loops, so it follows a `Ticker`.

use gpui::{
    Context, IntoElement, ParentElement as _, Render, SharedString, Styled as _, Window, div, px,
};
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::ticker::Ticker;
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, Value, ViewInit, WindowInfo, ease,
};

use crate::MODULE;

// design: Sharing.qml is 26 pixels square, its icon 16
const SIZE: f32 = 26.;
const ICON: f32 = 16.;
// design: Sharing.qml breathes down to 45% and back, 1100 ms each way
const LOW: f32 = 0.45;
const BREATH_MS: f32 = 1100.;

/// The icon's opacity `now` ms into the loop, each way taking `each_ms`:
/// from 1 down to 0.45 and back up, easing in and out.
fn breath(now: f64, each_ms: f32) -> f32 {
    let each = f64::from(each_ms.max(1.));
    let at = now.rem_euclid(each * 2.);
    let (t, down) = if at < each {
        (at / each, true)
    } else {
        ((at - each) / each, false)
    };
    let eased = ease::in_out_sine(t as f32);
    if down {
        1. - (1. - LOW) * eased
    } else {
        LOW + (1. - LOW) * eased
    }
}

pub(crate) struct Sharing {
    window: WindowInfo,
    ticker: Ticker,
}

impl MochiView for Sharing {
    fn new(_value: &Value, init: ViewInit, _window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {
            window: init.window,
            ticker: Ticker::new(),
        }
    }

    fn set_payload(&mut self, _value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
    }

    fn tooltip(&self) -> Option<SharedString> {
        Some("Your screen is being shared".into())
    }
}

impl Render for Sharing {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        // Under reduced motion each way takes 0 ms: the icon holds still.
        let each = t.duration(BREATH_MS).as_secs_f32() * 1000.;
        let running = cx.daemon().shows(&self.window) && each > 0.;
        self.ticker.set_running(running, cx);
        let opacity = if each > 0. {
            breath(self.ticker.now(cx), each)
        } else {
            1.
        };
        div()
            .size(px(SIZE))
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .opacity(opacity)
                    .child(symbol("screen_share").size(ICON).color(t.accent)),
            )
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Sharing>(MODULE, "Sharing");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_breathes_down_and_back() {
        assert!((breath(0., 1100.) - 1.).abs() < 1e-4);
        assert!((breath(550., 1100.) - 0.725).abs() < 1e-3);
        assert!((breath(1100., 1100.) - LOW).abs() < 1e-4);
        assert!((breath(2200., 1100.) - 1.).abs() < 1e-4);
        assert!((breath(1650., 1100.) - 0.725).abs() < 1e-3);
    }
}
