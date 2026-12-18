# U-D requests

## mochi-ui: install the declarative loader

`crates/mochi-ui/src/lib.rs`, in `run_with`, after `extra(&mut registry)`:

```rust
if let Some(dir) = &options.shell_dir {
    mochi_ui_kit::declarative::install(&mut registry, dir.clone());
}
```

`options` is built after the registry today, so `Options::from_env` has to
move up. Without this no declarative file is read: the registry has the hook
(`set_declarative`) but nothing sets it. Signature:

```rust
pub fn install(registry: &mut Registry, shell_dir: PathBuf);
```

## mochi-ui: let `view` nodes build through the registry

A `view` node embeds another view by name. The kit can't reach the
registry, which `mochi-ui` keeps in its `Views` global, so it asks for a
builder. In `run_with`, after `cx.set_global(Views(..))`:

```rust
mochi_ui_kit::declarative::set_host(
    |module, view, payload, init, window, cx| {
        let views = cx.global::<Views>().0.clone();
        views.build(module, view, payload, init, window, cx)
    },
    cx,
);
```

Without it a `view` node shows its `module/view` name in muted text.

## mochi-ui: `--schema`

PLAN.md section 3 wants `mochi-ui --schema`. Print
`mochi_ui_kit::declarative::schema()` (a `serde_json::Value`) pretty, and
exit. Until then the kit example does it:
`cargo run -p mochi-ui-kit --example declarative -- --schema`.

## Kit: gpui `test-support` as a dev-dependency (optional)

`crates/mochi-ui-kit/Cargo.toml` `[dev-dependencies]`:
`gpui = { workspace = true, features = ["test-support"] }`. With it the
declarative views could be rendered in unit tests (`TestAppContext`) instead
of only on headless Sway. Today the tests check the parsed tree and the
`for` and `if` expansion (`declarative::node::instances`, the same function
the renderer uses), and screenshots cover the drawing.

## F1: the asset writer

`views/<View>.json` in a plugin has to be linked to
`<shell_dir>/modules/<module>/<View>.json`, and
`views/overrides/<module>/<View>.json` to the overridden module's folder
(PLAN.md section 3, overrides). `declarative::path(shell_dir, module, view)`
gives the path the loader reads.
