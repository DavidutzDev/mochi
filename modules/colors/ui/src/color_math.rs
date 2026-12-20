//! `ColorMath.js`: color conversions and formatting for the chooser on
//! `Page.qml`. Each function keeps the original's rounding and clamping, so
//! the page shows the same text for the same color. Numbers round as
//! JavaScript's `Math.round` does: halves go up.

/// A color in 0..255 channels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rgb {
    pub r: i32,
    pub g: i32,
    pub b: i32,
}

/// Hue, saturation and value, each 0..1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hsv {
    pub h: f64,
    pub s: f64,
    pub v: f64,
}

/// Hue in whole degrees, saturation and lightness 0..1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hsl {
    pub h: f64,
    pub s: f64,
    pub l: f64,
}

/// Each part 0..100.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cmyk {
    pub c: i32,
    pub m: i32,
    pub y: i32,
    pub k: i32,
}

/// `Math.round`: halves round up, toward positive infinity.
fn round(x: f64) -> f64 {
    (x + 0.5).floor()
}

fn unit(x: f64) -> f64 {
    x.clamp(0., 1.)
}

fn channel(x: i32) -> f64 {
    f64::from(x.clamp(0, 255)) / 255.
}

/// A hue as 0..1 or, above 1, as degrees, in degrees 0..360.
fn degrees(h: f64) -> f64 {
    if h > 1. {
        (h % 360. + 360.) % 360.
    } else {
        ((h % 1. + 1.) % 1.) * 360.
    }
}

/// The six sectors of the hue circle, shared by HSV and HSL.
fn sector(deg: f64, c: f64, x: f64) -> (f64, f64, f64) {
    if deg < 60. {
        (c, x, 0.)
    } else if deg < 120. {
        (x, c, 0.)
    } else if deg < 180. {
        (0., c, x)
    } else if deg < 240. {
        (0., x, c)
    } else if deg < 300. {
        (x, 0., c)
    } else {
        (c, 0., x)
    }
}

fn to_rgb((r1, g1, b1): (f64, f64, f64), m: f64) -> Rgb {
    let byte = |x: f64| round((x + m) * 255.).clamp(0., 255.) as i32;
    Rgb {
        r: byte(r1),
        g: byte(g1),
        b: byte(b1),
    }
}

/// `hsvToRgb`: `h` is 0..1, or degrees when above 1.
pub fn hsv_to_rgb(h: f64, s: f64, v: f64) -> Rgb {
    let deg = degrees(h);
    let (sat, val) = (unit(s), unit(v));
    let c = val * sat;
    let x = c * (1. - ((deg / 60.) % 2. - 1.).abs());
    to_rgb(sector(deg, c, x), val - c)
}

/// The hue's sixth, as both `rgbToHsv` and `rgbToHsl` find it, or `None`
/// for a gray.
fn hue_sixths(rn: f64, gn: f64, bn: f64) -> (f64, f64, Option<f64>) {
    let max = rn.max(gn).max(bn);
    let min = rn.min(gn).min(bn);
    let delta = max - min;
    let h = (delta > 0.00001).then(|| {
        if max == rn {
            ((gn - bn) / delta) % 6.
        } else if max == gn {
            (bn - rn) / delta + 2.
        } else {
            (rn - gn) / delta + 4.
        }
    });
    (max, min, h)
}

/// `rgbToHsv`.
pub fn rgb_to_hsv(r: i32, g: i32, b: i32) -> Hsv {
    let (rn, gn, bn) = (channel(r), channel(g), channel(b));
    let (max, min, sixths) = hue_sixths(rn, gn, bn);
    let h = sixths.map_or(0., |h| {
        let h = h / 6.;
        if h < 0. { h + 1. } else { h }
    });
    let s = if max > 0. { (max - min) / max } else { 0. };
    Hsv { h, s, v: max }
}

/// `rgbToHsl`: the hue in whole degrees.
pub fn rgb_to_hsl(r: i32, g: i32, b: i32) -> Hsl {
    let (rn, gn, bn) = (channel(r), channel(g), channel(b));
    let (max, min, sixths) = hue_sixths(rn, gn, bn);
    let delta = max - min;
    let l = (max + min) / 2.;
    let h = sixths.map_or(0., |h| {
        let h = h * 60.;
        if h < 0. { h + 360. } else { h }
    });
    let s = if delta > 0.00001 {
        let denom = 1. - (2. * l - 1.).abs();
        if denom > 0. { delta / denom } else { 0. }
    } else {
        0.
    };
    Hsl { h: round(h), s, l }
}

