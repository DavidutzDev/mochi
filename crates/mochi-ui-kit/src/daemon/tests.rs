//! The daemon client against lines a real mochid sent: `fixtures/session.jsonl`
//! is a UI connection to mochid 0.4.8 on headless Sway with two outputs,
//! through hello, `mochi ipc tour start all`, two `tour next`, the launcher,
//! and `mochi profile 2`. States over 3 KB and all but 12 contributions are
//! trimmed, and paths are replaced.

use std::os::unix::net::UnixStream;

use mochi_protocol::{Anchor, AreaArrangement, Mode};
use serde_json::json;

use super::*;

const SESSION: &str = include_str!("fixtures/session.jsonl");

fn replay(lines: &str) -> (DaemonState, Vec<Change>) {
    let mut state = DaemonState::default();
    let mut changes = Vec::new();
    for line in lines.lines() {
        match parse_line(line) {
            Incoming::Message(message) => changes.push(state.apply(*message)),
            other => panic!("{other:?} from {line}"),
        }
    }
    (state, changes)
}

fn message(line: &str) -> DaemonMessage {
    match parse_line(line) {
        Incoming::Message(message) => *message,
        other => panic!("{other:?}"),
    }
}

fn activity(id: u64, module: &str, view: &str) -> Activity {
    Activity {
        id: ActivityId(id),
        module: module.into(),
        view: view.into(),
        payload: json!({}),
        expanded: false,
        expandable: false,
        key: None,
        modal: false,
        overlay: None,
        output: None,
        outside: false,
        over_fullscreen: false,
    }
}

fn present(state: &mut DaemonState, output: Option<&str>, shown: Option<Activity>) -> Change {
    state.apply(DaemonMessage::Present {
        activity: shown,
        resting: None,
        output: output.map(str::to_owned),
    })
}

#[test]
fn every_recorded_line_parses() {
    let (_, changes) = replay(SESSION);
    assert_eq!(changes.len(), SESSION.lines().count());
}

#[test]
fn a_recorded_session_leaves_what_the_daemon_said() {
    let (state, changes) = replay(SESSION);
    assert!(state.ready);
    assert_eq!(state.version.as_deref(), Some("0.4.8"));
    assert_eq!(state.modules.len(), 30);
    assert_eq!(state.modules[0], "idle");
    assert_eq!(state.contributions.len(), 12);
    assert_eq!(state.states.len(), 21);
    assert_eq!(state.state("osd"), Some(&json!({"keyboard_layout": null})));
    assert!(state.state("nope").is_none());

    // The tour's last step on both outputs, nothing for every output.
    for output in ["HEADLESS-1", "HEADLESS-2"] {
        let shown = state.activity_for(output).expect("an activity");
        assert_eq!(
            (shown.module.as_str(), shown.view.as_str()),
            ("tour", "StageAlt")
        );
        assert!(shown.modal);
    }
    assert!(state.activity_for("").is_none());
    assert_eq!(state.activities.len(), 2);

    assert!(state.bubbles.bubbles.is_empty());
    assert_eq!(state.bubbles.tooltip_ms, 600);
    assert!(state.covered_outputs.is_empty());
    assert!(!state.profiling);
    assert!(state.theme.is_some());

    assert_eq!(changes[0], Change::Session);
    assert_eq!(changes[3], Change::Theme);
    assert_eq!(changes[4], Change::State("audio".into()));
    assert_eq!(changes[25], Change::Activity("HEADLESS-1".into()));
    assert!(changes.contains(&Change::Bubbles));
}

#[test]
fn the_tour_changes_the_theme_and_it_follows() {
    let mut state = DaemonState::default();
    let mut anchors = Vec::new();
    let mut modes = Vec::new();
    for line in SESSION.lines() {
        if state.apply(message(line)) == Change::Theme {
            let theme = state.theme.as_ref().expect("a theme");
            anchors.push(theme.layout.anchor);
            modes.push(theme.layout.mode);
        }
    }
    assert_eq!(anchors.len(), 10);
    assert!(anchors.contains(&Anchor::Top) && anchors.contains(&Anchor::Bottom));
    assert!(modes.contains(&Mode::Island) && modes.contains(&Mode::Notch));
}

