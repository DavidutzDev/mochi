//! Badge, SectionLabel, PanelHeader, ProgressBar and Credit (`Badge.qml`,
//! `SectionLabel.qml`, `PanelHeader.qml`, `ProgressBar.qml`, `Credit.qml`).
//!
//! `Pulse.qml`, the shared 33 ms clock, is `ticker.rs` (W0-B).

use std::rc::Rc;

use gpui::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, Hsla, InteractiveElement, IntoElement,
    ParentElement, Refineable, RenderOnce, SharedString, StatefulInteractiveElement,
    StyleRefinement, Styled, Window, div, prelude::FluentBuilder, px, relative,
};

#[path = "look.rs"]
pub mod look;

use crate::button::icon_button;
use look::{Look, Turn, child_id, hovered, symbol, track_hover, tween};

/// A count in an accent circle, like missed notifications; "99+" past 99.
/// `Badge.qml`.
pub fn badge(count: u32, cx: &App) -> impl IntoElement + use<> {
    let t = Look::get(cx);
    let text = if count > 99 {
        "99+".to_owned()
    } else {
        count.to_string()
    };
    let height = 15.; // design: Badge.qml's implicitHeight
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .h(px(height))
        .min_w(px(height))
        .px(px(3.5)) // design: Badge.qml's 7 pixels around the count
        .rounded(px(height / 2.))
        .bg(t.accent)
        .font_family(t.font_family.clone())
        .line_height(relative(look::LINE_HEIGHT))
        .text_size(px(9.)) // design: fits inside the 14 pixel dot
        .line_height(px(height))
        .font_weight(FontWeight::BOLD)
        .text_color(t.on_accent)
        .child(text)
}

/// `text` with `spacing` pixels after every character, like QML's
/// `font.letterSpacing` (Qt adds it after the last one too). Each character
/// is its own element, so kerning between them is lost and the text can't
/// be selected: fine for short labels and codes ("TO-DO", a pairing code).
/// gpui has no letter spacing in its text style; see
/// docs/gpui-port/reports/KIT.md. The font, size and color come from the
/// parent, or from the returned row's own style.
pub fn letter_spaced(text: impl Into<SharedString>, spacing: f32) -> gpui::Div {
    let text: SharedString = text.into();
    div()
        .flex()
        .flex_row()
        .flex_none()
        .children(text.chars().map(|c| {
            div()
                .flex_none()
                .whitespace_nowrap()
                .mr(px(spacing))
                .child(SharedString::from(c.to_string()))
        }))
}

/// The small label above a group of controls, like "Session".
/// `SectionLabel.qml`.
pub fn section_label(text: impl Into<SharedString>, cx: &App) -> impl IntoElement {
    let text: SharedString = text.into();
    let t = Look::get(cx);
    div()
        .font_family(t.font_family.clone())
        .line_height(relative(look::LINE_HEIGHT))
        .text_size(px(t.text_caption))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(t.muted)
        .child(text)
}

/// The top of a page or panel: a back button when `on_back` is set, an
/// icon, the title, and the trailing children on the right, like icon
/// buttons. `PanelHeader.qml`.
#[derive(IntoElement)]
pub struct PanelHeader {
    id: ElementId,
    title: SharedString,
    icon: Option<SharedString>,
    icon_color: Option<Hsla>,
    on_back: Option<crate::button::OnClick>,
    trailing: Vec<AnyElement>,
}

pub fn panel_header(id: impl Into<ElementId>, title: impl Into<SharedString>) -> PanelHeader {
    PanelHeader {
        id: id.into(),
        title: title.into(),
        icon: None,
        icon_color: None,
        on_back: None,
        trailing: Vec::new(),
    }
}

impl PanelHeader {
    pub fn icon(mut self, icon: impl Into<SharedString>) -> Self {
        let icon = icon.into();
        self.icon = (!icon.is_empty()).then_some(icon);
        self
    }

    /// The icon's color, `foreground` by default.
    pub fn icon_color(mut self, color: Hsla) -> Self {
        self.icon_color = Some(color);
        self
    }

    /// Shows the back button, which calls `f`.
    pub fn on_back(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_back = Some(Rc::new(f));
        self
    }
}

impl ParentElement for PanelHeader {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.trailing.extend(elements);
    }
}

