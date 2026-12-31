# Plugin manifest

`mochi-plugin.toml` sits at the root of a plugin and says what it is, what it runs and what it offers. mochid reads it when it starts and on `mochi reload`; `mochi plugins install` reads it before installing, to show you. A key the manifest doesn't know is an error, so typos don't go unnoticed.

A complete one, from the pomodoro example:

```toml
{{#include ../../../examples/plugins/pomodoro/mochi-plugin.toml}}
```

## `[plugin]`

| Key | | |
|---|---|---|
| `id` | required | Its name in `config.toml`, `[module.<id>]`, `mochi ipc <id>` and `Daemon.state("<id>")`. Lowercase letters, digits, `-` and `_`, starting with a letter. It must match the id in plugins.toml, and can't be a builtin module's. |
| `name` | required | What `mochi plugins` shows. |
| `version` | required | The plugin's own version, any text. plugins.lock records it, and `{version}` in a release asset's name is it. |
| `api` | required | The protocol version the backend speaks: `1`. mochid refuses a plugin with another. |
| `description` | | One line about it. |
| `authors` | | A list of names. |
| `homepage` | | A URL. |

## `[backend]`

Leave it out for a plugin of views only, like one that only replaces a builtin view.

| Key | | |
|---|---|---|
| `exec` | required | The program mochid starts, relative to the plugin's directory. |
| `args` | | Its arguments. |
| `build` | | A shell command that builds `exec` from source. `mochi plugins install` runs it with `sh` in the plugin's directory for `git:` and `path:` sources, with `MOCHI_PLUGIN_DIR` set; never for `git-release:`, nor when Nix builds the plugin instead, see [Building with Nix](#building-with-nix). |
| `needs` | | Programs the backend runs, by command name, like `["python3", "ffmpeg"]`. When Nix builds the plugin, they go on the backend's PATH; otherwise `install` lists the missing ones and mochid warns about them when the plugin starts. |
| `kind` | | How Nix builds the backend, when the plugin's files don't tell: `rust`, `node`, `python`, `go` or `files`. See below. |

The backend starts in the plugin's directory, with the socket to mochid as file descriptor 3. See [the plugin protocol](protocol.md#plugin-backends).

### Building with Nix

Mochi can build a plugin with Nix, so people on NixOS, or without the plugin's build tools, can use it: home-manager's `programs.mochi.plugins.<id>.src`, and `mochi plugins install` when Nix is installed but the build's tools or the `needs` aren't. You write no Nix and no hashes: the build follows the lock file the plugin already has, found from its files, or from `kind`:

| `kind` | Found from | What Nix does |
|---|---|---|
| `rust` | `Cargo.lock` | Builds it with cargo, git dependencies included. |
| `node` | `package-lock.json` | Installs the dependencies, and runs `npm run build` when `package.json` has one. |
| `go` | `go.mod` | Builds it with the dependencies in `vendor/`. Without `vendor/` Nix would need a hash, so commit it (`go mod vendor`) or publish releases. |
| `python` | `pyproject.toml` or `requirements.txt` | Runs the backend with a Python that has its dependencies, from nixpkgs' Python packages. |
| `files` | `exec` already there | Uses the plugin as it is: a script, or a release archive with a built binary, which gets patched to find NixOS's libraries. |

In every case the backend ends up at `exec`, with the `needs` on its PATH and `#!/usr/bin/env` lines pointing at them. A program in `needs` that nixpkgs has no package for stops home-manager's build, which can take it from `runtimeInputs`. `mochi plugins install` and Bento go on with a warning, and the backend looks for it on the machine's PATH. For compiled languages without a lock file Nix can read, like Java, publish releases: a release archive works as `src` too.

## `[release]`

For `git-release:` sources.

| Key | | |
|---|---|---|
| `asset` | required | The release asset's file name. `{id}`, `{version}`, `{tag}` and `{arch}` are filled in; `{arch}` is `x86_64` or `aarch64`. |

