//! Turning a [`Node`] tree into kit controls, every render.
//!
//! Each node gets an element id from its place in the tree (`0.2.1`) and,
//! inside a `for`, its key, so controls keep their state (a slider's drag,
//! a text field's cursor) while the payload changes around them.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui::{
    AnyElement, App, Context, Div, ElementId, Entity, FontWeight, Hsla, InteractiveElement as _,
    IntoElement, ParentElement as _, Pixels, SharedString, StatefulInteractiveElement as _,
    Styled, Window, div, img, px,
};
use serde_json::Value;

use super::node::{
    Action, Align, Common, Flex, Justify, Kind, Node, Radius, Role, SegmentOption, Size, SizeName,
    Space, TextAlign, TextSize, Tone, Vars, Weight, instances,
};
use super::view::{DeclarativeView, Embed, EnvParts, Field, GetIn, host, new_field};
use crate::button::{self, button, icon_button};
use crate::icons;
use crate::list_row::list_row;
use crate::rolling_text::rolling_text;
use crate::scroll::scroll_area;
use crate::segmented::{self, segmented};
use crate::shapes::{ShapeKind, expressive_shape};
use crate::slider::slider;
use crate::small::{badge, progress_bar};
use crate::switch::switch;
use crate::symbol::symbol;
use crate::theme::{ActiveTheme as _, Theme};
use crate::tile::{TileTone, tile};
use crate::view::{Slot, ViewInit};
use crate::wavy::{wavy_progress, wavy_ring};


/// One render's walk over the tree.
pub(super) struct Build<'a> {
    view: &'a DeclarativeView,
    fields: &'a mut HashMap<SharedString, Field>,
    embeds: &'a mut HashMap<SharedString, Embed>,
    /// Ids of the fields and embeds this render used; the rest are dropped.
    used: HashSet<SharedString>,
    now: f64,
    entity: Entity<DeclarativeView>,
    /// Whether something drawn needs the ticker (a playing wave).
    pub animating: bool,
}

impl<'a> Build<'a> {
    pub fn new(
        view: &'a DeclarativeView,
        fields: &'a mut HashMap<SharedString, Field>,
        embeds: &'a mut HashMap<SharedString, Embed>,
        now: f64,
        entity: Entity<DeclarativeView>,
    ) -> Self {
        Self {
            view,
            fields,
            embeds,
            used: HashSet::new(),
            now,
            entity,
            animating: false,
        }
    }

    /// The root: its first instance (a `for` on the root shows only the
    /// first), or nothing.
    pub fn root(
        &mut self,
        node: &Node,
        window: &mut Window,
        cx: &mut Context<DeclarativeView>,
    ) -> AnyElement {
        let mut vars = Vars::new();
        let element = self
            .nodes(node, "0", &mut vars, window, cx)
            .into_iter()
            .next()
            .unwrap_or_else(|| div().into_any_element());
        let used = &self.used;
        self.fields.retain(|id, _| used.contains(id));
        self.embeds.retain(|id, _| used.contains(id));
        element
    }

