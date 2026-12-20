# W0-C requests

## mochi-core FONT_FILES lists the static fonts

At cutover, `FONT_FILES` in mochi-core should list `Inter.ttc` and
`MaterialSymbolsRoundedFilled.ttf` next to the variable files, so the shell
folder carries them. Until then `symbol::load_fonts` reads them from
`MOCHI_FONTS`. Backend code is frozen during the waves, so this waits.

## Packaging ships the static fonts

The Arch PKGBUILDs and `.github/workflows/release.yml` install only the variable
fonts. They need `Inter.ttc` and a filled Material Symbols instance, built the
way `packaging/nix/fonts-filled.py` builds it.

## The theme uses the static families

W0-B's theme should name the family "Inter" (the static faces, all weights work)
and expose the symbol families from `symbol::FAMILY` and `symbol::FILLED_FAMILY`.
The W0-C controls then read colors and durations from the Theme instead of
`gradient::fallback`. Wanted: `Theme::global(cx)` with `accent`, `foreground`,
`muted`, `surface`, `raised`, `border`, and the `fast`, `move`, `slow`
durations as `Duration`.

## One motion module

`wavy::Glide` and `wavy::ease` duplicate `motion.rs`. The kit steward should
keep one and point the other at it.

## A default line height

GPUI's default line height is about 1.6 times the font size; Qt's is ascent
plus descent, about 1.2. A kit helper, `text_line(size) -> Rems` or a Theme
field, lets views match QML without a constant in each file.

## gpui_platform as a kit dev-dependency

`crates/mochi-ui-kit/Cargo.toml` has `[dev-dependencies] gpui_platform.workspace
= true` for the gallery example. Please keep it or move the gallery.

## Touchpad lift in the vendored Wayland backend

GPUI on Wayland does not map `wl_pointer.axis_stop`, so a touchpad scroll has no
end phase. `scroll_area` treats 60 ms of quiet as a lift. Mapping `axis_stop` to
`TouchPhase::Ended` in `vendor/gpui_linux` would let it coast at the real lift.

## A pointer on headless Sway

The tools/ui session's seat has no pointer capability, so no input reaches the
windows. A virtual pointer (for example `WLR_HEADLESS` with a libinput device,
or `wlrctl` once the seat accepts it) would let units test drag and wheel.
