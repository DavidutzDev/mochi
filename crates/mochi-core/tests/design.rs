//! Views use the theme's scales, not raw sizes and colors, so they don't
//! drift apart. This reads every view crate's source, `modules/*/ui/src`
//! and the examples' `ui/src`, and counts the lines that set, by hand:
//!
//! - a size above 2 pixels, `px(13.)`: the theme has text sizes, spacing,
//!   radii and paddings (`t.text_body`, `t.space_small`, ...); a hairline
//!   or a nudge of a pixel or two is fine;
//! - a color, `rgb(0xff0000)`, `rgba(..)`, `hsla(0.5, ..)` or `"#ff0000"`:
//!   the theme has roles (`t.accent`, `t.muted`, ...).
//!
//! A line that needs one says why in a `// design:` comment, on the line or
//! alone a few lines above it. One comment covers a run of such lines, like
//! a width and a height in the same chain, up to the first line without a
//! raw value. Tests, after `#[cfg(test)]`, aren't read.
//! Files that broke these rules are listed with their counts in
//! `design-baseline.txt`: none may get worse, and one that gets better must
//! lower its count there, so the list only shrinks.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const BASELINE: &str = "tests/design-baseline.txt";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The `.rs` files under `dir`.
fn sources(dir: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            sources(&path, found);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            found.push(path);
        }
    }
}

/// The view crates' source directories: `<dir>/<name>/ui/src`.
fn view_crates(dir: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let src = entry.path().join("ui/src");
        if src.is_dir() {
            sources(&src, found);
        }
    }
}

/// The number literal at the start of `text`, like `13.`, `-2.5` or `0x1e1e2e`.
fn literal(text: &str) -> Option<f64> {
    let text = text.trim_start();
    let (negative, text) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let value = if let Some(hex) = text.strip_prefix("0x") {
        let digits: String = hex
            .chars()
            .take_while(|ch| ch.is_ascii_hexdigit() || *ch == '_')
            .filter(|ch| *ch != '_')
            .collect();
        u64::from_str_radix(&digits, 16).ok()? as f64
    } else {
        let end = text
            .find(|ch: char| !(ch.is_ascii_digit() || ch == '.' || ch == '_'))
            .unwrap_or(text.len());
        // `13.0_f32` and `13f32` are literals too.
        let rest = &text[end..];
        if !(rest.starts_with(')')
            || rest.starts_with(',')
            || rest.starts_with("f32")
            || rest.starts_with("_f32"))
        {
            return None;
        }
        text[..end].replace('_', "").parse().ok()?
    };
    Some(if negative { -value } else { value })
}

/// Whether `code` calls `name(` with a literal as the first argument, and
/// that literal passes `check`.
fn calls_with(code: &str, name: &str, check: impl Fn(f64) -> bool) -> bool {
    code.match_indices(&format!("{name}(")).any(|(at, _)| {
        let before = code[..at].chars().next_back();
        if before.is_some_and(|ch| ch.is_ascii_alphanumeric() || ch == '_') {
            return false;
        }
        literal(&code[at + name.len() + 1..]).is_some_and(&check)
    })
}

/// Whether a line of code sets a raw size or color.
fn breaks_scale(code: &str) -> bool {
    if calls_with(code, "px", |value| value.abs() > 2.0) {
        return true;
    }
    if ["rgb", "rgba", "hsla"]
        .iter()
        .any(|name| calls_with(code, name, |_| true))
    {
        return true;
    }
    code.match_indices("\"#").any(|(at, _)| {
        let digits: String = code[at + 2..]
            .chars()
            .take_while(char::is_ascii_hexdigit)
            .collect();
        matches!(digits.len(), 3 | 6 | 8) && code[at + 2 + digits.len()..].starts_with('"')
    })
}

/// How far a `// design:` comment reaches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cover {
    No,
    /// After a comment alone on its line: the first raw value within this
    /// many lines starts the covered run, past lines like `div()`.
    Ahead(u8),
    /// In a run of lines with raw values, which the comment covers.
    Run,
}

/// Lines a comment alone on its line may sit above the run it covers.
const REACH: u8 = 4;

/// The lines of a file that break the scales, with no `// design:` comment
/// covering them: their numbers, from 1, and their text. A comment covers
/// its own line and the run of lines with raw values right after it, up to
/// the first line without one. Alone on its line, it covers the first such
/// run within a few lines below, so it can sit above a `div()` that starts
/// the chain.
fn offending(text: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    let mut cover = Cover::No;
    for (index, line) in text.lines().enumerate() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("#[cfg(test)]") {
            break;
        }
        let (code, comment) = match line.find("//") {
            Some(at) => (&line[..at], &line[at..]),
            None => (line, ""),
        };
        let design = comment.starts_with("// design:");
        let only_comment = code.trim().is_empty();
        let raw = breaks_scale(code);
        if raw && !design && cover == Cover::No {
            found.push((index + 1, line.trim().to_owned()));
        }
        cover = match cover {
            _ if design && only_comment => Cover::Ahead(REACH),
            _ if design => Cover::Run,
            Cover::Ahead(_) | Cover::Run if raw => Cover::Run,
            // More lines of the same comment.
            Cover::Ahead(left) if only_comment => Cover::Ahead(left),
            Cover::Ahead(left) if left > 1 => Cover::Ahead(left - 1),
            _ => Cover::No,
        };
    }
    found
}

