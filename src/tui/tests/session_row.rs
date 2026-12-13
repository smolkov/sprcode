//! The session row of RFC 0052: the server's user when it is not the
//! TUI's, the session's name only when the path does not say it, colours
//! of the path and the model, the git icon, the context as a percentage,
//! the position with a label, and the order of leaving parts out.

use super::*;
use crate::protocol::{GitInfo, ServerHello, ServerUser};
use crate::tui::view::info::{line as row_line, short_path};

const OWN_UID: u32 = 1000;

fn git(branch: &str) -> GitInfo {
    GitInfo {
        branch: branch.to_owned(),
        detached: false,
        ahead: Some(2),
        behind: None,
        operation: None,
    }
}

/// An app on `session`, with `context` tokens of the last request.
fn app_of(session: SessionInfo, context: u64, unicode: bool, colour: bool) -> App {
    let attached = Attachment {
        session: session.clone(),
        sessions: vec![session],
        backlog: vec![replayed(usage(45_100, 3_200, context))],
    };
    App::new(settings(unicode, colour), attached, Instant::now())
}

fn hello(uid: u32, name: &str) -> ServerHello {
    ServerHello {
        version: crate::protocol::VERSION,
        bridges: Vec::new(),
        features: Vec::new(),
        connection: 1,
        pid: 1,
        user: Some(ServerUser {
            uid,
            name: name.to_owned(),
        }),
    }
}

fn row(app: &mut App, width: u16) -> String {
    let text = screen(app, width, 24);
    text.lines().last().unwrap().trim().to_owned()
}

/// A session whose name is not its directory's, in a deeper workspace.
fn named() -> SessionInfo {
    let mut session = info();
    session.name = "fix-parser".into();
    session.workspace = "~/ws/rust/sprcode".into();
    session.path = "/home/alex/ws/rust/sprcode".into();
    session.git = Some(git("main"));
    session
}

#[test]
fn the_name_is_left_out_when_the_path_says_it() {
    let mut app = app_of(info(), 12_300, true, true);
    assert!(session_row(&mut app).starts_with("~/ws/project · build"));
    let mut app = app_of(named(), 12_300, true, true);
    assert_eq!(
        session_row(&mut app),
        "fix-parser · ~/ws/rust/sprcode · ⎇ main ↑2 · build · anthropic/sonnet · session 1/1 · 12.3k/200k 6% · in 45.1k out 3.2k"
    );
}

#[test]
fn the_user_is_shown_only_when_the_server_runs_as_another() {
    let mut app = app_of(info(), 12_300, true, true);
    app.set_server_user(&hello(OWN_UID, "alex"), OWN_UID);
    assert!(session_row(&mut app).starts_with("~/ws/project · "));
    app.set_server_user(&hello(0, "root"), OWN_UID);
    assert!(session_row(&mut app).starts_with("root:~/ws/project · "));
    // `[tui] user = false` hides it.
    app.settings.tui.user = false;
    assert!(session_row(&mut app).starts_with("~/ws/project · "));
    app.settings.tui.user = true;
    // An older server does not say.
    let old = ServerHello {
        user: None,
        ..hello(0, "root")
    };
    app.set_server_user(&old, OWN_UID);
    assert!(session_row(&mut app).starts_with("~/ws/project · "));
    // An empty name says nothing.
    app.set_server_user(&hello(0, " "), OWN_UID);
    assert!(session_row(&mut app).starts_with("~/ws/project · "));
}

#[test]
fn the_user_name_is_cleaned_and_cut() {
    let mut app = app_of(info(), 12_300, true, true);
    app.set_server_user(&hello(0, "ev\x1b]0;title\x07\x1b[31mil"), OWN_UID);
    let text = session_row(&mut app);
    assert!(text.starts_with("evil:~/ws/project · "), "{text}");
    assert!(!text.contains('\x1b'));
    app.set_server_user(&hello(0, &"u".repeat(40)), OWN_UID);
    let text = session_row(&mut app);
    assert!(
        text.starts_with(&format!("{}…:~/ws/project", "u".repeat(15))),
        "{text}"
    );
}

#[test]
fn the_path_and_the_model_have_their_colours() {
    let mut app = app_of(info(), 12_300, true, true);
    app.set_server_user(&hello(0, "root"), OWN_UID);
    app.session.git = Some(git("main"));
    app.sessions = vec![app.session.clone()];
    let line = row_line(&app, 200);
    let styles = &app.settings.look.styles;
    let style_of = |text: &str| {
        line.spans
            .iter()
            .find(|s| s.content == text)
            .map(|s| s.style)
            .unwrap_or_else(|| panic!("no span {text:?} in {line:?}"))
    };
    assert_eq!(style_of("root:"), styles.path);
    assert_eq!(style_of("~/ws/project"), styles.path);
    assert_eq!(style_of("anthropic/"), styles.dim);
    assert_eq!(style_of("sonnet"), styles.model);
    assert_eq!(style_of("⎇ "), styles.dim);
    assert_eq!(style_of("main"), styles.accent);
    assert_eq!(style_of("session"), styles.dim);
    assert_eq!(style_of("12.3k/200k 6%"), styles.dim);
    // A model without a provider is all in `model`.
    let mut session = info();
    session.model = "local".into();
    let app = app_of(session, 12_300, true, true);
    let line = row_line(&app, 200);
    assert!(
        line.spans
            .iter()
            .any(|s| s.content == "local" && s.style == styles.model)
    );
}

