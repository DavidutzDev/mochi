# Merge 1: wave 0 units B, C, D, F and H into mochi-gpui

## What was merged

Each branch went in with `git merge --no-ff`, in this order:

| Branch | Head | Merge commit |
|---|---|---|
| gpui/W0-B (runtime core) | c10291a | e6afdd5 |
| gpui/W0-C (drawn controls) | 9ca1f19 | 3ecdf47 |
| gpui/W0-D (interactive controls) | a329fc8 | a2562a6 |
| gpui/W0-F (screencopy) | ea19b9e | 1fe9aa1 |
| gpui/W0-H (lock face spike) | b346a5e | 247053f |

No merge stopped on a conflict. The only files more than one branch touched
were `Cargo.lock` and `crates/mochi-ui-kit/Cargo.toml`.

## Integration fix

02b911f. W0-C and W0-D each added the same `[dev-dependencies]` section
(`gpui_platform`, for their gallery examples) at different places in
`crates/mochi-ui-kit/Cargo.toml`. Git merged both hunks without a conflict,
which left the table declared twice. The fix keeps one section. `Cargo.lock`
needed no regeneration: both branches added the same line, and cargo left the
merged lock unchanged.

No Rust source needed changes between units.

## Checks after each merge

- `cargo build --workspace` passed after every merge.
- `cargo test -p mochi-ui-kit -p mochi-ui -p mochi-ui-capture` passed after
  every merge. At the end the kit has 114 passing tests and capture has 13,
  with 6 ignored tests that need a compositor.
- `cargo clippy --no-deps -p mochi-ui-kit -p mochi-ui -p mochi-ui-capture
  --all-targets -- -D warnings` is clean, and so is the same run over all 34
  `mochi-view-*` crates.
- `cargo test -p mochid -p mochi-core` passes, run with a scratch
  `XDG_RUNTIME_DIR` and a dead D-Bus address.
- `mochi-ui --coverage` runs and reports 0/171 views. That is expected
  before wave 1.

## Housekeeping

The worktrees under `/home/davidutz/personal/mochi-gpui-wt/` are removed
along with their target directories. The `gpui/W0-*` branches are kept.
`/home/davidutz/personal/mochi-gpui/target` holds a full debug build of the
workspace.

## Left

- W0-E and W0-G were not part of this merge.
- The units' requests in `docs/gpui-port/requests/` (W0-B, W0-C, W0-D, W0-F)
  are for the kit steward to handle.
- Workspace-wide clippy without `--no-deps` still fails in backend crates
  (`mochi-protocol`'s `large_enum_variant` on `DaemonMessage`), as
  CONVENTIONS.md expects. Those crates are not part of this wave.
