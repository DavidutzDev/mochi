# U-D: declarative views

Branch `gpui/U-D`. The format for plugin authors is in
`docs/gpui-port/declarative.md`; kit and `mochi-ui` needs are in
`docs/gpui-port/requests/U-D.md`.

## What was done

`crates/mochi-ui-kit/src/declarative/`:

| File | What |
|---|---|
| `mod.rs` | `parse`, `schema` (schemars), `path`, `loader` and `install` for the registry's declarative hook, and a parsed-file cache keyed by modification time |
| `node.rs` | the file format: `ViewFile`, `Node` (common properties plus 23 node types), theme names, `Action`; parsing that names the path to an error; `instances`, the `for` and `if` expansion the renderer uses |
| `bind.rs` | `Bind<T>`: a literal checked at load, or an `=` expression; lenient coercion of results |
| `expr.rs` | the expression grammar: paths, list literals, JavaScript-like operators, `?:`, `??`, `format`, `round`, `len`, `percent`, `min`, `max`, `state`, `live` |
| `view.rs` | `DeclarativeView`, a `MochiView`: payload, `local` values, watched states, live values, actions (`command`, `event`, `set`, lists), text field and embedded view entities kept by node id, `hidden` for cards; `add` and `set_host` globals |
| `render.rs` | nodes to kit controls (`button`, `slider`, `tile`, `list_row`, `scroll_area`, `wavy_*`, `expressive_shape`, `TextField`...) and theme roles, with element ids from the tree path and `for` keys |
| `examples/*.json` | `hello.json` and `bubble.json` (the python hello plugin's two views), `mixer.json` (audio's tour payload), `every.json` (every node type but `image`) |
| `tests.rs` | 11 tests; with the unit tests in the other files, 27 in all |

`crates/mochi-ui-kit/examples/declarative.rs` shows one file with a payload on
a layer surface, and prints the schema with `--schema`. This file is outside
`declarative/**`; the unit's brief asked for a kit example.

The two ways a view gets registered: `install(registry, shell_dir)` reads
`<shell_dir>/modules/<module>/<View>.json` first, falling through on a missing
or broken file as the registry already does; or `add(module, view, file)` then
`reg.register::<DeclarativeView>(module, view)`.

## Checks

- `cargo build -p mochi-ui-kit -p mochi-ui` passes.
- `cargo clippy --no-deps -p mochi-ui-kit --all-targets -- -D warnings` is
  clean.
- `cargo test -p mochi-ui-kit`: 144 pass, 27 of them declarative. They parse
  every example; expand the mixer with the payload of `modules/audio/src/tour.rs`
  ("mixer" step) and with a wrong one, and check the ids, texts and lists
  shown; expand hello and bubble with the payloads `hello.py` sends; check
  duplicate keys, watched module collection, error paths, the schema, and
  file reloading on a changed modification time.
- `mochi-ui --coverage` doesn't apply: the unit owns no QML views.

## On headless Sway

Session `u-d`, the example binary, default theme. Clicks through a virtual
pointer (`swaymsg seat cursor` doesn't reach clients: the headless seat has
no pointer device), typing with `wtype`.

| Shot | Shows |
|---|---|
| `/tmp/mg-shots/U-D/mixer-gpui.png` | `mixer.json` with audio's tour payload: header, slider at 62/150, segmented with `Apps (2)`, the two app rows with the stream badge |
| `/tmp/mg-shots/U-D/mixer-outputs-crop.png` | after a click on Outputs: the `set` action switched `local.tab`, and the outputs list shows with the default one selected |
| `/tmp/mg-shots/U-D/every-gpui.png` | `every.json`: tiles, button tones, switch, slider, progress, wavy progress, wavy ring, four shapes from a `for`, a stack with a badge, rolling text, text field, scroll, a clickable bordered row, and a `view` node |
| `/tmp/mg-shots/U-D/every-clicked-crop.png` | after clicks on the Night light tile and the slider: the tile and the switch went off together, and the ring, progress bar and rolling text followed the slider to 16% |
| `/tmp/mg-shots/U-D/every-typed-crop.png` | after typing "Mochi" and Enter: `on-submit` set `local.name`, and the `if` text "Hello, Mochi!" appeared |
| `/tmp/mg-shots/U-D/hello-both.png` | top: `examples/python/hello/qml/Hello.qml` in Quickshell through `fake.sh`; bottom: `hello.json` in the example |

Commands, with the example pointed at a socket that logged what it got
(`mixer.json`: mute button, slider let go at 76%, Outputs, Speakers):

```
{"type":"command","module":"audio","action":"mute","args":["output","toggle"]}
{"type":"command","module":"audio","action":"volume","args":["output","114"]}
{"type":"command","module":"audio","action":"output","args":["speakers"]}
```

These are the actions and argument forms `modules/audio/src/lib.rs` takes.

## Visible differences from QML

Only the hello plugin's `Hello.qml` has a declarative twin to compare
(`hello-both.png`):

- The text is heavier in GPUI. Both ask for `weightTitle`; Quickshell draws
  Inter Variable lighter than the static Inter face the kit loads. The same
  difference shows in every GPUI view, so it isn't the format's.
- The pill around it is the example's host (`background`, `radius_large`),
  not the island's shape, so the corners and the left offset differ. In
  `mochi-ui` the island draws it.

Size and text match: 40 pixels tall, the island padding on each side.

## Left

- `mochi-ui` must call `declarative::install` and `declarative::set_host`,
  and could add `--schema` (requests). Until then no file is read in the
  shell, and `view` nodes show their name.
- F1's asset writer links `views/*.json` into the shell folder; U21 ports
  `examples/python/hello` to `views/Hello.json` and `views/Bubble.json`
  (the two example files here are a starting point).
- Not tested: `image` (needs a picture on disk), `event` actions (need an
  activity), `live` values (need a module that sends them), and `hidden` on a
  card. The unit tests cover their parsing and evaluation.
- No render unit tests: the kit has no gpui `test-support` (request).
- `stack` overlays are centered only; `image` is square with the small
  radius; no view-defined animations or key bindings (listed in the doc's
  limits).
