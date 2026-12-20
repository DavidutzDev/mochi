# W0-G: the demo views

## Ported

All nine QML files in `examples/demo/qml` have a GPUI view in
`examples/demo/ui/src`, registered under module `demo` with the QML names:
Big, Bubble, BubbleWide, Card, CardExpanded, Controls, Small, Volume, Wide.
Bubble has a unit test for its initial letter and Controls one for the
stopwatch text.

Controls uses every kit control its QML uses: tile, slider, progress bar,
switch, icon button, wavy progress, stacked time, wavy ring, expressive shape
(all nine), segmented, list row with badge, button (every tone, an icon-only
and a disabled one), panel header, switch row, slider row, rolling text, edge
light (sweeps while "Work" runs, flashes on "Done"), scroll area with fades.
The clock and the stopwatch redraw each second. A `Ticker` runs only while the
wave plays, the edge light works or it flashes.

## Build

`cargo build -p mochi-view-demo -p mochi-ui` and
`cargo clippy --no-deps -p mochi-view-demo --all-targets -- -D warnings` both
pass without warnings.

## Screenshots

In `/tmp/mg-shots/W0-G/`, one pair each for Small, Card and Controls, taken
with `tools/ui/fake.sh` on a headless Sway at 1600x900:

- `small-qml.png`, `small-gpui.png`
- `card-qml.png`, `card-gpui.png`
- `controls-qml.png`, `controls-gpui.png`

Card and Small look the same in both renderers. Controls matches in layout,
colors, tiles, sliders, wave, rings, shapes and the segmented control.

## Differences from QML

- Text is slightly heavier in GPUI in `controls-gpui.png` (section labels,
  tile titles, button text). Section labels and tile titles are kit code
  (`small.rs`, `tile.rs`), so this is for the kit steward to check against
  QML's weights.
- The stacked clock's digits are also a little bolder than QML's.
- Below the Controls card the GPUI view shows a straight dark strip under the
  rounded bottom corners (`controls-gpui.png`, around y=640). The view is
  `surface_height` tall and the island host's rounded clip is smaller than it.
  QML clips the content to the corners. This is a host question for W0-E, not
  a demo one.
- `CardExpanded` has an edge light in QML that never works or flashes in the
  demo, so it draws nothing there either; the control is still placed.
- Card and CardExpanded clicks (expand, collapse, close) are handled by the
  island host in both renderers, so the views have no handlers of their own.

## Open issues

- Only the top of Controls was captured. Rows, buttons, panel header, switch
  row, slider row, the stopwatch card and the faded list are below the fold,
  and there was no scripted wheel input to reach them. They compile and share
  code with the visible controls but are not compared by eye.
- The other six views (Big, BubbleWide, CardExpanded, Volume, Wide, Bubble)
  were not screenshotted, as agreed.
- The demo module's QML is only written to the shell folder when mochid runs
  with `--modules demo`. Needed once before `fake.sh ... ui qml`.
