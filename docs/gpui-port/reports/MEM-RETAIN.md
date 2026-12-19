# MEM-RETAIN: memory kept after panels close

Branch `gpui/MEM-RETAIN`, from `mochi-gpui` at 7bba341.

## Result

Before this change, every panel that showed a picture kept it in memory for
the life of the process. A clipboard history with one 4K screenshot added
97 MB of anonymous memory on the first open of the clipboard picker, and it
never went back. Without pictures, four rounds of panels kept 29 MB.

After it, mochi-ui's anonymous memory settles 12 to 19 MB above idle after
the first round and stays there: 10 rounds of seven panels move it between
88 and 96 MB, with no upward trend.

| Commit | Effect |
| --- | --- |
| 19a60e2 | `tools/ui/memcycle.sh` measures mochi-ui at idle and after each panel closes, over N rounds. |
| 58b1b3c | Each island view decodes its images into a `RetainAllImageCache` of its own. When the view closes, the images leave the heap and the GPU atlas. |
| 914041b | mochi-ui sets glibc's malloc thresholds and arena limit at start, and calls `malloc_trim(0)` 2 s after an island view closes. |

## How it was measured

`tools/ui/memcycle.sh NAME [CYCLES]` (new):

1. Starts the headless Sway of session NAME (`tools/ui/session.sh`:
   HEADLESS-1 1600x900, HEADLESS-2 1280x720). mochi-ui picks the NVIDIA card
   (Vulkan) there.
2. Starts the release `mochid --no-dev` with every builtin module, in an
   empty environment plus the session's variables. Both D-Bus addresses
   point at sockets that don't exist, so no module reaches the real system
   bus. It refuses to run when the session already has a mochid, and stops
   only the mochid PID it started.
3. Waits for `ui: connected`, runs `mochi ipc tour later` so the tour offer
   doesn't hold the island, and optionally puts a PNG into the clipboard
   with `wl-copy` (`CLIP_IMAGE`).
4. Records idle, then per round opens and closes, in this order: the control
   center, settings, launcher, emoji picker, clipboard picker, the weather
   page and the performance page (`mochi ipc control-center open
   weather/page` and `performance/page`). A panel stays open 2 s; the
   measurement is 3 s after the close.
5. Records `rest` 10 s after the last round, and writes the largest mappings
   by PSS (from `/proc/PID/smaps`, summed per file) to
   `/tmp/mg-NAME/memcycle-maps.txt`.

Each record is PSS, Pss_Anon, Pss_File from `/proc/PID/smaps_rollup`, and
the thread count. All runs used release builds (`cargo build --release -p
mochid -p mochi -p mochi-ui`). "Before" is mochi-ui built from 7bba341,
run through `UI=<path>` from a copy of the binary.

A note on Pss_File: the before binary was a copy under `/tmp`, which is
tmpfs, so its 35 MB of mapped text counts as Pss_Shmem there, not
Pss_File. That is why the before rows show about 30 MB less file memory
and the after rows about 30 MB more. Total PSS is comparable; anon is the
number that shows retention.

## Numbers

### Clipboard with a 4K screenshot, 5 rounds

`CLIP_IMAGE=/tmp/mg-mret/big.png tools/ui/memcycle.sh mret 5`. The image is
3840x2160 (3.6 MB PNG, 33 MB decoded). Values in kB.

| Step | Before PSS | Before anon | After PSS | After anon |
| --- | ---: | ---: | ---: | ---: |
| idle | 142331 | 76492 | 143197 | 77184 |
| 1-control-center | 147751 | 79288 | 147077 | 79064 |
| 1-settings | 158740 | 88808 | 151915 | 82412 |
| 1-launcher | 187695 | 105268 | 157377 | 86444 |
| 1-emoji | 178571 | 105568 | 160947 | 88352 |
| 1-clipboard | 246715 | 173712 | 162739 | 89120 |
| 1-weather | 246704 | 173744 | 162827 | 89208 |
| 1-performance | 258168 | 173760 | 162865 | 89572 |
| 2-performance | 247140 | 173816 | 165400 | 91428 |
| 3-performance | 247219 | 173876 | 165611 | 92228 |
| 4-performance | 247138 | 173876 | 164968 | 91036 |
| 5-performance | 246557 | 173876 | 165298 | 91312 |
| rest | 247120 | 173876 | 165295 | 91312 |

