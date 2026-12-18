//! The example trees parse, and expand as a render would walk them.

use serde_json::{Map, Value, json};

use super::bind::Bind;
use super::expr::Env;
use super::node::{Kind, Node, ViewFile, instances, modules};
use super::{parse, path, schema};

const HELLO: &str = include_str!("examples/hello.json");
const BUBBLE: &str = include_str!("examples/bubble.json");
const MIXER: &str = include_str!("examples/mixer.json");
const EVERY: &str = include_str!("examples/every.json");

/// The mixer's payload from `modules/audio/src/tour.rs`, the "mixer" step.
fn mixer_payload() -> Value {
    json!({
        "connected": true,
        "max_volume": 150,
        "output": {"name": "out", "description": "Arctis Nova 7", "volume": 62, "muted": false, "icon": "headset", "default": true},
        "input": {"name": "in", "description": "Webcam microphone", "volume": 80, "muted": false, "icon": "microphone", "default": true},
        "outputs": [
            {"name": "out", "description": "Arctis Nova 7", "volume": 62, "muted": false, "icon": "headset", "default": true},
            {"name": "speakers", "description": "Speakers", "volume": 40, "muted": false, "icon": "speaker", "default": false}
        ],
        "inputs": [
            {"name": "in", "description": "Webcam microphone", "volume": 80, "muted": false, "icon": "microphone", "default": true}
        ],
        "apps": [
            {"id": "spotify", "name": "Spotify", "title": "Teardrop", "icon": "spotify", "volume": 70, "muted": false, "playing": true, "output": "out",
             "streams": [{"id": "42", "title": "Teardrop", "volume": 70, "muted": false, "playing": true, "output": "out"}]},
            {"id": "firefox", "name": "Firefox", "title": "A video", "icon": "firefox", "volume": 100, "muted": true, "playing": false, "output": "out", "streams": []}
        ]
    })
}

/// What a render shows, one line per node instance: its id, type and its
/// text, title or name as evaluated.
fn outline(file: &ViewFile, payload: &Value, local: &Map<String, Value>) -> Vec<String> {
    let state = |module: &str| (module == "audio").then(|| json!({"muted": true}));
    let live = |_: &str| None;
    let env = Env {
        payload,
        local,
        vars: &[],
        state: &state,
        live: &live,
    };
    let mut lines = Vec::new();
    walk(&file.root, "0", &env, &mut lines);
    lines
}

fn walk(node: &Node, id: &str, env: &Env<'_>, lines: &mut Vec<String>) {
    for (id, vars) in instances(node, id, env) {
        let env = Env { vars: &vars, ..*env };
        let text = |bind: &Bind<String>| bind.value(&env).unwrap_or_default();
        let shown = match &node.kind {
            Kind::Text { text: t, .. } | Kind::RollingText { text: t, .. } => text(t),
            Kind::ListRow { title, subtitle, .. } => format!(
                "{} / {}",
                title.as_ref().map(text).unwrap_or_default(),
                subtitle.as_ref().map(text).unwrap_or_default()
            ),
            Kind::Symbol { name, .. } => text(name),
            Kind::IconButton { icon, .. } => text(icon),
            Kind::Segmented { options, .. } => options
                .iter()
                .map(|option| text(&option.label))
                .collect::<Vec<_>>()
                .join(", "),
            _ => String::new(),
        };
        let kind = kind_name(&node.kind);
        lines.push(format!("{id} {kind} {shown}").trim_end().to_owned());
        for (index, child) in node.children().into_iter().enumerate() {
            walk(child, &format!("{id}.{index}"), &env, lines);
        }
    }
}

