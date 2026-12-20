//! The file format: a [`ViewFile`] holds a tree of [`Node`]s. Every node has
//! a `type` and the common properties in [`Common`]; the rest depend on the
//! type ([`Kind`]). Names are kebab-case. Colors, sizes and spacing are theme
//! names, never raw values, so a view follows the user's theme.

use std::borrow::Cow;

use schemars::{JsonSchema, Schema, SchemaGenerator};
use serde::de::Error as _;
use serde::{Deserialize, Deserializer};
use serde_json::{Map, Value};

use super::bind::{Bind, coerce_by_name};
use super::expr::{Env, Expr};

/// A `<View>.json` file.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct ViewFile {
    /// The schema's URL or path, for editors. Ignored.
    #[serde(rename = "$schema", default)]
    pub schema: Option<String>,
    /// The view's own values, read as `local.<name>` and changed by `set`
    /// actions. They start as given here, each time the view is built.
    #[serde(default)]
    pub local: Map<String, Value>,
    /// Control center cards: whether the card has nothing to show. It reads
    /// `payload` and `local` only.
    #[serde(default)]
    pub hidden: Option<Bind<bool>>,
    /// The tree.
    pub root: Node,
}

/// One element of the tree: `{"type": "text", "text": "=payload.title"}`.
#[derive(Debug, Clone)]
pub struct Node {
    pub common: Common,
    pub kind: Kind,
}

/// The properties every node takes.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub struct Common {
    /// Show the node only when this is true.
    #[serde(rename = "if", default)]
    pub when: Option<Bind<bool>>,
    /// Repeat the node for each item of this list (or each value of an
    /// object), with `item` and `index` set.
    #[serde(rename = "for", default)]
    pub each: Option<Bind<Value>>,
    /// Another name for `item` inside a `for`, to reach an outer item from an
    /// inner list.
    #[serde(rename = "as", default)]
    pub alias: Option<String>,
    /// What tells repeated nodes apart, so a control keeps its state when the
    /// list changes: `=item.id`. The index by default.
    #[serde(default)]
    pub key: Option<Bind<String>>,
    #[serde(default)]
    pub width: Option<Bind<Size>>,
    #[serde(default)]
    pub height: Option<Bind<Size>>,
    /// Take the free space along the parent row or column.
    #[serde(default)]
    pub grow: bool,
    /// Padding on every side.
    #[serde(default)]
    pub padding: Option<Space>,
    /// Padding left and right; wins over `padding`.
    #[serde(default)]
    pub padding_x: Option<Space>,
    /// Padding above and below; wins over `padding`.
    #[serde(default)]
    pub padding_y: Option<Space>,
    #[serde(default)]
    pub background: Option<Bind<Role>>,
    /// A one-pixel border in this color.
    #[serde(default)]
    pub border: Option<Bind<Role>>,
    #[serde(default)]
    pub radius: Option<Radius>,
    /// 0 to 1.
    #[serde(default)]
    pub opacity: Option<Bind<f32>>,
    /// What a click does. Buttons, icon buttons, tiles and list rows take it
    /// as their own click; any other node becomes clickable.
    #[serde(default)]
    pub on_click: Option<Action>,
}

/// The keys of [`Common`], to split them from the type's own.
pub const COMMON_KEYS: [&str; 15] = [
    "if",
    "for",
    "as",
    "key",
    "width",
    "height",
    "grow",
    "padding",
    "padding-x",
    "padding-y",
    "background",
    "border",
    "radius",
    "opacity",
    "on-click",
];

