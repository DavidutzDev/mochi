# Declarative views

A plugin that isn't written in Rust, or a Rust plugin that ships a release
archive, describes each view as a JSON file: a tree of the kit's controls,
with properties bound to the view's payload and to module states. `mochi-ui`
draws it with the same controls and theme as the builtin views. The renderer
is `crates/mochi-ui-kit/src/declarative/`.

## Where files go

A plugin keeps its views in `views/<View>.json`. The shell folder has them at
`<shell_dir>/modules/<module>/<View>.json`, and `mochi-ui` builds
`(module, View)` from that file before it looks for a native view. A file
that fails to load is logged and the next source (a native override, then
the builtin) is used. A view built from a file keeps that file; a file saved
under `MOCHI_WATCH=1` is read again the next time a view is built from it.

## A first view

`examples/python/hello` shows `Hello` on the island with `{"text": "..."}`:

```json
{
  "root": {
    "type": "row",
    "height": 40,
    "padding-x": "padding",
    "children": [
      {"type": "text", "text": "=payload.text ?? ''", "weight": "title"}
    ]
  }
}
```

A file has:

| Key | What |
|---|---|
| `root` | the tree, one node |
| `local` | the view's own values, as an object; read as `local.name`, changed by `set` actions; they start over each time the view is built |
| `hidden` | for control center cards: true when the card has nothing to show; reads `payload` and `local` only |
| `$schema` | ignored; for editors |

## Values and expressions

Every property takes a literal of its type or an expression. A string that
starts with `=` is an expression; a string that starts with `==` is the
literal text after the first `=`.

```json
{"type": "text", "text": "Volume"}
{"type": "text", "text": "=format('{}%', payload.volume)"}
{"type": "text", "text": "==sign"}
```

The file is checked when it loads: a misspelled property, a wrong theme name,
or an expression that doesn't parse fails the file with the path to it, as in
`column: row: text: in expression "payload.(" at character 8: expected a
field name after '.'`.

Expressions read:

| Name | Value |
|---|---|
| `payload` | the view's payload |
| `local` | the file's `local` values |
| `item`, `index` | inside a `for`: the item and its position from 0 |
| the `as` name | inside a `for` with `"as": "app"`: the item, under that name, also in nodes nested in another `for` |
| `value` | in a change action: the slider's position, the switch's state, the picked option, the field's text |
| `state('module')` | the module's published state; the view redraws when it changes |
| `live('module')` | the last passing value the module sent, like the audio meters |

Paths: `payload.output.volume`, `payload.apps[0]`, `item['name']`,
`payload.apps.length`. A missing field is `null`, never an error, so
`payload.a.b.c` works on any payload.

Operators, loosest first: `?:`, `??`, `||`, `&&`, `==` `!=` (also `===`
`!==`), `<` `<=` `>` `>=`, `+` `-`, `*` `/` `%`, then `!` and unary `-`.
Literals: numbers, `'text'` or `"text"`, `true`, `false`, `null`, and lists
`[1, 2]`. They behave as in JavaScript: `+` joins when either side is text,
`a || b` gives `a` when it is true and `b` otherwise, `a ?? b` gives `b` only
when `a` is `null`, and arithmetic on something that isn't a number gives
`null`.

Functions:

| Function | Gives |
|---|---|
| `format('{} of {}', a, b)` | text; each `{}` takes the next argument, `{{` and `}}` are braces |
| `round(x)`, `round(x, 2)` | `x` to a whole number, or to 2 decimals |
| `len(x)` | characters of text, items of a list, fields of an object; 0 otherwise |
| `percent(x)` | `0.42` as `42%` |
| `min(a, b, ...)`, `max(a, b, ...)` | the smallest or largest number |
| `state('m')`, `live('m')` | above |

A property whose expression gives `null`, or something that isn't its type,
keeps its default. Text takes any value; numbers take numeric text; flags take
any value's truth.

## Properties every node takes

