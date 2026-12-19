//! Limits mochi-ui sets on its own process before any thread starts. The
//! defaults suit a program that keeps every core busy: gpui starts a
//! background thread per core, and so does the tokio runtime zbus starts.
//! A shell that mostly waits needs a few. See
//! docs/gpui-port/reports/MEM-THREADS.md.

/// gpui's background threads. They decode images and read files; layout and
/// drawing stay on the main thread.
const BACKGROUND_THREADS: usize = 4;

/// Workers of zbus's tokio runtime. It only parks the threads that run
/// zbus's connection executors, so one is enough.
const TOKIO_WORKERS: &str = "1";

/// Applies the limits.
///
/// zbus comes with gpui: the accessibility bus, the settings portal, power
/// profiles. When cargo builds mochi-ui together with mochid, as the
/// packages and `tools/ui` do, mochid turns on zbus's `tokio` feature. Each
/// zbus connection thread then blocks on a multi-thread tokio runtime that
/// has a worker per core, unless `TOKIO_WORKER_THREADS` says otherwise.
/// Programs mochi-ui starts (curl, `xdg-open`) inherit that variable.
///
/// # Safety
///
/// Call before any other thread exists: it sets an environment variable.
pub(crate) unsafe fn limit() {
    gpui_platform_linux::set_max_background_threads(BACKGROUND_THREADS);
    if std::env::var_os("TOKIO_WORKER_THREADS").is_none() {
        // SAFETY: the caller promises no other thread reads the environment.
        unsafe { std::env::set_var("TOKIO_WORKER_THREADS", TOKIO_WORKERS) };
    }
}
