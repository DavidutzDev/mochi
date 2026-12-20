# MEM-THREADS: threads, runtimes, allocator

mochi-ui with only the idle module now runs 21 threads instead of 40 and holds
37 MB of anonymous memory instead of 67 MB (Pss_Anon, release build, headless
Sway on the GTX 1060). With every module loaded and the control center and
settings panel opened and closed 12 times, anonymous memory ends at 57 MB
instead of 86 MB. Most of the drop is the fonts: mochi-ui read 31 MB of font
files into the heap, and now maps them. The thread cuts save little memory on
their own, about 2 MB.

Start: `7bba341`. Commits:

| Commit | Effect |
| --- | --- |
| 9e5b5ff | `gpui_platform_linux::set_max_background_threads(n)` caps gpui's background threads, which were one per core. vendor/PATCHES.md item 9. |
| cb941c4 | mochi-ui starts 4 gpui background threads, and one tokio worker instead of 12 (`crates/mochi-ui/src/process.rs`). |
| 824740d | The kit maps `MaterialSymbolsRounded.ttf`, `MaterialSymbolsRoundedFilled.ttf`, `Inter.ttc` and `InterVariable.ttf` instead of reading them (`symbol::load_fonts`). |
| 64be323 | The `daemon: ready, N modules, ...` line is logged at debug. It was logged at info on every session change, which is almost every message. |

## Who starts which thread

Before, with idle only, on a live session bus:

| Threads | Started by |
| --- | --- |
| `Worker-0` to `Worker-11` | gpui's background executor, one per core (`vendor/gpui_platform_linux/src/linux/dispatcher.rs`). |
| `tokio-rt-worker` x12 | zbus 5, see below. |
| `zbus::Connection executor` x3 | gpui's three zbus connections: the system bus for logind's `PrepareForSleep` (`platform.rs`), the session bus for the settings portal (ashpd), and accesskit's connection for the accessibility bus. |
| `mochi-ui` x4 | the main thread and three unnamed threads. |
| `[vkrt]`, `[vkps]`, `[vkcf]` | the NVIDIA driver. |
| `Timer` | gpui's timer thread. |
| `async-io`, `blocking-N`, `smol-N` | the async-io and blocking crates under zbus and ashpd. |
| `mochi-daemon` | the kit's daemon link (`daemon.rs`), one thread. |

The 12 tokio workers come from cargo's feature unification. The workspace
declares `zbus = { features = ["tokio"] }` for mochid. When cargo builds
mochi-ui in the same run as mochid, as `nix build .#mochi` and
`tools/ui/mochi.sh` builds do, gpui's zbus 5 gets the `tokio` feature too.
gpui's connections are made outside a tokio runtime, so zbus still uses its
async-io executor and starts a `zbus::Connection executor` thread per
connection. That thread runs `zbus::utils::block_on`, which with the `tokio`
feature is a static multi-thread tokio runtime with a worker per core
(`zbus-5.19.0/src/utils.rs`). The workers only park: the sockets are driven by
the `async-io` thread. `cargo build -p mochi-ui` alone gives no tokio threads
at all, which is why a dev build looks different from the package.

Nothing else in the crates I own starts threads at rest. The curl thread in
`crates/mochi-ui/src/http.rs` lives for one fetch. mochi-ui-capture starts its
threads per screencopy session, only when a view shows a live capture.

## What changed

- `TOKIO_WORKER_THREADS=1` is set at startup unless it is already set. Tokio
  reads it when zbus builds its runtime. mochi-ui can't reach zbus's private
  runtime, and gpui makes the connections, so the variable is the only handle
  short of editing zbus. Children mochi-ui starts (curl, `xdg-open` for
  `cx.open_url`, `fc-match`) inherit the variable.
- gpui gets 4 background threads. They decode images and read files; layout
  and drawing stay on the main thread.
- Font files are mapped with memmap2 and leaked, since gpui keeps fonts for
  the process's life. Only the pages text touches are resident, and they are
  page cache shared with any other process that maps the file. A file that
  can't be mapped is read as before. User fonts in the shell's `fonts/`
  directory (`theme::load_fonts`) are still read: they are small and may be
  edited in place.
