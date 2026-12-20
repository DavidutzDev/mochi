# PERF-LISTS: pictures in the long views

Branch `gpui/PERF-LISTS`, from `mochi-gpui` at 399c7ec. Issue 2 of the
user's report: opening notifications, captures or the clipboard history is
laggy with many items.

## Result

The lag came from pictures, not from the number of rows. Every row with a
picture drew it with `img(path)`, which decodes the file at full size and
uploads all of it to the GPU on the frame it first shows. The captures page
has 40 rows, each a 1920x1080 screenshot: 40 decodes of 8 MB each, and
about 330 MB of texture uploads in the first frames. The notifications page,
the clipboard picker and page, the capture card and the notification popups
did the same with their pictures. MEM-RETAIN drops each view's images when
it closes, so this happened on every opening, not only the first.

The views now draw pictures through a new kit helper, `thumbnail`. It reads
and decodes the file on the background executor and shrinks it there to
the pixels its box needs. The result goes into one app-wide cache of at
most 24 MB that outlives the views, so a view that opens again draws its
pictures at once. QML did the same with `sourceSize` and
`asynchronous: true`.

Release build (`release-ui`), headless Sway, GTX 1060 on Vulkan, with every
module the user runs. The worst frame is the longest draw plus present on
the main thread in the 4 s around one opening:

| View | Before, worst frame | After, worst frame | Before, frames over 16.7 ms | After |
| --- | ---: | ---: | ---: | ---: |
| Captures page, first opening | 272 ms | 12 ms | 4 | 0 |
| Captures page, again | 233 ms | 7 ms | 4 | 0 |
| Notifications page, first | 198 ms | 31 ms | 5 | 1 |
| Notifications page, again | 185 ms | 8 ms | 5 | 0 |
| Clipboard page, first | 78 ms | 12 ms | 4 | 0 |
| Clipboard page, again | 74 ms | 9 ms | 4 | 0 |
| Clipboard picker, first | 81 ms | 4 ms | 3 | 0 |
| Clipboard picker, again | 78 ms | 5 ms | 3 | 0 |
| Launcher, first | 100 ms | 21 ms | 2 | 2 |
| Launcher, again | 20 ms | 4 ms | 1 | 0 |
| Notification popup with a screenshot | 18-21 ms | 1 ms | 2 | 0 |
| Island notification history | 21-36 ms | 2-11 ms | 2 | 0 |
| Capture card after a screenshot | 27 ms, then 22 ms | 2 ms, then 1 ms | 2 | 0 |
| Emoji picker (already virtualized), control center | 4-21 ms | 3-12 ms | 0-1 | 0 |

Main-thread time spent drawing during each opening went down by the same
measure: captures 875 to 281 ms, notifications 656 to 235 ms, clipboard
picker 356 to 142 ms. The p95 frame during the morph stayed between 2 and
7 ms in both builds.

Screenshots of every view match the old build except inside the pictures,
where the CPU shrinks them instead of the GPU sampling a large texture:
captures 663 pixels differ, clipboard picker 1014 (all on the edges of the
picture in the side pane), clipboard page 76, popup 47, island history 49,
notifications page 21, launcher 18, emoji 0.

## Commits

| Commit | Effect |
| --- | --- |
| e481f26 | `mochi_ui_kit::thumbnail`: `img(thumbnail(path, w, h))` decodes off the main thread at the box's pixel size, with `.contain()` and `.version(n)`. An LRU cache of 24 MB or 1024 pictures, app-wide; evicted pictures leave the GPU atlas too (`drop_image`). A file that fails is read again after 2 s, so one still being written shows up. |
| c69cf84 | The captures page and the capture card draw thumbnails. The page checks which files exist once per payload instead of 40 `stat` calls per frame. |
| ab2c24b | The clipboard picker's and page's rows draw 40 pixel thumbnails; the side pane draws the selected picture at the size the pane has. |
| 6ca50bb | Notification pictures and icons (page, island history, card, popup, compact) decode at twice their size, as `AppIcon.qml`'s `sourceSize` did. |
| 92f4042 | Launcher and tray icons go through the same cache, so they are there at once when the view opens again. |
| ce8cde9 | The launcher looks up its results' icon files on the background executor. On the first opening, the icon theme lookups (many `stat` calls per name) ran inside one frame: 91-100 ms before, 21-38 ms after. |
| 9c8053a | GPUI's "Failed to load asset" line names the missing file (vendor patch 11). |
| ad142ab | Thumbnails apply the EXIF orientation, as GPUI's own loader does. |

