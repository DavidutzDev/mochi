//! The controls of an option, by kind: a switch, choices side by side or in
//! a menu, a slider, pictures, a command's parts. The row around them, its
//! keys and what it sends are in `option.rs`.

use gpui::{
    AnyElement, App, Context, Div, ElementId, Entity, Hsla, InteractiveElement as _, IntoElement,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _, px,
};
use mochi_ui_kit::button::{Tone, action_button, icon_button};
use mochi_ui_kit::segmented::{SegmentOption, segmented};
use mochi_ui_kit::slider::slider;
use mochi_ui_kit::switch::switch;
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::text_field::TextAlign;
use mochi_ui_kit::theme::{Fonts, Theme, parse_color};
use mochi_ui_kit::{DaemonExt as _, Value};
use serde_json::json;

use super::model::{Choice, Control};
use super::{Entry, Live, OptionEvent, OptionView, label_text, label_width, model, pictures};
use crate::keys;

// design: the controls' widths. One column of menus reads as a column.
const MENU_WIDTH: f32 = 220.;
const WIDE: f32 = 280.;
const SLIDER_WIDTH: f32 = 160.;
const SLIDER_ENTRY: f32 = 84.;
const NUMBER_ENTRY: f32 = 116.;
const COLOR_ENTRY: f32 = 110.;
const FILE_ENTRY: f32 = 200.;
const TIME_BUTTON: f32 = 76.;
const ARG_NAME: f32 = 80.;
const SEGMENT_MIN: f32 = 64.;
const CHIP_HEIGHT: f32 = 28.;
const CHEVRON: f32 = 14.;
/// The themes shown before "Show all".
const FEW_THEMES: usize = 8;

/// A button that opens a menu: its text, and a chevron.
struct MenuButton<'a> {
    /// The menu it opens, and its id.
    menu: &'a str,
    text: String,
    /// Nothing is set: the text says what that means.
    muted: bool,
    enabled: bool,
    width: f32,
    /// A stop of its own for Tab. The row's first menu opens with the row.
    stop: bool,
}

/// A field of `width` pixels holding `entry`.
fn sized(entry: Entity<Entry>, width: f32) -> Div {
    div().flex_none().w(px(width)).child(entry)
}

/// How wide a field showing `text` is: `least`, or more in a big font.
fn entry_width(text: &str, least: f32, t: &Theme, window: &Window) -> f32 {
    let room = label_width(text, t, window) + 2. * f32::from(t.space_medium);
    room.ceil().clamp(least, WIDE)
}

/// A field that adds what's typed in it, with Enter or its button.
pub(super) fn adder(entry: Entity<Entry>, width: f32, t: &Theme) -> Div {
    let typed = entry.clone();
    div()
        .flex_none()
        .w(px(width))
        .flex()
        .items_center()
        .gap(t.space_tiny)
        .child(div().flex_1().min_w_0().child(entry))
        .child(
            div()
                .id("add-typed-tip")
                .flex_none()
                .tooltip(keys::tip("Add it"))
                .child(
                    icon_button("add-typed", "add")
                        .size(16.)
                        .on_click(move |_, _, cx| {
                            typed.update(cx, |entry, cx| entry.commit(cx));
                        }),
                ),
        )
}

