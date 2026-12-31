//! Button, IconButton, ActionButton and CopyButton (`Button.qml`,
//! `IconButton.qml`, `ActionButton.qml`, `CopyButton.qml`).

use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnyElement, App, ClickEvent, ElementId, FocusHandle, InteractiveElement, IntoElement,
    ParentElement, Refineable, RenderOnce, SharedString, StatefulInteractiveElement,
    StyleRefinement, Styled, Task, Window, deferred, div, prelude::FluentBuilder, px,
};

use crate::small::look::{
    self, Look, Turn, child_id, hovered, lighter, symbol, track_hover, tween,
};

/// A click handler, shared so a control can hand it to more than one part.
pub type OnClick = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// A handler that gets a string, like the format a CopyButton copies or
/// the value a Segmented picks.
pub type OnText = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// A button's colors.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    /// `raised`, `highlight` when hovered.
    #[default]
    Neutral,
    /// `accent` with `on_accent` ink.
    Accent,
    /// `danger`.
    Danger,
    /// No fill until hovered.
    Ghost,
}

impl Tone {
    /// From QML's `tone` strings; anything unknown is neutral.
    pub fn parse(name: &str) -> Self {
        match name {
            "accent" => Self::Accent,
            "danger" => Self::Danger,
            "ghost" => Self::Ghost,
            _ => Self::Neutral,
        }
    }

    /// The fill at rest and when hovered.
    fn fills(self, t: &Look) -> (gpui::Hsla, gpui::Hsla) {
        match self {
            Self::Accent => (t.accent, lighter(t.accent, 1.12)),
            Self::Danger => (t.danger, lighter(t.danger, 1.12)),
            Self::Ghost => (gpui::transparent_black(), t.raised),
            Self::Neutral => (t.raised, t.highlight),
        }
    }
}

/// A pill button with text, an icon, or both; with only an icon it's
/// round. `Button.qml`.
#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    text: Option<SharedString>,
    icon: Option<SharedString>,
    turn: Turn,
    tone: Tone,
    icon_size: f32,
    height: f32,
    disabled: bool,
    focus: Option<FocusHandle>,
    on_click: Option<OnClick>,
    style: StyleRefinement,
}

/// A [`Button`], 30 pixels tall, neutral.
pub fn button(id: impl Into<ElementId>) -> Button {
    Button {
        id: id.into(),
        text: None,
        icon: None,
        turn: Turn::None,
        tone: Tone::Neutral,
        icon_size: 15.,
        height: 30., // design: Button.qml's implicitHeight
        disabled: false,
        focus: None,
        on_click: None,
        style: StyleRefinement::default(),
    }
}

/// A round icon button sized from its icon (18 pixels unless
/// [`Button::size`] says otherwise), no fill until hovered: media controls,
/// close buttons. `IconButton.qml`.
pub fn icon_button(id: impl Into<ElementId>, icon: impl Into<SharedString>) -> Button {
    button(id).icon(icon).tone(Tone::Ghost).size(18.)
}

impl Button {
    pub fn text(mut self, text: impl Into<SharedString>) -> Self {
        let text = text.into();
        self.text = (!text.is_empty()).then_some(text);
        self
    }

    pub fn icon(mut self, icon: impl Into<SharedString>) -> Self {
        let icon = icon.into();
        self.icon = (!icon.is_empty()).then_some(icon);
        self
    }

    /// Turns the icon, like the chevron of a back button.
    pub fn turn(mut self, turn: Turn) -> Self {
        self.turn = turn;
        self
    }

    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }

    /// The icon's size, 15 by default.
    pub fn icon_size(mut self, size: f32) -> Self {
        self.icon_size = size;
        self
    }

    /// IconButton's `size`: the icon is `size` and the button `size + 14`.
    pub fn size(mut self, size: f32) -> Self {
        self.icon_size = size;
        self.height = size + 14.;
        self
    }

    /// Dimmed to 40% and not clickable, QML's `enabled: false`.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }

    /// Makes it a tab stop with a focus ring, pressed by Enter or Space:
    /// what [`action_button`] gives.
    pub fn focusable(mut self, focus: FocusHandle) -> Self {
        self.focus = Some(focus);
        self
    }
}

impl Styled for Button {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = Look::get(cx);
        let enabled = !self.disabled;
        let hover = hovered(&self.id, window, cx);
        let over = enabled && *hover.read(cx);
        let (rest, lit) = self.tone.fills(&t);
        let fill = tween(
            child_id(&self.id, "fill"),
            if over { lit } else { rest },
            t.fast,
            look::linear,
            window,
            cx,
        );
        let ink = match self.tone {
            Tone::Accent => t.on_accent,
            Tone::Danger => crate::contrast::ink_on(t.danger, t.foreground, t.background),
            Tone::Neutral | Tone::Ghost => t.foreground,
        };
        let focused = match &self.focus {
            Some(focus) => look::keyboard_focused(&self.id, focus, window, cx),
            None => false,
        };
        let height = self.height;
        let round = self.text.is_none();

