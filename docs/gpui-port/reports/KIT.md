# KIT: kit steward polish after Merge 2

Branch `gpui/KIT`, from `mochi-gpui` at 3a4edb7. It works through the
"Requests left" in `reports/Merge-2.md`. Every API change adds something,
so wave 2 code written against the Merge 2 kit still compiles.

Screenshots are in `/tmp/mg-shots/kit/`. Session `kit` on headless Sway.

## 1. Text weights: GPUI drew heavier than QML

### The cause

QML doesn't draw the weights `Theme.qml` asks for. `Theme.qml` loads
`InterVariable.ttf` with a `FontLoader`, and Qt draws a font loaded that way
at its default instance (`wght` 400), whatever `font.weight` says:

- Normal, Medium and DemiBold all come out Regular.
- Bold comes out as Regular, emboldened by Qt. The advances don't change.

The kit asked for the static Inter faces at 500 and 600, so every label,
title, button, list row and segmented label in GPUI was one or two steps
heavier than what QML has always shown.

The proof is `crates/mochi-ui/examples/font_weights.rs` next to a 20-line
Quickshell file that draws the same lines with the same `FontLoader`. In
`weights-qml.png`, the 400, 500 and 600 lines of each size are identical
pixel for pixel, and 15/700 is as wide as 15/600. In `weights-before.png`
(QML on top, GPUI below), GPUI's 500 and 600 lines are visibly bolder and
wider.

A second, smaller cause was blending. gpui's renderer applies a gamma of 1.8
and boosts the contrast of mid-gray text. On opaque windows it also uses
subpixel antialiasing. Qt on Wayland blends coverage linearly in grayscale.
On a 13 px white line on `#1c1c1e`, the mean gray level was 0.2174 for QML
and 0.2394 for GPUI, about 20% more ink. Hinting is not a cause: both
renderers put the same glyphs at the same widths.

### The fix

- **Vendor patch 8** (`vendor/PATCHES.md`): `TextSystem::set_font_weight_map(family, map)`.
  Every font of that family resolves to the face for the weight `map`
  returns. The font asked for keeps its weight in the caches. Setting a map
  clears the font cache, like `add_fonts`.
- **`theme::init`** maps the bundled Inter family (`Inter` from `Inter.ttc`,
  or `Inter Variable`) with `theme::qt_weight`: below 700 draws Regular,
  700 and up draws Bold. This covers `t.weight_*`, the kit controls'
  `FontWeight::SEMIBOLD` literals, the view crates' own literals,
  declarative views and `text_width` measurements, with no change to any of
  them. Families that a theme names go through fontconfig in Qt, which picks
  real faces, so they keep their real weights here too.
- **`theme::use_qt_text_blending()`** sets `GPUI_FONTS_GAMMA=1.0` and
  `GPUI_FONTS_GRAYSCALE_ENHANCED_CONTRAST=0` unless the user set them.
  `mochi_ui::run_with` calls it first thing, before any thread exists.
  `theme::init` also sets grayscale antialiasing. Transparent windows already
  had grayscale, so this only changes opaque ones.

After the fix, the 13 px line measures 0.2173, against QML's 0.2174
(`z13.png`, QML on top). `weights-after.png` matches QML line for line.

### Before and after on a real view

Tour step `weather/page` (resumed through `state/mochi/tour.json`), the
same daemon data in each renderer:

- `weather-qml.png`: Quickshell.
- `weather-gpui-before.png`: the Merge 2 build. "Lyon, France", "Today", the
  day names, the high temperatures, the hours row, "Weather" and "Next"
  are all bolder than QML.
- `weather-gpui-after.png`: this branch. The weights match QML.
- `weather-compare.png`: the top of the page in all three, stacked.

Differences that remain in that view, none of them about weight:

- "PANELS" in the tour card has letter spacing in QML (`Dim.qml`,
  `letterSpacing: 1`). U14 can now use `small::letter_spaced`.