/// What each type of node takes besides [`Common`].
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(
    tag = "type",
    rename_all = "kebab-case",
    rename_all_fields = "kebab-case",
    deny_unknown_fields
)]
pub enum Kind {
    /// Children top to bottom.
    Column(Flex),
    /// Children left to right.
    Row(Flex),
    /// Children on top of each other: the first sets the size, the others
    /// cover it, centered.
    Stack {
        #[serde(default)]
        children: Vec<Node>,
    },
    /// A column (or a row) that scrolls when its children don't fit. Give it
    /// a `height` (or `width`).
    Scroll {
        #[serde(default)]
        children: Vec<Node>,
        #[serde(default)]
        gap: Option<Space>,
        #[serde(default)]
        horizontal: bool,
    },
    /// A line of text in the theme's font.
    Text {
        text: Bind<String>,
        #[serde(default)]
        size: Option<Bind<TextSize>>,
        #[serde(default)]
        weight: Option<Bind<Weight>>,
        #[serde(default)]
        color: Option<Bind<Role>>,
        /// Wrap onto more lines instead of staying on one.
        #[serde(default)]
        wrap: bool,
        /// Where a wrapped text's lines sit.
        #[serde(default)]
        align: Option<TextAlign>,
    },
    /// Text whose characters roll when they change, like a counter.
    RollingText {
        text: Bind<String>,
        #[serde(default)]
        size: Option<Bind<TextSize>>,
        #[serde(default)]
        weight: Option<Bind<Weight>>,
        #[serde(default)]
        color: Option<Bind<Role>>,
    },
    /// An icon from Material Symbols, by name (`volume`, `wifi`).
    Symbol {
        name: Bind<String>,
        /// Pixels; 18 by default.
        #[serde(default)]
        size: Option<Bind<f32>>,
        #[serde(default)]
        color: Option<Bind<Role>>,
        #[serde(default)]
        filled: Option<Bind<bool>>,
    },
    /// A picture: an absolute file path, or an icon theme name.
    Image {
        source: Bind<String>,
        /// Pixels, square; 32 by default.
        #[serde(default)]
        size: Option<Bind<f32>>,
    },
    /// A pill button with text, an icon, or both.
    Button {
        #[serde(default)]
        text: Option<Bind<String>>,
        #[serde(default)]
        icon: Option<Bind<String>>,
        #[serde(default)]
        tone: Option<Bind<Tone>>,
        #[serde(default)]
        disabled: Option<Bind<bool>>,
    },
    /// A round button with an icon.
    IconButton {
        icon: Bind<String>,
        /// Icon pixels.
        #[serde(default)]
        size: Option<Bind<f32>>,
        #[serde(default)]
        tone: Option<Bind<Tone>>,
        #[serde(default)]
        disabled: Option<Bind<bool>>,
    },
    /// A 0 to 1 slider. `value` in the actions is where it moved to.
    Slider {
        value: Bind<f32>,
        #[serde(default)]
        icon: Option<Bind<String>>,
        /// While dragging.
        #[serde(default)]
        on_change: Option<Action>,
        /// When let go.
        #[serde(default)]
        on_release: Option<Action>,
    },
    /// An on/off switch. `value` in the action is the new state.
    Switch {
        checked: Bind<bool>,
        #[serde(default)]
        on_change: Option<Action>,
    },
    /// One choice of a few. `value` in the action is the picked option's.
    Segmented {
        options: Vec<SegmentOption>,
        value: Bind<String>,
        #[serde(default)]
        on_change: Option<Action>,
    },
    /// A control center tile.
    Tile {
        icon: Bind<String>,
        title: Bind<String>,
        #[serde(default)]
        subtitle: Option<Bind<String>>,
        #[serde(default)]
        checked: Option<Bind<bool>>,
        /// `accent` (the default) or `danger`.
        #[serde(default)]
        tone: Option<Bind<Tone>>,
        /// An icon beside the text, for toggles, instead of above it.
        #[serde(default)]
        horizontal: bool,
    },
    /// A row of a list: an icon or picture, a title and subtitle, and
    /// something at the end.
    ListRow {
        #[serde(default)]
        icon: Option<Bind<String>>,
        /// A file path or icon theme name, instead of `icon`.
        #[serde(default)]
        image: Option<Bind<String>>,
        #[serde(default)]
        title: Option<Bind<String>>,
        #[serde(default)]
        subtitle: Option<Bind<String>>,
        #[serde(default)]
        selected: Option<Bind<bool>>,
        /// No fill at rest.
        #[serde(default)]
        flat: bool,
        /// A bar at the start while selected.
        #[serde(default)]
        marker: bool,
        #[serde(default)]
        trailing: Option<Box<Node>>,
    },
    /// A flat 0 to 1 bar.
    Progress {
        value: Bind<f32>,
        #[serde(default)]
        color: Option<Bind<Role>>,
    },
    /// A 0 to 1 bar that waves while `playing`.
    WavyProgress {
        value: Bind<f32>,
        #[serde(default)]
        playing: Option<Bind<bool>>,
        /// `value` in the actions is where it was dragged to; without any,
        /// the bar can't be dragged.
        #[serde(default)]
        on_change: Option<Action>,
        #[serde(default)]
        on_release: Option<Action>,
    },
    /// A 0 to 1 ring with a child in the middle.
    WavyRing {
        value: Bind<f32>,
        /// Pixels; 64 by default.
        #[serde(default)]
        size: Option<Bind<f32>>,
        #[serde(default)]
        wavy: Option<Bind<bool>>,
        #[serde(default)]
        color: Option<Bind<Role>>,
        /// The line's width in pixels; the control's 4 by default.
        #[serde(default)]
        thickness: Option<Bind<f32>>,
        /// The track's color; `raised` by default.
        #[serde(default)]
        track: Option<Bind<Role>>,
        /// The track color's opacity, 0 to 1, like QML's `Qt.alpha`.
        #[serde(default)]
        track_opacity: Option<Bind<f32>>,
        #[serde(default)]
        child: Option<Box<Node>>,
    },
    /// An expressive shape in the accent color with a child in the middle.
    Shape {
        /// circle, pentagon, cookie, clover, burst, hexagon, octagon,
        /// squircle or pill.
        shape: Bind<String>,
        /// Pixels; 40 by default.
        #[serde(default)]
        size: Option<Bind<f32>>,
        #[serde(default)]
        child: Option<Box<Node>>,
    },
    /// A small count. Hidden at zero.
    Badge { count: Bind<f32> },
    /// A text field, or a multi-line area. `value` in the actions is its
    /// text.
    TextField {
        #[serde(default)]
        placeholder: Option<Bind<String>>,
        /// The text it starts with, and is reset to whenever this changes.
        #[serde(default)]
        text: Option<Bind<String>>,
        /// Show dots, for passwords.
        #[serde(default)]
        masked: bool,
        /// Several lines that wrap.
        #[serde(default)]
        area: bool,
        /// On every change.
        #[serde(default)]
        on_change: Option<Action>,
        /// Enter in a field, Ctrl+Enter in an area.
        #[serde(default)]
        on_submit: Option<Action>,
    },
    /// Empty space: a fixed `size` along the parent, or all that is free.
    Spacer {
        #[serde(default)]
        size: Option<Space>,
    },
    /// Another view, by module and name, with its own payload.
    View {
        module: Bind<String>,
        view: Bind<String>,
        #[serde(default)]
        payload: Option<Bind<Value>>,
    },
}

