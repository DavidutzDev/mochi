//! `kit::rich_text`: QML's `Text.StyledText` for the little markup Mochi
//! passes, like a notification's body (`notifications/src/markup.rs`):
//! `<b>`, `<i>`, `<u>`, `<s>`, `<br>`, `<a href>`, with `<strong>`, `<em>`,
//! `<del>` and `<strike>` as their short forms, and entities. Other tags
//! are dropped, as StyledText drops what it doesn't know. Whitespace folds
//! into one space, as in HTML; `<br>` breaks the line. Links take the link
//! color and an underline, and a click on one gives its `href`.

use std::ops::Range;
use std::rc::Rc;

use gpui::{
    App, ElementId, FontStyle, FontWeight, HighlightStyle, Hsla, InteractiveText, IntoElement,
    RenderOnce, SharedString, StrikethroughStyle, StyledText, UnderlineStyle, Window, px,
};

use crate::gradient::fallback;

/// Markup read into plain text and styled ranges.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rich {
    pub text: String,
    pub spans: Vec<Span>,
    pub links: Vec<(Range<usize>, String)>,
}

/// A range of the text with a style, in bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub link: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    pub range: Range<usize>,
    pub style: Style,
}

/// An entity's text, like `&amp;` without its `&` and `;`.
fn entity(name: &str) -> Option<char> {
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{a0}',
        _ => {
            let number = name.strip_prefix('#')?;
            let code = match number.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => number.parse().ok()?,
            };
            char::from_u32(code)?
        }
    })
}

/// The `href` of an `<a ...>` tag's attributes.
fn href(attributes: &str) -> Option<String> {
    let at = attributes.find("href")?;
    let rest = attributes[at + 4..].trim_start().strip_prefix('=')?.trim_start();
    let (quote, rest) = match rest.chars().next()? {
        q @ ('"' | '\'') => (q, &rest[1..]),
        _ => (' ', rest),
    };
    let end = rest.find(quote).unwrap_or(rest.len());
    let mut out = String::new();
    push_text(&mut out, &rest[..end], false);
    Some(out)
}

/// Appends `raw` with its entities read, folding whitespace when `fold`.
fn push_text(out: &mut String, raw: &str, fold: bool) {
    let mut chars = raw.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if c == '&'
            && let Some(end) = raw[i..].find(';').filter(|end| *end <= 10)
            && let Some(decoded) = entity(&raw[i + 1..i + end])
        {
            out.push(decoded);
            while chars.peek().is_some_and(|(j, _)| *j <= i + end) {
                chars.next();
            }
            continue;
        }
        if fold && c.is_whitespace() {
            if !out.ends_with(' ') && !out.ends_with('\n') && !out.is_empty() {
                out.push(' ');
            }
            continue;
        }
        out.push(c);
    }
}

/// Reads StyledText markup.
pub fn parse(markup: &str) -> Rich {
    let mut rich = Rich::default();
    let mut style = Style::default();
    // Open tags, innermost last, with where links started.
    let mut open: Vec<(String, usize, Option<String>)> = Vec::new();
    let mut rest = markup;
    let mut span_start = 0;
    let close_span = |rich: &mut Rich, style: Style, start: &mut usize| {
        if rich.text.len() > *start && style != Style::default() {
            rich.spans.push(Span {
                range: *start..rich.text.len(),
                style,
            });
        }
        *start = rich.text.len();
    };
    while !rest.is_empty() {
        let Some(lt) = rest.find('<') else {
            push_text(&mut rich.text, rest, true);
            break;
        };
        push_text(&mut rich.text, &rest[..lt], true);
        let after = &rest[lt + 1..];
        let Some(gt) = after.find('>') else {
            push_text(&mut rich.text, &rest[lt..], true);
            break;
        };
        let tag = after[..gt].trim();
        rest = &after[gt + 1..];
        let closing = tag.starts_with('/');
        let body = tag.trim_start_matches('/').trim_end_matches('/').trim();
        let (name, attributes) = match body.find(char::is_whitespace) {
            Some(at) => (&body[..at], &body[at..]),
            None => (body, ""),
        };
        let name = match name.to_ascii_lowercase().as_str() {
            "strong" => "b".to_owned(),
            "em" => "i".to_owned(),
            "del" | "strike" => "s".to_owned(),
            other => other.to_owned(),
        };
        if name == "br" {
            close_span(&mut rich, style, &mut span_start);
            if rich.text.ends_with(' ') {
                rich.text.pop();
                if let Some(last) = rich.spans.last_mut() {
                    last.range.end = last.range.end.min(rich.text.len());
                }
            }
            rich.text.push('\n');
            span_start = rich.text.len();
            continue;
        }
        if !matches!(name.as_str(), "b" | "i" | "u" | "s" | "a") {
            continue;
        }
        close_span(&mut rich, style, &mut span_start);
        if closing {
            if let Some(at) = open.iter().rposition(|(n, _, _)| *n == name) {
                let (_, start, link) = open.remove(at);
                if let Some(link) = link
                    && rich.text.len() > start
                {
                    rich.links.push((start..rich.text.len(), link));
                }
            }
        } else {
            let link = (name == "a").then(|| href(attributes)).flatten();
            if name != "a" || link.is_some() {
                open.push((name, rich.text.len(), link));
            }
        }
        style = Style::default();
        for (name, _, _) in &open {
            match name.as_str() {
                "b" => style.bold = true,
                "i" => style.italic = true,
                "u" => style.underline = true,
                "s" => style.strike = true,
                "a" => style.link = true,
                _ => {}
            }
        }
    }
    close_span(&mut rich, style, &mut span_start);
    // Tags left open close at the end.
    for (_, start, link) in open {
        if let Some(link) = link
            && rich.text.len() > start
        {
            rich.links.push((start..rich.text.len(), link));
        }
    }
    let trimmed = rich.text.trim_end().len();
    rich.text.truncate(trimmed);
    for span in &mut rich.spans {
        span.range.end = span.range.end.min(trimmed);
    }
    rich.spans.retain(|s| !s.range.is_empty());
    for (range, _) in &mut rich.links {
        range.end = range.end.min(trimmed);
    }
    rich.links.retain(|(r, _)| !r.is_empty());
    rich
}

