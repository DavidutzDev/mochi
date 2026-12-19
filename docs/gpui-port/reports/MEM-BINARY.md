# MEM-BINARY: mochi-ui's binary size and resident code

mochi-ui from the Nix package now runs in about 15 MB less PSS at idle
(133 MB to 118 MB on headless Sway, NVIDIA GTX 1060), with 12 fewer threads.
The binary is 31 MB instead of 71 MB, and 18 MB of it is resident instead of
32 MB. The tour's island morphs take 6% fewer instructions. Screenshots are
pixel-identical, and the lock face still draws through lavapipe.

Start: `7bba341`. Commits:

| Commit | Effect |
| --- | --- |
| 6027057 | Root `Cargo.toml` gets `[profile.release-ui]`: `inherits = "release"`, `lto = "fat"`, `codegen-units = 1`, `opt-level = "s"`, `panic = "abort"`, and `opt-level = 3` for gpui, gpui_renderer_wgpu, wgpu, wgpu-core, wgpu-hal, taffy and mochi-ui-kit. `[profile.release]` is unchanged. |
| e017a3f | `packaging/nix/package.nix`: `postBuild` runs a second cargo command, `cargo rustc --profile release-ui -p mochi-ui --bin mochi-ui -- -C link-arg=-Wl,-z,pack-relative-relocs`, and `postInstall` installs that binary over the release one. |
| 609db9a | `release.yml`, `install.sh` (from source) and the `mochi-git` PKGBUILD build mochi-ui a second time with `--profile release-ui` and ship that binary. |

## What took the space

The package's mochi-ui (`/nix/store/ssh2vvh2...-mochi-0.4.8`, built from the
same code as `7bba341`):

| Section | Size |
| --- | --- |
| `.text` | 38.7 MB |
| `.eh_frame` + `.eh_frame_hdr` + `.gcc_except_table` (unwinding) | 6.7 MB |
| `.rodata` | 2.7 MB |
| `.rela.dyn` (88,055 `R_X86_64_RELATIVE` relocations) | 2.1 MB |
| `.data.rel.ro` (made private and dirty by those relocations) | 1.6 MB |
| `.symtab` + `.strtab` (not loaded; Nix strips with `-S` only) | 18.6 MB |

At idle, 31 MB of the 38.7 MB `.text` was resident. Idle code isn't the
reason. With the file in the page cache, the kernel's fault-around maps 64 KB
around every page fault. Startup and the first frames run code from every
part of the binary, so most 64 KB windows get touched.

I grouped `.text` by crate with `nm -S --size-sort -C` and the first path
segment of each symbol (`cargo bloat` does the same). The largest groups were
`core` 7.5 MB (generic code instantiated from `core`, mostly
`drop_in_place` and closures), gpui 3.4, `alloc` 2.3, zbus 2.2,
mochi_ui_kit 2.0, naga 1.3, serde_json 1.2, hashbrown 1.0, zvariant 0.8 and
wgpu_core 0.7. The monomorphized generics are what fat LTO with one codegen
unit and `opt-level = "s"` removes: `core` went from 7.5 MB to 1.6 MB and
`alloc` from 2.3 MB to 0.6 MB.

The package also had **tokio** in mochi-ui: 916 `tokio::runtime` symbols,
with `zbus::connection::builder::start_internal_executor` on a tokio runtime.
The package builds the workspace in one cargo run, so the `tokio` feature that
mochid's zbus asks for applies to mochi-ui's zbus too. With a live session bus,
that mochi-ui ran 38 threads, 12 of them `tokio-rt-worker`, as the user
reported. A mochi-ui built in its own cargo run has no tokio.

## Variants measured

Each one is `cargo build --profile <name> -p mochi-ui`, with the profile
given through `--config`. "Resident" is the RSS of all of the binary's own
mappings at idle, measured from a fully cached file (see "How I measured").
"Instructions" are user-space instructions over 30 tour steps, from
`perf stat`, two runs each. The runs agreed within 1%.