The asset is a tar archive, compressed or not, holding the plugin as it should be installed, built `exec` included: at the archive's root, or in its only directory.

## `[views]`

| Key | Default | |
|---|---|---|
| `dir` | `"views"` | Where its `.json` views are, relative to the plugin's directory. A plugin with only a `qml/` directory, from before `mochi-ui`, keeps that; its views don't draw, and `mochi plugins list` says they need porting. |
| `overrides` | `[]` | Builtin views it replaces, as `"<module>/<view>"`. The plugin's `<dir>/overrides/<module>/<view>.json` takes the place of the module's view while both are enabled, or its native crate's view when `native` lists the name. |
| `crate` | | The directory of its [native view](native-views.md) crate, like `"ui"`. `mochi plugins install` compiles it into the user's `mochi-ui`. |
| `native` | `[]` | What that crate registers: its own views, like `"Card"`, and the overrides it draws, like `"idle/Pill"`. Needs `crate`. A native view of its own should have a `.json` file too, which shows where the crate isn't built in. |

## `[uses]`

| Key | Default | |
|---|---|---|
| `state` | `[]` | Modules whose published state the backend receives, as `state` messages: once at the start, then on every change, and `null` when the module stops. A module that isn't enabled sends nothing. |

## `[bubbles]`

Where the plugin's bubbles go unless the user moves them. Settings › Island and bubbles › Bubbles shows the plugin there before its first bubble appears; without this table, the plugin shows up there only once it has shown one. Say the same area, group and order the backend's `show_bubble` gives.

| Key | Default | |
|---|---|---|
| `area` | required | `left`, `center-left`, `center`, `center-right` or `right`. |
| `group` | none | Shares a pill with the bubbles of the same group, like the builtin `status`. |
| `order` | `0` | Lower goes further left. |
| `wide` | `false` | It has a wide view with text, so the editor offers the "With text" switch. |

```toml
[bubbles]
area = "right"
```

## `[[actions]]`

One table per action `mochi ipc <id> <action>` runs. mochid checks the words typed against the arguments before the backend sees them, and `mochi ipc <id>` lists the actions with their help.

| Key | | |
|---|---|---|
| `name` | required | One word. |
| `description` | required | One line, for `mochi ipc`'s list. |
| `args` | | A list of arguments, in order. |

An argument:

| Key | Default | |
|---|---|---|
| `name` | required | The name the backend reads it by. |
| `description` | `""` | One line. |
| `kind` | `"string"` | `string`, `int`, `float`, `bool` (`true`/`false`, `on`/`off`, `yes`/`no`) or `choice`. |
| `choices` | `[]` | The words a `choice` takes. |
| `optional` | `false` | May be left out; only trailing arguments can be optional. |
| `rest` | `false` | Takes every remaining word, joined with spaces; only the last argument. |
| `source` | none | Where its values come from, so the settings panel offers them in a menu when an option runs this action: `output`, `app`, `desktop-id`, `player`, `control-center-page`, `audio-output` and the others the builtin modules use. |

The backend gets the arguments as an object: `{"minutes": 25, "label": "Write"}`. A left-out optional argument isn't there.

## `[[contributions]]`

What the plugin offers other modules, like a card or a page for the control center. The view gets the plugin's published state as its `payload`.

| Key | | |
|---|---|---|
| `target` | required | The module it's for, like `control-center`, or `mochi` for the shell itself. |
| `kind` | required | What it is to the target: the control center takes `card` and `page`, the launcher `provider`, and the settings `section`, a view drawn on the module's own page above its options. The shell, `mochi`, takes `preload`: a view it compiles while idle after starting, so the first time it shows doesn't wait for that. A panel the plugin opens on the island is worth it; `{ offered = ["card"] }` compiles the views other modules offer the plugin as those kinds with it. |
| `id` | required | Unique among the plugin's contributions. |
| `view` | | The view's name: its `.json` file without the extension, or what its native crate registers. Kinds without a view, like a launcher `provider`, leave it out. |
| `title` | required | Its heading. |
| `icon` | | A Mochi symbol, like `clock`, or an icon theme name. |
| `order` | `0` | Lower comes first. |
| `options` | | Anything else the target reads, like `{ span = 2, rows = 1 }` for a control center card two columns wide and one row tall. A card with `rows` gets a view sized to fill them, about 45 pixels tall for one row and 153 for two; without it, the control center measures the view. A control center card opens its plugin's page when clicked; `{ page = "<id>" }` picks which, when there are several. A launcher provider takes `prefix`, `search` and `pick`: see [Launcher providers](launcher-providers.md). |

