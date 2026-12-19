# Merge 3: KIT and wave 2 into mochi-gpui

## What was merged

Each branch went in with `git merge --no-ff`, KIT first, then U15 to U21:

| Branch | Head | Merge commit |
|---|---|---|
| gpui/KIT (kit steward) | de4be91 | 55cf975 |
| gpui/U15 (settings panel, editor, entry, skeleton) | c7e84a7 | a2cf8b4 |
| gpui/U16 (settings Option rows, color popover) | f52bf83 | a681179 |
| gpui/U17 (settings About, Bento, Bubbles) | d6b7947 | 0f91310 |
| gpui/U18 (widgets desktop, frame, preview) | 6374d83 | 172b816 |
| gpui/U19 (widgets drawer, settings card) | b3d2443 | 74e888f |
| gpui/U20 (lock) | 48c9ac8 | f05bbe6 |
| gpui/U21 (declarative widgets) | 23034e5 | c139a4f |

U16 and U17 conflicted with U15 in `modules/settings/ui/src/lib.rs`, and U19
with U18 in `modules/widgets/ui/src/lib.rs`. Each unit had added its own
`COMPONENTS` entries, so the resolution keeps all of them. Settings lists
Editor, Entry, Skeleton, ColorPopover, Option, About, Bento and Bubbles.
Widgets lists Frame, Preview, Drawer and Settings.

## Glue between units

| Commit | What changed |
|---|---|
| 2d74019 | The settings panel builds U16's `OptionView` rows and `ColorPopover`, and U17's Bento, About and Bubbles pages, in place of U15's `stand_in` module. Option popups go through the panel's popup host (`OptionOwner`), and "edit in TOML" opens the editor. A picked color sends the same `settings set` the QML sends. U16's local copy of `Entry` is gone; it uses U15's. Color entries and the editor use the theme's monospace family. Test: `an_option_row_gets_its_field_as_the_daemon_sent_it`. |
| 435f4ce | rustfmt on the settings crate after the merge. |
| 9f77607 | The desktop hosts U19's drawer and settings card through U19's `Host` (output, size, selection, window info, select and take-keys callbacks). The drawer's cover feeds `widgets screen`. The drawer shows U18's live `Preview` entities, and both drawer and card place with U18's `place.rs` instead of U19's local Place.js copy. Test: `a_preview_gets_its_catalog_entry_as_sent`. |
| 321536c | rustfmt on the widgets crate after the merge. |

## Kit requests handled

One commit per request.

| Commit | Request | What changed |
|---|---|---|
| bbac42c | U20 2 | `parse_line` reads a `hello` without `version` as `Hello { api, version: "" }`, so `Daemon::ready()` turns true under mochi-lock. |
| 5f1c924 | U21 1 | The declarative `wavy-ring` takes `thickness`, `track` and `track-opacity`. Pomodoro's Bubble (2 px) and Card (3 px) rings draw on a muted track at 0.35, as Ring.qml does. The schema doc and `every.json` follow. |
| 29777fd | U15 4 | An `InsertTab` action bound to Tab in a multiline, editable TextField types `\t`. Single-line and read-only fields propagate, so Tab still moves the focus. |
| 1472fbd | U19 4 | `CopyButton` is `Styled`. With a width or flex-grow set, Copy centers in the space the arrow leaves. The drawer footer uses `copy_button(..).w_full()`. |
| ba9c3d4 | KIT 1 | CONVENTIONS.md and PLAN.md 6.6 point at `tools/ui/pointer.sh` and `wtype` for input. |
| f3329a2 | U18 1 (W0-E 2) | `MochiView::regions()` returns `Regions { input, blur }`, default empty. `DesktopWindow` applies them in a canvas prepaint, only when they change, and drops the input region while arranging. The desktop reports its visible frames, so widgets take clicks and get blur. |
| dca173a | U15 2, U16 1 | `TextAlign` and `TextField::set_align`. Option rows right-align slider values and numeric command arguments and center the stepper value, as Option.qml does. |

U15 1 and U16 2 (font family, monospace theme family) were already in the
KIT branch; the glue commit uses them.

## Checks

Run after the merges and again after the kit commits:

- `cargo build --workspace` passes. The only warnings are the backend's
  four deprecation warnings (`mochi-compositor`, `mochid`, clipboard,
  nightlight), the same as Merge 2.
