//! Whether text reads on what's behind it, by WCAG's contrast ratio.
//!
//! A theme's `muted` is made for the background. On a field or a menu,
//! which are lighter, small text in it gets hard to read:
//! [`Theme::legible`] gives the theme with a `muted` that reads there too.

use gpui::{Hsla, Rgba};

use crate::theme::Theme;

/// What small text needs, from 1 to 21.
pub const TEXT: f32 = 4.5;

fn luminance(color: Hsla) -> f32 {
    let linear = |value: f32| {
        if value <= 0.040_45 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    let Rgba { r, g, b, .. } = color.into();
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
}

/// The contrast of two colors, 1 to 21, ignoring their opacity.
pub fn contrast(a: Hsla, b: Hsla) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// `color`, brought toward `ink` only as far as it takes to read on `on`.
pub fn readable(color: Hsla, on: Hsla, ink: Hsla) -> Hsla {
    const STEPS: usize = 20;
    let (from, to): (Rgba, Rgba) = (color.into(), ink.into());
    (0..=STEPS)
        .map(|step| {
            let at = step as f32 / STEPS as f32;
            let mix = |from: f32, to: f32| from + (to - from) * at;
            Hsla::from(Rgba {
                r: mix(from.r, to.r),
                g: mix(from.g, to.g),
                b: mix(from.b, to.b),
                a: from.a,
            })
        })
        .find(|mixed| contrast(*mixed, on) >= TEXT)
        .unwrap_or(ink)
}

/// Of the theme's text and its background, the one that reads better on
/// `on`: for a fill the theme has no text color for, like `danger`.
pub fn ink_on(on: Hsla, foreground: Hsla, background: Hsla) -> Hsla {
    if contrast(foreground, on) >= TEXT {
        return foreground;
    }
    let background = background.opacity(1.);
    if contrast(foreground, on) >= contrast(background, on) {
        foreground
    } else {
        background
    }
}

impl Theme {
    /// This theme with a `muted` that reads on cards and on fields.
    pub fn legible(&self) -> Self {
        let mut theme = self.clone();
        for on in [theme.background, theme.surface, theme.raised] {
            theme.muted = readable(theme.muted, on, theme.foreground);
        }
        theme
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::parse_color;

    fn color(text: &str) -> Hsla {
        parse_color(text).expect("a color").into()
    }

    #[test]
    fn contrast_is_wcags() {
        let near = |a: &str, b: &str, want: f32| {
            let have = contrast(color(a), color(b));
            assert!((have - want).abs() < 0.02, "{a} on {b}: {have}");
        };
        near("#ffffff", "#000000", 21.);
        near("#ffffff", "#777777", 4.48);
        near("#8e8e93", "#1c1c1e", 5.22);
    }

    #[test]
    fn a_color_moves_only_as_far_as_it_takes() {
        let (white, card, field) = (color("#ffffff"), color("#1c1c1e"), color("#2c2c2e"));
        let muted = color("#8e8e93");
        let same = readable(muted, card, white);
        assert!((contrast(same, card) - contrast(muted, card)).abs() < 0.01);
        let lifted = contrast(readable(muted, field, white), field);
        assert!((TEXT..5.2).contains(&lifted), "{lifted}");
        // In a light theme it goes the other way.
        let dark = contrast(
            readable(color("#8c8fa1"), color("#ccd0da"), color("#4c4f69")),
            color("#ccd0da"),
        );
        assert!(dark >= TEXT, "{dark}");
    }

    #[test]
    fn text_on_a_red_button_reads() {
        let (white, black) = (color("#ffffff"), color("#f5000000"));
        assert_eq!(ink_on(color("#ff453a"), white, black), black.opacity(1.));
        assert_eq!(ink_on(color("#8b0000"), white, black), white);
    }
}