## `[settings]`

How the [settings panel](modules/settings.md) shows the options in `settings.toml`. Each option's kind and default come from its `# key = value` line there, and its description from the comment above the line. A `[settings.<key>]` table adds what the line can't say. An option in a table is named with dots: `[settings."cpu.notice"]`.

| Key | | |
|---|---|---|
| `choices` | | The values it takes: the panel shows them to pick from. |
| `min`, `max` | | A number's range. With both, the panel shows a slider. |
| `color` | `false` | A `#rrggbb` or `#aarrggbb` color, with a picker. |
| `font` | `false` | A font family, picked from the fonts installed. |
| `optional` | `false` | It may be left unset. |
| `description` | | In place of the comment in `settings.toml`. |

```toml
[settings.units]
choices = ["metric", "imperial"]

[settings.refresh_minutes]
min = 5
max = 120
```

An option without a table shows as its default's kind: a switch, a number, a text field or a list. A table by default, like a map of names, is edited as TOML.

## `settings.toml`

Not part of the manifest, but next to it by convention: the plugin's `[module.<id>]` section with every setting commented out at its default, for users to copy into `config.toml`. The backend gets the section in `hello`, and the settings panel shows each setting from it.

## `panel.toml`

Also next to the manifest, and optional: how the plugin's page reads in the settings panel. Without it, an option is called by its key and explained by its comment in `settings.toml`. Those comments are for people who edit the files, so a plugin with more than a few options reads better with a `panel.toml`.

```toml
title = "Weather"
summary = "The forecast on the island and in the control center."
find = "rain temperature"

[[group]]
title = "Forecast"

[[group.option]]
key = "refresh_minutes"
title = "Get it every"
unit = "min"

[[group.option]]
key = "units"
title = "Units"
choices = { metric = "°C and km/h", imperial = "°F and mph" }

[[group]]
title = "Exact position"
advanced = true

[[group.option]]
key = "latitude"
title = "Latitude"
when = { city = "" }
```

The page has `title`, `summary`, `find` and its groups. A `[[group]]` is a card of options with a `title`, a `help` line and, with `advanced = true`, a place under Advanced options. A `[[group.option]]` takes:

| Key | |
|---|---|
| `key` | The option's key in `settings.toml`, with dots for one in a table, like `cpu.notice`. |
| `title` | What it's called. |
| `help` | A sentence under the title, when the title isn't enough. |
| `find` | Other words people may search it by. |
| `unit` | What a number counts: `ms`, `s`, `min`, `h`, `%`, `px`, or a word like `files`. A key that ends in `_ms`, `_seconds`, `_minutes` or `_hours` has its unit already. |
| `empty` | What an empty value or a 0 means, like "Never". |
| `choices` | What each value is called: `{ a = "First" }`, or `{ a = { title = "First", help = "What it does." } }`. |
| `when` | The options it depends on, by key. It shows when each has the value given, or one of a list. `"*"` is any value but an empty one. |
| `min`, `max` | A number's range, when the manifest gives none. |
| `control` | `number` for a field with - and + in place of the slider a number with both `min` and `max` gets, `order` for a list whose order counts. |
| `advanced` | It goes under Advanced options. |
| `[[group.option.entry]]` | For a table of tables, how each entry's options read, with the same keys. |

An error in the file is logged, and the page reads as if there were none. `examples/plugins/meteo` has one.
