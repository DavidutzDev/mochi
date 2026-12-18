//! `Page.qml`: the Updates page, at the top of the module's page in the
//! settings. Whether this Mochi is the latest, how it updates, which
//! depends on how it was installed, and the changelog of each newer
//! release.

use std::time::{SystemTime, UNIX_EPOCH};

use gpui::{
    AnyElement, Context, IntoElement, ParentElement as _, Render, SharedString, Styled as _,
    Window, canvas, div, prelude::FluentBuilder as _, px,
};
use mochi_ui_kit::button::{Tone, action_button};
use mochi_ui_kit::shapes::{Outline, Stroke};
use mochi_ui_kit::small::section_label;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::theme::{Fonts, LINE_HEIGHT};
use mochi_ui_kit::{
    ActiveTheme as _, DaemonExt as _, MochiView, Registry, Theme, Ticker, Value, ViewInit,
    WindowInfo, payload,
};
use serde::Deserialize;

use crate::MODULE;

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Payload {
    current: Option<String>,
    latest: Option<String>,
    newer: Vec<Release>,
    /// Whether it looks for a release at start.
    check: Option<bool>,
    checking: bool,
    /// When it last looked, in seconds since the epoch.
    checked_at: Option<f64>,
    error: Option<String>,
    method: Method,
    about: String,
    command: String,
    /// The settings name a command of their own.
    custom: bool,
    /// Whether there's a terminal to run the command in.
    terminal: bool,
    job: Job,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Release {
    version: String,
    date: String,
    /// Its changelog section, in Markdown.
    notes: String,
    url: String,
}

#[derive(Debug, Deserialize, PartialEq)]
#[serde(default)]
struct Method {
    kind: String,
}

impl Default for Method {
    fn default() -> Self {
        Self {
            kind: "unknown".into(),
        }
    }
}

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Job {
    running: bool,
    error: Option<String>,
}

impl Payload {
    fn outdated(&self) -> bool {
        !self.newer.is_empty()
    }

    /// The install script updates in place; anything else runs a command.
    fn in_place(&self) -> bool {
        self.method.kind == "script" && !self.custom
    }

    fn failed(&self) -> bool {
        self.error.as_deref().is_some_and(|error| !error.is_empty())
    }

    /// The status's first line.
    fn headline(&self) -> String {
        let current = self.current.as_deref().unwrap_or("");
        if self.outdated() {
            format!("Mochi {} is out", self.latest.as_deref().unwrap_or(""))
        } else if self.checking && self.checked_at.is_none() {
            "Looking for a new release\u{2026}".into()
        } else if self.failed() {
            "Couldn't look for a new release".into()
        } else if self.checked_at.is_none() {
            format!("Mochi {current}")
        } else {
            format!("Mochi {current} is the latest")
        }
    }

    /// The status's second line, at `now` seconds since the epoch.
    fn detail(&self, now: f64) -> String {
        let mut parts = Vec::new();
        if self.outdated() {
            let behind = match self.newer.len() {
                1 => String::new(),
                count => format!(", {count} releases behind"),
            };
            parts.push(format!(
                "You have {}{behind}.",
                self.current.as_deref().unwrap_or("")
            ));
        }
        if let Some(error) = self
            .error
            .as_deref()
            .filter(|_| self.failed() && !self.checking)
        {
            parts.push(format!("{error}."));
        }
        match self.checked_at {
            Some(at) if at != 0. => parts.push(format!("Checked {}.", ago(at, now))),
            _ if self.check == Some(false) => parts.push("Checking at start is off.".into()),
            _ => {}
        }
        parts.join(" ")
    }

    /// The status's symbol.
    fn mark(&self) -> &'static str {
        if self.checking {
            "progress_activity"
        } else if self.outdated() {
            "system_update"
        } else if self.failed() {
            "cloud_off"
        } else {
            "check_circle"
        }
    }
}

