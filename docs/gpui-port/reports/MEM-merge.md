# MEM-merge: the four memory units on mochi-gpui

MEM-BINARY, MEM-RENDER, MEM-THREADS and MEM-RETAIN are merged into
`mochi-gpui`, in that order. The Nix package builds and passes its tests.
On headless Sway with the GTX 1060, the packaged mochi-ui with only the idle
module uses 98 MB of PSS instead of 176 MB, and 16 threads instead of 24.
After five rounds of opening and closing seven panels, it ends at 128 MB
instead of 194 MB. After the first round it stays almost flat. The lock face
still draws through the built mochi-lock on lavapipe. Screenshots match the
old package, and idle CPU is still about 0.

Package: `/nix/store/cqscfwzshkmwifm1nkhl73w78hj1jrz7-mochi-0.4.8`, built
from `1c12bf4`. The commits after it change only `tools/ui` and this report,
and neither is in the package.

Start: `7bba341`. Commits:

| Commit | Effect |
| --- | --- |
| 4a2721d | Merge gpui/MEM-BINARY (298b449). No conflicts. |
| 2007bcf | Merge gpui/MEM-RENDER (c2ba9c7). No conflicts. Root `Cargo.toml` has both the `release-ui` profile and the `gpui_renderer_wgpu` patch. Its `opt-level = 3` override for `gpui_renderer_wgpu` now applies to the vendored copy. |
| 5214704 | Merge gpui/MEM-THREADS (11cb48a). `vendor/PATCHES.md` conflicted, because both units added a patch numbered 9. I kept both. The renderer patch stays 9, and the background thread cap is now 10. |
| 17017d0 | Merge gpui/MEM-RETAIN (4962f10). `crates/mochi-ui/src/lib.rs` conflicted: `mod gpu_drivers` against `mod heap`, and `process::limit()` against `heap::tune()` at the top of `run_with`. I kept all of them, in the order `use_qt_text_blending`, `process::limit`, `heap::tune`, then `gpu_drivers::limit` after argument parsing. The `run_with` doc comment now names all four. |
| 1c12bf4 | Integration fix. The plugins' hosts (`ui_host.rs` `PATCHED`, `packaging/nix/build-ui.nix`) patch in `vendor/gpui_renderer_wgpu` too. MEM-RENDER removed the crates.io `gpui_renderer_wgpu` from `Cargo.lock`, and `lib.buildUi` builds offline from a copy of that lock, so a host built through it would have needed a crate that isn't vendored. Hosts now also try Vulkan before GL. The `ui_host` test checks the new entry. |
| 2a07e46 | `tools/ui/memcycle.sh` takes `BIN=<dir>` and runs `mochid`, `mochi` and `mochi-ui` from there with the package's environment: `PATH=/run/current-system/sw/bin`, and no `LD_LIBRARY_PATH` or `MOCHI_FONTS` from the dev shell. I needed this to measure the package. |

## Checks

- `nix develop -c cargo build --workspace`: passes. The only warnings are the
  4 known `AsyncFd::new` deprecations.
- `cargo clippy --no-deps -p mochi-ui -p mochi-ui-kit -p mochi-ui-capture -p
  mochi-plugins` plus all 34 `mochi-view-*` crates, `--all-targets -- -D
  warnings -A deprecated`: clean. I touched the sources first, so all 38
  crates were checked again.
- `cargo test` on the same crates plus `mochid` and `mochi-core`, with a
  scratch `XDG_RUNTIME_DIR` and dead session and system bus addresses: 927
  passed, 0 failed, 13 ignored.
- `nix build .#mochi`: passes. The check phase ran 165 test binaries: 1530
  passed, 0 failed, 20 ignored. `bin/mochi-ui` is 31 MB (`.text` 20.2 MB),
  with packed relative relocations (`DT_RELR`), the package RUNPATH, and no
  tokio in it. The old one was 71 MB and contained tokio.
- `git log 7bba341..HEAD` has no Co-Authored-By or AI lines.

## How it was measured

