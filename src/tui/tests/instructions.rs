//! `/instructions` and the notice of the `instructions` event (RFC 0038).

#![allow(clippy::wildcard_imports)]

use super::keys::command;
use super::*;
use crate::context::instructions::{Change, FileInfo, Source};

fn asks() -> Request {
    Request::Instructions {
        session: "project".into(),
    }
}

fn answer(text: Option<&str>) -> Input {
    Input::Response {
        request: asks(),
        result: Ok(Payload::Instructions {
            text: text.map(str::to_owned),
            files: Vec::new(),
        }),
    }
}

#[test]
fn the_command_asks_and_the_text_opens_with_hidden_characters_shown() {
    let mut app = app();
    let effects = command(&mut app, "/instructions");
    assert_eq!(requests(&effects), [asks()]);
    app.update(answer(Some("AGENTS.md\n\nRun tests.\u{200b}\n")));
    let text = screen(&mut app, 80, 20);
    assert!(text.contains("project instructions"), "{text}");
    assert!(text.contains("Run tests.⟨U+200B⟩"), "{text}");
    assert!(text.contains("1 hidden character, shown visibly"), "{text}");
}

#[test]
fn before_a_turn_and_without_files_a_notice() {
    let mut app = app();
    command(&mut app, "/instructions");
    app.update(answer(None));
    command(&mut app, "/instructions");
    app.update(answer(Some("")));
    let text = screen(&mut app, 100, 20);
    assert!(
        text.contains("no turn has read the project instructions"),
        "{text}"
    );
    assert!(
        text.contains("no project instructions are in use"),
        "{text}"
    );
}

#[test]
fn the_event_is_a_notice() {
    let app = app_with(vec![SessionEvent::Instructions {
        files: vec![FileInfo {
            source: Source::Project,
            file: "AGENTS.md".into(),
            chars: 4400,
            cut: false,
            hidden: 0,
            hash: String::new(),
            change: Change::Added,
        }],
        removed: vec!["CLAUDE.md".into()],
    }]);
    let mut app = app;
    let text = screen(&mut app, 80, 20);
    assert!(
        text.contains("instructions: AGENTS.md (1.1k tokens)"),
        "{text}"
    );
    assert!(text.contains("instructions removed: CLAUDE.md"), "{text}");
}