    fn env<'b>(&'b self, vars: &'b [(String, Value)], cx: &'b App) -> EnvParts<'b> {
        self.view.env(vars, cx)
    }

    /// A node's instances: none when its `if` is false, one per item with a
    /// `for`, else one.
    fn nodes(
        &mut self,
        node: &Node,
        id: &str,
        vars: &mut Vars,
        window: &mut Window,
        cx: &mut Context<DeclarativeView>,
    ) -> Vec<AnyElement> {
        let found = self.env(vars, cx).with(|env| instances(node, id, env));
        found
            .into_iter()
            .map(|(id, mut vars)| self.element(node, &id, &mut vars, window, cx))
            .collect()
    }

    fn children(
        &mut self,
        children: &[Node],
        id: &str,
        vars: &mut Vars,
        window: &mut Window,
        cx: &mut Context<DeclarativeView>,
    ) -> Vec<AnyElement> {
        children
            .iter()
            .enumerate()
            .flat_map(|(index, child)| self.nodes(child, &format!("{id}.{index}"), vars, window, cx))
            .collect()
    }

    fn child(
        &mut self,
        child: Option<&Node>,
        id: &str,
        vars: &mut Vars,
        window: &mut Window,
        cx: &mut Context<DeclarativeView>,
    ) -> Vec<AnyElement> {
        match child {
            Some(child) => self.nodes(child, &format!("{id}.0"), vars, window, cx),
            None => Vec::new(),
        }
    }

    /// A handler that runs `action` with the vars in scope now.
    fn handler(&self, action: &Action, vars: &[(String, Value)]) -> Handler {
        Handler {
            entity: self.entity.clone(),
            action: Rc::new(action.clone()),
            vars: Rc::new(vars.to_vec()),
        }
    }

    fn element(
        &mut self,
        node: &Node,
        id: &str,
        vars: &mut Vars,
        window: &mut Window,
        cx: &mut Context<DeclarativeView>,
    ) -> AnyElement {
        let t = cx.theme().clone();
        let common = &node.common;
        let eid = ElementId::Name(SharedString::from(id.to_owned()));
        let click = common.on_click.as_ref().map(|action| self.handler(action, vars));
        // Whether the control took the click itself.
        let mut clicked = false;

        let inner: AnyElement = match &node.kind {
            Kind::Column(flex) | Kind::Row(flex) => {
                let row = matches!(node.kind, Kind::Row(_));
                let children = self.children(&flex.children, id, vars, window, cx);
                let el = flex_box(div(), row, flex, &t).children(children);
                // A container is styled itself, not wrapped.
                return finish(el, common, eid, click, self, vars, &t, cx);
            }
            Kind::Stack { children } => {
                let mut elements = self.children(children, id, vars, window, cx).into_iter();
                let mut el = div().relative().flex().flex_col();
                if let Some(first) = elements.next() {
                    el = el.child(first);
                }
                for over in elements {
                    el = el.child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(over),
                    );
                }
                return finish(el, common, eid, click, self, vars, &t, cx);
            }
            Kind::Scroll {
                children,
                gap,
                horizontal,
            } => {
                let children: Vec<AnyElement> = self
                    .children(children, id, vars, window, cx)
                    .into_iter()
                    .map(|child| div().flex_none().child(child).into_any_element())
                    .collect();
                let gap = gap.map(|gap| space(&t, gap));
                let mut area = scroll_area(eid.clone()).children(children);
                if *horizontal {
                    area = area.horizontal();
                }
                if let Some(gap) = gap {
                    area = area.content(move |content| content.gap(gap));
                }
                let el = sized(area, common, self, vars, &t, cx);
                return wrap(el.into_any_element(), common, eid, click, self, vars, &t, cx, true);
            }
            Kind::Text {
                text,
                size,
                weight,
                color,
                wrap: wraps,
                align,
            } => {
                let env = self.env(vars, cx);
                let mut el = t
                    .text(text.get(&env).unwrap_or_default())
                    .text_size(text_size(&t, size.get(&env).unwrap_or(TextSize::Body)))
                    .font_weight(weight_of(&t, weight.get(&env).unwrap_or(Weight::Body)))
                    .text_color(role(&t, color.get(&env).unwrap_or(Role::Foreground)));
                if *wraps {
                    el = el.whitespace_normal();
                }
                el = match align {
                    Some(TextAlign::Center) => el.text_center(),
                    Some(TextAlign::End) => el.text_right(),
                    _ => el,
                };
                el.into_any_element()
            }
            Kind::RollingText {
                text,
                size,
                weight,
                color,
            } => {
                let env = self.env(vars, cx);
                rolling_text(eid.clone(), text.get(&env).unwrap_or_default())
                    .size(f32::from(text_size(&t, size.get(&env).unwrap_or(TextSize::Body))))
                    .weight(weight_of(&t, weight.get(&env).unwrap_or(Weight::Body)))
                    .color(role(&t, color.get(&env).unwrap_or(Role::Foreground)))
                    .into_any_element()
            }
            Kind::Symbol {
                name,
                size,
                color,
                filled,
            } => {
                let env = self.env(vars, cx);
                let mut el = symbol(name.get(&env).unwrap_or_default())
                    // design: Symbol.qml's default size.
                    .size(size.get(&env).unwrap_or(18.))
                    .color(role(&t, color.get(&env).unwrap_or(Role::Foreground)));
                if let Some(filled) = filled.get(&env) {
                    el = el.filled(filled);
                }
                el.into_any_element()
            }
            Kind::Image { source, size } => {
                let env = self.env(vars, cx);
                // design: a list row's picture size.
                let side = size.get(&env).unwrap_or(32.);
                let source = source.get(&env).unwrap_or_default();
                image(&source, side, &t)
            }
            Kind::Button {
                text,
                icon,
                tone,
                disabled,
            } => {
                clicked = true;
                let env = self.env(vars, cx);
                let mut el = button(eid.clone())
                    .tone(button_tone(tone.get(&env)))
                    .disabled(disabled.get(&env).unwrap_or(false));
                if let Some(text) = text.get(&env) {
                    el = el.text(text);
                }
                if let Some(icon) = icon.get(&env) {
                    el = el.icon(icon);
                }
                if let Some(click) = click.clone() {
                    el = el.on_click(move |_, window, cx| click.run(None, window, cx));
                }
                el.into_any_element()
            }
            Kind::IconButton {
                icon,
                size,
                tone,
                disabled,
            } => {
                clicked = true;
                let env = self.env(vars, cx);
                let mut el = icon_button(eid.clone(), icon.get(&env).unwrap_or_default())
                    .tone(match tone.get(&env) {
                        Some(tone) => button_tone(Some(tone)),
                        None => button::Tone::Ghost,
                    })
                    .disabled(disabled.get(&env).unwrap_or(false));
                if let Some(size) = size.get(&env) {
                    el = el.size(size);
                }
                if let Some(click) = click.clone() {
                    el = el.on_click(move |_, window, cx| click.run(None, window, cx));
                }
                el.into_any_element()
            }
            Kind::Slider {
                value,
                icon,
                on_change,
                on_release,
            } => {
                let env = self.env(vars, cx);
                let mut el = slider(eid.clone(), value.get(&env).unwrap_or(0.).clamp(0., 1.)).w_full();
                if let Some(icon) = icon.get(&env) {
                    el = el.icon(icon);
                }
                if let Some(action) = on_change {
                    let handler = self.handler(action, vars);
                    el = el.on_moved(move |v, window, cx| handler.run(Some(number(v)), window, cx));
                }
                if let Some(action) = on_release {
                    let handler = self.handler(action, vars);
                    el = el.on_released(move |v, window, cx| handler.run(Some(number(v)), window, cx));
                }
                el.into_any_element()
            }
            Kind::Switch { checked, on_change } => {
                let env = self.env(vars, cx);
                let mut el = switch(eid.clone(), checked.get(&env).unwrap_or(false));
                if let Some(action) = on_change {
                    let handler = self.handler(action, vars);
                    el = el.on_toggle(move |v, window, cx| handler.run(Some(Value::Bool(v)), window, cx));
                }
                el.into_any_element()
            }
            Kind::Segmented {
                options,
                value,
                on_change,
            } => {
                let env = self.env(vars, cx);
                let options = options
                    .iter()
                    .map(|SegmentOption { value, label, icon }| {
                        let option = segmented::SegmentOption::new(
                            value.clone(),
                            label.get(&env).unwrap_or_default(),
                        );
                        match icon {
                            Some(icon) => option.icon(icon.clone()),
                            None => option,
                        }
                    })
                    .collect();
                let mut el =
                    segmented(eid.clone(), options, value.get(&env).unwrap_or_default()).w_full();
                if let Some(action) = on_change {
                    let handler = self.handler(action, vars);
                    el = el.on_pick(move |v, window, cx| {
                        handler.run(Some(Value::String(v.to_owned())), window, cx)
                    });
                }
                el.into_any_element()
            }
            Kind::Tile {
                icon,
                title,
                subtitle,
                checked,
                tone,
                horizontal,
            } => {
                clicked = true;
                let env = self.env(vars, cx);
                let mut el = tile(
                    eid.clone(),
                    icon.get(&env).unwrap_or_default(),
                    title.get(&env).unwrap_or_default(),
                )
                .checked(checked.get(&env).unwrap_or(false))
                .tone(match tone.get(&env) {
                    Some(Tone::Danger) => TileTone::Danger,
                    _ => TileTone::Accent,
                });
                if let Some(subtitle) = subtitle.get(&env) {
                    el = el.subtitle(subtitle);
                }
                if *horizontal {
                    el = el.horizontal();
                }
                if let Some(click) = click.clone() {
                    el = el.on_click(move |_, window, cx| click.run(None, window, cx));
                }
                el.w_full().into_any_element()
            }
            Kind::ListRow {
                icon,
                image,
                title,
                subtitle,
                selected,
                flat,
                marker,
                trailing,
            } => {
                clicked = true;
                let trailing = self.child(trailing.as_deref(), id, vars, window, cx);
                let env = self.env(vars, cx);
                let mut el = list_row(eid.clone())
                    .selected(selected.get(&env).unwrap_or(false))
                    .flat(*flat)
                    .marker(*marker)
                    .w_full();
                if let Some(icon) = icon.get(&env) {
                    el = el.icon(icon);
                }
                if let Some(image) = image.get(&env) {
                    el = el.image(image_path(&image, 32.));
                }
                if let Some(title) = title.get(&env) {
                    el = el.title(title);
                }
                if let Some(subtitle) = subtitle.get(&env) {
                    el = el.subtitle(subtitle);
                }
                if !trailing.is_empty() {
                    el = el.trailing(div().flex().items_center().children(trailing));
                }
                if let Some(click) = click.clone() {
                    el = el.on_click(move |_, window, cx| click.run(None, window, cx));
                }
                el.into_any_element()
            }
            Kind::Progress { value, color } => {
                let env = self.env(vars, cx);
                progress_bar(eid.clone(), value.get(&env).unwrap_or(0.).clamp(0., 1.))
                    .fill(role(&t, color.get(&env).unwrap_or(Role::Accent)))
                    .w_full()
                    .into_any_element()
            }
            Kind::WavyProgress {
                value,
                playing,
                on_change,
                on_release,
            } => {
                let (playing, value) = {
                    let env = self.env(vars, cx);
                    (playing.get(&env).unwrap_or(false), value.get(&env).unwrap_or(0.))
                };
                self.animating |= playing;
                let mut el = wavy_progress(eid.clone(), value.clamp(0., 1.))
                    .playing(playing)
                    .now(self.now)
                    .interactive(on_change.is_some() || on_release.is_some());
                if let Some(action) = on_change {
                    let handler = self.handler(action, vars);
                    el = el.on_moved(move |v, window, cx| handler.run(Some(number(v)), window, cx));
                }
                if let Some(action) = on_release {
                    let handler = self.handler(action, vars);
                    el = el.on_released(move |v, window, cx| handler.run(Some(number(v)), window, cx));
                }
                div().w_full().child(el).into_any_element()
            }
            Kind::WavyRing {
                value,
                size,
                wavy,
                color,
                thickness,
                track,
                track_opacity,
                child,
            } => {
                let children = self.child(child.as_deref(), id, vars, window, cx);
                let env = self.env(vars, cx);
                let mut el = wavy_ring(eid.clone(), value.get(&env).unwrap_or(0.).clamp(0., 1.))
                    // design: Controls.qml's ring size.
                    .size(size.get(&env).unwrap_or(64.))
                    .wavy(wavy.get(&env).unwrap_or(true));
                if let Some(color) = color.get(&env) {
                    el = el.color(role(&t, color));
                }
                if let Some(thickness) = thickness.get(&env) {
                    el = el.thickness(thickness.max(0.));
                }
                let opacity = track_opacity.get(&env).map(|alpha| alpha.clamp(0., 1.));
                if track.is_some() || opacity.is_some() {
                    let base = track.get(&env).map_or(t.raised, |track| role(&t, track));
                    el = el.track(base.opacity(opacity.unwrap_or(1.)));
                }
                el.children(children).into_any_element()
            }
            Kind::Shape { shape, size, child } => {
                let children = self.child(child.as_deref(), id, vars, window, cx);
                let env = self.env(vars, cx);
                expressive_shape(ShapeKind::parse(&shape.get(&env).unwrap_or_default()))
                    // design: Controls.qml's shape size.
                    .size(size.get(&env).unwrap_or(40.))
                    .children(children)
                    .into_any_element()
            }
            Kind::Badge { count } => {
                let count = count.get(&self.env(vars, cx)).unwrap_or(0.).max(0.) as u32;
                if count == 0 {
                    div().into_any_element()
                } else {
                    badge(count, cx).into_any_element()
                }
            }
            Kind::TextField {
                placeholder,
                text,
                masked,
                area,
                on_change,
                on_submit,
            } => {
                let (placeholder, text) = {
                    let env = self.env(vars, cx);
                    (placeholder.get(&env).unwrap_or_default(), text.get(&env))
                };
                let key = SharedString::from(id.to_owned());
                self.used.insert(key.clone());
                let field = self
                    .fields
                    .entry(key)
                    .or_insert_with(|| new_field(*area, cx));
                {
                    let mut handlers = field.handlers.borrow_mut();
                    handlers.on_change = on_change.clone();
                    handlers.on_submit = on_submit.clone();
                    handlers.vars = vars.clone();
                }
                let entity = field.entity.clone();
                if field.placeholder != placeholder {
                    field.placeholder = placeholder.clone();
                    entity.update(cx, |f, cx| f.set_placeholder(placeholder, cx));
                }
                if field.masked != *masked {
                    field.masked = *masked;
                    let masked = *masked;
                    entity.update(cx, |f, cx| f.set_masked(masked, cx));
                }
                if field.bound != text {
                    field.bound = text.clone();
                    let handlers = field.handlers.clone();
                    handlers.borrow_mut().syncing = true;
                    entity.update(cx, |f, cx| f.set_text(text.unwrap_or_default(), cx));
                    handlers.borrow_mut().syncing = false;
                }
                div()
                    .flex()
                    .items_center()
                    .w_full()
                    .when_area(!*area, |el| el.h(t.control_height + t.space_tiny))
                    .px(t.space_small)
                    .py(if *area { t.space_small } else { px(0.) })
                    .rounded(t.radius_field)
                    .bg(t.raised)
                    .child(entity)
                    .into_any_element()
            }
            Kind::Spacer { size } => {
                let el = match size {
                    Some(size) => {
                        let gap = space(&t, *size);
                        div().flex_none().w(gap).h(gap)
                    }
                    None => div().flex_1(),
                };
                el.into_any_element()
            }
            Kind::View {
                module,
                view,
                payload,
            } => {
                let (module, view, payload) = {
                    let env = self.env(vars, cx);
                    (
                        module.get(&env).unwrap_or_default(),
                        view.get(&env).unwrap_or_default(),
                        payload.get(&env).unwrap_or(Value::Null),
                    )
                };
                self.embed(id, module, view, payload, &t, window, cx)
            }
        };
        let click = if clicked { None } else { click };
        wrap(inner, common, eid, click, self, vars, &t, cx, false)
    }

    /// A `view` node's view: built once per id and module/view, then handed
    /// each new payload.
    #[allow(clippy::too_many_arguments)]
    fn embed(
        &mut self,
        id: &str,
        module: String,
        view: String,
        payload: Value,
        t: &Theme,
        window: &mut Window,
        cx: &mut Context<DeclarativeView>,
    ) -> AnyElement {
        let key = SharedString::from(id.to_owned());
        self.used.insert(key.clone());
        if let Some(embed) = self.embeds.get_mut(&key)
            && embed.module == module
            && embed.view == view
        {
            if embed.payload != payload {
                embed.payload = payload.clone();
                embed.built.set_payload(&payload, window, cx);
            }
            return embed.built.clone().into_any_element();
        }
        let Some(host) = host(cx) else {
            return t
                .text(format!("{module}/{view}"))
                .text_size(t.text_caption)
                .text_color(t.muted)
                .into_any_element();
        };
        let init = ViewInit {
            module: module.clone().into(),
            view: view.clone().into(),
            slot: Slot::Embedded,
            output: self.view.init.output.clone(),
            window: self.view.init.window.clone(),
        };
        let built = host(&module, &view, &payload, init, window, cx);
        self.embeds.insert(
            key,
            Embed {
                module,
                view,
                payload,
                built: built.clone(),
            },
        );
        built.into_any_element()
    }
}

