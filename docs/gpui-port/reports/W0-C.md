# W0-C: the kit's drawn controls

Branch `gpui/W0-C`. The controls live in `crates/mochi-ui-kit/src`, one file per
area, ported from `crates/mochi-core/qml/island/*.qml`.

## What was done

| File | Controls and helpers |
|---|---|
| `symbol.rs` | `symbol(name)` with `.color`, `.size`, `.filled`, `.drawn`. It picks the Material Symbols font, then the drawn set from `SymbolDrawn.qml`, then the icon theme. `load_fonts` registers the fonts in `MOCHI_FONTS` and the shell's `fonts/` folder. |
| `icons.rs` | `path(name, size)`, a freedesktop icon theme lookup with a cache, and desktop entry parsing. |
| `shapes.rs` | `Outline` with an SVG path parser, `expressive_shape` for all ExpressiveShape kinds, `island_shape` with ears and its blur region, `span_shape` and `bar_shape` with their shadows. |
| `wavy.rs` | `wavy_progress` with seek by press and drag, `wavy_ring`, the easing curves and `Glide`. |
| `edge_light.rs` | `edge_light` with the working sweep and the flash. |
| `scroll.rs` | `scroll_area` with smooth wheel scrolling, touchpad tracking with a coast, and soft edge fades. |
| `rolling_text.rs` | `rolling_text`, digits that roll up or down on change. |
| `stacked_time.rs` | `stacked_time`, the two-line clock with a date caption. |
| `clock_time.rs` | `ClockTime`, clock parts by time zone, and `tick` for a per-second timer. |
| `rich_text.rs` | `rich_text(markup)` for the StyledText subset the shell uses: b, i, u, s, a, br and entities. |
| `gradient.rs` | `gradient` and `rounded_gradient` for any number of stops, `paint_path_gradient` to fill a path, and the Theme.qml fallback colors. |

Fonts: GPUI's text renderer ignores font variations, so a variable font draws at
its default instance. `packaging/nix/fonts.nix` now ships `Inter.ttc` (static
weights, family "Inter") and a generated `MaterialSymbolsRoundedFilled.ttf`
(family "Material Symbols Rounded Filled", FILL=1, wght 400, opsz 24), made by
`packaging/nix/fonts-filled.py` with fontTools. Ligatures work, so Material
names render as glyphs.

The gallery `crates/mochi-ui-kit/examples/gallery.rs` shows every control on a
layer-shell window. `examples/gallery-qml/shell.qml` is the same page in QML,
and `examples/gallery.sh NAME` screenshots both on a `tools/ui/session.sh`
session.

Tests: `cargo test -p mochi-ui-kit` runs 51 tests. Clippy on the kit with
`--all-targets -D warnings` is clean.

## Screenshots

- `/tmp/mg-shots/W0-C/gallery-qml.png`, the QML original
- `/tmp/mg-shots/W0-C/gallery-gpui.png`, the GPUI port
- `/tmp/mg-shots/W0-C/gallery-qml-vs-gallery-gpui.png`, side by side

Symbols (font, filled, drawn), theme icons, expressive shapes, island shapes,
Bar and Span, rings, progress, scroll fades, gradients and the clocks match.

## Visible differences

- GPUI's default line height is about 1.6 times the font size; Qt uses ascent
  plus descent. Labels and the rich text block sit a few pixels lower. Views
  should set `line_height` (see the request).
- StackedTime digits: QML asks for DemiBold but Qt draws them regular, likely
  because the variable font plus `tnum` loses the weight. GPUI draws SemiBold,
  which is what the QML asks for.
- Symbols use optical size 24 at every size. QML follows the pixel size. The
  difference shows only on large symbols as slightly thinner strokes.
- The EdgeLight flash was not caught in a screenshot. The sweep and the flash
  timing are covered by unit tests.
- Nested scroll areas: the outer area's capture-phase listener takes the wheel
  before the inner one. No view nests them today.

## Not verified

Pointer input on headless Sway. The seat reports capabilities 0, so neither
`swaymsg seat cursor` nor `wlrctl pointer` reached the window
(`/tmp/mg-shots/W0-C/c-seek.png` and `c-wheel.png` show no change). Seek by
drag on WavyProgress, wheel and touchpad scrolling, and link clicks in rich text
are untested by hand. Their math (seek fraction, coast, edges) has unit tests.

## Deviations from the plan

- `crates/mochi-ui-kit/Cargo.toml` gained `gpui_platform` as a dev-dependency
  for the gallery, and `Cargo.lock` changed with it. These files belong to the
  kit steward; see the request.
- `packaging/nix/fonts.nix` changed and `packaging/nix/fonts-filled.py` is new,
  as the task allowed for fonts.
- `Glide` and the easing curves in `wavy.rs` repeat what `motion.rs` will own.
- Controls read the Theme.qml fallback colors and durations from
  `gradient::fallback` until the theme (W0-B) lands.

## Kit changes asked for

See `docs/gpui-port/requests/W0-C.md`.
