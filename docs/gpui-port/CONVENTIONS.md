# GPUI port conventions

Read `PLAN.md` first. This file is what every unit follows while porting:
where code goes, who owns what, how to build, run and screenshot, and where
reports go.

## Layout and ownership

| Path | What | Owner |
|---|---|---|
| root `Cargo.toml`, `Cargo.lock`, `flake.nix` | workspace, dependencies, dev shell | W0-A, then the kit steward |
| `vendor/**` | patched gpui copies, listed in `vendor/PATCHES.md` | W0-A, then the kit steward |
| `crates/mochi-ui-kit/src/<file>.rs` | the kit, one file per area | the W0 unit named in `PLAN.md` section 5, then the kit steward |
| `crates/mochi-ui-kit/src/lib.rs`, `view.rs` and `registry.rs` signatures | the shared types | frozen: W0-B fills bodies only |
| `crates/mochi-ui-capture/**` | screencopy | W0-F |
| `crates/mochi-ui/src/views.rs`, `coverage.rs`, `build.rs` | registration of every view crate, `--coverage` | W0-A |
| the rest of `crates/mochi-ui/src/` | shell windows, `mochi` module views | W0-E |
| `modules/<id>/ui/**` | the module's views, crate `mochi-view-<id>` | the unit that ports `<id>` |
| `examples/demo/ui/**` | demo views | W0-G |
| `tools/ui/**` | session, run, screenshot and compare scripts | W0-A |

Rules:

- Edit only what your unit owns, plus `docs/gpui-port/reports/<unit>.md` and
  `docs/gpui-port/requests/<unit>.md`.
- Never edit a `lib.rs` of a view crate or `crates/mochi-ui/src/views.rs`
  except to fill in `COMPONENTS` in your own crate's `lib.rs`. Each QML file
  already has its `src/<snake_case>.rs` with `pub(crate) fn register`.
- No new dependencies. A view crate uses `anyhow`, `gpui`, `jiff`, `log`,
  `mochi-ui-kit`, `serde` and `serde_json`, all declared. If you need more,
  write a request.
- Backend code (`crates/mochid`, `crates/mochi-core`, `modules/*/src`) does not
  change during the waves.
- Need a kit change? Write `docs/gpui-port/requests/<unit>.md` (what, why,
  the signature you want) and keep a local copy of the control in your crate
  meanwhile.

## Files and naming

- `Foo.qml` becomes `src/foo.rs`. A view file has `struct Foo`,
  `impl MochiView for Foo`, `impl Render for Foo`, a
  `#[derive(Deserialize, Default)] #[serde(default)] struct Payload`, and
  `pub(crate) fn register(reg: &mut Registry)` that calls
  `reg.register::<Foo>(MODULE, "Foo")`.
- A `.qml` file that is a helper component, not a view the daemon names, stays
  a module with plain functions that return `impl IntoElement` or `RenderOnce`
  structs. Its stem goes into the crate's `COMPONENTS` so `--coverage` doesn't
  count it as a missing view. Its `register` stays empty.
- `.js` helpers (`Time.js`, `ColorMath.js`, `Place.js`) are modules of plain
  functions, with unit tests whose values come from the original.
- Module ids and view names stay exactly the same: `("media", "BubbleWide")`.
- Commands go through `daemon.command(module, action, args)` with string
  arguments.

## Sizing, theme and motion

- Island and bubble views size from their content and never read the island's
  size. Cards and pages fill the parent with flex.
- `let t = cx.theme();` then roles and scales only. No `px(13.)` or `rgb(..)`
  literals without a `// design:` comment that says why. `Theme.duration(350)`
  becomes `t.duration(350)`.

| QML | GPUI |
|---|---|
| `Behavior on x` | `el.transition("x", value, t.fast, ease, \|el, v\| ...)` |
| `SpringAnimation` | `with_spring` with `t.island_spring()` |
| One-shot `SequentialAnimation` | `with_animations` |
| `Easing.OutCubic` | `kit::ease::out_cubic` |
| `Easing.BezierSpline` with `Theme.overshoot` | `t.overshoot()` |
| Looping or decorative animation | `Ticker` only, never `request_animation_frame` |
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

No `unwrap` on payload data. No `todo!()` or `unimplemented!()`. A view that
isn't ported yet shows "not ported: module/View" in debug builds through the
registry, so hosts can be ported first.

## Building

There is no cargo outside the dev shell. Each agent works in its own git
worktree with its own target directory:

```sh
cd <your worktree>
export CARGO_TARGET_DIR=$PWD/target          # never share one between agents
git add -N <new files>                       # flakes only see tracked files
nix develop -c cargo build -p mochi-view-<id> -p mochi-ui
nix develop -c cargo clippy --no-deps -p mochi-view-<id> --all-targets -- -D warnings
nix develop -c cargo test -p mochi-view-<id>
nix develop -c cargo build -p mochid -p mochi   # for tools/ui/mochi.sh
```

Use `--no-deps` with clippy: the backend crates have warnings of their own
that newer clippy versions flag, and they are not yours to fix.

`mochi-ui --coverage` prints, per module, how many QML views have a
registered GPUI view; `mochi-ui --coverage <id>` lists them one by one
(ported, missing, component, and registered views with no QML file).

## Running and screenshots: tools/ui

