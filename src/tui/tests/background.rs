//! The background box (RFC 0056).

#![allow(clippy::wildcard_imports)]

use super::*;
use crate::protocol::BackgroundInfo;
use crate::tools::jobs::{End, JobDetails, JobInfo};

const NOW: u64 = CREATED * 1000;

fn job(id: &str, command: &str, ago_s: u64, end: Option<End>) -> JobInfo {
    JobInfo {
        id: id.into(),
        command: command.into(),
        started: NOW - ago_s * 1000,
        end,
        ended: end.map(|_| NOW - ago_s * 1000 + 30_000),
        bytes: 300,
    }
}

/// As the server lists them: in the order they were started.
fn jobs() -> Vec<JobInfo> {
    vec![
        job("bg1", "cargo build", 3_600, Some(End::Exit(0))),
        job("bg2", "npm run dev", 125, None),
        job("bg3", "cargo test", 100, Some(End::Signal(15))),
        job("bg4", "cargo watch", 40, None),
    ]
}

fn details_of(id: &str) -> JobDetails {
    JobDetails {
        info: jobs().into_iter().find(|j| j.id == id).unwrap(),
        cwd: "~/ws/project".into(),
        pid: Some(4711),
        read: 120,
        output: "> vite dev\nLocal:\thttp://localhost:5173/".into(),
        cut: false,
    }
}

fn asks(id: Option<&str>) -> Request {
    Request::Background {
        session: "project".into(),
        id: id.map(str::to_owned),
        full: false,
    }
}

fn answer(id: Option<&str>, commands: Vec<JobInfo>) -> Input {
    Input::Response {
        request: asks(id),
        result: Ok(Payload::Background(Box::new(BackgroundInfo {
            details: id.map(details_of),
            commands,
            now: NOW,
        }))),
    }
}

/// The box with [`jobs`], `bg2` selected.
fn open_box() -> App {
    let mut app = app();
    command(&mut app, "/background");
    app.update(answer(None, jobs()));
    app.update(answer(Some("bg2"), jobs()));
    app
}

fn selected(app: &App) -> Option<String> {
    app.background_box.as_ref()?.selected.clone()
}

#[test]
fn it_asks_and_shows_the_selected_command() {
    let mut app = app();
    let effects = command(&mut app, "/background");
    assert_eq!(requests(&effects), [asks(None)]);
    assert!(screen(&mut app, 100, 30).contains("asking the server"));
    // The first running command is selected, and asked about.
    let effects = app.update(answer(None, jobs()));
    assert_eq!(requests(&effects), [asks(Some("bg2"))]);
    let effects = app.update(answer(Some("bg2"), jobs()));
    assert!(requests(&effects).is_empty());
    insta::assert_snapshot!(screen(&mut app, 100, 30));
    // The selection stops at the ends.
    assert!(requests(&app.update(key(KeyCode::Up))).is_empty());
    let effects = app.update(key(KeyCode::Down));
    assert_eq!(requests(&effects), [asks(Some("bg4"))]);
    // A late answer about another command does not show as this one's.
    app.update(answer(Some("bg2"), jobs()));
    assert!(!screen(&mut app, 100, 30).contains("vite"));
    // Ended ones after the running ones, the newest first.
    app.update(key(KeyCode::Down));
    assert_eq!(selected(&app).as_deref(), Some("bg3"));
    app.update(answer(Some("bg3"), jobs()));
    let text = screen(&mut app, 100, 30);
    assert!(
        text.contains("killed by signal 15 ─ ended") && text.contains("after 30s"),
        "{text}"
    );
}

#[test]
fn it_fits_a_small_screen() {
    let mut app = open_box();
    let text = screen(&mut app, 40, 20);
    assert!(text.contains("▶ bg2"), "{text}");
    assert!(text.contains("Esc close"), "{text}");
    assert!(text.contains("localhost"), "{text}");
    // The list follows the selection.
    app.update(key(KeyCode::End));
    assert_eq!(selected(&app).as_deref(), Some("bg1"));
    assert!(screen(&mut app, 40, 14).contains("▶ bg1"));
    screen(&mut app, 40, 10);
}

#[test]
fn the_selection_stays_on_its_command() {
    let mut app = open_box();
    app.update(key(KeyCode::Down));
    app.update(answer(Some("bg4"), jobs()));
    // `bg2` ends: `bg4` moves up and stays selected.
    let mut later = jobs();
    later[1].end = Some(End::Exit(1));
    app.update(answer(Some("bg4"), later));
    assert_eq!(selected(&app).as_deref(), Some("bg4"));
    // It is gone: the first one.
    let effects = app.update(answer(None, jobs().into_iter().take(2).collect()));
    assert_eq!(selected(&app).as_deref(), Some("bg2"));
    assert_eq!(requests(&effects), [asks(Some("bg2"))]);
}

#[test]
fn it_asks_again_while_a_command_runs_or_after_an_event() {
    let mut app = open_box();
    assert!(requests(&app.update(Input::Tick)).contains(&asks(Some("bg2"))));
    // Not twice at a time.
    assert!(!requests(&app.update(Input::Tick)).contains(&asks(Some("bg2"))));
    let ended: Vec<JobInfo> = jobs().into_iter().filter(|j| j.end.is_some()).collect();
    app.update(answer(Some("bg3"), ended.clone()));
    app.update(answer(Some("bg3"), ended));
    assert!(!requests(&app.update(Input::Tick)).contains(&asks(Some("bg3"))));
    app.update(live(SessionEvent::Notice { text: "x".into() }));
    assert!(requests(&app.update(Input::Tick)).contains(&asks(Some("bg3"))));
}

#[test]
fn without_commands_and_with_errors() {
    let mut app = app();
    command(&mut app, "/background");
    app.update(answer(None, Vec::new()));
    assert!(screen(&mut app, 100, 24).contains("No background commands."));
    app.update(key(KeyCode::Down));
    app.update(key(KeyCode::Esc));
    assert!(app.background_box.is_none());
    // A first answer that fails closes the box.
    command(&mut app, "/background");
    app.update(Input::Response {
        request: asks(None),
        result: Err("gone".into()),
    });
    assert!(app.background_box.is_none());
    // A later one is said.
    let mut app = open_box();
    app.update(Input::Response {
        request: asks(Some("bg2")),
        result: Err("gone".into()),
    });
    assert!(screen(&mut app, 100, 30).contains("gone"));
    // The connection is lost and comes back: it goes on asking.
    app.update(Input::Tick);
    app.update(Input::Response {
        request: asks(Some("bg2")),
        result: Err(LOST.into()),
    });
    assert!(requests(&app.update(Input::Tick)).contains(&asks(Some("bg2"))));
}

#[test]
fn a_question_a_switch_and_the_end_close_it() {
    let mut app = open_box();
    app.update(live(SessionEvent::ToolCall(call(
        "c1",
        "edit_file",
        CallState::Waiting,
    ))));
    app.update(live(SessionEvent::Question(Box::new(permission()))));
    assert!(app.background_box.is_none());

    let mut app = open_box();
    app.update(attached_to(2, "docs", Vec::new()));
    assert!(app.background_box.is_none());

    let mut app = open_box();
    app.update(live(SessionEvent::Ended {
        reason: "killed".into(),
    }));
    assert!(app.background_box.is_none());
}
