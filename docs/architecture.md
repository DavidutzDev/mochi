# Architecture

For working on Mochi itself. The book's [How it works](book/src/how-it-works.md) explains the design to users; this page says where each part lives in the code and how a change travels through it.

## Crates

| Crate | What it holds |
|---|---|
| `crates/mochi-protocol` | The messages between `mochid`, the UI, the CLI and plugin backends, the theme's types, `API` and the version. Everything else depends on it. |
| `crates/mochi-core` | The `Module` trait and `ModuleCtx`, the arbiter that decides what each island shows, bubbles, `config.toml` and `theme.toml`, the settings panel's changes (`changes.rs`), the writer of the shell directory, and the UI's supervisor. |
| `crates/mochi-compositor` | Workspaces, windows and outputs from standard Wayland protocols, with per-compositor extras behind one handle. |
| `crates/mochi-plugins` | Plugin manifests, `plugins.toml` and its lock file, installing plugins, and Bento's registry and packages. |
| `crates/mochid` | The daemon: the loop, the module runner, the socket, the settings store, plugins as modules, Bento's commands, the session lock and `mochid doctor`. |
| `crates/mochi` | The `mochi` CLI. |
| `crates/mochi-sdk` | The SDK for plugin backends written in Rust, and with its `ui` feature for native plugin views. |
| `crates/mochi-ui` | `mochi-ui`, the interface: the shell windows, the `mochi` module's own views, the lock face and the command line. |
| `crates/mochi-ui-kit` | The kit every view is built on: the theme, the daemon client, the view registry, the controls and the declarative views. |
| `crates/mochi-ui-capture` | Screen copies for the views that show the screen. |
| `crates/mochi-lock` | The lock screen's own process: the session lock, PAM, and the private display `mochi-ui --lock-face` draws on. |
| `modules/<id>` | One crate per builtin module: `src/`, `ui/` with its views (crate `mochi-view-<id>`), `settings.toml`, the commented example that also feeds the settings panel and the docs, and `panel.toml`, what the panel calls its options. |

## The daemon loop

`crates/mochid/src/daemon.rs` owns all state and is the only place it changes. `Daemon::run` selects over the socket's connections, the modules' requests and exits, the UI process's events, the compositor's outputs and the system's light or dark preference. After each event it ticks the islands' timers and sends what changed to the UI.

Modules run on tasks of their own (`crates/mochid/src/modules.rs`, `Runner`). They never touch the daemon's state: they send `ModuleRequest`s (present an activity, show a bubble, publish state, call another module) and receive `ModuleEvent`s (commands, clicks, settings). `ctx.call` reaches another module's action through the daemon, which checks it against the action's declared arguments first.

`Daemon::apply` makes the running modules match a config: it starts new ones, stops removed ones, restarts those whose settings changed (unless the module applies them live), writes the shell directory, and asks the UI to reload its views when a module is new to it.

## The UI

`mochi-ui` (`crates/mochi-ui`) draws the interface with GPUI: the island, the bubbles, the overlays, the virtual screens and the desktop widgets' windows, on every monitor. `Supervisor`, in `crates/mochi-core/src/supervisor.rs`, starts it with `--path $XDG_RUNTIME_DIR/mochi/shell --no-color`, restarts it with a backoff when it exits, and gives up after repeated failures. It runs the `mochi-ui` next to `mochid`, or the one `mochi plugins install` built with plugins' native views while that one fits the installed plugins, or the program `mochid --ui` names.

The views are compiled in. Each builtin module's views are a crate of their own, `modules/<id>/ui` (`mochi-view-<id>`), built on `crates/mochi-ui-kit`, the kit: the theme, the daemon client, the view registry, the controls and the declarative views' renderer. `crates/mochi-ui/src/views.rs` registers every view crate, and Mochi's own views, like the hidden bubbles' list or the dev bubble, are in `crates/mochi-ui/src/mochi_views` under the module name `mochi`. `crates/mochi-ui-capture` copies the screen for the capture, colors and share modules.

