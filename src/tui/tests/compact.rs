//! A shortened conversation (RFC 0062): `/compact`, the activity line, the
//! entry with its summary, the context row.

use super::frames::usage;
use super::keys::command;
use super::*;
use crate::events::{CompactReason, UsagePurpose};

fn compacted() -> SessionEvent {
    SessionEvent::Compacted {
        reason: CompactReason::User,
        before_tokens: 161_000,
        after_tokens: 24_000,
        messages: 182,
        summary: "1. Goal: split the parser.\n2. Next step: the tests.".into(),
    }
}

#[test]
fn the_command_asks_the_server() {
    let mut app = app();
    assert_eq!(
        requests(&command(&mut app, "/compact")),
        [Request::Compact {
            session: "project".into(),
            hint: None
        }]
    );
    assert_eq!(
        requests(&command(&mut app, "/compact keep the plan")),
        [Request::Compact {
            session: "project".into(),
            hint: Some("keep the plan".into())
        }]
    );
}

#[test]
fn the_activity_line_and_the_entry() {
    let mut app = app_with(vec![usage(150_000, 1_000, 151_000)]);
    app.update(live(SessionEvent::State {
        state: State::Working,
    }));
    app.update(live(SessionEvent::Compacting {
        reason: CompactReason::User,
    }));
    assert!(screen(&mut app, 80, 24).contains("Shortening the conversation"));
    // The summary request's size is not the context's.
    app.update(live(SessionEvent::Usage {
        purpose: Some(UsagePurpose::Compaction),
        input_tokens: 151_000,
        output_tokens: 900,
        cache_read_tokens: 0,
        cache_write_tokens: 0,
        context_tokens: 151_900,
        model: String::new(),
    }));
    assert_eq!(app.context_tokens, 151_000);
    app.update(live(compacted()));
    app.update(live(SessionEvent::State { state: State::Idle }));
    assert_eq!(app.context_tokens, 24_000);
    let text = screen(&mut app, 100, 24);
    assert!(
        text.contains("── conversation shortened: 161k → 24k tokens ──"),
        "{text}"
    );
    // An estimate until the next request.
    assert!(text.contains("~24k/200k 12%"), "{text}");
    app.update(live(usage(30_000, 100, 30_100)));
    let text = screen(&mut app, 100, 24);
    assert!(
        text.contains(" 30.1k/200k") && !text.contains("~30"),
        "{text}"
    );
}

#[test]
fn frame_the_summary_in_the_details_view() {
    let mut app = app_with(vec![
        SessionEvent::UserMessage {
            text: "split the parser".into(),
            images: Vec::new(),
            origin: Default::default(),
        },
        SessionEvent::TextDone {
            text: "done".into(),
        },
        compacted(),
    ]);
    app.update(key(KeyCode::Tab));
    app.update(ch('o'));
    assert!(app.details.is_some());
    insta::assert_snapshot!(screen(&mut app, 80, 16));
}
