//! The cut, the head and the request with a compaction (RFC 0062).

use serde_json::json;

use super::*;
use crate::config::HistorySettings;
use crate::turn::history::History;

fn user(text: &str) -> Message {
    Message::user(text)
}

fn answer(text: &str) -> Message {
    Message {
        role: Role::Assistant,
        content: vec![Block::Text { text: text.into() }],
    }
}

fn call(id: &str, name: &str, arguments: serde_json::Value) -> Message {
    Message {
        role: Role::Assistant,
        content: vec![Block::ToolCall {
            id: id.into(),
            name: name.into(),
            arguments,
            signature: None,
        }],
    }
}

fn result(id: &str, content: &str, is_error: bool) -> Message {
    Message {
        role: Role::User,
        content: vec![Block::ToolResult {
            call_id: id.into(),
            content: content.into(),
            is_error,
        }],
    }
}

/// `turns` turns of a user message, `calls` answers with a call and its
/// result each, and a final answer.
fn conversation(turns: usize, calls: usize, size: usize) -> Vec<Message> {
    let mut messages = Vec::new();
    for t in 0..turns {
        messages.push(user(&format!("task {t}")));
        for c in 0..calls {
            let id = format!("t{t}c{c}");
            messages.push(call(&id, "list_files", json!({})));
            messages.push(result(&id, &"x".repeat(size), false));
        }
        messages.push(answer(&format!("done {t}")));
    }
    messages
}

fn history(messages: &[Message]) -> History {
    let mut h = History::default();
    for m in messages {
        h.push(m.role, m.content.clone());
    }
    h
}

#[test]
fn a_cut_never_parts_a_call_from_its_result() {
    let messages = conversation(3, 3, 40);
    for keep in [0, 10, 30, 60, 100, 1_000] {
        for min_from in 0..messages.len() {
            let Some(cut) = find_cut(&messages, min_from, keep) else {
                continue;
            };
            assert!(cut > min_from, "{keep} {min_from}");
            assert!(is_cut(&messages, cut), "{keep} {min_from}: {cut}");
            // A tool result is never the first kept message.
            assert!(
                !messages[cut]
                    .content
                    .iter()
                    .any(|b| matches!(b, Block::ToolResult { .. }))
            );
        }
    }
    // Every place a cut may be keeps a call with its result.
    for at in 0..messages.len() {
        if is_cut(&messages, at) {
            assert!(!matches!(
                messages[at].content.first(),
                Some(Block::ToolResult { .. })
            ));
        }
    }
}

#[test]
fn the_cut_keeps_the_newest_exchange_and_what_fits() {
    let messages = conversation(2, 2, 400);
    let last_answer = messages.len() - 1;
    // Nothing fits: only the newest answer is kept.
    assert_eq!(find_cut(&messages, 0, 0), Some(last_answer));
    // A turn in the middle: the newest exchange, the call and its result.
    let mut running = messages.clone();
    running.pop();
    let last_call = running.len() - 2;
    assert_eq!(find_cut(&running, 0, 0), Some(last_call));
    // Everything fits: the earliest place after the first message.
    assert_eq!(find_cut(&messages, 0, 1_000_000), Some(1));
    // Not before an earlier cut.
    assert_eq!(find_cut(&messages, 5, 1_000_000), Some(6));
    assert_eq!(find_cut(&messages, last_answer, 1_000_000), None);
    // A conversation without an answer has nothing to cut.
    assert_eq!(find_cut(&[user("hi")], 0, 0), None);
}

#[test]
fn the_threshold() {
    // 80 % of the window.
    assert_eq!(threshold(200_000, Some(8_000), 80), 160_000);
    // The window minus the output, when lower.
    assert_eq!(threshold(32_000, Some(8_000), 80), 24_000);
    // Not below half of the window.
    assert_eq!(threshold(16_000, Some(12_000), 80), 8_000);
    assert_eq!(threshold(100_000, None, 50), 50_000);
    assert_eq!(summary_tokens(200_000), 4_096);
    assert_eq!(summary_tokens(16_000), 2_000);
}

#[test]
fn estimates() {
    let m = Message {
        role: Role::User,
        content: vec![
            Block::Text {
                text: "x".repeat(400),
            },
            Block::Image(
                crate::image::Image::from_bytes(crate::image::fixtures::png(2, 2)).unwrap(),
            ),
        ],
    };
    assert_eq!(tokens_of(&[m]), 100 + IMAGE_TOKENS);
    assert_eq!(estimate(&"s".repeat(40), &[], &[]), 10);
}