- The refresh and edit icon buttons are brighter in GPUI. QML draws the
  symbol font with `opsz` following the size; GPUI draws at 24, so the
  18 px icons get thicker strokes (W0-C's known limit).
- In the stats under "18°C", GPUI puts the value 2 px closer to its label.
  This is weather's layout, not the kit's.

### What this leaves to decide

The views now draw what QML drew, not what `Theme.qml` asks for. If the
user wants real Medium and SemiBold, that is a one-line change in
`theme::init` (drop the map). QML would then need `InterVariable.ttf`
replaced by the static faces to match.

## 2. A pointer for headless Sway

`tools/ui/pointer/` (crate `mochi-ui-pointer`, a workspace member, about 300
lines on `wayland-client` and `wayland-protocols-wlr`, both already in the
lock) keeps one `zwlr_virtual_pointer_v1` alive on one output. It reads
commands from a FIFO. `tools/ui/pointer.sh` wraps it:

```sh
tools/ui/pointer.sh kit start            # builds it when needed, HEADLESS-1
tools/ui/pointer.sh kit click 934 290    # move, then click
tools/ui/pointer.sh kit move 703 82      # hover
tools/ui/pointer.sh kit wheel 3          # three notches down
tools/ui/pointer.sh kit scroll -40       # a touchpad scroll, with its stop
tools/ui/pointer.sh kit press right; tools/ui/pointer.sh kit release right
tools/ui/pointer.sh kit stop             # session.sh down stops it too
```

Coordinates are the output's logical pixels.

Proof: `fake.sh kit show power Page` with the tour's buttons, then clicks on
Performance, the Keep awake switch and Lock. `MOCHI_UI_TRACE` and the
stand-in daemon's log both show the strings `Page.qml` sends:

```
{"type":"command","module":"power","action":"profile","args":["performance"]}
{"type":"command","module":"power","action":"awake","args":["on"]}
{"type":"command","module":"power","action":"lock","args":[]}
{"type":"event","activity":638748930,"kind":"dismiss","output":"HEADLESS-1"}
```

The `hover_enter` event came first, when the pointer entered the island.

`fake.sh show --modal MODULE VIEW ...` marks the activity modal on its
output, so the view takes the keyboard. Checked with the launcher: `wtype -s
300 wea` sent `search` with `w`, `we`, `wea` (`launcher-modal.png`). `wtype`
is now in the dev shell. Pass `-s 300` so the first key isn't lost while the
new virtual keyboard's keymap arrives: without it, a lone `-k Return` was
dropped.

## 3. HTTP client for `img`

`crates/mochi-ui/src/http.rs`: `CurlClient` implements gpui's
`HttpClient` by running curl on a thread of its own. It handles GET only,
http and https only (redirects too, at most 5), 20 s and 32 MiB at most.
mochi-ui sets it on the app at startup. This adds no dependency: curl is on
mochid's `PATH` in the package, for the weather module, and mochi-ui
inherits that `PATH`.

Proof: `media/Expanded` with `art` set to `http://127.0.0.1:18734/cover.png`
on a local server. The cover shows (`media-http-gpui.png`), and the server
logged the GET.

## 4. TextField

All of these are new setters, and the defaults behave as before:

- `set_read_only(bool)`: the text can be selected and copied, but typing,
  pasting, cutting, Enter in an area and input method text do nothing, and
  no cursor shows. Enter in a single-line field still says `Submit`.
- `set_disabled(bool)`: the field ignores clicks, keys and input method
  text, and shows no cursor or selection. It doesn't dim itself (QML views
  dimmed their `TextInput` themselves), and Copy does nothing.
- `set_font_family(family)`.
- `set_placeholder_size(f32)` and `set_placeholder_hides_on_focus(bool)`.
- `submit_modifiers()`: the keys held with the Enter that last said `Submit`.
  Shift+Enter and Alt+Enter are now bound to Enter, and Ctrl+Shift+Enter to
  Submit. `TextEvent` gained no variant, because units match it
  exhaustively.

Proof: `crates/mochi-ui/examples/text_fields.rs`, driven with
`pointer.sh` and `wtype` (`textfields.png`, top: field focused, so the
caption-size placeholder is hidden; bottom: Ctrl+A in the read-only area
selects it, and "cd" typed there changed nothing). The example printed
`Submit "" shift=true` for Shift+Return and `Submit "ab" shift=false` for
Return. Typing after a click on the disabled field changed nothing.

## 5. A monospace family

`Theme::mono_family`: `theme::init` resolves it once. It is the family that
`fc-match monospace` names, when gpui has that family. Otherwise it is the
first installed of DejaVu Sans Mono, Noto Sans Mono, Liberation Mono,
JetBrains Mono, Source Code Pro and Cascadia Mono, or else any family with
"Mono" in its name. This is what QML's `font.family: "monospace"` drew
through fontconfig. In the session it found DejaVu Sans Mono.
`set_tokens` keeps it.

## 6. Letter spacing

gpui has no letter spacing, and adding it is not cheap:

- `TextRun` and `Font` would need a field. Units and the kit build both
  with struct literals, so a new field breaks every one of those literals.
- Line layouts are cached by text, size and `FontId` runs. Spacing would have
  to go into that key and into `layout_line`'s glyph positions, so the
  change reaches the platform trait.

Instead, `kit::small::letter_spaced(text, spacing)` draws one element per
character with `spacing` after each, Qt's rule (after the last one too).
Kerning between characters is lost and the text can't be selected. That is
fine for "TO-DO" and a pairing code. `spacing.png` shows QML at 1 and 6 px
over the kit's: the characters line up. Bluetooth's prompt, notes and the
tour can replace their local versions.

## 7. The mochi.sh readiness race

`mochi.sh` and `session.sh` checked that the child was alive with
`pid_is PID mochid`. Until `setsid` has exec'd, that PID still runs the
script's own command line, so a fast check said "mochid exited". The new
`pid_alive` helper in `lib.sh` checks `/proc/PID/stat` for a process that
is neither a zombie nor dead, whatever it runs. Later checks still match by
name before they kill anything.

## Checks

- `cargo clippy --no-deps` on mochi-ui, the kit, capture, the pointer and
  all 34 view crates, `--all-targets -- -D warnings`: clean.
- `cargo test` on the same crates: 516 pass, none fail (Merge 2 had 511;
  the five new tests are `theme::qt_draws_the_bundled_inter_regular_or_bold`,
  the pointer's two parser tests and `http`'s two request tests).
- `cargo build -p mochid -p mochi -p mochi-ui` passes, so wave 2 code
  against the Merge 2 kit API still builds: no signature changed.

## Left

- Smooth image downscaling, color emoji fallback, ListRow hover and drag-out,
  `uniform_list` fades, `framed`, `Outputs` logical geometry, the Hyprland
  IPC module, widget variants and `Room`: not part of this unit's list.
- `CONVENTIONS.md` still says pointer input is `swaymsg seat seat0 cursor`.
  It should point at `tools/ui/pointer.sh` (see `requests/KIT.md`).
- Bubble tooltips can now be checked by hovering. That wasn't done here.
