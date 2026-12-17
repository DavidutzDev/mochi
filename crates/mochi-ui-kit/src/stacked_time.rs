//! `StackedTime`: a big clock's numerals, the hour above the minutes, as
//! large as the box allows, with an optional line under them, like the
//! date. The owner formats the parts, so a clock in another time zone or
//! with 12 hours works the same. The digits roll as they change.

use gpui::{
    App, ElementId, FontWeight, Hsla, IntoElement, ParentElement, RenderOnce, SharedString,
    Styled, Window, container_query, div, font, px,
};

use crate::theme::ActiveTheme as _;
use crate::rolling_text::{digit_metrics, rolling_text, tabular};

/// Where the lines sit across the box.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    Left,
    #[default]
    Center,
    Right,
}

/// The numerals' layout in a box, from the font's measures at a size of
/// 100 (QML's `reference`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StackLayout {
    pub pixel_size: f32,
    pub date_size: f32,
    /// The top of each line's box.
    pub upper: f32,
    pub lower: f32,
    pub date: f32,
}

/// How far apart the numerals are, and the date from them, per pixel of
/// the numerals' size.
const BETWEEN: f32 = 0.08;
const BEFORE_DATE: f32 = 0.12;

/// Works out `StackedTime.qml`'s layout. `digit`, `above` and `zero` are
/// the ink height of a 0, the space above it in its line and its advance,
/// each at size 100 divided by 100; `chars` is the longer line's length;
/// `date_height` the date's line height at its size, or `None` without a
/// date; `caption` the smallest size.
#[allow(clippy::too_many_arguments)]
pub fn stack_layout(
    width: f32,
    height: f32,
    digit: f32,
    above: f32,
    zero: f32,
    chars: usize,
    date_height: impl Fn(f32) -> f32,
    has_date: bool,
    caption: f32,
) -> StackLayout {
    let wide = chars.max(1) as f32 * zero;
    let tall = digit * 2. + BETWEEN + if has_date { BEFORE_DATE + 0.17 * 1.3 } else { 0. };
    let pixel_size = caption.max((height / tall).min(width / wide).floor());
    let date_size = caption.max((pixel_size * 0.17).round());
    let block = pixel_size * (digit * 2. + BETWEEN)
        + if has_date {
            pixel_size * BEFORE_DATE + date_height(date_size)
        } else {
            0.
        };
    let top = (height - block) / 2.;
    StackLayout {
        pixel_size,
        date_size,
        upper: top - pixel_size * above,
        lower: top + pixel_size * (digit + BETWEEN - above),
        date: top + pixel_size * (digit * 2. + BETWEEN + BEFORE_DATE),
    }
}

#[derive(Debug, IntoElement)]
pub struct StackedTime {
    id: ElementId,
    hours: SharedString,
    minutes: SharedString,
    date: SharedString,
    color: Option<Hsla>,
    date_color: Option<Hsla>,
    weight: Option<FontWeight>,
    family: Option<SharedString>,
    date_font: Option<(SharedString, FontWeight)>,
    caption: Option<f32>,
    align: Align,
    animated: bool,
    move_ms: Option<f32>,
    size: Option<(f32, f32)>,
}

/// Hours above minutes. It fills its parent unless given a size.
pub fn stacked_time(
    id: impl Into<ElementId>,
    hours: impl Into<SharedString>,
    minutes: impl Into<SharedString>,
) -> StackedTime {
    StackedTime {
        id: id.into(),
        hours: hours.into(),
        minutes: minutes.into(),
        date: SharedString::default(),
        color: None,
        date_color: None,
        weight: None,
        family: None,
        date_font: None,
        caption: None,
        align: Align::Center,
        animated: true,
        move_ms: None,
        size: None,
    }
}

impl StackedTime {
    /// A line under the numerals, like "Wed 7 Oct"; none when empty.
    pub fn date(mut self, date: impl Into<SharedString>) -> Self {
        self.date = date.into();
        self
    }
    pub fn color(mut self, color: impl Into<Hsla>) -> Self {
        self.color = Some(color.into());
        self
    }
    pub fn date_color(mut self, color: impl Into<Hsla>) -> Self {
        self.date_color = Some(color.into());
        self
    }
    pub fn weight(mut self, weight: FontWeight) -> Self {
        self.weight = Some(weight);
        self
    }
    /// The numerals' family, the theme's `display_family`.
    pub fn family(mut self, family: impl Into<SharedString>) -> Self {
        self.family = Some(family.into());
        self
    }
    /// The date's family and weight, the theme's text family and label
    /// weight.
    pub fn date_font(mut self, family: impl Into<SharedString>, weight: FontWeight) -> Self {
        self.date_font = Some((family.into(), weight));
        self
    }
    /// The smallest size, `t.text_caption`.
    pub fn caption(mut self, size: f32) -> Self {
        self.caption = Some(size);
        self
    }
    pub fn align(mut self, align: Align) -> Self {
        self.align = align;
        self
    }
    pub fn animated(mut self, animated: bool) -> Self {
        self.animated = animated;
        self
    }
    pub fn move_ms(mut self, ms: f32) -> Self {
        self.move_ms = Some(ms);
        self
    }
    pub fn size(mut self, width: f32, height: f32) -> Self {
        self.size = Some((width, height));
        self
    }
}

