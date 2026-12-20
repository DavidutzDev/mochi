//! The `Theme` global: design tokens from `theme.toml`, as `Theme.qml` gives
//! them to views, plus the fonts the shell directory brings and the installed
//! font families (`Fonts.qml`).
//!
//! The daemon sends the tokens right after `hello`. Until then every value is
//! `Theme.qml`'s fallback, which matches `mochi_protocol::Theme::default()`.
//!
//! Views use roles, never raw colors or sizes: the island is `background`,
//! cards sit on it in `surface`, controls on those in `raised`, and hovered
//! controls in `highlight`. `accent` marks what is active or important.
//!
//! ```ignore
//! let t = cx.theme();
//! div().bg(t.surface).rounded(t.radius_surface).p(t.space_large)
//! ```

use std::borrow::Cow;
use std::path::Path;
use std::time::Duration;

use gpui::{
    App, Div, FontWeight, Global, Hsla, ParentElement as _, Pixels, Rgba, SharedString,
    SpringConfig, Styled as _, TextRenderingMode, div, px, relative,
};
use mochi_protocol as protocol;

/// The island's edge, its shape and its area, as [`Theme`] holds them, so a
/// view can compare `t.anchor == Anchor::Bottom`.
pub use mochi_protocol::{Anchor, Area, Mode};

use crate::motion::ease;

/// One step of Qt's `SpringAnimation`, in seconds. Qt advances its spring in
/// fixed 16 ms steps; [`Theme::island_spring`] converts its per-step
/// constants to a continuous spring with this.
const QT_SPRING_STEP: f32 = 0.016;

/// A line of text as a multiple of the font size: what Qt gives Inter
/// (ascent plus descent), so text sits as close as in QML. gpui's default
/// is about 1.6.
pub const LINE_HEIGHT: f32 = 1.21;

/// Design tokens, with `Theme.qml`'s names in snake case.
#[derive(Debug, Clone)]
pub struct Theme {
    tokens: Option<protocol::Theme>,
    fonts: ShellFonts,

    // Color roles.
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
    pub shadow: Hsla,

    // Layout.
    /// Island, notch or bar.
    pub mode: Mode,
    /// The screen edge the island sits against.
    pub anchor: Anchor,
    /// The area the island sits in.
    pub island_area: Area,
    pub margin: Pixels,
    pub spacing: Pixels,
    pub ear_radius: Pixels,
    pub idle_height: Pixels,
    pub padding: Pixels,
    pub max_radius: Pixels,
    pub radius_small: Pixels,
    pub radius_medium: Pixels,
    pub radius_large: Pixels,
    pub surface_height: Pixels,

    /// Cards, tiles and panels.
    pub radius_surface: Pixels,
    /// Rows, fields and buttons.
    pub radius_field: Pixels,
    /// Chips, badges and icon buttons. Round ends use `height / 2`.
    pub radius_control: Pixels,

    /// Inside a group of small things.
    pub space_tiny: Pixels,
    /// Between an icon and its text, or items in a row.
    pub space_small: Pixels,
    /// Between groups.
    pub space_medium: Pixels,
    /// Around a card's content.
    pub space_large: Pixels,
    /// Between sections.
    pub space_huge: Pixels,

    /// A button, chip or field.
    pub control_height: Pixels,
    /// A row in a list.
    pub row_height: Pixels,
    /// One row of the control center's grid of cards.
    pub tile_height: Pixels,

    // Motion.
    /// Animations off: every duration is 0, and springs settle at once.
    pub reduced_motion: bool,
    /// Durations divide by it; the spring's stiffness grows with its square.
    pub speed: f32,
    /// Qt's `SpringAnimation.spring`, already scaled by `speed`.
    pub spring: f32,
    /// Qt's `SpringAnimation.damping`.
    pub damping: f32,
    pub fade_in: Duration,
    pub fade_out: Duration,
    pub fade_delay: Duration,
    pub fast: Duration,
    /// `Theme.move`, which is a keyword in Rust.
    pub move_: Duration,
    /// Whether progress lines and rings may wave.
    pub waves: bool,
    /// How far one wheel step scrolls a list.
    pub wheel_step: Pixels,
    /// Whether wheel steps glide and touchpad scrolls coast.
    pub smooth_scroll: bool,

