# PERF-merge: PERF-OPEN and PERF-LISTS in mochi-gpui

`gpui/PERF-OPEN` (head c7e6876) and `gpui/PERF-LISTS` (head fee738c) are
merged into `mochi-gpui`, in that order (b47336f, 687dbae). The package
built from 687dbae is
`/nix/store/xh1mhmvdn1bih45c64nmbys19n9h5p9j-mochi-0.4.8`.

## Result

Release package on headless Sway with the GTX 1060 on Vulkan, the user's
module list, and a heavy user's data. Median of 3 runs:

| What | Before | After |
| --- | ---: | ---: |
| First island frame after mochi-ui starts | 169 ms | 115 ms |
| First desktop frame after mochi-ui starts | 218 ms | 136 ms |
| Control center, first open, first frame | 105 ms | 3.8 ms |
| Settings, first open, first frame | 115 ms | 12.3 ms |
| Launcher, first open, first frame | 211 ms | 3.6 ms |
| Launcher, first open, longest gap between frames | 49 ms | 31 ms |
| Notifications page, first open, first frame | 110 ms | 9.1 ms |
| Notifications page, first open, longest gap | 35 ms | 18 ms |
| Captures page, first open, first frame | 109 ms | 6.4 ms |
| Captures page, first open, longest gap | 84 ms | 17 ms |
| Clipboard picker, first open, first frame | 110 ms | 7.0 ms |
| Clipboard picker, first open, longest gap | 84 ms | 18 ms |
| Clipboard page, first open, first frame | 114 ms | 9.6 ms |
| Clipboard page, first open, longest gap | 80 ms | 18 ms |
| Every view, second open, first frame | 104–112 ms | 2.7–9.3 ms |
| Captures page, second open, longest gap | 103 ms | 18 ms |
| Clipboard page, second open, longest gap | 101 ms | 18 ms |
| 20 control center toggles in 2.3 s: opens that drew a frame | 8–10 of 10 | 10 of 10 |
| Same: frames per open | 1 | 6–7 |
| Same: first frame after the press | 105–109 ms | 5.5–14 ms median, 19 ms max |
| `Failed to load asset` lines per run | 0 | 0 |
| Idle PSS | 99.3 MB | 87.4 MB |
| PSS after 3 rounds of 11 views | 124.7 MB | 117.6 MB |
| Threads | 18 | 17 |
| Idle CPU, mochi-ui, 20 s | 5 ticks | 3 ticks |

A gap of 16.7 ms is one frame at 60 Hz, so 17–19 ms is a frame with no
stall. The p95 gap during every morph is 16.5–19 ms in both builds.

## Merge

- PERF-OPEN merged without conflicts.
- PERF-LISTS conflicted in `vendor/gpui/src/elements/img.rs` and
  `vendor/PATCHES.md`. Both branches put the image's path into
  `read_local_image`'s error, PERF-OPEN as patch 12 and PERF-LISTS as patch
  11. PERF-OPEN already used number 11 for the frame timing hook. The merge
  kept PERF-OPEN's code and number 12, and patch 12 notes that PERF-LISTS
  made the same change.
- Both branches changed `crates/mochi-ui-kit/src/lib.rs` (`pub mod perf`
  and `pub mod thumbnail`) and the launcher's icons. PERF-OPEN reads the
  icon theme folders once. PERF-LISTS looks up the launcher's icon files on
  the background executor and draws them through the thumbnail cache. The
  two apply together: the lookup off the main thread now checks the folder
  listings. No integration commit was needed.

## Checks

- `cargo build --workspace`: clean.
- `cargo clippy --no-deps -p mochi-ui -p mochi-ui-kit -p mochi-ui-capture`
  plus every `mochi-view-*` crate `--all-targets -- -D warnings`: clean.
  `cargo clippy --no-deps -p mochid --all-targets -- -D warnings -A
  deprecated`: clean. The only warnings are the `AsyncFd::new` deprecations
  in mochi-compositor, clipboard and nightlight.
- `cargo test` on the same crates plus `mochid` and `mochi-core`, with a
  scratch `XDG_RUNTIME_DIR` and dead D-Bus addresses: 87 suites, 893
  passed, 0 failed, 14 ignored.
- `nix build .#mochi`: `/nix/store/xh1mhmvdn1bih45c64nmbys19n9h5p9j-mochi-0.4.8`.
  `.mochid-wrapped` is byte for byte the old package's: the two units only
  changed the UI.

## How it was measured

- Session `PERF-merge` from `tools/ui/session.sh`: HEADLESS-1 1600x900,
  HEADLESS-2 1280x720. mochi-ui picks the GTX 1060 on Vulkan. Panels open
  on HEADLESS-2, and all frame numbers come from there.
- A private `dbus-daemon` with a config that has no `servicedir`, so the
  notifications module runs and nothing gets activated. Dead system bus.
