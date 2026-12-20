# Gate: final check of mochi-gpui

I checked the branch against the running program, not against the earlier
reports. The Nix package builds and runs mochi-ui from a clean environment,
every tour step draws, and the supervisor, outputs, plugins and lock face work
on headless Sway. The first Nix build failed on a flaky test. I fixed that and
three smaller problems. One plugin problem is only partly fixed; it is listed
under "What is left".

Start: `d1052c8`. Five commits on top:

| Commit | Effect |
| --- | --- |
| acebabf | The mochi-ui version test waits out ETXTBSY on its fake script. The first `nix build .#mochi` failed there (`check_version(fake("same", ...)).is_ok()`): another test's forked child still held the just-written script open. It passed 15 times in a row in the dev shell, so it only shows under load. The assertion now prints the error. |
| 570fc0d | When the plugins' host exits 5 times in 30 s, the supervisor runs the stock mochi-ui instead of giving up. Before, a broken host left the session with no UI at all (seen below). Test: `a_host_that_keeps_exiting_gives_way_to_the_program`. It fails without the change. |
| 41ecea9 | `Color::qml()` in the colors module is now `Color::swatch()`. A dead `shared::set` in the settings view crate is removed (it was marked `allow(dead_code) // for Option.qml`). |
| 87b0981 | The tour's `widget` steps are their given size. Before, the clock widget step drew `18:10:22` at about 13 px in the corner of an empty frame, because `container_query` saw no definite height. Cards keep `min_h`. |
| 3fc61c0 | `native-views.md` documents the host fallback and the NixOS limit below. |

## How it was checked

### Build, tests, lint, history

- `nix build .#mochi` from a clean tree: failed once (above). After acebabf it
  builds: `/nix/store/9c3sgmhb8a03k92bpcv3ivva7k6a8k90-mochi-0.4.8`. With
  570fc0d and 87b0981 it is `/nix/store/ssh2vvh28rffmgkk7h84i3sanhbc8xyp-mochi-0.4.8`.
  Both check phases reported 165 test binaries ok. `bin/` has `mochi`,
  `mochid`, `mochi-ui` (71 MB), `mochi-lock`, `mochi-askpass` and
  `mochi-share-picker`. `share/mochi/fonts` has 4 links. `find -L` finds no
  `.qml` file.
- `nix develop -c cargo build --workspace`: passes. The only warnings are the
  4 `AsyncFd::new` deprecations, which main has too.
- `cargo clippy --workspace --exclude mochi-protocol --no-deps --all-targets
  -- -D warnings -A deprecated`: clean, also after my commits.
  `-p mochi-protocol` alone: clean. Without `-A deprecated`, mochid still
  fails on main's `AsyncFd::new`.
- `cargo test --workspace` (scratch `XDG_RUNTIME_DIR`, dead session and system
  buses): 1546 passed before my commits and 1547 after, 0 failed, 20 ignored.
  The final run of `-p mochi-ui -p mochi-ui-kit -p mochi-core -p mochid` plus
  the three crates I touched: 502 passed, 0 failed.
- `git log main..HEAD` has no Co-Authored-By, Claude or "Generated with"
  line. The one Co-Authored-By in the history is c72adff, which is already in
  main.

### QML and Quickshell references

`git grep -i -E 'quickshell|\.qml\b|\bqml\b'` outside `docs/gpui-port` and
`CHANGELOG.md` finds 1012 lines. None of them loads or runs QML:

- 949 are in `.rs` files. 788 are `//` comments that name the QML file a piece
  was ported from, and 129 are `// design:` notes like `Slider.qml's
  implicitWidth`. F4 kept these on purpose.
- About 30 are compatibility code on purpose: mochid's hidden `--quickshell`
  flag, mochi-lock's `quickshell` serde alias and its refusal to run a program
  named quickshell, the manifest's `qml/` fallback with its migration note,
  and the asset writer and lock tests that check old `shell.qml` files get
  deleted.
- `TODO.md` (40, the user's plan file), `docs/spike.md` (14, the spike
  record), `vendor/PATCHES.md` (2, history of the weight mapping),
  `packaging/nix/package-bin.nix` (2, a message for releases up to 0.4.8),
  `modules/capture/ui/Cargo.toml` (1 comment), the README credit and two book
  migration notes.

Decide whether the provenance comments stay. Rewriting about 900 comments by
hand was out of scope for this step.

### Running the built package

Session `gate` (tools/ui, headless Sway, HEADLESS-1 1600x900 and HEADLESS-2
1280x720). The built `mochid --no-dev` ran with `env -i`,
`PATH=/run/current-system/sw/bin`, dead session and system buses, and
`MOCHI_UI_TRACE`. Script: `/tmp/mg-gate-scripts/run-built.sh`. Screenshots are
in `/tmp/mg-shots/Gate/`. I looked at each one listed here.

- **Idle island** (`idle-1.png`, `idle-2.png`): the pill with the clock on
  both outputs. mochi-ui chose the NVIDIA card (Vulkan) and loaded Inter and
  Material Symbols from the package.