    // Text.
    pub font_family: SharedString,
    /// The clocks.
    pub display_family: SharedString,
    /// Code and commands: the installed family fontconfig's `monospace`
    /// names, which is what QML's `font.family: "monospace"` drew (gpui
    /// doesn't resolve generic names). Found once, by [`init`].
    pub mono_family: SharedString,
    /// Whether the Material Symbols font loaded. Without it, symbols are drawn.
    pub has_symbols: bool,
    /// The symbol font's family, empty without it.
    pub symbol_family: SharedString,
    /// Labels and fine print.
    pub text_caption: Pixels,
    /// Everything else.
    pub text_body: Pixels,
    /// Card, track and section titles.
    pub text_title: Pixels,
    /// Page titles.
    pub text_headline: Pixels,
    /// Big numbers.
    pub text_display: Pixels,
    /// Running text.
    pub weight_body: FontWeight,
    /// Labels. The bundled Inter draws it as Regular, like Qt does: see
    /// [`qt_weight`].
    pub weight_label: FontWeight,
    /// Titles. The bundled Inter draws it as Regular, like Qt does: see
    /// [`qt_weight`].
    pub weight_title: FontWeight,
    /// The old scale's name for `text_caption`.
    pub text_label: Pixels,
    /// The old scale's name for `text_body`.
    pub text_subtitle: Pixels,
}

impl Global for Theme {}

impl Default for Theme {
    fn default() -> Self {
        Self::new(None, ShellFonts::default())
    }
}

/// The families of the fonts the shell directory brought.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ShellFonts {
    /// `fonts/InterVariable.ttf`, when it loaded.
    pub inter: Option<SharedString>,
    /// `fonts/MaterialSymbolsRounded.ttf`, when it loaded.
    pub symbols: Option<SharedString>,
}

impl Theme {
    /// The theme for `tokens`, or `Theme.qml`'s fallbacks without them.
    pub fn new(tokens: Option<&protocol::Theme>, fonts: ShellFonts) -> Self {
        let defaults = protocol::Theme::default();
        let theme = tokens.unwrap_or(&defaults);
        let colors = &theme.colors;
        let layout = &theme.layout;
        let motion = &theme.motion;
        let text = &theme.text;

        let reduced_motion = motion.reduced;
        let speed = (motion.speed as f32).max(0.05);
        let duration = |ms: u32| scaled(ms as f32, reduced_motion, speed);
        let size = |value: u32| px(value as f32);

        let font_family: SharedString = if text.family.is_empty() {
            fonts.inter.clone().unwrap_or_else(|| "Inter".into())
        } else {
            text.family.clone().into()
        };
        let display_family = if text.display_family.is_empty() {
            font_family.clone()
        } else {
            text.display_family.clone().into()
        };

        Self {
            background: color(&colors.background),
            surface: color(&colors.surface),
            raised: color(&colors.raised),
            highlight: color(&colors.highlight),
            foreground: color(&colors.foreground),
            muted: color(&colors.muted),
            accent: color(&colors.accent),
            on_accent: color(&colors.on_accent),
            danger: color(&colors.danger),
            success: color(&colors.success),
            border: color(&colors.border),
            shadow: color(&colors.shadow),

            mode: layout.mode,
            anchor: layout.anchor,
            island_area: layout.island,
            margin: size(layout.margin),
            spacing: size(layout.spacing),
            ear_radius: size(layout.notch.ear_radius),
            idle_height: size(layout.idle_height),
            padding: size(layout.padding),
            max_radius: size(layout.max_radius),
            radius_small: size(layout.radius_small),
            radius_medium: size(layout.radius_medium),
            radius_large: size(layout.radius_large),
            surface_height: size(layout.surface_height),
            radius_surface: size(layout.radius_large),
            radius_field: size(layout.radius_medium),
            radius_control: size(layout.radius_small),

            space_tiny: px(4.),
            space_small: px(8.),
            space_medium: px(12.),
            space_large: px(16.),
            space_huge: px(24.),
            control_height: px(32.),
            row_height: px(44.),
            tile_height: px(96.),

            reduced_motion,
            speed,
            spring: if reduced_motion {
                100.
            } else {
                motion.spring as f32 * speed * speed
            },
            damping: if reduced_motion {
                1.
            } else {
                motion.damping as f32
            },
            fade_in: duration(motion.fade_in_ms),
            fade_out: duration(motion.fade_out_ms),
            fade_delay: duration(motion.fade_delay_ms),
            fast: duration(motion.fast_ms),
            move_: duration(motion.move_ms),
            waves: motion.waves,
            wheel_step: size(motion.scroll_step),
            smooth_scroll: motion.smooth_scroll,

            font_family,
            display_family,
            mono_family: MONOSPACE.into(),
            has_symbols: fonts.symbols.is_some(),
            symbol_family: fonts.symbols.clone().unwrap_or_default(),
            text_caption: size(text.caption),
            text_body: size(text.body),
            text_title: size(text.title),
            text_headline: size(text.headline),
            text_display: size(text.display),
            weight_body: FontWeight::NORMAL,
            weight_label: FontWeight::MEDIUM,
            weight_title: FontWeight::SEMIBOLD,
            text_label: size(text.caption),
            text_subtitle: size(text.body),

            tokens: tokens.cloned(),
            fonts,
        }
    }

