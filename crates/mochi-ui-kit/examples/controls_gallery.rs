//! Every interactive control of the kit (W0-D) on one layer surface, for
//! screenshots and for driving with a pointer and a keyboard.
//!
//! Run it on a Wayland compositor with layer shell, like headless Sway:
//!
//! ```sh
//! MOCHI_FONTS=<dir with InterVariable.ttf and MaterialSymbolsRounded.ttf> \
//!   cargo run -p mochi-ui-kit --example controls_gallery [-- reduced]
//! ```
//!
//! It prints each event a control sends, one per line, so a test can click
//! or type and check what came out. `reduced` turns motion off.

#![allow(clippy::print_stdout)]

use std::borrow::Cow;

use gpui::layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions};
use gpui::{
    App, AppContext, Bounds, Context, Entity, InteractiveElement, IntoElement, KeyBinding,
    ParentElement, Render, SharedString, Styled, Window, WindowBackgroundAppearance, WindowBounds,
    WindowKind, WindowOptions, actions, div, point, prelude::FluentBuilder, px, size,
};
use mochi_ui_kit::button::{CopyFormat, Tone, action_button, button, copy_button, icon_button};
use mochi_ui_kit::list_row::list_row;
use mochi_ui_kit::segmented::{SegmentOption, segmented};
use mochi_ui_kit::slider::{slider, slider_row};
use mochi_ui_kit::small::look::Look;
use mochi_ui_kit::small::{badge, credit, panel_header, progress_bar, section_label};
use mochi_ui_kit::switch::{switch, switch_row};
use mochi_ui_kit::text_field::{self, TextEvent, TextField};
use mochi_ui_kit::tile::{TileTone, tile};
use mochi_ui_kit::zone_picker::{ZonePicker, ZonePickerEvent};
use mochi_ui_kit::zones::Zone;

actions!(gallery, [FocusNext, FocusPrev]);

struct Gallery {
    volume: f32,
    seek: f32,
    level: f32,
    wifi: bool,
    dnd: bool,
    night: bool,
    mode: String,
    selected: usize,
    log: Vec<String>,
    field: Entity<TextField>,
    password: Entity<TextField>,
    area: Entity<TextField>,
    zones: Entity<ZonePicker>,
    chosen: Vec<String>,
}

fn say(line: String) {
    println!("{line}");
}

impl Gallery {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let field = cx.new(|cx| {
            let mut f = TextField::new(cx);
            f.set_placeholder("Type here", cx);
            f
        });
        let password = cx.new(|cx| {
            let mut f = TextField::new(cx);
            f.set_placeholder("Password", cx);
            f.set_masked(true, cx);
            f
        });
        let area = cx.new(|cx| {
            let mut f = TextField::area(cx);
            f.set_placeholder("A note, several lines", cx);
            f.set_text(
                "A text area wraps its lines and grows with them. Enter makes a new line; Ctrl+Enter submits.",
                cx,
            );
            f
        });
        for (name, entity) in [("field", &field), ("password", &password), ("area", &area)] {
            cx.subscribe_in(
                entity,
                window,
                move |this, entity, event: &TextEvent, _, cx| {
                    let text = entity.read(cx).text().to_owned();
                    let line = format!("{name} {event:?} {text:?}");
                    say(line.clone());
                    this.log(line, cx);
                },
            )
            .detach();
        }
        let chosen = vec!["Asia/Tokyo".to_owned()];
        let zones = cx.new(|cx| {
            let mut picker = ZonePicker::new(window, cx);
            picker.set_zones(Some(sample_zones()), cx);
            picker.set_chosen(chosen.clone(), cx);
            picker.set_suggested(vec!["Europe/Paris".into(), "America/New_York".into()], cx);
            picker
        });
        cx.subscribe_in(
            &zones,
            window,
            |this, picker, event: &ZonePickerEvent, _, cx| {
                let line = format!("zones {event:?}");
                say(line.clone());
                if let ZonePickerEvent::Picked(value) = event {
                    if let Some(at) = this.chosen.iter().position(|c| c == value) {
                        this.chosen.remove(at);
                    } else {
                        this.chosen.push(value.clone());
                    }
                    let chosen = this.chosen.clone();
                    picker.update(cx, |p, cx| p.set_chosen(chosen, cx));
                }
                this.log(line, cx);
            },
        )
        .detach();
        Self {
            volume: 0.62,
            seek: 0.3,
            level: 0.45,
            wifi: true,
            dnd: false,
            night: false,
            mode: "island".into(),
            selected: 1,
            log: Vec::new(),
            field,
            password,
            area,
            zones,
            chosen,
        }
    }

    fn log(&mut self, line: String, cx: &mut Context<Self>) {
        self.log.push(line);
        if self.log.len() > 4 {
            self.log.remove(0);
        }
        cx.notify();
    }
}