/// A click or change handler's parts, cheap to clone into closures.
#[derive(Clone)]
struct Handler {
    entity: Entity<DeclarativeView>,
    action: Rc<Action>,
    vars: Rc<Vars>,
}

impl Handler {
    fn run(&self, value: Option<Value>, _window: &mut Window, cx: &mut App) {
        let (action, vars) = (self.action.clone(), self.vars.clone());
        self.entity
            .update(cx, |view, cx| view.run(&action, &vars, value, cx));
    }
}

/// `when` for plain divs, without importing `FluentBuilder` everywhere.
trait WhenArea: Sized {
    fn when_area(self, test: bool, f: impl FnOnce(Self) -> Self) -> Self {
        if test { f(self) } else { self }
    }
}

impl WhenArea for Div {}

fn number(value: f32) -> Value {
    super::expr::number(f64::from(value))
}

/// A row or column's flex layout.
fn flex_box(el: Div, row: bool, flex: &Flex, t: &Theme) -> Div {
    let mut el = el.flex();
    el = if row { el.flex_row() } else { el.flex_col() };
    if let Some(gap) = flex.gap {
        el = el.gap(space(t, gap));
    }
    el = match flex.align {
        Some(Align::Center) => el.items_center(),
        Some(Align::End) => el.items_end(),
        Some(Align::Stretch) => el.items_stretch(),
        Some(Align::Start) => el.items_start(),
        // Rows center their children across, as QML's RowLayout does for
        // a row of a symbol and a text; columns keep them at the start.
        None if row => el.items_center(),
        None => el.items_start(),
    };
    match flex.justify {
        Some(Justify::Center) => el.justify_center(),
        Some(Justify::End) => el.justify_end(),
        Some(Justify::Between) => el.justify_between(),
        Some(Justify::Around) => el.justify_around(),
        Some(Justify::Start) | None => el,
    }
}

