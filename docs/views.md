# Writing views

`mochi-ui` draws every view with [GPUI](https://www.gpui.rs). A builtin module's views are Rust, in the module's `ui/` crate (`modules/<id>/ui`, named `mochi-view-<id>`), one file per view, built on `mochi-ui-kit`: the theme, the controls and the connection to the daemon. A plugin draws its views as [declarative views](declarative-views.md), `.json` files any `mochi-ui` reads, or as [native views](native-views.md), a crate like a builtin's that `mochi plugins install` compiles in.

## A view

A view is a GPUI view that also implements `MochiView`. `new` builds it with its first payload, and `set_payload` hands it each later one, so it keeps its state, like a scroll position or a running transition, while the same activity goes on. Each file ends with a `register` that names it:

```rust
use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div};
use mochi_ui_kit::{ActiveTheme as _, MochiView, Registry, Value, ViewInit, payload};
use serde::Deserialize;

#[derive(Default, Deserialize)]
#[serde(default)]
struct Payload {
    level: f32,
}

pub(crate) struct Volume {
    payload: Payload,
}

impl MochiView for Volume {
    fn new(value: &Value, _: ViewInit, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self { payload: payload(value) }
    }

    fn set_payload(&mut self, value: &Value, _: &mut Window, cx: &mut Context<Self>) {
        self.payload = payload(value);
        cx.notify();
    }
}

impl Render for Volume {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        div().px(t.padding).h(t.row_height).flex().items_center()
            .child(t.text(format!("{:.0}%", self.payload.level * 100.)))
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.register::<Volume>("osd", "Volume");
}
```

The module's backend lists the same name in its `VIEWS`, which its `assets()` returns as `Assets::Names(VIEWS)`. A test in mochid (`views_check`) compares every module's `VIEWS` with mochi-ui's registry, both ways, so a view named but not drawn fails the build. `mochi-ui --coverage` prints how many views each module registers, and `mochi-ui --coverage <module>` lists them.

## Conventions

- `payload(value)` reads the payload into the view's type and falls back to its default on a mismatch, so a view never fails on what the backend sends. No `unwrap` on payload data. Island views get their activity's payload; control center cards and pages get their module's published state.
- Island views size themselves from their content, and the island follows. Control center cards and pages fill the space the control center gives them.
- Colors, sizes and timings come from the theme, `let t = cx.theme();`, never from literals: `t.surface` for a card, `t.text_body` for text, `t.duration(350)` for an animation. A change to `theme.toml` then restyles every module.
- Actions go through `cx.daemon().command(module, action, args)`; arguments are strings.
- Another module's state: `Daemon::watch_state("audio", cx)` in `new`, then `cx.daemon().state("audio")` in `render`.
- Values that change many times a second, like the audio meters' levels, come through `Daemon::on_live(module, cx, ..)` rather than the published state, from `ModuleCtx::publish_live`. Nothing keeps them: a view sees only those sent while it's open.
- A helper that draws part of a view, like a row, is a plain function that returns `impl IntoElement`, or a `RenderOnce` struct. Its name goes in the crate's `COMPONENTS`.

## Motion that only decorates

An animation that runs on its own, like bars bouncing to music or a wave drifting, would draw a frame for every one of the monitor's: 144 a second on a 144 Hz monitor, and two windows' worth on two monitors, even hidden behind a fullscreen game. Drive it with a `Ticker` instead, which moves on 30 times a second, together with every other one, and run it only while the view can be seen:

```rust
// In render:
let shown = cx.daemon().shows(&self.window) && !cx.theme().reduced_motion;
self.ticker.set_running(self.playing && shown, cx);
// In milliseconds; it holds still while the ticker is stopped.
let now = self.ticker.now(cx);
```

`self.window` is the `WindowInfo` the view got in `ViewInit`. `shows` is false while the window is hidden or a fullscreen window covers its monitor. A short animation that answers something the user did, like a panel opening, can stay a GPUI animation. A view whose size changes on every update makes the island move each time, so keep rows that come and go at a fixed height. [Profiling](profiling.md) shows how many frames each window draws.

## When a view doesn't show

A view the registry doesn't have shows nothing in a release build, and a "not ported" marker in a debug build; mochid logs "the module has no such view" when a module names one its `VIEWS` lacks. A plugin's `.json` view that fails to load logs a warning with the reason in mochid's log, as a `mochi-ui` line. When the view is a plugin's [override](writing-plugins.md) of a builtin view, the island and the bubbles show the builtin view instead and log `could not load <module>/<view>, trying the builtin`.

## Overlays

An activity can bring an overlay: `ActivitySpec::overlay("Overlay")` draws the module's `Overlay` view over every monitor, under the island and the bubbles, while the activity shows. It's for picking something on screen, like the capture module's region. The overlay gets the activity's payload, its monitor in `ViewInit::output`, and the clicks. Every monitor's overlay asks for the keyboard, since Hyprland only sends the pointer to surfaces that hold it; the compositor gives it to one of them, so handle keys in each. The island waits until the overlay's `MochiView::ready` returns true before it changes, so an overlay can freeze the screen first.

## Virtual screens

A module can make a monitor of its own through the compositor, named `MOCHI-<MODULE>`, like the share module's `MOCHI-SHARE`. The shell gives it no island or bubbles; it shows the module's `Screen` view over the whole monitor instead, with the module's published state as payload, and takes no clicks. `Daemon::screens(cx)` lists the real monitors only, and `Daemon::virtual_screens(cx)` the others; use `Daemon::screens` wherever you list monitors for the user.

## Theme roles

| Role | For |
|---|---|
| `background` | the island and the control center panel |
| `surface` | cards and tiles |
| `raised` | controls, tracks and dividers on those |
| `highlight` | hovered controls |
| `foreground`, `muted` | main and secondary text and icons |
| `accent`, `on_accent` | what is active or important, and text on it |
| `danger`, `success` | destructive actions, good news |
| `border`, `shadow` | the hairline around the island and bubbles, and the shadow under them; the shell draws both |

## Theme scales

Views take every size from the theme's scales, so modules and plugins look like one design:

| Scale | Tokens | For |
|---|---|---|
| Text | `text_caption` (11), `text_body` (13), `text_title` (15), `text_headline` (20), `text_display` (42) | labels and fine print; everything else; card, track and section titles; page titles; big numbers |
| Weight | `weight_body`, `weight_label`, `weight_title` | running text; labels; titles |
| Spacing | `space_tiny` (4), `space_small` (8), `space_medium` (12), `space_large` (16), `space_huge` (24) | inside a group of small things; between an icon and its text or items in a row; between groups; around a card's content; between sections |
| Corners | `radius_surface`, `radius_field`, `radius_control`, or `rounded_full()` for round ends | cards, tiles and panels; rows, fields and buttons; chips, badges and icon buttons |
| Height | `control_height` (32), `row_height` (44), `tile_height` (96) | a button, chip or field; a row in a list; a row of the control center's grid |

Fonts are `font_family`, `display_family` for clocks, and `mono_family`: Inter, which Mochi's packages bring, unless `theme.toml` names another. `t.text(..)` is text in the theme's family at `text_body`. Motion: `t.fast` for colors and hovers, `t.move_` with `t.overshoot()` for things that move, and `t.duration(ms)` for anything else, which follows the theme's speed and reduced motion. The text sizes and corners follow `theme.toml`; the rest are fixed.

A test in `mochi-core` (`tests/design.rs`) reads every view crate's source and rejects new raw sizes above 2 pixels, `px(13.)`, and color literals, `rgb(0xff0000)`, `rgba(..)`, `hsla(..)` or `"#ff0000"`. A line that needs one anyway says why in a `// design:` comment on it, or alone just above the lines it covers, like a badge's 9 pixel count that has to fit in its dot.

## Controls

The kit's controls are builders: a function that takes an id and the value, then methods for the rest. They report what the user did and leave the state to the owner: a `switch` calls its `on_toggle`, and the view sets `checked` once the module confirms. `mochi ipc demo controls` shows them all; their source is `examples/demo/ui/src/controls.rs`.

| Control | In the kit | What it is |
|---|---|---|
| Symbol | `symbol::symbol(name)` | an icon: Mochi's name or any Material Symbols name, else the icon theme; `filled` for an active state |
| Button | `button::button(id)`, `icon_button(id, icon)` | a pill button, round with only an icon; tones `Neutral`, `Accent`, `Danger`, `Ghost` |
| Action button | `button::action_button(id, window, cx)` | a button the keyboard reaches with Tab and presses with Enter or Space, with a focus ring |
| Copy button | `button::copy_button(id)` | copies a setting as TOML or Nix |
| Slider | `slider::slider(id, value)`, `slider_row(..)` | a value from 0 to 1, thick with an icon or thin as a seek bar; the row form is a level on a tile, with its icon, percentage and chevron |
| Progress bar | `small::progress_bar(id, value)` | how far along, not interactive |
| Switch | `switch::switch(id, checked)`, `switch_row(..)` | on or off; the row form is a setting whose click flips it |
| Segmented | `segmented::segmented(id, options, current)` | one choice out of a few; with `keyboard`, Tab reaches it and Left and Right pick |
| Tile | `tile::tile(id, icon, title)` | a control-center tile, vertical for actions, horizontal for toggles |
| List row | `list_row::list_row(id)` | a row with something at the start and controls at the end |
| Badge, section label, panel header | `small::badge`, `section_label`, `panel_header` | a count in an accent circle; the label above a group; the top of a page or panel with a back button |
| Text field | `text_field::TextField` | single-line or multiline text input, with selection, the clipboard and input methods |
| Rolling text | `rolling_text::rolling_text(id, text)` | text whose digits roll when they change, for clocks, percentages and timers |
| Scroll area | `scroll::scroll_area(id)` | a scrolling box with smooth wheel scrolling and fading edges where more scrolls past them |
| Edge light | `edge_light::edge_light(id)` | a light along the top edge of a panel or tile: faint, toward the pointer on hover, sweeping while working, and a flash when something finishes |
| Wavy progress | `wavy::wavy_progress(id, value)` | how far along, as a line that waves and drifts while playing and lies flat when it stops |
| Wavy ring | `wavy::wavy_ring(id, value)` | how full, as a ring filling clockwise from the top, wavy or flat |
| Expressive shape | `shapes::expressive_shape(kind)` | a filled shape behind one thing a widget sets apart, like today's date; see the shapes below |
| Stacked time | `stacked_time::stacked_time(..)` | a big clock's hour above its minutes in the display font, with a line under them; the digits roll |
| Clock time | `clock_time::ClockTime` | the time now in parts, here or in a time zone, for clocks; not drawn. A module reads zones' offsets with `mochi_core::zones` and publishes them as `zones` and `unknownZones` |
| Zone picker | `zone_picker::ZonePicker` | picks time zones: a search field, then the zones that match, the chosen ones checked |
| Credit | `small::credit(id, author)` | "This module is inspired by the work of" its author, and **See repo**, for the bottom of a module's settings page |
| Rich text | `rich_text::rich_text(id, markup)` | the little markup notifications use: bold, italic, links and colors |
| Gradient | `gradient::gradient(direction, stops)` | a fill with any number of stops along one axis |

Wavy progress, the wavy ring and the expressive shape are accents. A widget uses one of them, on the thing it sets apart, like the playing track's progress or today's date, and draws the rest plainly. The theme's `waves = false` in `[motion]` keeps both wavy pieces flat, so a plugin needs no setting of its own for it.

The expressive shape fills the largest square in its box, except the pill, which takes the box's width and up to 0.62 of it in height. Its shapes, `ShapeKind`:

| Shape | What it is | Room inside |
|---|---|---|
| `Circle` | a circle | 0.7 of the side |
| `Pentagon` | a pentagon with round corners, a point up | 0.6 by 0.52 |
| `Cookie` | soft lobes all around, 9 by default | 0.66 |
| `Clover` | four round lobes | 0.56 |
| `Burst` | soft points all around, 12 by default | 0.6 |
| `Hexagon` | a hexagon with round corners, a flat side up | 0.72 by 0.6 |
| `Octagon` | an octagon with round corners, a flat side up | 0.74 |
| `Squircle` | a square with soft sides, between a square and a circle | 0.8 |
| `Pill` | a wide pill with round ends | the width less 0.4 of the height, by 0.72 of the height |

A view sizes what goes inside from the room the shape leaves rather than from the side, so the same text fits whichever shape a setting picks. The clock widget and the clock panel's Today tab let users pick the shape, or none.

Icons come from Material Symbols Rounded, which Mochi's packages bring. `symbol` takes Mochi's names: home, bell, music, clock, grid, moon, search, play, pause, next, previous, note, volume, volume-0 to volume-3, volume-muted, mic, mic-muted, headset, speakers, display, caps-lock, num-lock, keyboard, wifi, wifi-1, wifi-2, wifi-off, ethernet, offline, airplane, bluetooth, power, lock, logout, reboot, snow, chip, memory, gpu, disk, temperature, leaf, bolt, scale, camera, video, record, stop, region, window, copy, clipboard, palette, edit, pin, trash, folder, close, check, chevron, plus, minus, tray, dot. It also takes any [Material Symbols](https://fonts.google.com/icons) name, like `timer` or `wb_sunny`. Without the font, Mochi's names are drawn instead. Any other name, like an app's, is looked up in the icon theme (`icons::path`).