    /// The tokens the daemon sent, or `None` before it did (`Theme.tokens`).
    pub fn tokens(&self) -> Option<&protocol::Theme> {
        self.tokens.as_ref()
    }

    /// The fonts the shell directory brought.
    pub fn shell_fonts(&self) -> &ShellFonts {
        &self.fonts
    }

    /// `Theme.duration(ms)`: 0 under reduced motion, otherwise divided by
    /// `speed` and rounded to the millisecond.
    pub fn duration(&self, ms: f32) -> Duration {
        scaled(ms, self.reduced_motion, self.speed)
    }

    /// `Theme.overshoot`'s control points: Material 3's expressive spatial
    /// curve, or the standard curve under reduced motion.
    pub fn overshoot_points(&self) -> [f32; 4] {
        if self.reduced_motion {
            [0.2, 0., 0., 1.]
        } else {
            [0.38, 1.21, 0.22, 1.]
        }
    }

    /// `Easing.BezierSpline` with `Theme.overshoot`, for things that move or
    /// resize.
    pub fn overshoot(&self) -> impl Fn(f32) -> f32 + Clone + 'static {
        let [x1, y1, x2, y2] = self.overshoot_points();
        ease::cubic_bezier(x1, y1, x2, y2)
    }

    /// The island's spring, for `with_spring`: Qt's `SpringAnimation` with
    /// `spring` and `damping` as a continuous spring of mass 1 with the same
    /// bounce and settle time. Under reduced motion, a spring that settles in
    /// a frame without a bounce (gpui's `reduce_motion` snaps it anyway).
    /// QML's `Text` as views write it: the theme's family at `text_body`
    /// in `foreground`, as tall as Qt sets a line ([`LINE_HEIGHT`]), on one
    /// line. Change what differs: `t.text("Volume").text_color(t.muted)`;
    /// `.whitespace_normal()` wraps it.
    pub fn text(&self, content: impl Into<SharedString>) -> Div {
        div()
            .font_family(self.font_family.clone())
            .text_size(self.text_body)
            .line_height(relative(LINE_HEIGHT))
            .text_color(self.foreground)
            .whitespace_nowrap()
            .child(content.into())
    }

    pub fn island_spring(&self) -> SpringConfig {
        if self.reduced_motion {
            // Critically damped, settled to 0.1% within about 16 ms.
            return SpringConfig::new(250_000., 1_000., 1.);
        }
        qt_spring(self.spring, self.damping)
    }
}

