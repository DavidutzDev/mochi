# W0-F Screencopy: report

Branch `gpui/W0-F`. Owns `crates/mochi-ui-capture/**` and
`crates/mochi-ui-kit/src/screencopy.rs`.

## Done

### `mochi-ui-capture`

- `grab(source, cursor)` copies one frame on a Wayland connection of its own
  and gives up after 5 s without an answer.
- `stream(source, cursor, max)` copies on a thread of its own.
  - The first frame comes at once. After that, each copy is
    `copy_with_damage` (wlr), which the compositor holds until the screen
    changes. ext-image-copy-capture does the same by itself.
  - At most `STREAM_FPS` (30) frames a second, counted from when each copy
    was requested.
  - Only the newest frame is kept, so a slow reader never piles frames up.
  - Dropping the `Stream` sets a stop flag. The thread checks it every
    100 ms, even while the compositor is holding a copy back, then closes
    its connection.
- Outputs go through `wlr-screencopy-unstable-v1` (v1 to v3, shm). If the
  compositor lacks it, they go through `ext-image-copy-capture-v1` with
  `ext-output-image-capture-source-v1`. `MOCHI_CAPTURE=ext` forces the
  fallback, to test it on Sway, which has both.
- Hyprland windows go through `hyprland-toplevel-export-v1`
  `capture_toplevel`. The handle is the low 32 bits of the window address,
  the same value xdg-desktop-portal-hyprland sends.
- The shm buffer is an anonymous memfd, mapped once. A stream reuses it
  while the layout stays the same.
- Frames are BGRA rows with no padding, upright:
  - y-invert and the output transform are already undone. The mapping is
    the one in `mochi-compositor/src/capture.rs`, reimplemented here because
    mochi-compositor is not changed.
  - `Frame::transform` records what the transform was.
  - X formats, and every output copy, get alpha 255.
  - The 8-bit, 10-bit and 24-bit shm formats are read, as in the
    compositor's capture.
- `max` fits the frame inside a box and keeps its aspect. At half size or
  smaller, each output pixel is the average of four samples. Above half
  size, it takes the nearest pixel.
- Additions to the API W0-A declared:
  - `stream_with_wake(.., wake)`: a callback after each frame, so the UI can
    await frames instead of polling.
  - `Stream::ended()`.
  - `Frame::pixel(x, y)`, for the colors picker.
  - `Frame::to_ppm()`, for the capture overlay's `frame-<output>.ppm`.
  - `STREAM_FPS`.
  - `Error` is now `Clone`.
- 13 unit tests:
  - every transform, with y-invert, on both the fast path and the slow path
  - every format, padding dropped, X formats made opaque
  - fit sizes, box averaging, a buffer shorter than its layout refused
  - the window handle
  - the stream slot (newest only, wake across threads, stop on drop)
  - `pixel` and `to_ppm`

### Kit `screencopy.rs`

- `screencopy_view(source)` returns an element. The builder takes
  `.live(bool)`, `.cursor(bool)`, `.max(w, h)`, `.fit(ObjectFit)` (default
  `Contain`) and `.id(..)`. It is `Styled`, so it sizes like a div.
  - It keeps a `Screencopy` entity in keyed element state, keyed by the
    source unless `.id` is given. The copy lives exactly as long as the
    element is rendered.
  - A changed option restarts the copy. Nothing else does.
- `screencopy_view_of(entity)` is for views that hold their own
  `Screencopy`, for example the capture overlay, which needs the frozen bytes.
- `Screencopy` has:
  - `new` (frozen, no cursor, full size), `with_options`, `configure`,
    `refresh` (take the frozen copy again)
  - `frame()`: the bytes of a frozen copy. A live copy keeps no bytes, so
    each frame is not held twice.
  - `image()`, `error()`, `frames()`
- Each frame is converted to a `RenderImage` on the background executor.
  The image it replaces goes to `cx.drop_image(old, None)`, and the last one
  is dropped when the entity is released.

### Examples (`crates/mochi-ui-capture/examples/`)

- `grab.rs` has three modes:
  - `<output> <file.ppm>` writes one copy.
  - `<output> --stream <s> [WxH]` prints frames per second and RSS.
  - `<output> --churn <n>` starts and drops n streams, then counts the
    process's threads.
- `screencopy_view.rs` is a GPUI layer surface on one output. It shows
  another output live on the left (`max(640, 360)`) and frozen on the right,
  and prints frames shown per second and RSS. It also animates a surface on
  the copied output.
- `damage.rs` is a 64 px layer surface that flips color on every frame
  callback, about 157 commits a second on headless Sway. It is a damage
  source faster than the cap.

