# W0-D Interactive controls: report

Branch `gpui/W0-D`. Everything is in `crates/mochi-ui-kit`.

## Done

| QML | Rust | API |
|---|---|---|
| `Button.qml`, `IconButton.qml`, `ActionButton.qml` | `button.rs` | `button(id).text().icon().tone(Tone).disabled().on_click()`, `icon_button(id, icon).size()`, `action_button(id, window, cx)` |
| `CopyButton.qml` | `button.rs` | `copy_button(id).formats(..).down(bool).on_copy(\|format, window, cx\| ..)` |
| `Slider.qml`, `SliderRow.qml` | `slider.rs` | `slider(id, value).icon().thickness().fill().reset().level().on_moved().on_released()`, `slider_row(id, icon, value).maximum().on_icon().on_open()` |
| `Switch.qml`, `SwitchRow.qml` | `switch.rs` | `switch(id, checked).on_toggle()`, `switch_row(id, title, checked).icon().subtitle()` |
| `Segmented.qml` | `segmented.rs` | `segmented(id, Vec<SegmentOption>, current).keyboard(bool).on_pick()`; `SegmentOption` deserializes from payloads |
| `Tile.qml` | `tile.rs` | `tile(id, icon, title).subtitle().checked().tone(TileTone).horizontal().height()` |
| `ListRow.qml` | `list_row.rs` | `list_row(id).icon().image().leading().title().subtitle().selected().flat().marker().selectable().trailing().on_click().on_selection_toggle()` |
| `Badge`, `SectionLabel`, `PanelHeader`, `ProgressBar`, `Credit` | `small.rs` | `badge(n, cx)`, `section_label(text, cx)`, `panel_header(id, title).icon().on_back()` plus children, `progress_bar(id, v).fill()`, `credit(id, author).on_open()` |
| `TextInput`, `TextEdit` | `text_field.rs` | entity `TextField::new(cx)` / `TextField::area(cx)` (`TextArea` alias), `TextEvent::{Changed, Submit, Escape, Up, Down}`, `text()`, `set_text`, `set_placeholder`, `set_masked`, `focus`, `init(cx)` for keys |
| `ZonePicker.qml` | `zone_picker.rs` | entity `ZonePicker`, `ZonePickerEvent::{Picked, Closed}`, setters for every QML property, `move_mark`, `accept`, `type_text`, `clear`, `focus_search` |
| `Zones.js` | `zones.rs` | `fold`, `rank`, `search`, `rows`, `Zone`, `ZoneRow`, `Titles` |
| `Lists.js` | `lists.rs` | `sync`, `remove_left`, `bubble_key` |

Stateless controls are `RenderOnce` builders; state they need across frames
(hover, slider drag, copy menu, focus handles, tweens) is keyed element
state under the control's id, so give each control a stable, unique id.
Controls with a fixed QML size implement `Styled` so owners can override
width and height. Inner controls stop click propagation, like a QML
MouseArea taking the click (a switch inside a SwitchRow toggles once).

Commands: `CopyButton` and `Credit` ran `Daemon.command` themselves in QML.
Here they call `on_copy` / `on_open` and the owner sends
`daemon.command(module, "copy", [format])` or
`daemon.command("settings", "open-link", [link])`, since the daemon client
was not written yet and the kit controls stay testable without one.

The text field: cursor, selection by mouse (drag, double click for a word,
triple for the line, Shift+click) and keys (arrows, Ctrl+arrows by word,
Home/End per line, Shift variants, Ctrl+A), Backspace/Delete and their word
variants, Ctrl+C/X/V and Shift+Insert/Ctrl+Insert, the primary selection
(a selection is shared, a middle click pastes it), input methods through
`EntityInputHandler` with marked text underlined, masked mode for passwords
(no copy or cut while masked), sideways scrolling to keep the cursor in a
single line, and wrapping plus growing height in the area with Up/Down by
visual row. In a single-line field Up and Down go to the owner
(`TextEvent::Up/Down`) as `Keys.onUpPressed` did.

## Tests

- `cargo test -p mochi-ui-kit`: 29 tests. `zones.rs` and `lists.rs`
  expectations were computed by running the original `Zones.js` and
  `Lists.js` under Node 26 on the same inputs (scripts:
  `/tmp/mg-shots/W0-D/zones-check.mjs`, `lists-check.mjs`). Two of my
  first guesses were wrong and the Node values replaced them. Others cover
  colors and `Qt.lighter`, the overshoot curve, slider value mapping, switch
  knob position, segmented steps, list row fills, ZonePicker's mark logic,
  and the text field's char, word, line, mask and UTF-16 helpers and run
  splitting.
- `cargo clippy --no-deps -p mochi-ui-kit --all-targets -- -D warnings`:
  clean. `cargo fmt` touched only my files.

## Visual check