Kept after the rounds (rest minus idle): before +97.4 MB anon, after
+14.1 MB. 24 threads in every row of both runs.

Largest mappings at `rest`, kB:

| Mapping | Before | After |
| --- | ---: | ---: |
| `[anon]` | 93212 | 35548 |
| `[heap]` | 66156 | 41256 |
| mochi-ui binary | 35636 | 35244 |
| `/dev/nvidiactl` | 16852 | 17876 |
| libLLVM.so.21.1 | 5708 | 5708 |
| libnvidia-rtcore | 5634 | 5634 |
| libnvidia-gpucomp | 5097 | 5097 |
| libnvidia-eglcore | 3989 | 3989 |
| libnvidia-glcore | 3582 | 3582 |
| libgallium (mesa) | 2002 | 2002 |
| libvulkan_lvp | 1255 | 1255 |

The libraries are the same in both: this change doesn't load or unload any.

### No picture in the clipboard

| Run | idle PSS / anon | end PSS / anon | anon kept |
| --- | --- | --- | ---: |
| Before, 4 rounds | 138604 / 77484 | 177250 / 106880 | +29.4 MB |
| After, 4 rounds | 141547 / 77156 | 177900 / 93020 | +15.9 MB |
| After, 10 rounds | 152073 / 76228 | 179686 / 94980 | +18.8 MB |

Anon after each round of the 10-round run, kB: 90704, 94152, 88304, 94176,
95668, 95792, 94244, 94384, 94900, 94980. It moves within an 8 MB band and
doesn't climb.

In the after runs Pss_File rises from about 64-75 MB at idle to about 84 MB:
icon, font and library pages that the panels touch for the first time.
They are page cache that the kernel can drop, not heap.

### Steps along the way (4K picture, anon at the end)

| Variant | anon after the rounds |
| --- | ---: |
| Before | 173876 |
| Per-view image cache only | grew about 33 MB per round: 78.9 to 216 MB over 6 rounds |
| Cache + `GLIBC_TUNABLES` mmap and trim thresholds | 110092 |
| Cache + thresholds + `arena_max=2` | 90680 |
| Final, without the trim after close | 101968 |
| Final | 91312 |

## What was kept, and why

heaptrack (`nix shell nixpkgs#heaptrack`, `heaptrack --record-only`
through a `UI=` wrapper; under heaptrack mochi-ui falls back to lavapipe)
and the mapping snapshots showed two causes.

1. **GPUI's app-wide asset cache.** A view that draws `img(path)` with no
   image cache around it decodes the image at full size into
   `App`'s asset cache, which never evicts. Launcher icons, the clipboard
   picker's pictures, weather and settings images all stayed decoded for the
   life of the process, and their sprites stayed in the atlas.
   Fix: the island wraps each loaded view in `image_cache(...)` with a
   `RetainAllImageCache` owned by that view's slot. When the slot drops, the
   cache's release calls `drop_image`, which also frees the atlas tiles.
   The wrapper replaces the plain `div().flex_none()` with the same style,
   so the layout doesn't change.

2. **glibc keeping freed memory.** With the cache fixed, freed images still
   stayed in the process, and each round grew by one decoded 4K picture:
   - glibc raises its mmap threshold to the largest block freed, up to
     32 MiB. After the first 33 MB picture was freed, the next decode went
     into an arena instead of its own mapping.
   - GPUI's 12 workers, the renderer's and the driver's threads each get an
     arena (up to 8 per core). Each decode landed in whichever worker's
     arena, and `malloc_trim` can't shrink the top of non-main arenas
     enough to hand those pages back.
   - An arena only shrinks when twice the (raised) threshold is free at its
     top.

   Fix in `crates/mochi-ui/src/heap.rs`: `mallopt(M_MMAP_THRESHOLD, 4 MiB)`,
   `mallopt(M_TRIM_THRESHOLD, 8 MiB)` and `mallopt(M_ARENA_MAX, 2)`, set
   before any thread starts. Setting the thresholds turns off glibc's
   dynamic adjustment, so decoded images (over 4 MiB) always get their own
   mapping and go back to the system when freed. The island records when a
   view's slot drops, and the window then schedules `malloc_trim(0)` on a
   background thread 2 s later. A new close within those 2 s replaces the
   pending trim. On non-glibc targets both functions do nothing.

