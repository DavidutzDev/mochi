//! A virtual pointer for a headless Sway session, which has no input
//! devices: `swaymsg seat seat0 cursor` moves a cursor no client sees, and
//! `wlrctl pointer` makes a device only for the length of one command, so
//! the click lands before any client has a `wl_pointer`. This program keeps
//! one `zwlr_virtual_pointer_v1` alive on one output and reads commands, one
//! per line, from a file (a FIFO, see `tools/ui/pointer.sh`) or stdin:
//!
//! ```text
//! move X Y          put the pointer at X, Y in the output's logical pixels
//! press [BUTTON]    BUTTON is left (default), right or middle
//! release [BUTTON]
//! click [BUTTON]    press, then release 40 ms later
//! dclick [BUTTON]   two clicks
//! wheel N           N mouse wheel notches, down when positive
//! scroll DY [DX]    a touchpad scroll of DY (and DX) pixels, then its stop
//! ```
//!
//! `mochi-ui-pointer [--output NAME] [--input FILE]`. Without `--output`,
//! the first output the compositor lists. Each command is done when the
//! compositor answered a roundtrip after it.

#![allow(clippy::print_stdout, clippy::print_stderr)]

use std::fs::OpenOptions;
use std::io::{BufRead, BufReader, Read};
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, bail};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_pointer::{Axis, AxisSource, ButtonState};
use wayland_client::protocol::{wl_output, wl_registry, wl_seat};
use wayland_client::{Connection, Dispatch, Proxy as _, QueueHandle, WEnum};
use wayland_protocols_wlr::virtual_pointer::v1::client::{
    zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1,
    zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1,
};

/// Linux input event codes for the buttons (`linux/input-event-codes.h`).
const BTN_LEFT: u32 = 0x110;
const BTN_RIGHT: u32 = 0x111;
const BTN_MIDDLE: u32 = 0x112;

/// How far one wheel notch scrolls, as libinput reports it.
const WHEEL_STEP: f64 = 15.;

#[derive(Default)]
struct Output {
    name: Option<String>,
    mode: Option<(i32, i32)>,
    scale: i32,
}

