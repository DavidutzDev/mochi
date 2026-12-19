# KIT requests

## 1. CONVENTIONS.md: the pointer and keys (whoever owns the doc)

The "Running and screenshots" section says pointer input is
`swaymsg seat seat0 cursor set|press|release`. That reaches no client on
headless Sway. Replace that line with:

```sh
tools/ui/pointer.sh NAME start              # once per session
tools/ui/pointer.sh NAME click X Y          # also move, dclick, press, release, wheel N, scroll DY
wtype -s 300 text; wtype -s 300 -k Return   # keys, for a view shown with fake.sh show --modal
```

PLAN.md section 6 item 6 says the same thing and needs the same change.

## 2. Decide: QML's weights or Theme.qml's (user)

GPUI now draws the bundled Inter the way Quickshell does: Regular below 700,
Bold from 700 (`theme::qt_weight`, see `reports/KIT.md`). If you want the
Medium and SemiBold that `Theme.qml` names, drop the weight map in
`theme::init`. That changes every view at once.

## 3. Units with a local letter-spacing copy (U3, U5, U14 owners)

Bluetooth's pairing prompt (`letterSpacing: 6`), the notes headings (`1`)
and the tour's chapter label (`Dim.qml`, `1`) can use
`kit::small::letter_spaced(text, spacing)`.

## 4. Units with local workarounds for the new TextField setters

- U4 updater page: `set_read_only(true)` plus `set_font_family(t.mono_family)`
  instead of plain text, and `t.mono_family` instead of `monospace()`.
- U9 auth prompt: `set_disabled` instead of the occluding overlay, and
  `submit_modifiers()` instead of its own Shift+Enter binding.
- U11 colors page: `set_placeholder_size(caption)` and
  `set_placeholder_hides_on_focus(true)`.