impl OptionView {
    /// A handler for a kit control that hands over a value.
    fn handler<T: 'static>(
        &self,
        f: impl Fn(&mut Self, T, &mut Context<Self>) + 'static,
    ) -> impl Fn(T, &mut Window, &mut App) + 'static {
        let this = self.this.clone();
        move |value, _, cx| {
            let _ = this.update(cx, |this, cx| f(this, value, cx));
        }
    }

    fn menu_button(
        &mut self,
        look: MenuButton<'_>,
        t: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let anchor = self.anchor(look.menu);
        let menu = look.menu.to_owned();
        let id = SharedString::from(format!("menu-{menu}"));
        let button = div()
            .id(id.clone())
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .w(px(look.width))
            .h(t.control_height)
            .px(t.space_medium)
            .gap(t.space_small)
            .rounded(t.control_height / 2.)
            .bg(t.raised)
            .child(super::tracked(&anchor))
            .child(
                label_text(
                    look.text,
                    t.text_body,
                    if look.muted { t.muted } else { t.foreground },
                    t,
                )
                .flex_1()
                .min_w_0()
                .truncate(),
            )
            .child(symbol("expand_more").size(CHEVRON).color(t.muted));
        if !look.enabled {
            return button.opacity(0.4).into_any_element();
        }
        let lit = t.highlight;
        let button = button.cursor_pointer().hover(move |style| style.bg(lit));
        let this = self.this.clone();
        let open = move |_: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| this.open_menu(&menu, cx));
        };
        if look.stop {
            keys::pressable(button, id, t.control_height / 2., t, window, cx, open)
                .into_any_element()
        } else {
            button
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    open(window, cx);
                })
                .into_any_element()
        }
    }

    pub(super) fn control(
        &mut self,
        control: Control,
        t: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let known = Live(cx);
        let m = self.model(&known);
        let value = m.value.clone();
        let text = value.as_str().unwrap_or_default().to_owned();
        let element = match control {
            Control::None => return None,
            Control::Toggle => switch("toggle", value == json!(true))
                .on_toggle(
                    self.handler(|this, checked: bool, cx| this.send_now(json!(checked), cx)),
                )
                .into_any_element(),
            Control::Segments => {
                let choices = m.choices_for("value");
                let widest = choices
                    .iter()
                    .map(|choice| label_width(&choice.label, t, window))
                    .fold(0f32, f32::max);
                let each = SEGMENT_MIN.max(widest + f32::from(t.space_medium) * 2.);
                let options: Vec<SegmentOption> = choices
                    .into_iter()
                    .map(|choice| SegmentOption::new(choice.value, choice.label))
                    .collect();
                let count = options.len() as f32;
                segmented("segments", options, text)
                    .w(px(count * each + 8.)) // design: the kit's gap around the pill
                    .h(t.control_height)
                    .bg(t.raised)
                    .on_pick({
                        let this = self.this.clone();
                        move |picked: &str, _, cx| {
                            let value = if picked.is_empty() {
                                Value::Null
                            } else {
                                json!(picked)
                            };
                            let _ = this.update(cx, |this, cx| this.send_now(value, cx));
                        }
                    })
                    .into_any_element()
            }
            Control::Dropdown => {
                let shown = m
                    .choices_for("value")
                    .into_iter()
                    .find(|choice| choice.value == text)
                    .map_or_else(|| model::label(&text), |choice| choice.label);
                self.menu_button(
                    MenuButton {
                        menu: "value",
                        text: shown,
                        muted: false,
                        enabled: true,
                        width: MENU_WIDTH,
                        stop: false,
                    },
                    t,
                    window,
                    cx,
                )
            }
            Control::Themes => {
                let choices = m.choices_for("value");
                let own = m.own_look();
                self.themes_control(&choices, own, &text, t, window, cx)
            }
            Control::Pictures => {
                let choices = m.choices_for("value");
                self.pictures_control(&choices, &text, t, cx)
            }
            Control::Font => {
                let empty = m.empty_label();
                self.font_control(&text, empty, t, cx)
            }
            Control::Slider => {
                let fraction = m.fraction(&value);
                let reset = m.reset_fraction();
                let shown = m.number_text(&value);
                let entry = self.entry("slider", &shown, "", window, cx);
                div()
                    .flex()
                    .items_center()
                    .gap(t.space_medium)
                    .child(
                        slider("slider", fraction)
                            .thickness(4.) // design: thin, as in the control center
                            .fill(t.accent)
                            .reset(reset)
                            .w(px(SLIDER_WIDTH))
                            .on_moved(self.handler(|this, at: f32, cx| {
                                let value = this.model(&Live(cx)).snap(at);
                                this.send_soon(value, cx)
                            }))
                            .on_released(self.handler(|this, at: f32, cx| {
                                let value = this.model(&Live(cx)).snap(at);
                                this.send_now(value, cx)
                            })),
                    )
                    .child(sized(entry, entry_width(&shown, SLIDER_ENTRY, t, window)))
                    .into_any_element()
            }
            Control::Number => {
                let shown = m.number_text(&value);
                let empty = if m.optional() {
                    m.empty_label()
                } else {
                    String::new()
                };
                let entry = self.entry("number", &shown, &empty, window, cx);
                // "50 notifications" is long in a wide font.
                let text = if shown.is_empty() { &empty } else { &shown };
                let width = entry_width(text, NUMBER_ENTRY, t, window);
                let step = |id: &'static str, icon: &'static str, by: f64| {
                    icon_button(id, icon)
                        .size(16.)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let value = this.model(&Live(cx)).stepped(by);
                            this.send_soon(value, cx)
                        }))
                };
                div()
                    .flex()
                    .items_center()
                    .gap(t.space_tiny)
                    .child(step("less", "remove", -1.))
                    .child(sized(entry, width))
                    .child(step("more", "add", 1.))
                    .into_any_element()
            }
            Control::Text => {
                let placeholder = if m.empty().is_some() || m.default() == &json!("") {
                    m.empty_label()
                } else {
                    String::new()
                };
                let entry = self.entry("text", &text, &placeholder, window, cx);
                sized(entry, WIDE).into_any_element()
            }
            Control::Time => {
                let [hour, minute] = m.time();
                let part = |menu, text, stop| MenuButton {
                    menu,
                    text,
                    muted: false,
                    enabled: true,
                    width: TIME_BUTTON,
                    stop,
                };
                div()
                    .flex()
                    .items_center()
                    .gap(t.space_tiny)
                    .child(self.menu_button(part("hour", hour, false), t, window, cx))
                    .child(label_text(":", t.text_body, t.muted, t))
                    .child(self.menu_button(part("minute", minute, true), t, window, cx))
                    .into_any_element()
            }
            Control::Preset => {
                let shown = m.preset_label();
                let muted = m.own_text().is_empty() && !self.writing;
                let own = self.writing || m.own_value();
                let line = m.own_text();
                let hint = if m.kind() == "list" {
                    "A command, like mpv --no-video"
                } else {
                    "Your own"
                };
                let entry = own.then(|| self.entry("own", &line, hint, window, cx));
                if self.write_now
                    && let Some(entry) = &entry
                {
                    self.write_now = false;
                    let entry = entry.clone();
                    window.defer(cx, move |window, cx| {
                        entry.update(cx, |entry, cx| entry.focus(window, cx));
                    });
                }
                let button = MenuButton {
                    menu: "suggest",
                    text: if self.writing {
                        "Your own".into()
                    } else {
                        shown
                    },
                    muted,
                    enabled: true,
                    width: WIDE,
                    stop: false,
                };
                div()
                    .flex()
                    .flex_col()
                    .w(px(WIDE))
                    .gap(t.space_small)
                    .child(self.menu_button(button, t, window, cx))
                    .children(entry.map(|entry| div().w_full().child(entry)))
                    .into_any_element()
            }
            Control::File => {
                let choosing = self.choosing(cx);
                let empty = m.empty_label();
                let path = m.path();
                let shown = m.plain_text();
                let entry = self.entry("file", &shown, &empty, window, cx);
                div()
                    .flex()
                    .items_center()
                    .gap(t.space_small)
                    .child(sized(entry, FILE_ENTRY))
                    .child(
                        action_button("choose", window, cx)
                            .text(if choosing { "Choosing…" } else { "Choose…" })
                            .icon("folder_open")
                            .on_click(move |_, _, cx| {
                                cx.daemon()
                                    .command("settings", "choose-file", [path.clone()])
                            }),
                    )
                    .into_any_element()
            }
            Control::Color => {
                let swatch = parse_color(&text)
                    .map(Hsla::from)
                    .unwrap_or_else(gpui::transparent_black);
                let anchor = self.anchor("color");
                let entry = self.entry("color", &text, "#rrggbb", window, cx);
                div()
                    .flex()
                    .items_center()
                    .gap(t.space_small)
                    .child(
                        div()
                            .id("swatch")
                            .relative()
                            .flex_none()
                            .size(t.control_height)
                            .rounded(t.radius_control)
                            .bg(swatch)
                            .border_1()
                            .border_color(t.muted)
                            .cursor_pointer()
                            .tooltip(keys::tip("Pick a color"))
                            .child(super::tracked(&anchor))
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.popup("color", "color", cx)
                            })),
                    )
                    .child(sized(entry, COLOR_ENTRY))
                    .into_any_element()
            }
            Control::Pick => {
                let (text, muted) = m.pick_label();
                self.menu_button(
                    MenuButton {
                        menu: "value",
                        text,
                        muted,
                        enabled: true,
                        width: WIDE,
                        stop: false,
                    },
                    t,
                    window,
                    cx,
                )
            }
            Control::Chips => self.chips_control(t, window, cx),
            Control::List => self.list_control(t, window, cx),
            Control::Command => self.command_control(t, window, cx),
            Control::Table => action_button("toml", window, cx)
                .text("Edit as TOML")
                .icon("code")
                .on_click(cx.listener(|_, _, _, cx| cx.emit(OptionEvent::EditToml)))
                .into_any_element(),
        };
        Some(element)
    }

    /// The desktop's file chooser is open for this option.
    fn choosing(&self, cx: &App) -> bool {
        cx.daemon()
            .state("settings")
            .and_then(|settings| settings.get("choosing"))
            .and_then(Value::as_str)
            == Some(self.text("path"))
    }

    /// The font's name, in that font; it says so when it isn't installed.
    fn font_control(
        &mut self,
        family: &str,
        empty: String,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let missing = !family.is_empty() && !Fonts::has(family, cx);
        let anchor = self.anchor("font");
        let shown = if family.is_empty() {
            empty
        } else if missing {
            format!("{family} (not installed)")
        } else {
            family.to_owned()
        };
        let face = if family.is_empty() || missing {
            t.font_family.clone()
        } else {
            SharedString::from(family.to_owned())
        };
        let lit = t.highlight;
        div()
            .id("font")
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .w(px(WIDE))
            .h(t.control_height)
            .px(t.space_medium)
            .gap(t.space_small)
            .rounded(t.control_height / 2.)
            .bg(t.raised)
            .hover(move |style| style.bg(lit))
            .cursor_pointer()
            .child(super::tracked(&anchor))
            .child(
                label_text(
                    shown,
                    t.text_body,
                    if missing { t.danger } else { t.foreground },
                    t,
                )
                .font_family(face)
                .flex_1()
                .min_w_0()
                .truncate(),
            )
            .child(symbol("expand_more").size(CHEVRON).color(t.muted))
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.popup("font", "font", cx)
            }))
            .into_any_element()
    }

    /// Every theme as a card in its colors, the first ones until "Show all".
    /// Before them the look in use, when it's `own` colors and no theme's.
    fn themes_control(
        &mut self,
        choices: &[Choice],
        own: Option<Choice>,
        current: &str,
        t: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let folds = choices.len() > FEW_THEMES + 1;
        let shown = if folds && !self.unfolded {
            first_ones(choices, current, FEW_THEMES)
        } else {
            choices.iter().collect()
        };
        let cards = shown.into_iter().map(|choice| {
            let value = choice.value.clone();
            div()
                .id(SharedString::from(format!("theme-{value}")))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.send_now(json!(value), cx);
                }))
                .child(pictures::card(
                    pictures::theme(choice, t),
                    &choice.label,
                    pictures::THEME_SIZE,
                    own.is_none() && choice.value == current,
                    t,
                ))
        });
        let cards: Vec<_> = cards.collect();
        let yours = own.as_ref().map(|own| {
            pictures::card(
                pictures::theme(own, t),
                &own.label,
                pictures::THEME_SIZE,
                true,
                t,
            )
        });
        div()
            .w_full()
            .flex()
            .flex_col()
            .items_start()
            .gap(t.space_medium)
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_wrap()
                    .gap(t.space_medium)
                    .children(yours)
                    .children(cards),
            )
            .when(folds, |d| {
                d.child(
                    action_button("all-themes", window, cx)
                        .text(if self.unfolded {
                            "Show fewer".to_owned()
                        } else {
                            format!("Show all {}", choices.len())
                        })
                        .icon(if self.unfolded {
                            "expand_less"
                        } else {
                            "expand_more"
                        })
                        .tone(Tone::Neutral)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.unfolded = !this.unfolded;
                            cx.notify();
                        })),
                )
            })
            .into_any_element()
    }

    /// A few choices one looks at, like the island's shapes.
    fn pictures_control(
        &mut self,
        choices: &[Choice],
        current: &str,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let cards = choices.iter().map(|choice| {
            let value = choice.value.clone();
            div()
                .id(SharedString::from(format!("shape-{value}")))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.send_now(json!(value), cx);
                }))
                .child(pictures::card(
                    pictures::shape(&choice.value, t),
                    &choice.label,
                    pictures::SHAPE_SIZE,
                    choice.value == current,
                    t,
                ))
        });
        div()
            .w_full()
            .flex()
            .flex_wrap()
            .gap(t.space_medium)
            .children(cards)
            .into_any_element()
    }

    /// The few values a list may hold, each on or off.
    fn chips_control(
        &mut self,
        t: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let known = Live(cx);
        let m = self.model(&known);
        let held: Vec<String> = m
            .value
            .as_array()
            .into_iter()
            .flatten()
            .map(model::js_string)
            .collect();
        let choices = m.choices_for("value");
        let mut chips = Vec::new();
        for choice in choices {
            let on = held.contains(&choice.value);
            let id = SharedString::from(format!("chip-{}", choice.value));
            let lit = t.highlight;
            let chip = div()
                .id(id.clone())
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .h(px(CHIP_HEIGHT))
                .px(t.space_medium)
                .gap(t.space_tiny)
                .rounded(px(CHIP_HEIGHT / 2.))
                .bg(t.raised)
                .hover(move |style| style.bg(lit))
                .border_1()
                .border_color(if on { t.accent } else { t.raised })
                .child(
                    symbol(if on { "check" } else { "add" })
                        .size(14.)
                        .color(if on { t.accent } else { t.muted }),
                )
                .child(label_text(
                    choice.label.clone(),
                    t.text_body,
                    if on { t.foreground } else { t.muted },
                    t,
                ));
            let this = self.this.clone();
            let value = choice.value.clone();
            chips.push(keys::pressable(
                chip,
                id,
                px(CHIP_HEIGHT / 2.),
                t,
                window,
                cx,
                move |_, cx| {
                    let _ = this.update(cx, |this, cx| {
                        this.menu = "value".into();
                        this.pick(&value, cx);
                    });
                },
            ));
        }
        div()
            .w_full()
            .flex()
            .flex_wrap()
            .gap(t.space_small)
            .children(chips)
            .into_any_element()
    }

    /// A list: its items, each with its way out, over what adds one: a menu,
    /// the file chooser, or typing.
    fn list_control(
        &mut self,
        t: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let known = Live(cx);
        let m = self.model(&known);
        let items: Vec<Value> = m.value.as_array().cloned().unwrap_or_default();
        let labels: Vec<String> = items.iter().map(|item| m.label_for(item)).collect();
        let source = m.source();
        let picks = m.picks() && source != "file";
        let ordered = m.ordered();
        let empty = m.empty_label();
        let hint = m.list_hint();
        let path = m.path();
        let folder = self.text("filter") == "folder";
        let choosing = self.choosing(cx);
        let nothing = items.is_empty();
        let entry = (!picks).then(|| self.entry("list", "", &hint, window, cx));

        let held = if ordered {
            self.item_rows(labels, t, window, cx)
        } else {
            self.item_chips(labels, t, window, cx)
        };
        div()
            .flex()
            .flex_col()
            .w(px(WIDE))
            .gap(t.space_small)
            // The menu's button says what an empty one means.
            .when(nothing && !picks, |d| {
                d.child(
                    label_text(empty.clone(), t.text_body, t.muted, t)
                        .h(t.control_height)
                        .px(t.space_small)
                        .flex()
                        .items_center(),
                )
            })
            .children(held)
            // Values from the menu, several at a time.
            .when(picks, |d| {
                d.child(self.menu_button(
                    MenuButton {
                        menu: "value",
                        text: if nothing { empty } else { "Add…".into() },
                        muted: nothing,
                        enabled: true,
                        width: WIDE,
                        stop: false,
                    },
                    t,
                    window,
                    cx,
                ))
            })
            // Paths, from the desktop's chooser: a folder, or a file.
            .when(source == "file", |d| {
                let text = if choosing {
                    "Choosing…"
                } else if folder {
                    "Add a folder…"
                } else {
                    "Add a file…"
                };
                d.child(
                    action_button("choose", window, cx)
                        .text(text)
                        .icon("folder_open")
                        .on_click(move |_, _, cx| {
                            cx.daemon()
                                .command("settings", "choose-file", [path.clone()])
                        }),
                )
            })
            .when_some(entry, |d, entry| d.child(adder(entry, WIDE, t)))
            .into_any_element()
    }

    /// A small round button on a list's item, which changes the list.
    #[allow(clippy::too_many_arguments)]
    fn item_button(
        &self,
        id: impl Into<ElementId>,
        icon: &'static str,
        tip: String,
        edit: impl Fn(&mut Vec<Value>) + 'static,
        t: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = id.into();
        let this = self.this.clone();
        let button = div()
            .id(id.clone())
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(CHIP_HEIGHT - 6.))
            .rounded_full()
            .hover(|style| style.bg(t.highlight))
            .tooltip(keys::tip(tip))
            .child(symbol(icon).size(14.).color(t.foreground));
        keys::pressable(
            button,
            id,
            px(CHIP_HEIGHT / 2.),
            t,
            window,
            cx,
            move |_, cx| {
                let _ = this.update(cx, |this, cx| {
                    let mut list: Vec<Value> = this.value().as_array().cloned().unwrap_or_default();
                    edit(&mut list);
                    this.send_now(Value::Array(list), cx);
                });
            },
        )
        .into_any_element()
    }

    /// Items side by side, where their order says nothing.
    fn item_chips(
        &mut self,
        labels: Vec<String>,
        t: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let mut chips = Vec::new();
        for (index, shown) in labels.into_iter().enumerate() {
            let remove = self.item_button(
                ("remove", index),
                "close",
                format!("Remove {shown}"),
                move |list| {
                    if index < list.len() {
                        list.remove(index);
                    }
                },
                t,
                window,
                cx,
            );
            chips.push(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .max_w_full()
                    .h(px(CHIP_HEIGHT))
                    .pl(t.space_medium)
                    .pr(px(3.)) // design: the button's own gap to the chip's edge
                    .gap(t.space_tiny)
                    .rounded(px(CHIP_HEIGHT / 2.))
                    .bg(t.raised)
                    .child(
                        label_text(shown, t.text_caption, t.foreground, t)
                            .min_w_0()
                            .truncate(),
                    )
                    .child(remove),
            );
        }
        (!chips.is_empty()).then(|| {
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .w_full()
                .min_h(t.control_height)
                .gap(t.space_tiny)
                .children(chips)
        })
    }

    /// Items one under the other, each with a way up and down.
    fn item_rows(
        &mut self,
        labels: Vec<String>,
        t: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let count = labels.len();
        let mut rows = Vec::new();
        for (index, shown) in labels.into_iter().enumerate() {
            let mut buttons = Vec::new();
            if index > 0 {
                buttons.push(self.item_button(
                    ("up", index),
                    "arrow_upward",
                    format!("Move {shown} up"),
                    move |list| {
                        if index < list.len() {
                            list.swap(index - 1, index);
                        }
                    },
                    t,
                    window,
                    cx,
                ));
            }
            if index + 1 < count {
                buttons.push(self.item_button(
                    ("down", index),
                    "arrow_downward",
                    format!("Move {shown} down"),
                    move |list| {
                        if index + 1 < list.len() {
                            list.swap(index, index + 1);
                        }
                    },
                    t,
                    window,
                    cx,
                ));
            }
            buttons.push(self.item_button(
                ("remove", index),
                "close",
                format!("Remove {shown}"),
                move |list| {
                    if index < list.len() {
                        list.remove(index);
                    }
                },
                t,
                window,
                cx,
            ));
            rows.push(
                div()
                    .w_full()
                    .h(t.control_height)
                    .pl(t.space_medium)
                    .pr(t.space_tiny)
                    .gap(t.space_tiny)
                    .flex()
                    .items_center()
                    .rounded(t.radius_control)
                    .bg(t.raised)
                    .child(
                        label_text(format!("{}", index + 1), t.text_caption, t.muted, t)
                            .flex_none()
                            .min_w(t.space_medium),
                    )
                    .child(
                        label_text(shown, t.text_body, t.foreground, t)
                            .flex_1()
                            .min_w_0()
                            .truncate(),
                    )
                    .children(buttons),
            );
        }
        (!rows.is_empty()).then(|| {
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(t.space_tiny)
                .children(rows)
        })
    }

    /// A command: one that's ready-made, or a module, one of its actions,
    /// then the action's arguments.
    fn command_control(
        &mut self,
        t: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let known = Live(cx);
        let m = self.model(&known);
        let own = self.writing || m.own_value();
        let muted = m.own_text().is_empty() && !self.writing;
        let shown = if self.writing {
            "Another action".to_owned()
        } else {
            m.preset_label()
        };
        let ready = MenuButton {
            menu: "suggest",
            text: shown,
            muted,
            enabled: true,
            width: WIDE,
            stop: false,
        };
        let parts = if own {
            self.command_parts(t, window, cx)
        } else {
            Vec::new()
        };
        div()
            .flex()
            .flex_col()
            .w(px(WIDE))
            .gap(t.space_small)
            .child(self.menu_button(ready, t, window, cx))
            .children(parts)
            .into_any_element()
    }

    /// The menus of a command that isn't a ready-made one.
    fn command_parts(
        &mut self,
        t: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let known = Live(cx);
        let m = self.model(&known);
        let module = m.command_module();
        let action = m.command_action();
        let named = m
            .choices_for("module")
            .into_iter()
            .find(|choice| choice.value == module)
            .map(|choice| choice.label);
        struct Arg {
            name: String,
            kind: String,
            menu: bool,
            value: String,
            label: String,
            help: String,
        }
        let args: Vec<Arg> = m
            .command_args()
            .iter()
            .enumerate()
            .map(|(index, arg)| {
                let kind = arg
                    .pointer("/kind/type")
                    .and_then(Value::as_str)
                    .unwrap_or("string")
                    .to_owned();
                let source = arg
                    .get("source")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                Arg {
                    name: arg.get("name").map(model::js_string).unwrap_or_default(),
                    menu: kind == "choice" || !source.is_empty(),
                    kind,
                    value: m.arg_value(index),
                    label: m.arg_label(index),
                    help: arg
                        .get("help")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                }
            })
            .collect();

        let control = WIDE - ARG_NAME - f32::from(t.space_small);
        let line = |name: &str, control: AnyElement| {
            div()
                .flex()
                .items_center()
                .gap(t.space_small)
                .child(
                    label_text(model::label(name), t.text_caption, t.muted, t)
                        .w(px(ARG_NAME))
                        .flex_none()
                        .truncate(),
                )
                .child(control)
                .into_any_element()
        };
        fn part(
            width: f32,
            menu: &str,
            text: String,
            muted: bool,
            enabled: bool,
        ) -> MenuButton<'_> {
            MenuButton {
                menu,
                text,
                muted,
                enabled,
                width,
                stop: true,
            }
        }
        let unset = module.is_empty();
        let mut rows = vec![
            line(
                "from",
                self.menu_button(
                    part(
                        control,
                        "module",
                        named.unwrap_or_else(|| {
                            if unset {
                                "Choose…".into()
                            } else {
                                model::label(&module)
                            }
                        }),
                        unset,
                        true,
                    ),
                    t,
                    window,
                    cx,
                ),
            ),
            line(
                "action",
                self.menu_button(
                    part(
                        control,
                        "action",
                        if action.is_empty() {
                            "Choose…".into()
                        } else {
                            model::label(&action)
                        },
                        action.is_empty(),
                        !unset,
                    ),
                    t,
                    window,
                    cx,
                ),
            ),
        ];
        for (index, arg) in args.into_iter().enumerate() {
            let menu = format!("arg:{index}");
            let element = if arg.menu {
                self.menu_button(
                    part(control, &menu, arg.label, arg.value.is_empty(), true),
                    t,
                    window,
                    cx,
                )
            } else if arg.kind == "bool" {
                let on = ["on", "true", "yes"].contains(&arg.value.as_str());
                let choices = vec![
                    SegmentOption::new("on", "On"),
                    SegmentOption::new("off", "Off"),
                ];
                let this = self.this.clone();
                segmented(
                    ("arg-switch", index),
                    choices,
                    if on { "on" } else { "off" },
                )
                .w(px(control))
                .h(t.control_height)
                .bg(t.raised)
                .keyboard(true)
                .on_pick(move |picked: &str, _, cx| {
                    let _ = this.update(cx, |this, cx| this.set_arg(index, picked, cx));
                })
                .into_any_element()
            } else {
                let entry = self.entry(&menu, &arg.value, &arg.help, window, cx);
                // Numbers line up on the right.
                let align = if arg.kind == "int" || arg.kind == "float" {
                    TextAlign::Right
                } else {
                    TextAlign::Left
                };
                entry.update(cx, |entry, cx| entry.set_align(align, cx));
                sized(entry, control).into_any_element()
            };
            rows.push(line(&arg.name, element));
        }
        rows
    }
}

/// The first `count` choices, the current one among them.
fn first_ones<'a>(choices: &'a [Choice], current: &str, count: usize) -> Vec<&'a Choice> {
    let mut shown: Vec<&Choice> = choices.iter().take(count).collect();
    if !shown.iter().any(|choice| choice.value == current)
        && let Some(picked) = choices.iter().find(|choice| choice.value == current)
    {
        shown.pop();
        shown.push(picked);
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_theme_in_use_is_always_among_the_first_ones() {
        let all: Vec<Choice> = ["a", "b", "c", "d"]
            .map(|name| Choice::new(name, name))
            .to_vec();
        let values = |current| {
            first_ones(&all, current, 2)
                .into_iter()
                .map(|choice| choice.value.as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(values("a"), ["a", "b"]);
        assert_eq!(values("d"), ["a", "d"]);
        assert_eq!(values("gone"), ["a", "b"]);
    }
}
