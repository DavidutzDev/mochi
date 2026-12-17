# W0-B Runtime core: report

## Done

All in `crates/mochi-ui-kit/src/`, with `Daemon.qml`, `Theme.qml`,
`Ticker.qml`, `Pulse.qml` and `Fonts.qml` ported message by message and
property by property.

- **`daemon.rs`**: the client. A thread named `mochi-daemon` connects to
  `$MOCHI_SOCKET`, writes `hello` with role `ui`, parses each line on the
  thread and hands it to the foreground through `async_channel`. It retries
  every 500 ms while disconnected. Every incoming type in `Daemon.qml` is
  handled the same way: `hello` (API mismatch warning, `ready`),
  `reload_views`, `modules`, `contributions`, `state`, `live`, `present` (by
  `output`, `""` for every output), `bubbles` (with `arrangements` by area and
  `tooltip_ms`), `theme`, `covered`, `profiling`, `ok` and `output` (ignored),
  `error` (logged), and anything else (warned as unknown). A disconnect clears
  `ready`, `covered_outputs`, `covered_desktops` and `profiling` only.
  - Reads: `cx.daemon()` (`DaemonExt`) then `ready`, `version`, `modules`,
    `has_module`, `contributions`, `offered` (sorted by `order`), `state`,
    `activity_for` (`activities[output] ?? activities[""]`, null falling back
    too), `activities`, `focused_output`, `pointed_output`, `profiling`,
    `covered_outputs`, `covered_desktops`, `shows(&WindowInfo)`, `bubbles`,
    `overflow`, `bubble_stack`, `arrangements`, `arrangement(area)`,
    `bubble_tooltip_ms`, `theme_tokens`, `summary`. `Daemon::screens(cx)`,
    `Daemon::virtual_screens(cx)` and `Daemon::is_virtual(name)` go through
    `outputs.rs`.
  - Watching: `Daemon::watch_session`, `watch_state(module)`,
    `watch_activity(output)` (that output's slot and `""`), `watch_bubbles`,
    `on_live(module, cx, f)`, and for code outside views `Daemon::subscribe`
    (`DaemonEvent::{Connected, Ready, Disconnected, ReloadViews}`),
    `observe_session`, `observe_activity`, `observe_bubbles`.
  - Writes: `event(kind)` (focused, then pointed, then the first output with
    an activity, as QML), `event_for`, `outside_click`, `pass_on`,
    `bubble_click`, `overflow_click`, `command(module, action, args)`,
    `send(&ClientMessage)` for `frames` and `profile`. Dropped while
    disconnected, as QML does.
  - Set by the shell windows: `Daemon::set_focused_output`,
    `set_pointed_output`, and `release_focused_output(name)` /
    `release_pointed_output(name)` for QML's "clear it if it's still mine".
  - `MOCHI_UI_TRACE=<file>` appends every line sent, `hello` included.
  - `reload_views` emits `DaemonEvent::ReloadViews`, then drops the socket so
    the thread connects again at once and says hello within the daemon's
    handshake deadline.
- **`theme.rs`**: the `Theme` global with every `Theme.qml` property in snake
  case (`move` is `move_`), fallbacks equal to `Theme.qml`'s, colors parsed
  in Qt's `#aarrggbb` order. `cx.theme()` (`ActiveTheme`). `duration(ms)`,
  `overshoot()` and `overshoot_points()`, `island_spring()`. `theme::init`
  loads `<shell_dir>/fonts/*.ttf|otf` with `add_fonts` and finds their family
  names (`Inter Variable`, `Material Symbols Rounded` on the session I ran).
  `theme::set_tokens` (called by the daemon client) rebuilds the theme, sets
  gpui's `reduce_motion` from `motion.reduced` and refreshes every window.
  `Fonts` ports `Fonts.qml`: `families`, `refresh`, `has`, `search`.
- **`motion.rs`**: `el.transition(id, value, duration, easing, |el, v| ..)`
  replaces `Behavior on`: it eases from what it shows now to each new value,
  keeps its state in keyed element state, and requests frames only while it
  runs. `Lerp` for `f32`, `f64`, `Pixels`, `Hsla` and `Rgba` (through RGBA,
  as Qt's `ColorAnimation`), `Point<Pixels>`, `Size<Pixels>`. `ease::{linear,
  out_cubic, in_out_sine, out_quint, out_back, in_back, cubic_bezier}`: every
  easing type the QML tree uses.
- **`ticker.rs`**: `Ticker` and the shared 33 ms pulse. `set_running(bool,
  cx)`, `running()`, `now(cx)` in epoch milliseconds like `Date.now()`. The
  pulse task runs only while a ticker runs, and each beat notifies the views
  whose tickers run, once each. A dropped ticker stops counting by itself.
- **`outputs.rs`**: `Outputs` global kept current with `observe_displays`;
  `names`, `screens`, `virtual_screens`, `display(name)`, `watch`,
  `on_change`, `is_virtual`.
- **`payload.rs`**: `payload::<T>(&Value)` and `payload_or_default`. `null`
  gives the default; a field of the wrong type keeps its default while the
  other fields still parse, as `payload?.x ?? default` does per field. Each
  mismatch is logged once per type and field.
- **`registry.rs`** bodies: `set_declarative(loader)` with `DeclarativeLoad
  {Missing, Loaded, Failed}` for U-D (a failure logs `could not load
  <module>/<view>, trying the builtin` and falls through), and plugin overrides
  apply only while `Daemon.modules` has the plugin unless a filter is set.
- **`lib.rs`**: re-exports only: `Daemon`, `DaemonExt`, `TransitionExt`,
  `ease`, `payload`, `ActiveTheme`, `Theme`, `Ticker`, `DeclarativeLoad`.
- **`crates/mochi-ui/src/lib.rs`** `run_with`: calls `theme::init`,
  `outputs::init`, `daemon::connect`, and logs the daemon's state (session at
  info, island and bubbles at debug). Nothing else in W0-E's files.
- **`crates/mochi-ui/examples/runtime_core.rs`**: a probe window that uses all
  of the above on a live session.

## Verified

- `cargo test -p mochi-ui-kit`: 33 tests. The daemon tests replay
  `src/daemon/fixtures/session.jsonl`, 68 lines a real mochid 0.4.8 sent a
  UI-role client (a perl recorder) on `tools/ui/session.sh` while I ran
  `mochi ipc tour start all`, two `tour next`, the launcher and
  `mochi profile 2`. States over 3 KB and all but 12 contributions are
  trimmed; paths and a VPN name are replaced. Other tests: unknown versus
  malformed lines, `present` fallbacks, disconnect, event routing, `shows`,
  bubbles, wire format of every message the UI sends, the reader thread on a
  socket pair (hello, lines, drop, restart), the trace file, theme fallbacks
  and tokens, reduced motion, colors, the spring, easing values, transitions,
  payload salvage, font search.
- `cargo clippy --no-deps -p mochi-ui-kit -p mochi-ui --all-targets -- -D
  warnings`: clean.
- `tools/ui/mochi.sh w0b gpui`: mochi-ui says hello, `mochi status` reports
  `ui: connected`, and mochid no longer restarts it. Its log:
  `mochid 0.4.8 said hello`, then `daemon: ready, 30 modules, 92
  contributions, 20 states, activities {"HEADLESS-1": idle/Pill, ...}`.
- The probe on HEADLESS-1 and HEADLESS-2, screenshots in `/tmp/mg-shots/W0-B/`:
  - `probe-2s-crop.png`: the daemon's state, every color role (border and
    shadow are the tour's orange `#cc..` and `#80..`, read alpha first), the
    Inter Variable text, a Material Symbols ligature, the eased bar mid-move,
    the ticker's dots.
  - `probe-strips.png`: the bar at both ends and mid-overshoot over 2.6 s to
    11 s, and the dots moving.
  - `probe-after-restart-crop.png`: after `mochi.sh w0b stop` and a new
    mochid, the probe printed `Disconnected`, `Connected`, `Ready`, and shows
    the new daemon's state and default theme.
  - Renders per second: 27 to 30 while the ticker runs, 2 while the window
    says it is hidden (the probe's own once-a-second notifies), and the
    ticker count drops to 0 then back to 1.
  - `command nope x` came back as `WARN unknown_module: no module "nope" is
    enabled ...`.

## Differences from QML and the plan

- **State lives in the `Daemon` global as plain data (`DaemonState`), and
  entities are only invalidation signals**, one per watched piece (session,
  each module's state, each output's activity, bubbles), made on first watch.
  The plan had the data inside `Entity<ModuleState>` and so on; this way
  views read without `entity.read(cx)` and the whole state is unit-tested
  without a gpui test context. The granularity is the plan's.
- `event`, `event_for` and `outside_click` take `mochi_protocol::EventKind`
  and `Click`, not strings. `command` takes any `IntoIterator` of strings.
- `overshoot()` under reduced motion is QML's standard curve
  `(0.2, 0, 0, 1)`, not linear as the plan says. Every duration is 0 then
  anyway.
- `island_spring()` converts Qt's per-16 ms `spring` and `damping` exactly:
  the continuous spring has the same per-step eigenvalues (stiffness about
  303 and damping 24.1 for the defaults, not the naive 250 and 20). Peak and
  settle step match Qt's within 2 % and 3 steps for four settings (test
  `the_island_spring_follows_qt_s`). Qt kicks the velocity on its first
  step, so the curves sit a fraction of a step apart. Under reduced motion
  Qt's `spring 100, damping 1` actually rings for a few frames; the kit gives
  a critically damped spring that settles in a frame, and gpui's
  `reduce_motion` snaps it anyway. W0-E still calibrates against recordings.
- `present`'s `resting` is ignored, as in QML (mochid always sends `None`).
- `status` and `actions` are warned as unknown types, as QML's `default`.
- `theme` parses with `mochi_protocol::Theme`, which denies unknown fields: a
  token this build doesn't know makes the line malformed and keeps the
  previous theme, where QML would read the known ones. The version check
  keeps daemon and UI on the same release, so this only matters for a
  hand-run mochi-ui.
- The `Ticker` method is `set_running(bool, cx)`; `running()` is the getter.
- `Fonts` lists what gpui's text system reports, the platform's families plus
  those added from the shell directory, not Qt's.
- With no `$MOCHI_SOCKET` the client logs an error and stays unconnected, as
  QML's empty socket path does; it never falls back to the user's own socket.

## Left

- Reloading declarative views on `DaemonEvent::ReloadViews` is for whoever
  installs the loader (U-D, wired by W0-E). The reconnect half is done.
- `reload_views` was only exercised in unit tests (a restart on a socket
  pair): triggering it live needs a plugin install mid-session.
- Transitions and the ticker under `motion.reduced = true` are unit-tested,
  not screenshotted.
- The idle frame check (`mochi profile 5`) needs W0-E's windows and
  `frame_counter.rs`.

## Notes for other units

- W0-E: open windows only after `theme::init`, `outputs::init` and
  `daemon::connect` (already in `run_with`). Use `Daemon::set_focused_output`
  and `release_focused_output` from the island window, `set_pointed_output`
  and `release_pointed_output` from `Island`, and `Daemon::subscribe` for
  `ReloadViews`. `Outputs::display(name)` finds a display by name.
- View units: `Daemon::watch_state(module, cx)` in `new`, then read
  `payload::payload_or_default(cx.daemon().state(module))` in `render`.
- `tools/ui/lib.sh` `pid_is` pipes `tr` into `grep -q` under `pipefail`: when
  grep exits early, `tr` dies of SIGPIPE and the check fails, so `mochi.sh`
  sometimes prints `mochid exited` for a mochid that runs (it did once here).
  Filed in `requests/W0-B.md`.
