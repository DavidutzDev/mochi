# Plan: port Mochi's frontend from Quickshell/QML to GPUI

Branch `mochi-gpui`. Paths are relative to the repository root.

## 0. Findings that change the brief

1. **The lock face is still Quickshell.** `crates/mochi-lock/src/renderer.rs:145` starts Quickshell on a private nested Wayland display (`crates/mochi-lock/src/display.rs`, smithay, `wl_shm` only, no dmabuf) to draw `crates/mochi-core/qml/lock/LockScreen.qml` (395 lines), `modules/lock/qml/*` and `modules/widgets/qml/Desktop.qml`. GPUI renders through wgpu, which can't present to a shm-only compositor with a hardware driver. Removing Quickshell needs a lock-face port and small changes in `crates/mochi-lock` and `modules/lock/src/screen.rs`. Top risk (unit W0-H).
2. **ScreencopyView is in four files:** `modules/capture/qml/Overlay.qml`, `modules/colors/qml/Overlay.qml`, `modules/share/qml/Picker.qml`, `modules/share/qml/Screen.qml`. `share` also uses `Hyprland.toplevels` to find windows.
3. **The vendored GPUI lacks four things the shell needs:** changing a layer surface's layer or keyboard interactivity after creation (only `set_exclusive_zone`, `set_exclusive_edge`, `set_input_region` exist); a blur region (blur is whole-window, `vendor/gpui_platform_linux/src/linux/wayland/window.rs:2527`); the output name on `PlatformDisplay` (`wayland/display.rs` keeps `name` private); idle inhibit.
4. **Other GPUI limits:** no transform (scale, rotate) on `div`, only on `svg`; clipping is rectangular only; `linear_gradient` has two stops; no text input widget (`vendor/gpui/examples/input.rs` shows how to build one); `surface()` is macOS only.
5. **GPUI has what the island needs for motion:** `with_spring` and `SpringAnimation` (`vendor/gpui/src/spring.rs`), `with_animation`, `WindowKind::AnchoredPopup`, `start_external_drag`, `Window::render_to_image`, `App::drop_image`.
6. **`mochid` checks view names against embedded `.qml` files** (`Assets::has_view`, `crates/mochi-core/src/module.rs:177`). Deleting `qml/` needs a mechanical replacement.
7. **`mochi-protocol` already has typed serde messages and `Theme`.** The UI uses them directly.
8. **`[patch.crates-io]` only applies to the top-level workspace.** Any out-of-tree build that pulls `mochi-ui` (the plugin UI host, a plugin author's crate) must repeat the gpui patches.

## 1. Crate layout

| Crate | Path | Holds |
|---|---|---|
| `mochi-ui-kit` (lib) | `crates/mochi-ui-kit` | `Theme`, `Daemon` client, `MochiView` trait, `Registry`, motion helpers, all controls, text fields, icons, the declarative renderer. Depends on `gpui`, `mochi-protocol`, `serde`, `serde_json`. |
| `mochi-ui-capture` (lib) | `crates/mochi-ui-capture` | Screencopy on its own Wayland connection. No gpui, so it unit-tests alone. |
| `mochi-ui` (lib + thin bin) | `crates/mochi-ui` | Shell windows (island, bubbles, overlay, desktop, edge reserve, virtual screens), the `mochi` module's own views, `pub fn run(extra: impl FnOnce(&mut Registry))`, lock-face mode. |
| `mochi-view-<id>` (lib), one per module | `modules/<id>/ui` | That module's views. Depends on the kit only, never on the backend crate. |
| `mochi-view-demo` | `examples/demo/ui` | Demo views. |

Why per-module view crates: a view crate inside the backend crate behind a feature would make `cargo build --workspace` link gpui into `mochid` through feature unification. One big views crate means one `lib.rs` every agent edits and slow incremental builds. Sibling `ui/` directories give each agent a directory nobody else touches, and they compile in parallel.

Rules that keep parallel agents apart:

- W0-A generates every `modules/<id>/ui` crate up front: `Cargo.toml`, `src/lib.rs` with one `mod` per QML file, and a `pub fn register(reg: &mut Registry)` that calls each file's `register`. Later units never edit a `lib.rs` or `crates/mochi-ui/src/views.rs`.
- The root `Cargo.toml` gains `modules/*/ui` and `examples/demo/ui` in `members` and `default-members`, plus workspace dependencies for `gpui`, `gpui_platform`, `mochi-ui-kit`, `mochi-ui-capture`.
- View crates use only workspace dependencies that W0-A declared, so `Cargo.lock` never conflicts. A new dependency goes through the kit steward.
- Each agent works in its own git worktree with its own `CARGO_TARGET_DIR`.

## 2. UI runtime

### 2.1 Daemon client: `crates/mochi-ui-kit/src/daemon.rs`

- A reader thread on `$MOCHI_SOCKET` parses lines into `mochi_protocol::DaemonMessage` and feeds an `async_channel`. A foreground task applies them.
- It sends `ClientMessage::Hello { api: API, role: Ui }` on connect and retries every 500 ms while disconnected.
- On disconnect it sets `ready = false` and clears `covered_outputs`, `covered_desktops` and `profiling`. Everything else stays until the daemon resends it.

Granular state, so one `state` message doesn't redraw everything:

- `states: HashMap<String, Entity<ModuleState>>`
- `activities: HashMap<String, Entity<Option<Activity>>>`, where key `""` means every output
- `bubbles: Entity<BubbleSet>`
- `Theme` as a gpui `Global`
- `LiveHub` as an `EventEmitter<Live { module, value }>`

Incoming messages (the full set in `Daemon.qml`):

| Message | Effect |
|---|---|
| `hello` | warn on API mismatch, set `ready` |
| `reload_views` | reload declarative views from the shell directory, drop the socket, reconnect and say hello again (satisfies the handshake deadline at `crates/mochid/src/daemon.rs:1496`) |
| `modules`, `contributions`, `theme` | replace |
| `state` | replace that module's entity |
| `live` | emit, never stored |
| `present` | replace the activity for `output` or `""` |
| `bubbles` | `bubbles`, `overflow`, `stack`, `arrangements` (by area), `tooltip_ms` |
| `covered` | `outputs`, `desktops` |
| `profiling` | `on` |
| `ok`, `output` | ignored |
| `error` | logged |
| anything else | warned |

API for views (same names as QML, snake_case):

- Read: `api`, `ready()`, `screens()`, `virtual_screens()`, `is_virtual(name)` (prefix `MOCHI-`), `modules()`, `contributions()`, `offered(target, kind)` sorted by `order`, `state(module)`, `watch_state(module, cx)`, `activity_for(output)`, `focused_output`, `pointed_output`, `profiling()`, `covered_outputs()`, `covered_desktops()`, `shows(&WindowInfo)`, `bubbles()`, `overflow()`, `bubble_stack()`, `arrangements()`, `bubble_tooltip_ms()`, `on_live(module, cx, f)`.
- Write: `event(kind)`, `event_for(activity, kind, output)`, `outside_click(activity, output, click)`, `pass_on(click)`, `bubble_click(id)`, `overflow_click(area)`, `command(module, action, args)`, `send(ClientMessage)` (for `frames` and `profile`).

`MOCHI_UI_TRACE=<file>` logs every line sent, for verification.

### 2.2 View trait and registry: `view.rs`, `registry.rs`

```rust
pub enum Slot { Island, Bubble { wide: bool }, Overlay, Screen, Card, Page, Widget, Section, Step, Embedded }
pub struct ViewInit { pub module: SharedString, pub view: SharedString, pub slot: Slot,
                      pub output: Option<SharedString>, pub window: WindowInfo }
pub trait MochiView: Render + Sized + 'static {
    fn new(payload: &Value, init: ViewInit, window: &mut Window, cx: &mut Context<Self>) -> Self;
    fn set_payload(&mut self, payload: &Value, window: &mut Window, cx: &mut Context<Self>);
    fn ready(&self) -> bool { true }           // overlays
    fn hidden(&self) -> bool { false }         // control center cards
    fn wants_keyboard(&self) -> bool { false } // desktop widgets
}
impl Registry {
    pub fn register<V: MochiView>(&mut self, module: &str, view: &str);
    pub fn override_view<V: MochiView>(&mut self, plugin: &str, module: &str, view: &str);
    pub fn build(&self, module: &str, view: &str, payload: &Value, init: ViewInit,
                 window: &mut Window, cx: &mut App) -> AnyMochiView;
    pub fn names(&self) -> BTreeSet<(String, String)>;
}
```

- Lookup order: declarative file in `<shell_dir>/modules/<module>/<View>.json`, then a native plugin override (only while that plugin is in `Daemon.modules`), then the builtin.
- A failed load falls through and logs `could not load <module>/<view>, trying the builtin`.
- A missing view yields a visible "not ported: module/View" placeholder in debug builds and an empty view in release, so host views (control center, settings, widgets, tour) can be ported before the views they embed.
- `kit::payload::<T: DeserializeOwned + Default>(&Value)` logs and defaults on mismatch, like QML's `payload?.x ?? default`.

### 2.3 Windows: `crates/mochi-ui/src/`

`shell.rs` diffs `cx.displays()` by name on every display change. Each real output gets an `IslandWindow`, an `EdgeReserve` and a `DesktopWindow`. Each `MOCHI-<MODULE>` output gets a `ScreenWindow`.

`island_window.rs` is one full-screen transparent layer surface per output.

- Namespace `mochi-island`, anchored to the top or bottom edge plus left and right, exclusive zone ignored. It never resizes.
- Layer: `Overlay` when modal, overlaid, arranging widgets, `over_fullscreen` or lingering; otherwise `Top`, through the new `Window::set_layer`, which commits at once. Verify under a fullscreen window on Sway.
- Keyboard: `Exclusive` when modal or overlaid, otherwise `None`.
- Input region: `None` (whole surface) while `covering`. Otherwise the bounding rects of the island, pills, spans and the bar, collected in prepaint into an `Rc<RefCell<Vec<Bounds>>>` and applied only when they change.
- Blur region: the same shapes inset by 1 px, with radii.
- It ports the outside click, scroll pass-on, `released`, `panelElsewhere` and `focusedOutput` logic of `IslandWindow.qml` one to one.
- It applies idle inhibit while `state("power").awake`.

`island.rs` holds two view slots.

- A `Measured` wrapper element records each slot's laid-out size.
- Width and height follow with `with_spring("island-w" / "island-h", ...)` using `Theme::island_spring()`, clamped to `surface_height`. W0-E calibrates it against QML's `spring` 4.0 and `damping` 0.32 by recording both renderers.
- Slot fade: the entering slot waits `fade_delay` then fades for `fade_in`; the leaving slot fades for `fade_out` and is dropped. QML's 0.94 scale is dropped because divs have no transform; note it in the report.
- It keeps `continues()` (same module and view, and same id or key) so the payload updates in place, hover enter and leave on swap, the overlay `ready` hold, the `holding` flag, left click as `click`, right click and Escape as `dismiss`, file drops to `drop hover` and `drop files`, and `pointed_output`.

`bubbles.rs` ports `BubbleArea.qml`, `Pill.qml` and `Span.qml`: the five areas, the `merged`, `stacked` and `island` arrangements, the "+N" overflow pill, in-place continuation by module, key and view, and `BubbleTip` as a `WindowKind::AnchoredPopup`.

The rest:

- `overlay.rs`: the activity's overlay view inside the island window, under the bubbles, with the payload and the output.
- `desktop_window.rs`: namespace `mochi-widgets`. Layer `Bottom`, or `Top` while editing. Keyboard `Exclusive` while editing, `OnDemand` when `wants_keyboard`. Input and blur regions come from the Desktop view's shapes.
- `edge_reserve.rs`: a 1 px `Bottom` surface, namespace `mochi-reserve`, empty input region, exclusive zone of margin plus `idle_height`.
- `screen_window.rs`: `Overlay`, black, empty input region. It builds `(<module>, "Screen")` with the module state as payload.
- `drag.rs`: `DragCarrier` and `DragOut` over `start_external_drag`.
- `frame_counter.rs`: counts root renders per window and sends `frames` each second while profiling.
- `mochi_views/`: `HiddenBubbles`, `DevBubble`, `Profiler`, registered under module `mochi`.

### 2.4 Theme, motion, Ticker

- `theme.rs`: a `Theme` global built from `mochi_protocol::Theme`, with fallbacks equal to `Theme.qml`'s defaults so the UI looks right before `theme` arrives. Same roles and scales: `surface`, `space_small`, `radius_field`, `text_body`, `control_height` and so on.
- Motion tokens: `duration(ms)` returns 0 under reduced motion and divides by `speed`. Also `fade_in`, `fade_out`, `fade_delay`, `fast`, `move_`, `overshoot()` (the cubic bezier, linear under reduced motion), `waves`, `wheel_step`, `smooth_scroll`.
- Fonts: `<shell_dir>/fonts/*.ttf` load with `cx.text_system().add_fonts`.
- `motion.rs`: a `Transition` helper, `el.transition(id, value, duration, easing, |el, v| ...)`. It keeps the last value and start time in keyed element state and requests frames only while running. This replaces `Behavior on`.
- `ticker.rs`: one shared 33 ms pulse task that runs only while at least one `Ticker` is counted. `Ticker::running(daemon.shows(&info) && !theme.reduced_motion && ...)`. Decorative motion uses it and never `request_animation_frame`.

### 2.5 Screencopy: `crates/mochi-ui-capture`

```rust
pub enum Source { Output(String), HyprlandWindow(u64) }
pub struct Frame { pub width: u32, pub height: u32, pub bgra: Arc<[u8]>, pub transform: Transform }
pub fn grab(source: Source, cursor: bool) -> Result<Frame, Error>;      // blocking, own connection
pub fn stream(source: Source, cursor: bool, max: Option<(u32, u32)>) -> Stream; // drop stops it
```

- Outputs use `wlr-screencopy-unstable-v1` with shm, as `crates/mochi-compositor/src/capture.rs` already does, with `copy_with_damage` for streams. `ext-image-copy-capture-v1` is the fallback.
- Windows use `hyprland-toplevel-export-v1`, whose capture request takes the window address. This replaces the `Hyprland.toplevels` lookup.
- The kit wraps it as `screencopy_view(source).live(bool).cursor(bool)`, turning frames into `RenderImage` and calling `cx.drop_image` on the old one.
- The capture overlay writes the frozen frame's bytes to `frame-<output>.ppm`, then sends `capture frame ...` as today.

### 2.6 Vendor patches (W0-A owns `vendor/`)

1. `PlatformDisplay::name() -> Option<SharedString>`.
2. `Window::set_layer(Layer)` and `Window::set_keyboard_interactivity(..)`, with an immediate commit.
3. `Window::set_blur_region(Option<&[(Bounds<Pixels>, Pixels)]>)` on ext-background-effect.
4. `Window::set_idle_inhibit(bool)` on `zwp_idle_inhibit_manager_v1`.

Each patch is small and listed in `vendor/PATCHES.md`.

## 3. Plugin framework

**Rust plugins: native GPUI views compiled into a custom `mochi-ui`.**

- The plugin has a `views/` library crate that depends on `mochi-sdk` with feature `ui`, which re-exports `mochi_ui_kit` as `mochi_sdk::ui` and `gpui` as `mochi_sdk::gpui`. The crate exports `pub fn register(reg: &mut Registry)`.
- `mochi plugins install` (new `crates/mochi-plugins/src/ui_host.rs`) generates `$XDG_STATE_HOME/mochi/ui-host/{Cargo.toml,src/main.rs}`. It depends on `mochi-ui` at this version's git tag and on each plugin's views crate by path, and repeats the gpui `[patch]` entries. `main` calls `mochi_ui::run(|reg| { a::register(reg); b::register(reg); })`.
- It builds into a cached target directory and installs `$XDG_STATE_HOME/mochi/ui/mochi-ui` with a `stamp.json` holding the Mochi version and plugin revisions.
- `mochid` uses that binary when the stamp matches. Otherwise it uses the stock one and reports the plugin as needing `mochi plugins install`.
- Nix gets `mochi.lib.buildUi pkgs { plugins = [...]; }`, wired into `packaging/nix/hm-module.nix`.
- Why: a dylib can't work without a stable Rust ABI and an identical gpui build. WASM or a second process can't give "GPUI directly", and a second Wayland client can't draw inside the island surface. Compiling in is the Hyprland plugin model.
- Cost: the user needs a Rust toolchain or Nix, and prebuilt release archives can't carry native views.

**Other languages, and Rust plugins that ship release archives: declarative view files.**

- `views/<View>.json` is a tree of kit controls, rendered by `crates/mochi-ui-kit/src/declarative/`.
- Node types: `row`, `column`, `stack`, `scroll`, `text`, `rolling-text`, `symbol`, `image`, `button`, `icon-button`, `slider`, `switch`, `segmented`, `tile`, `list-row`, `progress`, `wavy-progress`, `wavy-ring`, `shape`, `badge`, `text-field`, `spacer`, `view` (embeds another view).
- Common properties: `if`, `for` with `key`, size, padding and spacing by theme token name, colors by role name only.
- Actions: `{"command": [module, action, args...]}` or `{"event": "click" | "dismiss"}`.
- A string starting with `=` is an expression in a small fixed grammar: paths (`payload.x`, `state("media").title`, `item`, `index`, `local.x`), comparison, boolean and arithmetic operators, `?:`, `??`, and the functions `format`, `round`, `len`, `percent`.
- The schema is generated with `schemars` (`mochi-ui --schema`).
- Why static templates and not trees in the payload: a views-only plugin and an override of a builtin view bind to a payload the plugin doesn't produce, and templates need no protocol change.
- With `MOCHI_WATCH=1` they reload on save.

**Overrides.** The manifest key `overrides = ["idle/Pill"]` stays. Declarative: `views/overrides/idle/Pill.json`, linked by the asset writer to `shell/modules/idle/Pill.json`. Native: `reg.override_view("my-plugin", "idle", "Pill")`. Both give way to the builtin on failure. The lowest plugin id still wins.

**Changes by file:**

- `crates/mochi-plugins/src/manifest.rs` (`Views`): `dir` defaults to `"views"`; add `crate: Option<String>` and `native: Vec<String>`. A plugin with only `.qml` views is reported as needing migration.
- `crates/mochi-sdk`: feature `ui`.
- `examples/plugins/pomodoro` and `examples/plugins/meteo`: native `views/` crates.
- `examples/python/hello`: `views/Hello.json` and `views/Bubble.json`.
- Bento themes are `theme.toml` tokens and need nothing. Bento's registry marks QML-only plugins as incompatible.

## 4. Switching mochid, with minimal backend change

During the waves there is no backend change. `mochi-ui` accepts Quickshell's command line (`--path <shell_dir> --no-color`, `MOCHI_SOCKET`, `MOCHI_WATCH`). `tools/ui/as-quickshell.sh` answers `--version` with a 0.3 string and otherwise `exec`s `mochi-ui`; run `mochid --quickshell tools/ui/as-quickshell.sh`. Because it execs, the pid matches and `foreign_ui` stays quiet.

At cutover (unit F3), mechanical edits only:

- `crates/mochi-core/src/supervisor.rs`: program is `mochi-ui` (the plugin host binary when its stamp matches, else next to the current executable, else `PATH`); `check_version` compares `mochi-ui --version` with the daemon's version; log target `mochi-ui`.
- `crates/mochid/src/main.rs`: `--ui` flag, `--quickshell` kept as a hidden alias.
- `crates/mochi-core/src/module.rs`: `Assets` gains `Names(&'static [&'static str])` for builtins and `Plugin { dir, native }` for plugins. `has_view` checks the list, or `<view>.json`, or `native`. Each `modules/<id>/src/lib.rs` `assets()` returns `Assets::Names(VIEWS)`.
- `crates/mochi-core/src/assets.rs`: writes only `fonts/`, plugin view directories and override links.
- `crates/mochid/src/views_check.rs`: rewritten with a dev-dependency on `mochi-ui`; every name in every builtin's `VIEWS`, every contribution view and every `Screen` must be in `mochi_ui::registry().names()`, and the reverse. Before cutover a sibling test compares the registry with the `.qml` file stems minus each crate's `COMPONENTS` list; `mochi-ui --coverage` prints the same as a progress report.
- `crates/mochid/tests/common/mod.rs`: rename the fake. Tests keep playing the UI over the socket.
- One real-UI test, like `tests/record.rs`, starts `mochi-ui` on headless Sway and waits for `ui_connected` in `status`.
- Cosmetic: `crates/mochid/src/doctor.rs`, `crates/mochid/src/profile/mod.rs:110`, `modules/settings/src/about.rs`.
- Lock: `crates/mochi-lock/src/renderer.rs` and `modules/lock/src/screen.rs` start `mochi-ui --lock-face`, per the W0-H outcome.

## 5. Work breakdown

"Owns" means nobody else edits those files in that wave. QML line counts in brackets.

### Wave 0, foundations

| Unit | Order | Owns | Notes |
|---|---|---|---|
| W0-A Skeleton | first, alone | root `Cargo.toml`, `flake.nix` dev shell, `vendor/**`, all crate stubs (`crates/mochi-ui-kit` with every module file stubbed, `crates/mochi-ui-capture`, `modules/*/ui`, `examples/demo/ui`), `crates/mochi-ui/src/views.rs`, `tools/ui/*`, `docs/gpui-port/CONVENTIONS.md` | The four vendor patches. Tools: `session.sh` (headless Sway, two outputs), `mochi.sh qml\|gpui`, `shot.sh`, `compare.sh`, `as-quickshell.sh`. |
| W0-B Runtime core | after A | kit `daemon.rs`, `theme.rs`, `view.rs`, `registry.rs`, `motion.rs`, `ticker.rs`, `outputs.rs`, `payload.rs` | Unit tests feed recorded daemon lines. |
| W0-C Drawn controls [~1900] | after A, parallel | kit `symbol.rs`, `icons.rs`, `shapes.rs` (ExpressiveShape, IslandShape, Span, Bar), `wavy.rs`, `edge_light.rs`, `scroll.rs` (WheelScroll, ScrollFade), `rolling_text.rs`, `stacked_time.rs`, `clock_time.rs`, `rich_text.rs`, `gradient.rs` | |
| W0-D Interactive controls [~1500] | after A, parallel | kit `button.rs` (Button, IconButton, ActionButton, CopyButton), `slider.rs`, `switch.rs`, `segmented.rs`, `tile.rs`, `list_row.rs`, `small.rs` (Badge, SectionLabel, PanelHeader, ProgressBar, Credit), `text_field.rs` (TextField, TextArea), `zone_picker.rs`, `zones.rs`, `lists.rs` | Risky: text input with selection, clipboard and IME. |
| W0-E Shell windows [~2600] | after B, needs C's shapes | all of `crates/mochi-ui/src/` except `views.rs` | Risky: spring fidelity, layer changes, input regions. |
| W0-F Screencopy | after A, parallel | `crates/mochi-ui-capture/**`, kit `screencopy.rs` | Risky. |
| W0-G Reference port [~1050] | after B to E | `modules/idle/ui`, `modules/osd/ui`, `examples/demo/ui` | `Controls` exercises every control. Becomes the template in `CONVENTIONS.md`. |
| W0-H Lock face spike | after A, parallel | `docs/gpui-port/lock-spike.md` only | Risky. Run a GPUI window in `mochi-lock`'s private display with a software adapter (lavapipe, or wgpu GL on llvmpipe). Record whether it presents over `wl_shm`, and frame time at 4K. |

Gate: W0-G screenshots match, kit API frozen. After the gate, kit changes go only through the kit steward. Units file requests in `docs/gpui-port/requests/<unit>.md` and keep a local copy of the control meanwhile.

### Wave 1, parallel

Each unit owns `modules/<id>/ui/**` for its modules, nothing else.

| Unit | Modules [QML lines] | Risk |
|---|---|---|
| U1 | notifications [738], privacy [110], nightlight [31], power [144], brightness [133] | |
| U2 | media [1148] | Canvas in `Art.qml` |
| U3 | audio [739], bluetooth [466] | live meters via `on_live` |
| U4 | network [655], battery [491], updater [400] | |
| U5 | timer [705], notes [320], drop [373], workspaces [110] | |
| U6 | weather [1417] | Shapes with a gradient fill in `Hours.qml` |
| U7 | performance [1189] | Canvas graphs |
| U8 | clipboard [822], tray [591] | |
| U9 | launcher [334], emoji [631], auth [453] | text input, GridView |
| U10a | clock: Panel, Today, TodayWeather, World, Card, Page, Notice, Field, Inspired, Time.js [~1750] | |
| U10b | clock: Calendar, Focus, Stopwatch [~1520] (embeds `timer/Countdown` through the registry) | |
| U11 | colors [1431] | Risky: frozen overlay, multi-stop gradients |
| U12 | capture [1224] | Risky: frozen overlay, PPM save |
| U13 | share [605] | Risky: live copy, window capture, virtual screen |
| U14 | control-center [740], tour [570] | hosts other views |
| U-D | kit `declarative/**` | parallel with all of the above |

### Wave 2, parallel

| Unit | Owns | Risk |
|---|---|---|
| U15 | settings: Panel, Skeleton, Entry, Editor [1734] | |
| U16 | settings: Option, ColorPopover [1731] | desktop entries, font list |
| U17 | settings: Bento, Bubbles, About [2192] | |
| U18 | widgets: Desktop, Frame, Editing, Place.js, Preview, Analog, Calendar, Clock, World [1748] | the text halo (MultiEffect) is dropped |
| U19 | widgets: Drawer, Settings [1562] | |
| U20 | lock face: `crates/mochi-ui/src/lock_face.rs`, `modules/lock/ui` [569]; needs U18 and W0-H | Risky |
| U21 | `examples/plugins/pomodoro/views`, `examples/plugins/meteo/views`, `examples/python/hello/views`; needs U-D | |

### Final, serial

- **F1 Plugin framework:** `crates/mochi-plugins/src/{manifest.rs,ui_host.rs,install.rs}`, `crates/mochi-sdk`, `crates/mochid/src/plugins.rs`, `packaging/nix/{build-plugin.nix,hm-module.nix}`.
- **F2 Full-tour comparison pass** on both renderers. The user also checks on real Hyprland and niri.
- **F3 Cutover:** section 4.
- **F4 Cleanup:** delete `crates/mochi-core/qml`, every `modules/*/qml` and the example `qml` directories; remove Quickshell from `flake.nix`, `packaging/**`, `install.sh` and `.github/workflows/release.yml`; port `crates/mochi-core/tests/design.rs` to scan `modules/*/ui/src` for raw `px(` and color literals, keeping the `// design:` escape; rewrite `docs/views.md`, `docs/architecture.md`, `docs/protocol.md` wording and the book pages (`views.md`, `writing-plugins.md`, `plugin-manifest.md`, `sdk.md`, `custom-sdks.md`), plus `CHANGELOG.md`.

## 6. Definition of done and verification, per unit

1. `nix develop -c cargo build -p mochi-view-<id> -p mochi-ui` passes.
2. `nix develop -c cargo clippy -p mochi-view-<id> --all-targets -- -D warnings` passes.
3. Unit tests: every view's payload type parses a fixture copied from the module's `src/tour.rs` or its tests; every ported `.js` file (`Time.js`, `ColorMath.js`, `Place.js`, `Zones.js`, `Lists.js`, `Clock.js`) has tests with values computed from the original.
4. `mochi-ui --coverage <id>` lists every view as registered, and every other `.qml` file is in `COMPONENTS`.
5. Screenshots: `tools/ui/session.sh`, then `tools/ui/mochi.sh qml` and `tools/ui/mochi.sh gpui` in turn; drive each view with `mochi ipc tour start all` and `mochi ipc tour next`, or the module's own actions; `tools/ui/shot.sh <unit>/<view>-{qml,gpui}`, then `tools/ui/compare.sh`. Open both images; the report lists every visible difference. Cover the default theme, `anchor = "bottom"`, `mode = "notch"` for island views, and `motion.reduced = true`.
6. Interaction: `tools/ui/pointer.sh NAME click|move|press|release` and `wtype`. `MOCHI_UI_TRACE` must show the same `command` and `event` lines the QML source sends for that control.
7. Idle: with the view shown and nothing animating, `mochi profile 5` reports zero or near zero frames for the island and desktop surfaces.
8. `git diff --stat` touches only owned files, plus `docs/gpui-port/reports/<unit>.md` and `docs/gpui-port/requests/<unit>.md`.

Extra for W0-E: record island morphs in both renderers and compare settle time and overshoot. Test two outputs, an output hot-add, a daemon restart (reconnect) and a fullscreen window.

## 7. Conventions

- **Files.** `Foo.qml` becomes `src/foo.rs`. A view file has `struct Foo`, `impl MochiView for Foo`, `impl Render for Foo`, a `#[derive(Deserialize, Default)] #[serde(default)] struct Payload`, and `pub(crate) fn register(reg)`. Helper components are plain functions that return `impl IntoElement`, or `RenderOnce` structs.
- **Naming.** Module ids and view names stay exactly the same (`("media", "BubbleWide")`). Commands go through `daemon.command(module, action, args)` with string arguments.
- **Sizing.** Island and bubble views size from content and never read the island's size. Cards and pages fill the parent with flex.
- **Theme.** `let t = cx.theme();` then roles and scales only. No `px(13.)` or `rgb(..)` literals without a `// design:` comment. `Theme.duration(350)` becomes `t.duration(350)`.

| QML | GPUI |
|---|---|
| `Behavior on x` | `el.transition("x", value, t.fast, ease, \|el, v\| ...)` |
| `SpringAnimation` | `with_spring` with `t.island_spring()` |
| One-shot `SequentialAnimation` | `with_animations` |
| `Easing.OutCubic` | `kit::ease::out_cubic` |
| `Easing.BezierSpline` with `Theme.overshoot` | `t.overshoot()` |
| Looping or decorative animation | `Ticker` only |
| `Loader` | `Option<Entity<V>>` built on demand |
| `Loader` with a URL | `registry.build(...)` |
| `Repeater` | `.children(items.iter().map(..))` with ids from model keys |
| `ListView`, `GridView`, fixed row height | `uniform_list` |
| `ListView`, variable row height | `list` |
| `Flickable` | `kit::scroll_area()` (scroll handle, wheel smoothing, `ScrollFade`) |
| `Timer` | a `Task` held in the view, from `cx.spawn` and `background_executor().timer()` |
| `Connections { target: Daemon }` for `live` | `daemon.on_live(module, cx, ..)` |
| `states` | a Rust enum and `match` |
| `Canvas`, `Shape` | `canvas(..)` with `PathBuilder` |
| Rotation or scale | goes into the path, since divs have no transform |
| `MultiEffect`, `layer.effect` | box shadows where they fit, otherwise dropped and noted in the report |
| `RectangularShadow` | `.shadow(..)` |
| `Text.StyledText` | `kit::rich_text` (bold, italic, links, color) |
| `TextInput`, `TextEdit` | `kit::TextField`, `kit::TextArea` |
| `Keys.on*` | actions on a `key_context` |
| `focus: true` | take the view's `FocusHandle` in `new` |
| `Quickshell.iconPath` | `kit::icons::path(name)` |
| `Image` | `img(path)` with `.rounded(..)` |
| Clip | `overflow_hidden`, which is rectangular: keep content inside the radius by padding |

No `unwrap` on payload data. No `todo!()`.

## 8. Top risks and mitigations

1. **Lock face on a shm-only display.** W0-H decides early. If software wgpu works, run `mochi-ui --lock-face` with a forced software adapter and add lavapipe or llvmpipe as a dependency. If not, add `linux-dmabuf` to the private display, or keep Quickshell for the lock face only and track that as the last removal.
2. **Screencopy cost and coverage.** Shm copies of a 4K output at 60 fps for `share/Screen` are heavy. Use damage-based copies, a 30 fps cap and downscale for thumbnails. Window capture is Hyprland-only, as today.
3. **GPUI gaps** (transforms, rounded clip, gradient stops, text input, variable font axes). Kit workarounds in W0-C and W0-D. Check Inter Variable weights and the Material Symbols `FILL` axis in W0-C; if axes aren't supported, ship static font files.
4. **Vendor drift.** Keep patches small, documented, behind new methods only.
5. **Hidden surfaces and frames.** GPUI draws on frame callbacks, which compositors withhold under fullscreen windows. Layer changes commit outside the draw loop. Test on Sway in W0-E and on Hyprland by the user.
6. **Motion fidelity and idle cost.** Calibrate the spring once. Enforce `Ticker` for decorative motion. The DoD has an idle frame check.
7. **Native plugin views.** They need a toolchain, a long first build and repeated `[patch]` entries, and a panic in one view kills the whole UI. Mitigations: a cached target directory, the Nix `buildUi`, declarative views as the no-build path, and a crash marker naming the last view built so `mochi-ui` disables that plugin's native views after a crash loop.
8. **Parallel conflicts.** Pre-generated stubs, per-unit ownership, frozen kit API with a steward, no new dependencies in view crates, per-agent target directories.
9. **Compositor coverage.** Agents only have headless Sway. Blur, Hyprland's pointer-needs-keyboard rule for overlays, and niri need the user's pass in F2.
10. **Existing QML plugins break.** Say so in the changelog, detect it in `mochi plugins`, and give a migration page with the declarative format and the ported examples.