/// Apply the common width, height and grow.
fn sized<E: Styled>(
    mut el: E,
    common: &Common,
    build: &Build<'_>,
    vars: &[(String, Value)],
    t: &Theme,
    cx: &App,
) -> E {
    let env = build.env(vars, cx);
    match common.width.get(&env) {
        Some(Size::Named(SizeName::Fill)) => el = el.w_full(),
        Some(size) => el = el.w(length(t, size)).flex_none(),
        None => {}
    }
    match common.height.get(&env) {
        Some(Size::Named(SizeName::Fill)) => el = el.h_full(),
        Some(size) => el = el.h(length(t, size)),
        None => {}
    }
    if common.grow {
        el = el.flex_1().min_w_0();
    }
    el
}

/// Apply the common box properties: padding, background, border, radius,
/// opacity.
fn boxed(
    mut el: Div,
    common: &Common,
    build: &Build<'_>,
    vars: &[(String, Value)],
    t: &Theme,
    cx: &App,
) -> Div {
    let env = build.env(vars, cx);
    if let Some(padding) = common.padding {
        el = el.p(space(t, padding));
    }
    if let Some(padding) = common.padding_x {
        el = el.px(space(t, padding));
    }
    if let Some(padding) = common.padding_y {
        el = el.py(space(t, padding));
    }
    if let Some(background) = common.background.get(&env) {
        el = el.bg(role(t, background));
    }
    if let Some(border) = common.border.get(&env) {
        el = el.border_1().border_color(role(t, border));
    }
    if let Some(radius) = common.radius {
        el = el.rounded(corner(t, radius));
    }
    if let Some(opacity) = common.opacity.get(&env) {
        el = el.opacity(opacity.clamp(0., 1.));
    }
    el
}