| Profile | `.text` | Resident | Instructions | Build time, `-j3` |
| --- | --- | --- | --- | --- |
| `release` (opt 3, 16 CGUs, no LTO) | 38.7 MB | 37.2 MB | 11.5 G | 4m13s |
| `lto = "thin"` | 40.6 MB | not run | not run | 8m08s |
| fat LTO, 1 CGU, opt 3 | 31.1 MB | 28.9 MB | 10.4 G | 12m33s |
| same, `panic = "abort"` | 27.6 MB | 26.6 MB | 10.1 G | 9m13s |
| fat LTO, 1 CGU, opt "s" | 19.8 MB | 22.7 MB | 12.1 G | 7m33s |
| same, `panic = "abort"` | 18.1 MB | 21.1 MB | 11.6 G | 6m09s |
| **chosen**: opt "s", abort, hot crates at opt 3 | 20.4 MB | 23.0 MB | 10.85 G | 6m41s |
| chosen, plus packed relative relocations | 20.4 MB | 21.3 MB | not run | 3m13s relink |

The build times overlap with other agents' builds on the same machine, so
read them as rough. Thin LTO with 16 codegen units makes the binary bigger.

I chose opt "s" with the hot crates at 3. It is 1.9 MB bigger than all-"s",
and its instructions are 6% under `release` instead of level with it. A
`perf record` of the tour put 32% of mochi-ui's own samples in gpui, 11% in
wgpu, 4% in `core`, 2.2% in taffy, about 3% in wgpu-hal and wgpu-core, and
1.5% in mochi-ui-kit. Those crates keep opt 3.

Two choices change what mochi-ui does:

- **`panic = "abort"`.** It saves 2.3 MB resident and 3% of the
  instructions. Nothing in mochi-ui or gpui calls `catch_unwind` outside
  tests, and mochi-ui has no tokio runtime that would catch a panicking task.
  Panics on the main thread already end the process. A panic on a gpui
  `Worker-N` thread used to kill only that thread, leaving the UI running
  with whatever was waiting on that task stuck. Now it ends mochi-ui, and
  mochid restarts it with the same views open (Gate-final checked that
  restart). The panic message is still logged. Only that failure case
  changes. If the user doesn't want it, delete the one `panic` line in the
  profile; that costs 2.3 MB.
- **Packed relative relocations** (`-z pack-relative-relocs`, DT_RELR).
  `.rela.dyn` shrinks from 1.18 MB to 5 KB plus a 14 KB `.relr.dyn`. The
  binary then needs glibc 2.36 or newer (`GLIBC_ABI_DT_RELR`). Only the Nix
  package uses them. The release archive is built on Ubuntu 22.04
  (glibc 2.35) for systems that old, so it doesn't.

## Package: before and after

Before is `/nix/store/ssh2vvh28rffmgkk7h84i3sanhbc8xyp-mochi-0.4.8` (the
Gate-final build). After is
`/nix/store/2mfwlzwji6237a0wdw6rmrlvdkpkrhib-mochi-0.4.8`, built from
e017a3f's tree. The final `nix build .#mochi` at 609db9a only differs in
`Cargo.toml` comments.

| | Before | After |
| --- | --- | --- |
| `bin/mochi-ui` file | 70.8 MB | 31.1 MB |
| `.text` | 38.7 MB | 20.2 MB |
| unwinding sections | 6.7 MB | 1.6 MB |
| relocations | 2.1 MB RELA | 19 KB RELA + RELR |
| tokio in the binary | yes (916 runtime symbols) | no |
| RUNPATH | wayland, vulkan-loader, libglvnd, xkbcommon, fontconfig, freetype | the same |

### Idle, `--modules idle`, a private bus with no services

Three runs each, alternating old and new:

| | Before | After |
| --- | --- | --- |
| PSS | 131.0 / 133.2 / 134.4 MB | 117.0 / 118.1 / 119.1 MB |
| Pss_Anon | 66.9 / 67.8 / 67.9 MB | 65.7 / 65.9 / 66.7 MB |
| Pss_File | 64.1 / 65.3 / 66.5 MB | 51.2 / 52.2 / 52.3 MB |
| RSS of the binary's mappings | 31.8 to 32.4 MB | 17.8 to 18.8 MB |
| its anonymous part (relocated `.data.rel.ro`) | 1.6 MB | 0.9 MB |
| threads | 38 (12 `Worker`, 12 `tokio-rt-worker`, 4 `mochi-ui`, ...) | 26 (12 `Worker`, 4 `mochi-ui`, ...) |

