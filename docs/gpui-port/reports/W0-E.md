# W0-E Shell windows: report

Branch `mochi-gpui`. Everything is in `crates/mochi-ui/src/` except
`views.rs`, plus one example, `crates/mochi-ui/examples/morph.rs`.
Screenshots, recordings and the scripts that made them are under
`/tmp/mg-shots/W0-E/`, with the scripts in `/tmp/mg-shots/W0-E/tools/`.

## Done

| QML | Rust |
|---|---|
| `shell.qml` | `shell.rs`: diffs outputs by name, opens and closes the island, reserve and desktop windows per output and a screen window per `MOCHI-<MODULE>` output, follows the widgets module, reloads views on `ReloadViews` |
| `IslandWindow.qml` | `island_window.rs`: one full-screen layer surface per output, layers, keyboard, input and blur regions, outside clicks, scroll pass-on, `released`, `panelElsewhere`, focused output, idle inhibit, mode tweens, bar and spans |
| `Island.qml`, `IslandLoader.qml` | `island.rs`: two view slots, `continues()`, hover enter and leave on swap, the overlay `ready` hold, `holding`, click, right click and Escape as dismiss, file drops, pointed output |
| `IslandShape.qml`, `IslandRegion.qml` | `chrome.rs` over the kit's `island_shape` and `IslandGeometry` |
| `BubbleArea.qml`, `Pill.qml`, `PillRegion.qml`, `Span.qml`, `SpanRegion.qml`, `Bar.qml` | `bubbles.rs` and the span and bar part of `island_window.rs`: five areas, fanned and stacked decks, merging into the island, the "+N" pill, in-place continuation |
| `BubbleTip.qml` | `bubbles.rs` `Tip`, opened as a `WindowKind::AnchoredPopup` with an empty input region |
| `EdgeReserve.qml` | `edge_reserve.rs` |
| `DesktopWindow.qml` | `desktop_window.rs` |
| `DragCarrier.qml`, `DragOut.qml` | `drag.rs` (state and dismiss only, see Left) |
| `HiddenBubbles.qml`, `DevBubble.qml`, `Profiler.qml` | `mochi_views/` under module `mochi` |
| `FrameCounter.qml` | `frame_counter.rs` |
| `Preloader.qml` | nothing: there is no QML compile step to warm up |
| `EdgeLight.qml` | already in the kit as `edge_light.rs` (W0-C); the shell windows don't use it |

