# PERF-OPEN: slow startup, first opens and the control center toggle

The user reported three problems with the GPUI shell on Hyprland with the
GTX 1060 and two monitors. Views stutter the first time they open, and
startup is slow. Pressing super+c (the control center toggle) again and
again lags. Startup logs 4 lines of `ERROR Failed to load asset:
Io(NotFound)`. This unit fixes those. The lag in long lists of
notifications, captures and clipboard entries belongs to PERF-LISTS.

Result on headless Sway with the GTX 1060, release-ui builds, median of 3
runs:

| What | Before | After |
| --- | --- | --- |
| A panel's first frame after the daemon's message | 105–120 ms | 4–20 ms |
| First open of the launcher, first frame | 192 ms | 9 ms |
| First open of the notifications page, first frame | 185 ms | 12.5 ms |
| Frames the island draws per super+c press at 0.15 s | 3–4 | 9–10 |
| First island frame after mochi-ui starts | 192 ms | 131 ms |
| First desktop frame after mochi-ui starts | 246 ms | 159 ms |
| `Failed to load asset` lines per run | 17 | 0 |

Screenshots of seven views match, except for the clock and the times shown
in the lists.

Start: `399c7ec` (mochi-gpui). Commits:

| Commit | Effect |
| --- | --- |
| 0aed94b | `MOCHI_UI_PERF=1` timing, `tools/ui/perfdata.sh`, more `memcycle.sh` steps, vendor patch 11. No behavior change. This is the "before" build. |
| cacb5d1 | The island starts opening on the first frame the compositor asks for. |
| 183ed47 | Icon lookups use folder listings read once, off the main thread. |
| 471fe1b | Every window reuses the first window's render pipelines (patch 13). |
| 8e41132 | A thread loads the Vulkan drivers while mochi-ui starts (patch 14). |
| 7f94c89 | A missing local cover shows the placeholder without an error. gpui's image errors name the file (patch 12). |

## Causes and fixes

### Every panel waited 100 ms before it moved

`IslandWindow::follow_layer` moves the island to the overlay layer when a
modal panel opens, sets `moving`, and holds the morph until the compositor
shows the surface on the new layer. QML clears `moving` in
`onFrameSwapped` (`crates/mochi-core/qml/island/IslandWindow.qml` on
`main`). The port called `window.on_next_frame(|_, _| {})`, an empty
callback, so `moving` was only cleared by the `STALLED` timer, 100 ms later.
Every open of the control center, launcher, clipboard picker and settings
waited those 100 ms.

The callback now clears `moving` and notifies, as `onFrameSwapped` did. The
`STALLED` timer stays as the fallback. That was also the toggle lag. Each
press at 0.15 s waited 100 ms out of 150, so the island drew 3–4 frames
per press. It now draws 9–10.

### Icon lookups asked the file system for every candidate path

`mochi_ui_kit::icons` walks the theme chain (the user's theme, its
`Inherits`, hicolor) through every size folder of every theme root. It
called `is_file` on each candidate. An icon name that no theme has, which
is common for app ids, cost about 9–10 ms of `statx` calls on the main
thread. The first launcher open spent 87–91 ms drawing its first frame,
and the first notifications page spent 82–103 ms.

Each theme folder is now listed once into a set of name hashes
(`Listing`). A lookup checks the set, then confirms with `is_file`, so a
hash collision cannot return a missing file. `icons::warm()` runs on the
background executor right after the shell starts. It takes 11–36 ms and
reads the themes and the loose folders such as `/usr/share/pixmaps`. A
lookup made before it finishes reads the folder it needs. The first
launcher frame now draws in 6–10 ms.

QML had `Preloader.qml`, which compiled the heavy views a few seconds after
startup. The GPUI views build in under 0.1 ms, so building them ahead of
time was not needed. Reading the icon folders is the part of a first open
that was worth doing in advance.

### Each window compiled the shaders again

`gpui_renderer_wgpu` built the bind group layouts and the nine render
pipelines for every window. The shell opens six windows on two monitors,
an island, an edge reserve and a desktop per monitor. `WgpuContext` now
keeps one set per surface format and alpha mode (patch 13), so each later
window's renderer starts in about 2.5 ms. On a `release` build, the first
island frame moved from about 190 ms to about 135 ms after mochi-ui
started.