## How it was measured

- **Builds.** `cargo build --profile release-ui -p mochi-ui`, the profile
  the package uses, and `--release` for `mochid` and `mochi`. Before is
  399c7ec, after is ce8cde9 (ad142ab only adds the orientation step on the
  background thread). Both with the timing patch below.
- **Session.** `tools/ui/session.sh PERF-LISTS`: HEADLESS-1 1600x900,
  HEADLESS-2 1280x720. mochi-ui picks the GTX 1060 (Vulkan). mochid runs
  as `tools/ui/memcycle.sh` runs it (empty environment plus the session's,
  dead system bus) with the user's module list: idle osd workspaces media
  audio notifications launcher control-center power lock auth capture share
  clipboard tray network bluetooth battery brightness privacy nightlight
  drop performance widgets notes emoji colors settings tour updater clock
  weather timer. The session bus is a private `dbus-daemon` with a config
  that has no service folders, so the notifications module can start and
  `busctl` can send notifications.
- **Data, generated in the session.** 760 screenshots of 1920x1080 PNG
  (ffmpeg `testsrc2`, about 210 KB each, 156 MB), 35 recordings of 2 s at
  1920x1080, so the page shows 39 screenshots and 1 recording. A saved
  notification history of 50 notes: 20 with 512x512 pictures, 22 with a
  1920x1080 screenshot as `image-path`, 8 with only an app icon; it is put
  back before each run. 210 clipboard copies through `wl-copy`, every fifth a
  1920x1080 PNG, so the picker and page list 50 entries with 10 pictures.
- **Steps.** For each view: open it, wait 2.5 s, screenshot HEADLESS-2,
  close, wait 1.5 s. Twice per fresh mochi-ui, first opening and again.
- **Timing patch** (`PERF-LISTS-timing.patch` next to this report, not
  committed, because it touches GPUI, the island and the kit's daemon
  client, which other units own). With `MOCHI_PERF_LOG=<file>`, mochi-ui
  writes one line per window draw (`Window::draw`, layout and paint) and per
  present (`platform_window.draw`, the GPU submit and the atlas uploads),
  per daemon message applied on the main thread (apply plus dispatch), and
  per island view build or payload, each with a wall-clock stamp.
- **perf.** `perf record -e cpu-clock` on the mochi-ui main thread
  (`perf_event_paranoid` is 2, so user space only; no ptrace for strace).
  Opening the captures page on a fresh mochi-ui, 4 s at 4 kHz: before,
  2122 samples, 80 % of them in `memmove`, copying the full-size pixels
  toward the GPU, and nothing else above 1.1 %. After, 1037 samples,
  `memmove` 7.5 %, the rest spread over `malloc`, element ids, taffy
  layout and style refinement, each under 4 %.

## Things looked at and left as they are

- **Virtualization.** The daemon caps these lists: 40 captures
  (`history::SHOWN`), 50 notifications (`history = 50`), 50 clipboard
  results plus pins (`max_results`). With pictures off the main thread, a
  frame with every row of the captures page costs 3-6 ms at p95 during the
  morph, against 2 ms for the control center's home. Moving these lists to
  `uniform_list` would lose `scroll_area`'s wheel gliding and fades, and the
  clipboard lists have headings that make rows uneven. The emoji grid
  already uses `uniform_list`. Not worth the behavior risk at these sizes.
- **Payload parsing.** Applying a daemon message on the main thread took at
  most 0.2 ms in every step, so the views keep parsing their payload whole.
- **Notifications page, first opening, 31 ms.** One frame, once per
  process. It isn't the pictures (they decode off the thread now) and perf
  shows no `statx` in user space. Likely the first shaping of its rich text
  and the first app icon lookups in the kit's `icons::path`, which runs on
  the main thread for every view that names an icon. That file belongs to
  the kit (PERF-OPEN).