fn kind_name(kind: &Kind) -> &'static str {
    match kind {
        Kind::Column(_) => "column",
        Kind::Row(_) => "row",
        Kind::Stack { .. } => "stack",
        Kind::Scroll { .. } => "scroll",
        Kind::Text { .. } => "text",
        Kind::RollingText { .. } => "rolling-text",
        Kind::Symbol { .. } => "symbol",
        Kind::Image { .. } => "image",
        Kind::Button { .. } => "button",
        Kind::IconButton { .. } => "icon-button",
        Kind::Slider { .. } => "slider",
        Kind::Switch { .. } => "switch",
        Kind::Segmented { .. } => "segmented",
        Kind::Tile { .. } => "tile",
        Kind::ListRow { .. } => "list-row",
        Kind::Progress { .. } => "progress",
        Kind::WavyProgress { .. } => "wavy-progress",
        Kind::WavyRing { .. } => "wavy-ring",
        Kind::Shape { .. } => "shape",
        Kind::Badge { .. } => "badge",
        Kind::TextField { .. } => "text-field",
        Kind::Spacer { .. } => "spacer",
        Kind::View { .. } => "view",
    }
}

#[test]
fn every_example_parses() {
    for (name, text) in [("hello", HELLO), ("bubble", BUBBLE), ("mixer", MIXER), ("every", EVERY)] {
        if let Err(error) = parse(text) {
            panic!("{name}.json: {error}");
        }
    }
}

#[test]
fn hello_and_bubble_show_the_python_plugins_payloads() {
    // examples/python/hello/hello.py: present("Hello", {"text": ..}) and
    // show_bubble("Bubble", {"said": n}).
    let hello = parse(HELLO).unwrap();
    assert_eq!(
        outline(&hello, &json!({"text": "Hi there"}), &hello.local),
        ["0 row", "0.0 text Hi there"]
    );
    let bubble = parse(BUBBLE).unwrap();
    assert_eq!(
        outline(&bubble, &json!({"said": 3}), &bubble.local),
        ["0 row", "0.0 rolling-text 3"]
    );
    assert_eq!(
        outline(&bubble, &Value::Null, &bubble.local),
        ["0 row", "0.0 rolling-text 0"]
    );
}

#[test]
fn the_mixer_expands_its_lists() {
    let file = parse(MIXER).unwrap();
    let lines = outline(&file, &mixer_payload(), &file.local);
    assert_eq!(
        lines,
        [
            "0 column",
            "0.0 row",
            "0.0.0 shape",
            "0.0.0.0 symbol headset",
            "0.0.1 column",
            "0.0.1.0 text Arctis Nova 7",
            "0.0.1.1 text 62%",
            "0.0.2 icon-button volume",
            "0.1 slider",
            "0.2 segmented Apps (2), Outputs",
            "0.3 column",
            "0.3.0[spotify] list-row Spotify / Teardrop \u{b7} 70%",
            "0.3.0[spotify].0 badge",
            "0.3.0[firefox] list-row Firefox / Muted",
            "0.3.0[firefox].0 badge",
        ]
    );

    // The other tab, as the segmented control's `set` leaves it.
    let mut local = file.local.clone();
    local.insert("tab".into(), json!("outputs"));
    let lines = outline(&file, &mixer_payload(), &local);
    assert!(lines.contains(&"0.4.0[out] list-row Arctis Nova 7 / In use".to_owned()), "{lines:#?}");
    assert!(lines.contains(&"0.4.0[speakers] list-row Speakers /".to_owned()), "{lines:#?}");
    assert!(!lines.iter().any(|line| line.starts_with("0.3")));
}

#[test]
fn an_empty_or_wrong_payload_still_renders() {
    let file = parse(MIXER).unwrap();
    let lines = outline(&file, &json!({"apps": 5, "connected": false}), &file.local);
    assert!(lines.contains(&"0.0.1.0 text No output".to_owned()), "{lines:#?}");
    assert!(lines.contains(&"0.0.1.1 text Not connected".to_owned()), "{lines:#?}");
    assert!(lines.contains(&"0.3.1 text Nothing is playing".to_owned()), "{lines:#?}");
}

