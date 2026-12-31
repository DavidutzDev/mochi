//! A map's entries, like the launcher's search engines: one line each,
//! which unfolds into the entry's own options. A map of plain values, like
//! a label per monitor, shows them as rows at once.

use gpui::{
    AnyElement, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _,
};
use mochi_ui_kit::Value;
use mochi_ui_kit::button::{Tone, action_button};
use mochi_ui_kit::symbol::symbol;
use mochi_ui_kit::theme::Theme;

use super::{Live, OptionView, label_text};
use crate::keys;

/// What an entry shows: its name in the map, its title, whether it's off,
/// and its options as fields of their own.
struct Entry {
    key: String,
    title: String,
    off: bool,
    fields: Vec<Value>,
}

const ENTRY_WIDTH: f32 = 280.;

impl OptionView {
    pub(super) fn map_control(
        &mut self,
        t: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let known = Live(cx);
        let m = self.model(&known);
        let plain = m.plain_map();
        let options: Vec<Value> = self
            .field
            .get("entry")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let entries: Vec<Entry> = m
            .map_keys()
            .into_iter()
            .map(|key| Entry {
                title: m.key_label(&key),
                off: m.entry_off(&key),
                fields: options
                    .iter()
                    .map(|option| m.entry_field(&key, option))
                    .collect(),
                key,
            })
            .collect();
        let known_names = !self.text("keys").is_empty();
        let empty = m.empty_label();

        // Keep the options of the entries that show them, drop the rest.
        let opened = self.opened.clone();
        let shows = |key: &str| plain || opened.as_deref() == Some(key);
        self.nested.retain(|(key, index), _| {
            entries
                .iter()
                .any(|entry| entry.key == *key && shows(key) && *index < entry.fields.len())
        });

        let nothing = entries.is_empty();
        let mut lines = Vec::new();
        for entry in entries {
            let nested: Vec<Entity<OptionView>> = if shows(&entry.key) {
                entry
                    .fields
                    .into_iter()
                    .enumerate()
                    .map(|(index, field)| self.nested_option(&entry.key, index, field, window, cx))
                    .collect()
            } else {
                Vec::new()
            };
            let rows = nested.into_iter().map(|option| {
                div()
                    .w_full()
                    .border_t_1()
                    .border_color(t.raised)
                    .child(option)
            });
            if plain {
                lines.push(div().w_full().children(rows).into_any_element());
                continue;
            }
            let open = shows(&entry.key);
            let head = self.entry_head(&entry.key, &entry.title, entry.off, open, t, window, cx);
            lines.push(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .border_t_1()
                    .border_color(t.raised)
                    .child(head)
                    .when(open, |d| {
                        d.child(
                            div()
                                .w_full()
                                .pl(t.space_huge)
                                .flex()
                                .flex_col()
                                .children(rows),
                        )
                    })
                    .into_any_element(),
            );
        }

        let add = (!plain).then(|| {
            let hint = if known_names {
                "Or a new one, by name"
            } else {
                "Add one by name"
            };
            let entry = self.entry("add", "", hint, window, cx);
            let anchor = self.anchor("key");
            div()
                .flex()
                .items_center()
                .gap(t.space_small)
                .pt(t.space_medium)
                .when(known_names, |d| {
                    d.child(
                        div().relative().child(super::tracked(&anchor)).child(
                            action_button("add-key", window, cx)
                                .text("Pick one…")
                                .icon("add")
                                .on_click(cx.listener(|this, _, _, cx| this.open_menu("key", cx))),
                        ),
                    )
                })
                .child(super::controls::adder(entry, ENTRY_WIDTH, t))
        });

        div()
            .w_full()
            .flex()
            .flex_col()
            .when(nothing, |d| {
                d.child(label_text(empty, t.text_body, t.muted, t))
            })
            .children(lines)
            .children(add)
            .into_any_element()
    }

    /// An entry's line: its name, which unfolds it, and its remove button.
    #[allow(clippy::too_many_arguments)]
    fn entry_head(
        &mut self,
        key: &str,
        title: &str,
        off: bool,
        open: bool,
        t: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = SharedString::from(format!("entry-{key}"));
        let this = self.this.clone();
        let name = key.to_owned();
        let lit = t.raised.opacity(0.5);
        let line = div()
            .id(id.clone())
            .relative()
            .flex_1()
            .min_w_0()
            .h(t.row_height)
            .flex()
            .items_center()
            .gap(t.space_small)
            .rounded(t.radius_control)
            .hover(move |style| style.bg(lit))
            .child(
                symbol(if open { "expand_more" } else { "chevron_right" })
                    .size(18.)
                    .color(t.muted),
            )
            .child(
                label_text(
                    title.to_owned(),
                    t.text_body,
                    if off { t.muted } else { t.foreground },
                    t,
                )
                .font_weight(t.weight_label)
                .min_w_0()
                .truncate(),
            )
            .when(off, |d| {
                d.child(label_text("Off", t.text_caption, t.muted, t))
            });
        let line = keys::pressable(line, id, t.radius_control, t, window, cx, move |_, cx| {
            let _ = this.update(cx, |this, cx| {
                this.opened = if this.opened.as_deref() == Some(name.as_str()) {
                    None
                } else {
                    Some(name.clone())
                };
                cx.notify();
            });
        });
        let name = key.to_owned();
        div()
            .w_full()
            .flex()
            .items_center()
            .gap(t.space_small)
            .child(line)
            .child(
                div()
                    .id(SharedString::from(format!("drop-tip-{key}")))
                    .flex_none()
                    .tooltip(keys::tip(format!("Remove {title}")))
                    .child(
                        action_button(SharedString::from(format!("drop-{key}")), window, cx)
                            .icon("delete")
                            .tone(Tone::Ghost)
                            .size(16.)
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.remove_key(&name, cx)),
                            ),
                    ),
            )
            .into_any_element()
    }
}