        let mut root = div()
            .id(self.id.clone())
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap(px(t.space_small))
            .h(px(height))
            .rounded(px(height / 2.))
            .bg(fill)
            .when(round, |d| d.w(px(height)))
            .when(!round, |d| d.px(px(12.))) // design: Button.qml's 24 pixels around the content
            .when(!enabled, |d| d.opacity(0.4))
            .on_hover(track_hover(&hover))
            .when_some(self.icon, |d, icon| {
                d.child(symbol(&icon, self.icon_size, ink, self.turn, &t))
            })
            .when_some(self.text, |d, text| {
                d.child(
                    div()
                        .font_family(t.font_family.clone())
                        .line_height(gpui::relative(look::LINE_HEIGHT))
                        .text_size(px(t.text_caption))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(ink)
                        .whitespace_nowrap()
                        .child(text),
                )
            });
        if let Some(focus) = &self.focus {
            root = root.track_focus(&focus.clone().tab_stop(enabled));
        }
        if focused {
            // ActionButton's ring: 3 pixels outside, 2 wide.
            root = root.child(
                div()
                    .absolute()
                    .top(px(-3.))
                    .left(px(-3.))
                    .right(px(-3.))
                    .bottom(px(-3.))
                    .rounded(px(height / 2. + 3.))
                    .border_2()
                    .border_color(t.accent),
            );
        }
        if enabled {
            root = root.cursor_pointer();
            if let Some(on_click) = self.on_click {
                root = root.on_click(move |event, window, cx| {
                    cx.stop_propagation();
                    on_click(event, window, cx);
                });
            }
        }
        root.style().refine(&self.style);
        root
    }
}

/// A [`Button`] the keyboard reaches with Tab and presses with Enter or
/// Space, with a ring while it has focus. `ActionButton.qml`. The handle is
/// kept per `id`, so the same id keeps its focus across frames.
pub fn action_button(id: impl Into<ElementId>, window: &mut Window, cx: &mut App) -> Button {
    let id = id.into();
    let focus = window
        .use_keyed_state(child_id(&id, "focus"), cx, |_, cx| cx.focus_handle())
        .read(cx)
        .clone();
    button(id).focusable(focus)
}

/// One of CopyButton's formats: `label` in its menu, `format` the argument
/// of the copy action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CopyFormat {
    pub label: SharedString,
    pub format: SharedString,
}

impl CopyFormat {
    pub fn new(label: impl Into<SharedString>, format: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            format: format.into(),
        }
    }
}

#[derive(Default)]
struct CopyState {
    open: bool,
    /// Holds the "Copied" moment; dropping it ends the moment early.
    done: Option<Task<()>>,
}

/// "Copy", and an arrow with the other formats. `CopyButton.qml`.
///
/// The QML runs `Daemon.command(module, action, [format])` itself; here
/// `on_copy` gets the format and the owner sends the command, like
/// `daemon.command("widgets", "copy", ["toml"])`. The first format is what
/// the button itself copies. The menu opens above, or below with `down`;
/// the button says "Copied" for 1.5 s after.
#[derive(IntoElement)]
pub struct CopyButton {
    id: ElementId,
    formats: Vec<CopyFormat>,
    down: bool,
    on_copy: Option<OnText>,
    style: StyleRefinement,
}

/// A [`CopyButton`] with QML's default formats, TOML and Nix.
pub fn copy_button(id: impl Into<ElementId>) -> CopyButton {
    CopyButton {
        id: id.into(),
        formats: vec![
            CopyFormat::new("Copy as TOML", "toml"),
            CopyFormat::new("Copy as Nix", "nix"),
        ],
        down: false,
        on_copy: None,
        style: StyleRefinement::default(),
    }
}

impl CopyButton {
    /// The formats, the button's own first.
    pub fn formats(mut self, formats: Vec<CopyFormat>) -> Self {
        self.formats = formats;
        self
    }

    /// Opens the menu below instead of above.
    pub fn down(mut self, down: bool) -> Self {
        self.down = down;
        self
    }

    pub fn on_copy(mut self, f: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self {
        self.on_copy = Some(Rc::new(f));
        self
    }
}

/// Sizes go onto the button, like `width: parent.width / 2` in QML: the
/// "Copy" half then takes the room the arrow leaves, its label centered.
impl Styled for CopyButton {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for CopyButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = Look::get(cx);
        let sized = self.style.size.width.is_some() || self.style.flex_grow.is_some();
        let state =
            window.use_keyed_state(child_id(&self.id, "state"), cx, |_, _| CopyState::default());
        let (open, done) = {
            let s = state.read(cx);
            (s.open, s.done.is_some())
        };
        let height = 30.; // design: CopyButton.qml's implicitHeight
        let arrow_width = height + t.space_tiny;

