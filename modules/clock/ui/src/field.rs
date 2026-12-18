//! `Field.qml`: a one-line text field on a raised fill, with a ring in the
//! accent color while it has the keyboard. Tab reaches it, Enter says
//! [`FieldEvent::Accepted`], and Escape goes on to the panel, which closes.
//! A helper component of the Calendar and Focus tabs, not a view the daemon
//! names.
//!
//! ```ignore
//! let field = cx.new(|cx| Field::new("Remind me to…", window, cx));
//! cx.subscribe(&field, |this, field, event, cx| match event {
//!     FieldEvent::Accepted => this.add(field.read(cx).text(cx), cx),
//!     FieldEvent::Changed => cx.notify(),
//! })
//! .detach();
//! // In render: `div().w(px(field::WIDTH)).child(field.clone())`; it
//! // fills the width it's given.
//! ```

use gpui::prelude::FluentBuilder as _;
use gpui::{
    App, AppContext as _, Context, Entity, EventEmitter, Focusable, InteractiveElement as _,
    IntoElement, MouseButton, ParentElement as _, Render, SharedString, Styled as _, Subscription,
    Window, div, px,
};
use mochi_ui_kit::daemon::EventKind;
use mochi_ui_kit::text_field::{TextEvent, TextField};
use mochi_ui_kit::{ActiveTheme as _, DaemonExt as _};

/// What a field tells its owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)] // design: read by the Calendar and Focus tabs (unit U10b)
pub(crate) enum FieldEvent {
    /// Enter: QML's `accepted`.
    Accepted,
    /// The text changed, by typing or by [`Field::set_text`].
    Changed,
}

/// Field.qml's implicit width: a field fills its parent, so the owner
/// puts it in a box this wide when nothing else sets the width.
#[allow(dead_code)] // design: used by the Calendar and Focus tabs (unit U10b)
pub(crate) const WIDTH: f32 = 160.;

/// The ring while it has the keyboard.
const RING: gpui::Pixels = px(2.); // design: Field.qml's border.width

pub(crate) struct Field {
    input: Entity<TextField>,
    /// `maximumLength`; none for no limit.
    maximum_length: Option<usize>,
    _events: Subscription,
}

impl EventEmitter<FieldEvent> for Field {}

impl Focusable for Field {
    fn focus_handle(&self, cx: &App) -> gpui::FocusHandle {
        self.input.read(cx).focus_handle(cx)
    }
}

#[allow(dead_code)] // design: used by the Calendar and Focus tabs (unit U10b)
impl Field {
    pub(crate) fn new(
        placeholder: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let placeholder = placeholder.into();
        let input = cx.new(|cx| {
            let mut input = TextField::new(cx);
            input.set_placeholder(placeholder, cx);
            input
        });
        let events = cx.subscribe_in(&input, window, |this, input, event, _, cx| match event {
            TextEvent::Changed => {
                this.clamp(input, cx);
                cx.emit(FieldEvent::Changed);
            }
            TextEvent::Submit => cx.emit(FieldEvent::Accepted),
            // The text field takes Escape; the panel closes on it.
            TextEvent::Escape => cx.daemon().event(EventKind::Dismiss),
            TextEvent::Up | TextEvent::Down => {}
        });
        Self {
            input,
            maximum_length: None,
            _events: events,
        }
    }

    pub(crate) fn text(&self, cx: &App) -> String {
        self.input.read(cx).text().to_owned()
    }

    pub(crate) fn set_text(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        let text = text.into();
        self.input.update(cx, |input, cx| input.set_text(text, cx));
    }

    pub(crate) fn set_placeholder(
        &mut self,
        text: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        let text = text.into();
        self.input
            .update(cx, |input, cx| input.set_placeholder(text, cx));
    }

    /// The most characters it takes, like `maximumLength`.
    pub(crate) fn set_maximum_length(&mut self, most: Option<usize>, cx: &mut Context<Self>) {
        self.maximum_length = most;
        let input = self.input.clone();
        self.clamp(&input, cx);
    }

    /// `focusInput()`: takes the keyboard and selects the text.
    pub(crate) fn focus_input(&self, window: &mut Window, cx: &mut App) {
        self.input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(cx);
        });
    }

    pub(crate) fn is_focused(&self, window: &Window, cx: &App) -> bool {
        self.input.read(cx).is_focused(window)
    }

    /// Cuts the text to `maximum_length` characters.
    fn clamp(&self, input: &Entity<TextField>, cx: &mut App) {
        let Some(most) = self.maximum_length else {
            return;
        };
        let text = input.read(cx).text();
        if text.chars().count() > most {
            let cut: String = text.chars().take(most).collect();
            input.update(cx, |input, cx| input.set_text(cut, cx));
        }
    }
}

impl Render for Field {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let focused = self.input.read(cx).is_focused(window);
        let input = self.input.clone();
        div()
            .id("field")
            .w_full()
            .h(t.control_height)
            .flex_none()
            .flex()
            .items_center()
            // The ring is inside the fill and doesn't move the text.
            .px(t.space_medium - if focused { RING } else { px(0.) })
            .rounded(t.radius_field)
            .bg(t.raised)
            .when(focused, |el| el.border(RING).border_color(t.accent))
            .cursor_text()
            // A click anywhere on the fill puts the cursor in.
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                cx.stop_propagation();
                input.update(cx, |input, cx| input.focus(window, cx));
            })
            .child(div().flex_1().overflow_hidden().child(self.input.clone()))
    }
}

/// A helper component, not a view the daemon names: nothing to register.
pub(crate) fn register(_reg: &mut mochi_ui_kit::Registry) {}