| Key | Value |
|---|---|
| `if` | show the node only when true |
| `for` | repeat the node for each item of a list (or each value of an object) |
| `as` | another name for `item` in this `for` |
| `key` | what tells repeated nodes apart, like `=item.id`, so a control keeps its state when the list changes; the index by default |
| `width`, `height` | pixels, `fill` (all the parent gives), or a theme size: `control`, `row`, `tile` |
| `grow` | `true`: take the free space along the parent row or column |
| `padding`, `padding-x`, `padding-y` | a theme space |
| `background`, `border` | a theme color; `border` draws one pixel |
| `radius` | a theme radius |
| `opacity` | 0 to 1 |
| `on-click` | an action; buttons, icon buttons, tiles and list rows take it as their own click, any other node becomes clickable |

Keys are kebab-case. Colors, spaces, radii and text sizes are theme names
only, so a view follows the user's theme. Widths and heights may be pixels.

## Node types

| `type` | Properties | Notes |
|---|---|---|
| `column`, `row` | `children`, `gap`, `align` (start, center, end, stretch), `justify` (start, center, end, between, around) | a row centers its children across by default, a column keeps them at the start |
| `stack` | `children` | the first child sets the size; the others cover it, centered |
| `scroll` | `children`, `gap`, `horizontal` | give it a `height` (or `width`) |
| `text` | `text`, `size`, `weight`, `color`, `wrap`, `align` (start, center, end) | one line unless `wrap` |
| `rolling-text` | `text`, `size`, `weight`, `color` | characters roll when they change |
| `symbol` | `name`, `size` (pixels, 18), `color`, `filled` | Material Symbols names: `volume`, `wifi`, `music` |
| `image` | `source`, `size` (pixels, 32) | an absolute path, a `file://` URL, or an icon theme name |
| `button` | `text`, `icon`, `tone` (neutral, accent, danger, ghost), `disabled` | |
| `icon-button` | `icon`, `size`, `tone` (ghost by default), `disabled` | |
| `slider` | `value` (0 to 1), `icon`, `on-change`, `on-release` | `value` in the actions is the new position |
| `switch` | `checked`, `on-change` | |
| `segmented` | `options` (`[{"value", "label", "icon"}]`), `value`, `on-change` | `value` in the action is the picked option's |
| `tile` | `icon`, `title`, `subtitle`, `checked`, `tone` (accent, danger), `horizontal` | a control center tile |
| `list-row` | `icon` or `image`, `title`, `subtitle`, `selected`, `flat`, `marker`, `trailing` (a node) | |
| `progress` | `value`, `color` | a flat bar |
| `wavy-progress` | `value`, `playing`, `on-change`, `on-release` | waves while playing; draggable only with an action |
| `wavy-ring` | `value`, `size` (64), `wavy`, `color`, `thickness` (4), `track` (raised), `track-opacity` (1), `child` | `track-opacity` scales the track color's alpha, like `Qt.alpha` |
| `shape` | `shape` (circle, pentagon, cookie, clover, burst, hexagon, octagon, squircle, pill), `size` (40), `child` | in the accent color |
| `badge` | `count` | hidden at 0 |
| `text-field` | `placeholder`, `text`, `masked`, `area`, `on-change`, `on-submit` | `text` is set again whenever its value changes; `value` in the actions is the field's text; Enter submits, Ctrl+Enter in an area |
| `spacer` | `size` (a theme space) | without `size` it takes all the free space |
| `view` | `module`, `view`, `payload` | another view, native or declarative, by name |

## Theme names

