# W0-F requests

## Optimize `mochi-ui-capture` in dev builds

What: in the root `Cargo.toml`, next to the existing `image` entry:

```toml
[profile.dev.package.mochi-ui-capture]
opt-level = 3
```

Why: in a debug build, a live `screencopy_view` with `max(640, 360)` shows
about 4 frames a second. A release build shows 30, which is the cap. The
time goes to the per-pixel conversion: transform, format and 2x2
averaging over a 1280x720 buffer, unoptimized. It runs on the capture
thread, so the UI stays responsive, but the share picker's live previews
and any test that drives them in a dev build look broken. The `image`
package already gets `opt-level = 3` for the same reason.

The root `Cargo.toml` belongs to the kit steward, so I did not change it.