/// A row's or a column's own properties.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Flex {
    #[serde(default)]
    pub children: Vec<Node>,
    /// Space between children.
    #[serde(default)]
    pub gap: Option<Space>,
    /// Where children sit across: start (default), center, end or stretch.
    #[serde(default)]
    pub align: Option<Align>,
    /// Where children sit along: start (default), center, end, between or
    /// around.
    #[serde(default)]
    pub justify: Option<Justify>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SegmentOption {
    pub value: String,
    pub label: Bind<String>,
    #[serde(default)]
    pub icon: Option<String>,
}

/// A width or height: pixels, `fill` (all the parent gives), or a theme
/// size (`control`, `row`, `tile`).
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum Size {
    Px(f32),
    Named(SizeName),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum SizeName {
    Fill,
    Control,
    Row,
    Tile,
}

/// Theme spacing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Space {
    None,
    Tiny,
    Small,
    Medium,
    Large,
    Huge,
    /// The island's own padding.
    Padding,
}

/// Theme corner radii.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Radius {
    None,
    Small,
    Medium,
    Large,
    /// Cards.
    Surface,
    /// Text fields.
    Field,
    /// Buttons and rows.
    Control,
    /// Round ends.
    Full,
}

/// Theme colors, by role.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Role {
    Background,
    Surface,
    Raised,
    Highlight,
    Foreground,
    Muted,
    Accent,
    OnAccent,
    Danger,
    Success,
    Border,
    Shadow,
    Transparent,
}