- **Tour** (`tour-00` to `tour-60`, sheets `sheets/a-*.png`, `sheets/b-*.png`):
  `mochi ipc tour start all` and 54 `next`s. Every step from 1/54 to 54/54
  drew a view, on both outputs. That covers island chips, the control center,
  launcher, prefixes, clock panel, clipboard, mixer, emoji, night light,
  weather (island and page), drop, power, network, bluetooth, performance,
  notifications with replies, missed bubble, volume and brightness OSD, now
  playing, music bubble, battery, privacy, reminders, widgets, to-do,
  screenshot, recording, share picker, colors (picked and page), settings
  (themes, layout preview, Bento, About), update, and the lock, auth and timer
  steps. Bug found: the widgets step (fixed in 87b0981, `crop-38.png` before,
  `crop-widget-fixed.png` after). The performance graphs fill only the right
  edge (`crop-27.png`). That is intended: 8 made-up samples in Graph.qml's 59
  slots.
- **Bubbles**: stacked and music bubbles in the tour. Hello's `.json` bubble
  ("1") and pomodoro's bubble in `sheets/plugins.png`.
- **Desktop widgets** (`desktop-1.png`, `desktop-2.png`): digital, analog,
  calendar and to-do on HEADLESS-1, stacked on HEADLESS-2, added with `mochi
  ipc widgets add`. All draw at their size.
- **Clicks through the pointer driver**: a click on the island sent
  `{"type":"event","activity":1,"kind":"click","output":"HEADLESS-1"}`. A click on
  the night light tile sent
  `{"type":"command","module":"nightlight","action":"toggle","args":[]}`, which
  matches `Card.qml` on main. The settings gear sent
  `{"type":"command","module":"settings","action":"open","args":[]}`, which
  matches `ControlCenter.qml` on the home page. The settings panel opened
  (`settings.png`).
- **Supervisor restart**: `kill` of my mochi-ui (PID 670033). mochid logged
  `the UI exited status=signal: 15`. A new mochi-ui (682918) started 0.25 s
  later, said hello, and redrew the widgets and the open control center
  (`sheets/restarted.png`).
- **Output hot-add**: `swaymsg create_output` made HEADLESS-3. mochi-ui logged
  `opening the island on HEADLESS-3` and drew the pill there (`hotadd-3.png`).
  After `output HEADLESS-3 unplug` the same mochi-ui kept running, and
  `mochi status` listed two outputs.
- **Idle CPU**: with only the pill, mochi-ui used 3 ticks in 10 s (0.3 %).
  `mochi profile 5` reported 0 fps on all four surfaces, UI CPU 0.2 to 0.3 %,
  UI memory 245 MB. With five widgets it used 9 ticks in 20 s. The profile
  showed 0 fps except one second of 10 fps on HEADLESS-1's desktop, which was
  the minute turning over.
- **Plugins** (`examples/python/hello` and `examples/plugins/pomodoro` as
  `path:` sources). I ran `MOCHI_SOURCE=<checkout> MOCHI_UI_PROFILE=dev mochi
  plugins install --yes` from the built CLI inside the dev shell. It built the
  host in 1 min 38 s and reloaded mochid.
  - The first run of that host from the clean environment panicked: `failed to
    connect to Wayland compositor: The wayland library could not be loaded`.
    The host is a plain cargo build with no RUNPATH. Before 570fc0d, mochid
    then logged `the UI exited 5 times in 30s, giving up` and the session had
    no UI. With 570fc0d it logs `the plugins' host exited 5 times in 30s;
    running <store>/bin/mochi-ui without their native views`. The stock UI
    then draws pomodoro's `.json` bubble (`crop-pomo-json.png`).
  - With the dev shell's `LD_LIBRARY_PATH` given to mochid, as on a distro
    with libraries in `/usr/lib`, the host ran. It logged `native plugin view
    pomodoro/Bubble|Card|Done`. Hello's `.json` island text and bubble drew,
    as did pomodoro's native bubble and control center card
    (`cc-plugins.png`). A click on the native pause button sent
    `{"type":"command","module":"pomodoro","action":"pause","args":[]}`, and
    `mochi ipc pomodoro status` said `focus 0:45 left, paused`
    (`crop-paused.png`).
- **Lock face** in a separate session, `gatelock`, so the locked Sway could be
  thrown away. Modules were idle, osd, lock, widgets, weather, battery and
  media. `mochi ipc lock lock` started `<store>/bin/mochi-lock`, which started
  `<store>/bin/mochi-ui --lock-face`. The renderer log shows lavapipe chosen
  ("llvmpipe (LLVM 21.1.8) Vulkan") and `mochid 0.4.8 said hello`. `mochi ipc
  lock status` said `locked`. Both monitors show the stacked clock, the
  weather card, the media card with filled symbols, and the password field
  (`sheets/lock.png`). The face used 0 CPU ticks in 15 s, and mochi-lock used
  2. Nothing could be typed, so I stopped the session by PID instead of
  unlocking.