### The first renderer also loaded the Vulkan drivers

Creating the first wgpu context took about 90 ms, most of it loading and
relocating the NVIDIA Vulkan libraries. `gpui_platform_linux::prewarm_gpu()`
(patch 14) does that on a thread right after `gpu_drivers::limit`, while
the main thread sets up the platform, fonts and theme. The context now
takes about 55 ms on the main thread. The first island frame moved from
about 135 ms to about 115 ms on a `release` build. The thread exits once
it has listed the adapters, so the thread count does not change.

### The 4 asset errors

The user's media player reports an `mpris:artUrl` of `file://` for a cover
that is gone. `media` passed it to `img()`, which logged `Failed to load
asset: Io(NotFound)` for every view that showed it: the expanded and
compact island on each monitor. With a fake player whose cover is a
missing file, a run logged 17 of them. `art::cover()` now drops a local
path that is not a file, so the note placeholder shows, as it did when
the image failed. `https` covers still load. gpui's `read_local_image`
now names the path in its error (patch 12), so the next missing image says
which file it was.

## Measurements

### Method

- Headless Sway 1.12 through `tools/ui/session.sh PERF-OPEN`, two outputs at
  1280x720, NVIDIA GTX 1060 on Vulkan.
- mochid from `target/release`. mochi-ui from `cargo build --profile
  release-ui`, run through `--ui`. "Before" is `0aed94b`, which has the
  timing but none of the fixes. "After" is `7f94c89`.
- A private `dbus-daemon` with a config that has no `servicedir`, so the
  notifications module runs and nothing is activated, plus a fake MPRIS
  player whose cover is a missing `file://` path.
- Data from `tools/ui/perfdata.sh PERF-OPEN`: 750 screenshots of about
  0.5 MB, 35 recordings, 50 notifications with 256 px images, and 200
  clipboard entries, every tenth an image.
- The user's module list (`MODULES=`).
- Each run starts mochid and makes two rounds of opens 1.5 s apart: the
  control center, the notifications, captures and clipboard pages, the
  clipboard picker, the launcher and settings, then 10 control center
  toggles 0.15 s apart. Three runs per build, before and after taking
  turns.
- `MOCHI_UI_PERF=1` logs, for every daemon `present`, when the first frame
  came after the message arrived, then for every frame until the island is
  still: the draw time (`Window::draw`), the present time (the renderer),
  and the gap between frames. All numbers are on `HEADLESS-2`, where panels
  open.

### Opens: first frame after the message, in ms (three runs)

| View | Before, 1st open | After, 1st open | Before, 2nd open | After, 2nd open |
| --- | --- | --- | --- | --- |
| Control center | 105.8 105.7 106.0 | 4.4 4.4 5.0 | 104.6 105.9 105.4 | 3.5 4.3 4.2 |
| Notifications page | 205.5 185.0 184.1 | 12.7 12.5 12.4 | 110.1 112.1 112.4 | 12.6 11.0 11.4 |
| Captures page | 110.1 109.6 110.0 | 7.5 7.9 8.6 | 109.1 108.5 108.2 | 9.6 8.1 7.1 |
| Clipboard picker | 113.0 114.0 113.9 | 12.4 11.3 11.3 | 109.0 109.8 108.6 | 10.0 7.7 7.8 |
| Launcher | 189.6 192.0 192.9 | 8.7 9.7 8.9 | 106.7 107.2 107.1 | 5.5 5.1 7.6 |
| Settings | 110.9 112.5 112.5 | 11.0 10.3 10.5 | 107.6 110.2 108.5 | 6.7 7.1 7.5 |

Slowest first-frame draw on the first open:

| View | Before | After |
| --- | --- | --- |
| Notifications page | 82.5–103.7 ms | 11.7–12.0 ms |
| Launcher | 87.6–90.8 ms | 8.0–9.4 ms |

### Control center toggles

Ten presses 0.15 s apart, two rounds, three runs (30 opens per build):