/// `rgbToCmyk`.
pub fn rgb_to_cmyk(r: i32, g: i32, b: i32) -> Cmyk {
    let (rn, gn, bn) = (channel(r), channel(g), channel(b));
    let k = 1. - rn.max(gn).max(bn);
    if k >= 0.9999 {
        return Cmyk {
            c: 0,
            m: 0,
            y: 0,
            k: 100,
        };
    }
    let part = |x: f64| (round((1. - x - k) / (1. - k) * 100.) as i32).clamp(0, 100);
    Cmyk {
        c: part(rn),
        m: part(gn),
        y: part(bn),
        k: (round(k * 100.) as i32).clamp(0, 100),
    }
}

/// `rgbToHex`: `#rrggbb`.
pub fn rgb_to_hex(r: f64, g: f64, b: f64, uppercase: bool) -> String {
    let byte = |x: f64| round(x).clamp(0., 255.) as u8;
    let hex = format!("#{:02x}{:02x}{:02x}", byte(r), byte(g), byte(b));
    if uppercase {
        hex.to_uppercase()
    } else {
        hex
    }
}

/// `parseInt(text, 16)` on the leading hex digits; `None` for `NaN`.
fn parse_hex_prefix(text: &str) -> Option<u32> {
    let digits: String = text.chars().take_while(char::is_ascii_hexdigit).collect();
    if digits.is_empty() {
        return None;
    }
    u32::from_str_radix(&digits, 16).ok()
}

/// `hexToRgb`: `#rrggbb`, `#rgb`, `rrggbb` or eight digits.
pub fn hex_to_rgb(hex: &str) -> Option<Rgb> {
    let clean = hex.trim();
    let clean = clean.strip_prefix('#').unwrap_or(clean);
    let chars: Vec<char> = clean.chars().collect();
    let clean: String = if chars.len() == 3 {
        chars.iter().flat_map(|c| [*c, *c]).collect()
    } else {
        clean.to_owned()
    };
    let len = clean.chars().count();
    if len != 6 && len != 8 {
        return None;
    }
    let first: String = clean.chars().take(6).collect();
    let num = parse_hex_prefix(&first)?;
    Some(Rgb {
        r: ((num >> 16) & 255) as i32,
        g: ((num >> 8) & 255) as i32,
        b: (num & 255) as i32,
    })
}

/// `formatRgb`.
pub fn format_rgb(r: i32, g: i32, b: i32) -> String {
    format!("{r}, {g}, {b}")
}

/// `formatCmyk`.
pub fn format_cmyk(r: i32, g: i32, b: i32) -> String {
    let c = rgb_to_cmyk(r, g, b);
    format!("{}%, {}%, {}%, {}%", c.c, c.m, c.y, c.k)
}

/// `formatHsv`.
pub fn format_hsv(h: f64, s: f64, v: f64) -> String {
    let deg = degrees(h);
    format!(
        "{}°, {}%, {}%",
        round(deg),
        round(unit(s) * 100.),
        round(unit(v) * 100.)
    )
}

/// `formatHsl`.
pub fn format_hsl(r: i32, g: i32, b: i32) -> String {
    let hsl = rgb_to_hsl(r, g, b);
    format!(
        "{}°, {}%, {}%",
        hsl.h,
        round(unit(hsl.s) * 100.),
        round(unit(hsl.l) * 100.)
    )
}

/// `hslToRgb`: `h` in degrees.
pub fn hsl_to_rgb(h: f64, s: f64, l: f64) -> Rgb {
    let deg = (h % 360. + 360.) % 360.;
    let (sat, lig) = (unit(s), unit(l));
    let c = (1. - (2. * lig - 1.).abs()) * sat;
    let x = c * (1. - ((deg / 60.) % 2. - 1.).abs());
    to_rgb(sector(deg, c, x), lig - c / 2.)
}