/// How long ago `seconds` was, at `now`, both since the epoch.
fn ago(seconds: f64, now: f64) -> String {
    let minutes = ((now - seconds) / 60.).floor();
    if minutes < 1. {
        return "just now".into();
    }
    if minutes < 60. {
        return format!("{minutes} min ago");
    }
    let hours = (minutes / 60.).floor();
    if hours < 24. {
        format!("{hours} h ago")
    } else {
        format!("{} d ago", (hours / 24.).floor())
    }
}

/// A monospaced family for the command, as Qt's `"monospace"` finds one:
/// the usual ones first, then any with "Mono" in its name.
fn monospace(cx: &mut gpui::App) -> SharedString {
    const USUAL: [&str; 5] = [
        "DejaVu Sans Mono",
        "Noto Sans Mono",
        "Liberation Mono",
        "JetBrains Mono",
        "Source Code Pro",
    ];
    USUAL
        .iter()
        .find(|family| Fonts::has(family, cx))
        .map(|family| SharedString::from(*family))
        .or_else(|| Fonts::search("mono", cx).into_iter().next())
        .unwrap_or_else(|| "monospace".into())
}

fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0., |since| since.as_secs_f64())
}

pub(crate) struct Page {
    payload: Payload,
    window: WindowInfo,
    /// Turns the spinner while it checks.
    ticker: Ticker,
}

/// Material's `progress_activity`, turned `degrees`: three quarters of a
/// circle, drawn since a glyph can't turn.
fn spinner(size: f32, degrees: f32, color: gpui::Hsla) -> impl IntoElement {
    canvas(
        move |_, _, _| {
            let center = size / 2.;
            // design: the glyph's ring, 9 of 24 units out, 2 units thick
            let radius = size * 9. / 24.;
            let width = size * 2. / 24.;
            let at = |angle: f32| {
                let radians = (angle - 90.).to_radians();
                (
                    center + radius * radians.cos(),
                    center + radius * radians.sin(),
                )
            };
            let (x0, y0) = at(degrees);
            let (x1, y1) = at(degrees + 270.);
            let mut outline = Outline::new();
            outline.move_to(x0, y0).arc_to(radius, true, true, x1, y1);
            (outline, width)
        },
        move |bounds, (outline, width), window, _| {
            if let Some(path) = outline.stroke(bounds.origin, Stroke::round(width)) {
                window.paint_path(path, color);
            }
        },
    )
    .flex_none()
    .size(px(size))
}

/// A surface with rounded corners, `space_medium` in.
fn panel(t: &Theme) -> gpui::Div {
    div()
        .flex_none()
        .w_full()
        .rounded(t.radius_field)
        .bg(t.surface)
}

/// A section: its label, a little in, and what's under it.
fn section(label: &'static str, t: &Theme, cx: &gpui::App) -> gpui::Div {
    div()
        .flex_none()
        .w_full()
        .flex()
        .flex_col()
        .gap(t.space_small)
        .child(div().pl(t.space_medium).child(section_label(label, cx)))
}

impl MochiView for Page {
    fn new(value: &Value, init: ViewInit, _window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {
            payload: payload(value),
            window: init.window,
            ticker: Ticker::new(),
        }
    }

    fn set_payload(&mut self, value: &Value, _window: &mut Window, cx: &mut Context<Self>) {
        self.payload = payload(value);
        cx.notify();
    }
}

