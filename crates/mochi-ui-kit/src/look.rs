//! What the interactive controls read from the theme, and the little motion
//! they need, in one place.
//!
//! W0-D wrote the controls while `theme.rs`, `motion.rs` and `symbol.rs` were
//! being written by W0-B and W0-C in parallel, so the controls read the
//! theme only through [`Look`], tween only through [`tween`] and draw icons
//! only through [`symbol`]. Joining the units means pointing these three at
//! the real ones (see `docs/gpui-port/requests/W0-D.md`); no control changes.
//!
//! The names are `Theme.qml`'s in snake case.

use std::time::{Duration, Instant};

use gpui::{App, ElementId, FontWeight, Global, Hsla, IntoElement, Rgba, SharedString, Window};

/// The theme tokens the controls use, built from `mochi_protocol::Theme`.
#[derive(Clone, Debug)]
pub struct Look {
    pub background: Hsla,
    pub surface: Hsla,
    pub raised: Hsla,
    pub highlight: Hsla,
    pub foreground: Hsla,
    pub muted: Hsla,
    pub accent: Hsla,
    pub on_accent: Hsla,
    pub danger: Hsla,
    pub success: Hsla,
    pub border: Hsla,

    pub space_tiny: f32,
    pub space_small: f32,
    pub space_medium: f32,
    pub space_large: f32,
    pub space_huge: f32,

    pub radius_surface: f32,
    pub radius_field: f32,
    pub radius_control: f32,

    pub control_height: f32,
    pub row_height: f32,
    pub tile_height: f32,

    pub text_caption: f32,
    pub text_body: f32,
    pub text_title: f32,
    pub text_headline: f32,
    pub weight_body: FontWeight,
    pub weight_label: FontWeight,
    pub weight_title: FontWeight,
    pub font_family: SharedString,
    pub symbol_family: SharedString,

    pub reduced_motion: bool,
    /// `Theme.fast`, already scaled by the motion speed.
    pub fast: Duration,
    /// `Theme.move`, already scaled by the motion speed.
    pub move_: Duration,
}

impl Global for Look {}

impl Default for Look {
    fn default() -> Self {
        Self::from_theme(&mochi_protocol::Theme::default())
    }
}

impl Look {
    pub fn from_theme(theme: &mochi_protocol::Theme) -> Self {
        let colors = &theme.colors;
        let layout = &theme.layout;
        let motion = &theme.motion;
        let text = &theme.text;
        let reduced = motion.reduced;
        let speed = motion.speed.max(0.05);
        let duration = |ms: u32| {
            if reduced {
                Duration::ZERO
            } else {
                Duration::from_millis((f64::from(ms) / speed).round() as u64)
            }
        };
        let family = if text.family.is_empty() {
            SharedString::from("Inter Variable")
        } else {
            SharedString::from(text.family.clone())
        };
        Self {
            background: color(colors.background.as_str()),
            surface: color(colors.surface.as_str()),
            raised: color(colors.raised.as_str()),
            highlight: color(colors.highlight.as_str()),
            foreground: color(colors.foreground.as_str()),
            muted: color(colors.muted.as_str()),
            accent: color(colors.accent.as_str()),
            on_accent: color(colors.on_accent.as_str()),
            danger: color(colors.danger.as_str()),
            success: color(colors.success.as_str()),
            border: color(colors.border.as_str()),
            space_tiny: 4.,
            space_small: 8.,
            space_medium: 12.,
            space_large: 16.,
            space_huge: 24.,
            radius_surface: layout.radius_large as f32,
            radius_field: layout.radius_medium as f32,
            radius_control: layout.radius_small as f32,
            control_height: 32.,
            row_height: 44.,
            tile_height: 96.,
            text_caption: text.caption as f32,
            text_body: text.body as f32,
            text_title: text.title as f32,
            text_headline: text.headline as f32,
            weight_body: FontWeight::NORMAL,
            weight_label: FontWeight::MEDIUM,
            weight_title: FontWeight::SEMIBOLD,
            font_family: family,
            symbol_family: SharedString::from("Material Symbols Rounded"),
            reduced_motion: reduced,
            fast: duration(motion.fast_ms),
            move_: duration(motion.move_ms),
        }
    }