- `cargo clippy --no-deps --all-targets -- -D warnings` on `mochi-ui`,
  `mochi-ui-kit`, `mochi-ui-capture`, `mochi-ui-pointer` and all 34
  `mochi-view-*` crates is clean.
- `cargo test` over the same crates: 638 pass, 0 fail, 11 ignored.
- `cargo test -p mochid` with a scratch `XDG_RUNTIME_DIR` and a dead D-Bus
  address: 82 pass, 1 ignored.

## Coverage

`mochi-ui --coverage`: 139 of 139 views registered, 139 ported, 32
components, none missing. Settings is 1/1 (Panel, plus 8 components),
widgets 6/6 (Analog, Calendar, Clock, Desktop, Editing, World, plus 4
components), lock 2/2.

## End-to-end run

Session `merge3` on headless Sway with two outputs, the pointer driver
running. The same session ran `mochi.sh merge3 qml` first, then
`mochi.sh merge3 gpui`. Six widgets were added: digital clock, analog clock,
calendar, stacked clock, world clock and the to-do note.

Screenshots in `/tmp/mg-shots/merge3/`:

- `desktop-qml.png` and `desktop-gpui.png`: the desktop with the six
  widgets. Same placement and content.
- `calendar-click-gpui.png`, `cal-crop.png`: a click on the calendar's
  arrow outside arranging moved it to January 2027, so the input region
  works.
- `themes-qml-1/-2.png` and `themes-gpui-1/-2.png`, `bubbles-qml.png` and
  `bubbles-gpui.png`, `about-qml.png` and `about-gpui.png`: settings pages
  in both renderers.
- `preset-menu-gpui.png`: an Option row's choice menu. `color-popover-gpui.png`:
  the color popover. The trace showed
  `settings set theme.colors.surface "\"#3131c5\""`, the QML's string.
- `osd-qml.png`, `osd-gpui.png`.
- `tour-0.png` to `tour-12.png`, `tour-sheet.png`: every tour step drew a
  ported view.
- `drawer-gpui.png`: the drawer with live previews and the even footer.
  The trace showed `widgets screen HEADLESS-1 1600 900 412 0 46 0`, the
  drawer's cover.
- `widget-settings2-gpui.png`: the calendar selected while arranging, with
  U19's settings card beside it (look, first day, monitor, Remove).

Differences from QML seen in the shots:

- The to-do title "TO-DO" has no letter spacing (KIT 3).
- The digital clock's date sits a pixel or two lower.
- About's groups sit about 4 px higher.
- The month preview in the drawer is cramped: it lays the full month out
  at preview size, and the numbers overlap.
- The Option choice menu is clamped to the panel instead of the screen
  (U17 3).
- The settings panel opened on HEADLESS-1 under GPUI and HEADLESS-2 under
  QML, following pointer focus, so its height differs. Not a port bug.

Not checked on screen: how a typed tab draws in the TOML editor.

## Requests left

- **TextArea without wrap, and its cursor bounds** (U15 3).
- **Each output's model in `Outputs`** (U16 3) and **desktop entries that
  follow installs** (U16 4).
- **Read-only selectable text** (U17 2): the kit has `set_read_only`, but
  About's values still draw as labels. A unit change.
- **A popover bounded by a box** (U17 3).
- **`wants_keyboard` with the app context** (U18 2) and **a disabled look
  for embedded views** (U18 3).
- **A tab stop on any element** (U19 5).
- **Shared layout types** (U19 2, partly): drawer.rs still defines its own
  cell and size types next to frame.rs and desktop.rs. Place.js is now
  shared.
- **Filled media symbols** (U20 1): `icon_button` already asks for the
  filled style. The lock screen likely lacks
  `MaterialSymbolsRoundedFilled.ttf` in its font directories. Check the
  package's font paths.
- **Declarative weekday function and one-shot edge light** (U21), and the
  manifest's view directory (U21, F1).
- **QML weights or Theme.qml weights** (KIT 2): a decision for the user.
- **Units' local letter-spacing copies and TextField workarounds** (KIT 3,
  KIT 4): for the unit owners.
- **The drawer's month preview layout** (seen above).

## Housekeeping

- The session's mochid, pointer and Sway were stopped through the
  `tools/ui` scripts by their recorded PIDs.
- The eight worktrees under `/home/davidutz/personal/mochi-gpui-wt/` are
  removed with their target directories. The `gpui/*` branches are kept.
- `/home/davidutz/personal/mochi-gpui/target` holds a full debug and test
  build of the workspace.