impl RenderOnce for PanelHeader {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = Look::get(cx);
        let lead = div()
            .flex()
            .items_center()
            .gap(px(t.space_small))
            .min_w_0()
            .when_some(self.on_back, |d, on_back| {
                d.child(
                    icon_button(child_id(&self.id, "back"), "chevron")
                        .turn(Turn::Half)
                        .on_click(move |event, window, cx| on_back(event, window, cx)),
                )
            })
            .when_some(self.icon, |d, icon| {
                d.child(symbol(
                    &icon,
                    t.text_title + t.space_tiny,
                    self.icon_color.unwrap_or(t.foreground),
                    Turn::None,
                    &t,
                ))
            })
            .child(
                div()
                    .font_family(t.font_family.clone())
                    .line_height(relative(look::LINE_HEIGHT))
                    .text_size(px(t.text_title))
                    .font_weight(t.weight_title)
                    .text_color(t.foreground)
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(self.title),
            );
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(t.space_small))
            .h(px(t.control_height))
            .child(lead)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(t.space_tiny))
                    .children(self.trailing),
            )
    }
}

/// How far along something is, from 0 to 1, as a 4 pixel bar. Not
/// interactive; Slider is. `ProgressBar.qml`. Width follows the parent.
#[derive(IntoElement)]
pub struct ProgressBar {
    id: ElementId,
    value: f32,
    fill: Option<Hsla>,
    style: StyleRefinement,
}

pub fn progress_bar(id: impl Into<ElementId>, value: f32) -> ProgressBar {
    ProgressBar {
        id: id.into(),
        value,
        fill: None,
        style: StyleRefinement::default(),
    }
}

impl ProgressBar {
    /// The bar's color, `foreground` by default.
    pub fn fill(mut self, color: Hsla) -> Self {
        self.fill = Some(color);
        self
    }
}

impl Styled for ProgressBar {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for ProgressBar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = Look::get(cx);
        let target = if self.value.is_finite() {
            self.value.clamp(0., 1.)
        } else {
            0.
        };
        let shown = tween(
            child_id(&self.id, "value"),
            target,
            t.fast,
            look::out_cubic,
            window,
            cx,
        );
        let height = 4.; // design: ProgressBar.qml's implicitHeight
        let mut root = div()
            .w(px(160.)) // design: ProgressBar.qml's implicitWidth
            .h(px(height))
            .rounded_full()
            .bg(t.raised)
            .child(
                div()
                    .h_full()
                    .w(relative(shown))
                    .rounded_full()
                    .bg(self.fill.unwrap_or(t.foreground)),
            );
        root.style().refine(&self.style);
        root
    }
}

/// A credit at the bottom of a module's settings page: whose work inspired
/// the module, and "See repo". `Credit.qml`. The QML sends
/// `settings open-link <link>` itself; here `on_open` does, so the owner
/// calls `daemon.command("settings", "open-link", [link])`.
#[derive(IntoElement)]
pub struct Credit {
    id: ElementId,
    author: SharedString,
    on_open: Option<crate::button::OnClick>,
}

pub fn credit(id: impl Into<ElementId>, author: impl Into<SharedString>) -> Credit {
    Credit {
        id: id.into(),
        author: author.into(),
        on_open: None,
    }
}

impl Credit {
    pub fn on_open(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_open = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for Credit {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = Look::get(cx);
        let link_id = child_id(&self.id, "repo");
        let over = hovered(&link_id, window, cx);
        let focus = window
            .use_keyed_state(child_id(&self.id, "focus"), cx, |_, cx| cx.focus_handle())
            .read(cx)
            .clone();
        let lit = look::keyboard_focused(&self.id, &focus, window, cx) || *over.read(cx);
        div()
            .flex()
            .flex_col()
            .gap(px(2.)) // design: Credit.qml's spacing
            .font_family(t.font_family.clone())
            .line_height(relative(look::LINE_HEIGHT))
            .text_size(px(t.text_caption))
            .child(div().text_color(t.muted).child(format!(
                "This module is inspired by the work of {}.",
                self.author
            )))
            .child(
                div().flex().child(
                    div()
                        .id(link_id)
                        .track_focus(&focus.tab_stop(true))
                        .text_color(if lit { t.foreground } else { t.muted })
                        .underline()
                        .cursor_pointer()
                        .on_hover(track_hover(&over))
                        .when_some(self.on_open, |d, on_open| {
                            d.on_click(move |event, window, cx| on_open(event, window, cx))
                        })
                        .child("See repo"),
                ),
            )
    }
}

look::debug_by_id!(PanelHeader, ProgressBar, Credit);