/// `CSS_COLORS`.
const CSS_COLORS: [(&str, [i32; 3]); 30] = [
    ("black", [0, 0, 0]),
    ("white", [255, 255, 255]),
    ("red", [255, 0, 0]),
    ("green", [0, 128, 0]),
    ("blue", [0, 0, 255]),
    ("yellow", [255, 255, 0]),
    ("cyan", [0, 255, 255]),
    ("magenta", [255, 0, 255]),
    ("orange", [255, 165, 0]),
    ("purple", [128, 0, 128]),
    ("pink", [255, 192, 203]),
    ("coral", [255, 127, 80]),
    ("tomato", [255, 99, 71]),
    ("gold", [255, 215, 0]),
    ("gray", [128, 128, 128]),
    ("grey", [128, 128, 128]),
    ("lime", [0, 255, 0]),
    ("teal", [0, 128, 128]),
    ("navy", [0, 0, 128]),
    ("violet", [238, 130, 238]),
    ("indigo", [75, 0, 130]),
    ("brown", [165, 42, 42]),
    ("maroon", [128, 0, 0]),
    ("olive", [128, 128, 0]),
    ("silver", [192, 192, 192]),
    ("aqua", [0, 255, 255]),
    ("fuchsia", [255, 0, 255]),
    ("turquoise", [64, 224, 208]),
    ("salmon", [250, 128, 114]),
    ("crimson", [220, 20, 60]),
];

/// A cursor over the input, for the original's regular expressions.
struct Scan<'a> {
    rest: &'a str,
}

impl<'a> Scan<'a> {
    fn new(text: &'a str) -> Self {
        Self { rest: text }
    }

    /// `\d+`, or `\d{1,max}` that is not followed by another digit.
    fn number(&mut self, max: Option<usize>) -> Option<f64> {
        let len = self.rest.bytes().take_while(u8::is_ascii_digit).count();
        if len == 0 || max.is_some_and(|max| len > max) {
            return None;
        }
        let (digits, rest) = self.rest.split_at(len);
        self.rest = rest;
        digits.parse().ok()
    }

    /// `[,\s]+`.
    fn separators(&mut self) -> bool {
        let trimmed = self
            .rest
            .trim_start_matches(|c: char| c == ',' || c.is_whitespace());
        let moved = trimmed.len() < self.rest.len();
        self.rest = trimmed;
        moved
    }

    /// `\s*`.
    fn spaces(&mut self) {
        self.rest = self.rest.trim_start();
    }

    /// A literal, optional or not.
    fn eat(&mut self, literal: &str) -> bool {
        match self.rest.strip_prefix(literal) {
            Some(rest) => {
                self.rest = rest;
                true
            }
            None => false,
        }
    }

    fn done(&self) -> bool {
        self.rest.is_empty()
    }
}

/// `^name a?\s*\(\s*(\d+)°?[,\s]+(\d+)%?[,\s]+(\d+)%?`, as the rgb, hsl and
/// hsv functions are written. `degree` allows the `°` after the first.
fn function(s: &str, name: &str, degree: bool) -> Option<[f64; 3]> {
    let mut scan = Scan::new(s);
    if !scan.eat(name) {
        return None;
    }
    scan.eat("a");
    scan.spaces();
    if !scan.eat("(") {
        return None;
    }
    scan.spaces();
    let first = scan.number(None)?;
    if degree {
        scan.eat("°");
    }
    if !scan.separators() {
        return None;
    }
    let second = scan.number(None)?;
    if degree {
        scan.eat("%");
    }
    if !scan.separators() {
        return None;
    }
    let third = scan.number(None)?;
    Some([first, second, third])
}

/// `^(\d{1,3})[,\s]+(\d{1,3})[,\s]+(\d{1,3})$`.
fn plain_rgb(s: &str) -> Option<[f64; 3]> {
    let mut scan = Scan::new(s);
    let r = scan.number(Some(3))?;
    if !scan.separators() {
        return None;
    }
    let g = scan.number(Some(3))?;
    if !scan.separators() {
        return None;
    }
    let b = scan.number(Some(3))?;
    scan.done().then_some([r, g, b])
}

/// `^(\d+)°?[,\s]+(\d+)%[,\s]+(\d+)%$`. With `degree`, the `°` is required,
/// as the HSV form has it.
fn plain_hsl(s: &str, degree: bool) -> Option<[f64; 3]> {
    let mut scan = Scan::new(s);
    let h = scan.number(None)?;
    if !scan.eat("°") && degree {
        return None;
    }
    if !scan.separators() {
        return None;
    }
    let sat = scan.number(None)?;
    if !scan.eat("%") || !scan.separators() {
        return None;
    }
    let third = scan.number(None)?;
    (scan.eat("%") && scan.done()).then_some([h, sat, third])
}