All scripts re-run themselves inside the dev shell when needed. A session
named `NAME` lives entirely in `/tmp/mg-NAME` (runtime dir, config, data,
state, cache, `HOME`, a dead D-Bus address), so nothing reaches the user's
session, compositor or own mochid. Keep `NAME` short (a unit id like `u3`).

```sh
tools/ui/session.sh u3                 # headless Sway: HEADLESS-1 1600x900, HEADLESS-2 1280x720
. /tmp/mg-u3/env                       # for mochi, swaymsg, grim by hand
tools/ui/mochi.sh u3 qml               # mochid --no-dev with Quickshell; prints its PID
target/debug/mochi ipc tour start all  # drive views (with the env sourced)
target/debug/mochi ipc tour next
tools/ui/shot.sh u3 u3/volume-qml      # -> /tmp/mg-shots/u3/volume-qml.png (HEADLESS-1)
tools/ui/shot.sh u3 u3/volume-qml-2 HEADLESS-2
tools/ui/mochi.sh u3 gpui              # the same, with mochi-ui through as-quickshell.sh
tools/ui/shot.sh u3 u3/volume-gpui
tools/ui/compare.sh /tmp/mg-shots/u3/volume-qml.png /tmp/mg-shots/u3/volume-gpui.png
tools/ui/mochi.sh u3 stop
tools/ui/session.sh u3 down            # stops its mochid and Sway, by recorded PID only
```

- Extra arguments after `qml` or `gpui` go to mochid, e.g.
  `tools/ui/mochi.sh u3 gpui --modules audio,osd`.
- mochid's log, with Quickshell's or mochi-ui's lines in it, is
  `/tmp/mg-NAME/mochid.log`.
- Pointer input: `tools/ui/pointer.sh NAME start` once per session, then
  `pointer.sh NAME click X Y` (also `move`, `dclick`, `press`, `release`,
  `wheel N`, `scroll DY`), in the output's logical pixels. `swaymsg seat
  seat0 cursor` reaches no client on headless Sway.
- Keys: show the view with `tools/ui/fake.sh NAME show --modal MODULE VIEW`
  so it takes the keyboard, then `wtype -s 300 text` or
  `wtype -s 300 -k Return`.
- `MOCHI_UI_TRACE=<file>` (set before `mochi.sh`) logs every line mochi-ui
  sends.
- Screenshots and recordings stay under `/tmp/mg-shots/<unit>/`, never in the
  repository; the scripts refuse a path inside it. Look at every screenshot
  with an image viewer or your Read tool: a build that compiles is not proof a
  view looks right.

Process safety: never kill by name (no `pkill`, `killall`), never
`systemctl --user`, never `dbus-daemon --session`. Stop only the PIDs you
started; the scripts record theirs in `/tmp/mg-NAME/*.pid`. Any `mochi` CLI
call needs the session's env (`XDG_RUNTIME_DIR` or `MOCHI_SOCKET`), or it
talks to the user's own daemon.

## Reports and requests

- `docs/gpui-port/reports/<unit>.md`: what was done, every visible difference
  from QML with the screenshot paths, what is left, and the kit changes you
  asked for.
- `docs/gpui-port/requests/<unit>.md`: kit or vendor changes you need, one
  section each, with the signature you want and why.

## Commits

Small and coherent, on your own branch. The message is one sentence about the
effect, like the existing `git log`. No co-author or AI attribution lines. Do
not push, and do not merge into `mochi-gpui` yourself.

## Template

`modules/idle/ui`, `modules/osd/ui` and `examples/demo/ui` are the model for
every other module. Copy their shape.

- Payload. A `#[derive(Deserialize, Default)] #[serde(default)] struct Payload`
  per view, read with `payload(value)` in `new` and again in `set_payload`,
  which ends in `cx.notify()`. A test parses the payload the backend or tour
  step sends (`osd/ui/src/volume.rs`).
- Register. Each file ends with `pub(crate) fn register(reg)` that calls
  `reg.register::<View>(MODULE, "View")`.
- Commands. `cx.daemon().command(module, action, [args])` with string
  arguments (`osd/ui/src/volume.rs`, scrolling changes the volume).
- Live values. `Daemon::watch_state("audio", cx)` in `new`, then
  `cx.daemon().state("audio")` in `render`.
- Ticker. A view with looping motion (the wave, the edge light) keeps a
  `Ticker`, calls `set_running(..)` in `render` and passes `ticker.now(cx)` to
  the control (`examples/demo/ui/src/controls.rs`). Clocks use
  `clock_time::tick_on_turn` or `tick` and keep the returned `Task`
  (`idle/ui/src/pill.rs`).
- Transitions. Kit controls animate themselves (`rolling_text`,
  `progress_bar`, `edge_light`). Give them a stable id and change only the
  value.
- Lists. Fixed rows are plain `.children(iter.map(..))` with ids from the
  index or model key, inside `scroll_area` when they can overflow
  (`controls.rs`). A scroll area's children must be `flex_none`, or they
  shrink when the content is taller than the box.
- Handlers. Click handlers on a view use `cx.listener(..)`. Handlers that get
  a value (`on_moved`, `on_toggle`, `on_pick`) clone `cx.entity()` and call
  `update` (the `edit` helper in `controls.rs`).
- Design numbers. A QML literal with no theme role stays as a literal with a
  `// design:` comment naming the QML file.