/// Whether a node sets any box property, so a control needs a wrapper.
fn has_box(common: &Common) -> bool {
    common.padding.is_some()
        || common.padding_x.is_some()
        || common.padding_y.is_some()
        || common.background.is_some()
        || common.border.is_some()
        || common.radius.is_some()
        || common.opacity.is_some()
}

/// A container: styled itself, clickable if it has a click.
#[allow(clippy::too_many_arguments)]
fn finish(
    el: Div,
    common: &Common,
    id: ElementId,
    click: Option<Handler>,
    build: &Build<'_>,
    vars: &[(String, Value)],
    t: &Theme,
    cx: &App,
) -> AnyElement {
    let el = boxed(sized(el, common, build, vars, t, cx), common, build, vars, t, cx);
    clickable(el, id, click)
}

/// A control: wrapped in a div when it has a size, a box property or a
/// click it doesn't take itself. `sized_already` when the control took the
/// size.
#[allow(clippy::too_many_arguments)]
fn wrap(
    inner: AnyElement,
    common: &Common,
    id: ElementId,
    click: Option<Handler>,
    build: &Build<'_>,
    vars: &[(String, Value)],
    t: &Theme,
    cx: &App,
    sized_already: bool,
) -> AnyElement {
    let sizes = !sized_already
        && (common.width.is_some() || common.height.is_some() || common.grow);
    if !sizes && !has_box(common) && click.is_none() {
        return inner;
    }
    let mut el = div().flex().flex_col().child(inner);
    if sizes {
        el = sized(el, common, build, vars, t, cx);
    }
    let el = boxed(el, common, build, vars, t, cx);
    clickable(el, id, click)
}

