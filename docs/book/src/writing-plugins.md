# Writing plugins

A plugin is a directory, usually a git repository, with a manifest, views and a backend:

```
my-plugin/
  mochi-plugin.toml     what it is, what it runs, what it offers
  settings.toml         its commented [module.<id>] section, for users
  panel.toml            what the settings panel calls its options, if you like
  views/                its views, as .json files
  src/, Cargo.toml      the backend's source, for a Rust backend
  ui/                   native GPUI views, for a Rust plugin that wants them
```

The repository has example plugins to copy:

| Example | Shows |
|---|---|
| `examples/plugins/pomodoro` | Native views in `ui/` with `.json` views as their stand-ins. A Rust backend: a countdown bubble updated every second, island notices, actions with arguments, a control center card with buttons, watching the media module's state |
| `examples/plugins/meteo` | A Rust backend fetching from the web on a timer, settings with a place and units, a control center card and a forecast view. Mochi has a [weather module](modules/weather.md) of its own; this is the same idea as a plugin |
| `examples/plugins/emoji` | A Rust backend that is a [launcher provider](launcher-providers.md): an emoji picker with no views |
| `examples/python/hello` | A Python backend with a small SDK of its own: see [Making an SDK](custom-sdks.md) |

To work on a plugin, list it with a `path:` source and install it, which runs its build:

```toml
# ~/.config/mochi/plugins.toml
[plugins.pomodoro]
source = "path:~/code/mochi-pomodoro"
```

```sh
mochi plugins install pomodoro   # builds it; mochid reloads
```

A `.json` view saved under `mochid --dev` shows the next time the view is built. After rebuilding the backend, `mochi reload` restarts it: mochid restarts a plugin whose manifest or backend changed.

## The manifest

`mochi-plugin.toml` at the plugin's root names the plugin, its backend, its actions and what it offers. The smallest one, for a plugin of views only:

```toml
[plugin]
id = "clock"
name = "Big clock"
version = "0.1.0"
api = 1

[views]
overrides = ["idle/Pill"]
```

A plugin with a backend adds `[backend]` with the program and the command that builds it, and usually `[[actions]]` and `[[contributions]]`. [Plugin manifest](plugin-manifest.md) lists every key.

## Views

Every plugin can ship declarative views: one `.json` file per view in `views/`, a tree of the kit's controls with properties bound to the payload. `mochi-ui` draws them with the same controls and theme as the builtin views, whatever language the backend is in. [Declarative views](declarative-views.md) has the format.

A Rust plugin can also draw its views natively, with GPUI and the kit Mochi's own views use, in a crate `mochi plugins install` compiles into the user's `mochi-ui`. Keep a `.json` file for each native view: it shows wherever the native one isn't built in, like with a release archive. See [Native views](native-views.md).

An activity or bubble names a view by its file name without `.json`, or by the name its native crate registers, and a view gets the activity's payload. A view reads its plugin's state with `state('<id>')` (in Rust, `cx.daemon().state("<id>")`) and runs its actions with a `command` action (`cx.daemon().command("<id>", "<action>", [args])`).

Views written in QML, in `qml/`, from before `mochi-ui`, don't draw any more. `mochi plugins list` says so for each such plugin, and its backend keeps running. Port each file to a `.json` view in `views/`, like the examples did: `examples/plugins/meteo` and `examples/python/hello` have only `.json` views, and `examples/plugins/pomodoro` has a native crate too.

A control center card or page gets the plugin's published state as its payload. The control center draws the card's frame and title, so the view only draws what goes inside, filling the width it's given. A `.json` card steps aside through the file's `hidden` key, a native one through `MochiView::hidden`.

### Replacing builtin views

`overrides = ["idle/Pill"]` puts the plugin's `views/overrides/idle/Pill.json` in place of the idle module's `Pill` view, while both modules are enabled. It gets the same payload as the view it replaces. Without the plugin, the builtin view is back; mochid restarts the interface when an override comes or goes. An override that fails to load, with a misspelled property for example, gives way to the builtin view, and `mochid`'s log has the error. A Rust plugin can replace a view natively instead, see [Native views](native-views.md#replacing-builtin-views). When two plugins replace the same view, the one whose id sorts first wins.

## The backend in Rust

Depend on `mochi-sdk`, and hand your function to `mochi_sdk::run`. It gets a `ModuleCtx` with the same calls as a builtin module's:

```rust
use mochi_sdk::{ActivitySpec, ModuleCtx, ModuleEvent, json};

fn main() -> std::process::ExitCode {
    mochi_sdk::run(run)
}

async fn run(mut ctx: ModuleCtx) -> Result<(), mochi_sdk::Error> {
    while let Some(event) = ctx.next_event().await {
        match event {
            ModuleEvent::Command(command) if command.action == "say" => {
                ctx.present(
                    ActivitySpec::new("Hello")
                        .timeout(std::time::Duration::from_secs(3))
                        .payload(json!({ "text": "Hi" })),
                );
                command.reply(Ok(()));
            }
            ModuleEvent::Command(command) => command.reply(Err("no such action".into())),
            _ => {}
        }
    }
    // mochid closed the connection: time to go.
    Ok(())
}
```

[The Rust SDK](sdk.md) covers settings, activities, bubbles, state, calls, the compositor, logging and testing.

## A backend in any language

A backend is any program that speaks the [plugin protocol](protocol.md#plugin-backends): JSON lines over file descriptor 3. This one, in `sh`, answers an action with an activity. For more than a few lines, a small library helps: [Making an SDK](custom-sdks.md) explains how to write one, with a complete one in Python.

```sh
#!/bin/sh
read -r hello <&3
printf '{"type":"hello","api":1}\n' >&3
while read -r line <&3; do
    case "$line" in
    *'"type":"command"'*)
        id=${line#*\"id\":}
        id=${id%%,*}
        printf '{"type":"present","id":1,"spec":{"compact":"Hello","timeout_ms":3000}}\n' >&3
        printf '{"type":"reply","id":%s}\n' "$id" >&3 ;;
    esac
done
```

## A flake for Nix users

You don't need one: Mochi builds Rust, Node, Python and Go plugins with Nix from their lock files by itself, see [Building with Nix](plugin-manifest.md#building-with-nix). List the programs your backend runs in `[backend] needs`, so they're there wherever it's built.

A flake is for a build Mochi's builder can't guess, like extra native libraries. `mochi plugins install` uses it when Nix is installed, and home-manager can take its package. Copy this next to `mochi-plugin.toml` and adjust it; `mochi.lib.buildPlugin` is the same builder:

```nix
{{#include ../../../examples/plugins/flake.nix}}
```

A flake for a plugin in another language works too, as long as its default package has the backend at the manifest's `exec`, or in `bin/` by the same name.

The `mochi-sdk` dependency must be a `git` one, like `mochi-sdk = { git = "https://github.com/DavidutzDev/mochi", tag = "v0.5.0" }`, not a `path` to your own checkout, or the plugin only builds on your machine.

## Publishing a release

Releases work for the most people: nothing to build, so no compiler, no libraries and no Nix needed, and Mochi patches release binaries to run on NixOS too. Building from source depends on each machine having your plugin's build environment, and Mochi's Nix build covers the usual builds of Rust, Node, Python and Go, not every plugin. Publish releases if your plugin compiles to a binary, and always if it's in a language Mochi can't build with Nix, see [Which source to pick](plugins.md#which-source-to-pick).

For a `git-release:` source, attach an archive to a release on GitHub, on a Forgejo or Gitea like Codeberg, or on a GitLab, named as `[release] asset` says with `{id}`, `{version}`, `{tag}` and `{arch}` (`x86_64` or `aarch64`) filled in. On GitLab, a release's assets are links: give the link that name, and point it at the archive, in the project's package registry for instance. The archive holds the plugin as it should be installed: the manifest, the views and the built `exec`, at its root or in one directory. `mochi plugins install` reads the manifest from the tagged commit first, to show what it will install, then downloads the asset.

The same archive works without a forge too: put it anywhere over HTTPS, and users list it with its hash, as `source = "https://example.org/clock-1.0-x86_64.tar.gz#sha256=<hash>"`, the hash being what `sha256sum` prints for the file. An archive pins one architecture and one version, so `mochi plugins update` never moves it; `git-release:` picks the asset for each machine and finds new releases.

This GitHub Actions workflow does it on every tag: copy it to `.github/workflows/release.yml` in the plugin's repository. It reads the manifest, builds the backend on x86_64 and aarch64, packs the manifest, `settings.toml`, `panel.toml`, the views and the built `exec`, and attaches the archive to the tag's release. A Rust backend is built as a static binary for the musl target rather than with `build`, so it runs on any Linux, NixOS included, with no loader or libraries to find; the binary is the one named like `exec`'s file. For another language it runs `build`; make the binary static if the language can, like Go with `CGO_ENABLED=0`. On another forge, its CI or a release made by hand attaches the same archive.

```yaml
{{#include ../../../examples/plugins/release.yml}}
```