- **Before**: `/nix/store/ssh2vvh28rffmgkk7h84i3sanhbc8xyp-mochi-0.4.8`, the
  Gate-final package at `7bba341`'s code. **After**: the package above. Both
  ran in the same `tools/ui` session `mm`, back to back. The session is
  headless Sway with HEADLESS-1 at 1600x900 and HEADLESS-2 at 1280x720.
  mochi-ui chose the GTX 1060 through Vulkan in both.
- mochid ran from the package's `bin/` through `tools/ui/memcycle.sh` with
  `BIN=`, from `env -i` with the session's variables. Both D-Bus addresses
  were dead. Before each run I read the whole `mochi-ui` file once, so its
  code starts fully cached, as MEM-BINARY did.
- **Idle**: `MODULES=idle KEEP=1 memcycle.sh mm 0`. Then, 15 s after start,
  I read `Rss`, `Pss`, `Pss_Anon` and `Pss_File` from
  `/proc/PID/smaps_rollup`, thread names from `/proc/PID/task/*/comm`, and
  `/proc/PID/smaps` summed per mapping. CPU is `utime + stime` ticks over
  10 s from `/proc/PID/stat`. I stopped mochid by its PID.
- **Cycles**: `memcycle.sh mm 5` with every builtin module. Each round opens
  and closes the control center, settings, launcher, emoji picker, clipboard
  picker, weather page and performance page. It measures 3 s after each
  close, and once more 10 s after the last round. For the after package I
  also ran 12 rounds.
- PSS splits shared pages among every process that maps them. The user's own
  session and the NVIDIA libraries are shared, so Pss_File moves by a few MB
  between runs. Pss_Anon, RSS and the list of mapped libraries don't depend
  on the other processes.

## Before and after

### Idle module only

| | Before | After |
| --- | ---: | ---: |
| PSS | 176.0 MB | 97.6 MB |
| Pss_Anon | 83.2 MB | 28.8 MB |
| Pss_File | 92.8 MB | 68.8 MB |
| RSS | 239.1 MB | 129.6 MB |
| threads | 24 (12 `Worker-N`) | 16 (4 `Worker-N`) |
| CPU ticks in 10 s | 4 | 1 |
| adapters the renderer lists | 3, with a `Gl` one and "EGL says it can present..." | 1, NVIDIA Vulkan |

Thread names after: `Worker-` x4, `mochi-ui` x3, `blocking-` x2, `[vkrt]`,
`[vkps]`, `[vkcf]`, `Timer`, `smol-`, `mochi-daemon`, `async-io`. With a
live session bus, the old package added 12 `tokio-rt-worker` threads, the 40
threads seen on Hyprland. The new `mochi-ui` has no tokio code, because the
package builds it in a cargo run of its own (MEM-BINARY). So those threads
can't start. I didn't run a live bus here.

The log of the new package says:

```
Vulkan drivers for this GPU only: VK_LOADER_DRIVERS_SELECT=nvidia_icd*
EGL from NVIDIA only: __EGL_VENDOR_LIBRARY_FILENAMES=/run/opengl-driver/share/glvnd/egl_vendor.d/10_nvidia.json
Found 1 GPU adapter(s):
Selected GPU adapter: "NVIDIA GeForce GTX 1060 6GB" (Vulkan)
```

Largest mappings at idle (PSS / RSS, MB):

| Mapping | Before | After |
| --- | --- | --- |
| `[anon]` | 47.1 / 47.1 | 2.5 / 2.5 |
| `mochi-ui` binary | 31.5 / 31.5 | 22.0 / 22.0 |
| `[heap]` | 20.6 / 20.6 | 17.6 / 17.6 |
| `/dev/nvidiactl` | 17.0 / 17.0 | 16.1 / 16.1 |
| libnvidia-gpucomp | 15.1 / 33.6 | 6.7 / 21.8 |
| libnvidia-rtcore | 10.7 / 10.7 | 10.7 / 10.7 |
| libLLVM.so.21.1 | 7.4 / 26.0 | not mapped |
| libnvidia-glvkspirv | 6.7 / 8.1 | 1.5 / 2.9 |
| libnvidia-eglcore | 5.5 / 13.3 | 5.4 / 13.1 |
| libnvidia-glcore | 4.3 / 7.2 | 4.3 / 7.2 |
| `Inter.ttc` (mapped now, page cache) | in `[anon]` | 5.8 / 5.8 |
| libgallium (Mesa) | 2.2 / 4.6 | not mapped |
| libvulkan_lvp | 1.7 / 3.0 | not mapped |
| libvulkan_asahi | 1.4 / 2.2 | not mapped |
| libEGL_mesa | mapped | not mapped |