`mochi_core::assets` writes the shell directory: links to the fonts, and the view files of plugins, `.json` declarative views and the files that override a builtin view. A builtin module writes nothing there; its `assets()` lists its view names, `Assets::Names`, which mochid checks contributions and activities against.

`mochi_ui_kit::daemon` is the UI's one connection. On `hello` the daemon sends everything again: modules, contributions, each module's state, what each island shows, bubbles and the theme. Nothing in the UI has to survive a restart. A module turned on sends `reload_views`, and mochi-ui reads the plugins' view files anew the next time it builds a view; a change of overrides, or of the plugins' native build, restarts it.

The registry looks a view up as `(module, view)`: a plugin's `.json` file in `modules/<module>/<View>.json` first, then a plugin's native override while that plugin runs, then the builtin. A view gets the module's state or the activity's payload as its payload.

The lock screen is `mochi-ui --lock-face`, which `mochi-lock` starts on its own private display with lavapipe, Vulkan on the CPU, and a shell directory the lock module writes.

## Contributions

Modules offer each other views with `ContributionSpec::new(target, kind, id, view, title)`: cards and pages for `control-center`, providers for `launcher`, widgets for `widgets`, steps for `tour`, a `section` for `settings`. The UI reads them with `Daemon.offered(target, kind)`. A contribution whose view is missing is dropped with an error at start.

## Configuration and the settings panel

`config.toml` and `theme.toml` are read as tables. `crates/mochid/src/settings.rs`, the `Store`, lays the panel's changes from `changes.toml` over them, and what's being tried over those, then checks the result as the daemon would run it. A refused change never applies. The panel's pages come from each module's settings schema (`schemars`), which gives each option its kind and default, and its `panel.toml`, which gives it a name, a group and the everyday words the search finds it by, so a setting needs no UI code. The shell's own pages have theirs in `crates/mochi-core/defaults/panel/`. An option a `panel.toml` leaves out shows by its key, with the comment from `settings.toml`; the test `every_option_has_its_words` fails for a builtin module that leaves one out. `categories` in `settings.rs` puts the pages in the sidebar's places, and each plugin in its own under the Plugins heading.

Renamed module ids keep working through `mochi_protocol::RENAMED_MODULES`: the config is migrated when read, and commands and plugin manifests resolve the old id.

## Plugins

A plugin is a module from outside the binary: a manifest, views (`.json` files, or a crate of native views), and usually a backend that `mochid` starts and talks to over the socket with the same messages builtins use (`crates/mochid/src/plugins.rs`). `mochi plugins install` resolves sources into the lock file and builds them. Bento, in `crates/mochi-plugins/src/bento.rs` and `crates/mochid/src/bento/`, installs and shares themes, plugins and whole setups.

## One shell per session

`crates/mochid/src/session.rs` holds a lock per Wayland display in `$XDG_RUNTIME_DIR/mochi`, so a second daemon refuses to start. A dev daemon, the default of a debug build, sends the holder `step_aside`: it stops its modules and the UI, waits for the dev daemon's process to end, and starts again in the same process.

## Tests

- Unit tests next to the code, `cargo test --workspace`.
- End-to-end tests in `crates/mochid/tests` run the real daemon with a fake UI program and play the UI and the CLI over the socket.
- `views_check` in mochid compares each builtin module's `VIEWS` with mochi-ui's registry, so a view a module names but mochi-ui lacks fails the build.
- `crates/mochi-core/tests/design.rs` rejects raw sizes and colors in the view crates; see [Writing views](views.md).
- `crates/mochid/tests/record.rs`, ignored by default, runs the real mochi-ui in a Wayland session.
- `nix build .#mochi` runs all of them in a release build.

## Releases

A version tag runs `.github/workflows/release.yml`, which builds the archives, publishes the release from the changelog's section, and records it for the Nix and Arch packages. `RELEASING.md` has the steps. The universal installer, `install.sh`, installs and updates from those releases, and the updater module offers the update in the settings.