        let copy = {
            let state = state.clone();
            let on_copy = self.on_copy.clone();
            Rc::new(move |format: &str, window: &mut Window, cx: &mut App| {
                if let Some(on_copy) = &on_copy {
                    on_copy(format, window, cx);
                }
                state.update(cx, |s, cx| {
                    s.open = false;
                    s.done = Some(cx.spawn(async move |this, cx| {
                        cx.background_executor()
                            .timer(Duration::from_millis(1500))
                            .await;
                        let _ = this.update(cx, |s, cx| {
                            s.done = None;
                            cx.notify();
                        });
                    }));
                    cx.notify();
                });
            })
        };

        let main_hover = hovered(&child_id(&self.id, "main"), window, cx);
        let arrow_hover = hovered(&child_id(&self.id, "arrow"), window, cx);
        let first = self.formats.first().map(|f| f.format.clone());

        let main = div()
            .id(child_id(&self.id, "main"))
            .flex()
            .when(sized, |d| d.flex_1())
            .items_center()
            .justify_center()
            .gap(px(t.space_small))
            .h_full()
            .pl(px(t.space_huge / 2.))
            .pr(px(t.space_huge / 2.))
            .rounded_l(px(height / 2.))
            .when(*main_hover.read(cx), |d| d.bg(t.highlight))
            .cursor_pointer()
            .on_hover(track_hover(&main_hover))
            .on_click({
                let copy = copy.clone();
                move |_, window, cx| {
                    cx.stop_propagation();
                    if let Some(format) = &first {
                        copy(format, window, cx);
                    }
                }
            })
            .child(symbol(
                if done { "check" } else { "copy" },
                15.,
                t.foreground,
                Turn::None,
                &t,
            ))
            .child(
                div()
                    .font_family(t.font_family.clone())
                    .line_height(gpui::relative(look::LINE_HEIGHT))
                    .text_size(px(t.text_caption))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(t.foreground)
                    .whitespace_nowrap()
                    .child(if done { "Copied" } else { "Copy" }),
            );

        let divider = div()
            .w(px(1.))
            .h(px(height - t.space_small * 2.))
            .bg(t.highlight);

        let arrow = div()
            .id(child_id(&self.id, "arrow"))
            .flex()
            .items_center()
            .justify_center()
            .w(px(arrow_width))
            .h_full()
            .rounded_r(px(height / 2.))
            .when(*arrow_hover.read(cx), |d| d.bg(t.highlight))
            .cursor_pointer()
            .on_hover(track_hover(&arrow_hover))
            .on_click({
                let state = state.clone();
                move |_, _, cx| {
                    cx.stop_propagation();
                    state.update(cx, |s, cx| {
                        s.open = !s.open;
                        cx.notify();
                    })
                }
            })
            .child(symbol(
                "chevron",
                12.,
                t.foreground,
                if open {
                    Turn::ThreeQuarters
                } else {
                    Turn::Quarter
                },
                &t,
            ));

        let pill = div()
            .flex()
            .items_center()
            .when(sized, |d| d.w_full())
            .h(px(height))
            .rounded(px(height / 2.))
            .bg(t.raised)
            .child(main)
            .child(divider)
            .child(arrow);

        let menu = open.then(|| {
            let rows: Vec<AnyElement> = self
                .formats
                .iter()
                .enumerate()
                .map(|(index, format)| {
                    let row_id = ElementId::NamedChild(
                        std::sync::Arc::new(child_id(&self.id, "format")),
                        SharedString::from(index.to_string()),
                    );
                    let row_hover = hovered(&row_id, window, cx);
                    let copy = copy.clone();
                    let value = format.format.clone();
                    div()
                        .id(row_id)
                        .flex()
                        .items_center()
                        .h(px(t.control_height))
                        .px(px(t.space_medium))
                        .rounded(px(t.radius_control))
                        .when(*row_hover.read(cx), |d| d.bg(t.highlight))
                        .cursor_pointer()
                        .on_hover(track_hover(&row_hover))
                        .on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            copy(&value, window, cx);
                        })
                        .font_family(t.font_family.clone())
                        .line_height(gpui::relative(look::LINE_HEIGHT))
                        .text_size(px(t.text_body))
                        .text_color(t.foreground)
                        .whitespace_nowrap()
                        .child(format.label.clone())
                        .into_any_element()
                })
                .collect();
            let body = div()
                .absolute()
                .right_0()
                .min_w(px(150.)) // design: CopyButton.qml's narrowest menu
                .w_full()
                .p(px(t.space_tiny))
                .rounded(px(t.radius_field))
                .bg(t.raised)
                .occlude()
                .children(rows);
            let body = if self.down {
                body.top(px(height + t.space_tiny))
            } else {
                body.bottom(px(height + t.space_tiny))
            };
            deferred(body).with_priority(10)
        });

        let mut root = div().relative().flex_none().child(pill);
        root.style().refine(&self.style);
        root.when_some(menu, |d, menu| d.child(menu))
    }
}

crate::small::look::debug_by_id!(Button, CopyButton);
