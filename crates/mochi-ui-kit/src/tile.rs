//! Tile (`Tile.qml`).

use std::rc::Rc;

use gpui::{
    App, ClickEvent, ElementId, InteractiveElement, IntoElement, ParentElement, Refineable,
    RenderOnce, SharedString, StatefulInteractiveElement, StyleRefinement, Styled, Window, div,
    prelude::FluentBuilder, px,
};

use crate::button::OnClick;
use crate::small::look::{self, Look, Turn, child_id, hovered, symbol, track_hover, tween};

/// A tile's fill when checked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TileTone {
    #[default]
    Accent,
    Danger,
}

/// A control-center tile: an icon and a title, with an optional subtitle.
/// Vertical tiles stack them, for actions; horizontal ones put a round icon
/// beside the text, for toggles like Wi-Fi. `checked` fills it with its
/// tone. `Tile.qml`.
#[derive(IntoElement)]
pub struct Tile {
    id: ElementId,
    icon: SharedString,
    title: SharedString,
    subtitle: SharedString,
    checked: bool,
    tone: TileTone,
    vertical: bool,
    height: Option<f32>,
    on_click: Option<OnClick>,
    style: StyleRefinement,
}

pub fn tile(
    id: impl Into<ElementId>,
    icon: impl Into<SharedString>,
    title: impl Into<SharedString>,
) -> Tile {
    Tile {
        id: id.into(),
        icon: icon.into(),
        title: title.into(),
        subtitle: SharedString::default(),
        checked: false,
        tone: TileTone::Accent,
        vertical: true,
        height: None,
        on_click: None,
        style: StyleRefinement::default(),
    }
}

impl Tile {
    pub fn subtitle(mut self, subtitle: impl Into<SharedString>) -> Self {
        self.subtitle = subtitle.into();
        self
    }

    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }

    pub fn tone(mut self, tone: TileTone) -> Self {
        self.tone = tone;
        self
    }

    /// Icon beside the text instead of above it.
    pub fn horizontal(mut self) -> Self {
        self.vertical = false;
        self
    }

    /// The tile's height. A horizontal tile shorter than 48 shrinks its
    /// round icon to fit, like a control center card's one row.
    pub fn height(mut self, height: f32) -> Self {
        self.height = Some(height);
        self
    }

    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }
}

impl Styled for Tile {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Tile {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = Look::get(cx);
        let hover = hovered(&self.id, window, cx);
        let tone = match self.tone {
            TileTone::Accent => t.accent,
            TileTone::Danger => t.danger,
        };
        let ink = if self.checked && self.tone == TileTone::Accent {
            t.on_accent
        } else {
            t.foreground
        };
        let target = if self.checked {
            tone
        } else if *hover.read(cx) {
            t.raised
        } else {
            t.surface
        };
        let fill = tween(
            child_id(&self.id, "fill"),
            target,
            t.fast,
            look::linear,
            window,
            cx,
        );
        let (width, default_height) = if self.vertical {
            (120., 112.) // design: Tile.qml's vertical size
        } else {
            (220., 64.) // design: Tile.qml's horizontal size
        };
        let height = self.height.unwrap_or(default_height);
        let title = div()
            .font_family(t.font_family.clone())
            .line_height(gpui::relative(look::LINE_HEIGHT))
            .text_size(px(t.text_body))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(ink)
            .whitespace_nowrap()
            .overflow_hidden()
            .text_ellipsis()
            .child(self.title);

        let body = if self.vertical {
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(t.space_medium))
                .child(symbol(&self.icon, 26., ink, Turn::None, &t)) // design: Tile.qml's icon
                .child(title)
        } else {
            let disc = 40f32.min(height - t.space_small); // design: Tile.qml's round icon
            div()
                .flex()
                .items_center()
                .w_full()
                .px(px(t.space_medium))
                .gap(px(t.space_medium))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(px(disc))
                        .rounded(px(disc / 2.))
                        .bg(if self.checked {
                            t.on_accent.opacity(0.15)
                        } else {
                            t.raised
                        })
                        .child(symbol(&self.icon, 20., ink, Turn::None, &t)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(title)
                        .when(!self.subtitle.is_empty(), |d| {
                            d.child(
                                div()
                                    .font_family(t.font_family.clone())
                                    .line_height(gpui::relative(look::LINE_HEIGHT))
                                    .text_size(px(t.text_caption))
                                    .text_color(if self.checked { ink } else { t.muted })
                                    .when(self.checked, |d| d.opacity(0.75))
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .child(self.subtitle),
                            )
                        }),
                )
        };

        let on_click = self.on_click;
        let mut root = div()
            .id(self.id.clone())
            .flex()
            .items_center()
            .justify_center()
            .w(px(width))
            .h(px(height))
            .rounded(px(t.radius_surface))
            .bg(fill)
            .cursor_pointer()
            .on_hover(track_hover(&hover))
            .on_click(move |event, window, cx| {
                if let Some(f) = &on_click {
                    cx.stop_propagation();
                    f(event, window, cx);
                }
            })
            .child(body);
        root.style().refine(&self.style);
        root
    }
}

look::debug_by_id!(Tile);