/// Theme text sizes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum TextSize {
    Caption,
    Body,
    Label,
    Subtitle,
    Title,
    Headline,
    Display,
}

/// Theme font weights.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Weight {
    Body,
    Label,
    Title,
}

/// A button's colors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Tone {
    Neutral,
    Accent,
    Danger,
    Ghost,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Align {
    Start,
    Center,
    End,
    Stretch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Justify {
    Start,
    Center,
    End,
    Between,
    Around,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum TextAlign {
    Start,
    Center,
    End,
}

coerce_by_name!(Size, Role, TextSize, Weight, Tone);

/// What a click or a change does.
#[derive(Debug, Clone)]
pub enum Action {
    /// `{"command": [module, action, args...]}`: run a module action, as
    /// `mochi ipc <module> <action> <args...>` would. Each part may be an
    /// expression; arguments are sent as text.
    Command(Vec<Bind<String>>),
    /// `{"event": "click"}` or `{"event": "dismiss"}`: tell the module what
    /// happened to its activity.
    Event(EventName),
    /// `{"set": "name", "value": ...}`: change `local.name`.
    Set { name: String, value: Bind<Value> },
    /// `[action, action...]`: each in order.
    All(Vec<Action>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum EventName {
    Click,
    Dismiss,
}

// ---------------------------------------------------------------------------
// Parsing nodes and actions, with errors that say where.

impl<'de> Deserialize<'de> for Node {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let Value::Object(mut fields) = Value::deserialize(deserializer)? else {
            return Err(D::Error::custom("a node is an object with a \"type\""));
        };
        let mut common = Map::new();
        for key in COMMON_KEYS {
            if let Some(value) = fields.remove(key) {
                common.insert(key.to_owned(), value);
            }
        }
        let name = match fields.get("type") {
            Some(Value::String(name)) => name.clone(),
            _ => return Err(D::Error::custom("a node needs a \"type\"")),
        };
        let common = Common::deserialize(Value::Object(common))
            .map_err(|error| D::Error::custom(format!("{name}: {error}")))?;
        let kind = Kind::deserialize(Value::Object(fields))
            .map_err(|error| D::Error::custom(format!("{name}: {error}")))?;
        Ok(Node { common, kind })
    }
}

// The shape of `Node` for the schema: `Common` and `Kind` side by side.
// The doc comment below is what editors show.
/// One element of the tree: a "type" and its properties, plus the ones
/// every node takes (if, for, width, padding, background, on-click...).
#[derive(JsonSchema)]
#[allow(dead_code)]
struct NodeSchema {
    #[serde(flatten)]
    common: Common,
    #[serde(flatten)]
    kind: Kind,
}

impl JsonSchema for Node {
    fn schema_name() -> Cow<'static, str> {
        "Node".into()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        NodeSchema::json_schema(generator)
    }
}

impl<'de> Deserialize<'de> for Action {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        action(value).map_err(D::Error::custom)
    }
}

fn action(value: Value) -> Result<Action, String> {
    let fields = match value {
        Value::Array(list) => {
            return list.into_iter().map(action).collect::<Result<_, _>>().map(Action::All);
        }
        Value::Object(fields) => fields,
        other => return Err(format!("an action is an object or a list, not {other}")),
    };
    let keys: Vec<&str> = fields.keys().map(String::as_str).collect();
    let parse = |key: &str| -> Result<Value, String> {
        fields.get(key).cloned().ok_or_else(|| format!("{key:?} is missing"))
    };
    match keys.as_slice() {
        ["command"] => {
            let parts: Vec<Bind<String>> =
                serde_json::from_value(parse("command")?).map_err(|e| format!("command: {e}"))?;
            if parts.len() < 2 {
                return Err("command: give at least [module, action]".into());
            }
            Ok(Action::Command(parts))
        }
        ["event"] => serde_json::from_value(parse("event")?)
            .map(Action::Event)
            .map_err(|e| format!("event: {e}")),
        ["set", "value"] | ["value", "set"] => {
            let name: String =
                serde_json::from_value(parse("set")?).map_err(|e| format!("set: {e}"))?;
            let value =
                serde_json::from_value(parse("value")?).map_err(|e| format!("value: {e}"))?;
            Ok(Action::Set { name, value })
        }
        _ => Err(format!(
            "an action has \"command\", \"event\", or \"set\" with \"value\"; this one has {keys:?}"
        )),
    }
}

/// The shape of [`Action`] for the schema.
#[derive(JsonSchema)]
#[serde(untagged, deny_unknown_fields)]
#[allow(dead_code)]
enum ActionSchema {
    Command {
        /// [module, action, args...]
        command: Vec<Bind<String>>,
    },
    Event {
        event: EventName,
    },
    Set {
        /// The `local` value to change.
        set: String,
        value: Bind<Value>,
    },
    All(Vec<ActionSchema>),
}

impl JsonSchema for Action {
    fn schema_name() -> Cow<'static, str> {
        "Action".into()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        ActionSchema::json_schema(generator)
    }
}