With the bus dead instead, zbus never starts its executor. Both versions then
have 24 threads, and PSS is 139.8 to 145.3 MB before and 125.2 to 131.8 MB
after (3 runs each).

These are headless numbers, lower than the user's 207 to 214 MB on Hyprland.
That is expected: no real outputs, no portal, and an NVIDIA driver serving
two small headless outputs. The 14 to 15 MB drop is all in the binary's own
mappings and the thread stacks, so it should be about the same on Hyprland.

### Tour: 30 steps of `mochi ipc tour`, all modules

Three runs each. PSS is measured 3 s after `tour stop`.

| | Before | After |
| --- | --- | --- |
| task clock | 3305 / 3309 / 3330 ms | 3195 / 3069 / 3082 ms |
| user instructions | 11.58 / 11.63 / 11.72 G | 10.96 / 10.94 / 11.00 G |
| user cycles | 12.19 / 12.09 / 12.23 G | 11.83 / 11.15 / 11.07 G |
| PSS after the tour | 157.1 / 157.2 / 157.1 MB | 146.5 / 142.3 / 144.1 MB |
| Pss_Anon after the tour | 86.8 to 87.1 MB | 86.4 to 88.6 MB |

Anonymous memory after the tour is the same in both. The growth the user saw
after opening panels is heap and GPU memory, not code, and it is the subject
of other units.

### Lock face (`mochi ipc lock lock`, separate session `mbl`)

Modules idle, lock, widgets, weather, media. Measured 8 s after locking, the
new package twice and the old one once:

| | Before | After |
| --- | --- | --- |
| RSS | 270.8 MB | 257.1 / 256.6 MB |
| Pss_Anon | 89.7 MB | 89.3 / 88.8 MB |
| RSS of the binary | 31.2 MB | 17.4 / 17.5 MB |
| threads | 70 | 70 |

The new lock face's `renderer.log` lists lavapipe for Vulkan and GL, tests
"llvmpipe (LLVM 21.1.8, 256 bits) (Vulkan)", selects it, and logs `mochid
0.4.8 said hello`. `mochi ipc lock status` said `locked`.
`/tmp/mg-shots/MEM-BINARY/lock-1.png` shows the stacked clock, the weather
card, the media card with filled symbols, and the password field. The
70 threads are lavapipe's (llvmpipe) rasterizer threads in both versions.

### Visual check

`/tmp/mg-shots/MEM-BINARY/{idle,tour8,tour20}-{pkgold,pkgnew}.png` are
HEADLESS-1 at idle, at tour step 8 and at tour step 20 (emoji panel).
`magick compare -metric AE` reports 0 differing pixels for all three pairs.

## How I measured