New helpers: `anim.rs` (`Tween` with Qt's easings and `QtSpring`),
`measured.rs` (an element that records a child's laid-out size),
`overlay.rs` and `screen_window.rs`.

Requests from other units that land here: `text_field::init` runs in
`shell::start` (W0-D request 2), and Tab and Shift+Tab move the focus inside
the island (`island::bind_keys`, context `Island`).

## Checked on headless Sway

Session `w0e` (`tools/ui/session.sh`), the same config for both renderers,
`tools/ui/mochi.sh w0e qml|gpui`. Pointer clicks go through a
`zwlr_virtual_pointer_v1` driver built from W0-D's source
(`/tmp/mg-shots/W0-D/pointer-driver-src`), fed by
`tools/clickfocus.sh X Y`, which prints the pid of the focused window after
the click. Sway ran with `focus_follows_mouse no`, so focus changes only on a
click.

- Idle: `idle-qml.png`, `idle-gpui.png`. The island, the pill and their
  shadows sit at the same place; views that aren't ported show the debug
  placeholder.
- Demo activities: `demo-big-gpui.png` (520 by 520 box from `morph`).
- Bubbles in every area, a group of two and twelve on the right:
  `bubbles-qml-vs-gpui.png` (QML on top). Same positions, the same three
  visible on the right and the same "+9" pill. The GPUI row differs only by
  the placeholder widths of the unported island and network bubble.
- Two outputs: `out2-qml.png`, `out2-gpui.png`. A notice shows on both
  islands.
- Hot-add: `swaymsg create_output` opened all three windows on HEADLESS-3
  (`hotadd-gpui.png`); `output HEADLESS-3 unplug` closed them, and mochi-ui
  kept running.
- Daemon restart: a mochi-ui started by hand stayed up while mochid stopped,
  reconnected when it came back, and showed the new idle island
  (`daemon-restart-both.png`, top while mochid was gone, bottom after).
- Fullscreen foot: notices stay hidden under it in both renderers
  (`fullscreen-wide-qml.png`, `fullscreen-wide-gpui.png`). The launcher moves
  the island to the overlay layer and takes the keyboard
  (`fullscreen-launcher-qml-vs-gpui.png`); `mochi dismiss` puts it back
  (`fullscreen-after-gpui.png`).
- Clicks: with the idle island, a click at (300,15) and one at (733,20), five
  pixels left of the pill, focus the window under them. A click on the pill
  at (760,20) opens the control center and does not reach the window. Escape
  (`wtype -k Escape`) closes it. QML gave the same focus results for the clicks
  at (300,15) and (300,400) and for the outside click that closes a panel.
- Frames (`mochi profile 5`): 0 frames a second on every island and desktop
  surface while idle, 33 a second on both islands during a debug-build morph.

## Spring calibration

`tools/morph-rec.sh` records the top of HEADLESS-1 with wf-recorder (from
nixpkgs, variable frame rate) while the island goes from `Small` to `Big`;
`tools/morph-measure.sh` reads the island's height in the center column of
each frame. GPUI ran `examples/morph`, the shell with the demo views
replaced by boxes of their QML sizes, in a release build.

| ms after the first frame at 500 px | QML height | GPUI height |
|---|---|---|
| 0 | 500 | 501 |
| 17 | 518 | 518 |
| 33 | 531 | 531 |
| 50 | 538 | 538 |
| 67 | 542 | 542 |
| 83 | 543 | 544 |
| 100 | 543 | 543 |
| 117 | 541 | 541 |
| 133 | 538 | 538 |
| 167 | 529 | 532 |
| 200 | 524 | 527 |
| 233 | 520 | 523 |
| 267 | 519 | 521 |

Both peak about 23 px over the 520 target after about 200 ms and settle
within a pixel by about 400 ms. Width peaks at 528 (QML) and 530 (GPUI). The
GPUI tail runs about one frame behind. No constants changed: `QtSpring`
already steps Qt's own algorithm. Data: `morph-qml.txt`,
`morph-gpui-release.txt`, videos `morph-qml.mp4` and `morph-gpui-release.mp4`.

## Differences from QML

- The island and pills spring with `anim::QtSpring`, which runs Qt's
  `SpringAnimation` steps (16 ms, velocity then position, the same stop
  rule), not `with_spring` and `Theme::island_spring()` as the plan says. A
  spring that has to turn back mid-flight keeps its velocity as Qt's does,
  and the recording above matches. Under reduced motion it jumps to the
  target.
- gpui holds a window that isn't active to 30 frames a second
  (`WindowOptions::inactive_frame_interval`). Layer surfaces never become
  active, so the first recording ran at 30 fps. Every shell window now sets
  it to `None`, and the release recording runs at 60 fps like QML.
- Under a fullscreen window Sway sends a top-layer surface no frame
  callbacks, so a window that changes layer only while rendering never moves
  to the overlay layer. The island window also follows the layer from
  daemon observers (activity and session), outside a frame. Arranging
  widgets over a fullscreen window still waits for a frame, because the kit
  has no `observe_state`.
- QML's 0.94 scale when a view enters is dropped: divs have no transform.
- A pill's scale applies to its shape and shadow only. The content is
  clipped, not scaled.
- Input regions are the bounding rectangles of the island, pills, spans and
  bar. QML's regions follow the rounded corners, so a click in a corner
  outside the curve is caught here.
- QML remapped the surface to change layers. Here `Window::set_layer`
  commits at once, and the island holds what it shows next for 100 ms (or
  until the next frame) so the opening morph isn't half hidden.
- The reserve's exclusive zone jumps to its new size instead of animating.
- The island window anchors to all four edges instead of one edge plus left
  and right with `implicitHeight: screen.height`. The size is the same, and it
  follows a resolution change.
- The Profiler's row for the UI process says "mochi-ui"; its key is still
  `quickshell`. Tabular figures (`tnum`) are dropped.
- Only `mochi/DevBubble` has a pill tooltip: the view trait has no
  `tooltip()` yet (request 1).
- The desktop window's input region is the whole surface while editing and
  empty otherwise. Widget shapes need request 2.
- While mochid is gone the island keeps showing the last activity (the kit
  keeps the state until the reconnect resends it).
- In a release build the "not ported" placeholder draws nothing, so unported
  views make an island of `idle_height` with nothing in it.

## Left

- Dragging files out of the island (`DragOut`): gpui starts an external drag
  only when the pointer leaves the window, and the island window covers the
  screen (request 3). `drag.rs` keeps the state and sends dismiss.
- Not checked live: bubble tooltips (no ported view has one besides
  DevBubble, and `--no-dev` shows no dev bubble), file drops on the island,
  scroll pass-on, the bar mode and bottom anchor, and the screen windows of
  `MOCHI-<MODULE>` outputs.
- `mochi profile` reports 0 CPU and memory for the UI process with mochi-ui;
  frames are counted. Not investigated, since it is mochid's side.

## Kit and vendor changes asked for

See `docs/gpui-port/requests/W0-E.md`: a `tooltip()` on `MochiView`, desktop
widget shapes and `editing`, an external drag start in the vendored gpui,
and `Daemon::observe_state`.