// ---------------------------------------------------------------------------
// Walking the tree.

impl Node {
    /// Every node under this one, this one first.
    pub fn walk(&self, f: &mut dyn FnMut(&Node)) {
        f(self);
        for child in self.children() {
            child.walk(f);
        }
    }

    /// The nodes directly under this one.
    pub fn children(&self) -> Vec<&Node> {
        match &self.kind {
            Kind::Column(flex) | Kind::Row(flex) => flex.children.iter().collect(),
            Kind::Stack { children } | Kind::Scroll { children, .. } => children.iter().collect(),
            Kind::ListRow { trailing: child, .. }
            | Kind::WavyRing { child, .. }
            | Kind::Shape { child, .. } => child.iter().map(|child| &**child).collect(),
            _ => Vec::new(),
        }
    }
}

/// The names an instance of a node adds: `item`, `index` and its alias.
pub type Vars = Vec<(String, Value)>;

/// Where `node` shows in `env` (whose `vars` are the outer items): its
/// element id and names for each instance. None when its `if` is false; one
/// per item with a `for`, else one. An item's id is `id[key]`; a key seen
/// twice gets its index added so ids stay unique.
pub fn instances(node: &Node, id: &str, env: &Env<'_>) -> Vec<(String, Vars)> {
    let shown = |vars: &[(String, Value)]| {
        node.common
            .when
            .as_ref()
            .is_none_or(|when| when.value(&Env { vars, ..*env }).unwrap_or(false))
    };
    let Some(each) = &node.common.each else {
        return if shown(env.vars) {
            vec![(id.to_owned(), env.vars.to_vec())]
        } else {
            Vec::new()
        };
    };
    let items: Vec<Value> = match each.value(env) {
        Some(Value::Array(items)) => items,
        Some(Value::Object(fields)) => fields.into_iter().map(|(_, value)| value).collect(),
        _ => Vec::new(),
    };
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for (index, item) in items.into_iter().enumerate() {
        let mut vars = env.vars.to_vec();
        vars.push(("item".to_owned(), item.clone()));
        vars.push(("index".to_owned(), Value::from(index)));
        if let Some(alias) = &node.common.alias {
            vars.push((alias.clone(), item));
        }
        let key = node
            .common
            .key
            .as_ref()
            .and_then(|key| key.value(&Env { vars: &vars, ..*env }))
            .unwrap_or_else(|| index.to_string());
        let key = if seen.insert(key.clone()) {
            key
        } else {
            format!("{key}#{index}")
        };
        if shown(&vars) {
            out.push((format!("{id}[{key}]"), vars));
        }
    }
    out
}

