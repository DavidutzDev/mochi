# W0-D requests

## 1. Point `look.rs` at the real theme, motion and symbols (kit steward, at merge)

W0-D ran in parallel with W0-B (`theme.rs`, `motion.rs`) and W0-C
(`symbol.rs`), so the controls read everything through one adapter,
`crates/mochi-ui-kit/src/look.rs`, declared as `pub mod look` inside
`small.rs` with `#[path]`, because `lib.rs` is frozen. Joining the units
touches only that file:

- `Look::get(cx) -> Look`: build it from W0-B's `Theme` global, or have the
  daemon client call `Look::set(&theme, cx)` on every `theme` message. The
  field names are `Theme.qml`'s in snake case (`surface`, `space_small`,
  `radius_field`, `text_caption`, `weight_title`, `fast`, `move_`, ...), so
  the mapping is one line each.
- `look::tween(id, target, duration, easing, window, cx)` is a small
  `Behavior on` (keyed element state, frames only while moving). Replace it
  with W0-B's `Transition` when that exists, or keep it as the
  implementation.
- `look::symbol(name, size, color, turn, look)` draws a Material Symbols
  glyph with `Symbol.qml`'s name map. Replace its body with W0-C's symbol
  (drawn fallback, theme icons, `FILL` and `opsz` axes).
- `look::LINE_HEIGHT = 1.21` makes text rows as tall as Qt's for Inter;
  W0-B may want it as a theme value.

Optionally re-export `look` at the crate root (`pub use small::look;`) or
move it to its own module once `lib.rs` unfreezes.

## 2. Call `text_field::init(cx)` at startup (W0-E, `crates/mochi-ui`)

`TextField` and `TextArea` bind their keys under the `MochiText` context.
`mochi_ui::run` should call `mochi_ui_kit::text_field::init(cx)` once.

Also bind Tab and Shift+Tab to `window.focus_next` / `focus_prev` in the
shell windows, as the gallery does, so `ActionButton`, `Segmented` with
`keyboard` and `Credit` are reachable as in QML.

## 3. Dev-dependency `gpui_platform` for the kit (done here)

The gallery example needs `gpui_platform` to open a window. I added
`[dev-dependencies] gpui_platform.workspace = true` to
`crates/mochi-ui-kit/Cargo.toml`; `Cargo.lock` gains only that line in the
kit's dependency list. W0-C's gallery needs the same line, so the two
merges may touch the same spot.

## 4. A persistent virtual pointer for `tools/ui` (W0-A or steward)

Headless Sway has no input devices: `swaymsg seat seat0 cursor ...`
succeeds but no client sees a pointer (seat capabilities 0), and `wlrctl`
makes a device only for the length of one command. I drove clicks with a
small `zwlr_virtual_pointer_v1` program that stays up and reads `move X Y`,
`press`, `release`, `click`, `dclick` from a FIFO. The source is in
`/tmp/mg-shots/W0-D/pointer-driver-src/` (two files, builds offline in the
dev shell). Worth adding to `tools/ui` so every unit can click. Typing works
with `wtype` from nixpkgs (`nix build nixpkgs#wtype`); pass `-s 300` so the
first key isn't lost while the new virtual keyboard's keymap arrives.