| Kind | Names |
|---|---|
| colors | `background`, `surface`, `raised`, `highlight`, `foreground`, `muted`, `accent`, `on-accent`, `danger`, `success`, `border`, `shadow`, `transparent` |
| spaces | `none`, `tiny`, `small`, `medium`, `large`, `huge`, `padding` (the island's) |
| radii | `none`, `small`, `medium`, `large`, `surface` (cards), `field`, `control`, `full` |
| text sizes | `caption`, `body`, `label`, `subtitle`, `title`, `headline`, `display` |
| weights | `body`, `label`, `title` |

The island is `background`; cards on it are `surface`, controls on cards
`raised`.

## Actions

| Action | Does |
|---|---|
| `{"command": ["audio", "volume", "output", "=round(value * 100)"]}` | runs a module action, like `mochi ipc audio volume output 40`; each part may be an expression, and arguments are sent as text |
| `{"event": "click"}`, `{"event": "dismiss"}` | tells the module what happened to its activity |
| `{"set": "tab", "value": "=value"}` | changes `local.tab` and redraws |
| `[action, action]` | each in order |

An action reads the names where its node is: inside a `for`, `item`,
`index` and the `as` name are the clicked row's.

## A fuller example

A small mixer for the audio module's payload: a header from
`payload.output`, a volume slider that sends the level when let go, and a
choice between the apps and the outputs, each a list.

```json
{
  "local": {"tab": "apps"},
  "root": {
    "type": "column",
    "width": 380,
    "gap": "medium",
    "padding": "large",
    "align": "stretch",
    "children": [
      {
        "type": "row",
        "gap": "medium",
        "children": [
          {
            "type": "shape",
            "shape": "cookie",
            "child": {"type": "symbol", "name": "=payload.output.icon ?? 'volume'", "color": "on-accent"}
          },
          {
            "type": "column",
            "grow": true,
            "children": [
              {"type": "text", "text": "=payload.output.description ?? 'No output'", "weight": "title"},
              {"type": "text", "size": "caption", "color": "muted",
               "text": "=!payload.connected ? 'Not connected' : payload.output.muted ? 'Muted' : format('{}%', payload.output.volume)"}
            ]
          },
          {
            "type": "icon-button",
            "icon": "=payload.output.muted ? 'volume-off' : 'volume'",
            "on-click": {"command": ["audio", "mute", "output", "toggle"]}
          }
        ]
      },
      {
        "type": "slider",
        "icon": "volume",
        "value": "=(payload.output.volume ?? 0) / (payload.max_volume ?? 100)",
        "on-release": {"command": ["audio", "volume", "output", "=round(value * (payload.max_volume ?? 100))"]}
      },
      {
        "type": "segmented",
        "value": "=local.tab",
        "options": [
          {"value": "apps", "label": "=format('Apps ({})', len(payload.apps))", "icon": "music"},
          {"value": "outputs", "label": "Outputs", "icon": "speaker"}
        ],
        "on-change": {"set": "tab", "value": "=value"}
      },
      {
        "type": "column",
        "if": "=local.tab == 'apps'",
        "gap": "tiny",
        "align": "stretch",
        "children": [
          {
            "type": "list-row",
            "for": "=payload.apps",
            "as": "app",
            "key": "=app.id",
            "icon": "=app.playing ? 'music' : 'pause'",
            "title": "=app.name",
            "subtitle": "=app.muted ? 'Muted' : format('{} · {}%', app.title, app.volume)",
            "on-click": {"command": ["audio", "mute", "=app.name"]},
            "trailing": {"type": "badge", "count": "=len(app.streams)"}
          }
        ]
      },
      {
        "type": "column",
        "if": "=local.tab == 'outputs'",
        "gap": "tiny",
        "align": "stretch",
        "children": [
          {
            "type": "list-row",
            "for": "=payload.outputs",
            "key": "=item.name",
            "icon": "=item.icon",
            "title": "=item.description",
            "selected": "=item.default",
            "marker": true,
            "on-click": {"command": ["audio", "output", "=item.name"]}
          }
        ]
      }
    ]
  }
}
```

This file, the hello plugin's two views, and one with every node type are in
`crates/mochi-ui-kit/src/declarative/examples/`.

## Trying a view

Without a daemon, on any compositor with layer shell:

```sh
cargo run -p mochi-ui-kit --example declarative -- views/Mixer.json payload.json
cargo run -p mochi-ui-kit --example declarative -- --schema > view.schema.json
```

The first shows the view at the top left of `HEADLESS-1` (set
`GALLERY_OUTPUT` for another output). With `MOCHI_SOCKET` set, its actions go
to that daemon. The second prints the JSON schema, which editors use to
complete and check files through `"$schema"`.

## Limits

- No animations of your own. Controls animate themselves (`rolling-text`,
  sliders, switches, `wavy-progress`), and the island animates its size.
- No keyboard shortcuts besides the text field's.
- `stack` centers its overlays; there is no way to pin one to a corner.
- `image` is square and has the small radius.
- A view built from a file keeps the file it was built with; a saved change
  shows the next time the view is built.