#[test]
fn duplicate_keys_stay_unique() {
    let file: ViewFile = serde_json::from_value(json!({
        "root": {"type": "text", "for": "=payload", "key": "=item", "text": "=item"}
    }))
    .unwrap();
    let local = Map::new();
    let lines = outline(&file, &json!(["a", "b", "a"]), &local);
    assert_eq!(lines, ["0[a] text a", "0[b] text b", "0[a#2] text a"]);
}

#[test]
fn every_node_type_is_in_the_gallery() {
    let file = parse(EVERY).unwrap();
    let mut seen = std::collections::BTreeSet::new();
    file.root.walk(&mut |node| {
        seen.insert(kind_name(&node.kind));
    });
    // Image needs a file on disk; everything else is shown.
    let missing: Vec<&str> = [
        "column", "row", "stack", "scroll", "text", "rolling-text", "symbol", "button",
        "icon-button", "slider", "switch", "tile", "list-row", "progress", "wavy-progress",
        "wavy-ring", "shape", "badge", "text-field", "spacer", "view",
    ]
    .into_iter()
    .filter(|kind| !seen.contains(kind))
    .collect();
    assert!(missing.is_empty(), "every.json lacks {missing:?}");
}

#[test]
fn watched_modules_are_found() {
    let file: ViewFile = serde_json::from_value(json!({
        "hidden": "=!state('battery').present",
        "root": {
            "type": "column",
            "children": [
                {"type": "text", "text": "=state('media').title ?? ''"},
                {"type": "progress", "value": "=live('audio').level"},
                {"type": "list-row", "trailing": {"type": "symbol", "name": "=state('network').icon"}}
            ]
        }
    }))
    .unwrap();
    let (states, lives) = modules(&file);
    assert_eq!(states, ["media", "network", "battery"]);
    assert_eq!(lives, ["audio"]);
}

#[test]
fn errors_name_the_path_down_the_tree() {
    let error = parse(r#"{"root": {"type": "column", "children": [{"type": "row", "children": [{"type": "text", "text": "=payload.("}]}]}}"#)
        .unwrap_err();
    assert!(error.starts_with("column: row: text: "), "{error}");
    assert!(error.contains("payload.("), "{error}");
    assert!(parse(r#"{"root": {"type": "text", "text": "x"}, "extra": 1}"#).is_err());
    assert!(parse("not json").is_err());
}

#[test]
fn the_schema_lists_every_node_type() {
    let schema = schema().to_string();
    for kind in ["\"column\"", "\"list-row\"", "\"wavy-ring\"", "\"text-field\"", "\"view\""] {
        assert!(schema.contains(kind), "schema lacks {kind}");
    }
    assert!(schema.contains("on-click"));
    assert!(schema.contains("\"accent\""));
}

#[test]
fn files_live_under_the_module() {
    let dir = std::path::Path::new("/shell");
    assert_eq!(
        path(dir, "hello", "Bubble"),
        std::path::Path::new("/shell/modules/hello/Bubble.json")
    );
}

#[test]
fn files_reload_when_they_change() {
    let dir = std::env::temp_dir().join(format!("mochi-declarative-{}", std::process::id()));
    let file = path(&dir, "hello", "Hello");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let cache = std::cell::RefCell::new(super::Cache::default());
    assert!(super::load(&cache, &file).unwrap().is_none());
    std::fs::write(&file, HELLO).unwrap();
    let first = super::load(&cache, &file).unwrap().unwrap();
    let again = super::load(&cache, &file).unwrap().unwrap();
    assert!(std::rc::Rc::ptr_eq(&first, &again), "unchanged files are cached");
    std::fs::write(&file, "{\"root\": {\"type\": \"spacer\"}}").unwrap();
    let modified = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
    std::fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(modified)
        .unwrap();
    let changed = super::load(&cache, &file).unwrap().unwrap();
    assert!(matches!(changed.root.kind, Kind::Spacer { .. }));
    std::fs::write(&file, "{").unwrap();
    std::fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(modified + std::time::Duration::from_secs(5))
        .unwrap();
    assert!(super::load(&cache, &file).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}