    /// The look of a [`Theme`](crate::theme::Theme): the same tokens, so the
    /// controls follow the theme the daemon sends, reduced motion included.
    pub fn from_active(theme: &crate::theme::Theme) -> Self {
        let f = f32::from;
        Self {
            background: theme.background,
            surface: theme.surface,
            raised: theme.raised,
            highlight: theme.highlight,
            foreground: theme.foreground,
            muted: theme.muted,
            accent: theme.accent,
            on_accent: theme.on_accent,
            danger: theme.danger,
            success: theme.success,
            border: theme.border,
            space_tiny: f(theme.space_tiny),
            space_small: f(theme.space_small),
            space_medium: f(theme.space_medium),
            space_large: f(theme.space_large),
            space_huge: f(theme.space_huge),
            radius_surface: f(theme.radius_surface),
            radius_field: f(theme.radius_field),
            radius_control: f(theme.radius_control),
            control_height: f(theme.control_height),
            row_height: f(theme.row_height),
            tile_height: f(theme.tile_height),
            text_caption: f(theme.text_caption),
            text_body: f(theme.text_body),
            text_title: f(theme.text_title),
            text_headline: f(theme.text_headline),
            weight_body: theme.weight_body,
            weight_label: theme.weight_label,
            weight_title: theme.weight_title,
            font_family: theme.font_family.clone(),
            symbol_family: if theme.symbol_family.is_empty() {
                SharedString::from("Material Symbols Rounded")
            } else {
                theme.symbol_family.clone()
            },
            reduced_motion: theme.reduced_motion,
            fast: theme.fast,
            move_: theme.move_,
        }
    }

    /// The current look: the global if one was set (the galleries set one),
    /// else the [`Theme`](crate::theme::Theme) global's.
    pub fn get(cx: &App) -> Self {
        match cx.try_global::<Look>() {
            Some(look) => look.clone(),
            None => Self::from_active(crate::theme::ActiveTheme::theme(cx)),
        }
    }

    /// Replaces the look, for when a `theme` message arrives.
    pub fn set(theme: &mochi_protocol::Theme, cx: &mut App) {
        cx.set_global(Self::from_theme(theme));
    }

    /// `Theme.overshoot`: Material 3's expressive curve, flat under reduced
    /// motion.
    pub fn overshoot(&self) -> fn(f32) -> f32 {
        if self.reduced_motion {
            standard
        } else {
            overshoot
        }
    }
}

/// `#rrggbb` or `#aarrggbb`, as QML reads them. Anything else is
/// transparent.
pub fn color(text: &str) -> Hsla {
    let Some(digits) = text.strip_prefix('#') else {
        return gpui::transparent_black();
    };
    let Ok(value) = u32::from_str_radix(digits, 16) else {
        return gpui::transparent_black();
    };
    let (a, rgb) = match digits.len() {
        6 => (0xff, value),
        8 => (value >> 24, value & 0x00ff_ffff),
        _ => return gpui::transparent_black(),
    };
    Rgba {
        r: ((rgb >> 16) & 0xff) as f32 / 255.,
        g: ((rgb >> 8) & 0xff) as f32 / 255.,
        b: (rgb & 0xff) as f32 / 255.,
        a: a as f32 / 255.,
    }
    .into()
}

/// `Qt.lighter(color, factor)`: the HSV value times `factor`; what goes
/// past full brightness comes off the saturation.
pub fn lighter(color: Hsla, factor: f32) -> Hsla {
    let rgba = color.to_rgb();
    let (r, g, b) = (rgba.r, rgba.g, rgba.b);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let mut v = max;
    let mut s = if max > 0. { (max - min) / max } else { 0. };
    let h = color.h;
    v *= factor;
    if v > 1. {
        s = (s - (v - 1.)).max(0.);
        v = 1.;
    }
    hsv(h, s, v, rgba.a)
}

fn hsv(h: f32, s: f32, v: f32, a: f32) -> Hsla {
    // HSV to HSL, keeping the hue.
    let l = v * (1. - s / 2.);
    let sl = if l <= 0. || l >= 1. {
        0.
    } else {
        (v - l) / l.min(1. - l)
    };
    Hsla { h, s: sl, l, a }
}