/// Qt's per-step spring constants as the continuous spring of mass 1 that
/// moves the same way.
///
/// Each 16 ms step `h`, Qt does `v = (1 - d) v - k e`, then `e += h v`, for
/// the distance `e` to the target. That step's matrix has determinant
/// `1 - d` and trace `2 - d - h k`, so its eigenvalues are `r e^(±iθ)` with
/// `r² = 1 - d` and `cos θ = trace / (2 r)`. A continuous spring has
/// `e^(-c h / 2 ± i ω h)` over the same step: `c = -ln(1 - d) / h`,
/// `ω = θ / h`, and stiffness `ω² + c² / 4`.
pub fn qt_spring(spring: f32, damping: f32) -> SpringConfig {
    let h = QT_SPRING_STEP;
    let d = damping.clamp(0., 0.999);
    let r = (1. - d).sqrt();
    let trace = 2. - d - h * spring.max(0.);
    let c = -(1. - d).ln() / h;
    let cos = trace / (2. * r);
    let stiffness = if cos.abs() <= 1. {
        let omega = cos.acos() / h;
        omega * omega + c * c / 4.
    } else {
        // Overdamped: real eigenvalues; keep the slower one's rate.
        let disc = (trace * trace / 4. - (1. - d)).max(0.).sqrt();
        let slow = trace / 2. + disc;
        let rate = -slow.max(1e-6).ln() / h;
        rate * (c - rate)
    };
    SpringConfig::new(stiffness.max(1e-3), c, 1.)
}

fn scaled(ms: f32, reduced: bool, speed: f32) -> Duration {
    if reduced || !ms.is_finite() || ms <= 0. {
        return Duration::ZERO;
    }
    Duration::from_millis((ms / speed).round() as u64)
}

/// A color in `#rrggbb` or Qt's `#aarrggbb`. Anything else is transparent;
/// `mochi_protocol::Color` never holds anything else.
pub fn parse_color(value: &str) -> Option<Rgba> {
    let digits = value.strip_prefix('#')?;
    let number = u32::from_str_radix(digits, 16).ok()?;
    let (argb, alpha) = match digits.len() {
        6 => (number, 0xff),
        8 => (number & 0x00ff_ffff, number >> 24),
        _ => return None,
    };
    let channel = |shift: u32| ((argb >> shift) & 0xff) as f32 / 255.;
    Some(Rgba {
        r: channel(16),
        g: channel(8),
        b: channel(0),
        a: alpha as f32 / 255.,
    })
}

fn color(value: &protocol::Color) -> Hsla {
    parse_color(value.as_str())
        .unwrap_or(Rgba {
            r: 0.,
            g: 0.,
            b: 0.,
            a: 0.,
        })
        .into()
}

/// The theme, for views: `let t = cx.theme();`.
pub trait ActiveTheme {
    fn theme(&self) -> &Theme;
}

impl ActiveTheme for App {
    fn theme(&self) -> &Theme {
        self.try_global::<Theme>().unwrap_or_else(|| fallback())
    }
}

fn fallback() -> &'static Theme {
    thread_local! {
        static FALLBACK: &'static Theme = Box::leak(Box::default());
    }
    FALLBACK.with(|theme| *theme)
}

/// Load the shell directory's fonts and set the fallback theme. Call once at
/// startup, before any window opens.
pub fn init(shell_dir: Option<&Path>, cx: &mut App) {
    let mut fonts = shell_dir.map(|dir| load_fonts(dir, cx)).unwrap_or_default();
    // Mochi's own fonts, from the shell folder first, then `MOCHI_FONTS` or
    // the packages' share folder: Inter's weights (gpui draws a variable
    // font at its default instance only) and the filled icons too. The lock
    // face has only the shell folder: mochi-lock clears the environment.
    // This also tells `Symbol` which icon fonts there are.
    crate::symbol::load_fonts(cx, shell_dir);
    let names = cx.text_system().all_font_names();
    if names.iter().any(|name| name == "Inter") {
        fonts.inter = Some("Inter".into());
    } else if fonts.inter.is_none() && names.iter().any(|name| name == "Inter Variable") {
        fonts.inter = Some("Inter Variable".into());
    }
    if fonts.symbols.is_none() && names.iter().any(|name| name == crate::symbol::FAMILY) {
        fonts.symbols = Some(crate::symbol::FAMILY.into());
    }
    log::info!(
        "fonts: text {:?}, symbols {:?}",
        fonts.inter.as_deref(),
        fonts.symbols.as_deref()
    );
    // Qt draws text with grayscale antialiasing on Wayland. gpui already
    // does on transparent windows; this makes opaque ones match.
    cx.set_text_rendering_mode(TextRenderingMode::Grayscale);
    if let Some(inter) = &fonts.inter {
        cx.text_system()
            .set_font_weight_map(inter.clone(), Some(qt_weight));
    }
    let mono_family = mono_family(cx);
    log::info!("monospace: {mono_family}");
    cx.set_global(Theme {
        mono_family,
        ..Theme::new(None, fonts)
    });
}