I stopped my processes by their PIDs and with `session.sh NAME down`, and
`pgrep` found nothing left from either session. The user's own mochid and
Hyprland were not touched.

## What is left (bigger than this step)

1. **A plugins' host from `mochi plugins install` can't load libwayland on
   NixOS.** It is a plain `cargo build`, and gpui loads the library with
   dlopen. The stock package patches the RUNPATH of `mochi-ui`, and
   `lib.buildUi` wraps its binary, but `ui_host::update` does neither. On
   NixOS, native views from `path:`/`git:` plugins therefore never show, and
   since 570fc0d the session falls back instead of losing its UI. A fix:
   build the host with `-C link-arg=-Wl,-rpath,...` taken from the stock
   `mochi-ui`'s RUNPATH, or `patchelf` it the same way. Arch is unaffected.
2. **Settings panel corner**: a small square piece pokes out past the
   panel's rounded bottom-left corner, under the sidebar
   (`crop-settings-corner.png`).
3. **Color emoji font**: mochi-ui warns `failed to load font Font { family:
   "Noto Color Emoji" ... }` in the clean environment. Emoji still drew in the
   picker through fallback. Check on a real system that the font named there
   exists, or that the fallback looks right.
4. **The lock face's weather card shows "Set a place"**, a button that can't do
   anything on a locked screen. Check whether QML did the same.
5. **The provenance comments** (see "QML and Quickshell references").
6. Carried over: the stale Arch `.SRCINFO` files, `mochi-bin` until a release
   with mochi-ui exists, and the Merge-3 kit requests (F4 lists them).

## What the user must test on real compositors before merging into main

Headless Sway has no GPU output path, no blur, no real keyboard or pointer
focus, scale 1 only, and no fullscreen games. Test these with the Nix package
or a release build, not the dev shell.

### On all three (Hyprland, niri, Sway)

- [ ] Start from the package (`nix run .#mochi` or the hm module): the island
  shows on every monitor, mochi-ui uses the real GPU (`mochid` log: "Selected
  GPU adapter"), and the text looks the same weight as before.
- [ ] Idle cost: `mochi profile 10` with nothing animating shows 0 fps for
  island and desktop, and `top` shows mochi-ui near 0 %.
- [ ] Hover, click and scroll on the island, bubbles, control center and
  desktop widgets. Clicks go through the empty parts of the island and
  desktop surfaces to the windows below (input regions).
- [ ] Keyboard: launcher, emoji and clipboard search, settings search, typing
  in a settings field and in the TOML editor (Tab inserts a tab), Esc closes,
  and focus goes back to the previous window.
- [ ] Clicking the island on a monitor that doesn't have focus: the control
  center opens on that monitor. Headless Sway opened it on the focused one.
  The daemon picks the output and did not change in the port, so this may
  already be how main behaves.
- [ ] Blur behind the island, bubbles and widgets (`ext-background-effect-v1`
  or the compositor's layer rules).
- [ ] Animations: island morphs, bubble stacking, OSD, `motion.reduced =
  true`. Compare the feel with 0.4.8.
- [ ] Fractional and 2x scaling: crisp text and icons, the right sizes, the
  lock face at its monitor's scale.
- [ ] Monitor hotplug: plug and unplug a monitor; the island follows, and
  mochi-ui doesn't crash.
- [ ] A fullscreen window and a fullscreen game: the island hides or stays as
  configured, and comes back drawn (frame callbacks resume).
- [ ] Screenshot, region and window capture, recording, color picker (frozen
  overlay), and the share picker through xdg-desktop-portal with a real app.
- [ ] Lock: `mochi ipc lock lock`, type the password, wrong password, media
  keys, then unlock. Suspend and resume while locked. The face draws through
  lavapipe on every monitor in under a second.
- [ ] Auth prompt (polkit, askpass) takes typed input and focus.
- [ ] Tray icons and menus, notifications with actions and inline reply.
- [ ] `mochi-ui` crash: `kill` it by PID; it comes back within a second with
  the same views open.
- [ ] Native plugin views: `mochi plugins install` with pomodoro on Arch (or
  through the hm module on NixOS) shows the native card. On NixOS without the
  hm module, check that mochid falls back to the stock UI.

### Hyprland only

- [ ] Window capture, which is Hyprland-only.
- [ ] Overlays that need the keyboard (launcher, color picker, capture) get
  it, because of Hyprland's pointer-needs-keyboard rule.
- [ ] The capture picker over a fullscreen game (a442bd8 fixed this for
  Quickshell; check it again with mochi-ui).
- [ ] Workspaces module with Hyprland's IPC.

### niri only

- [ ] Layer surfaces and the input regions on niri. Port reports were checked
  on Sway only.
- [ ] Workspaces and the focused output on niri.
- [ ] The lock (ext-session-lock) on niri.

### Sway only

- [ ] With real input, repeat the clicks that were driven through the virtual
  pointer here, and check `focus_follows_mouse` with overlays.