`grep -E 'LLVM|gallium|EGL_mesa|vulkan_lvp|vulkan_radeon' /proc/PID/maps`
finds nothing in the after process. NVIDIA's eglcore and glcore stay mapped,
because NVIDIA's Vulkan driver uses them for Wayland surfaces (MEM-RENDER).

### Panels opened and closed, every module

PSS / Pss_Anon in MB:

| Point | Before | After, 5 rounds | After, 12 rounds |
| --- | --- | --- | --- |
| idle | 159.3 / 78.2 | 106.9 / 37.1 | 108.8 / 38.0 |
| after round 1 | 191.8 / 105.1 | 125.0 / 51.2 | 123.9 / 50.0 |
| after round 2 | 194.2 / 107.5 | 125.6 / 51.7 | 124.7 / 50.8 |
| after round 3 | 194.5 / 107.7 | 127.9 / 53.9 | 125.6 / 51.6 |
| after round 5 | 194.5 / 107.7 | 128.2 / 54.3 | 126.6 / 51.7 |
| after round 9 | | | 128.2 / 53.4 |
| after round 12 | | | 128.5 / 53.7 |
| rest, 10 s later | 194.5 / 107.7 | 128.2 / 54.3 | 128.5 / 53.7 |

Anonymous memory kept after the rounds: before +29.5 MB, after +17.2 MB (5
rounds) and +15.7 MB (12 rounds). Threads didn't change in any row: 24
before, 16 after. Most of what the after package keeps comes in the first
round, from caches that fill on first use (MEM-RETAIN lists them). After
that, the 12-round run grows by about 0.25 MB a round over rounds 2 to 12,
and by 0.1 MB a round over the last four. It is not a step per panel.

This session has no wallpaper, covers or notifications with pictures, so the
85 to 199 MB growth seen on Hyprland doesn't show here in either package.
MEM-RETAIN measured that case with a 4K picture in the clipboard: +97 MB
kept before, +14 MB after.

Largest mappings at rest after the rounds (PSS, MB): before `[anon]` 58.5,
binary 36.1, `[heap]` 34.7, libLLVM 7.4. After `[heap]` 32.8, binary 22.6,
`/dev/nvidiactl` 17.9, `[anon]` 12.2, and no LLVM.

### Lock face

Throwaway session `mml` with modules idle, osd, lock, widgets, weather,
battery and media. Running `mochi ipc lock lock` through the package started
`bin/mochi-lock`, which started `bin/mochi-ui --lock-face`. The renderer log
shows `Found 1 GPU adapter(s)`, `Selected GPU adapter: "llvmpipe (LLVM
21.1.8, 256 bits)" (Vulkan)` and `mochid 0.4.8 said hello`. `mochi ipc lock
status` said `locked`. `/tmp/mg-shots/MEM-merge/lock-1.png` and `lock-2.png`
show the stacked clock, the weather card, the media card with its filled
symbol, and the password field on both outputs. The face used 0 CPU ticks in
15 s.