impl RenderOnce for StackedTime {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let size = self.size;
        let theme = cx.theme();
        let color = self.color.unwrap_or(theme.foreground);
        let date_color = self.date_color.unwrap_or(theme.muted);
        let weight = self.weight.unwrap_or(theme.weight_title);
        let family = self
            .family
            .clone()
            .unwrap_or_else(|| theme.display_family.clone());
        let (date_family, date_weight) = self
            .date_font
            .clone()
            .unwrap_or_else(|| (theme.font_family.clone(), theme.weight_label));
        let caption = self.caption.unwrap_or(f32::from(theme.text_caption));
        let move_ms = self
            .move_ms
            .unwrap_or(theme.move_.as_secs_f32() * 1000.);
        let animated = self.animated && move_ms > 0.;
        let query = container_query(move |area, window, _| {
            let (width, height) = (f32::from(area.width), f32::from(area.height));
            let mut numerals = font(family.clone());
            numerals.weight = weight;
            numerals.features = tabular();
            let reference = digit_metrics(window, &numerals, px(100.));
            let digit = reference.digit / 100.;
            let above = (reference.ascent - reference.digit) / 100.;
            let zero = reference.zero / 100.;
            let chars = self.hours.chars().count().max(self.minutes.chars().count());
            let mut date_font = font(date_family.clone());
            date_font.weight = date_weight;
            let has_date = !self.date.is_empty();
            let layout = stack_layout(
                width,
                height,
                digit,
                above,
                zero,
                chars,
                |size| digit_metrics(window, &date_font, px(size)).line(),
                has_date,
                caption,
            );
            let date_line = digit_metrics(window, &date_font, px(layout.date_size)).line();
            let line = |el: gpui::Div| {
                let el = el.absolute().left_0().right_0().flex();
                match self.align {
                    Align::Left => el.justify_start(),
                    Align::Center => el.justify_center(),
                    Align::Right => el.justify_end(),
                }
            };
            let numeral = |key: &str, text: SharedString| {
                rolling_text(ElementId::Name(key.to_owned().into()), text)
                    .size(layout.pixel_size)
                    .family(family.clone())
                    .weight(weight)
                    .color(color)
                    .animated(animated)
                    .move_ms(move_ms)
            };
            let date = has_date.then(|| {
                line(div())
                    .top(px(layout.date))
                    .child(
                        div()
                            .font(date_font.clone())
                            .text_size(px(layout.date_size))
                            .line_height(px(date_line))
                            .text_color(date_color)
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(self.date.clone()),
                    )
            });
            div()
                .relative()
                .size_full()
                .child(
                    line(div())
                        .top(px(layout.upper))
                        .child(numeral(&format!("{:?}-h", self.id), self.hours.clone())),
                )
                .child(
                    line(div())
                        .top(px(layout.lower))
                        .child(numeral(&format!("{:?}-m", self.id), self.minutes.clone())),
                )
                .children(date)
        });
        match size {
            Some((w, h)) => query.w(px(w)).h(px(h)).flex_none(),
            None => query,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_fits_the_box() {
        // Inter-like measures: a 0 is 0.73 tall, 0.2 below the line's top
        // and 0.62 wide.
        let layout = stack_layout(64., 96., 0.73, 0.2, 0.62, 2, |_| 13., true, 11.);
        // tall = 1.46 + 0.08 + 0.12 + 0.221 = 1.881; 96 / 1.881 = 51.03;
        // wide = 1.24; 64 / 1.24 = 51.6.
        assert_eq!(layout.pixel_size, 51.);
        assert_eq!(layout.date_size, 11.);
        let block = 51. * (1.46 + 0.08) + 51. * 0.12 + 13.;
        let top = (96. - block) / 2.;
        assert!((layout.upper - (top - 51. * 0.2)).abs() < 1e-3);
        assert!((layout.date - (top + 51. * (1.46 + 0.08 + 0.12))).abs() < 1e-3);
    }

    #[test]
    fn never_below_caption() {
        let layout = stack_layout(4., 4., 0.73, 0.2, 0.62, 2, |_| 13., false, 11.);
        assert_eq!(layout.pixel_size, 11.);
    }
}