impl Page {
    fn status(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = &self.payload;
        let turn_ms = cx.theme().duration(1000.).as_secs_f64() * 1000.;
        let turning = p.checking && turn_ms > 0. && cx.daemon().shows(&self.window);
        self.ticker.set_running(turning, cx);
        let degrees = if turning {
            ((self.ticker.now(cx) % turn_ms) / turn_ms * 360.) as f32
        } else {
            0.
        };
        let check = action_button("check", window, cx)
            .text(if p.checking {
                "Checking\u{2026}"
            } else {
                "Check now"
            })
            .icon("refresh")
            .tone(Tone::Ghost)
            .disabled(p.checking)
            .on_click(|_, _, cx| {
                cx.daemon()
                    .command("updater", "check", Vec::<String>::new())
            });
        let t = cx.theme();
        let p = &self.payload;
        let size = f32::from(t.text_headline);
        let tone = if p.outdated() {
            t.accent
        } else if p.failed() && !p.checking {
            t.danger
        } else {
            t.muted
        };
        let detail = p.detail(now());
        let mark = if p.checking {
            spinner(size, degrees, tone).into_any_element()
        } else {
            symbol(p.mark()).size(size).color(tone).into_any_element()
        };
        panel(t).p(t.space_medium).child(
            div()
                .flex()
                .items_center()
                .gap(t.space_medium)
                .child(mark)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        // design: Page.qml's 2 pixels between the lines
                        .gap(px(2.))
                        .child(
                            t.text(p.headline())
                                .whitespace_normal()
                                .text_size(t.text_title)
                                .font_weight(t.weight_title),
                        )
                        .when(!detail.is_empty(), |el| {
                            el.child(t.text(detail).whitespace_normal().text_color(
                                if p.failed() && !p.checking && !p.outdated() {
                                    t.danger
                                } else {
                                    t.muted
                                },
                            ))
                        }),
                )
                .child(div().flex_none().child(check)),
        )
    }

    fn how(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = &self.payload;
        let in_place = p.in_place();
        let outdated = p.outdated();
        let buttons = if in_place {
            vec![
                action_button("update", window, cx)
                    .text(if outdated {
                        format!("Update to {}", p.latest.as_deref().unwrap_or(""))
                    } else {
                        "Up to date".into()
                    })
                    .icon("system_update")
                    .tone(Tone::Accent)
                    .disabled(!outdated || p.job.running)
                    .on_click(|_, _, cx| {
                        cx.daemon()
                            .command("updater", "update", Vec::<String>::new());
                    }),
            ]
        } else {
            vec![
                action_button("copy", window, cx)
                    .text("Copy")
                    .icon("content_copy")
                    .tone(Tone::Ghost)
                    .on_click(|_, _, cx| {
                        cx.daemon().command("updater", "copy", Vec::<String>::new());
                    }),
                action_button("run", window, cx)
                    .text("Run in a terminal")
                    .icon("terminal")
                    .tone(if outdated {
                        Tone::Accent
                    } else {
                        Tone::Neutral
                    })
                    .disabled(!p.terminal)
                    .on_click(|_, _, cx| {
                        cx.daemon().command("updater", "run", Vec::<String>::new());
                    }),
            ]
        };
        let mono = monospace(cx);
        let t = cx.theme();
        let p = &self.payload;
        let about = if p.custom {
            "With your own command, from the settings below.".to_owned()
        } else {
            p.about.clone()
        };
        let job = in_place && (p.job.running || p.job.error.is_some());
        section("How to update", t, cx).child(
            panel(t)
                .p(t.space_medium)
                .flex()
                .flex_col()
                .gap(t.space_medium)
                .child(t.text(about).whitespace_normal())
                .when(!in_place, |el| {
                    // The command, to copy.
                    el.child(
                        div()
                            .w_full()
                            .p(t.space_small)
                            .rounded(t.radius_field)
                            .bg(t.raised)
                            .child(
                                t.text(p.command.clone())
                                    .font_family(mono)
                                    .whitespace_normal(),
                            ),
                    )
                })
                .when(job, |el| {
                    // What the installer said, while it runs or when it failed.
                    el.child(
                        t.text(if p.job.running {
                            "Updating\u{2026} Mochi restarts once it's done.".to_owned()
                        } else {
                            format!(
                                "The update failed: {}",
                                p.job.error.as_deref().unwrap_or("")
                            )
                        })
                        .whitespace_normal()
                        .text_color(if p.job.running { t.muted } else { t.danger }),
                    )
                })
                .child(div().flex().justify_end().gap(t.space_small).children(buttons))
                .when(!in_place && !p.terminal, |el| {
                    el.child(
                        t.text(
                            "No terminal found to run it: set one below, or install xdg-terminal-exec.",
                        )
                        .whitespace_normal()
                        .text_size(t.text_caption)
                        .text_color(t.muted),
                    )
                }),
        )
    }

    fn release(
        &self,
        index: usize,
        release: &Release,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let version = release.version.clone();
        let github = (!release.url.is_empty()).then(|| {
            action_button(("github", index), window, cx)
                .text("On GitHub")
                .icon("open_in_new")
                .tone(Tone::Ghost)
                .on_click(move |_, _, cx| {
                    cx.daemon()
                        .command("updater", "open-release", [version.as_str()]);
                })
        });
        let t = cx.theme();
        let notes = if release.notes.is_empty() {
            "No notes for this release."
        } else {
            release.notes.as_str()
        };
        panel(t)
            .pt(t.space_medium)
            .pb(t.space_medium)
            .flex()
            .flex_col()
            .gap(t.space_small)
            .child(
                // As tall as the title: the button beside it hangs over.
                div()
                    .h(px(f32::from(t.text_title) * LINE_HEIGHT))
                    .pl(t.space_medium)
                    .pr(t.space_small)
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(t.space_small)
                            .child(
                                t.text(format!("Mochi {}", release.version))
                                    .text_size(t.text_title)
                                    .font_weight(t.weight_title),
                            )
                            .when(!release.date.is_empty(), |el| {
                                el.child(
                                    t.text(release.date.clone())
                                        .text_size(t.text_caption)
                                        .text_color(t.muted),
                                )
                            }),
                    )
                    .children(github),
            )
            .child(
                div()
                    .px(t.space_medium)
                    .child(markdown::view(("notes", index), notes, t)),
            )
            .into_any_element()
    }
}