fn clickable(el: Div, id: ElementId, click: Option<Handler>) -> AnyElement {
    match click {
        Some(click) => el
            .id(id)
            .cursor_pointer()
            .on_click(move |_, window, cx| click.run(None, window, cx))
            .into_any_element(),
        None => el.into_any_element(),
    }
}

/// An image from a file path, or an icon theme name.
fn image(source: &str, side: f32, t: &Theme) -> AnyElement {
    let path = image_path(source, side);
    if path.is_empty() {
        return div()
            .size(px(side))
            .rounded(t.radius_small)
            .bg(t.raised)
            .into_any_element();
    }
    img(std::path::PathBuf::from(path.as_ref()))
        .size(px(side))
        .rounded(t.radius_small)
        .into_any_element()
}

/// A path as given, or an icon's path from the icon theme; empty when none.
fn image_path(source: &str, side: f32) -> SharedString {
    if source.starts_with('/') {
        return source.to_owned().into();
    }
    let source = source.strip_prefix("file://").unwrap_or(source);
    if source.starts_with('/') {
        return source.to_owned().into();
    }
    icons::path(source, side.max(1.) as u32)
        .map(|path| path.to_string_lossy().into_owned().into())
        .unwrap_or_default()
}

fn button_tone(tone: Option<Tone>) -> button::Tone {
    match tone {
        Some(Tone::Accent) => button::Tone::Accent,
        Some(Tone::Danger) => button::Tone::Danger,
        Some(Tone::Ghost) => button::Tone::Ghost,
        Some(Tone::Neutral) | None => button::Tone::Neutral,
    }
}

