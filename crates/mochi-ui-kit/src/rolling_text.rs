//! `RollingText`: text whose digits roll when they change, like a clock's
//! minutes or a percentage. The old digit slides out as the new one comes
//! in, upward when the number grows. Other characters change in place.
//! Digits all take the width of a 0, so the text doesn't jiggle. A digit
//! that changes every second, like a clock's seconds, changes in place:
//! rolling it would draw frames for a third of every second. Out of sight,
//! nothing rolls: the owner passes `animated(false)` then.

use std::sync::Arc;
use std::time::Instant;

use gpui::{
    App, ElementId, Font, FontFeatures, FontWeight, Hsla, IntoElement, ParentElement, Pixels,
    RenderOnce, SharedString, Styled, Window, div, font, px,
};

use crate::theme::ActiveTheme as _;
use crate::wavy::{ease, keep_going};

/// How soon a second change of a digit counts as frequent, in ms.
const OFTEN_MS: f32 = 1500.;

/// Tabular figures, so digits share one width.
pub fn tabular() -> FontFeatures {
    FontFeatures(Arc::new(vec![("tnum".to_owned(), 1)]))
}

/// A font's measures for laying out digits, at one size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DigitMetrics {
    /// The advance of a 0.
    pub zero: f32,
    pub ascent: f32,
    /// Below the baseline, as a positive number.
    pub descent: f32,
    /// The ink height of a 0, QML's `tightBoundingRect.height`: the cap
    /// height, which a lining 0 matches but for its overshoot.
    pub digit: f32,
}

impl DigitMetrics {
    /// A line's height: ascent plus descent, as Qt's `TextMetrics.height`.
    pub fn line(&self) -> f32 {
        self.ascent + self.descent
    }
}

/// Measures `font` at `size`.
pub fn digit_metrics(window: &Window, font: &Font, size: Pixels) -> DigitMetrics {
    let text = window.text_system();
    let id = text.resolve_font(font);
    let zero = text
        .advance(id, size, '0')
        .map(|s| f32::from(s.width))
        .unwrap_or(f32::from(size) * 0.6);
    let ascent = f32::from(text.ascent(id, size));
    let descent = f32::from(text.descent(id, size)).abs();
    // GPUI's `typographic_bounds` gives the line's box, not the ink: a
    // lining 0 stands as tall as a capital.
    let digit = f32::from(text.cap_height(id, size));
    DigitMetrics {
        zero,
        ascent,
        descent,
        digit,
    }
}

/// The number in `text`, from its digits, dots and minus signs, as QML's
/// `parseFloat(text.replace(/[^0-9.-]/g, ""))`.
pub fn number_in(text: &str) -> Option<f64> {
    let kept: String = text
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == '.' || *c == '-')
        .collect();
    // parseFloat reads the longest number at the start.
    let mut end = 0;
    let bytes = kept.as_bytes();
    let mut i = 0;
    if i < bytes.len() && bytes[i] == b'-' {
        i += 1;
    }
    let mut dot = false;
    let mut digits = false;
    while i < bytes.len() {
        match bytes[i] {
            b'0'..=b'9' => {
                digits = true;
                end = i + 1;
            }
            b'.' if !dot => dot = true,
            _ => break,
        }
        i += 1;
    }
    if !digits {
        return None;
    }
    kept[..end].parse().ok()
}

/// Whether going from `before` to `after` makes the number bigger, or is
/// not a number change at all.
pub fn rising(before: &str, after: &str) -> bool {
    match (number_in(before), number_in(after)) {
        (Some(b), Some(a)) => a >= b,
        _ => true,
    }
}

#[derive(Clone, Debug, Default)]
struct Slot {
    shown: Option<char>,
    leaving: Option<char>,
    changed_at: Option<Instant>,
    rolled_at: Option<Instant>,
}

#[derive(Debug, Default)]
struct RollState {
    text: String,
    rising: bool,
    slots: Vec<Slot>,
}

impl RollState {
    /// Takes a new text: which characters roll and which change in place.
    fn take(&mut self, text: &str, animated: bool, now: Instant) {
        if text == self.text {
            return;
        }
        self.rising = rising(&self.text, text);
        let chars: Vec<char> = text.chars().collect();
        self.slots.resize_with(chars.len(), Slot::default);
        for (slot, &c) in self.slots.iter_mut().zip(&chars) {
            if slot.shown == Some(c) {
                continue;
            }
            let often = slot
                .changed_at
                .is_some_and(|at| now.duration_since(at).as_secs_f32() * 1000. < OFTEN_MS);
            slot.changed_at = Some(now);
            if !animated || !c.is_ascii_digit() || slot.shown.is_none() || often {
                slot.shown = Some(c);
                slot.leaving = None;
                slot.rolled_at = None;
                continue;
            }
            slot.leaving = slot.shown;
            slot.shown = Some(c);
            slot.rolled_at = Some(now);
        }
        self.text = text.to_owned();
    }
}

/// Text whose digits roll as they change.
#[derive(Debug, IntoElement)]
pub struct RollingText {
    id: ElementId,
    text: SharedString,
    color: Option<Hsla>,
    size: Option<f32>,
    family: Option<SharedString>,
    weight: Option<FontWeight>,
    animated: bool,
    move_ms: Option<f32>,
    /// Text it is at least as wide as.
    reserve: Option<SharedString>,
}

pub fn rolling_text(id: impl Into<ElementId>, text: impl Into<SharedString>) -> RollingText {
    RollingText {
        id: id.into(),
        text: text.into(),
        color: None,
        size: None,
        family: None,
        weight: None,
        animated: true,
        move_ms: None,
        reserve: None,
    }
}

