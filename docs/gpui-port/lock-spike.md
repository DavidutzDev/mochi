# Lock face spike (W0-H)

Question: can a GPUI window draw the lock face inside `mochi-lock`'s private
Wayland display (`crates/mochi-lock/src/display.rs`), which offers `wl_shm`
and no `linux-dmabuf`?

Answer: yes. With a software adapter, GPUI presents over `wl_shm` without any
GPUI or wgpu change. Vulkan on lavapipe and GL on llvmpipe both work, and
GPUI picks either one on its own when the hardware driver can't present. Two
small `mochi-lock` changes are needed, one for scale 2 monitors and one for
frame rate. A full redraw of the face takes about 8 ms at 1080p and 20 to
30 ms at 4K on a 6-core desktop CPU.

Recommendation: run `mochi-ui --lock-face` on the private display with
Vulkan forced to lavapipe, and let GL on llvmpipe take over where lavapipe
isn't installed. Don't add `linux-dmabuf` to the private display, and don't
keep Quickshell for the lock face.

## Setup

- Machine: Ryzen 5 5600X (6 cores, 12 threads), GTX 1060 on the NVIDIA
  580.196.07 driver, Mesa 26.3.2 with LLVM 21.1.8, NixOS.
- Host: a throwaway binary that included `crates/mochi-lock/src/display.rs`
  verbatim through `#[path]` (later a copy with the patch below), mirrored
  one monitor, allowed only its child to connect and served the display the
  way `Renderer::poll` does: every 16 ms it calls `accept`, `dispatch` and
  `tick`. It recorded each new `Frame` and saved the last one as a PNG.
- Client: a throwaway GPUI 0.3.0 binary (the vendored copy on `mochi-gpui`)
  that opens one full-screen layer surface, `Layer::Overlay`, no keyboard. Its
  scene has the same parts as the lock face: a blurred wallpaper stretched
  full screen, a 180 px clock, a date line, three cards with radius 28 and
  `shadow_lg`, a password pill with dots and a moving accent dot. Two modes:
  `continuous` asks for a frame every frame, and `idle` redraws once a
  second, like a clock that only changes its digits.
- Baseline: Quickshell 0.3.2 with `QT_QUICK_BACKEND=software`, the same
  flags `renderer.rs` passes it today, on a QML file with the same scene.
- The child ran with a cleared environment, like the renderer:
  `XDG_RUNTIME_DIR` under `/tmp/mg-w0h`, a dead D-Bus address, the dev
  shell's `LD_LIBRARY_PATH`, and Inter loaded from its file.
- Geometries: 1920x1080 at scale 1, 3840x2160 at scale 1, and 1920x1080 at
  scale 2, which is a 3840x2160 buffer.

The spike code isn't committed. A copy is in `/tmp/mg-w0h/spike-src`, and
the screenshots are in `/tmp/mg-shots/W0-H/`.

## What happened