fn sample_zones() -> Vec<Zone> {
    vec![
        Zone::new(
            "America/Los_Angeles",
            "Los Angeles, America",
            "UTC-8 · United States",
        ),
        Zone::new(
            "America/New_York",
            "New York, America",
            "UTC-5 · United States",
        ),
        Zone::new("America/Sao_Paulo", "Sao Paulo, America", "UTC-3 · Brazil"),
        Zone::new("Europe/London", "London, Europe", "UTC+0 · United Kingdom"),
        Zone::new("Europe/Paris", "Paris, Europe", "UTC+1 · France"),
        Zone::new("Europe/Bucharest", "Bucharest, Europe", "UTC+2 · Romania"),
        Zone::new("Asia/Kolkata", "Kolkata, Asia", "UTC+5:30 · India"),
        Zone::new("Asia/Tokyo", "Tokyo, Asia", "UTC+9 · Japan"),
        Zone::new("Asia/Seoul", "Seoul, Asia", "UTC+9 · South Korea"),
        Zone::new(
            "Australia/Sydney",
            "Sydney, Australia",
            "UTC+11 · Australia",
        ),
    ]
}

fn card(t: &Look) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(t.space_medium))
        .p(px(t.space_large))
        .rounded(px(t.radius_surface))
        .bg(t.surface)
}