#[test]
fn without_colours_the_path_and_the_model_are_bold() {
    let app = app_of(info(), 12_300, true, false);
    let line = row_line(&app, 200);
    let bold = |text: &str| {
        line.spans.iter().any(|s| {
            s.content == text
                && s.style
                    .add_modifier
                    .contains(ratatui::style::Modifier::BOLD)
        })
    };
    assert!(bold("~/ws/project"));
    assert!(bold("sonnet"));
}

#[test]
fn a_full_context_turns_warning_then_error() {
    let tone = |context: u64| {
        let app = app_of(info(), context, true, true);
        let line = row_line(&app, 200);
        let styles = app.settings.look.styles;
        let span = line
            .spans
            .iter()
            .find(|s| s.content.contains("/200k"))
            .cloned()
            .unwrap();
        (span.content.into_owned(), span.style == styles.dim, {
            if span.style == styles.warning {
                "warning"
            } else if span.style == styles.error {
                "error"
            } else {
                "dim"
            }
        })
    };
    assert_eq!(tone(158_000), ("158k/200k 79%".into(), true, "dim"));
    assert_eq!(tone(160_000), ("160k/200k 80%".into(), false, "warning"));
    assert_eq!(tone(189_999), ("189.9k/200k 94%".into(), false, "warning"));
    assert_eq!(tone(190_000), ("190k/200k 95%".into(), false, "error"));
    assert_eq!(tone(250_000), ("250k/200k 125%".into(), false, "error"));
}

#[test]
fn ascii_and_nerd_icons() {
    let mut app = app_of(named(), 12_300, false, true);
    assert!(
        session_row(&mut app).contains(" - git:main ^2 - "),
        "{}",
        session_row(&mut app)
    );
    let mut app = app_of(named(), 12_300, true, true);
    app.settings.look = app.settings.look.nerd(true);
    assert!(
        session_row(&mut app).contains(" · \u{e0a0} main ↑2 · "),
        "{}",
        session_row(&mut app)
    );
}

#[test]
fn parts_are_left_out_in_order_on_a_narrow_terminal() {
    let mut app = app_of(named(), 12_300, true, true);
    app.set_server_user(&hello(0, "root"), OWN_UID);
    assert_eq!(
        row(&mut app, 120),
        "fix-parser · root:~/ws/rust/sprcode · ⎇ main ↑2 · build · anthropic/sonnet · session 1/1 · 12.3k/200k 6%"
    );
    // After the tokens, the label.
    assert_eq!(
        row(&mut app, 98),
        "fix-parser · root:~/ws/rust/sprcode · ⎇ main ↑2 · build · anthropic/sonnet · 1/1 · 12.3k/200k 6%"
    );
    // Then the user.
    assert_eq!(
        row(&mut app, 93),
        "fix-parser · ~/ws/rust/sprcode · ⎇ main ↑2 · build · anthropic/sonnet · 1/1 · 12.3k/200k 6%"
    );
    // Then the path is shortened, then left out.
    assert_eq!(
        row(&mut app, 89),
        "fix-parser · ~/w/r/sprcode · ⎇ main ↑2 · build · anthropic/sonnet · 1/1 · 12.3k/200k 6%"
    );
    assert_eq!(
        row(&mut app, 73),
        "fix-parser · ⎇ main ↑2 · build · anthropic/sonnet · 1/1 · 12.3k/200k 6%"
    );
    // Then ahead and behind, the agent, the branch; then the rest is cut.
    assert_eq!(
        row(&mut app, 70),
        "fix-parser · ⎇ main · build · anthropic/sonnet · 1/1 · 12.3k/200k 6%"
    );
    assert_eq!(
        row(&mut app, 62),
        "fix-parser · ⎇ main · anthropic/sonnet · 1/1 · 12.3k/200k 6%"
    );
    assert_eq!(
        row(&mut app, 53),
        "fix-parser · anthropic/sonnet · 1/1 · 12.3k/200k 6%"
    );
    assert_eq!(
        row(&mut app, 44),
        "fix-parser · anthropic/sonnet · 1/1 · 12.…"
    );
}

#[test]
fn paths_are_shortened_as_fish_does() {
    assert_eq!(short_path("~/ws/rust/sprcode"), "~/w/r/sprcode");
    assert_eq!(short_path("/srv/www/site"), "/s/w/site");
    assert_eq!(short_path("~/.config/sprcode"), "~/.c/sprcode");
    assert_eq!(short_path("~/ünïcode/x"), "~/ü/x");
    assert_eq!(short_path("project"), "project");
    assert_eq!(short_path("~"), "~");
    assert_eq!(short_path("/"), "/");
}

#[test]
fn frame_session_row_rfc_0052() {
    let mut app = app_of(named(), 170_000, true, true);
    app.set_server_user(&hello(0, "root"), OWN_UID);
    insta::assert_snapshot!(screen(&mut app, 130, 12));
}