#[test]
fn the_parts_of_the_head() {
    let mut messages = vec![
        user("first: keep the parser"),
        call("w1", "write_file", json!({"path": "a.rs", "content": "x"})),
        result("w1", "created a.rs", false),
        call("w2", "edit_file", json!({"path": "b.rs"})),
        result("w2", "not found", true),
        call("m1", "move_file", json!({"from": "c.rs", "to": "d.rs"})),
        result("m1", "moved", false),
        call("w3", "write_file", json!({"path": "a.rs", "content": "y"})),
        result("w3", "changed a.rs", false),
        answer("ok"),
        Message {
            role: Role::User,
            content: vec![
                Block::Text {
                    text: "second".into(),
                },
                Block::Text {
                    text: "[sprcode: your task list ...]".into(),
                },
            ],
        },
        answer("fine"),
    ];
    let tasks = vec![
        Task {
            text: "Split".into(),
            state: TaskState::Done,
        },
        Task {
            text: "Test".into(),
            state: TaskState::Active,
        },
    ];
    let background = vec![("b1".to_owned(), "npm run dev".to_owned())];
    let text = head(&HeadParts {
        summary: " the summary \n",
        messages: &messages,
        first_kept: 11,
        keeps_message: None,
        tasks: &tasks,
        background: &background,
        window: 200_000,
    });
    assert_eq!(
        text,
        format!(
            "{FIXED_LINE}\n\n<summary>\nthe summary\n</summary>\n\n<user_messages>\n\
             <message>\nfirst: keep the parser\n</message>\n<message>\nsecond\n</message>\n\
             </user_messages>\n\n<files_changed>\nc.rs\nd.rs\na.rs\n</files_changed>\n\n\
             <todo>\n[x] Split\n[>] Test\n</todo>\n\n<background_commands>\nb1: npm run dev\n\
             </background_commands>"
        )
    );
    // The kept message of the turn is not among the user's messages; empty
    // parts are left out.
    let text = head(&HeadParts {
        summary: "s",
        messages: &messages,
        first_kept: 11,
        keeps_message: Some(10),
        tasks: &[],
        background: &[],
        window: 200_000,
    });
    assert!(!text.contains("second"));
    assert!(!text.contains("<todo>") && !text.contains("<background_commands>"));
    // The user's messages: the newest within a tenth of the window, each
    // cut to 2 000 characters.
    messages.truncate(1);
    for i in 0..10 {
        messages.push(answer("a"));
        messages.push(user(&format!("{i}{}", "m".repeat(3_000))));
    }
    messages.push(answer("a"));
    let text = head(&HeadParts {
        summary: "s",
        messages: &messages,
        first_kept: messages.len() - 1,
        keeps_message: None,
        tasks: &[],
        background: &[],
        window: 20_000,
    });
    // 2 000 tokens are 8 000 characters: three messages of 2 001.
    assert!(text.contains("[8 earlier messages left out]"), "{text}");
    assert_eq!(text.matches("<message>").count(), 3);
    assert!(text.contains(&format!("7{}…", "m".repeat(1_999))));
    assert!(text.contains(&format!("9{}…", "m".repeat(1_999))));
}

#[test]
fn at_most_the_newest_hundred_files() {
    let mut messages = Vec::new();
    for i in 0..105 {
        let id = format!("w{i}");
        messages.push(call(&id, "write_file", json!({"path": format!("f{i}")})));
        messages.push(result(&id, "ok", false));
    }
    let (files, left_out) = changed_files(&messages);
    assert_eq!(left_out, 5);
    assert_eq!(files.len(), 100);
    assert_eq!(files.first().map(String::as_str), Some("f5"));
    assert_eq!(files.last().map(String::as_str), Some("f104"));
}

#[test]
fn a_compaction_must_fit_the_history() {
    let messages = conversation(2, 1, 10);
    let mut h = history(&messages);
    let good = Compaction {
        first_kept: 4,
        head: "HEAD".into(),
        keeps_message: None,
        at: 0,
    };
    // Before a tool result, past the end, at the start.
    for first_kept in [2, 99, 0] {
        let bad = Compaction {
            first_kept,
            ..good.clone()
        };
        assert!(h.set_compaction(bad).is_err(), "{first_kept}");
    }
    // The kept message must be the user's, before the cut.
    for keeps in [1, 4, 5] {
        let bad = Compaction {
            keeps_message: Some(keeps),
            ..good.clone()
        };
        assert!(h.set_compaction(bad).is_err(), "{keeps}");
    }
    assert!(h.compaction().is_none());
    h.set_compaction(good.clone()).unwrap();
    assert_eq!(h.compaction(), Some(&good));
    assert_eq!(h.compactions(), 1);
    assert_eq!(good.left_out(), 4);
}

