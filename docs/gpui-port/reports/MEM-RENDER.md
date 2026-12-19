# MEM-RENDER: renderer backends and drivers

The shell's mochi-ui now loads only NVIDIA's own driver libraries on the GTX
1060. libLLVM, libgallium, Mesa's EGL, lavapipe and the unused Mesa Vulkan
drivers are no longer mapped. With only the idle module, mochi-ui's RSS
dropped from 202 to 159 MB and its PSS from 137 to 124 MB in a headless Sway
session. The lock face still draws through mochi-lock on lavapipe. It also
got lighter, because it no longer opens EGL next to Vulkan: 70 threads became
45, and RSS dropped from 292 to 234 MB.

Start: `7bba341` (mochi-gpui). Branch `gpui/MEM-RENDER`.

| Commit | Effect |
| --- | --- |
| 7b8e933 | `gpui_renderer_wgpu` 0.3.0 is copied unchanged into `vendor/` and patched in from the root `Cargo.toml`, like the other gpui crates. |
| 278978c | The renderer creates a Vulkan-only wgpu instance and creates a GL-only one only when no Vulkan adapter can draw to the window (`vendor/PATCHES.md`, patch 9). |
| 805b03e | `mochi-ui` sets `VK_LOADER_DRIVERS_SELECT` to the Vulkan drivers of the GPUs the kernel drives. When every GPU is NVIDIA's, it also sets `__EGL_VENDOR_LIBRARY_FILENAMES` to NVIDIA's EGL vendor file (`crates/mochi-ui/src/gpu_drivers.rs`). |

## Why the libraries loaded

Three separate mechanisms loaded them, and each needed its own fix.

1. **wgpu's GL backend.** gpui's `WgpuContext::instance` asks for
   `Backends::VULKAN | Backends::GL`. The GL backend opens EGL when the
   instance is created, before any adapter is chosen. This is where "EGL says
   it can present to the window but not natively" and the `backend=Gl`
   adapter in the log came from. The bare example didn't show it, probably
   because libEGL wasn't on its library path. The package puts libglvnd in
   mochi-ui's RUNPATH (F3).
2. **The Vulkan loader.** It opens every ICD it has a manifest for when the
   instance is created. NixOS lists 14. `libvulkan_lvp.so` and
   `libvulkan_radeon.so` link libLLVM (184 MB on disk). lavapipe and asahi
   stayed mapped after enumeration.
3. **NVIDIA's Vulkan driver presents to Wayland through EGL.** With only
   change 2, `LD_DEBUG=files` showed `libEGL.so.1 dynamically loaded by
   libGLX_nvidia.so.0` (the NVIDIA Vulkan ICD). libglvnd then loads every
   vendor in `/run/opengl-driver/share/glvnd/egl_vendor.d`, and Mesa's
   `libEGL_mesa` needs `libgallium`, which needs `libLLVM`. This is why
   `VK_LOADER_DRIVERS_SELECT=nvidia_icd.json` alone didn't unmap libLLVM.

## What changed

### Renderer (vendor/gpui_renderer_wgpu)

- `WgpuContext::instance_with_backends(display, backends)`. `instance()`
  calls it with both backends, as before.
- `create_context` in `wgpu_renderer.rs` tries `Backends::VULKAN` first,
  then `Backends::GL`, each with its own instance and surface. It logs `No
  Backends(VULKAN) adapter can draw to this window: ...` before falling back.
  `WgpuRenderer::new` uses it for the first window, and `recover` uses it
  after a lost device (still rejecting software adapters there). Later
  windows reuse the first window's instance, as before.
- Upstream's adapter selection already stops at the first adapter that passes
  the surface test. Adapter sorting, the compositor GPU hint and
  `GPUI_DEVICE_ID` are unchanged.

### Driver choice (crates/mochi-ui)

`gpu_drivers::limit(lock_face)` runs in `run_with` right after the arguments
are parsed, before any thread exists. That is the same place and the same
safety argument as `use_qt_text_blending`. It does nothing when:

- this is `--lock-face` (mochi-lock passes `VK_DRIVER_FILES` with lavapipe);
- `VK_DRIVER_FILES`, `VK_ICD_FILENAMES`, `VK_LOADER_DRIVERS_SELECT` or
  `VK_LOADER_DRIVERS_DISABLE` is already set, so a user's choice stands, and
  `VK_LOADER_DRIVERS_SELECT='*'` turns this off;
- any DRM device in `/sys/class/drm` (`cardN`, `renderDN`) has a kernel
  driver not in its table, such as `virtio_gpu`, `vmwgfx` or `qxl` in a VM.
  The loader then opens every driver, lavapipe included, as before;
- there is no GPU at all, or only `simpledrm`.

Otherwise it maps kernel drivers to manifest globs: `nvidia` to `nvidia_icd*`,
`amdgpu` to `radeon_icd*,amd_icd*`, `i915` to `intel_icd*,intel_hasvk_icd*`,
and also `xe`, `nouveau`, `msm`, `v3d`, `panfrost`/`panthor`, `asahi` and
`powervr`. A hybrid laptop gets both GPUs' drivers. When every GPU is
`nvidia` and neither `__EGL_VENDOR_LIBRARY_FILENAMES` nor
`__EGL_VENDOR_LIBRARY_DIRS` is set, it also names the first `*nvidia*.json`
in libglvnd's vendor directories (`/run/opengl-driver/share/...`,
`/etc/glvnd/...`, `/usr/share/glvnd/...`). The log says what was set:

```
Vulkan drivers for this GPU only: VK_LOADER_DRIVERS_SELECT=nvidia_icd*
EGL from NVIDIA only: __EGL_VENDOR_LIBRARY_FILENAMES=/run/opengl-driver/share/glvnd/egl_vendor.d/10_nvidia.json
```

If the chosen drivers can't draw, for example because the kernel driver is
loaded but its ICD isn't installed, the renderer falls back to GL as above.
The variables are inherited by the few programs mochi-ui runs itself (`curl`
for covers, `fc-match`). Neither uses Vulkan or EGL. mochid launches apps,
not mochi-ui.

### Packaging, mochi-lock

Neither needed a change. `MOCHI_LAVAPIPE_ICD` (package.nix) still names
lavapipe for the lock module, and mochi-lock still sets `VK_DRIVER_FILES` from
it. With lavapipe missing, the face falls back to GL on llvmpipe as the W0-H
spike describes: the Vulkan-only attempt finds only the NVIDIA adapter, which
can't present on `wl_shm`, and then the GL instance is tried.

## How it was measured

- Release builds from this worktree: `cargo build --release -p mochi-ui -p
  mochid -p mochi -p mochi-lock` inside `nix develop`, once at `7bba341`
  (copied to `target/mem-base/`) and once with the changes
  (`target/mem-after/`). `patchelf --add-rpath` gave both copies of
  `mochi-ui` and `mochi-lock` the package's RUNPATH (wayland, vulkan-loader,
  libglvnd, libxkbcommon, fontconfig, freetype). The package adds that
  RUNPATH too, and without libglvnd the GL probe wouldn't happen at all.
- The binaries ran from disk, not tmpfs, so their pages count as file pages
  and not as shmem.
- Each build ran in tools/ui session `mr` (headless Sway, two outputs, on the
  GTX 1060 with driver 580.196.07). The script is in this session's scratchpad
  (`run.sh`), modeled on Gate's `run-built.sh`. It uses `env -i`, the
  package's fonts and `MOCHI_LAVAPIPE_ICD`, dead session and system buses,
  and `mochid --no-dev --modules idle`. It waits 25 s, then reads
  `/proc/PID/smaps_rollup` (Rss, Pss, Pss_Anon, Pss_File, USS as
  Private_Clean + Private_Dirty), counts `/proc/PID/task`, and adds up
  `/proc/PID/smaps` per mapped file.