impl Render for Gallery {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Look::get(cx);
        let entity = cx.entity();
        let on = |f: fn(&mut Gallery, &mut Context<Gallery>)| {
            let entity = entity.clone();
            move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| entity.update(cx, f)
        };
        let logged = |label: &'static str| {
            let entity = entity.clone();
            move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
                say(format!("click {label}"));
                entity.update(cx, |g, cx| g.log(format!("click {label}"), cx));
            }
        };

        let buttons = card(&t)
            .child(section_label("Buttons", cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(t.space_small))
                    .child(
                        button("neutral")
                            .text("Neutral")
                            .on_click(logged("neutral")),
                    )
                    .child(
                        button("accent")
                            .text("Accent")
                            .icon("check")
                            .tone(Tone::Accent)
                            .on_click(logged("accent")),
                    )
                    .child(
                        button("danger")
                            .text("Danger")
                            .tone(Tone::Danger)
                            .on_click(logged("danger")),
                    )
                    .child(
                        button("ghost")
                            .text("Ghost")
                            .tone(Tone::Ghost)
                            .on_click(logged("ghost")),
                    )
                    .child(
                        button("off")
                            .text("Disabled")
                            .disabled(true)
                            .on_click(logged("disabled")),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(t.space_small))
                    .child(icon_button("play", "play").on_click(logged("play")))
                    .child(icon_button("close", "close").on_click(logged("close")))
                    .child(
                        icon_button("big", "settings")
                            .size(24.)
                            .on_click(logged("settings")),
                    )
                    .child(button("round").icon("plus").on_click(logged("plus")))
                    .child(
                        action_button("action", _window, cx)
                            .text("Action")
                            .on_click(logged("action")),
                    )
                    .child(badge(3, cx))
                    .child(badge(120, cx)),
            )
            .child(
                div().flex().items_center().gap(px(t.space_small)).child(
                    copy_button("copy")
                        .down(true)
                        .formats(vec![
                            CopyFormat::new("Copy as TOML", "toml"),
                            CopyFormat::new("Copy as Nix", "nix"),
                            CopyFormat::new("Copy as JSON", "json"),
                        ])
                        .on_copy({
                            let entity = entity.clone();
                            move |format, _, cx| {
                                say(format!("copy {format}"));
                                let format = format.to_owned();
                                entity.update(cx, |g, cx| g.log(format!("copy {format}"), cx));
                            }
                        }),
                ),
            );

        let levels = card(&t)
            .child(section_label("Sliders", cx))
            .child(
                slider("volume", self.volume)
                    .icon("volume")
                    .reset(1.)
                    .w(px(320.))
                    .on_moved({
                        let entity = entity.clone();
                        move |v, _, cx| {
                            entity.update(cx, |g, cx| {
                                g.volume = v;
                                cx.notify();
                            })
                        }
                    })
                    .on_released({
                        let entity = entity.clone();
                        move |v, _, cx| {
                            say(format!("volume released {v:.2}"));
                            entity.update(cx, |g, cx| g.log(format!("volume released {v:.2}"), cx))
                        }
                    }),
            )
            .child(
                slider("seek", self.seek)
                    .thickness(4.)
                    .w(px(320.))
                    .on_released({
                        let entity = entity.clone();
                        move |v, _, cx| {
                            say(format!("seek released {v:.2}"));
                            entity.update(cx, |g, cx| {
                                g.seek = v;
                                g.log(format!("seek released {v:.2}"), cx)
                            })
                        }
                    }),
            )
            .child(
                slider_row("row", "volume", self.volume)
                    .level(self.level)
                    .reset(1.)
                    .w(px(320.))
                    .on_icon(logged("mute"))
                    .on_open(logged("open"))
                    .on_moved({
                        let entity = entity.clone();
                        move |v, _, cx| {
                            entity.update(cx, |g, cx| {
                                g.volume = v;
                                cx.notify();
                            })
                        }
                    }),
            )
            .child(progress_bar("progress", self.seek).w(px(320.)))
            .child(
                progress_bar("progress-accent", self.volume)
                    .fill(t.accent)
                    .w(px(320.)),
            );

        let toggles = card(&t)
            .child(section_label("Switches and choices", cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(t.space_medium))
                    .child(switch("wifi-switch", self.wifi).on_toggle({
                        let entity = entity.clone();
                        move |on, _, cx| {
                            entity.update(cx, |g, cx| {
                                say(format!("switch wifi {on}"));
                                g.wifi = on;
                                g.log(format!("switch wifi {on}"), cx);
                            })
                        }
                    }))
                    .child(switch("dnd-switch", self.dnd).on_toggle({
                        let entity = entity.clone();
                        move |on, _, cx| {
                            entity.update(cx, |g, cx| {
                                g.dnd = on;
                                cx.notify();
                            })
                        }
                    }))
                    .child(switch("off-switch", true).disabled(true)),
            )
            .child(
                switch_row("night-row", "Night light", self.night)
                    .icon("moon")
                    .subtitle("Warmer colors after sunset")
                    .on_toggle({
                        let entity = entity.clone();
                        move |on, _, cx| {
                            entity.update(cx, |g, cx| {
                                say(format!("switch night {on}"));
                                g.night = on;
                                g.log(format!("switch night {on}"), cx);
                            })
                        }
                    }),
            )
            .child(
                segmented(
                    "mode",
                    vec![
                        SegmentOption::new("island", "Island").icon("home"),
                        SegmentOption::new("notch", "Notch"),
                        SegmentOption::new("bar", "Bar"),
                    ],
                    self.mode.clone(),
                )
                .keyboard(true)
                .on_pick({
                    let entity = entity.clone();
                    move |value, _, cx| {
                        say(format!("segment {value}"));
                        let value = value.to_owned();
                        entity.update(cx, |g, cx| {
                            g.mode = value.clone();
                            g.log(format!("segment {value}"), cx);
                        })
                    }
                }),
            );

        let tiles = card(&t)
            .child(section_label("Tiles", cx))
            .child(
                div()
                    .flex()
                    .gap(px(t.space_small))
                    .child(tile("t-lock", "lock", "Lock").on_click(logged("lock")))
                    .child(
                        tile("t-power", "power", "Power")
                            .checked(true)
                            .tone(TileTone::Danger),
                    )
                    .child(tile("t-shot", "camera", "Capture").checked(self.dnd)),
            )
            .child(
                div()
                    .flex()
                    .gap(px(t.space_small))
                    .child(
                        tile("t-wifi", "wifi", "Wi-Fi")
                            .subtitle("Home network")
                            .horizontal()
                            .checked(self.wifi)
                            .on_click(on(|g, cx| {
                                g.wifi = !g.wifi;
                                say(format!("tile wifi {}", g.wifi));
                                cx.notify();
                            })),
                    )
                    .child(
                        tile("t-bt", "bluetooth", "Bluetooth")
                            .subtitle("Off")
                            .horizontal()
                            .height(44.),
                    ),
            );

        let rows = card(&t)
            .child(
                panel_header("header", "Notifications")
                    .icon("bell")
                    .on_back(logged("back"))
                    .child(
                        icon_button("h-trash", "trash")
                            .size(16.)
                            .on_click(logged("trash")),
                    )
                    .child(
                        icon_button("h-close", "close")
                            .size(16.)
                            .on_click(logged("header close")),
                    ),
            )
            .children((0..3).map(|i| {
                let titles = [
                    "Firefox",
                    "Terminal",
                    "A long title that has to be cut short at the end",
                ];
                let entity = entity.clone();
                list_row(("row", i))
                    .icon(["public", "terminal", "mail"][i])
                    .title(titles[i])
                    .subtitle(
                        [
                            "Downloaded mochi.tar.gz",
                            "Build finished",
                            "Shift+click selects",
                        ][i],
                    )
                    .selected(self.selected == i)
                    .marker(true)
                    .selectable(true)
                    .w(px(360.))
                    .on_click(move |_, _, cx| {
                        say(format!("row {i}"));
                        entity.update(cx, |g, cx| {
                            g.selected = i;
                            g.log(format!("row {i}"), cx);
                        })
                    })
                    .on_selection_toggle(move |_, _, _| say(format!("row {i} toggled")))
                    .when(i == 0, |r| {
                        r.trailing(
                            icon_button("row-close", "close")
                                .size(14.)
                                .on_click(|_, _, _| say("row close".into())),
                        )
                    })
            }))
            .child(credit("credit", "a friend").on_open(logged("see repo")));

        let fields = card(&t)
            .w(px(360.))
            .child(section_label("Text", cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(t.control_height + t.space_tiny))
                    .px(px(t.space_small))
                    .rounded(px(t.radius_control))
                    .bg(t.raised)
                    .child(self.field.clone()),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(t.control_height + t.space_tiny))
                    .px(px(t.space_small))
                    .rounded(px(t.radius_control))
                    .bg(t.raised)
                    .child(self.password.clone()),
            )
            .child(
                div()
                    .p(px(t.space_small))
                    .rounded(px(t.radius_control))
                    .bg(t.raised)
                    .child(self.area.clone()),
            )
            .child(section_label("Time zones", cx))
            .child(self.zones.clone());

        let log = div()
            .flex()
            .flex_col()
            .w(px(390.))
            .overflow_hidden()
            .font_family(t.font_family.clone())
            .text_size(px(t.text_caption))
            .text_color(t.muted)
            .children(self.log.iter().map(|l| {
                let short: String = l.chars().take(60).collect();
                div().whitespace_nowrap().child(SharedString::from(short))
            }));

        div()
            .on_action(|_: &FocusNext, window, cx| window.focus_next(cx))
            .on_action(|_: &FocusPrev, window, cx| window.focus_prev(cx))
            .size_full()
            .flex()
            .gap(px(t.space_medium))
            .p(px(t.space_medium))
            .bg(t.background)
            .font_family(t.font_family.clone())
            .text_color(t.foreground)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(t.space_medium))
                    .child(buttons)
                    .child(levels)
                    .child(log),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(t.space_medium))
                    .child(toggles)
                    .child(tiles)
                    .child(rows),
            )
            .child(fields)
    }
}

