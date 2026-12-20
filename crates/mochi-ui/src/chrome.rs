//! What the island and the pills draw under their views: a soft shadow and
//! the island's outline (`IslandShape.qml`), with the hairline.

use gpui::{AnyElement, BoxShadow, Hsla, IntoElement, Styled as _, div, point, px};
use mochi_ui_kit::Theme;
use mochi_ui_kit::shapes::{IslandGeometry, island_shape};

/// How one island-shaped box meets the screen. `flat` fades the shape and
/// its shadow out (bar mode, merged bubbles).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Outline {
    pub radius: f32,
    pub attached: f32,
    pub side_attached: f32,
    pub flip_x: bool,
    pub flip_y: bool,
}

impl Outline {
    pub(crate) fn geometry(&self, width: f32, height: f32, theme: &Theme) -> IslandGeometry {
        IslandGeometry {
            width,
            height,
            radius: self.radius,
            attached: self.attached,
            side_attached: self.side_attached,
            ear_radius: theme.ear_radius.into(),
            flip_x: self.flip_x,
            flip_y: self.flip_y,
        }
    }
}

/// `RectangularShadow { blur: 16; offset.y: 2; color: Theme.shadow }` at
/// `opacity`, filling the parent's box. Nothing when the theme's shadow is
/// transparent.
pub(crate) fn shadow(radius: f32, opacity: f32, theme: &Theme) -> Option<AnyElement> {
    let color = theme.shadow.opacity(opacity);
    (color.a > 0.).then(|| {
        div()
            .absolute()
            .inset_0()
            .rounded(px(radius))
            .shadow(vec![BoxShadow {
                color,
                offset: point(px(0.), px(2.)),
                // design: RectangularShadow's blur of 16, as the kit's strips
                blur_radius: px(16.),
                spread_radius: px(0.),
                inset: false,
            }])
            .into_any_element()
    })
}

/// The outline filled with `fill` and stroked with `border`, both at
/// `opacity`, over the parent's box (ears reach outside it).
pub(crate) fn shape(
    outline: Outline,
    fill: Hsla,
    border: Hsla,
    opacity: f32,
    theme: &Theme,
) -> Option<AnyElement> {
    (opacity > 0.).then(|| {
        island_shape(outline.geometry(0., 0., theme))
            .color(fill.opacity(opacity))
            .border(border.opacity(opacity))
            .into_any_element()
    })
}
