# Native views

A Rust plugin can draw its views with GPUI, the toolkit `mochi-ui` is written in, using the same kit as Mochi's own modules: the theme, the daemon client, buttons, sliders, rolling text, the edge light, and everything else in `mochi-ui-kit`. Native views can do what [declarative views](declarative-views.md) can't, like drawing on a canvas or running their own animations.

GPUI has no stable binary interface, so `mochi-ui` can't load a native view at run time. `mochi plugins install` compiles the plugin's view crate into a `mochi-ui` of the user's own instead. That takes a Rust toolchain or Nix, and a release archive can't carry native views. Ship each native view as a `.json` view too: `mochi-ui` draws the `.json` file wherever the native view isn't built in.

`examples/plugins/pomodoro` has both: `views/` holds `Bubble.json`, `Card.json` and `Done.json`, and `ui/` is a crate drawing the same three natively.

## The crate

A library next to the backend, in `ui/` for instance:

```toml
# ui/Cargo.toml
[package]
name = "mochi-plugin-pomodoro-ui"
version = "0.1.0"
edition = "2024"

[dependencies]
mochi-sdk = { git = "https://github.com/DavidutzDev/mochi", tag = "v0.4.8", features = ["ui"] }
serde = { version = "1", features = ["derive"] }
```

The `ui` feature adds `mochi_sdk::ui`, the kit, and `mochi_sdk::gpui`. Use the tag of the Mochi version you build for. A backend leaves the feature off and never links GPUI. The crate can use the crates Mochi itself depends on; for anything else, Nix's build fails, since it only has Mochi's vendored crates.

The crate exports `register`, which registers each view under the plugin's id:

```rust
use mochi_sdk::ui::Registry;

pub fn register(reg: &mut Registry) {
    reg.register::<Bubble>("pomodoro", "Bubble");
    reg.register::<Card>("pomodoro", "Card");
    reg.register::<Done>("pomodoro", "Done");
}
```

A view is a GPUI view that also implements `MochiView`: `new` gets the first payload, `set_payload` each later one.

```rust
use mochi_sdk::gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div};
use mochi_sdk::ui::{ActiveTheme as _, MochiView, Value, ViewInit, payload};
use serde::Deserialize;

#[derive(Default, Deserialize)]
#[serde(default)]
struct Payload {
    text: String,
}

struct Hello {
    payload: Payload,
}

impl MochiView for Hello {
    fn new(value: &Value, _: ViewInit, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self { payload: payload(value) }
    }

    fn set_payload(&mut self, value: &Value, _: &mut Window, cx: &mut Context<Self>) {
        self.payload = payload(value);
        cx.notify();
    }
}

impl Render for Hello {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        div().h(t.row_height).px(t.padding).flex().items_center()
            .child(t.text(self.payload.text.clone()).font_weight(t.weight_title))
    }
}
```

`payload(value)` reads the payload into your type and falls back to its default on a mismatch, so a view never fails on what the backend sends. `cx.daemon().command("pomodoro", "pause", [])` runs an action, and `Daemon::watch_state("media", cx)` with `cx.daemon().state("media")` reads another module's state. The pomodoro crate shows a canvas ring, rolling text, buttons and a one-time edge light.

## The manifest

```toml
[views]
crate = "ui"
native = ["Bubble", "Card", "Done"]
```

`crate` is the crate's directory. `native` lists what it registers, so mochid knows the views exist even without a `.json` file. See [Plugin manifest](plugin-manifest.md#views).

## Building it in

`mochi plugins install` builds the backend, then writes a small Cargo project in `~/.local/state/mochi/ui-host/` that depends on `mochi-ui` and on the view crate of every installed plugin that has one. It builds it in `~/.cache/mochi/ui-host-target/` and installs the binary as `~/.local/state/mochi/ui/mochi-ui`, with a `stamp.json` holding the Mochi version and a hash of each view crate. The first build compiles GPUI and takes a few minutes; later ones take seconds.

mochid runs that `mochi-ui` while its stamp fits: same Mochi version, same plugins with view crates, no crate edited since. Otherwise it runs the stock `mochi-ui`, which draws the `.json` views, and `mochi plugins list` says which plugin needs `mochi plugins install`. Install, update and remove all rebuild it when needed, and mochid restarts the interface to switch. When that `mochi-ui` exits 5 times in 30 seconds, mochid runs the stock one instead, until the next restart or `mochi reload`.

Three environment variables change how it builds:

| Variable | |
|---|---|
| `MOCHI_SOURCE` | A Mochi checkout to build against, instead of the version's tag on GitHub |
| `MOCHI_UI_PROFILE` | `dev` for a quick unoptimized build while working on views; `release` by default |
| `CARGO_TARGET_DIR` | Where to build, instead of `~/.cache/mochi/ui-host-target` |

While working on a view crate, list the plugin with a `path:` source and run `mochi plugins install` after each change. A `dev` build takes a few seconds once GPUI is built.

## With Nix

The home-manager module builds the same `mochi-ui` for plugins Nix builds, those given as `src` or `package`, and points mochid at it with `MOCHI_UI_HOST_DIR`. Plugins given as a source string get theirs from `mochi plugins install`; mixing both kinds with native views isn't supported. On NixOS, a `mochi-ui` that `mochi plugins install` built outside a dev shell can't load the Wayland library, so mochid falls back to the stock one: use the home-manager module there. The flake has the builder as `mochi.lib.buildUi pkgs { plugins = { pomodoro = <plugin directory>; }; }`.

## Replacing builtin views

A native view can replace a builtin one. List it in `overrides` and in `native`, and register it with `override_view` and the plugin's id:

```toml
[views]
overrides = ["idle/Pill"]
crate = "ui"
native = ["idle/Pill"]
```

```rust
reg.override_view::<Pill>("my-plugin", "idle", "Pill");
```

It shows while the plugin is enabled and its crate is built in. With the stock `mochi-ui`, the builtin view shows: a native override has no `.json` stand-in.

## Limits

- A panic in a native view stops the whole interface; mochid restarts it.
- A plugin's native view wins over any `.json` file for the same view, another plugin's override included. Override a plugin's native view natively.
