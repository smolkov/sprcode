//! `/undo` (RFC 0045).

#![allow(clippy::wildcard_imports)]

use super::*;
use crate::protocol::{UndoByCommand, UndoFailure, UndoPlan};

fn user(text: &str) -> SessionEvent {
    SessionEvent::UserMessage {
        text: text.into(),
        images: Vec::new(),
        origin: Default::default(),
    }
}

fn undone(turns: u64, text: &str) -> SessionEvent {
    SessionEvent::Undone {
        turns,
        first: 2,
        text: text.into(),
        images: Vec::new(),
        context_tokens: 42,
    }
}

fn log() -> Vec<SessionEvent> {
    vec![
        user("first"),
        SessionEvent::TextDone {
            text: "answer one".into(),
        },
        user("second"),
        SessionEvent::ToolCall(done(call("c1", "edit_file", CallState::Done), "ok")),
        SessionEvent::TextDone {
            text: "answer two".into(),
        },
    ]
}

fn small() -> UndoPlan {
    UndoPlan {
        id: "u2-1".into(),
        turns: 1,
        message: "Split the parser\ninto modules".into(),
        put_back: vec!["src/parse.rs".into(), "src/lib.rs".into()],
        delete: vec!["src/parse/mod.rs".into()],
        ..UndoPlan::default()
    }
}

fn full() -> UndoPlan {
    UndoPlan {
        turns: 2,
        move_back: vec!["b.rs → a.rs".into()],
        changed_later: vec!["src/lib.rs".into()],
        lost: vec![UndoFailure {
            path: "data.bin".into(),
            why: "412.0 MB".into(),
        }],
        by_commands: vec![
            UndoByCommand {
                command: "cargo fmt".into(),
                put_back: vec!["src/main.rs".into(), "src/cli.rs".into()],
                delete: Vec::new(),
            },
            UndoByCommand {
                command: "./gen.sh\n--all --with-a-very-long-option=that-goes-on-and-on".into(),
                put_back: vec!["src/table.rs".into()],
                delete: vec!["src/new\u{202e}.rs".into()],
            },
        ],
        commands: vec!["cargo test".into(), "git commit -m \"x\u{202e}y\"".into()],
        stopped: vec!["npm run dev".into()],
        ..small()
    }
}

fn planned(plan: UndoPlan) -> Input {
    Input::Response {
        request: Request::UndoPlan {
            session: "project".into(),
            turns: 1,
        },
        result: Ok(Payload::UndoPlan(Box::new(plan))),
    }
}

fn applied(result: Result<Payload, String>) -> Input {
    Input::Response {
        request: Request::UndoApply {
            session: "project".into(),
            plan: "u2-1".into(),
        },
        result,
    }
}

fn message(text: &str) -> Payload {
    Payload::Undone {
        text: text.into(),
        images: Vec::new(),
        failed: Vec::new(),
    }
}

#[test]
fn the_command_asks_for_a_plan() {
    let mut app = app();
    for (text, turns) in [("/undo", 1), ("/undo 3", 3)] {
        assert_eq!(
            requests(&command(&mut app, text)),
            [Request::UndoPlan {
                session: "project".into(),
                turns
            }]
        );
    }
    assert!(requests(&command(&mut app, "/undo x")).is_empty());
    assert_eq!(notices(&app), ["usage: /undo [N]"]);
}

#[test]
fn the_box_shows_the_plan() {
    let mut app = app_with(log());
    app.update(planned(small()));
    insta::assert_snapshot!("undo_small", screen(&mut app, 80, 20));
    app.update(planned(full()));
    let text = screen(&mut app, 80, 24);
    // A hidden character in a command is shown.
    assert!(text.contains("⟨U+202E⟩"), "{text}");
    insta::assert_snapshot!("undo_full", text);
    // Every path of a long list can be read.
    let mut app = app_with(log());
    app.update(planned(UndoPlan {
        by_commands: vec![UndoByCommand {
            command: "cargo fmt".into(),
            put_back: (0..200).map(|n| format!("src/f{n}.rs")).collect(),
            delete: Vec::new(),
        }],
        ..small()
    }));
    assert!(!screen(&mut app, 80, 24).contains("src/f199.rs"));
    for _ in 0..100 {
        app.update(key(KeyCode::Down));
    }
    assert!(screen(&mut app, 80, 24).contains("src/f199.rs"));
    app.update(planned(full()));
    // Small screens: it scrolls.
    let text = screen(&mut app, 40, 12);
    assert!(text.contains("[Enter] undo"), "{text}");
    for _ in 0..20 {
        app.update(key(KeyCode::Down));
    }
    assert!(screen(&mut app, 40, 12).contains("npm run dev"));
    app.update(planned(UndoPlan {
        stale: true,
        put_back: Vec::new(),
        delete: Vec::new(),
        ..small()
    }));
    assert!(screen(&mut app, 80, 20).contains("Something changed since"));
}

#[test]
fn enter_applies_once_and_esc_does_not() {
    let mut app = app_with(log());
    app.update(planned(small()));
    assert!(requests(&app.update(key(KeyCode::Esc))).is_empty());
    assert!(app.undo_box.is_none());
    app.update(planned(small()));
    let sent = requests(&app.update(key(KeyCode::Enter)));
    assert!(matches!(&sent[..], [Request::UndoApply { plan, .. }] if plan == "u2-1"));
    assert!(requests(&app.update(key(KeyCode::Enter))).is_empty());
    // Something changed: the new plan, and nothing is undone yet.
    app.update(applied(Ok(Payload::UndoPlan(Box::new(UndoPlan {
        stale: true,
        ..small()
    })))));
    assert_eq!(requests(&app.update(key(KeyCode::Enter))).len(), 1);
    app.update(live(undone(1, "second")));
    app.update(applied(Ok(message("second"))));
    assert!(app.undo_box.is_none());
    assert_eq!(app.editor.text(), "second");
    assert_eq!(app.context_tokens, 42);
    let text = screen(&mut app, 80, 20);
    assert!(text.contains("answer one") && !text.contains("answer two"));
    assert_eq!(notices(&app), ["undone: the last turn"]);
}

#[test]
fn a_message_in_the_input_stays() {
    let mut app = app_with(log());
    typed(&mut app, "mine");
    app.update(live(undone(1, "second")));
    app.update(applied(Ok(message("second"))));
    assert_eq!(app.editor.text(), "mine");
    assert!(notices(&app).iter().any(|n| n.contains("message history")));
    app.update(key(KeyCode::Up));
    assert_eq!(app.editor.text(), "second");
}

#[test]
fn a_new_attach_shows_the_same() {
    let mut events = log();
    events.push(undone(1, "second"));
    events.push(user("third"));
    let mut app = app_with(events.clone());
    let kinds: Vec<Kind> = kinds(&app);
    assert!(!kinds.contains(&Kind::User("second".into())));
    assert!(kinds.contains(&Kind::User("first".into())));
    assert!(kinds.contains(&Kind::User("third".into())));
    // Two back from there: the first and the third.
    app.update(live(undone(2, "first")));
    assert_eq!(notices(&app), ["undone: the last 2 turns"]);
}

#[test]
fn an_error_closes_the_box() {
    let mut app = app();
    app.update(planned(small()));
    app.update(applied(Err("a turn is running; cancel it first".into())));
    assert!(app.undo_box.is_none());
    assert!(screen(&mut app, 80, 20).contains("a turn is running"));
}