1. **Hardware Vulkan can't present.** With every ICD installed, wgpu lists
   the GTX 1060 (Vulkan), llvmpipe (Vulkan) and llvmpipe (GL). The NVIDIA
   adapter fails `get_capabilities` on the surface ("no compatible surface
   formats"). `WgpuContext::select_adapter_and_device` then tries the next
   adapter and takes lavapipe. GPUI rejects software adapters only through
   `new_rejecting_software`, and the Wayland window doesn't call it. Nothing
   crashes and nothing needs patching.
2. **Lavapipe presents over `wl_shm`.** Mesa's WSI uses `wl_shm` for a
   software device. Buffers arrive as ARGB8888, the format `display.rs`
   copies. The frame is pixel-correct:
   `/tmp/mg-shots/W0-H/vk-1080-continuous-t16f.png`.
3. **GL on llvmpipe works too.** With no Vulkan ICD at all
   (`VK_DRIVER_FILES` naming a missing file), wgpu falls back to its GL
   backend. EGL takes the Wayland platform on Mesa's swrast, and that path
   uses `wl_shm` as well. glvnd's default vendor order still ends on Mesa
   even with NVIDIA's EGL listed first. Screenshot:
   `/tmp/mg-shots/W0-H/gl-1080-continuous-t16f.png`. GL needs `libEGL.so`
   (libglvnd) to be loadable, and the dev shell's `LD_LIBRARY_PATH` doesn't
   have it.
4. **Scale 2 came out at scale 1.** On a 1920x1080 monitor at scale 2, GPUI
   drew a 1920x1080 buffer, and the lock would have dropped it as the wrong
   size (`Lock::source` compares it with the monitor's pixel size). GPUI takes
   its scale from `wl_surface.enter`, and the private display never sends
   that. One added line in `new_layer_surface` fixes it, after which GPUI
   draws 3840x2160 at scale 2, sharp
   (`/tmp/mg-shots/W0-H/vk-4kx2-crop.png`):

   ```rust
   if let Some(screen) = self.screens.get(&monitor) {
       // ...existing size setup...
       screen.output.enter(surface.wl_surface());
   }
   ```

5. **The renderer's frame callbacks wait a whole tick.** `Renderer::poll`
   calls `dispatch()`, which flushes, and then `tick()`, which queues the
   `done` events. Those go out only at the next poll, 16 ms later, so any
   renderer gets at most 30 frames a second. Quickshell has the same cap
   today. Flushing after `tick()` lifts it: Quickshell went from 30 to 58
   fps at 1080p.
6. **GPUI's own pacing tops out near 30 fps here.** With the flush, at a
   1 ms poll, or with the bare scene (one moving dot, 34% of a core),
   continuous GPUI still made 24 to 30 frames a second. The same client on
   headless Sway, on lavapipe or on the GTX 1060, rendered every 35 to 40 ms.
   So the cap comes from GPUI's frame loop in these setups. It doesn't come
   from the private display or from software rendering. W0-E should check
   GPUI's pacing on a real output. For the lock face it doesn't matter much.
7. **GPUI needs fonts it can find without fontconfig.** In the cleared
   environment, GPUI's text system found no fonts and panicked on its first
   text ("failed to resolve font '.SystemUIFont' or any of the fallbacks").
   Loading Inter from its file with `cx.text_system().add_fonts` and setting
   it as the root font family fixed it. The lock shell already gets its own
   `fonts/` directory (`screen.rs` calls `assets::find_fonts`), so
   `--lock-face` has to load those files before it opens a window.
8. **GPUI connects to the system bus.** It listens for logind's
   `PrepareForSleep` (`gpui_platform_linux/src/linux/platform.rs:264`).
   `renderer.rs` already sets `DBUS_SYSTEM_BUS_ADDRESS` to the dead path,
   so in the lock that connection fails and logs at debug level. Keep that
   setting.

## Numbers

### Frame time

This is the wall time of one full redraw: from the start of `render()` in
the client to the moment the host has the new frame copied out of the
`wl_shm` buffer. The host polled every 1 ms for this test, in idle mode, and
each row covers 12 frames.

| Renderer | Monitor | Average | Median | Worst |
|---|---|---|---|---|
| Vulkan, lavapipe | 1920x1080 | 8.1 ms | 7.1 ms | 13.8 ms |
| GL, llvmpipe | 1920x1080 | 9.8 ms | 9.1 ms | 12.4 ms |
| Vulkan, lavapipe | 3840x2160 | 24.5 ms | 20.2 ms | 40.7 ms |
| GL, llvmpipe | 3840x2160 | 36.9 ms | 35.0 ms | 45.2 ms |
| Vulkan, lavapipe | 1920x1080 at scale 2 | 31.3 ms | 27.8 ms | 44.5 ms |
| GL, llvmpipe | 1920x1080 at scale 2 | 39.4 ms | 34.7 ms | 59.4 ms |

Lavapipe uses every core by default. With fewer threads, as on a smaller
laptop CPU (`LP_NUM_THREADS`):

| Lavapipe threads | 1920x1080 average, median | 3840x2160 average, median |
|---|---|---|
| 12 (default) | 8.1 ms, 7.1 ms | 24.5 ms, 20.2 ms |
| 4 | 11.3 ms, 9.9 ms | 41.8 ms, 35.9 ms |
| 2 | 18.1 ms, 15.4 ms | 57.5 ms, 50.6 ms |

### Continuous animation

Frames per second the lock received and CPU use of the renderer process, in
cores, from 2 s after its first frame. Columns marked "today" serve the
display exactly as `Renderer::poll` does now. Columns marked "flush" add
`flush_clients()` after `tick()`.

| Renderer | Monitor | fps today | CPU today | fps flush | CPU flush |
|---|---|---|---|---|---|
| GPUI, lavapipe | 1920x1080 | 29.8 | 1.22 | 29.7 | 1.15 |
| GPUI, llvmpipe GL | 1920x1080 | 29.5 | 1.63 | 29.8 | 1.65 |
| Quickshell | 1920x1080 | 29.6 | 0.02 | 57.8 | 0.02 |
| GPUI, lavapipe | 3840x2160 | 23.4 | 3.12 | 26.2 | 3.49 |
| GPUI, llvmpipe GL | 3840x2160 | 18.4 | 3.72 | 25.2 | 5.08 |
| Quickshell | 3840x2160 | 26.8 | 0.02 | 46.5 | 0.02 |
| GPUI, lavapipe | 1920x1080 at scale 2 | 19.4 | 3.11 | 25.7 | 4.12 |
| GPUI, llvmpipe GL | 1920x1080 at scale 2 | 18.0 | 4.07 | 17.7 | 3.93 |
| Quickshell | 1920x1080 at scale 2 | 26.3 | 0.02 | 45.5 | 0.02 |

Quickshell's software renderer repaints only the damaged rectangles: here,
the dot, the digits and one card. GPUI redraws the whole window every frame,
so its cost grows with the pixel count. That is the main difference, and it
only matters while something animates.

### Idle, other costs

| Renderer | Monitor | CPU at one redraw a second | Memory (RSS) | First frame, 16 ms poll | First frame, 4 ms poll |
|---|---|---|---|---|---|
| GPUI, lavapipe | 1920x1080 | 4% | 166 MB | 0.85 s | 0.30 s |
| GPUI, llvmpipe GL | 1920x1080 | 5% | 171 MB | 0.25 s | 0.14 s |
| Quickshell | 1920x1080 | 0% | 81 MB | 0.10 s | 0.11 s |
| GPUI, lavapipe | 3840x2160 | 13% | 286 MB | 0.89 s | 0.32 s |
| GPUI, llvmpipe GL | 3840x2160 | 19% | 267 MB | 0.33 s | 0.20 s |
| Quickshell | 3840x2160 | 0% | 105 MB | 0.12 s | 0.09 s |
| GPUI, lavapipe | 1920x1080 at scale 2 | 16% | 289 MB | 1.00 s | 0.35 s |
| GPUI, llvmpipe GL | 1920x1080 at scale 2 | 22% | 269 MB | 0.33 s | 0.22 s |

- With every ICD installed, GPUI probes the NVIDIA driver first and its
  first frame takes 1.1 to 1.5 s. With `VK_DRIVER_FILES` pointing at
  lavapipe's ICD it takes 0.85 s. Either way it is well inside the lock's
  `READY_WAIT` of 3 s.
- GPUI makes many round trips before its first frame, and each one waits
  for the next poll. Polling every 4 ms instead of 16 ms cut lavapipe's first
  frame from 0.85 s to 0.30 s. Flushing after `tick()` alone didn't change it.
- The host's copy of a frame, which the lock does today for Quickshell too,
  took 1.1 ms median at 1080p and 5 ms at 4K.

## Options compared

1. **Software wgpu on the private display (recommended).** It works today
   with the vendored GPUI. With Vulkan forced to lavapipe, the renderer
   process never loads a GPU driver, and the lock's isolation stays as it
   is. The renderer draws into shared memory, and the lock copies the
   pixels. The cost is CPU while the face animates, roughly 1 core at
   1080p and 3 to 4 cores at 4K, plus about 150 MB more memory than
   Quickshell. Typing animates the dots for a moment. The rest
   of the time the face redraws once a second, at 4% to 16% of one core.
2. **`linux-dmabuf` on the private display (not measured, not
   recommended).** smithay 0.7 has the global (`wayland::dmabuf`) under the
   feature `mochi-lock` already uses, so advertising it is short. The work
   is what happens to the buffer next, and every way of handling it costs
   more than option 1:
   - Importing it into `mochi-lock` with EGL or GBM and reading the pixels
     back links a GPU driver into the process that holds the password and
     PAM.
   - Mapping it with `mmap` only works for linear buffers. NVIDIA and most
     drivers hand out tiled ones.
   - Forwarding it to the real compositor through the lock's own
     `zwp_linux_dmabuf` avoids the copy. But the lock would have to mirror
     the compositor's format and modifier feedback, forward buffer release,
     handle explicit sync on NVIDIA, and change how its fallback face takes
     over a monitor, since it now copies into its own shm buffers. That is
     several hundred lines of driver-dependent code in a security-critical
     binary.

   Revisit it only if the face's animations turn out too slow on real
   hardware.
3. **Keep Quickshell for the lock face only.** It is the cheapest at run
   time, but the package would keep Qt and Quickshell for one screen, along
   with the QML for `LockScreen.qml`, `modules/lock/qml` and `Desktop.qml`.
   Option 1 works, so this isn't needed.

## What the port needs (for U20 and F3)

In `crates/mochi-lock` (F3, or whichever unit the plan gives the lock):

- `display.rs`, `new_layer_surface`: `screen.output.enter(surface.wl_surface())`
  for the panel's monitor. Without it, scale 2 monitors get a buffer of the
  wrong size, and the lock falls back to its own face.
- `renderer.rs`, `poll`: flush the clients after `tick()`
  (`self.display.display.flush_clients()`), or call `tick()` before
  `dispatch()`. Quickshell then reaches 58 fps instead of 30, today already.
  GPUI stays near 30 because of its own pacing (point 6 above).
- Optional, `lock.rs`: serve the private display when its socket is
  readable (a calloop source on the display's fd) instead of only on the
  16 ms timer. That should bring GPUI's first frame near the 0.3 s measured
  with a 4 ms poll. Untested.
- `renderer.rs`, `start`: run `mochi-ui --lock-face --path <shell>` and drop
  the `QT_*` variables. Set `VK_DRIVER_FILES` to lavapipe's ICD when one
  exists: look for `vulkan/icd.d/lvp_icd.*.json` under `XDG_DATA_DIRS`,
  `/run/opengl-driver/share` and `/usr/share`. Then the renderer never loads
  the hardware Vulkan driver and skips the slow probe. Without lavapipe
  (Arch ships it separately, in `vulkan-swrast`), leave the variable unset:
  the hardware adapter fails on the surface and GPUI falls back to llvmpipe
  GL. Keep `DBUS_SYSTEM_BUS_ADDRESS` dead.
- `config.rs`: `Renderer::quickshell` becomes the `mochi-ui` path.

In `modules/lock/src/screen.rs`: `write_shell` writes the fonts and the
blurred background but no QML. `quickshell()` finds `mochi-ui` instead.

In `mochi-ui --lock-face` (U20):

- Load every font in `<shell>/fonts` with `text_system().add_fonts` and set
  Inter as the root font family before opening any window. Without system
  fonts, GPUI panics on its first text.
- One layer surface per `wl_output`, anchored to all four edges, with no
  keyboard. The private display sets the size.
- Avoid animations that run all the time. Each animated frame is a full
  software redraw.

Packaging (F3): `mochi-lock` clears the environment, so `LD_LIBRARY_PATH`
is gone. The `mochi-ui` binary needs `libwayland-client`, `libvulkan`,
`libEGL` (libglvnd), `libxkbcommon`, fontconfig and freetype in its RUNPATH,
because GPUI and wgpu load several of them with `dlopen`. The Nix package
can point `VK_DRIVER_FILES` at its own Mesa's `lvp_icd` so the lock doesn't
depend on `/run/opengl-driver`.

## Not tested

- AMD and Intel hardware Vulkan on the shm-only display. Mesa's WSI needs
  dmabuf or `wl_drm` for a hardware device, so they should fail on the
  surface like NVIDIA and fall through to the software adapter. Forcing
  lavapipe with `VK_DRIVER_FILES` removes that question.
- Pointer input through the private display's seat, which the face needs
  for the media buttons.
- A real `mochi-lock` session: this spike served the display from its own
  host binary, built from `display.rs` itself.