| | Before | After |
| --- | --- | --- |
| First frame after the press | 104.6–120.2 ms | 3.6–19.1 ms |
| Frames drawn before the next press | 3–4 | 9–10 |
| Slowest draw | 3.9 ms | 5.6 ms |

### Startup

Milliseconds after mochi-ui's `main` starts:

| | Before | After |
| --- | --- | --- |
| First island frame | 188.1 204.0 192.0 | 138.2 129.9 131.4 |
| First desktop frame | 243.2 262.0 245.6 | 166.3 156.2 159.1 |

Steps on the main thread, the same in both builds: platform 15–17 ms,
theme and fonts 10 ms (`fc-match` runs synchronously), registry, outputs
and shell start under 1 ms. The background icon read takes 16–36 ms and
overlaps the wait for the first frame.

### Daemon messages

The UI parses lines off the main thread. The 147–194 KB `state` messages
for emoji and settings parse in 1.3–4 ms. Handling any message on the main
thread takes 0–0.4 ms. Nothing here needed a fix.

### Memory and threads

`memcycle.sh PERF-OPEN 1` with the same data and modules:

| | Before | After |
| --- | --- | --- |
| Idle PSS | 96.7 MB | 85.8 MB |
| After one round of 7 views | 117.9 MB | 103.5 MB |
| Threads | 18 | 18 |

One sample each. The threads are 2 more than MEM-merge's 16 in both builds,
because this setup runs a session bus and more modules.

### Screenshots

`memcycle.sh` with `SHOTS=1` for the control center, the notifications,
captures and clipboard pages, settings, the launcher and the clipboard
picker, in `/tmp/mg-shots/PERF-OPEN/{before,after}`. `magick compare
-fuzz 2%` finds 0 changed pixels in the captures, notifications and
settings shots. The launcher has 1 changed pixel. The control center
differs in the clock and the player's position (580 px). The clipboard
picker and page differ only in "2 min ago" against "4 min ago".

## Checks

- `cargo clippy --no-deps -p mochi-ui -p mochi-ui-kit -p mochi-view-media
  --all-targets -- -D warnings`: clean. Without `--no-deps`, clippy stops
  on `large_enum_variant` in `mochi-protocol`, which this unit does not
  change.
- `cargo clippy -p gpui -p gpui_renderer_wgpu -p gpui_platform_linux --lib
  -- -D warnings`: clean.
- `cargo test -p mochi-ui -p mochi-ui-kit -p mochi-view-media`: 193 passed,
  0 failed, 7 ignored. New tests cover the p95 in `perf.rs` and covers with a
  missing file against `https` covers. The icon theme test builds its
  themes with the new listings.
- `cargo fmt --check` reports nothing in the files this unit changed. The
  vendor hunks follow `rustfmt --edition 2024`.

## Files outside this unit's paths

- `modules/media/ui/src/art.rs` and `bubble.rs`: the missing-cover fix.
  The asset errors came from there.
- `tools/ui/memcycle.sh` (new steps, `MOCHI_UI_PERF`, `SESSION_BUS`) and
  the new `tools/ui/perfdata.sh`.
- This report.

## Still open

- **Image uploads during the open.** The first frames of the notifications
  page, captures page, clipboard and launcher upload their images to the
  atlas in the renderer's `before_frame`. A probe measured 45 uploads,
  11 MB in 27 ms, for the notifications page (256 px images). The captures
  page uploaded four 1920x1080 screenshots, 33 MB in 53–67 ms. The launcher
  uploaded 13.6 MB in 21–25 ms. Before this unit, the 100 ms wait hid
  the first of these frames, because the island was not moving yet. Now the
  island moves at once, and that frame shows as a 35–48 ms gap in the
  open. The open still ends about 95 ms sooner. Smaller images fix this:
  thumbnails at the size the list shows. That is PERF-LISTS's
  `thumbnail.rs`. A reused staging buffer in `flush_uploads` could cut
  the copy time too.
- `fc-match` runs on the main thread at startup (10 ms).
- The first Vulkan context still costs about 55 ms on the main thread.
- Each window has its own atlas, so the same icon is uploaded once per
  window.