fn load_fonts(cx: &mut App) {
    let Ok(dir) = std::env::var("MOCHI_FONTS") else {
        println!("MOCHI_FONTS is not set: the system's fonts, no symbols");
        return;
    };
    let mut fonts = Vec::new();
    for name in ["InterVariable.ttf", "MaterialSymbolsRounded.ttf"] {
        match std::fs::read(std::path::Path::new(&dir).join(name)) {
            Ok(bytes) => fonts.push(Cow::Owned(bytes)),
            Err(e) => println!("could not read {name}: {e}"),
        }
    }
    if let Err(e) = cx.text_system().add_fonts(fonts) {
        println!("could not add fonts: {e}");
    }
    let names: Vec<String> = cx
        .text_system()
        .all_font_names()
        .into_iter()
        .filter(|n| n.contains("Inter") || n.contains("Material"))
        .collect();
    println!("fonts: {names:?}");
}

fn main() {
    let reduced = std::env::args().any(|a| a == "reduced");
    gpui_platform::application().run(move |cx: &mut App| {
        load_fonts(cx);
        let mut theme = mochi_protocol::Theme::default();
        theme.motion.reduced = reduced;
        Look::set(&theme, cx);
        text_field::init(cx);
        cx.bind_keys([
            KeyBinding::new("tab", FocusNext, None),
            KeyBinding::new("shift-tab", FocusPrev, None),
        ]);
        // The output named by GALLERY_OUTPUT, HEADLESS-1 by default.
        let wanted = std::env::var("GALLERY_OUTPUT").unwrap_or_else(|_| "HEADLESS-1".into());
        let display = cx
            .displays()
            .iter()
            .find(|d| d.name().as_deref() == Some(wanted.as_str()))
            .map(|d| d.id());
        let options = WindowOptions {
            titlebar: None,
            display_id: display,
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(0.), px(0.)),
                size: size(px(1320.), px(860.)),
            })),
            window_background: WindowBackgroundAppearance::Transparent,
            kind: WindowKind::LayerShell(LayerShellOptions {
                namespace: "mochi-controls-gallery".into(),
                anchor: Anchor::TOP | Anchor::LEFT,
                layer: Layer::Top,
                margin: Some((px(20.), px(0.), px(0.), px(20.))),
                keyboard_interactivity: KeyboardInteractivity::Exclusive,
                ..Default::default()
            }),
            ..Default::default()
        };
        let opened = cx.open_window(options, |window, cx| cx.new(|cx| Gallery::new(window, cx)));
        cx.spawn(async move |cx| {
            if let Err(e) = opened.await {
                println!("could not open the gallery: {e}");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
        println!("gallery open");
    });
}