impl RollingText {
    pub fn color(mut self, color: impl Into<Hsla>) -> Self {
        self.color = Some(color.into());
        self
    }
    /// The pixel size.
    pub fn size(mut self, size: f32) -> Self {
        self.size = Some(size);
        self
    }
    pub fn family(mut self, family: impl Into<SharedString>) -> Self {
        self.family = Some(family.into());
        self
    }
    pub fn weight(mut self, weight: FontWeight) -> Self {
        self.weight = Some(weight);
        self
    }
    /// Off for the first value, instant changes, and out of sight.
    pub fn animated(mut self, animated: bool) -> Self {
        self.animated = animated;
        self
    }
    /// At least as wide as `text` would be, like QML's
    /// `width: Math.max(implicitWidth, widest.advanceWidth)`, so what
    /// follows doesn't shift as the text changes: `.reserve("100%")`.
    pub fn reserve(mut self, text: impl Into<SharedString>) -> Self {
        self.reserve = Some(text.into());
        self
    }
    /// `t.move_`: how long a roll takes.
    pub fn move_ms(mut self, ms: f32) -> Self {
        self.move_ms = Some(ms);
        self
    }
}

impl RenderOnce for RollingText {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let now = Instant::now();
        let theme = cx.theme();
        let mut base = font(self.family.clone().unwrap_or_else(|| theme.font_family.clone()));
        base.weight = self.weight.unwrap_or(theme.weight_body);
        base.features = tabular();
        let size = self.size.map_or(theme.text_body, px);
        let color = self.color.unwrap_or(theme.foreground);
        let move_ms = self
            .move_ms
            .unwrap_or(theme.move_.as_secs_f32() * 1000.)
            .max(0.);
        let animated = self.animated && move_ms > 0.;
        let metrics = digit_metrics(window, &base, size);
        let height = metrics.line();
        let text_system = window.text_system().clone();
        let font_id = text_system.resolve_font(&base);

        let initial = self.text.to_string();
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| {
            let mut state = RollState::default();
            state.take(&initial, false, now);
            state
        });
        let (slots, rising) = state.update(cx, |s, _| {
            s.take(&self.text, animated, now);
            // Rolls that ended.
            for slot in &mut s.slots {
                if slot.rolled_at.is_some_and(|at| {
                    now.duration_since(at).as_secs_f32() * 1000. >= move_ms
                }) {
                    slot.rolled_at = None;
                    slot.leaving = None;
                }
            }
            (s.slots.clone(), s.rising)
        });
        keep_going(window, slots.iter().any(|s| s.rolled_at.is_some()));

        let direction = if rising { 1. } else { -1. };
        let glyph = move |c: char, y: f32, opacity: f32| {
            div()
                .absolute()
                .left_0()
                .top(px(y))
                .h(px(height))
                .line_height(px(height))
                .opacity(opacity)
                .whitespace_nowrap()
                .child(SharedString::from(c.to_string()))
        };
        let cell_width = move |c: char| {
            if c.is_ascii_digit() {
                metrics.zero
            } else {
                text_system
                    .advance(font_id, size, c)
                    .map(|s| f32::from(s.width))
                    .unwrap_or(metrics.zero)
            }
        };
        let reserved: f32 = self
            .reserve
            .as_ref()
            .map_or(0., |text| text.chars().map(&cell_width).sum());
        div()
            .flex()
            .flex_row()
            .flex_none()
            .min_w(px(reserved))
            .h(px(height))
            .font(base)
            .text_size(size)
            .line_height(px(height))
            .text_color(color)
            .children(slots.into_iter().map(move |slot| {
                let c = slot.shown.unwrap_or(' ');
                let width = cell_width(c);
                let progress = match (slot.rolled_at, slot.leaving) {
                    (Some(at), Some(_)) if move_ms > 0. => ease::out_cubic(
                        (now.duration_since(at).as_secs_f32() * 1000. / move_ms).clamp(0., 1.),
                    ),
                    _ => 1.,
                };
                let mut cell = div()
                    .relative()
                    .flex_none()
                    .w(px(width))
                    .h(px(height))
                    .overflow_hidden();
                if let Some(old) = slot.leaving.filter(|_| progress < 1.) {
                    cell = cell.child(glyph(old, -direction * height * progress, 1. - progress));
                }
                cell.child(glyph(c, direction * height * (1. - progress), 1.))
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn numbers_as_parse_float_reads_them() {
        assert_eq!(number_in("42%"), Some(42.));
        assert_eq!(number_in("09:50"), Some(950.));
        assert_eq!(number_in("-3.5°"), Some(-3.5));
        assert_eq!(number_in("abc"), None);
        assert!(rising("09", "10"));
        assert!(!rising("10", "09"));
        assert!(rising("", "10"));
    }

    #[test]
    fn digits_roll_others_change_in_place() {
        let start = Instant::now();
        let mut state = RollState::default();
        state.take("09:59", false, start);
        assert!(state.slots.iter().all(|s| s.rolled_at.is_none()));
        let later = start + Duration::from_secs(60);
        state.take("10:00", true, later);
        assert!(state.rising);
        assert_eq!(state.slots[0].leaving, Some('0'));
        assert_eq!(state.slots[0].shown, Some('1'));
        // The colon didn't change.
        assert_eq!(state.slots[2].leaving, None);
        // A digit changing again within 1.5 s changes in place.
        state.take("10:01", true, later + Duration::from_millis(500));
        assert_eq!(state.slots[4].leaving, None);
        assert_eq!(state.slots[4].shown, Some('1'));
    }

    #[test]
    fn not_animated_changes_in_place() {
        let start = Instant::now();
        let mut state = RollState::default();
        state.take("1", false, start);
        state.take("2", false, start + Duration::from_secs(5));
        assert_eq!(state.slots[0].leaving, None);
        assert_eq!(state.slots[0].shown, Some('2'));
    }
}