- `process::limit()` is called next to `use_qt_text_blending()` at the top of
  `run_with`, before any thread exists. The renderer setup is untouched.

## Measurements

### How

- Builds: `cargo build --release -p mochi-ui -p mochid -p mochi` inside
  `nix develop`, so the features match the package's (zbus with `tokio`).
  Baseline at `7bba341`, after at `64be323`.
- Session: `tools/ui/session.sh mt` (headless Sway, HEADLESS-1 1600x900,
  HEADLESS-2 resized to 2560x1440). mochid ran with `--no-dev` from a clean
  environment, the dev shell's `LD_LIBRARY_PATH`, and `MOCHI_FONTS` pointing
  at the Gate's package fonts. mochi-ui chose the NVIDIA card (Vulkan).
- D-Bus: two private `dbus-daemon --config-file` buses with no service
  directories, as the session and system bus. With the dead addresses
  `tools/ui` normally uses, zbus fails to connect before it builds its
  runtime, so the 12 tokio workers never show. With the live buses the
  baseline shows the 40 threads measured on Hyprland.
- Numbers: `/proc/PID/smaps_rollup` (Rss, Pss, Pss_Anon, Pss_File), thread
  names from `/proc/PID/task/*/comm`, and `/proc/PID/smaps` summed by mapping.
  Each "rest" value is 15 s after start. A cycle is
  `mochi ipc control-center open`, 2.5 s, `close`, 1.5 s, `mochi ipc settings
  open`, 3 s, `close`, 1.5 s. Both panels open on HEADLESS-2 (the focused
  output) and draw (`/tmp/mg-shots/MT/final-cc.png`,
  `/tmp/mg-shots/MT/final-settings.png`).
- Pss_File moves by up to 15 MB between runs, because other processes on the
  machine (the user's own mochi-ui, other agents' sessions) map the same
  NVIDIA and Mesa libraries. Compare Pss_Anon and Rss. Base and final were run
  back to back.

### Idle module only

| Run | Rss | Pss | Pss_Anon | Pss_File | Threads |
| --- | --- | --- | --- | --- | --- |
| before, 1 | 205 MB | 132 MB | 67 MB | 64 MB | 40 |
| before, 2 | 204 MB | 132 MB | 67 MB | 64 MB | 40 |
| after, 1 | 174 MB | 101 MB | 36 MB | 65 MB | 21 |
| after, 2 | 176 MB | 104 MB | 37 MB | 66 MB | 21 |

After: `Worker-` x4, `mochi-ui` x4, `zbus::Connection executor` x3,
`blocking-` x2, `[vkrt]`, `[vkps]`, `[vkcf]`, `tokio-rt-worker` x1, `Timer`,
`smol-`, `mochi-daemon`, `async-io`.

Largest mappings, before: `[anon]` 34.8 MB, the mochi-ui binary 37 MB,
`[heap]` 19 MB, `/dev/nvidiactl` 15 MB. After: `[anon]` 4.6 MB, the binary
30 MB, `[heap]` 18.5 MB, `/dev/nvidiactl` 15 MB, `Inter.ttc` 5.6 MB (file
pages, shared). The two big fonts had been in `[anon]` as two mmap'd heap
blocks: `Inter.ttc` is 13.2 MB and `MaterialSymbolsRounded.ttf` 15.2 MB. Of
the latter, under 1 MB is resident now.

### All modules, panels opened and closed

| Point | Before Rss | Before Pss_Anon | After Rss | After Pss_Anon |
| --- | --- | --- | --- | --- |
| rest | 214 MB | 75 MB | 187 MB | 45 MB |
| 1 cycle | 228 MB | 86 MB | 202 MB | 54 MB |
| 6 cycles | 229 MB | 86 MB | 202 MB | 55 MB |
| 12 cycles | 229 MB | 86 MB | 205 MB | 57 MB |

Pss: 141, 155, 152, 156 MB before; 115, 125, 125, 128 MB after. Threads: 40
before, 21 after, at every point. Both builds grow about 10 MB on the first
cycle and then stay within 3 MB. I could not reproduce the growth from 85 to
199 MB seen on Hyprland: this session has no wallpaper, media covers,
notifications or launcher icons, and the growth here is the same in both
builds.