- **Daemon thumbnails.** The capture module only writes thumbnails of
  recordings (`~/.cache/mochi/thumbnails`); the page already uses them. A
  screenshot is decoded once per process, then comes from the cache. No
  protocol change was needed.

## Memory

`perf-lists-mem.sh`: open and close captures, notifications, the clipboard
page, the clipboard picker and the launcher, three times; Pss_Anon after
each round.

| | idle | round 1 | round 2 | round 3 |
| --- | ---: | ---: | ---: | ---: |
| Before | 39.0 MB | 50.4 | 55.6 | 50.3 |
| After | 38.2 MB | 56.8 | 57.2 | 57.9 |
| After, 8 rounds | 39.0 MB | 60.7 | 61.4 (r2), 61.6 (r4) | 61.8 (r8) |

The thumbnails stay after a view closes, by design, so the views open
without decoding again. That costs about 5 to 10 MB here and can't pass the
cache's 24 MB budget. Over 8 rounds anon grows by 0.1 MB a round and slows
down. Before, the full-size pictures were freed on close (MEM-RETAIN) but
decoded again, 8 MB each, on every opening.

## The 4 "Failed to load asset: Io(NotFound)" lines

GPUI logged the error without the file. Commit 9c8053a puts the path into
the `io::Error` of `read_local_image`, so the line now reads
`Failed to load asset: Io(Custom { kind: NotFound, error:
"/path/to/file.png: No such file or directory (os error 2)" })`.

None of the four showed up in the scratch session with the user's module
list, so they come from something in the user's own config or state, which
this unit can't read. Views that call `img(path)` on a file at start, before
any panel opens: the media art and bubble (`modules/media/ui/src/art.rs`
takes an MPRIS `file://` art URL as is; a player that left a cover in `/tmp`
and deleted it gives exactly this error, once per island, and the user has
two monitors), and kit symbols that resolve to an icon file. The views in
this unit no longer log it: a missing picture in a notification, a capture
or a clipboard entry shows its fallback and logs at debug level, with the
path. The next run on the user's machine will name the files.

## Checks

- `cargo clippy --no-deps -p mochi-ui-kit -p mochi-view-capture
  -p mochi-view-clipboard -p mochi-view-notifications -p mochi-view-launcher
  -p mochi-view-tray -p mochi-view-emoji --all-targets -- -D warnings`: clean.
- `cargo test` on the same crates, with a scratch `XDG_RUNTIME_DIR` and dead
  bus addresses: all pass, including 5 new thumbnail tests (fit sizes, a PNG
  decoded small and in BGRA, a missing file named in the error, LRU order).
- Every view was looked at in the screenshots
  (`/tmp/mg-shots/PERF-LISTS/before3-*.png` and `after3-*.png`, diffs in
  `diff3-*.png`; the capture card in `before-capture-card.png` and
  `after2-capture-card.png`).

## Outside this unit's files

- `crates/mochi-ui-kit/src/lib.rs`: one line, `pub mod thumbnail;`, for the
  new kit file.
- `vendor/gpui/src/elements/img.rs` and `vendor/PATCHES.md` (patch 11), for
  the path in the error, which the task asked for.

## Left

1. Run the package on the user's Hyprland and read the 4 asset lines, now
   with their paths. If they are media covers, `art.rs` could check the file
   once per payload, or draw it through `thumbnail`, which logs at debug.
2. `icons::path` runs on the main thread in every view that names an icon,
   and its first lookup of a name stats many theme folders. The launcher now
   looks up off the thread; notifications, tray and the kit's `symbol` still
   don't. A cheaper fix in `icons.rs` (an index of each theme folder, read
   once) would help them all. That is kit work (PERF-OPEN).
3. The cache budget (24 MB) is a guess. The measured steady state uses much
   less. `thumbnail::BUDGET` can go down if memory matters more.
4. Animated GIF or WebP pictures in notifications now show their first
   frame. GPUI animated them; QML's `Image` didn't either.

## Cleanup

Session `PERF-LISTS` (its Sway, the private bus and every mochid I started,
by PID) is stopped. Scratch files are in `/tmp/mg-PERF-LISTS` and
`/tmp/mg-shots/PERF-LISTS`.