| | Before (MEM-BINARY's run of the same old package) | After |
| --- | ---: | ---: |
| RSS | 270.8 MB | 207.5 MB |
| Pss_Anon | 89.7 MB | 57.6 MB |
| threads | 70 | 37 |

After, PSS was 171.0 MB. I didn't measure the old package's lock face again
here. Its numbers come from MEM-BINARY's run.

## Visual check

- The first round of the cycle run had `SHOTS=1` for both packages:
  `/tmp/mg-shots/MEM-merge/before/` and `after/`. `magick compare -metric AE`
  finds 0 differing pixels for settings, launcher, emoji, clipboard and
  weather. The control center differs in 334 pixels, all in the clock's
  minutes (`diff-control-center.png`). The performance page differs in 2731
  pixels, its live graphs.
- Tour on the after package (`mochi ipc tour start all`, 54 `next`):
  `/tmp/mg-shots/MEM-merge/tour/t00.png` to `t54.png`, and contact sheets
  `sheet-a.png`, `sheet-b.png` and `sheet-c.png`. Every step drew. These
  include the island chips, the control center, launcher, prefixes, clock
  panel, clipboard, mixer, emoji, weather, drop, power, network, bluetooth,
  performance, notifications with replies, the OSDs, now playing, the music
  bubble, widgets, to-do, screenshot, recording, the share picker, colors,
  the settings pages, update, and the lock, auth and timer steps. The
  mochi-ui PID was the same after the tour, so it never restarted. After the
  tour: PSS 141.0 MB, Pss_Anon 65.5 MB, 16 threads.
- The settings panel's bottom-left corner piece from Gate-final item 2 still
  shows, in both packages. It is old and the same in both.

## Idle CPU

With every module and only the pill showing, `mochi profile 5` reported
0 fps on all four surfaces (island and desktop on both outputs). UI CPU was
0.16 to 0.28 % and UI memory 136 MB. That memory figure includes shared
pages, so it isn't PSS. mochi-ui used 2 ticks in 10 s.

## Against the goal

The goal was 110 to 130 MB of PSS on the user's Hyprland, flat when panels
open and close. On headless Sway, idle went from 159-176 MB to 98-109 MB. A
session with every module, after five or twelve rounds of panels, is at
128 MB. Hyprland measured about 30 to 40 MB higher than headless before the
merge. That gap comes from real outputs, the wallpaper, portal connections
and a live bus, and none of these units touched it. So Hyprland should land
around 130 to 160 MB at idle. I can't check that here: the rules keep me off
the real session. The NVIDIA driver alone (`/dev/nvidiactl`, rtcore,
gpucomp, eglcore, glcore, glvkspirv) is about 45 MB of the after process's
PSS, and none of these units can lower it.

## Left

1. **Measure on Hyprland** with the package above: `mochi profile`, then
   `smaps_rollup` of mochi-ui at idle and after opening the control center
   and settings a few times. Check whether 128 MB holds once a wallpaper and
   covers are drawn.
2. **Bubble slots and desktop widgets** still decode into GPUI's app-wide
   asset cache (MEM-RETAIN's "What is left"). A music bubble's cover stays
   decoded after the bubble goes.
3. **Slow growth over rounds**: about 0.1 to 0.25 MB a round after round 2
   in the 12-round run. It could be bounded caches still filling or a small
   leak. 50 or more rounds under heaptrack would tell which.
4. **Plugins' hosts** build with `--release`, not `release-ui`, so they don't
   get the smaller binary (MEM-BINARY item 3). They do get the renderer patch
   now (1c12bf4), plus the thread, heap and driver settings in `mochi_ui::run`.
5. **Untested here**: AMD, Intel, hybrid laptops and VMs for the driver
   choice (unit tests only), `release.yml`, `install.sh` and the `mochi-git`
   PKGBUILD with `release-ui`.
6. `heap.rs`'s module comment still says "GPUI's twelve workers" for the
   problem it fixed. With MEM-THREADS there are 4. The reasoning holds either
   way.

## Cleanup

The worktrees `/home/davidutz/personal/mochi-gpui-wt/MEM-{BINARY,RENDER,THREADS,RETAIN}`
are removed, with their `target/` directories. The branches
`gpui/MEM-*` remain. I stopped sessions `mm` and `mml` with `session.sh NAME
down`, and stopped every mochid, mochi-lock and lock face I started by PID.