/// `parseColorString`: a hex, rgb, hsl or hsv color, or a CSS name.
pub fn parse_color_string(text: &str) -> Option<Rgb> {
    let s = text.trim().to_lowercase();
    if s.is_empty() {
        return None;
    }

    // 1. CSS names.
    if let Some((_, [r, g, b])) = CSS_COLORS.iter().find(|(name, _)| *name == s) {
        return Some(Rgb {
            r: *r,
            g: *g,
            b: *b,
        });
    }

    // 2. Hex: three digits exactly, or six digits and anything after.
    let hex = s.strip_prefix('#').unwrap_or(&s);
    let hex_digits = hex.bytes().take_while(u8::is_ascii_hexdigit).count();
    let pair = |at: usize, double: bool| -> Option<i32> {
        let text = if double {
            hex.get(at..=at).map(|d| d.repeat(2))
        } else {
            hex.get(at..at + 2).map(str::to_owned)
        }?;
        i32::from_str_radix(&text, 16).ok()
    };
    if hex_digits == 3 && hex.len() == 3 {
        return Some(Rgb {
            r: pair(0, true)?,
            g: pair(1, true)?,
            b: pair(2, true)?,
        });
    }
    if hex_digits >= 6 {
        return Some(Rgb {
            r: pair(0, false)?,
            g: pair(2, false)?,
            b: pair(4, false)?,
        });
    }

    // 3. RGB, which falls through when a channel is over 255.
    if let Some([r, g, b]) = function(&s, "rgb", false).or_else(|| plain_rgb(&s))
        && r <= 255.
        && g <= 255.
        && b <= 255.
    {
        return Some(Rgb {
            r: r as i32,
            g: g as i32,
            b: b as i32,
        });
    }

    // 4. HSL.
    if let Some([h, sat, lig]) = function(&s, "hsl", true).or_else(|| plain_hsl(&s, false)) {
        return Some(hsl_to_rgb(h, sat / 100., lig / 100.));
    }

    // 5. HSV. Its plain form always matches the HSL one above first, as in
    // the original.
    if let Some([h, sat, val]) = function(&s, "hsv", true).or_else(|| plain_hsl(&s, true)) {
        return Some(hsv_to_rgb(h, sat / 100., val / 100.));
    }

    None
}

#[cfg(test)]
mod tests {
    //! Expected values come from running `ColorMath.js` itself in Node.

    use super::*;

    fn rgb(r: i32, g: i32, b: i32) -> Rgb {
        Rgb { r, g, b }
    }

    #[test]
    fn hsv_to_rgb_matches() {
        assert_eq!(hsv_to_rgb(0.03285, 0.8287, 0.9843), rgb(251, 84, 43));
        assert_eq!(hsv_to_rgb(0., 1., 1.), rgb(255, 0, 0));
        assert_eq!(hsv_to_rgb(1., 1., 1.), rgb(255, 0, 0));
        assert_eq!(hsv_to_rgb(0.5, 0.5, 0.5), rgb(64, 128, 128));
        assert_eq!(hsv_to_rgb(200., 0.5, 0.8), rgb(102, 170, 204));
        assert_eq!(hsv_to_rgb(-0.25, 1.2, -1.), rgb(0, 0, 0));
        assert_eq!(hsv_to_rgb(0.9, 0.3, 0.7), rgb(179, 125, 157));
    }

    #[test]
    fn rgb_to_hsv_matches() {
        let hsv = rgb_to_hsv(251, 84, 43);
        assert!((hsv.h - 0.032_852_564_102_564_1).abs() < 1e-12, "{hsv:?}");
        assert!((hsv.s - 0.828_685_258_964_143_4).abs() < 1e-12);
        assert!((hsv.v - 0.984_313_725_490_196).abs() < 1e-12);
        let hsv = rgb_to_hsv(255, 0, 128);
        assert!((hsv.h - 0.916_339_869_281_045_8).abs() < 1e-12, "{hsv:?}");
        assert_eq!(rgb_to_hsv(0, 0, 0), Hsv::default());
    }

