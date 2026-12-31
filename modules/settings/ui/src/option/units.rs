//! Numbers the way people say them: 5000 with the unit `ms` reads "5 s",
//! 90 with `min` reads "1 h 30 min", and typing "8", "1.5 s" or "2 min"
//! into either is understood.

/// Milliseconds in what a duration's unit counts, `None` for the others.
fn duration(unit: &str) -> Option<f64> {
    match unit {
        "ms" => Some(1.),
        "s" => Some(1000.),
        "min" => Some(60_000.),
        "h" => Some(3_600_000.),
        _ => None,
    }
}

/// A number without a tail of zeros, at most two decimals.
fn plain(number: f64) -> String {
    let rounded = (number * 100.).round() / 100.;
    if rounded.fract() == 0. {
        format!("{}", rounded as i64)
    } else {
        format!("{rounded}")
    }
}

/// `words` for one of them: "copies" is "copy", "notifications"
/// "notification".
fn singular(words: &str) -> String {
    if words.len() <= 3 {
        return words.to_owned();
    }
    if let Some(stem) = words.strip_suffix("ies") {
        return format!("{stem}y");
    }
    words.strip_suffix('s').unwrap_or(words).to_owned()
}

/// "1 h 30 min" for its milliseconds: the two largest parts there are.
fn said(ms: f64) -> String {
    if ms < 1000. {
        return format!("{} ms", plain(ms));
    }
    if ms < 60_000. {
        return format!("{} s", plain(ms / 1000.));
    }
    let seconds = (ms / 1000.).round() as i64;
    let parts = [
        (seconds / 86_400, "d"),
        (seconds / 3600 % 24, "h"),
        (seconds / 60 % 60, "min"),
        (seconds % 60, "s"),
    ];
    parts
        .iter()
        .skip_while(|(count, _)| *count == 0)
        .take(2)
        .filter(|(count, _)| *count > 0)
        .map(|(count, unit)| match (*unit, *count) {
            ("d", 1) => "1 day".to_owned(),
            ("d", days) => format!("{days} days"),
            (unit, count) => format!("{count} {unit}"),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// `number`, which counts `unit`, as the panel shows it.
pub(crate) fn shown(number: f64, unit: &str) -> String {
    if let Some(each) = duration(unit) {
        return if number == 0. {
            format!("0 {}", if unit == "ms" { "s" } else { unit })
        } else {
            said(number * each)
        };
    }
    let count = plain(number);
    match unit {
        "" => count,
        "%" | "°" | "×" => format!("{count}{unit}"),
        words if number == 1. => format!("{count} {}", singular(words)),
        words => format!("{count} {words}"),
    }
}

/// The number at the start of `text`, and what's after it. A comma is a
/// decimal point.
fn number(text: &str) -> Option<(f64, &str)> {
    let end = text
        .char_indices()
        .find(|(at, c)| {
            !(c.is_ascii_digit() || matches!(c, '.' | ',') || (*at == 0 && matches!(c, '-' | '+')))
        })
        .map_or(text.len(), |(at, _)| at);
    let value = text[..end].replace(',', ".").parse::<f64>().ok()?;
    Some((value, text[end..].trim_start()))
}

/// What a duration's word counts in milliseconds.
fn word(text: &str) -> Option<f64> {
    Some(match text {
        "ms" | "millisecond" | "milliseconds" => 1.,
        "s" | "sec" | "secs" | "second" | "seconds" => 1000.,
        "m" | "min" | "mins" | "minute" | "minutes" => 60_000.,
        "h" | "hour" | "hours" => 3_600_000.,
        "d" | "day" | "days" => 86_400_000.,
        _ => return None,
    })
}

/// What someone typed, counted in `unit`. `now` is the number shown before:
/// a bare "8" over "5 s" is 8 seconds, and over "350 ms" 8 milliseconds.
pub(crate) fn parse(text: &str, unit: &str, now: f64) -> Option<f64> {
    let text = text.trim().to_lowercase();
    let Some(each) = duration(unit) else {
        // The unit may be left in, or out.
        let (value, _) = number(&text)?;
        return Some(value);
    };
    let (first, rest) = number(&text)?;
    if rest.is_empty() {
        // Milliseconds that read as seconds are typed as seconds.
        let seconds = unit == "ms" && (now == 0. || now >= 1000.) && first.abs() < 100.;
        return Some(if seconds { first * 1000. } else { first });
    }
    let mut total = 0.;
    let mut left = text.as_str();
    while !left.is_empty() {
        let (value, after) = number(left)?;
        let end = after
            .find(|c: char| !c.is_alphabetic())
            .unwrap_or(after.len());
        total += value * word(&after[..end])?;
        left = after[end..].trim_start();
    }
    Some(total / each)
}

/// How far one step moves `number`: smaller for smaller ones.
pub(crate) fn step(number: f64, unit: &str) -> f64 {
    let sizes: &[(f64, f64)] = match unit {
        "ms" => &[
            (200., 10.),
            (1000., 50.),
            (10_000., 500.),
            (60_000., 1000.),
            (f64::INFINITY, 5000.),
        ],
        "s" | "min" => &[(10., 1.), (60., 5.), (300., 30.), (f64::INFINITY, 60.)],
        "h" => &[(24., 1.), (f64::INFINITY, 24.)],
        _ => &[
            (30., 1.),
            (200., 10.),
            (2000., 50.),
            (20_000., 1000.),
            (f64::INFINITY, 10_000.),
        ],
    };
    sizes
        .iter()
        .find(|(under, _)| number.abs() < *under)
        .map_or(1., |(_, step)| *step)
}

/// The number one step up or down (`-1.`) from `number`, on a multiple of
/// the step.
pub(crate) fn stepped(number: f64, unit: &str, direction: f64) -> f64 {
    // Down from 60 s goes by the steps under it.
    let step = step(number + direction.min(0.), unit);
    let at = number / step;
    let next = if direction < 0. {
        (at - 1e-6).floor()
    } else {
        (at + 1e-6).floor() + 1.
    };
    next * step
}

/// A step for a slider over `span`: about 200 places, on a round number.
pub(crate) fn grain(span: f64, whole: bool) -> f64 {
    let rough = span / 200.;
    if whole && rough <= 1. {
        return 1.;
    }
    let power = 10f64.powf(rough.log10().floor());
    let grain = [1., 2., 5., 10.]
        .into_iter()
        .map(|times| times * power)
        .find(|grain| *grain >= rough - 1e-9)
        .unwrap_or(power * 10.);
    if whole { grain.max(1.) } else { grain }
}

/// A command as typed: words between spaces, with quotes around the ones
/// that hold some.
pub(crate) fn words(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quote: Option<char> = None;
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(open), c) if c == open => quote = None,
            (Some('"') | None, '\\') => word
                .get_or_insert_default()
                .push(chars.next().unwrap_or('\\')),
            (Some(_), c) => word.get_or_insert_default().push(c),
            (None, '"' | '\'') => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            (None, c) if c.is_whitespace() => words.extend(word.take()),
            (None, c) => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    words
}

/// The words of a command as one line, which [`words`] reads back.
pub(crate) fn line<'a>(words: impl IntoIterator<Item = &'a str>) -> String {
    words
        .into_iter()
        .map(|word| {
            let safe = !word.is_empty()
                && !word
                    .chars()
                    .any(|c| c.is_whitespace() || matches!(c, '"' | '\'' | '\\'));
            if safe {
                word.to_owned()
            } else {
                format!("\"{}\"", word.replace('\\', "\\\\").replace('"', "\\\""))
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_read_as_people_say_them() {
        for (number, unit, want) in [
            (5000., "ms", "5 s"),
            (1500., "ms", "1.5 s"),
            (350., "ms", "350 ms"),
            (90_000., "ms", "1 min 30 s"),
            (0., "ms", "0 s"),
            (30., "s", "30 s"),
            (60., "s", "1 min"),
            (25., "min", "25 min"),
            (90., "min", "1 h 30 min"),
            (12., "h", "12 h"),
            (24., "h", "1 day"),
            (168., "h", "7 days"),
            (80., "%", "80%"),
            (1.25, "×", "1.25×"),
            (34., "px", "34 px"),
            (50., "notifications", "50 notifications"),
            (1., "notifications", "1 notification"),
            (1., "copies", "1 copy"),
            (1., "px", "1 px"),
            (45.76, "°", "45.76°"),
            (4., "", "4"),
        ] {
            assert_eq!(shown(number, unit), want, "{number} {unit}");
        }
    }

    #[test]
    fn what_is_typed_is_understood() {
        // A bare number is what the field showed before.
        assert_eq!(parse("8", "ms", 5000.), Some(8000.));
        assert_eq!(parse("2,5", "ms", 5000.), Some(2500.));
        assert_eq!(parse("400", "ms", 350.), Some(400.));
        assert_eq!(parse("800", "ms", 5000.), Some(800.));
        assert_eq!(parse("10", "min", 5.), Some(10.));
        // With a unit, whatever it is.
        assert_eq!(parse("1.5 s", "ms", 350.), Some(1500.));
        assert_eq!(parse("350ms", "ms", 5000.), Some(350.));
        assert_eq!(parse("1 h 30 min", "min", 5.), Some(90.));
        assert_eq!(parse("2 days", "h", 1.), Some(48.));
        assert_eq!(parse("80%", "%", 50.), Some(80.));
        assert_eq!(parse("120 notifications", "notifications", 50.), Some(120.));
        assert_eq!(parse("-73.9°", "°", 0.), Some(-73.9));
        for wrong in ["", "soon", "5 parsecs", "s"] {
            assert_eq!(parse(wrong, "ms", 5000.), None, "{wrong}");
        }
        // Each reads back what it shows.
        for number in [350., 1500., 90_000., 3_600_000.] {
            assert_eq!(parse(&shown(number, "ms"), "ms", number), Some(number));
        }
    }

    #[test]
    fn steps_land_on_round_numbers() {
        assert_eq!(stepped(5000., "ms", 1.), 5500.);
        assert_eq!(stepped(5200., "ms", 1.), 5500.);
        assert_eq!(stepped(5200., "ms", -1.), 5000.);
        assert_eq!(stepped(1000., "ms", -1.), 950.);
        assert_eq!(stepped(25., "min", 1.), 30.);
        assert_eq!(stepped(5., "min", -1.), 4.);
        assert_eq!(stepped(4., "", 1.), 5.);
        assert_eq!(stepped(50., "results", 1.), 60.);
        assert_eq!(stepped(200_000., "files", -1.), 190_000.);
    }

    #[test]
    fn a_slider_moves_by_round_numbers() {
        assert_eq!(grain(32., true), 1.);
        assert_eq!(grain(15_000., true), 100.);
        assert_eq!(grain(1400., true), 10.);
        assert_eq!(grain(5000., true), 50.);
        assert!((grain(2.75, false) - 0.02).abs() < 1e-9);
    }

    #[test]
    fn a_command_is_words_and_quotes() {
        assert_eq!(words("satty --filename"), ["satty", "--filename"]);
        assert_eq!(
            words("sh -c 'echo \"hi\" you'  \"a b\""),
            ["sh", "-c", "echo \"hi\" you", "a b"]
        );
        assert_eq!(words("a\\ b \"\""), ["a b", ""]);
        assert!(words("  ").is_empty());
        for command in [
            vec!["mpv", "--no-video"],
            vec!["a b", "c\"d", "e\\f", "", "g'h"],
        ] {
            assert_eq!(words(&line(command.iter().copied())), command);
        }
    }
}