/// The generic name, which gpui only draws when a font is called that.
const MONOSPACE: &str = "monospace";

/// The family fontconfig gives for `monospace` (`fc-match`), when gpui has
/// it; else the first of a few usual ones that is installed; else any
/// family with "Mono" in its name.
fn mono_family(cx: &mut App) -> SharedString {
    const USUAL: [&str; 6] = [
        "DejaVu Sans Mono",
        "Noto Sans Mono",
        "Liberation Mono",
        "JetBrains Mono",
        "Source Code Pro",
        "Cascadia Mono",
    ];
    let matched = std::process::Command::new("fc-match")
        .args(["--format", "%{family[0]}", MONOSPACE])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .map(|family| family.trim().to_owned())
        .filter(|family| !family.is_empty());
    matched
        .iter()
        .map(String::as_str)
        .chain(USUAL)
        .find(|family| Fonts::has(family, cx))
        .map(|family| SharedString::from(family.to_owned()))
        .or_else(|| Fonts::search("mono", cx).into_iter().next())
        .unwrap_or_else(|| MONOSPACE.into())
}

/// Blend text the way Qt does on Wayland: linear coverage, no gamma
/// correction and no extra contrast. gpui's renderer defaults to a gamma of
/// 1.8 and boosts the contrast of mid-gray text, which puts about 20% more
/// ink on screen than Quickshell for the same glyphs (measured on a 13 px
/// line, docs/gpui-port/reports/KIT.md). The renderer reads its settings
/// from `GPUI_FONTS_GAMMA` and `GPUI_FONTS_GRAYSCALE_ENHANCED_CONTRAST` when
/// it starts, so this sets those two unless they are already set, which
/// leaves the user a way to tune them.
///
/// # Safety
///
/// It changes the process environment: call it at the start of `main`,
/// before any other thread exists (see [`std::env::set_var`]).
pub unsafe fn use_qt_text_blending() {
    for (key, value) in [
        ("GPUI_FONTS_GAMMA", "1.0"),
        ("GPUI_FONTS_GRAYSCALE_ENHANCED_CONTRAST", "0"),
    ] {
        if std::env::var_os(key).is_none() {
            // SAFETY: the caller promises no other thread runs yet.
            unsafe { std::env::set_var(key, value) };
        }
    }
}

/// The weight Quickshell really draws the bundled Inter at, for the weight a
/// view asks for. `Theme.qml` loads `InterVariable.ttf` with a `FontLoader`,
/// and Qt draws a font loaded that way at its default instance (`wght` 400)
/// whatever `font.weight` says: Normal, Medium and DemiBold all come out
/// Regular, and Bold and heavier come out as Regular emboldened. Every QML
/// view was laid out by eye against that, so the GPUI views draw the same:
/// [`init`] sets this as the bundled family's weight map, and the static
/// Regular and Bold faces stand in for Qt's two. Fonts a theme names by
/// family go through fontconfig in Qt, which picks real faces, so they keep
/// their weights here too.
pub fn qt_weight(weight: FontWeight) -> FontWeight {
    if weight.0 >= FontWeight::BOLD.0 {
        FontWeight::BOLD
    } else {
        FontWeight::NORMAL
    }
}

/// Apply the tokens the daemon sent: every window redraws, and gpui's own
/// animations follow reduced motion.
pub fn set_tokens(tokens: Option<&protocol::Theme>, cx: &mut App) {
    let fonts = cx.theme().fonts.clone();
    let mono_family = cx.theme().mono_family.clone();
    let theme = Theme {
        mono_family,
        ..Theme::new(tokens, fonts)
    };
    cx.set_reduce_motion(theme.reduced_motion);
    cx.set_global(theme);
    cx.refresh_windows();
}

