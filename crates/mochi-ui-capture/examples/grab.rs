//! Copies an output once and writes it as a PPM, or streams it and reports
//! frame rate and resident memory:
//!
//! ```sh
//! cargo run -p mochi-ui-capture --example grab -- HEADLESS-1 /tmp/out.ppm
//! cargo run -p mochi-ui-capture --example grab -- HEADLESS-1 --stream 10 [WxH]
//! ```
//!
//! `hypr:<address>` copies a Hyprland window instead of an output.

#![allow(clippy::print_stdout, clippy::print_stderr)]

use std::process::ExitCode;
use std::time::{Duration, Instant};

use mochi_ui_capture::{Source, grab, stream};

fn source(arg: &str) -> Source {
    match arg.strip_prefix("hypr:") {
        Some(address) => Source::HyprlandWindow(
            u64::from_str_radix(address.trim_start_matches("0x"), 16).unwrap_or_default(),
        ),
        None => Source::Output(arg.to_owned()),
    }
}

/// A number from /proc/self/status, such as `VmRSS:` in kB.
fn status(key: &str) -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .unwrap_or_default()
        .lines()
        .find_map(|line| line.strip_prefix(key))
        .and_then(|rest| rest.trim().trim_end_matches("kB").trim().parse().ok())
        .unwrap_or_default()
}

/// Resident memory in kB.
fn rss() -> u64 {
    status("VmRSS:")
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(target) = args.first() else {
        eprintln!(
            "usage: grab <output|hypr:addr> <file.ppm> | --stream <seconds> [WxH] | --churn <rounds>"
        );
        return ExitCode::FAILURE;
    };
    if args.get(1).map(String::as_str) == Some("--churn") {
        // Start and drop streams; their threads and connections must go.
        let rounds: u32 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(20);
        for _ in 0..rounds {
            let frames = stream(source(target), false, Some((320, 180)));
            let _ = frames.next_timeout(Duration::from_secs(2));
        }
        println!("threads right after: {}", status("Threads:"));
        std::thread::sleep(Duration::from_millis(300));
        println!(
            "threads 300 ms later: {}, rss {} kB",
            status("Threads:"),
            rss()
        );
        return ExitCode::SUCCESS;
    }
    if args.get(1).map(String::as_str) == Some("--stream") {
        let seconds: u64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(5);
        let max = args.get(3).and_then(|size| {
            let (w, h) = size.split_once('x')?;
            Some((w.parse().ok()?, h.parse().ok()?))
        });
        let frames = stream(source(target), false, max);
        let start = Instant::now();
        let mut count = 0u32;
        let mut second = Instant::now();
        while start.elapsed() < Duration::from_secs(seconds) {
            match frames.next_timeout(Duration::from_millis(200)) {
                Some(Ok(frame)) => {
                    count += 1;
                    if second.elapsed() >= Duration::from_secs(1) {
                        println!(
                            "{count} frames/s, {}x{}, rss {} kB",
                            frame.width,
                            frame.height,
                            rss()
                        );
                        count = 0;
                        second = Instant::now();
                    }
                }
                Some(Err(error)) => {
                    eprintln!("{error}");
                    return ExitCode::FAILURE;
                }
                None => {
                    if second.elapsed() >= Duration::from_secs(1) {
                        println!("{count} frames/s (idle), rss {} kB", rss());
                        count = 0;
                        second = Instant::now();
                    }
                }
            }
        }
        return ExitCode::SUCCESS;
    }
    let started = Instant::now();
    match grab(source(target), false) {
        Ok(frame) => {
            let path = args
                .get(1)
                .cloned()
                .unwrap_or_else(|| "/tmp/grab.ppm".into());
            if let Err(error) = std::fs::write(&path, frame.to_ppm()) {
                eprintln!("cannot write {path}: {error}");
                return ExitCode::FAILURE;
            }
            println!(
                "{}x{} {:?} in {:?} -> {path}",
                frame.width,
                frame.height,
                frame.transform,
                started.elapsed()
            );
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