#[test]
fn a_disconnect_forgets_only_what_mochid_says_again() {
    let (mut state, _) = replay(SESSION);
    state.apply(DaemonMessage::Covered {
        outputs: vec!["HEADLESS-1".into()],
        desktops: vec!["HEADLESS-2".into()],
    });
    state.apply(DaemonMessage::Profiling { on: true });
    assert_eq!(state.disconnected(), Change::Session);
    assert!(!state.ready);
    assert!(state.covered_outputs.is_empty() && state.covered_desktops.is_empty());
    assert!(!state.profiling);
    assert_eq!(state.modules.len(), 30);
    assert_eq!(state.states.len(), 21);
    assert!(state.activity_for("HEADLESS-1").is_some());
    assert!(state.theme.is_some());
}

#[test]
fn an_output_without_an_activity_shows_every_output_s() {
    let mut state = DaemonState::default();
    assert_eq!(
        present(&mut state, None, Some(activity(1, "idle", "Pill"))),
        Change::Activity(String::new())
    );
    assert_eq!(
        state.activity_for("DP-1").map(|a| a.id),
        Some(ActivityId(1))
    );

    present(&mut state, Some("DP-1"), Some(activity(2, "osd", "Osd")));
    assert_eq!(
        state.activity_for("DP-1").map(|a| a.id),
        Some(ActivityId(2))
    );
    assert_eq!(
        state.activity_for("DP-2").map(|a| a.id),
        Some(ActivityId(1))
    );

    // `activities[output] ?? activities[""]`: null falls back too.
    present(&mut state, Some("DP-1"), None);
    assert_eq!(
        state.activity_for("DP-1").map(|a| a.id),
        Some(ActivityId(1))
    );
    present(&mut state, None, None);
    assert!(state.activity_for("DP-1").is_none());
    assert_eq!(state.activities.len(), 2);
}

