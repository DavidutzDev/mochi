//! Damages an output on every frame the compositor offers, with a small
//! layer surface that flips between two colors, so a stream's frame cap
//! can be checked against a source faster than it:
//!
//! ```sh
//! target/release/examples/damage HEADLESS-2 10
//! ```
//!
//! Prints how many frames it committed each second.

#![allow(clippy::print_stdout, clippy::print_stderr)]

use std::os::fd::{AsFd, FromRawFd, OwnedFd};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{
    wl_buffer, wl_callback, wl_compositor, wl_output, wl_registry, wl_shm, wl_shm_pool, wl_surface,
};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols_wlr::layer_shell::v1::client::{zwlr_layer_shell_v1, zwlr_layer_surface_v1};

const SIDE: i32 = 64;

struct State {
    names: Vec<(wl_output::WlOutput, String)>,
    configured: bool,
    frame_due: bool,
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let wanted = args.first().cloned().unwrap_or_else(|| "HEADLESS-2".into());
    let seconds: u64 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(10);
    let Ok(connection) = Connection::connect_to_env() else {
        eprintln!("no Wayland display");
        return ExitCode::FAILURE;
    };
    let Ok((globals, mut queue)) = registry_queue_init::<State>(&connection) else {
        eprintln!("cannot read the globals");
        return ExitCode::FAILURE;
    };
    let handle = queue.handle();
    let mut state = State {
        names: Vec::new(),
        configured: false,
        frame_due: false,
    };
    let (Ok(compositor), Ok(shm), Ok(shell)) = (
        globals.bind::<wl_compositor::WlCompositor, _, _>(&handle, 4..=4, ()),
        globals.bind::<wl_shm::WlShm, _, _>(&handle, 1..=1, ()),
        globals.bind::<zwlr_layer_shell_v1::ZwlrLayerShellV1, _, _>(&handle, 1..=4, ()),
    ) else {
        eprintln!("missing wl_compositor, wl_shm or layer shell");
        return ExitCode::FAILURE;
    };
    let registry = globals.registry();
    globals.contents().with_list(|list| {
        for global in list.iter().filter(|global| global.interface == "wl_output") {
            let output: wl_output::WlOutput = registry.bind(global.name, 4, &handle, ());
            state.names.push((output, String::new()));
        }
    });
    let _ = queue.roundtrip(&mut state);
    let output = state
        .names
        .iter()
        .find(|(_, name)| *name == wanted)
        .map(|(output, _)| output.clone());

    // Two buffers in one pool: orange and blue.
    let size = (SIDE * SIDE * 4) as usize;
    // SAFETY: plain flags and a valid name.
    let fd = unsafe { libc::memfd_create(c"damage".as_ptr(), libc::MFD_CLOEXEC) };
    if fd < 0 {
        eprintln!("no memfd");
        return ExitCode::FAILURE;
    }
    // SAFETY: memfd_create just returned it.
    let file = std::fs::File::from(unsafe { OwnedFd::from_raw_fd(fd) });
    let mut pixels = Vec::with_capacity(size * 2);
    for color in [[0x20u8, 0x80, 0xf0, 0xff], [0xf0, 0x60, 0x20, 0xff]] {
        for _ in 0..SIDE * SIDE {
            pixels.extend_from_slice(&color);
        }
    }
    if std::os::unix::fs::FileExt::write_all_at(&file, &pixels, 0).is_err() {
        eprintln!("cannot fill the buffers");
        return ExitCode::FAILURE;
    }
    let pool = shm.create_pool(file.as_fd(), (size * 2) as i32, &handle, ());
    let buffers: Vec<wl_buffer::WlBuffer> = (0..2)
        .map(|index| {
            pool.create_buffer(
                index * size as i32,
                SIDE,
                SIDE,
                SIDE * 4,
                wl_shm::Format::Xrgb8888,
                &handle,
                (),
            )
        })
        .collect();

    let surface = compositor.create_surface(&handle, ());
    let layer = shell.get_layer_surface(
        &surface,
        output.as_ref(),
        zwlr_layer_shell_v1::Layer::Overlay,
        "mochi-damage".into(),
        &handle,
        (),
    );
    layer.set_size(SIDE as u32, SIDE as u32);
    layer.set_anchor(zwlr_layer_surface_v1::Anchor::Bottom | zwlr_layer_surface_v1::Anchor::Right);
    surface.commit();
    while !state.configured {
        if queue.blocking_dispatch(&mut state).is_err() {
            return ExitCode::FAILURE;
        }
    }

    let start = Instant::now();
    let mut second = Instant::now();
    let mut count = 0u32;
    let mut flip = 0usize;
    state.frame_due = true;
    while start.elapsed() < Duration::from_secs(seconds) {
        if state.frame_due {
            state.frame_due = false;
            flip ^= 1;
            surface.attach(Some(&buffers[flip]), 0, 0);
            surface.damage_buffer(0, 0, SIDE, SIDE);
            surface.frame(&handle, ());
            surface.commit();
            count += 1;
        }
        if queue.blocking_dispatch(&mut state).is_err() {
            return ExitCode::FAILURE;
        }
        if second.elapsed() >= Duration::from_secs(1) {
            println!("damage: {count} commits/s");
            count = 0;
            second = Instant::now();
        }
    }
    ExitCode::SUCCESS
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
        if let wl_output::Event::Name { name } = event
            && let Some(entry) = state.names.iter_mut().find(|(known, _)| known == output)
        {
            entry.1 = name;
        }
    }
}

impl Dispatch<zwlr_layer_surface_v1::ZwlrLayerSurfaceV1, ()> for State {
    fn event(
        state: &mut Self,
        layer: &zwlr_layer_surface_v1::ZwlrLayerSurfaceV1,
        event: zwlr_layer_surface_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zwlr_layer_surface_v1::Event::Configure { serial, .. } = event {
            layer.ack_configure(serial);
            state.configured = true;
        }
    }
}

impl Dispatch<wl_callback::WlCallback, ()> for State {
    fn event(
        state: &mut Self,
        _: &wl_callback::WlCallback,
        event: wl_callback::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_callback::Event::Done { .. } = event {
            state.frame_due = true;
        }
    }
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

macro_rules! ignore {
    ($($interface:ty),*) => {
        $(impl Dispatch<$interface, ()> for State {
            fn event(
                _: &mut Self,
                _: &$interface,
                _: <$interface as Proxy>::Event,
                _: &(),
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
            }
        })*
    };
}

ignore!(
    wl_compositor::WlCompositor,
    wl_shm::WlShm,
    wl_shm_pool::WlShmPool,
    wl_buffer::WlBuffer,
    wl_surface::WlSurface,
    zwlr_layer_shell_v1::ZwlrLayerShellV1
);