type OnLink = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// StyledText markup as GPUI text, wrapping in its parent.
#[derive(IntoElement)]
pub struct RichText {
    id: ElementId,
    markup: SharedString,
    link_color: Hsla,
    on_link: Option<OnLink>,
}

impl std::fmt::Debug for RichText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RichText")
            .field("id", &self.id)
            .field("markup", &self.markup)
            .finish_non_exhaustive()
    }
}

/// Text from markup. Size, color and font come from the parent's text
/// style.
pub fn rich_text(id: impl Into<ElementId>, markup: impl Into<SharedString>) -> RichText {
    RichText {
        id: id.into(),
        markup: markup.into(),
        link_color: fallback::accent(),
        on_link: None,
    }
}

impl RichText {
    pub fn link_color(mut self, color: impl Into<Hsla>) -> Self {
        self.link_color = color.into();
        self
    }
    /// A click on a link gives its `href`, like `onLinkActivated`.
    pub fn on_link(mut self, f: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self {
        self.on_link = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for RichText {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let rich = parse(&self.markup);
        let link_color = self.link_color;
        let highlights: Vec<(Range<usize>, HighlightStyle)> = rich
            .spans
            .iter()
            .map(|span| {
                let s = span.style;
                let underline = s.underline || s.link;
                (
                    span.range.clone(),
                    HighlightStyle {
                        color: s.link.then_some(link_color),
                        font_weight: s.bold.then_some(FontWeight::BOLD),
                        font_style: s.italic.then_some(FontStyle::Italic),
                        underline: underline.then(|| UnderlineStyle {
                            thickness: px(1.),
                            color: None,
                            wavy: false,
                        }),
                        strikethrough: s.strike.then(|| StrikethroughStyle {
                            thickness: px(1.),
                            color: None,
                        }),
                        ..Default::default()
                    },
                )
            })
            .collect();
        let text = StyledText::new(SharedString::from(rich.text)).with_highlights(highlights);
        let ranges: Vec<Range<usize>> = rich.links.iter().map(|(r, _)| r.clone()).collect();
        let hrefs: Vec<String> = rich.links.into_iter().map(|(_, href)| href).collect();
        let interactive = InteractiveText::new(self.id, text);
        match self.on_link {
            Some(on_link) if !ranges.is_empty() => {
                interactive.on_click(ranges, move |index, window, cx| {
                    if let Some(href) = hrefs.get(index) {
                        on_link(href, window, cx);
                    }
                })
            }
            _ => interactive,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_folds_whitespace() {
        let rich = parse("Ada  Lovelace\n wrote");
        assert_eq!(rich.text, "Ada Lovelace wrote");
        assert!(rich.spans.is_empty());
    }

    #[test]
    fn nested_styles() {
        let rich = parse("<b>bold <i>and italic</i></b> plain");
        assert_eq!(rich.text, "bold and italic plain");
        assert_eq!(rich.spans.len(), 2);
        assert_eq!(rich.spans[0].range, 0..5);
        assert!(rich.spans[0].style.bold && !rich.spans[0].style.italic);
        assert_eq!(rich.spans[1].range, 5..15);
        assert!(rich.spans[1].style.bold && rich.spans[1].style.italic);
    }

    #[test]
    fn links_and_entities() {
        // From notifications/src/markdown.rs's tests.
        let rich =
            parse("<a href=\"https://example.org/?a=1&amp;b=2\">the <b>docs</b></a> &amp; more");
        assert_eq!(rich.text, "the docs & more");
        assert_eq!(
            rich.links,
            vec![(0..8, "https://example.org/?a=1&b=2".to_owned())]
        );
        assert!(rich.spans.iter().all(|s| s.range.end <= 8 && s.style.link));
        assert!(rich.spans.iter().any(|s| s.style.bold));
    }

    #[test]
    fn breaks_and_strike() {
        let rich = parse("one<br>two <s>gone</s> <del>also</del>");
        assert_eq!(rich.text, "one\ntwo gone also");
        assert_eq!(rich.spans.len(), 2);
        assert!(rich.spans.iter().all(|s| s.style.strike));
    }

    #[test]
    fn unknown_tags_and_escaped_text() {
        let rich = parse("Ada &lt;ada@example.org&gt; <span>x</span>");
        assert_eq!(rich.text, "Ada <ada@example.org> x");
        let numeric = parse("&#233;&#x263A;");
        assert_eq!(numeric.text, "é☺");
    }

    #[test]
    fn unclosed_tags_close_at_the_end() {
        let rich = parse("<b>open <a href='https://a.org'>link");
        assert_eq!(rich.text, "open link");
        assert_eq!(rich.links, vec![(5..9, "https://a.org".to_owned())]);
    }
}
