# W0-E requests

## 1. A pill tooltip on `MochiView` (kit steward)

`Pill.qml` shows `view.tooltip` beside a bubble when the pointer rests on
it. The trait has nothing for it, so the shell special-cases
`mochi/DevBubble` (`mochi_views::dev_bubble_tooltip`). Wanted:

```rust
pub trait MochiView {
    /// Text shown beside the bubble when the pointer rests on it.
    fn tooltip(&self) -> Option<SharedString> {
        None
    }
}
```

and `AnyMochiView::tooltip(&self, cx: &App) -> Option<SharedString>`. The
shell then asks the hovered view and drops the special case.

## 2. Desktop widget shapes and `editing` (kit steward, widgets unit)

`DesktopWindow.qml` takes its input and blur regions from the Desktop view:
each widget's rounded box, and the whole surface while arranging. Wanted on
the trait, with defaults that keep other views unaffected:

```rust
/// Desktop: the boxes that take clicks and get blur, in window pixels,
/// with their corner radius.
fn shapes(&self) -> Vec<(Bounds<Pixels>, Pixels)> {
    Vec::new()
}
```

plus the same on `AnyMochiView`. `desktop_window.rs` already reads
`state("widgets").editing` for the layer and keyboard, so `editing` needs
no trait method.

## 3. Start an external drag from inside the window (vendor, `vendor/gpui`)

`DragOut.qml` hands a file to the compositor as soon as a drag starts on a
file in the island. gpui starts a Wayland `wl_data_device.start_drag` only
when an internal drag leaves the window, and the island window covers the
whole output, so the pointer never leaves it. Wanted:

```rust
impl Window {
    /// Start a platform drag of `paths` now, from the current pointer
    /// grab. Ends with the platform's drop or cancel.
    pub fn start_external_drag(&mut self, paths: ExternalPaths, cx: &mut App);
}
```

`drag.rs` then calls it from `DragOut::set_active` and keeps the dismiss.

## 4. `Daemon::observe_state` (kit steward)

Like `observe_activity`, for one module's state, so a window can react
without rendering:

```rust
pub fn observe_state(module: &str, cx: &mut App, f: impl Fn(&mut App) + 'static) -> Subscription;
```

Under a fullscreen window Sway sends the island's top-layer surface no
frames, so the island window moves itself to the overlay layer from daemon
observers. It does so for activities and the session. Arranging widgets
(`state("widgets").editing`) also lifts the island, and without this it
waits for a frame that never comes.