#[derive(Default)]
struct State {
    outputs: Vec<(wl_output::WlOutput, Output)>,
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_output::WlOutput, ()> for State {
    fn event(
        state: &mut Self,
        output: &wl_output::WlOutput,
        event: wl_output::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some((_, info)) = state.outputs.iter_mut().find(|(o, _)| o == output) else {
            return;
        };
        match event {
            wl_output::Event::Name { name } => info.name = Some(name),
            wl_output::Event::Scale { factor } => info.scale = factor,
            wl_output::Event::Mode {
                flags: WEnum::Value(flags),
                width,
                height,
                ..
            } if flags.contains(wl_output::Mode::Current) => info.mode = Some((width, height)),
            _ => {}
        }
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for State {
    fn event(
        _: &mut Self,
        _: &wl_seat::WlSeat,
        _: wl_seat::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwlrVirtualPointerManagerV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &ZwlrVirtualPointerManagerV1,
        _: <ZwlrVirtualPointerManagerV1 as wayland_client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwlrVirtualPointerV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &ZwlrVirtualPointerV1,
        _: <ZwlrVirtualPointerV1 as wayland_client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

/// One line of input, parsed.
#[derive(Debug, Clone, PartialEq)]
enum Command {
    Move(f64, f64),
    Press(u32),
    Release(u32),
    Click(u32),
    DoubleClick(u32),
    Wheel(i32),
    Scroll(f64, f64),
}

fn button(word: Option<&str>) -> Result<u32> {
    Ok(match word {
        None | Some("left") => BTN_LEFT,
        Some("right") => BTN_RIGHT,
        Some("middle") => BTN_MIDDLE,
        Some(other) => bail!("no button {other:?}: left, right or middle"),
    })
}

fn number<T: std::str::FromStr>(word: Option<&str>, what: &str) -> Result<T> {
    word.with_context(|| format!("missing {what}"))?
        .parse()
        .map_err(|_| anyhow::anyhow!("{what} is not a number"))
}

/// Parses one line; `None` for a blank line or a comment.
fn parse(line: &str) -> Result<Option<Command>> {
    let mut words = line.split_whitespace();
    let Some(verb) = words.next() else {
        return Ok(None);
    };
    let command = match verb {
        _ if verb.starts_with('#') => return Ok(None),
        "move" => Command::Move(number(words.next(), "X")?, number(words.next(), "Y")?),
        "press" => Command::Press(button(words.next())?),
        "release" => Command::Release(button(words.next())?),
        "click" => Command::Click(button(words.next())?),
        "dclick" => Command::DoubleClick(button(words.next())?),
        "wheel" => Command::Wheel(number(words.next(), "N")?),
        "scroll" => {
            let dy = number(words.next(), "DY")?;
            let dx = words.next().map(|w| number(Some(w), "DX")).transpose()?;
            Command::Scroll(dy, dx.unwrap_or(0.))
        }
        other => bail!("unknown command {other:?}"),
    };
    if let Some(extra) = words.next() {
        bail!("unexpected {extra:?} after {verb}");
    }
    Ok(Some(command))
}

struct Pointer {
    device: ZwlrVirtualPointerV1,
    extent: (u32, u32),
    start: Instant,
}

impl Pointer {
    fn time(&self) -> u32 {
        // Wraps after 49 days, like the protocol's own timestamps.
        self.start.elapsed().as_millis() as u32
    }

    fn button(&self, code: u32, state: ButtonState) {
        self.device.button(self.time(), code, state);
        self.device.frame();
    }

    fn run(&self, command: &Command, conn: &Connection) -> Result<()> {
        let pause = |ms| {
            let _ = conn.flush();
            sleep(Duration::from_millis(ms));
        };
        match *command {
            Command::Move(x, y) => {
                let (w, h) = self.extent;
                let x = x.clamp(0., f64::from(w.saturating_sub(1)));
                let y = y.clamp(0., f64::from(h.saturating_sub(1)));
                self.device
                    .motion_absolute(self.time(), x as u32, y as u32, w, h);
                self.device.frame();
            }
            Command::Press(code) => self.button(code, ButtonState::Pressed),
            Command::Release(code) => self.button(code, ButtonState::Released),
            Command::Click(code) => {
                self.button(code, ButtonState::Pressed);
                pause(40);
                self.button(code, ButtonState::Released);
            }
            Command::DoubleClick(code) => {
                for _ in 0..2 {
                    self.button(code, ButtonState::Pressed);
                    pause(40);
                    self.button(code, ButtonState::Released);
                    pause(80);
                }
            }
            Command::Wheel(notches) => {
                let step = notches.signum();
                for _ in 0..notches.unsigned_abs() {
                    self.device.axis_source(AxisSource::Wheel);
                    self.device.axis_discrete(
                        self.time(),
                        Axis::VerticalScroll,
                        WHEEL_STEP * f64::from(step),
                        step,
                    );
                    self.device.frame();
                    pause(30);
                }
            }
            Command::Scroll(dy, dx) => {
                let time = self.time();
                self.device.axis_source(AxisSource::Finger);
                if dy != 0. {
                    self.device.axis(time, Axis::VerticalScroll, dy);
                }
                if dx != 0. {
                    self.device.axis(time, Axis::HorizontalScroll, dx);
                }
                self.device.frame();
                pause(30);
                self.device.axis_source(AxisSource::Finger);
                self.device.axis_stop(self.time(), Axis::VerticalScroll);
                self.device.axis_stop(self.time(), Axis::HorizontalScroll);
                self.device.frame();
            }
        }
        Ok(())
    }
}

struct Args {
    output: Option<String>,
    input: Option<String>,
}

fn args() -> Result<Args> {
    let mut args = Args {
        output: None,
        input: None,
    };
    let mut words = std::env::args().skip(1);
    while let Some(word) = words.next() {
        match word.as_str() {
            "--output" => args.output = Some(words.next().context("--output needs a name")?),
            "--input" => args.input = Some(words.next().context("--input needs a file")?),
            "-h" | "--help" => {
                println!("usage: mochi-ui-pointer [--output NAME] [--input FILE]");
                std::process::exit(0);
            }
            other => bail!("unknown argument {other:?}"),
        }
    }
    Ok(args)
}

fn main() -> Result<()> {
    let args = args()?;
    let conn = Connection::connect_to_env().context("no Wayland display")?;
    let (globals, mut queue) = registry_queue_init::<State>(&conn)?;
    let qh = queue.handle();
    let mut state = State::default();

    let manager: ZwlrVirtualPointerManagerV1 = globals
        .bind(&qh, 1..=2, ())
        .context("the compositor has no zwlr_virtual_pointer_manager_v1")?;
    let seat: wl_seat::WlSeat = globals.bind(&qh, 1..=1, ()).context("no wl_seat")?;
    for global in globals.contents().clone_list() {
        if global.interface == "wl_output" {
            let output: wl_output::WlOutput =
                globals
                    .registry()
                    .bind(global.name, global.version.min(4), &qh, ());
            state.outputs.push((
                output,
                Output {
                    scale: 1,
                    ..Output::default()
                },
            ));
        }
    }
    queue.roundtrip(&mut state)?;

    let (output, info) = match &args.output {
        Some(name) => state
            .outputs
            .iter()
            .find(|(_, info)| info.name.as_deref() == Some(name))
            .with_context(|| format!("no output named {name}"))?,
        None => state.outputs.first().context("no outputs")?,
    };
    let (output, name) = (output.clone(), info.name.clone().unwrap_or_default());
    let (w, h) = info.mode.context("the output sent no current mode")?;
    let scale = info.scale.max(1);
    let extent = ((w / scale).max(1) as u32, (h / scale).max(1) as u32);
    let device = if manager.version() >= 2 {
        manager.create_virtual_pointer_with_output(Some(&seat), Some(&output), &qh, ())
    } else {
        manager.create_virtual_pointer(Some(&seat), &qh, ())
    };
    let pointer = Pointer {
        device,
        extent,
        start: Instant::now(),
    };
    queue.roundtrip(&mut state)?;
    eprintln!("pointer on {name} ({}x{})", extent.0, extent.1);

    // A FIFO opened for writing too never reads as ended when a writer
    // closes it, so `pointer.sh` can write one command at a time.
    let input: Box<dyn Read> = match &args.input {
        Some(path) => Box::new(
            OpenOptions::new()
                .read(true)
                .write(true)
                .open(path)
                .with_context(|| format!("could not open {path}"))?,
        ),
        None => Box::new(std::io::stdin()),
    };
    for line in BufReader::new(input).lines() {
        let line = line?;
        match parse(&line) {
            Ok(Some(command)) => {
                pointer.run(&command, &conn)?;
                queue.roundtrip(&mut state)?;
            }
            Ok(None) => {}
            Err(error) => eprintln!("{line:?}: {error:#}"),
        }
    }
    pointer.device.destroy();
    conn.flush()?;
    Ok(())
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_every_command() {
        assert_eq!(parse("move 10 20.5").unwrap(), Some(Command::Move(10., 20.5)));
        assert_eq!(parse("click").unwrap(), Some(Command::Click(BTN_LEFT)));
        assert_eq!(parse("click right").unwrap(), Some(Command::Click(BTN_RIGHT)));
        assert_eq!(parse("press middle").unwrap(), Some(Command::Press(BTN_MIDDLE)));
        assert_eq!(parse("release").unwrap(), Some(Command::Release(BTN_LEFT)));
        assert_eq!(parse("dclick").unwrap(), Some(Command::DoubleClick(BTN_LEFT)));
        assert_eq!(parse("wheel -3").unwrap(), Some(Command::Wheel(-3)));
        assert_eq!(parse("scroll 40").unwrap(), Some(Command::Scroll(40., 0.)));
        assert_eq!(parse("scroll 0 -12").unwrap(), Some(Command::Scroll(0., -12.)));
        assert_eq!(parse("  ").unwrap(), None);
        assert_eq!(parse("# a note").unwrap(), None);
    }

    #[test]
    fn rejects_bad_lines() {
        assert!(parse("move 10").is_err());
        assert!(parse("move a b").is_err());
        assert!(parse("click top").is_err());
        assert!(parse("jump").is_err());
        assert!(parse("click left now").is_err());
    }
}