/// The modules a file reads with `state('x')` and `live('x')`, to watch.
pub fn modules(file: &ViewFile) -> (Vec<String>, Vec<String>) {
    let (mut states, mut lives) = (Vec::new(), Vec::new());
    let mut visit = |expr: &Expr| expr.modules(&mut states, &mut lives);
    file.root.walk(&mut |node| node.exprs(&mut visit));
    if let Some(expr) = file.hidden.as_ref().and_then(Bind::expr) {
        visit(expr);
    }
    (states, lives)
}

impl Node {
    /// Each expression of this node (not its children).
    fn exprs(&self, f: &mut dyn FnMut(&Expr)) {
        let c = &self.common;
        let mut bind = |expr: Option<&Expr>| {
            if let Some(expr) = expr {
                f(expr);
            }
        };
        bind(c.when.as_ref().and_then(Bind::expr));
        bind(c.each.as_ref().and_then(Bind::expr));
        bind(c.key.as_ref().and_then(Bind::expr));
        bind(c.width.as_ref().and_then(Bind::expr));
        bind(c.height.as_ref().and_then(Bind::expr));
        bind(c.background.as_ref().and_then(Bind::expr));
        bind(c.border.as_ref().and_then(Bind::expr));
        bind(c.opacity.as_ref().and_then(Bind::expr));
        // The kind's own binds: through their JSON-free accessors.
        for expr in self.kind.exprs() {
            f(expr);
        }
    }
}