    #[test]
    fn rgb_to_hsl_matches() {
        let hsl = rgb_to_hsl(251, 84, 43);
        assert_eq!(hsl.h, 12.);
        assert!((hsl.s - 0.962_962_962_962_963).abs() < 1e-12, "{hsl:?}");
        assert!((hsl.l - 0.576_470_588_235_294_1).abs() < 1e-12);
        assert_eq!(rgb_to_hsl(122, 162, 247).h, 221.);
    }

    #[test]
    fn cmyk_matches() {
        assert_eq!(
            rgb_to_cmyk(251, 84, 43),
            Cmyk {
                c: 0,
                m: 67,
                y: 83,
                k: 2
            }
        );
        assert_eq!(
            rgb_to_cmyk(0, 0, 0),
            Cmyk {
                c: 0,
                m: 0,
                y: 0,
                k: 100
            }
        );
    }

    #[test]
    fn formats_match() {
        assert_eq!(rgb_to_hex(251., 84., 43., false), "#fb542b");
        assert_eq!(rgb_to_hex(251., 84., 43., true), "#FB542B");
        assert_eq!(rgb_to_hex(300., -4., 10.5, false), "#ff000b");
        assert_eq!(format_rgb(251, 84, 43), "251, 84, 43");
        assert_eq!(format_cmyk(251, 84, 43), "0%, 67%, 83%, 2%");
        assert_eq!(format_hsv(0.03285, 0.8287, 0.9843), "12°, 83%, 98%");
        assert_eq!(format_hsv(1., 1., 1.), "0°, 100%, 100%");
        assert_eq!(format_hsv(0.9999, 0.5, 0.5), "360°, 50%, 50%");
        assert_eq!(format_hsl(251, 84, 43), "12°, 96%, 58%");
        assert_eq!(format_hsl(128, 128, 128), "0°, 0%, 50%");
    }

    #[test]
    fn hex_to_rgb_matches() {
        assert_eq!(hex_to_rgb("#fb542b"), Some(rgb(251, 84, 43)));
        assert_eq!(hex_to_rgb("fff"), Some(rgb(255, 255, 255)));
        assert_eq!(hex_to_rgb(" #7aa2f780 "), Some(rgb(122, 162, 247)));
        assert_eq!(hex_to_rgb("12zz56"), Some(rgb(0, 0, 18)));
        assert_eq!(hex_to_rgb("zz"), None);
        assert_eq!(hex_to_rgb("#12345"), None);
        assert_eq!(hex_to_rgb("zzzzzz"), None);
    }

    #[test]
    fn hsl_to_rgb_matches() {
        assert_eq!(hsl_to_rgb(12., 0.96, 0.58), rgb(251, 86, 45));
        assert_eq!(hsl_to_rgb(-30., 0.5, 0.5), rgb(191, 64, 128));
        assert_eq!(hsl_to_rgb(400., 2., 0.25), rgb(128, 85, 0));
    }

    #[test]
    fn parsing_matches() {
        let cases: [(&str, Option<Rgb>); 22] = [
            ("coral", Some(rgb(255, 127, 80))),
            ("  Crimson ", Some(rgb(220, 20, 60))),
            ("#fb542b", Some(rgb(251, 84, 43))),
            ("FB542B", Some(rgb(251, 84, 43))),
            ("#abc", Some(rgb(170, 187, 204))),
            ("123", Some(rgb(17, 34, 51))),
            ("#fb542bzz", Some(rgb(251, 84, 43))),
            ("#fb54", None),
            ("rgb(251, 84, 43)", Some(rgb(251, 84, 43))),
            ("rgba(1 2 3 / 0.5)", Some(rgb(1, 2, 3))),
            ("251 84 43", Some(rgb(251, 84, 43))),
            ("251, 84, 43", Some(rgb(251, 84, 43))),
            ("1000, 84, 43", None),
            ("rgb(300, 1, 1)", None),
            ("hsl(12, 96%, 58%)", Some(rgb(251, 86, 45))),
            ("hsl(12 96 58)", Some(rgb(251, 86, 45))),
            ("12°, 96%, 58%", Some(rgb(251, 86, 45))),
            ("12, 96%, 58%", Some(rgb(251, 86, 45))),
            ("hsv(12, 83%, 98%)", Some(rgb(250, 84, 42))),
            ("hsva(200 50 80)", Some(rgb(102, 170, 204))),
            ("not a color", None),
            ("", None),
        ];
        for (input, expected) in cases {
            assert_eq!(parse_color_string(input), expected, "{input:?}");
        }
    }
}