/// Mixes `from` into `to` by `t` in RGB, like QML's ColorAnimation.
pub fn mix(from: Hsla, to: Hsla, t: f32) -> Hsla {
    let (a, b) = (from.to_rgb(), to.to_rgb());
    let lerp = |x: f32, y: f32| x + (y - x) * t;
    Rgba {
        r: lerp(a.r, b.r),
        g: lerp(a.g, b.g),
        b: lerp(a.b, b.b),
        a: lerp(a.a, b.a),
    }
    .into()
}

/// `Easing.OutCubic`.
pub fn out_cubic(t: f32) -> f32 {
    let u = 1. - t;
    1. - u * u * u
}

/// `Easing.Linear`, which QML's NumberAnimation and ColorAnimation use by
/// default.
pub fn linear(t: f32) -> f32 {
    t
}

/// `Theme.overshoot`: the cubic bezier (0.38, 1.21, 0.22, 1.0).
pub fn overshoot(t: f32) -> f32 {
    cubic_bezier(0.38, 1.21, 0.22, 1.0, t)
}

/// `Theme.overshoot` under reduced motion: (0.2, 0, 0, 1).
pub fn standard(t: f32) -> f32 {
    cubic_bezier(0.2, 0., 0., 1., t)
}

/// The y of a CSS-style cubic bezier from (0, 0) to (1, 1) at x = `t`.
pub fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, t: f32) -> f32 {
    if t <= 0. {
        return 0.;
    }
    if t >= 1. {
        return 1.;
    }
    let curve = |a: f32, b: f32, s: f32| {
        let u = 1. - s;
        3. * u * u * s * a + 3. * u * s * s * b + s * s * s
    };
    // Bisection on x, which is monotonic for x1 and x2 in [0, 1].
    let (mut low, mut high) = (0f32, 1f32);
    let mut s = t;
    for _ in 0..32 {
        let x = curve(x1, x2, s);
        if (x - t).abs() < 1e-5 {
            break;
        }
        if x < t {
            low = s;
        } else {
            high = s;
        }
        s = (low + high) / 2.;
    }
    curve(y1, y2, s)
}

/// A value that follows its target over `duration`, like QML's
/// `Behavior on x`. Kept per element id; requests frames only while it
/// moves. The first value an element shows is its target, unanimated.
pub trait Tweenable: Copy + PartialEq + 'static {
    fn lerp(from: Self, to: Self, t: f32) -> Self;
}

impl Tweenable for f32 {
    fn lerp(from: Self, to: Self, t: f32) -> Self {
        from + (to - from) * t
    }
}

impl Tweenable for Hsla {
    fn lerp(from: Self, to: Self, t: f32) -> Self {
        mix(from, to, t)
    }
}

struct Tween<T> {
    from: T,
    to: T,
    shown: T,
    started: Instant,
}

/// The value to draw now for `target`, which moves there over `duration`
/// with `easing` whenever it changes. See [`Tweenable`].
pub fn tween<T: Tweenable>(
    id: impl Into<ElementId>,
    target: T,
    duration: Duration,
    easing: fn(f32) -> f32,
    window: &mut Window,
    cx: &mut App,
) -> T {
    let state = window.use_keyed_state(id, cx, |_, _| Tween {
        from: target,
        to: target,
        shown: target,
        started: Instant::now(),
    });
    let now = Instant::now();
    let (value, moving) = state.update(cx, |tween, _| {
        if tween.to != target {
            tween.from = tween.shown;
            tween.to = target;
            tween.started = now;
        }
        let elapsed = now.duration_since(tween.started);
        if duration.is_zero() || elapsed >= duration {
            tween.shown = tween.to;
            return (tween.to, false);
        }
        let t = elapsed.as_secs_f32() / duration.as_secs_f32();
        tween.shown = T::lerp(tween.from, tween.to, easing(t));
        (tween.shown, true)
    });
    if moving {
        window.request_animation_frame();
    }
    value
}

/// `Debug` for controls that hold closures: their type and id.
macro_rules! debug_by_id {
    ($($ty:ident),* $(,)?) => {
        $(impl std::fmt::Debug for $ty {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.debug_struct(stringify!($ty))
                    .field("id", &self.id)
                    .finish_non_exhaustive()
            }
        })*
    };
}
pub(crate) use debug_by_id;

/// Text line height as a multiple of the font size: what Qt gives Inter
/// (ascent plus descent), so rows of text sit as close as in QML. gpui's
/// default is about 1.6.
pub const LINE_HEIGHT: f32 = crate::theme::LINE_HEIGHT;