A heaptrack diff of the final build (idle against 2 rounds) shows only
small live leftovers, each under 1.3 MB: taffy nodes, scene primitive
buffers, glyph caches, jiff's time zone database, the icon theme cache and
font family loads. These are bounded caches that fill on first use. That
is the 12-19 MB first-round rise.

## Checks

- `cargo clippy --no-deps -p mochi-ui --all-targets -- -D warnings`: clean.
- `cargo test -p mochi-ui` (scratch `XDG_RUNTIME_DIR`, dead D-Bus
  addresses): 22 passed.
- Each commit builds (`cargo check -p mochi-ui` on 58b1b3c alone).
- Screenshots of every panel in the first round, before and after
  (`SHOTS=1`, `/tmp/mg-shots/MEM-RETAIN/before/` and `after/`), compared with
  ImageMagick `compare -metric AE`: clipboard 1.5, emoji 5.4, launcher 6.9,
  settings 9.4, weather 2.7 pixels differ (anti-aliasing). The control center
  (272) and the performance page (2303) show the clock and live graphs. The
  launcher's app icons and the clipboard's 4K thumbnail and preview draw.
- Lock face: `mochi ipc lock lock` in a throwaway session ran mochi-lock,
  which started `mochi-ui --lock-face`. With a cargo build, the face can't
  load libwayland because mochi-lock clears the environment and the binary's
  RUNPATH lacks it; the before binary fails the same way (U20 describes this;
  the Nix package sets it). Run as U20 did, through a wrapper that sets
  `LD_LIBRARY_PATH`, with a copy of the session's `lock.json`: both builds
  reached `renderer ready on HEADLESS-1/2` and drew their first frame after
  about 930 ms, on lavapipe. Their screenshots are identical (0 pixels
  differ, `/tmp/mg-shots/MEM-RETAIN/lock-before.png`, `lock-after.png`).
  Lock face PSS: before 188 MB, after 186 MB.

## Outside this unit's files

`crates/mochi-ui/src/lib.rs` gained two lines: `mod heap;` and
`heap::tune();` right after the text blending setup at the top of
`run_with`. The call has to run before any thread starts, and `run_with` is
where `mochi-ui`, `--lock-face` and the plugins' host all begin.

## What is left

- **Idle is 141-152 MB PSS on this machine**, above the 110-130 MB goal.
  This unit fixed what is kept after panels close; the idle baseline is
  someone else's work. The biggest parts at idle are the 35 MB binary, 17 MB
  of `/dev/nvidiactl`, about 25 MB of NVIDIA and LLVM libraries, and a 31 MB
  heap block from `fs::read` in `symbol::load_fonts`, which reads the
  bundled fonts into the heap instead of mapping them.
- Bubble slots (`crates/mochi-ui/src/bubbles.rs`, `ViewSlot`) and desktop
  widgets still use GPUI's app-wide asset cache. Media art in a music
  bubble stays decoded after the bubble goes. The same `image_cache`
  wrapper would fix it; I left it out because these views live long and
  nothing here measured them.
- The first round adds 12 to 19 MB of bounded caches (above). They could be
  smaller, but they don't grow.
- Incidents while measuring:
  - My first session was named `mr`, which a sibling unit also used. My
    run stopped its mochid. I reported it at the time, renamed mine to
    `mret`, and the script now refuses a session that already runs a mochid
    and stops only the PID it started.
  - The first two runs had the real system D-Bus address, and the network
    module registered a NetworkManager secret agent on the real system bus
    while they ran. Both runs ended within minutes, which removed the agent.
    The script now points `DBUS_SYSTEM_BUS_ADDRESS` at a dead socket.
  - Before I added `--record-only`, heaptrack opened `heaptrack_gui` windows
    in the user's real session. I closed the ones I started, by PID. One
    `heaptrack_gui` on `/run/user/1000` was not started by me and I left it
    running.
