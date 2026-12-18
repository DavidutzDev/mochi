# Merge 2: wave 1 and U-D into mochi-gpui

## What was merged

Each branch went in with `git merge --no-ff`, U-D first, then U1 to U14:

| Branch | Head | Merge commit |
|---|---|---|
| gpui/U-D (declarative views) | 5496830 | 509f872 |
| gpui/U1 (notifications, privacy, nightlight, power, brightness) | f3685e7 | 82da3ee |
| gpui/U2 (media) | 3d86c37 | ade3e2a |
| gpui/U3 (audio, bluetooth) | f308daa | 619ad48 |
| gpui/U4 (network, battery, updater) | b86da77 | a87cd5c |
| gpui/U5 (timer, notes, drop, workspaces) | a97898f | 375e365 |
| gpui/U6 (weather) | effb58a | b3b5cfb |
| gpui/U7 (performance) | cd0cc0f | 8d87d26 |
| gpui/U8 (clipboard, tray) | 43aeae2 | bf7a2e7 |
| gpui/U9 (launcher, emoji, auth) | 09eb3d1 | edb7d60 |
| gpui/U10a (clock: panel, today, world, card, page) | f7a7222 | e345ee3 |
| gpui/U10b (clock: calendar, focus, stopwatch) | 911541c | 419d9eb |
| gpui/U11 (colors) | 4f20182 | 07d3107 |
| gpui/U12 (capture) | 7efedc4 | c547268 |
| gpui/U13 (share) | 2c4c2ea | 7ec4874 |
| gpui/U14 (control center, tour) | 0d33eec | dab4f90 |

No merge stopped on a conflict. U10b was branched from U10a's early commits,
so the two never edited `modules/clock/ui/src/lib.rs` apart and git took
U10a's version, which already registers all twelve clock files. The only
file outside a unit's own tree was `Cargo.lock`, which U12 changed by adding
`wayland-client` and `wayland-protocols` to `mochi-view-capture`. Nothing
else touched it, so it needed no regeneration.

## Integration fixes

None were needed. The workspace built, clippy was clean and every test passed
right after the last merge.

## Checks

Run after the merges and again after the kit commits below:

- `cargo build --workspace` passes. The only warnings are the backend's own
  (`mochi-compositor`, `modules/clipboard`, `modules/nightlight`, `mochid`).
- `cargo clippy --no-deps -p mochi-ui -p mochi-ui-kit -p mochi-ui-capture`
  plus all 34 `mochi-view-*` crates, `--all-targets -- -D warnings`, is clean.
- `cargo test` over the same crates: 511 tests pass, none fail. The kit has
  145, mochi-ui 16, capture 13. `mochi-view-control-center` has no tests
  (U14 covered the tour only); `lock`, `settings` and `widgets` have none
  because they are wave 2.
- `cargo test -p mochid`, run with a scratch `XDG_RUNTIME_DIR` and a dead
  D-Bus address: 82 pass, 1 ignored.

## Coverage

`mochi-ui --coverage` after the merge: 130 of 151 views registered. Every
wave 1 module is complete:

| Module | Views | Module | Views |
|---|---|---|---|
| audio | 3/3 | network | 5/5 |
| auth | 1/1 | nightlight | 1/1 |
| battery | 4/4 | notes | 2/2 |
| bluetooth | 5/5 | notifications | 7/7 |
| brightness | 2/2 | osd | 5/5 |
| capture | 7/7 | performance | 7/7 |
| clipboard | 4/4 | power | 2/2 |
| clock | 8/8 | privacy | 2/2 |
| colors | 6/6 | share | 5/5 |
| control-center | 1/1 | timer | 9/9 |
| demo | 9/9 | tour | 6/6 |
| drop | 4/4 | tray | 3/3 |
| emoji | 1/1 | updater | 2/2 |
| idle | 1/1 | weather | 6/6 |
| launcher | 1/1 | workspaces | 1/1 |
| media | 7/7 | mochi | 3/3 |
| lock | 0/2 | settings | 0/9 |
| widgets | 0/10 | | |

The per-module listing has 127 ported, 20 components and 21 missing entries.
The 21 missing are all lock (Field, Notice), settings (9) and widgets (10),
which wave 2 ports. No module lists a registered view without a QML file.

## Kit requests handled

One commit per request, each pointing the units' code at the new kit item.

| Commit | Request | What changed |
|---|---|---|
| 50dab54 | View tooltips (W0-E 1, U1 1, U2 2, U3 2, U4 3, U5 1, U7 2, U8 1, U13) | `MochiView::tooltip()` with a `None` default, `AnyMochiView::tooltip(cx)`. The bubble host shows the view's text before the bubble's, as `Pill.qml` did, and DevBubble's special case is gone. Fifteen bubble views now return their text: privacy Dot, power Awake, media, bluetooth, network and battery Bubbles, timer Bubble and Wide, drop Progress, performance Bubble, clipboard Paused, tray Drawer and Pin, share Sharing, and capture Recording (which U12 had not written; added with a test). |
| 02f7977 | Build a registry view from a view crate (U5 3, U10b 1, U14 1) | `mochi_ui_kit::registry::{Views, build_view}`. mochi-ui re-exports them instead of defining its own. The control center's and the tour's `host` functions call it, so they now show the real views instead of "not ported". |
| 76a86c0 | U-D's three mochi-ui requests | `run_with` installs the declarative loader when there is a shell directory. A `view` node builds through `build_view` when no host is set. `mochi-ui --schema` prints the declarative schema. |
| a307552 | Re-export `Anchor` and `Mode` (U12 2, U14 3) | `mochi_ui_kit::theme::{Anchor, Area, Mode}`. The capture overlay's serde round trip and the tour's `!= Default::default()` became `t.anchor == Anchor::Bottom`. |
| d872635 | ListRow takes its click (U3 1) | `list_row` calls `cx.stop_propagation()` before a handler, as `Button` does. The three now redundant calls in audio's mixer and bluetooth's page are removed. |
| 26dffdf | SwitchRow as `Styled` (U1 2, U9 4) | `impl Styled for SwitchRow`, refined onto the row. The power page and the keyring choice in the auth prompt use `switch_row(..).w_full()` instead of building the row by hand. |
| 6eb68ae | Segmented follows its height (U1 3, U10a 2) | When the owner sets a pixel height, the track, pill and focus ring radii come from it. No unit code changed: power (52 px) and the clock page (36 px) already set `.h(px(..))`. |
| 95194df | A measuring element (U14 2, part of U6 2) | `mochi_ui_kit::measure::{Measure, measured}`, with `.notify(entity_id)` to redraw one view instead of the window. mochi-ui's `measured.rs` and U14's two copies are deleted. |