impl Render for Page {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let status = self.status(window, cx);
        let how = self.how(window, cx);
        let newer = self.payload.newer.clone();
        let releases: Vec<AnyElement> = newer
            .iter()
            .enumerate()
            .map(|(index, release)| self.release(index, release, window, cx))
            .collect();
        let t = cx.theme();
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(t.space_large)
            .child(status)
            .child(how)
            .when(self.payload.outdated(), |el| {
                el.child(section("What's new", t, cx).children(releases))
            })
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Page>(MODULE, "Page");
}

/// The release notes: the little Markdown the changelog uses, as Qt's
/// `Text.MarkdownText` draws it. Paragraphs, `-` lists, and inline bold,
/// italics, code and links, which the kit's rich text draws.
mod markdown {
    use gpui::{ElementId, IntoElement, ParentElement as _, Styled as _, div, px};
    use mochi_ui_kit::Theme;
    use mochi_ui_kit::rich_text::rich_text;

    #[derive(Debug, PartialEq)]
    pub(super) enum Block {
        Paragraph(String),
        Item(String),
    }

    /// The blocks of `text`: paragraphs, and list items each on their own.
    pub(super) fn blocks(text: &str) -> Vec<Block> {
        let mut blocks = Vec::new();
        let mut current: Option<Block> = None;
        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                blocks.extend(current.take());
                continue;
            }
            let item = trimmed
                .strip_prefix("- ")
                .or_else(|| trimmed.strip_prefix("* "))
                .or_else(|| trimmed.strip_prefix("+ "));
            let heading = trimmed.trim_start_matches('#');
            match (item, &mut current) {
                (Some(item), _) => {
                    blocks.extend(current.take());
                    current = Some(Block::Item(item.to_owned()));
                }
                (None, _) if heading.len() < trimmed.len() && heading.starts_with(' ') => {
                    blocks.extend(current.take());
                    blocks.push(Block::Paragraph(format!("**{}**", heading.trim())));
                }
                (None, Some(Block::Paragraph(text) | Block::Item(text))) => {
                    text.push(' ');
                    text.push_str(trimmed);
                }
                (None, None) => current = Some(Block::Paragraph(trimmed.to_owned())),
            }
        }
        blocks.extend(current);
        blocks
    }

    fn escape(text: &str) -> String {
        text.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    }

    /// Inline Markdown as the kit's rich text markup.
    pub(super) fn inline(text: &str) -> String {
        let mut out = String::new();
        let mut rest = text;
        let mut bold = false;
        let mut italic = false;
        while let Some(c) = rest.chars().next() {
            if let Some(after) = rest.strip_prefix("**") {
                out.push_str(if bold { "</b>" } else { "<b>" });
                bold = !bold;
                rest = after;
            } else if c == '`' {
                // Code: its text as it is.
                let after = &rest[1..];
                match after.find('`') {
                    Some(end) => {
                        out.push_str(&escape(&after[..end]));
                        rest = &after[end + 1..];
                    }
                    None => {
                        out.push('`');
                        rest = after;
                    }
                }
            } else if c == '[' {
                let link = rest[1..].find("](").and_then(|close| {
                    let label = &rest[1..1 + close];
                    let target = &rest[close + 3..];
                    let end = target.find(')')?;
                    Some((label, &target[..end], &target[end + 1..]))
                });
                match link {
                    Some((label, href, after)) => {
                        out.push_str(&format!(
                            "<a href=\"{}\">{}</a>",
                            escape(href).replace('"', "&quot;"),
                            inline(label)
                        ));
                        rest = after;
                    }
                    None => {
                        out.push('[');
                        rest = &rest[1..];
                    }
                }
            } else if (c == '*' || c == '_')
                && (italic || rest[1..].contains(c))
                && (italic || !rest[1..].starts_with(' '))
            {
                out.push_str(if italic { "</i>" } else { "<i>" });
                italic = !italic;
                rest = &rest[1..];
            } else {
                out.push_str(&escape(&rest[..c.len_utf8()]));
                rest = &rest[c.len_utf8()..];
            }
        }
        if italic {
            out.push_str("</i>");
        }
        if bold {
            out.push_str("</b>");
        }
        out
    }

    /// The notes, a block under the other.
    pub(super) fn view(id: impl Into<ElementId>, text: &str, t: &Theme) -> impl IntoElement {
        let id: ElementId = id.into();
        let body = f32::from(t.text_body);
        div()
            .w_full()
            .flex()
            .flex_col()
            // design: Qt's Markdown paragraphs and items are this far apart
            .gap(px((body * 0.5).round()))
            .font_family(t.font_family.clone())
            .text_size(t.text_body)
            .line_height(gpui::relative(mochi_ui_kit::theme::LINE_HEIGHT))
            .text_color(t.foreground)
            .children(
                blocks(text)
                    .into_iter()
                    .enumerate()
                    .map(move |(index, block)| {
                        let child = ElementId::NamedChild(
                            std::sync::Arc::new(id.clone()),
                            index.to_string().into(),
                        );
                        match block {
                            Block::Paragraph(text) => div()
                                .w_full()
                                .child(rich_text(child, inline(&text)).link_color(t.accent))
                                .into_any_element(),
                            Block::Item(text) => {
                                div()
                                    .w_full()
                                    .flex()
                                    // design: Qt indents a list's bullets and its text
                                    .pl(px(body))
                                    .gap(px(body * 0.6))
                                    .child(div().flex_none().child("\u{2022}"))
                                    .child(div().flex_1().min_w_0().child(
                                        rich_text(child, inline(&text)).link_color(t.accent),
                                    ))
                                    .into_any_element()
                            }
                        }
                    }),
            )
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn blocks_split_on_blank_lines_and_items() {
            let notes = "**Added**\n\n- One\n  more of it\n- Two\n\nA closing\nparagraph.";
            assert_eq!(
                blocks(notes),
                vec![
                    Block::Paragraph("**Added**".into()),
                    Block::Item("One more of it".into()),
                    Block::Item("Two".into()),
                    Block::Paragraph("A closing paragraph.".into()),
                ]
            );
            assert_eq!(
                blocks("### Fixed"),
                vec![Block::Paragraph("**Fixed**".into())]
            );
        }

        #[test]
        fn inline_markup() {
            assert_eq!(inline("**Added**"), "<b>Added</b>");
            assert_eq!(inline("a `MOCHI-SHARE` b"), "a MOCHI-SHARE b");
            assert_eq!(
                inline("([#8](https://github.com/x/issues/8))"),
                "(<a href=\"https://github.com/x/issues/8\">#8</a>)"
            );
            assert_eq!(inline("*it* & <b>"), "<i>it</i> &amp; &lt;b&gt;");
            assert_eq!(inline("2 * 3"), "2 * 3");
            assert_eq!(inline("snake_case"), "snake_case");
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The module's state, as `lib.rs`'s `publish` makes it.
    fn state() -> Value {
        json!({
            "current": "0.4.7",
            "latest": "0.4.8",
            "newer": [{
                "version": "0.4.8",
                "date": "2026-11-23",
                "notes": "**Fixed**\n\n- On Hyprland, the capture picker showed.",
                "url": "https://github.com/DavidutzDev/mochi/releases/tag/v0.4.8"
            }],
            "check": true,
            "checking": false,
            "checked_at": 1_800_000_000u64,
            "error": null,
            "method": {"kind": "nix"},
            "about": "Mochi came from Nix.",
            "command": "nix profile upgrade mochi",
            "custom": false,
            "terminal": true,
            "job": {"running": false, "log": [], "error": null}
        })
    }

    #[test]
    fn the_state_parses() {
        let parsed: Payload = payload(&state());
        assert!(parsed.outdated() && !parsed.in_place());
        assert_eq!(parsed.newer[0].date, "2026-11-23");
        assert_eq!(parsed.method.kind, "nix");
        assert_eq!(parsed.headline(), "Mochi 0.4.8 is out");
        assert_eq!(
            parsed.detail(1_800_000_000. + 125.),
            "You have 0.4.7. Checked 2 min ago."
        );
        assert_eq!(parsed.mark(), "system_update");
    }

    #[test]
    fn script_installs_update_in_place() {
        let mut state = state();
        state["method"] = json!({"kind": "script", "prefix": "/home/ada/.local"});
        let parsed: Payload = payload(&state);
        assert!(parsed.in_place());
        state["custom"] = json!(true);
        let parsed: Payload = payload(&state);
        assert!(!parsed.in_place());
    }

    #[test]
    fn the_status_before_and_after_a_check() {
        let fresh: Payload = payload(
            &json!({"current": "0.4.8", "checking": true, "checked_at": null, "newer": []}),
        );
        assert_eq!(fresh.headline(), "Looking for a new release\u{2026}");
        assert_eq!(fresh.mark(), "progress_activity");
        let off: Payload =
            payload(&json!({"current": "0.4.8", "check": false, "checked_at": null}));
        assert_eq!(off.headline(), "Mochi 0.4.8");
        assert_eq!(off.detail(0.), "Checking at start is off.");
        let failed: Payload = payload(
            &json!({"current": "0.4.8", "error": "GitHub didn't answer", "checked_at": 100}),
        );
        assert_eq!(failed.headline(), "Couldn't look for a new release");
        assert_eq!(
            failed.detail(100.),
            "GitHub didn't answer. Checked just now."
        );
        assert_eq!(failed.mark(), "cloud_off");
        let latest: Payload = payload(&json!({"current": "0.4.8", "checked_at": 100}));
        assert_eq!(latest.headline(), "Mochi 0.4.8 is the latest");
        assert_eq!(latest.mark(), "check_circle");
    }

    #[test]
    fn several_releases_behind() {
        let mut state = state();
        state["newer"] = json!([{"version": "0.4.8"}, {"version": "0.4.7"}]);
        state["current"] = json!("0.4.6");
        let parsed: Payload = payload(&state);
        assert!(
            parsed
                .detail(1_800_000_000.)
                .starts_with("You have 0.4.6, 2 releases behind.")
        );
    }

    #[test]
    fn ago_counts_minutes_hours_and_days() {
        assert_eq!(ago(0., 59.), "just now");
        assert_eq!(ago(0., 60. * 5.), "5 min ago");
        assert_eq!(ago(0., 3600. * 3.), "3 h ago");
        assert_eq!(ago(0., 86400. * 2.), "2 d ago");
    }
}