pub(super) fn role(t: &Theme, role: Role) -> Hsla {
    match role {
        Role::Background => t.background,
        Role::Surface => t.surface,
        Role::Raised => t.raised,
        Role::Highlight => t.highlight,
        Role::Foreground => t.foreground,
        Role::Muted => t.muted,
        Role::Accent => t.accent,
        Role::OnAccent => t.on_accent,
        Role::Danger => t.danger,
        Role::Success => t.success,
        Role::Border => t.border,
        Role::Shadow => t.shadow,
        Role::Transparent => gpui::transparent_black(),
    }
}

pub(super) fn space(t: &Theme, space: Space) -> Pixels {
    match space {
        Space::None => px(0.),
        Space::Tiny => t.space_tiny,
        Space::Small => t.space_small,
        Space::Medium => t.space_medium,
        Space::Large => t.space_large,
        Space::Huge => t.space_huge,
        Space::Padding => t.padding,
    }
}

pub(super) fn corner(t: &Theme, radius: Radius) -> Pixels {
    match radius {
        Radius::None => px(0.),
        Radius::Small => t.radius_small,
        Radius::Medium => t.radius_medium,
        Radius::Large => t.radius_large,
        Radius::Surface => t.radius_surface,
        Radius::Field => t.radius_field,
        Radius::Control => t.radius_control,
        // design: round ends, as QML's `radius: height / 2`.
        Radius::Full => px(9999.),
    }
}

pub(super) fn text_size(t: &Theme, size: TextSize) -> Pixels {
    match size {
        TextSize::Caption => t.text_caption,
        TextSize::Body => t.text_body,
        TextSize::Label => t.text_label,
        TextSize::Subtitle => t.text_subtitle,
        TextSize::Title => t.text_title,
        TextSize::Headline => t.text_headline,
        TextSize::Display => t.text_display,
    }
}

pub(super) fn weight_of(t: &Theme, weight: Weight) -> FontWeight {
    match weight {
        Weight::Body => t.weight_body,
        Weight::Label => t.weight_label,
        Weight::Title => t.weight_title,
    }
}

/// A fixed length: pixels or a theme size. `fill` is handled by the caller.
fn length(t: &Theme, size: Size) -> Pixels {
    match size {
        Size::Px(pixels) => px(pixels.max(0.)),
        Size::Named(SizeName::Control) => t.control_height,
        Size::Named(SizeName::Row) => t.row_height,
        Size::Named(SizeName::Tile) => t.tile_height,
        Size::Named(SizeName::Fill) => px(0.),
    }
}

