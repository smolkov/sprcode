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
    assert!(text.contains("Enter full output"), "{text}");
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

/// `app` after a `list` that counts `n` running commands.
fn counting(mut app: App, n: usize) -> App {
    app.update(Input::Response {
        request: Request::List { label: None },
        result: Ok(Payload::Sessions {
            sessions: vec![SessionInfo {
                background_running: n,
                ..info()
            }],
        }),
    });
    app
}

/// Clicks on the first cell of the status row's part.
fn click_count(app: &mut App) -> Vec<Effect> {
    screen(app, 80, 24);
    let area = app.background_area.unwrap();
    app.update(mouse(
        MouseEventKind::Down(MouseButton::Left),
        area.x,
        area.y,
    ))
}

#[test]
fn the_status_row_counts_them() {
    let mut app = counting(app(), 2);
    let text = screen(&mut app, 80, 24);
    assert!(
        text.contains("  idle · ▶ 2 background · /help · Ctrl-D detach"),
        "{text}"
    );
    let area = app.background_area.unwrap();
    assert_eq!((area.x, area.y, area.width), (9, 22, 14));
    // None running: nothing.
    let mut app = counting(app, 0);
    assert!(!screen(&mut app, 80, 24).contains("background"));
    assert_eq!(app.background_area, None);
    // In ASCII, and cut by the width.
    let mut ascii = counting(
        App::new(
            settings(false, false),
            attachment(Vec::new()),
            Instant::now(),
        ),
        1,
    );
    assert!(screen(&mut ascii, 80, 24).contains("idle - > 1 background - /help"));
    working(&mut ascii);
    screen(&mut ascii, 40, 24);
    if let Some(area) = ascii.background_area {
        assert!(area.x + area.width <= 40);
    }
    // A screen too small to draw has nothing to click.
    screen(&mut ascii, 30, 8);
    assert_eq!(ascii.background_area, None);
}

#[test]
fn a_click_on_the_count_opens_the_box() {
    let mut app = counting(app(), 2);
    let effects = click_count(&mut app);
    assert_eq!(requests(&effects), [asks(None)]);
    // With the box open, a click does not start again.
    app.update(answer(None, jobs()));
    assert!(click_count(&mut app).is_empty());
    assert!(app.background_box.as_ref().unwrap().commands.is_some());
    app.update(key(KeyCode::Esc));
    // Beside it, nothing opens.
    screen(&mut app, 80, 24);
    let area = app.background_area.unwrap();
    for (x, y) in [
        (area.x - 1, area.y),
        (area.x + area.width, area.y),
        (area.x, area.y + 1),
    ] {
        app.update(mouse(MouseEventKind::Down(MouseButton::Left), x, y));
        assert!(app.background_box.is_none());
    }
    app.update(mouse(
        MouseEventKind::Down(MouseButton::Right),
        area.x,
        area.y,
    ));
    assert!(app.background_box.is_none());
}

#[test]
fn a_click_does_nothing_over_a_question_or_a_box() {
    let mut app = counting(asked(), 1);
    click_count(&mut app);
    assert!(app.background_box.is_none());
    let mut app = counting(self::app(), 1);
    command(&mut app, "/lsp");
    click_count(&mut app);
    assert!(app.background_box.is_none());
}

fn full(id: &str) -> Request {
    Request::Background {
        session: "project".into(),
        id: Some(id.to_owned()),
        full: true,
    }
}

#[test]
fn enter_opens_all_the_output_at_its_end() {
    let mut app = open_box();
    let effects = app.update(key(KeyCode::Enter));
    assert_eq!(requests(&effects), [full("bg2")]);
    let mut details = details_of("bg2");
    details.output = (1..=200).map(|n| format!("line {n}\n")).collect();
    details.cut = true;
    app.update(Input::Response {
        request: full("bg2"),
        result: Ok(Payload::Background(Box::new(BackgroundInfo {
            commands: jobs(),
            details: Some(details.clone()),
            now: NOW,
        }))),
    });
    let text = screen(&mut app, 100, 30);
    assert!(text.contains("bg2 npm run dev ─ running"), "{text}");
    assert!(
        text.contains("line 200") && !text.contains("line 1 "),
        "{text}"
    );
    assert!(text.contains("only the last 1 MiB"), "{text}");
    // A drag copies in it, although the box is open below.
    let row = row_at(&mut app, "line 199");
    app.update(mouse(MouseEventKind::Down(MouseButton::Left), 2, row));
    app.update(mouse(MouseEventKind::Drag(MouseButton::Left), 9, row));
    let effects = app.update(mouse(MouseEventKind::Up(MouseButton::Left), 9, row));
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, Effect::Copy(text) if text.contains("line 199"))),
        "{effects:?}"
    );
    app.update(key(KeyCode::Home));
    assert!(screen(&mut app, 100, 30).contains("in ~/ws/project"));
    // Esc goes back to the box.
    app.update(key(KeyCode::Esc));
    assert!(app.details.is_none() && app.background_box.is_some());
    // An answer after the box closed opens nothing.
    app.update(key(KeyCode::Esc));
    app.update(Input::Response {
        request: full("bg2"),
        result: Ok(Payload::Background(Box::new(BackgroundInfo {
            commands: jobs(),
            details: Some(details),
            now: NOW,
        }))),
    });
    assert!(app.details.is_none());
}

/// The row of a 100 x 30 screen that shows `text`.
fn row_at(app: &mut App, text: &str) -> u16 {
    let shown = screen(app, 100, 30);
    u16::try_from(shown.lines().position(|l| l.contains(text)).unwrap()).unwrap()
}

#[test]
fn s_stops_the_command_after_a_yes() {
    let mut app = open_box();
    let stop = Request::StopCommand {
        session: "project".into(),
        id: "bg2".into(),
    };
    assert!(requests(&app.update(ch('s'))).is_empty());
    assert!(screen(&mut app, 100, 30).contains("stop bg2 (npm run dev)? y yes"));
    // The answers are readable on a narrow screen too.
    assert!(screen(&mut app, 40, 20).contains("y yes ─ any other key no"));
    // Any key but `y` says no and leaves the box open.
    assert!(requests(&app.update(key(KeyCode::Esc))).is_empty());
    assert!(app.background_box.is_some());
    app.update(ch('s'));
    assert_eq!(requests(&app.update(ch('y'))), std::slice::from_ref(&stop));
    app.update(Input::Response {
        request: stop,
        result: Ok(Payload::done()),
    });
    assert!(screen(&mut app, 100, 30).contains("bg2 stopped"));
    app.update(key(KeyCode::Up));
    assert!(screen(&mut app, 100, 30).contains("s stop"));
    // One that ended has nothing to stop.
    app.update(key(KeyCode::End));
    assert!(!screen(&mut app, 100, 30).contains("s stop"));
    app.update(ch('s'));
    assert!(app.background_box.as_ref().unwrap().confirm.is_none());
}