#[test]
fn the_request_sends_the_head_and_the_kept_messages() {
    let messages = conversation(2, 1, 10);
    // task 0, call, result, done 0, task 1, call, result, done 1
    let settings = HistorySettings::default();
    let mut h = history(&messages);
    // Cut before a user message: the head goes into it.
    h.set_compaction(Compaction {
        first_kept: 4,
        head: "HEAD".into(),
        keeps_message: None,
        at: 0,
    })
    .unwrap();
    let sent = h.for_request(&settings);
    assert_eq!(sent.len(), 4);
    assert_eq!(
        sent[0].content,
        vec![
            Block::Text {
                text: "HEAD".into()
            },
            Block::Text {
                text: "task 1".into()
            }
        ]
    );
    assert_eq!(sent[1..], messages[5..]);
    // Cut before an answer, with the turn's message kept: a message of its
    // own, ending with the turn's message.
    let mut h = history(&messages[..7]);
    h.set_compaction(Compaction {
        first_kept: 5,
        head: "HEAD".into(),
        keeps_message: Some(4),
        at: 0,
    })
    .unwrap();
    let sent = h.for_request(&settings);
    assert_eq!(sent.len(), 3);
    assert_eq!(sent[0].role, Role::User);
    assert_eq!(
        sent[0].content,
        vec![
            Block::Text {
                text: "HEAD".into()
            },
            Block::Text {
                text: "task 1".into()
            }
        ]
    );
    assert_eq!(sent[1..], messages[5..7]);
    // The history keeps everything.
    assert_eq!(h.messages(), &messages[..7]);
}

#[test]
fn a_repeated_read_never_points_before_the_cut() {
    let content = "fn main() {}\n".repeat(10);
    let args = json!({"path": "a.rs"});
    let messages = vec![
        user("task"),
        call("r1", "read_file", args.clone()),
        result("r1", &content, false),
        answer("read"),
        user("again"),
        call("r2", "read_file", args.clone()),
        result("r2", &crate::turn::history::unchanged_result("r1"), false),
    ];
    let settings = HistorySettings::default();
    let mut h = history(&messages);
    assert_eq!(
        h.unchanged_read(&args, &content, &settings),
        Some("r1".into())
    );
    h.set_compaction(Compaction {
        first_kept: 3,
        head: "HEAD".into(),
        keeps_message: None,
        at: 0,
    })
    .unwrap();
    // The earlier result is not sent: the content is read again.
    assert_eq!(h.unchanged_read(&args, &content, &settings), None);
    let sent = h.for_request(&settings);
    let last = sent.last().unwrap();
    assert_eq!(
        last.content,
        vec![Block::ToolResult {
            call_id: "r2".into(),
            content: "[unchanged since your read_file call r1, which was trimmed; call the tool \
                      again if you need it]"
                .into(),
            is_error: false,
        }]
    );
    // The trim line still counts the whole history.
    let small = HistorySettings {
        trim_after: 1_000,
        min_chars: 10,
        fit_window: false,
        fit_results: false,
        keep_results: 1,
        ..HistorySettings::default()
    };
    let mut h = history(&conversation(3, 2, 400));
    let before: Vec<Message> = h.for_request(&small);
    h.set_compaction(Compaction {
        first_kept: 6,
        head: "HEAD".into(),
        keeps_message: None,
        at: 0,
    })
    .unwrap();
    let after = h.for_request(&small);
    // The head goes into the kept user message; the rest is trimmed as
    // before.
    assert_eq!(after[1..], before[7..]);
    assert!(after.iter().flat_map(|m| &m.content).any(
        |b| matches!(b, Block::ToolResult { content, .. } if content.starts_with("[trimmed"))
    ));
}

#[test]
fn a_summary_request_that_does_not_fit_is_made_smaller() {
    let messages = conversation(4, 2, 4_000);
    let head = vec![Block::Text {
        text: "HEAD".into(),
    }];
    // Results before the newest answer are left out, then the oldest
    // messages, until it fits; the head stays.
    let sent = shrunk(messages.clone(), 0, &head, 0, 60);
    assert_eq!(
        sent[0].content.first(),
        Some(&Block::Text {
            text: "HEAD".into()
        })
    );
    assert!(sent.len() < messages.len());
    assert!(tokens_of(&sent) <= 60, "{}", tokens_of(&sent));
    for message in &sent {
        for block in &message.content {
            if let Block::ToolResult { content, .. } = block {
                assert_eq!(content, LEFT_OUT_RESULT);
            }
        }
    }
    // Without a head, a note stands for what is left out.
    let sent = shrunk(messages.clone(), 0, &[], 0, 60);
    assert_eq!(
        sent[0].content.first(),
        Some(&Block::Text {
            text: LEFT_OUT_NOTE.into()
        })
    );
    // What fits stays whole, but for the results.
    let sent = shrunk(messages.clone(), 0, &[], 0, 1_000_000);
    assert_eq!(sent.len(), messages.len());
}

#[test]
fn the_record_as_saved() {
    let record = Record::Compacted(Compaction {
        first_kept: 182,
        head: "…".into(),
        keeps_message: Some(180),
        at: 0,
    });
    let line = serde_json::to_string(&record).unwrap();
    assert_eq!(
        line,
        r#"{"record":"compacted","first_kept":182,"head":"…","keeps_message":180}"#
    );
    assert_eq!(serde_json::from_str::<Record>(&line).unwrap(), record);
}
