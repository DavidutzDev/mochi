# Patches to the vendored GPUI crates

`vendor/` holds copies of the crates.io releases of `gpui` 0.3.0,
`gpui-macros` 0.3.0, `gpui_platform_linux` 0.3.0 and `gpui_renderer_wgpu`
0.3.0. The root `Cargo.toml` points `[patch.crates-io]` at them. A build
outside this workspace that pulls `mochi-ui` (the plugin UI host, a plugin
author's crate) has to repeat those `[patch]` entries.

Every change is small. All but patches 9, 12 and 13 add methods only: no
existing behavior changes unless a new method is called. 12 only rewords an
error. Search for `Mochi` in `vendor/` to find them.

## Rust 1.99 toolchain

GPUI 0.3.0 uses two library features that are still unstable in Rust 1.99.
Drop these patches once the toolchain has both.

1. `str::trim_prefix` in `gpui-macros` (`src/derive_inspector_reflection.rs`)
   becomes `strip_prefix(..).unwrap_or(..)`.
2. `str::trim_prefix` in `gpui_platform_linux` (`src/linux/platform.rs`), the
   same replacement.
3. `std::mem::DropGuard` in `gpui` (`src/app.rs`) becomes a private
   `DropGuard` struct with the same behavior.

## The shell's needs (docs/gpui-port/PLAN.md section 2.6)

4. **`PlatformDisplay::name() -> Option<SharedString>`.** `gpui/src/platform.rs`
   adds the trait method with a `None` default; `gpui_platform_linux`
   `wayland/display.rs` returns the `wl_output` name (`DP-1`). The shell
   matches outputs to `Daemon.screens` by name.
5. **`Window::set_layer(Layer)` and
   `Window::set_keyboard_interactivity(KeyboardInteractivity)`.** New
   `PlatformWindow` methods (no-op defaults, Wayland only), implemented in
   `wayland/window.rs` on the layer surface, with an immediate
   `wl_surface.commit` so they apply while the compositor withholds frame
   callbacks (a surface under a fullscreen window).
6. **`Window::set_blur_region(Option<&[(Bounds<Pixels>, Pixels)]>)`.** Rounded
   rectangles in window coordinates, each with one corner radius. `Some`
   blurs only under them, whatever the background appearance; `None` goes back
   to the appearance's whole-window blur. `update_window` builds the region
   with the existing `add_rounded_rect`, for ext-background-effect and for KDE
   blur (`set_region`). Commits at once.
7. **`Window::set_idle_inhibit(bool)`.** Binds `zwp_idle_inhibit_manager_v1`
   as an optional global (`client.rs`), keeps a `zwp_idle_inhibitor_v1` per
   window while on, and destroys it when turned off or when the window drops.
   Logs a warning when the compositor has no manager.

## Text that matches Qt's

8. **`TextSystem::set_font_weight_map(family, Option<fn(FontWeight) -> FontWeight>)`.**
   `gpui/src/text_system.rs`. Every font of `family` resolves to the face for
   the weight the map returns; the `Font` asked for keeps its weight in the
   caches. Setting a map clears the font cache and bumps the font generation,
   like `add_fonts`. The kit's `theme::init` maps the bundled Inter with
   `theme::qt_weight`, because Quickshell draws `InterVariable.ttf` at its
   default instance whatever weight a view asks for (Regular below 700,
   emboldened Regular from 700). Checked with
   `crates/mochi-ui/examples/font_weights.rs` next to the same lines in
   Quickshell (`docs/gpui-port/reports/KIT.md`).

## Memory: Vulkan before GL

9. **`gpui_renderer_wgpu`: one backend at a time.** This is the one patch that
   changes existing behavior. Upstream creates one wgpu instance with Vulkan
   and GL. The GL backend opens EGL as soon as the instance exists, and
   libglvnd then loads every EGL vendor: NVIDIA's, and Mesa's, which pulls in
   libgallium and libLLVM. That happened even when Vulkan drew every frame.
   `WgpuContext::instance_with_backends` is `instance` with a given set of
   backends. `wgpu_renderer.rs` gains `create_context`, which tries a
   Vulkan-only instance first and creates a GL-only instance only when no
   Vulkan adapter can draw to the window. `WgpuRenderer::new` (the first
   window) and `recover` (after a lost device) use it. Later windows reuse the
   first window's instance, as before. Adapter order, the configuration test
   and `GPUI_DEVICE_ID` are unchanged. The GL path is the same as upstream's:
   the lock face falls back to GL on llvmpipe when lavapipe is missing, as
   the W0-H spike found. Measured in `docs/gpui-port/reports/MEM-RENDER.md`.

## Fewer threads

10. **`gpui_platform_linux::set_max_background_threads(usize)`.**
    `linux/dispatcher.rs` starts one background thread per core. A count set
    before the platform is made caps that (never under the existing minimum
    of 2); 0, the default, keeps one per core. mochi-ui sets 4
    (`crates/mochi-ui/src/process.rs`). Checked by the thread names of a
    running mochi-ui: `Worker-0` to `Worker-3`
    (`docs/gpui-port/reports/MEM-THREADS.md`).

## Startup and lag (docs/gpui-port/reports/PERF-OPEN.md)

11. **`gpui::set_frame_timing_hook(fn(WindowId, Duration, Duration))`.**
    `gpui/src/window.rs`. After each frame a window draws, the hook gets the
    time `Window::draw` took and the time `present` took. Nothing is timed
    until a hook is set. mochi-ui sets one only with `MOCHI_UI_PERF=1`
    (`crates/mochi-ui-kit/src/perf.rs`).
12. **Image errors name the file.** `gpui/src/elements/img.rs`,
    `read_local_image`: a failed `metadata` or `open` keeps its error kind
    and gets the path in its message, so `Failed to load asset` says which
    file is missing. PERF-LISTS made the same change as its patch 11;
    the merge kept this one (`docs/gpui-port/reports/PERF-merge.md`).
13. **`gpui_renderer_wgpu`: one set of pipelines per device.** This changes
    existing behavior. Upstream builds the bind group layouts and the nine
    render pipelines again for every window, which parses and compiles the
    WGSL shaders each time: the shell opens six windows on two monitors.
    `WgpuContext` now keeps them (`SharedPipelines`, by surface format and
    alpha mode), and `WgpuRendererCore::new` reuses them. They go away with
    the context on a device recovery. `rebuild_pipelines` is unchanged.
14. **`gpui_renderer_wgpu::prewarm_vulkan()` and
    `gpui_platform_linux::prewarm_gpu()`.** A thread creates a Vulkan-only
    wgpu instance, lists its adapters and drops them, so the driver's
    libraries are loaded by the time the first window makes its renderer.
    mochi-ui calls it right after `gpu_drivers::limit`.

## How they were tested

`crates/mochi-ui/examples/vendor_patches.rs` on headless Sway 1.12 with two
outputs (`tools/ui/session.sh`):

- `name()` returns `HEADLESS-1` and `HEADLESS-2`, and opening a layer surface
  on the display found by each name puts it on that output.
- `set_layer(Overlay)` moves a surface from under a `Top` surface to above it
  (screenshots before and after).
- `WAYLAND_DEBUG=1` shows `zwlr_layer_surface_v1.set_layer(3)`,
  `set_keyboard_interactivity(1)` then `(0)`,
  `zwp_idle_inhibit_manager_v1.create_inhibitor` and
  `zwp_idle_inhibitor_v1.destroy`, with no protocol error.
- Sway has neither ext-background-effect nor KDE blur, so the blur region was
  only checked to be a no-op there. It needs a check on Hyprland, niri or KDE.