- PSS splits shared pages among every process that maps them. Other mochi-ui
  processes and the user's session ran at the same time, so PSS for the
  NVIDIA libraries moved between runs. RSS and USS don't depend on the other
  processes, so they are listed too.
- The headless session isn't the user's Hyprland, so absolute numbers are
  lower than the 207 MB measured there. The differences are what carry over.

### Shell, idle module only

Two rounds, alternating base and after:

| Build | RSS | PSS | Pss_Anon | Pss_File | USS | Threads |
| --- | --- | --- | --- | --- | --- | --- |
| base, round 1 | 205.0 | 139.9 | 67.0 | 72.8 | 128.3 | 24 |
| after, round 1 | 159.0 | 123.9 | 58.8 | 65.0 | 116.3 | 24 |
| base, round 2 | 202.2 | 137.0 | 66.1 | 70.8 | 125.4 | 24 |
| after, round 2 | 159.1 | 124.0 | 58.8 | 65.2 | 116.4 | 24 |

All values are in MB. Anon memory also fell, by 8 MB: LLVM, gallium and
Mesa's EGL allocate when they initialize.

Driver libraries mapped (RSS in MB, base, then after):

| Library | base | after |
| --- | --- | --- |
| libLLVM.so.21.1 | 25.2 | gone |
| libgallium-26.3.2.so | 4.5 | gone |
| libvulkan_lvp.so | 2.9 | gone |
| libvulkan_asahi.so | 2.2 | gone |
| libEGL_mesa.so.0 | 0.3 | gone |
| libnvidia-gpucomp | 21.3 | 21.3 |
| libnvidia-eglcore | 12.9 | 12.8 |
| libnvidia-rtcore | 10.4 | 10.4 |
| libnvidia-glcore | 7.0 | 7.0 |
| /dev/nvidiactl | 13.8 | 13.8 |

`grep -E 'LLVM|gallium|EGL_mesa|vulkan_lvp' /proc/PID/maps` finds nothing in
the after build. The log lists one adapter instead of three, with no `Gl`
entry and no EGL line.

`libnvidia-eglcore` and `libnvidia-glcore` stay. NVIDIA's Vulkan ICD is
`libGLX_nvidia.so.0`, which needs glcore and loads `libEGL_nvidia` (with
eglcore) for its Wayland surfaces. Nothing in Mochi can turn that off.

### Shell, all default modules, before and after the whole tour

`mochi ipc tour start all`, 54 `next`, `tour stop`, then 10 s:

| Build | RSS start | PSS start | RSS after tour | PSS after tour | Pss_Anon after tour |
| --- | --- | --- | --- | --- | --- |
| base | 215.7 | 141.4 | 256.7 | 180.9 | 108.8 |
| after | 168.3 | 133.1 | 211.4 | 174.2 | 101.1 |

The growth after panels open (about 40 MB of anon memory here) is the same
in both builds. This unit doesn't touch it.

### Lock face through mochi-lock

These ran in fresh sessions `mrlb` and `mrla` with modules idle, osd, lock,
widgets and clock, using `mochi ipc lock lock` and then 12 s of waiting. The
measured process is the `mochi-ui --lock-face` child of mochi-lock.

| Build | RSS | PSS | Pss_Anon | USS | Threads |
| --- | --- | --- | --- | --- | --- |
| base | 292.5 | 233.6 | 107.1 | 204.4 | 70 |
| after | 233.6 | 194.9 | 85.5 | 161.6 | 45 |

The base face listed two adapters (lavapipe Vulkan and llvmpipe GL) and
mapped Mesa 26.3.2's libgallium and EGL next to the package's Mesa 26.3.0
lavapipe. The after face lists one, `llvmpipe (LLVM 21.1.8, 256 bits)
(Vulkan)`, and maps only lavapipe and libLLVM. `mochi ipc lock status` said
`locked`, and the renderer log has `mochid 0.4.8 said hello`.

