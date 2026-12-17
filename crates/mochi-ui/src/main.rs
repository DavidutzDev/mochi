use gpui::{App, Bounds, Context, Render, Window, WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, div, layer_shell::*, prelude::*, px, size, point, rgba, white};

struct Hello;
impl Render for Hello {
    fn render(&mut self, _w: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().flex().items_center().justify_center().bg(rgba(0x000000cc)).rounded_full().text_color(white()).child("mochi")
    }
}

fn main() {
    gpui_platform::application().run(|cx: &mut App| {
        cx.open_window(
            WindowOptions {
                titlebar: None,
                window_bounds: Some(WindowBounds::Windowed(Bounds { origin: point(px(0.), px(0.)), size: size(px(200.), px(34.)) })),
                app_id: Some("mochi".into()),
                window_background: WindowBackgroundAppearance::Transparent,
                kind: WindowKind::LayerShell(LayerShellOptions { namespace: "mochi".into(), anchor: Anchor::TOP, layer: Layer::Top, ..Default::default() }),
                ..Default::default()
            },
            |_, cx| cx.new(|_| Hello),
        ).detach();
    });
}