fn count(text: &str) -> usize {
    offending(text).len()
}

/// Each file with lines that break the scales, and those lines.
fn counts() -> BTreeMap<String, Vec<(usize, String)>> {
    let root = root();
    let mut found = Vec::new();
    view_crates(&root.join("modules"), &mut found);
    view_crates(&root.join("examples"), &mut found);
    view_crates(&root.join("examples/plugins"), &mut found);
    let mut counts = BTreeMap::new();
    for path in found {
        let name = path
            .strip_prefix(&root)
            .expect("found under the root")
            .to_string_lossy()
            .into_owned();
        let text = std::fs::read_to_string(&path).expect("views are readable");
        let lines = offending(&text);
        if !lines.is_empty() {
            counts.insert(name, lines);
        }
    }
    counts
}

fn baseline() -> BTreeMap<String, usize> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(BASELINE);
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter(|line| !line.trim().is_empty() && !line.starts_with('#'))
        .map(|line| {
            let (count, name) = line
                .trim()
                .split_once(' ')
                .expect("baseline lines are `<count> <path>`");
            (name.to_owned(), count.parse().expect("a count"))
        })
        .collect()
}

#[test]
fn views_use_the_theme_scales() {
    let counts = counts();
    assert!(
        counts.len() + baseline().len() > 0 || root().join("modules/idle/ui/src").is_dir(),
        "no view crates found"
    );
    // `MOCHI_WRITE_BASELINE=1 cargo test -p mochi-core --test design`
    // writes the current counts, after a change lowered them.
    if std::env::var_os("MOCHI_WRITE_BASELINE").is_some() {
        let mut text = String::from(
            "# View files that set raw sizes or colors without a `// design:` comment: `<count> <path>`.\n# Counts may only go down; see tests/design.rs.\n",
        );
        for (name, lines) in &counts {
            text.push_str(&format!("{} {name}\n", lines.len()));
        }
        std::fs::write(Path::new(env!("CARGO_MANIFEST_DIR")).join(BASELINE), text)
            .expect("the baseline is writable");
    }
    let baseline = baseline();
    let mut problems = Vec::new();
    for (name, lines) in &counts {
        let allowed = baseline.get(name).copied().unwrap_or(0);
        if lines.len() > allowed {
            let list: Vec<String> = lines
                .iter()
                .map(|(number, line)| format!("  {number}: {line}"))
                .collect();
            problems.push(format!(
                "{name}: {} raw sizes or colors, {allowed} allowed; use the theme's scales, or say why in a `// design:` comment:\n{}",
                lines.len(),
                list.join("\n")
            ));
        }
    }
    for (name, &allowed) in &baseline {
        let count = counts.get(name).map_or(0, Vec::len);
        if count < allowed {
            problems.push(format!(
                "{name}: down to {count} from {allowed}; lower its count in crates/mochi-core/{BASELINE}"
            ));
        }
    }
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
}

#[test]
fn finds_raw_values() {
    for line in [
        ".text_size(px(13.))",
        ".gap(px(10.0))",
        ".rounded(px(12.))",
        ".mt(px(-6.))",
        ".size(px(28_f32))",
        ".bg(rgb(0xff0000))",
        ".bg(gpui::rgba(0x00000080))",
        "let ink = hsla(0.5, 0.2, 0.3, 1.);",
        "color: \"#ff0000\",",
    ] {
        assert_eq!(count(line), 1, "{line}");
    }
    for line in [
        ".text_size(t.text_body)",
        ".gap(px(t.space_small))",
        ".border(px(1.))",
        ".mt(px(-2.))",
        ".w(px(width))",
        ".w(px(200.)) // design: Slider.qml's implicit width",
        "// .w(px(200.)) commented out",
        "text: \"#1 in charts\",",
        ".bg(t.accent.opacity(0.5))",
        "let rgb = hex_rgb(0x123456);",
    ] {
        assert_eq!(count(line), 0, "{line}");
    }
    // A comment covers the run of raw values after it, and no further.
    assert_eq!(
        count("// design: the dot\n.size(px(6.))\n.mt(px(4.))\n.flex()\n.mb(px(4.))"),
        1
    );
    assert_eq!(
        count("// design: the dot\ndiv()\n.flex_none()\n.size(px(6.))\n.flex()\n.mb(px(4.))"),
        1
    );
    // Too far above, it covers nothing.
    assert_eq!(count("// design: the dot\na\nb\nc\nd\n.size(px(6.))"), 1);
    assert_eq!(
        count(".w(px(40.)) // design: the field\n.h(px(30.))\n.flex()\n.mb(px(4.))"),
        1
    );
    // Tests aren't read.
    assert_eq!(
        count("#[cfg(test)]\nmod tests { const C: u32 = rgb(0x1); }"),
        0
    );
}