impl Kind {
    /// The expressions of this kind's own properties. Actions are left out:
    /// they run on a click, and read what they need then.
    fn exprs(&self) -> Vec<&Expr> {
        fn some<'a, T>(binds: &[Option<&'a Bind<T>>]) -> Vec<&'a Expr> {
            binds
                .iter()
                .filter_map(|bind| bind.and_then(Bind::expr))
                .collect()
        }
        match self {
            Kind::Column(_) | Kind::Row(_) | Kind::Stack { .. } | Kind::Scroll { .. } => {
                Vec::new()
            }
            Kind::Text {
                text,
                size,
                weight,
                color,
                ..
            }
            | Kind::RollingText {
                text,
                size,
                weight,
                color,
            } => [
                some(&[Some(text)]),
                some(&[size.as_ref()]),
                some(&[weight.as_ref()]),
                some(&[color.as_ref()]),
            ]
            .concat(),
            Kind::Symbol {
                name,
                size,
                color,
                filled,
            } => [
                some(&[Some(name)]),
                some(&[size.as_ref()]),
                some(&[color.as_ref()]),
                some(&[filled.as_ref()]),
            ]
            .concat(),
            Kind::Image { source, size } => [some(&[Some(source)]), some(&[size.as_ref()])].concat(),
            Kind::Button {
                text,
                icon,
                tone,
                disabled,
            } => [
                some(&[text.as_ref(), icon.as_ref()]),
                some(&[tone.as_ref()]),
                some(&[disabled.as_ref()]),
            ]
            .concat(),
            Kind::IconButton {
                icon,
                size,
                tone,
                disabled,
            } => [
                some(&[Some(icon)]),
                some(&[size.as_ref()]),
                some(&[tone.as_ref()]),
                some(&[disabled.as_ref()]),
            ]
            .concat(),
            Kind::Slider { value, icon, .. } => {
                [some(&[Some(value)]), some(&[icon.as_ref()])].concat()
            }
            Kind::Switch { checked, .. } => some(&[Some(checked)]),
            Kind::Segmented { options, value, .. } => {
                let mut all = some(&[Some(value)]);
                all.extend(some(&options.iter().map(|o| Some(&o.label)).collect::<Vec<_>>()));
                all
            }
            Kind::Tile {
                icon,
                title,
                subtitle,
                checked,
                tone,
                ..
            } => [
                some(&[Some(icon), Some(title), subtitle.as_ref()]),
                some(&[checked.as_ref()]),
                some(&[tone.as_ref()]),
            ]
            .concat(),
            Kind::ListRow {
                icon,
                image,
                title,
                subtitle,
                selected,
                ..
            } => [
                some(&[icon.as_ref(), image.as_ref(), title.as_ref(), subtitle.as_ref()]),
                some(&[selected.as_ref()]),
            ]
            .concat(),
            Kind::Progress { value, color } => {
                [some(&[Some(value)]), some(&[color.as_ref()])].concat()
            }
            Kind::WavyProgress { value, playing, .. } => {
                [some(&[Some(value)]), some(&[playing.as_ref()])].concat()
            }
            Kind::WavyRing {
                value,
                size,
                wavy,
                color,
                thickness,
                track,
                track_opacity,
                ..
            } => [
                some(&[
                    Some(value),
                    size.as_ref(),
                    thickness.as_ref(),
                    track_opacity.as_ref(),
                ]),
                some(&[wavy.as_ref()]),
                some(&[color.as_ref(), track.as_ref()]),
            ]
            .concat(),
            Kind::Shape { shape, size, .. } => {
                [some(&[Some(shape)]), some(&[size.as_ref()])].concat()
            }
            Kind::Badge { count } => some(&[Some(count)]),
            Kind::TextField {
                placeholder, text, ..
            } => some(&[placeholder.as_ref(), text.as_ref()]),
            Kind::Spacer { .. } => Vec::new(),
            Kind::View {
                module,
                view,
                payload,
            } => [some(&[Some(module), Some(view)]), some(&[payload.as_ref()])].concat(),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_node_splits_common_and_own_properties() {
        let node: Node = serde_json::from_value(json!({
            "type": "text",
            "text": "=payload.title",
            "size": "title",
            "if": "=payload.title != ''",
            "padding": "small",
            "on-click": {"command": ["media", "toggle"]},
        }))
        .unwrap();
        assert!(node.common.when.is_some());
        assert_eq!(node.common.padding, Some(Space::Small));
        assert!(matches!(node.common.on_click, Some(Action::Command(ref parts)) if parts.len() == 2));
        assert!(matches!(node.kind, Kind::Text { .. }));
    }

    #[test]
    fn typos_and_unknown_names_fail_with_where() {
        let error = serde_json::from_value::<Node>(json!({"type": "text", "txt": "hi"})).unwrap_err();
        assert!(error.to_string().starts_with("text: "), "{error}");
        assert!(error.to_string().contains("txt"), "{error}");
        let error = serde_json::from_value::<Node>(json!({
            "type": "column",
            "children": [{"type": "symbol", "name": "x", "color": "purple"}],
        }))
        .unwrap_err();
        assert!(error.to_string().contains("column: symbol: "), "{error}");
        assert!(error.to_string().contains("purple"), "{error}");
        assert!(serde_json::from_value::<Node>(json!({"type": "marquee"})).is_err());
        assert!(serde_json::from_value::<Node>(json!({"text": "no type"})).is_err());
        assert!(serde_json::from_value::<Node>(json!({"type": "row", "padding": 12})).is_err());
    }

    #[test]
    fn actions() {
        let all: Action = serde_json::from_value(json!([
            {"command": ["audio", "set-volume", "=round(value * 100)"]},
            {"event": "dismiss"},
            {"set": "open", "value": "=!local.open"},
        ]))
        .unwrap();
        let Action::All(list) = all else {
            panic!("a list is All");
        };
        assert!(matches!(list[0], Action::Command(ref parts) if parts.len() == 3));
        assert!(matches!(list[1], Action::Event(EventName::Dismiss)));
        assert!(matches!(list[2], Action::Set { ref name, .. } if name == "open"));
        assert!(serde_json::from_value::<Action>(json!({"command": ["only"]})).is_err());
        assert!(serde_json::from_value::<Action>(json!({"event": "explode"})).is_err());
        assert!(serde_json::from_value::<Action>(json!({"command": ["a", "b"], "event": "click"})).is_err());
    }

    #[test]
    fn sizes() {
        assert_eq!(serde_json::from_value::<Size>(json!(12)).unwrap(), Size::Px(12.));
        assert_eq!(serde_json::from_value::<Size>(json!("fill")).unwrap(), Size::Named(SizeName::Fill));
        assert!(serde_json::from_value::<Size>(json!("huge")).is_err());
    }
}
