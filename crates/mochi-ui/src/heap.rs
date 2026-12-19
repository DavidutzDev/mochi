//! How mochi-ui's heap gives memory back after a panel closes.
//!
//! glibc's defaults keep a closed panel's memory: every thread that
//! allocates gets its own arena (up to 8 per core), the mmap threshold
//! rises to the size of the largest block freed (up to 32 MiB, so a decoded
//! 4K picture of 33 MB lands in an arena on the next decode), and a
//! thread's arena only shrinks when more than twice that is free at its
//! top. With GPUI's twelve workers decoding images and the renderer's and
//! driver's threads, each opened panel left tens of megabytes behind, and a
//! picture shown again was decoded into another worker's arena each time.
//!
//! [`tune`] fixes the thresholds and limits the arenas, and
//! [`trim_soon`] hands the free pages back after a view closes.

use std::time::Duration;

use gpui::{App, Global, Task};

/// Blocks this big or bigger get their own mapping, which goes back to the
/// system as soon as they are freed, such as decoded images.
const MMAP_THRESHOLD: i32 = 4 << 20;
/// A heap shrinks when this much is free at its top.
const TRIM_THRESHOLD: i32 = 8 << 20;
/// The main thread's arena and one for every other thread: the workers
/// decode an image now and then, the rest of the time they are idle.
const ARENA_MAX: i32 = 2;

/// How long after a view closes the heap is trimmed: after its fade, and
/// once for a quick run of closes.
const TRIM_AFTER: Duration = Duration::from_secs(2);

/// Sets glibc's malloc to give memory back. Call it first in `main`, before
/// any thread starts, so the arena limit holds for every thread.
pub(crate) fn tune() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        // From glibc's <malloc.h>.
        const M_TRIM_THRESHOLD: i32 = -1;
        const M_MMAP_THRESHOLD: i32 = -3;
        const M_ARENA_MAX: i32 = -8;
        unsafe extern "C" {
            fn mallopt(param: std::ffi::c_int, value: std::ffi::c_int) -> std::ffi::c_int;
        }
        for (param, value) in [
            (M_MMAP_THRESHOLD, MMAP_THRESHOLD),
            (M_TRIM_THRESHOLD, TRIM_THRESHOLD),
            (M_ARENA_MAX, ARENA_MAX),
        ] {
            // SAFETY: mallopt only changes malloc's parameters; it is safe
            // to call at any time.
            if unsafe { mallopt(param, value) } != 1 {
                log::debug!("mallopt({param}, {value}) was refused");
            }
        }
    }
}

/// The pending trim; a new one replaces it, which cancels it.
struct Trim(#[allow(dead_code)] Task<()>);

impl Global for Trim {}

/// Hands the pages malloc freed back to the system, [`TRIM_AFTER`] after a
/// view closed, on a background thread. Small blocks that live on (caches,
/// the next frame's buffers) keep whole pages of an arena otherwise.
pub(crate) fn trim_soon(cx: &mut App) {
    let task = cx.spawn(async move |cx| {
        cx.background_executor().timer(TRIM_AFTER).await;
        cx.background_executor().spawn(async { trim() }).await;
    });
    cx.set_global(Trim(task));
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn trim() {
    unsafe extern "C" {
        fn malloc_trim(pad: usize) -> std::ffi::c_int;
    }
    // SAFETY: malloc_trim only hands free pages of glibc's heaps back to the
    // kernel; it takes each arena's lock and touches no live allocation.
    unsafe {
        malloc_trim(0);
    }
}

#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
fn trim() {}