/// The id of a control's part or piece of state: `id` then `name`.
pub fn child_id(id: &ElementId, name: &'static str) -> ElementId {
    ElementId::NamedChild(std::sync::Arc::new(id.clone()), SharedString::from(name))
}

/// Whether the pointer is over the element `id`, as last reported by the
/// `on_hover` handler [`track_hover`] gives. Kept per element.
pub fn hovered(id: &ElementId, window: &mut Window, cx: &mut App) -> gpui::Entity<bool> {
    window.use_keyed_state(child_id(id, "hovered"), cx, |_, _| false)
}

/// An `on_hover` handler that stores the state [`hovered`] reads.
pub fn track_hover(
    state: &gpui::Entity<bool>,
) -> impl Fn(&bool, &mut Window, &mut App) + 'static + use<> {
    let state = state.clone();
    move |over: &bool, _: &mut Window, cx: &mut App| {
        let over = *over;
        state.update(cx, |value, cx| {
            if *value != over {
                *value = over;
                cx.notify();
            }
        });
    }
}

/// Whether `focus` has the keyboard because of the keyboard (Tab), not a
/// click: QML's `activeFocusOnTab` controls show their ring only then. The
/// answer holds while the focus stays, even if the pointer moves after.
pub fn keyboard_focused(
    id: &ElementId,
    focus: &gpui::FocusHandle,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    let state = window.use_keyed_state(child_id(id, "keyboard-focus"), cx, |_, _| (false, false));
    let focused = focus.is_focused(window);
    let by_keyboard = window.last_input_was_keyboard();
    state.update(cx, |(was, keyboard), _| {
        if focused && !*was {
            *keyboard = by_keyboard;
        }
        if !focused {
            *keyboard = false;
        }
        *was = focused;
        *keyboard
    })
}

/// Which way a symbol points, for the chevron the controls turn. Material
/// Symbols has a glyph for each turn, so nothing is rotated.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Turn {
    #[default]
    None,
    /// 90 degrees clockwise.
    Quarter,
    /// 180 degrees.
    Half,
    /// 270 degrees clockwise.
    ThreeQuarters,
}

/// An icon by Mochi's name, `size` pixels square: a Material Symbols glyph.
pub fn symbol(
    name: &str,
    size: f32,
    color: Hsla,
    turn: Turn,
    look: &Look,
) -> impl IntoElement + use<> {
    let glyph = match (name, turn) {
        ("chevron", Turn::Quarter) => "expand_more",
        ("chevron", Turn::Half) => "chevron_left",
        ("chevron", Turn::ThreeQuarters) => "expand_less",
        (name, _) => name,
    };
    let _ = look;
    // The kit's Symbol: the font when it has the glyph, else the drawn set
    // or the icon theme, and the filled instance where `Symbol.qml` fills.
    crate::symbol::symbol(SharedString::from(glyph.to_owned()))
        .size(size)
        .color(color)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_read_both_qml_forms() {
        let red = color("#ff0000").to_rgb();
        assert_eq!((red.r, red.g, red.b, red.a), (1., 0., 0., 1.));
        let shade = color("#80000000").to_rgb();
        assert!((shade.a - 128. / 255.).abs() < 1e-6);
        assert_eq!(color("red").a, 0.);
    }

    #[test]
    fn overshoot_passes_one_and_comes_back() {
        assert_eq!(overshoot(0.), 0.);
        assert_eq!(overshoot(1.), 1.);
        let peak = (1..100)
            .map(|i| overshoot(i as f32 / 100.))
            .fold(0., f32::max);
        assert!(peak > 1.0 && peak < 1.1, "{peak}");
        assert!((standard(0.5) - 0.9).abs() < 0.1);
    }

    #[test]
    fn lighter_brightens_like_qt() {
        // Grey has no saturation: the value grows from 128 to 192.
        let light = lighter(color("#808080"), 1.5).to_rgb();
        assert!((light.r - 192. / 255.).abs() < 0.01, "{light:?}");
        // Full value: the overflow comes off the saturation, so it pales.
        let pale = lighter(color("#ff0000"), 1.25).to_rgb();
        assert!(
            (pale.r - 1.).abs() < 0.01 && (pale.g - 0.25).abs() < 0.02,
            "{pale:?}"
        );
    }
}