#[test]
fn unknown_and_broken_lines_are_told_apart() {
    assert_eq!(
        parse_line(r#"{"type":"teleport","to":"mars"}"#),
        Incoming::Unknown("teleport".into())
    );
    assert!(matches!(parse_line("{nope"), Incoming::Malformed { .. }));
    assert!(matches!(
        parse_line(r#"{"api":1}"#),
        Incoming::Malformed { .. }
    ));
    // A known type with the wrong fields is broken, not unknown.
    assert!(matches!(
        parse_line(r#"{"type":"state","module":3}"#),
        Incoming::Malformed { .. }
    ));
    assert_eq!(
        parse_line("{\"type\":\"reload_views\"}\r\n"),
        Incoming::Message(Box::new(DaemonMessage::ReloadViews))
    );
}

#[test]
fn every_ui_message_changes_what_it_should() {
    let mut state = DaemonState::default();
    assert_eq!(
        state.apply(message(
            r#"{"type":"live","module":"audio","value":{"output":0.5}}"#
        )),
        Change::Live {
            module: "audio".into(),
            value: json!({"output": 0.5})
        }
    );
    assert_eq!(state.apply(DaemonMessage::ReloadViews), Change::ReloadViews);
    assert_eq!(state.apply(DaemonMessage::Ok), Change::None);
    assert_eq!(
        state.apply(message(r#"{"type":"output","output":"done"}"#)),
        Change::None
    );
    assert_eq!(
        state.apply(message(
            r#"{"type":"error","code":"unknown_action","message":"osd has no action nope"}"#
        )),
        Change::None
    );
    assert_eq!(
        state.apply(message(r#"{"type":"covered","outputs":["DP-1"]}"#)),
        Change::Session
    );
    assert_eq!(state.covered_outputs, ["DP-1"]);
    assert!(state.covered_desktops.is_empty());
    assert_eq!(
        state.apply(message(r#"{"type":"state","module":"media","state":null}"#)),
        Change::State("media".into())
    );
    assert!(state.state("media").is_none());
}

#[test]
fn bubbles_keep_arrangements_by_area() {
    let mut state = DaemonState::default();
    state.apply(DaemonMessage::Bubbles {
        bubbles: Vec::new(),
        overflow: vec![Overflow {
            area: Area::Right,
            hidden: 2,
        }],
        stack: Some(Stacking { news_ms: 4000 }),
        arrangements: vec![
            AreaArrangement {
                area: Area::Left,
                arrangement: Arrangement::Merged,
            },
            AreaArrangement {
                area: Area::CenterRight,
                arrangement: Arrangement::Island,
            },
        ],
        tooltip_ms: None,
    });
    let bubbles = &state.bubbles;
    assert_eq!(
        bubbles.arrangements.get(&Area::Left),
        Some(&Arrangement::Merged)
    );
    assert_eq!(
        bubbles.arrangements.get(&Area::CenterRight),
        Some(&Arrangement::Island)
    );
    assert!(!bubbles.arrangements.contains_key(&Area::Right));
    assert_eq!(bubbles.overflow[0].hidden, 2);
    assert_eq!(bubbles.stack, Some(Stacking { news_ms: 4000 }));
    assert_eq!(bubbles.tooltip_ms, 0);
}

#[test]
fn offered_contributions_come_in_order() {
    let (state, _) = replay(SESSION);
    let steps = state.offered("tour", "step");
    assert!(!steps.is_empty());
    assert!(steps.windows(2).all(|pair| pair[0].order <= pair[1].order));
    assert!(
        steps
            .iter()
            .all(|entry| entry.target == "tour" && entry.kind == "step")
    );
    assert!(state.offered("tour", "nothing").is_empty());
}

#[test]
fn shows_follows_the_window_and_what_covers_it() {
    let state = DaemonState {
        covered_outputs: vec!["DP-1".into()],
        covered_desktops: vec!["DP-2".into()],
        ..DaemonState::default()
    };

    let island = WindowInfo::new("DP-1");
    assert!(!state.shows(&island));
    island.set_over_fullscreen(true);
    assert!(state.shows(&island));
    island.set_visible(false);
    assert!(!state.shows(&island));

    let desktop = WindowInfo::new("DP-2");
    assert!(state.shows(&desktop));
    desktop.set_under_windows(true);
    assert!(!state.shows(&desktop));
    // Clones share the flags.
    let copy = desktop.clone();
    desktop.set_under_windows(false);
    assert!(state.shows(&copy));
}

#[test]
fn events_go_to_the_focused_then_the_pointed_then_any_island() {
    let mut state = DaemonState::default();
    assert!(state.event_message(EventKind::Click).is_none());
    present(&mut state, Some("DP-2"), None);
    present(&mut state, Some("DP-1"), Some(activity(1, "idle", "Pill")));
    present(&mut state, Some("DP-3"), Some(activity(3, "osd", "Osd")));

    let target = |state: &DaemonState| match state.event_message(EventKind::Dismiss) {
        Some(ClientMessage::Event {
            activity, output, ..
        }) => Some((activity.0, output)),
        _ => None,
    };
    // The first output with an activity, in the order they got one.
    assert_eq!(target(&state), Some((1, Some("DP-1".into()))));
    state.pointed_output = Some("DP-3".into());
    assert_eq!(target(&state), Some((3, Some("DP-3".into()))));
    state.focused_output = Some("DP-1".into());
    assert_eq!(target(&state), Some((1, Some("DP-1".into()))));
    // A focused island showing nothing sends nothing, as in QML.
    state.focused_output = Some("DP-2".into());
    assert_eq!(target(&state), None);
}

/// The lines views send keep `Daemon.qml`'s shape.
#[test]
fn ui_messages_keep_their_wire_format() {
    let line = |message: &ClientMessage| {
        let bytes = mochi_protocol::encode(message).expect("encodes");
        serde_json::from_slice::<Value>(&bytes).expect("json")
    };
    let shown = activity(7, "osd", "Osd");
    assert_eq!(
        line(&event_message(Some(&shown), EventKind::HoverEnter, "").expect("an event")),
        json!({"type": "event", "activity": 7, "kind": "hover_enter"})
    );
    assert_eq!(
        line(&event_message(Some(&shown), EventKind::Click, "DP-1").expect("an event")),
        json!({"type": "event", "activity": 7, "kind": "click", "output": "DP-1"})
    );
    assert!(event_message(None, EventKind::Click, "DP-1").is_none());
    assert_eq!(
        line(&ClientMessage::Command {
            module: "media".into(),
            action: "toggle".into(),
            args: vec!["now".into()],
        }),
        json!({"type": "command", "module": "media", "action": "toggle", "args": ["now"]})
    );
    assert_eq!(
        line(&ClientMessage::BubbleClick {
            bubble: BubbleId(4)
        }),
        json!({"type": "bubble_click", "bubble": 4})
    );
    assert_eq!(
        line(&ClientMessage::OverflowClick {
            area: Area::CenterLeft
        }),
        json!({"type": "overflow_click", "area": "center-left"})
    );
    let click = Click {
        output: "DP-1".into(),
        x: 10.,
        y: 20.,
        width: 1920.,
        height: 1080.,
        button: 0,
        scroll: Some(Scroll { x: 0., y: -120. }),
    };
    assert_eq!(
        line(&ClientMessage::PassOn { click }),
        json!({"type": "pass_on", "click": {"output": "DP-1", "x": 10.0, "y": 20.0,
               "width": 1920.0, "height": 1080.0, "button": 0, "scroll": {"x": 0.0, "y": -120.0}}})
    );
}

#[test]
fn the_link_says_hello_reads_lines_and_reports_the_drop() {
    let (ours, mut theirs) = UnixStream::pair().expect("a socket pair");
    let link = Link::default();
    let (sender, receiver) = async_channel::unbounded();

    let fixture: Vec<&str> = SESSION.lines().take(5).collect();
    for line in &fixture {
        writeln!(theirs, "{line}").expect("written");
    }
    writeln!(theirs, r#"{{"type":"teleport"}}"#).expect("written");
    theirs
        .shutdown(std::net::Shutdown::Write)
        .expect("shut down");

    assert!(serve(ours, &link, &sender));
    let mut hello = String::new();
    BufReader::new(&theirs)
        .read_line(&mut hello)
        .expect("hello");
    assert_eq!(hello, "{\"type\":\"hello\",\"api\":1,\"role\":\"ui\"}\n");

    let events: Vec<LinkEvent> = std::iter::from_fn(|| receiver.try_recv().ok()).collect();
    assert!(matches!(events.first(), Some(LinkEvent::Connected)));
    assert!(matches!(events.last(), Some(LinkEvent::Disconnected)));
    let lines: Vec<&Incoming> = events
        .iter()
        .filter_map(|event| match event {
            LinkEvent::Line(line, _) => Some(line),
            _ => None,
        })
        .collect();
    assert_eq!(lines.len(), fixture.len() + 1);
    assert!(
        matches!(lines[0], Incoming::Message(message) if matches!(**message, DaemonMessage::Hello { .. }))
    );
    assert_eq!(lines[5], &Incoming::Unknown("teleport".into()));
    // Disconnected: what views send now is dropped, not queued.
    assert!(link.writer.lock().expect("lock").is_none());
}

#[test]
fn the_link_traces_what_it_sends() {
    let (ours, theirs) = UnixStream::pair().expect("a socket pair");
    let dir = std::env::temp_dir().join(format!("mochi-ui-kit-trace-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a directory");
    let trace = dir.join("trace.jsonl");
    let link = Link::default();
    *link.trace.lock().expect("lock") = Some(File::create(&trace).expect("a file"));

    link.send(&ClientMessage::Status);
    *link.writer.lock().expect("lock") = Some(ours);
    link.send(&ClientMessage::BubbleClick {
        bubble: BubbleId(2),
    });

    let mut line = String::new();
    BufReader::new(&theirs)
        .read_line(&mut line)
        .expect("a line");
    assert_eq!(line, "{\"type\":\"bubble_click\",\"bubble\":2}\n");
    let traced = std::fs::read_to_string(&trace).expect("the trace");
    assert_eq!(traced, line);
    let _ = std::fs::remove_dir_all(&dir);
}

/// `reload_views` drops the connection so the reader connects again at once.
#[test]
fn a_restart_ends_the_connection_and_asks_for_a_quick_reconnect() {
    let (ours, theirs) = UnixStream::pair().expect("a socket pair");
    let link = Arc::new(Link::default());
    let (sender, receiver) = async_channel::unbounded();
    let reader = std::thread::spawn({
        let link = link.clone();
        move || serve(ours, &link, &sender)
    });
    let mut hello = String::new();
    BufReader::new(&theirs)
        .read_line(&mut hello)
        .expect("hello");
    link.restart();
    assert!(reader.join().expect("the reader"));
    assert!(link.restart.load(Ordering::SeqCst));
    let events: Vec<LinkEvent> = std::iter::from_fn(|| receiver.try_recv().ok()).collect();
    assert!(matches!(
        events.as_slice(),
        [LinkEvent::Connected, LinkEvent::Disconnected]
    ));
}

#[test]
fn mochi_locks_hello_without_a_version_is_a_hello() {
    assert_eq!(
        parse_line(r#"{"type":"hello","api":1}"#),
        Incoming::Message(Box::new(DaemonMessage::Hello {
            api: 1,
            version: String::new(),
        }))
    );
    assert!(matches!(
        parse_line(r#"{"type":"hello","api":"one"}"#),
        Incoming::Malformed { .. }
    ));
}