## Requests left for the kit steward

- **Pointer driver in `tools/ui`** (W0-D 4, U3 4, U8 3, U10a 3, U14 4). Five
  units asked. It needs a small `zwlr_virtual_pointer_v1` program, so a new
  binary and `wayland-protocols-wlr` in the workspace. Not a kit helper, so
  not done here. `fake.sh show --modal` (U10a 3) goes with it.
- **HTTP client for `img`** (U2 1): set `gpui_http_client` on the app in
  mochi-ui, which means a new dependency for mochi-ui.
- **Smooth image downscaling** (U2 3): vendor patch.
- **Letter spacing** (U3 3, U5 4): needs a text style field in the vendored
  gpui.
- **Color emoji fallback** (U9 1): vendor patch in `cosmic_text_system.rs`.
- **TextField** additions: read-only and a font family (U4 1), disabled and
  Submit modifiers (U9 5), placeholder size and hiding on focus (U11 1).
- **A monospace family in the theme** (U4 2).
- **ListRow** hover callback and file drag-out (U8 2, U9 3), which waits on
  W0-E's `DragOut`.
- **Scroll fades and wheel smoothing for `uniform_list`** (U9 2), and a fade
  on ZonePicker's list with `set_color` (U10a 1).
- **Kit text weights** (U9 6): list titles, headers, buttons and segmented
  labels draw heavier than QML. The performance step below shows it.
- **Qt-style bordered box** (U11 2): `framed(..)` lives in
  `modules/colors/ui/src/picked.rs`. Only colors uses it so far.
- **Logical output geometry in `Outputs`** (U12 1): capture binds
  `zxdg_output_manager_v1` itself. Colors and share will need the same.
- **Hyprland IPC module** (U13): only share has a copy.
- **Widget variant, settings and instance** (U5 2, U6 1, U7 1): the units
  read them from the payload today. Decide with U18 between merging them into
  the payload and a `ViewInit` field.
- **`Room` and `text_width`** (U6 2): only weather uses them. The size probe
  differs from `Measure` (it fills its parent), so it stays local until a
  second user appears.
- **U10b's Focus tab** still keeps a local copy of the countdown reading. It
  could now embed `timer/Countdown` through `build_view`, but it needs the
  countdown's progress for its ring, which a registry view can't hand back.
- **U-D:** gpui `test-support` as a kit dev-dependency (optional), and the
  plugin asset writer (F1).

## End-to-end run

Session `merge2` on headless Sway, `tools/ui/mochi.sh merge2 gpui`, then
`mochi ipc tour start all` and `mochi ipc tour next`. Every step drew a
ported view: the island's own steps, the launcher, clipboard, mixer, weather
page, power page, performance page, Bluetooth card, notifications,
brightness, reminders, colors, updater notice, and the idle island with the
timer and network bubbles at the end. The top bar reads "not ported:
widgets/Desktop", which is wave 2.

Screenshots in `/tmp/mg-shots/merge2/`:

- `tourA-1.png` welcome, `tourA-4.png` colors, `tourA-7.png` clock,
  `tourA-10.png` tray with its drawer bubble, `tourA-13.png` launcher
  prefixes, `tourA-16.png` clipboard pins.
- `tour-00.png` mixer, `tour-8.png` performance, `tour-13.png` brightness
  OSD, `tour-18.png` reminder, `tour-24.png` colors, `tour-30.png` updater,
  `tour-38.png` the idle island after the tour.
- `weather-qml.png` and `weather-gpui-settled.png`: the weather page step in
  both renderers. They match in layout and content. The GPUI text is a little
  heavier (U9 6).
- `perf-qml.png` and `after-next.png`: the performance step. Same layout,
  same heavier GPUI text.
- `tour-3.png` caught the weather step mid-morph, with the page clipped at
  both sides. Steps advance on their own, so a screenshot 1.2 s after `next`
  can land in a transition. `weather-gpui-settled.png`, taken 2.5 s in, has
  no clipping.
- `weather-gpui.png` landed on the power page step instead. It shows the
  styled SwitchRow at full width and the 52 px segmented control with round
  ends.

Not checked here: bubble tooltips and clicks, since headless Sway has no
pointer (see the pointer driver request).

`tools/ui/mochi.sh` printed "mochid exited" on its first start although
mochid kept running. Its readiness loop can read `/proc/$pid/cmdline` before
`setsid` has exec'd mochid. The session worked; W0-A's script may want a
retry there.

## Housekeeping

- The session's mochid and Sway were stopped by their recorded PIDs.
- The 16 worktrees under `/home/davidutz/personal/mochi-gpui-wt/` are removed
  along with their target directories. The `gpui/U*` branches are kept.
- `/home/davidutz/personal/mochi-gpui/target` holds a full debug build and
  test build of the workspace.