- Session `mb` from `tools/ui/session.sh` (headless Sway, two outputs).
  mochid from the old package's store path ran with `--no-dev --ui <mochi-ui
  under test>` in a cleared environment, like Gate-final's `run-built.sh`.
  mochi-ui picked the GTX 1060 through Vulkan every time. The scripts are in
  this session's scratch directory, not in the repository.
- Each mochi-ui under test was copied to
  `target/memtest/<variant>/mochi-ui` (btrfs, not tmpfs). Cargo builds got
  the package's RUNPATH with `patchelf --set-rpath`. Two reasons for the
  copies. First, other agents' sessions ran the old store binary, which split
  its file pages' PSS among several processes. Second, a file page counts
  only when it is mapped, and fault-around maps only pages already in the
  page cache, so resident code depends on what the cache holds. One run of
  the old binary showed only 7 MB of `.text` resident after memory pressure
  had evicted it. Before every run I read the whole file (`cat > /dev/null`),
  so each binary starts fully cached. That gives the most resident code
  possible, and it is the same for every variant.
- Memory: `Rss`, `Pss`, `Pss_Anon` and `Pss_File` from
  `/proc/PID/smaps_rollup` 15 s after start. Per-library numbers came from
  summing `/proc/PID/smaps` by path, and the binary's numbers from summing
  its mappings' `Rss` and `Anonymous`. Thread counts and names came from
  `/proc/PID/task/*/comm`.
- The thread comparison needs a live session bus. I ran `dbus-daemon
  --config-file=/tmp/mg-mb/bus.conf` with no `<servicedir>`, so no services
  can start, and passed its address only to the mochid under test.
- CPU: `perf stat -e task-clock,instructions:u,cycles:u -p <mochi-ui>`
  over `mochi ipc tour start all` and then 30 `tour next` 1.2 s apart.
  Each step morphs the island to the next view.
- Size: `size -A`, `readelf -S`, `readelf -r`, and `nm -S -C` grouped by
  crate.

## Build time and checks

- `nix build .#mochi` at e017a3f took 886 s on a machine shared with other
  agents' builds. From the log: the `release` cargo run took 5m43s, the
  `release-ui` run 5m45s, and the check phase's build 2m30s plus the tests.
  So the package build takes about 6 minutes longer, for the second build of
  gpui and its dependencies and the single-threaded fat LTO. mochid, mochi
  and mochi-lock come from the unchanged `release` run, with the same
  features as before. Moving mochi-ui out of that run would change mochid's
  features (F3's "feature unification"), so I left the run alone.
- Check phase: 165 test binaries, 1525 passed, 0 failed. The check still
  uses `release`, because `cargo test --profile release-ui` would run fat
  LTO for every test binary.
- `cargo clippy --no-deps -p mochi-ui --all-targets -- -D warnings`: clean.
  `cargo test -p mochi-ui`: 22 passed. No Rust source changed.
- The final `nix build .#mochi` at 609db9a passed in 786 s:
  `/nix/store/2w9jcsrvj8wmr0s24027l23345r4gbbi-mochi-0.4.8`. Its `bin/mochi-ui`
  is byte-identical to the one measured above. 165 test binaries, 1525 passed,
  0 failed.

## Left, and ideas for other units

1. **The GL probe.** gpui_renderer_wgpu 0.3.0 (crates.io, not vendored)
   turns on wgpu's `gles` feature on Linux and enumerates
   `Backends::all()`. That is why mochi-ui maps libnvidia-eglcore and glcore
   (13 + 7 MB RSS), libEGL_mesa and libgallium. It probably also explains
   libLLVM, which is 25 MB RSS. The feature can't be dropped without
   vendoring that crate, and dropping it would remove the GL fallback for
   machines without Vulkan. A better fix is to enumerate Vulkan first and
   create a GL instance only when no Vulkan adapter works. That is renderer
   code, outside this unit's files.
2. **Image codecs.** gpui turns on every image format: exr, tiff, dds, hdr,
   pnm, qoi, tga, ff, bmp, ico, gif, webp, jpeg and png. exr, tiff,
   image_webp and zune_jpeg together are about 0.8 MB of `.text`. That code
   never runs at idle, so dropping the formats would barely change resident
   memory. It would also change which images `img()` can decode, so I left
   it.
3. **Plugin hosts** (`lib.buildUi` in `packaging/nix/build-ui.nix` and
   `mochi plugins install` in `crates/mochi-plugins/src/ui_host.rs`) still
   build with `--release` in their own workspace. They already get no
   tokio, because they are separate cargo runs, but they don't use the
   smaller profile. Their generated `Cargo.toml` could copy
   `[profile.release-ui]`. ui_host.rs is backend code.
4. **Arch `mochi` PKGBUILD** builds the 0.4.8 tag, which has no
   `release-ui` profile. When `record.sh` moves it to the next release, add
   the same two lines as in `mochi-git`. `install.sh` checks for the profile
   before using it, so it still builds 0.4.8.
5. **Untested**: `release.yml`, `install.sh` and the `mochi-git` PKGBUILD.
   They only add `cargo build --profile release-ui --locked -p mochi-ui` and
   take that binary.
6. **mochid** is 56 MB with a 2 MB `.rela.dyn` too. The same packed
   relocations would save about 2 MB in the daemon. It keeps its symbols for
   `mochi profile`. Fat LTO on it would slow every build, including the
   tests.
7. **PGO or BOLT** would put hot code together and reduce resident `.text`
   much further than size alone does: about 18 MB of the 20 MB is resident
   at idle. That needs a profiling run in the package build.
