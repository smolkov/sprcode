//! The conversation of `sprcode chat`.

use super::*;

#[test]
fn conversation_streams() {
    let mut c = Conversation::new(true, false, None);
    let call = |state, result: Option<&str>| {
        SessionEvent::ToolCall(ToolCallEvent {
            changes: None,
            details: None,
            id: "c1".into(),
            name: "read_file".into(),
            state,
            summary: (state == CallState::Running).then(|| "a.rs".to_owned()),
            arguments: json!({"path": "a.rs"}),
            output: None,
            result: result.map(|t| CallResult {
                text: t.into(),
                is_error: false,
            }),
        })
    };
    c.sent("hi");
    let mut out = String::new();
    for event in [
        SessionEvent::UserMessage {
            origin: Default::default(),
            text: "hi".into(),
            images: Vec::new(),
        },
        SessionEvent::TextDelta {
            text: "Let me ".into(),
        },
        SessionEvent::TextDelta {
            text: "look.".into(),
        },
        call(CallState::Running, None),
        call(CallState::Done, Some("x\ny\n")),
        SessionEvent::TextDelta {
            text: "Done".into(),
        },
        SessionEvent::TextDone {
            text: "Done".into(),
        },
        SessionEvent::Notice {
            text: "turn cancelled".into(),
        },
    ] {
        out.push_str(&c.event(&event, false));
    }
    assert_eq!(
        out,
        "Let me look.\n✓ read_file a.rs — 2 lines\nDone\nsprcode: turn cancelled\n"
    );
    // Messages from the log and from other clients are shown.
    assert_eq!(
        c.event(
            &SessionEvent::UserMessage {
                origin: Default::default(),
                text: "hi".into(),
                images: Vec::new()
            },
            true
        ),
        "> hi\n"
    );
    assert_eq!(
        c.event(&SessionEvent::TextDelta { text: "a".into() }, false),
        "a"
    );
    assert!(c.mid_line());
    assert_eq!(
        c.event(
            &SessionEvent::UserMessage {
                origin: Default::default(),
                text: "x".into(),
                images: Vec::new()
            },
            false
        ),
        "\n> x\n"
    );
}

#[test]
fn plain_output_leaves_out_escape_sequences() {
    let mut c = Conversation::new(true, true, None);
    let out = c.event(
        &SessionEvent::TextDelta {
            text: "copied\u{1b}]52;c;ZXZpbA==\u{7} \u{1b}[2Kdone\n".into(),
        },
        false,
    );
    assert_eq!(out, "copied done\n");
    // The colours of sprcode itself stay.
    let note = c.note("hi \u{1b}[31mthere");
    assert_eq!(note, "\u{1b}[2msprcode: hi there\u{1b}[0m\n");

    let mut r = super::events::Renderer::new(true);
    r.event(&SessionEvent::TextDone {
        text: "answer\u{1b}]8;;https://x\u{1b}\\link\u{1b}]8;;\u{1b}\\".into(),
    });
    r.event(&SessionEvent::TurnEnd(crate::events::TurnEnd {
        reason: crate::events::EndReason::Done,
        requests: 1,
        tool_calls: 0,
        input_tokens: 0,
        output_tokens: 0,
        cache_read_tokens: 0,
    }));
    assert_eq!(r.answer(), Some("answerlink"));
}

#[test]
fn chat_shows_a_task_list_change_as_one_line() {
    use crate::tools::todo::{Task, TaskState};
    let mut c = Conversation::new(true, false, None);
    let items = vec![
        Task {
            text: "Read".into(),
            state: TaskState::Done,
        },
        Task {
            text: "Fix the parser".into(),
            state: TaskState::Active,
        },
    ];
    let out = c.event(&SessionEvent::TodoChanged { items }, false);
    assert_eq!(out, "tasks 1/2 done · now: Fix the parser\n");
    // The done call itself adds no line; a failed one does.
    let call = |state| {
        SessionEvent::ToolCall(ToolCallEvent {
            changes: None,
            details: None,
            id: "c1".into(),
            name: "todo".into(),
            state,
            summary: None,
            arguments: json!({"items": []}),
            output: None,
            result: Some(CallResult {
                text: "item 1: text is empty".into(),
                is_error: state == CallState::Error,
            }),
        })
    };
    assert_eq!(c.event(&call(CallState::Done), false), "");
    assert!(!c.event(&call(CallState::Error), false).is_empty());
    // `sprcode run` leaves out the done call too.
    let mut r = super::events::Renderer::new(true);
    assert_eq!(r.event(&call(CallState::Done)), "");
    assert!(r.event(&call(CallState::Error)).starts_with("✗ todo"));
    let out = c.event(&SessionEvent::TodoChanged { items: Vec::new() }, false);
    assert_eq!(out, "tasks cleared\n");
}

#[test]
fn a_shortened_conversation() {
    use crate::events::CompactReason;
    let compacted = SessionEvent::Compacted {
        reason: CompactReason::Size,
        before_tokens: 161_000,
        after_tokens: 24_500,
        messages: 182,
        summary: "the summary".into(),
    };
    let compacting = SessionEvent::Compacting {
        reason: CompactReason::Size,
    };
    // `sprcode chat`: live, and from the log without the start.
    let mut c = Conversation::new(true, false, None);
    assert_eq!(
        c.event(&compacting, false),
        "sprcode: shortening the conversation\n"
    );
    assert_eq!(c.event(&compacting, true), "");
    assert_eq!(
        c.event(&compacted, true),
        "sprcode: conversation shortened: 161k → 24k tokens\n"
    );
    // `sprcode run`, on standard error.
    let mut r = super::events::Renderer::new(true);
    assert_eq!(
        r.event(&compacted),
        "sprcode: conversation shortened: 161k → 24k tokens\n"
    );
    assert_eq!(r.event(&compacting), "");
    assert_eq!(
        crate::events::compacted_text(1_250_000, 950),
        "conversation shortened: 1.2M → 950 tokens"
    );
}

/// RFC 0065.
#[test]
fn a_command_names_the_files_it_changed() {
    use crate::tools::changes::{ChangeKind, Changes, FileChange};
    let file = |path: &str, kind| FileChange {
        path: path.into(),
        kind,
        added: 2,
        removed: 1,
        diff: Some("@@ -1 +1 @@\n".into()),
        note: None,
    };
    let mut files = vec![
        file("a\u{1b}[2J", ChangeKind::Created),
        file("b", ChangeKind::Changed),
    ];
    let event = |files: &[FileChange], more| {
        SessionEvent::ToolCall(ToolCallEvent {
            changes: Some(Box::new(Changes {
                files: files.to_vec(),
                more,
            })),
            details: None,
            id: "c1".into(),
            name: "run_command".into(),
            state: CallState::Done,
            summary: Some("x".into()),
            arguments: json!({"command": "x"}),
            output: None,
            result: None,
        })
    };
    let mut c = Conversation::new(true, false, None);
    let out = c.event(&event(&files, 0), false);
    let line = "\n  changed new a␛[2J +2 −1, b +2 −1\n";
    assert!(out.ends_with(line), "{out:?}");
    files.extend((0..5).map(|i| file(&i.to_string(), ChangeKind::Changed)));
    let out = c.event(&event(&files, 3), false);
    assert!(out.ends_with(", 2 +2 −1, 5 more files\n"), "{out:?}");
}