`crates/mochi-ui-kit/examples/controls_gallery.rs` shows every control on a
layer surface and prints each event. A QML mirror with the same controls
and layout (`/tmp/mg-shots/W0-D/qml-gallery-shell.qml`, run with
Quickshell over a copy of `crates/mochi-core/qml/island`, no daemon, so
theme defaults) was shot on the same headless Sway output.

- Side by side: `/tmp/mg-shots/W0-D/gallery-qml-vs-gallery-gpui.png`
  (`gallery-qml.png`, `gallery-gpui.png`).
- Interaction, all driven by pointer and keyboard, each with the line the
  gallery printed:
  - buttons, switch, switch row, segment: `click neutral`,
    `switch wifi false`, `switch night true`, `segment notch`;
    mid-animation pill and settled: `toggles-moving-then-settled.png`.
  - slider: drag from inside to past the end gives `volume released 1.00`
    (the drag follows the pointer out of the track); a double click gives
    `0.32` then the reset `1.00`, and the second release is ignored, the
    same sequence QML sends. `slider-and-menu.png`.
  - copy button: menu below (`copy-menu.png`), `copy nix`, then `copy toml`
    with "Copied" for 1.5 s (`copied-pair.png`).
  - list row click: `row 2`.
  - text: typing with `wtype` including "ö", Home, Shift+End, Ctrl+C, paste
    into the masked field, Enter submits (`field-pair.png`); text area
    wraps, grows, Shift+Up selects across rows (`area-select.png`); double
    click selects a word and a drag selects across rows
    (`hover-and-select.png`).
  - zone picker: "utc+9" marks Tokyo, Down marks Seoul, Enter gives
    `Picked("Asia/Seoul")`, Escape `Closed` (`zones-steps.png`).
  - Tab: a clicked ActionButton shows no ring; Tab rings the segmented
    control, then lights "See repo", then rings Action
    (`tab-steps.png`, `tab-2-3.png`); Right on the focused segment picks the
    next one.
  - reduced motion (`controls_gallery reduced`): the segment pill is at its
    new place 50 ms after the click (`reduced-crop.png`).
- Idle: one CPU tick in 5 s with nothing moving; tweens request frames only
  while they run.

## Differences from QML

- Press scale (Button 0.95, Tile 0.97) is dropped: divs have no transform.
- `Symbol` is a stand-in until W0-C's: Material Symbols glyphs only, no
  drawn fallback or theme icons, and no `opsz`/`FILL` axes, so small glyphs
  like the close cross look a little heavier than in QML.
- Inter weights: GPUI applies DemiBold where QML asks for it; QML's
  default text rendering draws some of those lighter. Visible on list row
  titles.
- The long list row title in the gallery is elided in QML ("...at the e...")
  and fits in GPUI: the same 276 pixels, but Qt measures the string a few
  pixels wider. Elision itself works (`text_ellipsis`).
- ZonePicker has no `ScrollFade` or `WheelScroll` (W0-C): the list's
  bottom edge has no fade, and the wheel scrolls the gpui way.
- ListRow: no drag-out of files (`file`, `files`, needs W0-E's `DragOut`)
  and no `Text.StyledText` subtitle (needs W0-C's `rich_text`);
  `subtitle_element` takes any element meanwhile.
- SliderRow's percentage is plain text, not `RollingText` (W0-C). It keeps
  the width of "100%" as QML does.
- Text field: the cursor doesn't blink (keeps the idle frame count at 0);
  cursor movement steps by `char`, not grapheme cluster, because the kit has
  no `unicode-segmentation`; flags and joined emoji take several presses.
- Focus: gpui focuses a focusable element on click, QML didn't. The ring
  still shows only when focus came from the keyboard
  (`look::keyboard_focused`), but after a click, Left and Right do reach a
  segmented control.
- `Pulse.qml` is not in `small.rs`: it is the shared 33 ms clock, which the
  plan gives to W0-B as `ticker.rs`.

## Deviations from the plan

- `look.rs` (theme adapter, tween, symbol, focus and hover helpers) is a
  W0-D file reached through `#[path]` from `small.rs`, because `lib.rs` is
  frozen and `theme.rs`, `motion.rs`, `symbol.rs` belong to units running
  at the same time. See request 1.
- `crates/mochi-ui-kit/Cargo.toml` gained a `gpui_platform` dev-dependency
  for the gallery, and `Cargo.lock` the matching line. See request 3.
- The plan's `swaymsg seat seat0 cursor` does not reach clients on
  headless Sway; I used a virtual pointer. See request 4.

## Left

- Wire `look.rs` to the real theme, motion and symbol (request 1).
- `text_field::init` and Tab bindings in `mochi-ui` (request 2).
- Ctrl+click and Shift+click on a selectable row is not tested through the
  harness (wtype's modifiers live on its own short-lived keyboard); the
  code path is the same click handler with `event.modifiers()`.
- No check yet on a real compositor with an input method (fcitx, ibus):
  the handler follows gpui's `input.rs` example.