/// `<shell_dir>/fonts/*.ttf` and `*.otf`, added to the text system, but for
/// Mochi's own [`FONT_FILES`](crate::symbol::FONT_FILES), which
/// `symbol::load_fonts` loads once. mochid links the fonts Mochi's packages
/// bring there (`crates/mochi-core/src/assets.rs`).
fn load_fonts(shell_dir: &Path, cx: &mut App) -> ShellFonts {
    let dir = shell_dir.join("fonts");
    let Ok(entries) = std::fs::read_dir(&dir) else {
        log::info!("no fonts in {}: using the system's", dir.display());
        return ShellFonts::default();
    };
    let mut files: Vec<_> = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            !path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| crate::symbol::FONT_FILES.contains(&name))
        })
        .filter(|path| {
            path.extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| {
                    ext.eq_ignore_ascii_case("ttf") || ext.eq_ignore_ascii_case("otf")
                })
        })
        .collect();
    files.sort();

    let text = cx.text_system().clone();
    let mut fonts = ShellFonts::default();
    for path in files {
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) => {
                log::warn!("could not read the font {}: {error}", path.display());
                continue;
            }
        };
        let before = text.all_font_names();
        if let Err(error) = text.add_fonts(vec![Cow::Owned(bytes)]) {
            log::warn!("could not load the font {}: {error}", path.display());
            continue;
        }
        let after = text.all_font_names();
        let added: Vec<&String> = after.iter().filter(|name| !before.contains(name)).collect();
        let stem = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or("");
        // A font the system has already adds no family: find it by name.
        let family = |known: &[&str]| -> Option<SharedString> {
            added
                .first()
                .map(|name| SharedString::from((*name).clone()))
                .or_else(|| {
                    known
                        .iter()
                        .find(|name| after.iter().any(|have| have == *name))
                        .map(|name| SharedString::from(*name))
                })
        };
        if stem.starts_with("InterVariable") || stem == "Inter" {
            fonts.inter = family(&["Inter Variable", "Inter"]);
        } else if stem.starts_with("MaterialSymbolsRounded") {
            fonts.symbols = family(&["Material Symbols Rounded"]);
        }
        log::debug!("loaded the font {} ({added:?})", path.display());
    }
    fonts
}

/// The installed font families a view can draw, as `Fonts.qml` lists them:
/// read once, when first used; [`Fonts::refresh`] reads them again.
#[derive(Debug, Clone, Default)]
pub struct Fonts {
    families: Vec<SharedString>,
    read: bool,
}

impl Global for Fonts {}

impl Fonts {
    /// The families, sorted without regard to case.
    pub fn families(cx: &mut App) -> &[SharedString] {
        if !cx.default_global::<Self>().read {
            Self::refresh(cx);
        }
        &cx.global::<Self>().families
    }

    /// Read the families again, like after installing a font.
    pub fn refresh(cx: &mut App) {
        let names = cx.text_system().all_font_names();
        cx.set_global(Self {
            families: sorted_families(names),
            read: true,
        });
    }

    /// Whether `family` is installed.
    pub fn has(family: &str, cx: &mut App) -> bool {
        Self::families(cx).iter().any(|name| name == family)
    }

    /// The families whose names have every word of `query`, in any case:
    /// "mono jet" finds "JetBrains Mono".
    pub fn search(query: &str, cx: &mut App) -> Vec<SharedString> {
        search_families(Self::families(cx), query)
    }
}

/// Names starting with a dot are fonts the platform keeps for itself.
fn sorted_families(names: Vec<String>) -> Vec<SharedString> {
    let mut names: Vec<String> = names
        .into_iter()
        .filter(|name| !name.is_empty() && !name.starts_with('.'))
        .collect();
    names.sort_by(|a, b| {
        a.to_lowercase()
            .cmp(&b.to_lowercase())
            .then_with(|| a.cmp(b))
    });
    names.dedup();
    names.into_iter().map(SharedString::from).collect()
}

