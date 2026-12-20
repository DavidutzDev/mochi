# W0-A Skeleton: report

## Done

- **Workspace.** The root `Cargo.toml` has `modules/*/ui` and
  `examples/demo/ui` in `members` and `default-members`, and workspace
  dependencies for `gpui`, `gpui_platform` (wayland), `mochi-ui`,
  `mochi-ui-kit`, `mochi-ui-capture`, every `mochi-view-<id>`, and the new
  third-party crates the kit and views will need: `async-channel`, `futures`,
  `jiff`, `log`, `memmap2`, `wayland-protocols-hyprland` (client, for
  `hyprland-toplevel-export-v1`). `serde`, `serde_json`, `schemars`, `anyhow`,
  `image`, `clap`, `tracing`, `wayland-*` were already there. `Cargo.lock`
  gained only `wayland-protocols-hyprland` and clap's own dependencies.
- **Vendor patches** (`vendor/PATCHES.md`): `PlatformDisplay::name()`,
  `Window::set_layer`, `Window::set_keyboard_interactivity`,
  `Window::set_blur_region`, `Window::set_idle_inhibit`. New methods only,
  each with a no-op default on other platforms.
- **Kit** (`crates/mochi-ui-kit`): every module file the plan lists, declared
  in `lib.rs`. `view.rs` and `registry.rs` are implemented, not just declared:
  `MochiView`, `Slot`, `ViewInit`, `WindowInfo`, `Registry` (`register`,
  `override_view`, `build`, `names`, plus `set_plugin_filter`),
  `AnyMochiView` (implements `IntoElement`; `set_payload`, `ready`, `hidden`,
  `wants_keyboard` through the erased entity) and the debug-only
  "not ported: module/View" placeholder. The other files are one-line doc
  stubs naming their unit.
- **Capture** (`crates/mochi-ui-capture`): the plan's API (`Source`, `Frame`,
  `Transform`, `Error`, `grab`, `stream` returning `Stream` with
  `next_timeout` and `latest`). Every call returns `Error::Unsupported` until
  W0-F.
- **mochi-ui**: lib plus a three-line bin. Quickshell's command line
  (`--path`, `--no-color`, `--version`), `MOCHI_SOCKET`, `MOCHI_WATCH` into
  `Options`. `mochi_ui::run(extra)` and `run_with(args, extra)` for plugin
  hosts. The registry is a gpui global (`Views`). Logs go to stderr level
  first (`WARN ...`), so mochid's supervisor keeps their levels; gpui's `log`
  records go through the same tracing subscriber. Window modules are stubs for
  W0-E; `shell::start` logs "no shell windows yet".
- **`mochi-ui --coverage [module]`**: `build.rs` lists the `.qml` stems of
  every `modules/*/qml` and `examples/demo/qml`, plus `mochi`'s three views.
  Today: 0/171 views. Two unit tests check every module with QML has a view
  crate and is reported.
- **View crates**: 33 modules plus `demo`, each `mochi-view-<id>` with one
  module per QML file (snake_case) and per `.js` file, `MODULE`, an empty
  `COMPONENTS` and `register`. `crates/mochi-ui/src/views.rs` registers them
  all and lists them for coverage.
- **tools/ui**: `lib.sh` (shared), `session.sh`, `mochi.sh`, `shot.sh`,
  `compare.sh`, `as-quickshell.sh`. Every process gets a clean `env -i`
  environment with scratch XDG dirs, `HOME`, and a dead D-Bus address;
  `HYPRLAND_INSTANCE_SIGNATURE`, `DISPLAY` and `NIRI_SOCKET` never leak in.
  Stops go by recorded PID only, and check the PID still runs that program.
- **Dev shell**: `sway-unwrapped`, `imagemagick`, `ffmpeg` added; the existing
  `LD_LIBRARY_PATH` kept.
- **`docs/gpui-port/CONVENTIONS.md`**.

## Verified

- Vendor patches, with `crates/mochi-ui/examples/vendor_patches.rs` on headless
  Sway (two outputs):
  - names: `HEADLESS-1`, `HEADLESS-2`; a surface opened on the display found
    by each name lands on that output. `/tmp/mg-shots/W0-A/layer-compare.png`
    (left column HEADLESS-1, right column HEADLESS-2).
  - `set_layer(Overlay)` lifts the blue surface from under the red `Top` one
    over it: same image, top row before, bottom row after.
  - `WAYLAND_DEBUG=1` (`/tmp/mg-shots/W0-A/patches.wl`): `set_layer(3)`,
    `set_keyboard_interactivity(1)` then `(0)`, `create_inhibitor`, then the
    inhibitor's `destroy`, with no protocol error.
  - Blur region: Sway has neither ext-background-effect nor KDE blur, so it is
    a no-op there. Needs a check on Hyprland, niri or KDE (F2).
- QML path end to end: `session.sh w0a`, `mochi.sh w0a qml`,
  `mochi ipc tour start all`, `mochi ipc tour next`, `shot.sh`, `compare.sh`:
  `/tmp/mg-shots/W0-A/tour-qml-1-vs-tour-qml-2.png` shows the tour's first
  and third steps with the island and the tour card.
- GPUI path: `mochi.sh w0a gpui` passes mochid's version check through
  `as-quickshell.sh`, mochi-ui starts with `--path /tmp/mg-w0a/mochi/shell`,
  and its `WARN` line shows in mochid's log at warn level. mochid then restarts
  it because it never says hello. That is expected until W0-B.
- `cargo build --workspace`, `cargo test -p mochi-core -p mochid`, and
  `cargo clippy --no-deps -D warnings` on every new crate: see the commit.

## Differences from the plan

- Clippy runs with `--no-deps`: without it, clippy also lints `mochi-protocol`
  (a path dependency) and fails on `large_enum_variant` in
  `DaemonMessage`, which is backend code this wave doesn't touch.
- `WindowInfo` is not spelled out in the plan. It holds the output name and
  shared `visible`, `over_fullscreen` and `under_windows` flags (what
  `Daemon.shows` reads), set by the shell window and seen by every clone.
- `Registry::set_plugin_filter` is an addition: overrides apply only to
  plugins it accepts, so the daemon client can wire it to `Daemon.modules`.
  The declarative lookup is left to W0-B/U-D.
- `.js` helper modules have no `register` (they hold no views).
- `coverage.rs` and `build.rs` in `crates/mochi-ui` are W0-A's, next to
  `views.rs`; W0-E owns the rest of that directory.
- Logging uses `tracing` with a `log` bridge, not `env_logger`, as the rest
  of the workspace does.

## Left and open issues

- `packaging/nix/package.nix` copies no `vendor/` directory into its source,
  so `nix build .#mochi` can't resolve the `[patch]` paths. This predates W0-A
  (commit c932733 added the patches); it is cutover work (F3/F4).
- `display_id` for layer surfaces works, but `cx.displays()` order is not
  stable between runs: W0-E must match outputs by `name()`, never by index.
- Blur region untested on a compositor that supports it.