The examples need `gpui`, `gpui_platform` and `mochi-ui-kit` as
dev-dependencies of `mochi-ui-capture`, all already workspace dependencies.
`Cargo.lock` changes by three lines, all inside the `mochi-ui-capture`
entry.

## Verified on headless Sway (`tools/ui/session.sh w0f`)

- **Exact pixels.** `grab` matches grim pixel for pixel (ImageMagick
  `compare -metric AE` gives 0) in these cases:
  - HEADLESS-1 at 1600x900 through wlr: `/tmp/mg-shots/W0-F/h1.png` and
    `h1-grim.png`.
  - HEADLESS-2 turned 90 degrees, 720x1280, through wlr:
    `/tmp/mg-shots/W0-F/h2-rot.png` and `h2-grim.png`.
  - The same output through ext: `/tmp/mg-shots/W0-F/h2-rot-ext.png`.
- **Errors.** A missing output gives `no output named NOPE`. A Hyprland
  window on Sway gives `Unsupported` (no toplevel export).
- **Frame cap.** With `damage` committing about 157 times a second,
  `grab --stream` gets 30 to 31 frames a second at full size and at
  480x270, through both wlr and ext.
  - Before the fix in `f7cd73a`, the 33 ms were counted from when each
    frame arrived. A copy takes 10 to 17 ms, so streams got only 22 fps.
  - On a static screen, the stream sends no frames after the first.
- **GPUI.** `screencopy_view` in a layer surface, release build: 30 frames
  shown a second for 60 s. Screenshots:
  - `/tmp/mg-shots/W0-F/stream-h1.png`: live on the left, frozen on the
    right. The frozen copy has an older color and bar position.
  - `/tmp/mg-shots/W0-F/demo-h1.png`: the same in an earlier run.
- **Memory stays flat.** Log: `/tmp/mg-shots/W0-F/demo-60s.log`.
  - RSS goes from 186 MB to 194.5 MB in the first 40 s, then stays at
    194.5 MB until 60 s. In those 60 s, 1800 frames of 640x360 (0.9 MB each)
    went through, so frames are not leaking.
  - GPU memory (`nvidia-smi -q -d PIDS`) stays at 76 MiB the whole run.
  - The vendored GPUI's `WindowImageAtlasCache` also frees images whose
    `Arc` is gone, and keeps at most 64 MB of images that are no longer
    drawn. A build with the `drop_image` call removed also stayed flat at
    76 MiB and about 192 MB RSS over 20 s
    (`/tmp/mg-shots/W0-F/demo-nodrop.log`). `drop_image` frees each frame
    at once instead of when the cache gets to it. It is kept, as the plan
    asks.
- **Dropped streams clean up.** `grab --churn 30` started 30 streams and
  dropped each. The process had 3 threads right after and 1 thread 300 ms
  later. Sway's open descriptors went back from 56 to 52 once `damage`
  exited, so no connection was left behind.

## Differences from the plan and QML

- Frames come upright. The plan's `Frame` has a `transform` the kit would
  have to undo, but GPUI can't rotate an image (no transform on `img`).
  The capture crate undoes it while converting, which costs nothing extra,
  and `transform` is only for information.
- QML's `ScreencopyView` scales with the GPU. Here a `max` copy is made
  small on the CPU, in the capture thread, before it reaches GPUI.
- The colors overlay's exact pixel read (daemon-side, through
  `mochi-compositor`) is unchanged. `Frame::pixel` reads the same bytes at
  full size if a view wants them.

## Left and open issues

- **Hyprland window capture has not run.** It compiles and the handle
  mapping is unit-tested. Run on Hyprland:
  `grab hypr:<address> /tmp/w.ppm` and `grab hypr:<address> --stream 5`,
  using an address from `hyprctl clients`. Unknowns: whether Hyprland
  offers a format other than XRGB/ARGB8888, and whether `copy` with
  `ignore_damage = 0` waits as the protocol says.
- **Debug builds are slow for live copies.** In a debug build,
  `screencopy_view` with `max(640, 360)` shows about 4 frames a second. The
  per-pixel conversion and the copy into a `RenderImage` are unoptimized.
  Full-size copies of an XRGB output take a row-copy fast path. Release
  builds reach the 30 fps cap. See the request.
- The ext fallback answers a `buffer_constraints` failure by retrying with
  the session's next constraints, up to three times. Sway never sent one, so
  this path has not run.
- `screencopy_view` without `.id` is keyed by its source. Two copies of the
  same source side by side in one view need distinct `.id`s.
- `with_options` + `configure` restart a stream when `max` changes. A view
  should not compute `max` from a size that changes every frame.

## Kit changes asked for

`docs/gpui-port/requests/W0-F.md`: optimize `mochi-ui-capture` in dev
builds.