fn search_families(families: &[SharedString], query: &str) -> Vec<SharedString> {
    let query = query.to_lowercase();
    let words: Vec<&str> = query.split_whitespace().collect();
    families
        .iter()
        .filter(|family| {
            let name = family.to_lowercase();
            words.iter().all(|word| name.contains(word))
        })
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rgba(color: Hsla) -> (u8, u8, u8, u8) {
        let rgba = Rgba::from(color);
        let byte = |value: f32| (value * 255.).round() as u8;
        (byte(rgba.r), byte(rgba.g), byte(rgba.b), byte(rgba.a))
    }

    #[test]
    fn colors_read_qt_alpha_first() {
        let color = parse_color("#59000000").unwrap();
        assert_eq!((color.r, color.g, color.b), (0., 0., 0.));
        assert!((color.a - 0x59 as f32 / 255.).abs() < 1e-6);
        let color = parse_color("#ff9f0a").unwrap();
        assert_eq!(color.a, 1.);
        assert!((color.r - 1.).abs() < 1e-6 && (color.g - 0x9f as f32 / 255.).abs() < 1e-6);
        assert!(parse_color("ff9f0a").is_none());
        assert!(parse_color("#fff").is_none());
    }

    #[test]
    fn the_fallbacks_are_theme_qml_s() {
        let t = Theme::default();
        assert!(t.tokens().is_none());
        assert_eq!(rgba(t.background), (0, 0, 0, 0xf5));
        assert_eq!(rgba(t.surface), (0x1c, 0x1c, 0x1e, 0xff));
        assert_eq!(rgba(t.accent), (0xff, 0x9f, 0x0a, 0xff));
        assert_eq!(rgba(t.border), (0xff, 0xff, 0xff, 0x0d));
        assert_eq!(t.mode, Mode::Island);
        assert_eq!(t.anchor, Anchor::Top);
        assert_eq!(t.island_area, Area::Center);
        assert_eq!(t.margin, px(6.));
        assert_eq!(t.idle_height, px(34.));
        assert_eq!(t.surface_height, px(640.));
        assert_eq!(t.radius_surface, px(20.));
        assert_eq!(t.radius_field, px(14.));
        assert_eq!(t.radius_control, px(8.));
        assert_eq!(t.space_huge, px(24.));
        assert_eq!(t.tile_height, px(96.));
        assert_eq!(t.fade_in, Duration::from_millis(220));
        assert_eq!(t.fade_out, Duration::from_millis(120));
        assert_eq!(t.fade_delay, Duration::from_millis(90));
        assert_eq!(t.fast, Duration::from_millis(150));
        assert_eq!(t.move_, Duration::from_millis(350));
        assert_eq!((t.spring, t.damping), (4., 0.32));
        assert_eq!(t.font_family.as_ref(), "Inter");
        assert_eq!(t.display_family.as_ref(), "Inter");
        assert!(!t.has_symbols);
        assert_eq!(t.text_body, px(13.));
        assert_eq!(t.text_label, t.text_caption);
        assert_eq!(t.text_subtitle, t.text_body);
        assert_eq!(t.weight_title, FontWeight::SEMIBOLD);
    }

    #[test]
    fn tokens_replace_the_fallbacks() {
        let tokens: protocol::Theme = serde_json::from_str(
            r##"{"colors":{"accent":"#8030d158"},"layout":{"mode":"notch","anchor":"bottom","margin":0},
                "motion":{"speed":2,"spring":3},"text":{"family":"Noto Sans","body":14}}"##,
        )
        .unwrap();
        let t = Theme::new(Some(&tokens), ShellFonts::default());
        assert_eq!(rgba(t.accent), (0x30, 0xd1, 0x58, 0x80));
        assert_eq!(t.mode, Mode::Notch);
        assert_eq!(t.anchor, Anchor::Bottom);
        assert_eq!(t.margin, px(0.));
        assert_eq!(t.fade_in, Duration::from_millis(110));
        assert_eq!(t.duration(350.), Duration::from_millis(175));
        assert_eq!(t.spring, 12.);
        assert_eq!(t.font_family.as_ref(), "Noto Sans");
        assert_eq!(t.display_family.as_ref(), "Noto Sans");
        assert_eq!(t.text_body, px(14.));
    }

    #[test]
    fn reduced_motion_zeroes_durations_and_stiffens_the_spring() {
        let tokens: protocol::Theme =
            serde_json::from_str(r#"{"motion":{"reduced":true,"speed":0.5}}"#).unwrap();
        let t = Theme::new(Some(&tokens), ShellFonts::default());
        assert_eq!(t.duration(350.), Duration::ZERO);
        assert_eq!(t.fast, Duration::ZERO);
        assert_eq!((t.spring, t.damping), (100., 1.));
        assert_eq!(t.overshoot_points(), [0.2, 0., 0., 1.]);
    }

    #[test]
    fn speed_has_a_floor() {
        let tokens: protocol::Theme = serde_json::from_str(r#"{"motion":{"speed":0.0}}"#).unwrap();
        let t = Theme::new(Some(&tokens), ShellFonts::default());
        assert_eq!(t.speed, 0.05);
        assert_eq!(t.duration(1.), Duration::from_millis(20));
    }

    #[test]
    fn qt_draws_the_bundled_inter_regular_or_bold() {
        // What Quickshell drew for each weight (docs/gpui-port/reports/KIT.md).
        for (asked, drawn) in [
            (FontWeight::LIGHT, FontWeight::NORMAL),
            (FontWeight::NORMAL, FontWeight::NORMAL),
            (FontWeight::MEDIUM, FontWeight::NORMAL),
            (FontWeight::SEMIBOLD, FontWeight::NORMAL),
            (FontWeight::BOLD, FontWeight::BOLD),
            (FontWeight::BLACK, FontWeight::BOLD),
        ] {
            assert_eq!(qt_weight(asked), drawn, "{asked:?}");
        }
    }

    #[test]
    fn shell_fonts_name_the_families() {
        let fonts = ShellFonts {
            inter: Some("Inter Variable".into()),
            symbols: Some("Material Symbols Rounded".into()),
        };
        let t = Theme::new(None, fonts);
        assert_eq!(t.font_family.as_ref(), "Inter Variable");
        assert!(t.has_symbols);
        assert_eq!(t.symbol_family.as_ref(), "Material Symbols Rounded");
    }

    /// Qt's SpringAnimation, as `qquickspringanimation.cpp` steps it.
    fn qt_steps(spring: f32, damping: f32, to: f32, steps: usize) -> Vec<f32> {
        let (mut x, mut v) = (0f32, 0f32);
        (0..steps)
            .map(|_| {
                v = v + spring * (to - x) - damping * v;
                x += v * QT_SPRING_STEP;
                x
            })
            .collect()
    }

    #[test]
    fn the_island_spring_follows_qt_s() {
        // Qt's spring kicks the velocity on its first step, so the curves are
        // a fraction of a step apart; their peak and settle time match.
        for (spring, damping) in [(4., 0.32), (16., 0.32), (4., 0.8), (2., 0.1)] {
            let config = qt_spring(spring, damping);
            let qt = qt_steps(spring, damping, 100., 400);
            let mut state = gpui::SpringState {
                position: 0.,
                velocity: 0.,
            };
            let ours: Vec<f32> = (0..400)
                .map(|_| {
                    state = config.step(state, 100., QT_SPRING_STEP);
                    state.position
                })
                .collect();
            let peak = |xs: &[f32]| xs.iter().cloned().fold(0., f32::max);
            let settled = |xs: &[f32]| xs.iter().rposition(|x| (x - 100.).abs() > 1.).unwrap_or(0);
            assert!(
                (peak(&qt) - peak(&ours)).abs() < 2.,
                "{spring}/{damping}: peak {} against {}",
                peak(&ours),
                peak(&qt)
            );
            assert!(
                settled(&qt).abs_diff(settled(&ours)) <= 3,
                "{spring}/{damping}: settles at step {} against {}",
                settled(&ours),
                settled(&qt)
            );
        }
        // The default bounces.
        assert!(
            qt_steps(4., 0.32, 100., 60)
                .iter()
                .cloned()
                .fold(0., f32::max)
                > 102.
        );
    }

    #[test]
    fn families_sort_without_case_and_search_by_words() {
        let families = sorted_families(vec![
            "JetBrains Mono".into(),
            ".Hidden".into(),
            "inter".into(),
            "".into(),
            "Inter Variable".into(),
            "JetBrains Mono".into(),
        ]);
        let names: Vec<&str> = families.iter().map(|name| name.as_ref()).collect();
        assert_eq!(names, ["inter", "Inter Variable", "JetBrains Mono"]);
        let found = search_families(&families, "mono jet");
        assert_eq!(found, [SharedString::from("JetBrains Mono")]);
        assert_eq!(search_families(&families, "  ").len(), 3);
    }
}