## Visual check

- `/tmp/mg-shots/MEM-RENDER/idle-base.png` and `idle-after.png`: `magick
  compare -metric AE` gives 0 differing pixels.
- `/tmp/mg-shots/MEM-RENDER/lock-base.png`, `lock-after.png` (and `-2` for
  HEADLESS-2), side by side in `lock-base-vs-lock-after.png`: the only
  difference is the clock's minute (20:22 against 20:23).
- `/tmp/mg-shots/MEM-RENDER/after-tour20.png`: tour step 21/55 (night light), drawn
  by the after build.

## Fallback checks

- `VK_DRIVER_FILES=/nonexistent.json` with
  `__EGL_VENDOR_LIBRARY_FILENAMES` set to Mesa's vendor file: the log shows
  `No Backends(VULKAN) adapter can draw to this window`, then `Selected GPU
  adapter: "llvmpipe ..." (Gl)`, and the pill draws
  (`idle-gl-fallback-crop.png`).
- `VK_DRIVER_FILES=/nonexistent.json` alone: GL finds only NVIDIA's GL
  adapter, which fails "no compatible surface formats" on headless Sway, and
  the island doesn't open. The base build fails in the same way under the
  same setting. NVIDIA's GL can't present on headless Sway in either build,
  so this is not a regression.

## Checks

- `cargo clippy --no-deps -p mochi-ui --all-targets -- -D warnings`: clean.
- `cargo clippy --no-deps -p gpui_renderer_wgpu --lib -- -D warnings`:
  clean. `--all-targets` fails on the unchanged crates.io copy too: its tests
  and benches need `assets/fonts` from the Zed repository, the `naga` and
  `image` dev-dependencies and gpui's `test-support`, none of which the
  published crate carries.
- `cargo test -p mochi-ui -p mochi-ui-kit` (scratch `XDG_RUNTIME_DIR`, dead
  buses): 174 passed, 0 failed. New tests: the kernel driver to ICD mapping
  (NVIDIA alone, hybrid laptops, VMs and unknown drivers, no GPU), reading
  `/sys/class/drm` (devices, not connectors), and the EGL vendor file search.
- `rustfmt --check` on the changed files. `cargo fmt -p mochi-ui` also
  rewrote `bubbles.rs` and `http.rs`, which aren't this unit's, and I put
  those back.
- `git log` has no Co-Authored-By or AI lines.

## Left

- **Plugins' host.** `crates/mochi-plugins/src/ui_host.rs` (`PATCHED`) and
  `packaging/nix/build-ui.nix` (`[patch.crates-io]`) list the vendored crates
  a host build patches in. They don't name `gpui_renderer_wgpu` yet, so a
  host built from them uses the upstream renderer. It still works, but it
  opens GL next to Vulkan as before. The driver choice in `gpu_drivers.rs` is
  in `mochi_ui::run`, so hosts get that part either way. The fix is one line
  in each file: `("gpui_renderer_wgpu", "vendor/gpui_renderer_wgpu")` and
  `gpui_renderer_wgpu = { path = "../vendor/gpui_renderer_wgpu" }`, plus the
  test at `ui_host.rs:622`. Those files belong to other units.
- **No `nix build .#mochi` was run.** The change adds a vendored crate
  (`vendor/` is already in the package's fileset) and changes `Cargo.lock`.
  The cargo release builds above used the same sources.
- **Not measured on Hyprland.** On the user's machine libLLVM was 21 MB of
  PSS. The expected saving there is that much plus libgallium, lavapipe and
  Mesa's EGL, and about 8 MB of anon memory. This unit alone doesn't reach
  the 110 to 130 MB goal: the binary's own pages, the NVIDIA driver and the
  anon growth after opening panels are other units' work.
- **Not tested here:** AMD, Intel and hybrid machines, and VMs. The mapping
  is covered by unit tests only. On those machines the Mesa EGL vendor stays
  allowed, so only the Vulkan side changes.
