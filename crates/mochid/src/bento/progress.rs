//! `--progress`: an install or an update said as JSON lines on stdout, for
//! the settings panel, which shows them where the user pressed Install. A
//! line `stop` on stdin ends it, and it cleans up after itself as when a
//! build fails.
//!
//! ```json
//! {"of": "headset", "step": "fetching"}
//! {"of": "headset", "step": "building"}
//! {"of": "headset", "line": "   Compiling serde v1.0.228"}
//! {"done": {"kind": "plugin", "id": "headset", "name": "Headset"}}
//! ```

use std::io::{BufRead, Write};

use mochi_plugins::install::STOPPED;
use mochi_plugins::progress::{Step, Stop, Watch};
use serde_json::{Value, json};

static STOP: Stop = Stop::new();

/// Listens for `stop`, for as long as the command runs.
pub fn listen() {
    std::thread::spawn(|| {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if line.trim() == "stop" {
                STOP.stop();
            }
        }
    });
}

/// What an installer reports to, and is stopped by.
pub fn watch() -> Watch<'static> {
    Watch {
        report: &report,
        stop: &STOP,
    }
}

/// `Err` once the user stopped it, for between steps no installer takes.
pub fn going() -> Result<(), String> {
    if STOP.stopped() {
        Err(STOPPED.to_owned())
    } else {
        Ok(())
    }
}

/// Says something is fetched outside of an installer: a theme, a bento, or
/// a plugin whose id isn't known yet.
pub fn fetching(of: &str) {
    report(of, Step::Fetching);
}

/// Says what was installed.
pub fn done(kind: &str, id: &str, name: &str) {
    say(&json!({ "done": { "kind": kind, "id": id, "name": name } }));
}

fn report(id: &str, step: Step<'_>) {
    say(&match step {
        Step::Fetching => json!({ "of": id, "step": "fetching" }),
        Step::Building => json!({ "of": id, "step": "building" }),
        Step::Line(line) => json!({ "of": id, "line": line }),
    });
}

/// A line, there at once and not when a buffer fills. The panel may be gone;
/// the install goes on.
fn say(value: &Value) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{value}").and_then(|()| out.flush());
}