### Each change alone

| Variant (all modules, after 12 cycles unless noted) | Pss_Anon | Threads |
| --- | --- | --- |
| final | 57 MB | 21 |
| final with `TOKIO_WORKER_THREADS=12` (idle, rest) | 36 MB, against 36 to 37 | 32 |
| gpui at one thread per core | 59 MB | 29 |
| with `mallopt(M_ARENA_MAX, 2)` | 57 MB | 20 |
| with `M_ARENA_MAX` at 96 (glibc's default for 12 cores) | 57 MB | 21 |
| with `malloc_trim(0)` every 20 s (built `-p mochi-ui` alone) | 57 MB | 20 |

So the 12 tokio workers cost under 1 MB and gpui's 8 extra workers about
2 MB. Capping malloc arenas and trimming the heap changed nothing measurable,
so neither is in the change. A different allocator was not tried: the heap
holds about 19 MB at rest and the trim test shows little free memory held in
it.

heaptrack (`nix shell nixpkgs#heaptrack`) was not usable for the GPU path:
under it wgpu chose lavapipe, whose allocations (121 MB) swamped the profile.
mochi-ui's own Rust allocations peaked at about 20 MB in that run.

### Lock face

Session `mtl`, modules idle, osd, lock, widgets, weather, battery and media,
`mochi ipc lock lock`. mochi-lock ran from the same release build, with the
dev shell's libraries added to mochi-ui's and mochi-lock's RUNPATH by
patchelf, since mochi-lock clears the environment.
`MOCHI_LAVAPIPE_ICD=/run/opengl-driver/share/vulkan/icd.d/lvp_icd.x86_64.json`.
The renderer log shows llvmpipe chosen and `mochid 0.4.8 said hello`, `mochi
ipc lock status` said `locked`, and the face drew the stacked clock, the
weather card, the media card with its filled note symbol and the password
field (`/tmp/mg-shots/MT/lock-1.png`, `lock-2.png`). The face had Rss 219 MB,
Pss_Anon 57 MB and 37 threads: 12 of them are `llvmpipe-N`, Mesa's
rasterizer threads, which this unit did not touch. I stopped mochi-lock, the
face and the session by PID.

### Looks

Screenshots of the pill, the control center and the settings panel from both
builds in the same session (`/tmp/mg-shots/MT/base-*.png`,
`/tmp/mg-shots/MT/final-*.png`) differ in 0 pixels (`magick compare -metric
AE`).

## Checks

- `cargo clippy --no-deps -p mochi-ui -p mochi-ui-kit --all-targets -- -D
  warnings`: clean.
- `cargo test -p mochi-ui -p mochi-ui-kit --lib --bins --tests`: 22 and 147
  passed. `gpui_platform_linux`'s own tests need its `test-support` feature,
  which cargo won't set on a crate outside the workspace, so the cap was
  checked by the running process's thread names instead.

## What is left

- The package still builds zbus 5 with `tokio` for mochi-ui. Building
  mochi-ui in a cargo run of its own (in `packaging/nix/package.nix`) would
  drop the tokio runtime entirely, at the cost of compiling the shared
  dependencies twice. `TOKIO_WORKER_THREADS` makes the difference one thread.
- gpui's three zbus connections each keep an executor thread. Sharing one
  connection, or skipping accesskit's when no screen reader runs, means
  changing gpui_platform_linux and accesskit_unix.
- The lock face starts 12 `llvmpipe` threads. `LP_NUM_THREADS` would cap
  them, but that trades frame time on a software renderer and belongs to the
  lock face's renderer setup.
- The growth after opening panels on Hyprland (85 to 199 MB anonymous) needs
  a profile on that machine with real wallpaper, covers and icons. Here it was
  10 MB, the same before and after this change.
- `Inter.ttc` is 13.2 MB, of which 5.6 MB is touched at startup (fontdb reads
  every face's tables). Loading only the weights the theme uses would cut
  that, but it is page cache, not anonymous memory.