- Modules: the user's list (idle osd workspaces media audio notifications
  launcher control-center power lock auth capture share clipboard tray
  network bluetooth battery brightness privacy nightlight drop performance
  widgets notes emoji colors settings tour updater clock weather timer).
- Data from `tools/ui/perfdata.sh PERF-merge`: 750 1920x1080 PNG screenshots
  (372 MB) and 35 recordings. 50 saved notifications: 16 with a 1920x1080
  screenshot as their picture, 34 with a 256 px picture. 200 clipboard
  copies, every tenth a 1920x1080 PNG, made after each mochid start because
  the clipboard history lives in memory. The notification history is put
  back before each run.
- Timing runs with `MOCHI_UI_PERF=1`. The old package has no timing, so
  "before" ran the old package's mochid with mochi-ui built at 0aed94b
  (`release-ui`). 0aed94b is the old package's UI plus the timing code and
  nothing else. "After" is the new package as it is. Before and after took
  turns, three runs each. Each run opens the control center, settings, the
  launcher, the notifications, captures and clipboard pages, and the
  clipboard picker, 2 s open and 2 s closed each. Then 20 presses of the
  control center toggle 0.1 s apart (they take 2.3 s because each `mochi
  ipc` call takes time). Then the same again for the second opens.
- Memory, idle CPU and screenshots come from the two packages as they are,
  through `memcycle.sh`'s `BIN=` mode with the same data. That was three
  rounds of 11 steps (the views above plus emoji, weather, performance and
  the 20 toggles). Then mochi-ui's CPU ticks over 20 s at rest.
- The scripts were scratch copies in `/tmp/mg-PERF-merge`
  (`PERF-merge-cycle.sh` is `memcycle.sh` plus the clipboard fill and the
  notification reset, and `PERF-merge-parse.py` reads the timing).
  Per-run numbers are in `/tmp/mg-PERF-merge/PERF-merge-timing.txt`.

### Memory per round (PSS, MB)

| | idle | round 1 | round 2 | round 3 | rest |
| --- | ---: | ---: | ---: | ---: | ---: |
| Before | 99.3 | 120.6 | 123.7 | 124.7 | 124.7 |
| After | 87.4 | 117.0 | 117.3 | 117.4 | 117.6 |

The thumbnail cache (at most 24 MB) stays after a view closes, by design.
Even so, PSS stays below the old package's after every round, and it is
flat after round 1. Anon at rest: 56.3 MB before, 53.0 MB after.

## Visual check

`SHOTS=1` in the first round for both packages:
`/tmp/mg-shots/PERF-merge/before/` and `after/`, with diffs as `diff-*.png`.
`magick compare -metric AE -fuzz 2%`:

- captures, emoji, settings and weather: 0 pixels.
- launcher 17, notifications 7, toggle 19: edges of the pictures, which
  are now shrunk on the CPU (as PERF-LISTS reported).
- control center 568 and performance 2408: the clock and live system
  numbers.
- clipboard picker and page, with random entries: the generated texts
  differ per run. In a second run with the same picture copied last
  (`clip-before/`, `clip-after/`), the picker differs in 352 pixels and the
  page in 163. That is "4 min ago" against "5 min ago" and the edges of the
  picture. The picture shows in the row and in the side pane in both.

## Lock face

The new package with modules idle, osd, lock, widgets, weather, battery,
media and clock. `mochi ipc lock lock` started `bin/mochi-lock`, which
started `bin/mochi-ui --lock-face`. It selected the GTX 1060 on Vulkan, and
`mochi ipc lock status` said `locked`. `/tmp/mg-shots/PERF-merge/lock-1.png`
and `lock-2.png` show the stacked clock, the weather card, the media card
and the password field. The face used 1 CPU tick in 15 s.

## Still open

- The launcher's first open still has one 13–18 ms present, a 29–34 ms gap.
  That is the first upload of its app icons to the atlas. Reopening has no
  slow frame.
- The items in PERF-OPEN's "Still open" list that thumbnails didn't cover
  remain: `fc-match` on the main thread at startup (10 ms), the first Vulkan
  context (about 55 ms on the main thread), one atlas per window.
- The 4 asset errors on the user's machine: PERF-OPEN reproduced them with
  a player whose cover is a missing `file://` path and fixed that. Neither
  build here logs any. If the user still sees one, the line now names the
  file.

## Cleanup

The worktrees `mochi-gpui-wt/PERF-OPEN`, `PERF-LISTS` and
`PERF-merge-before` and their target directories are removed. The branches
stay. Session `PERF-merge` is down: its Sway, the private bus, and every
mochid, mochi-lock and lock face I started were stopped by PID.
`/home/davidutz/personal/mochi-gpui/target` has the debug build of mochid.
