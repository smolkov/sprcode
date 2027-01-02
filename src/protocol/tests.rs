use serde_json::json;
use tokio::io::BufReader;

use super::*;
use crate::config::{Action, Tool};
use crate::events::{
    ASK_USER_CHOICES, AskCall, AskUser, CallInfo, CallResult, CallState, Closed, EndReason,
    LIMIT_CHOICES, Limit, PERMISSION_CHOICES, Permission, QuestionKind, SessionRef, ToolCallEvent,
    TurnEnd, TurnInfo,
};
use crate::permissions::{Decision, PartDecision, Reason};
use crate::tools::{Details, PathDetails, Text};

fn round_trip<T>(value: &T) -> T
where
    T: Serialize + DeserializeOwned,
{
    let text = serde_json::to_string(value).unwrap();
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{e}: {text}"))
}

fn permission(details: Details) -> Question {
    Question {
        plain: String::new(),
        id: "q7".into(),
        session: SessionRef {
            name: "sprcode".into(),
            workspace: "~/ws/sprcode".into(),
        },
        opened: 1_793_491_200,
        turn: TurnInfo {
            number: 2,
            requests: 3,
            tool_calls: 4,
        },
        summary: "edit_file: src/a.rs (line 3)".into(),
        choices: PERMISSION_CHOICES.to_vec(),
        kind: QuestionKind::Permission(Box::new(Permission {
            call: CallInfo {
                tool: Tool::EditFile,
                id: "call_1".into(),
                arguments: json!({"path": "src/a.rs", "old": "a", "new": "b"}),
            },
            details,
            reason: Reason::Rule {
                rule: "ask edit(src/**)".into(),
                source: "config.toml:3".into(),
                message: Some("careful".into()),
            },
            reason_text: "rule ask edit(src/**) (config.toml:3)".into(),
            proposals: vec![vec!["edit_file(src/a.rs)".into()]],
            text: Some("Fixing it.".into()),
            not_undone: None,
        })),
    }
}

#[test]
fn questions_round_trip() {
    let edit = permission(Details::EditFile {
        path: PathDetails {
            written: "src/a.rs".into(),
            resolved: "src/a.rs".into(),
            area: "workspace".into(),
        },
        diff: Text::new("@@ -1 +1 @@\n-a\n+b\n".into()),
        first_line: 3,
        last_line: 3,
        occurrences: 1,
        size: 10,
        modified: Some(5),
    });
    assert_eq!(round_trip(&edit), edit);

    let command = permission(Details::RunCommand {
        command: "cargo test > out.txt".into(),
        cwd: "~/ws/sprcode".into(),
        timeout_s: 120,
        env: vec![("A".into(), "1".into())],
        parts: vec![PartDecision {
            text: "cargo test".into(),
            words: vec![],
            assignments: 0,
            decision: Decision {
                action: Action::Ask,
                reason: Reason::Default {
                    tool: Tool::RunCommand,
                },
            },
        }],
        redirects: vec![],
        sandbox: None,
        background: false,
    });
    assert_eq!(round_trip(&command), command);

    let limit = Question {
        choices: LIMIT_CHOICES.to_vec(),
        kind: QuestionKind::Limit(Limit {
            max_requests: 50,
            max_tool_calls: 120,
            requests: 50,
            tool_calls: 7,
        }),
        ..edit
    };
    assert_eq!(round_trip(&limit), limit);

    let arguments = json!({"questions": [{"question": "Which?", "header": "Pick",
        "options": [{"label": "A", "description": "first"}, {"label": "B"}], "multiple": true}]});
    let asked = crate::tools::ask_user::check(&arguments).unwrap();
    let ask = Question {
        summary: "ask_user: Pick".into(),
        choices: ASK_USER_CHOICES.to_vec(),
        kind: QuestionKind::AskUser(Box::new(AskUser {
            call: AskCall {
                tool: "ask_user".into(),
                id: "call_2".into(),
                arguments,
            },
            questions: asked.questions,
            context: Some("Why.".into()),
            text: None,
        })),
        ..limit
    };
    assert_eq!(round_trip(&ask), ask);
    let value = serde_json::to_value(&ask).unwrap();
    assert_eq!(value["kind"], "ask_user");
    assert_eq!(value["choices"], json!(["reply", "decline", "cancel"]));
    assert_eq!(
        value["questions"],
        json!([{"question": "Which?", "header": "Pick", "multiple": true,
                "options": [{"label": "A", "description": "first"}, {"label": "B"}]}])
    );
    assert!(value.get("text").is_none());

    let reply = Answer::Reply {
        answers: vec![crate::tools::UserAnswer {
            selected: vec![0, 1],
            text: Some("both".into()),
        }],
    };
    assert_eq!(
        serde_json::to_value(&reply).unwrap(),
        json!({"choice": "reply", "answers": [{"selected": [0, 1], "text": "both"}]})
    );
    assert_eq!(round_trip(&reply), reply);
    assert_eq!(
        serde_json::from_value::<Answer>(json!({"choice": "reply", "answers": [{"text": "x"}]}))
            .unwrap(),
        Answer::Reply {
            answers: vec![crate::tools::UserAnswer {
                selected: vec![],
                text: Some("x".into()),
            }]
        }
    );
    assert_eq!(
        serde_json::to_value(Answer::Decline).unwrap(),
        json!({"choice": "decline"})
    );
}

#[test]
fn events_round_trip() {
    let events = vec![
        SessionEvent::State {
            state: State::Waiting,
        },
        SessionEvent::ToolCall(ToolCallEvent {
            changes: None,
            details: None,
            id: "c1".into(),
            name: "read_file".into(),
            state: CallState::Done,
            summary: Some("a.rs".into()),
            arguments: json!({"path": "a.rs"}),
            output: None,
            result: Some(CallResult {
                text: "x".into(),
                is_error: false,
            }),
        }),
        SessionEvent::QuestionClosed {
            id: "q1".into(),
            closed: Closed::Answered {
                connection: None,
                answer: Answer::AllowAlways {
                    rules: vec!["run_command(ls)".into()],
                    save: None,
                },
                by: "sprcode chat".into(),
            },
        },
        SessionEvent::QuestionClosed {
            id: "q2".into(),
            closed: Closed::Cancelled,
        },
        SessionEvent::TurnEnd(TurnEnd {
            reason: EndReason::Done,
            requests: 1,
            tool_calls: 0,
            input_tokens: 10,
            output_tokens: 2,
            cache_read_tokens: 0,
        }),
        SessionEvent::ModelChanged {
            from: "anthropic/sonnet".into(),
            model: "local/qwen".into(),
        },
        SessionEvent::Ended {
            reason: "killed".into(),
        },
    ];
    for event in events {
        let message = ServerMessage::Event {
            seq: None,
            session: 3,
            replay: false,
            event,
        };
        assert_eq!(round_trip(&message), message);
    }
}

#[test]
fn wire_format() {
    let request = ClientMessage::Request {
        id: 4,
        request: Request::Answer {
            session: "sprcode".into(),
            question: "q3".into(),
            answer: Answer::DenyMessage { text: "no".into() },
        },
    };
    assert_eq!(
        serde_json::to_value(&request).unwrap(),
        json!({"type": "request", "id": 4, "request": {
            "command": "answer", "session": "sprcode", "question": "q3",
            "answer": {"choice": "deny_message", "text": "no"}}})
    );
    let response = ServerMessage::Response {
        id: 4,
        result: Outcome::Error(ErrorReply::new(
            ErrorCode::AlreadyAnswered,
            "already answered by sprcode chat",
        )),
    };
    assert_eq!(
        serde_json::to_value(&response).unwrap(),
        json!({"type": "response", "id": 4,
               "result": {"error": {"message": "already answered by sprcode chat",
                                    "code": "already_answered"}}})
    );
    assert_eq!(round_trip(&response), response);
    let hello = ClientMessage::Hello(ClientHello {
        version: Some(VERSION),
        bridge: None,
        auth: None,
        kind: ClientKind::Chat,
        name: "sprcode chat".into(),
        answers: true,
    });
    assert_eq!(round_trip(&hello), hello);
}

#[tokio::test]
async fn framing() {
    let mut out = Vec::new();
    write(
        &mut out,
        &ClientMessage::Request {
            id: 1,
            request: Request::List { label: None },
        },
    )
    .await
    .unwrap();
    out.extend_from_slice(b"\n");
    write(
        &mut out,
        &ClientMessage::Request {
            id: 2,
            request: Request::Status,
        },
    )
    .await
    .unwrap();
    out.extend_from_slice(b"{broken\n");
    let mut reader = BufReader::new(out.as_slice());
    let first: Option<ClientMessage> = read(&mut reader).await.unwrap();
    assert!(matches!(first, Some(ClientMessage::Request { id: 1, .. })));
    let second: Option<ClientMessage> = read(&mut reader).await.unwrap();
    assert!(matches!(second, Some(ClientMessage::Request { id: 2, .. })));
    assert!(matches!(
        read::<ClientMessage, _>(&mut reader).await,
        Err(ReadError::Json(_))
    ));
    assert!(
        read::<ClientMessage, _>(&mut reader)
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn too_long() {
    let long = vec![b'x'; MAX_LINE + 10];
    let mut reader = BufReader::new(long.as_slice());
    assert!(matches!(
        read::<ClientMessage, _>(&mut reader).await,
        Err(ReadError::TooLong)
    ));
}

#[test]
fn models_round_trip() {
    let request = ClientMessage::Request {
        id: 1,
        request: Request::Models { workspace: None },
    };
    assert_eq!(
        serde_json::to_value(&request).unwrap(),
        json!({"type": "request", "id": 1, "request": {"command": "models"}})
    );
    assert_eq!(round_trip(&request), request);
    let request = ClientMessage::Request {
        id: 2,
        request: Request::Models {
            workspace: Some(PathBuf::from("/home/u/ws")),
        },
    };
    assert_eq!(
        serde_json::to_value(&request).unwrap(),
        json!({"type": "request", "id": 2, "request": {"command": "models", "workspace": "/home/u/ws"}})
    );
    assert_eq!(round_trip(&request), request);
    let response = ServerMessage::Response {
        id: 1,
        result: Outcome::Ok(Payload::Models {
            models: vec![ModelInfo {
                model: "local/qwen".into(),
                provider: "local".into(),
                name: "qwen".into(),
                id: "qwen3-coder:30b".into(),
                context_window: 32768,
                default: true,
                key: "missing".into(),
            }],
            config: PathBuf::from("/home/u/.config/sprcode/config.toml"),
            default_from: DefaultFrom::Env,
        }),
    };
    assert_eq!(round_trip(&response), response);
    // An answer of an older server has no `default_from`: the user file.
    let old = json!({"kind": "models", "models": [], "config": "/c.toml"});
    let Payload::Models { default_from, .. } = serde_json::from_value(old).unwrap() else {
        panic!("not models");
    };
    assert_eq!(default_from, DefaultFrom::User);
}

#[test]
fn model_changed_without_from() {
    // A log of an older `sprcode` has no `from`, and none is written when empty.
    let old: SessionEvent =
        serde_json::from_value(json!({"event": "model_changed", "model": "a/b"})).unwrap();
    assert_eq!(
        old,
        SessionEvent::ModelChanged {
            from: String::new(),
            model: "a/b".into()
        }
    );
    assert_eq!(
        serde_json::to_value(&old).unwrap(),
        json!({"event": "model_changed", "model": "a/b"})
    );
}

#[test]
fn totals_sum_only_usage_events() {
    let usage = |input_tokens, output_tokens| SessionEvent::Usage {
        purpose: None,
        input_tokens,
        output_tokens,
        cache_read_tokens: 0,
        cache_write_tokens: 0,
        context_tokens: 999,
        model: String::new(),
    };
    let log = [
        usage(10, 1),
        SessionEvent::Notice { text: "x".into() },
        usage(20, 2),
    ];
    assert_eq!(
        TokenTotals::of_log(&log),
        TokenTotals {
            input_tokens: 30,
            output_tokens: 3,
            cache_read_tokens: 0
        }
    );
    // A provider's nonsense does not overflow.
    let huge = [usage(u64::MAX, u64::MAX), usage(5, 5)];
    assert_eq!(TokenTotals::of_log(&huge).input_tokens, u64::MAX);
}

#[test]
fn session_info_of_an_older_server() {
    let old = json!({
        "id": 1, "name": "s", "workspace": "~/ws", "path": "/home/u/ws",
        "model": "a/b", "state": "saved", "created": 100, "queued": 0,
        "question": null,
        "usage": {"input_tokens": 0, "output_tokens": 0}
    });
    let info: SessionInfo = serde_json::from_value(old).unwrap();
    assert_eq!((info.updated, info.turns), (0, 0));
    let info = SessionInfo {
        updated: 200,
        turns: 3,
        ..info
    };
    let back = round_trip(&info);
    assert_eq!((back.updated, back.turns), (200, 3));
}

#[test]
fn lsp_requests_and_answers() {
    let restart = Request::LspRestart {
        name: "rust-analyzer".into(),
        root: "/ws/sprcode".into(),
    };
    assert_eq!(
        serde_json::to_value(&restart).unwrap(),
        json!({"command": "lsp_restart", "name": "rust-analyzer", "root": "/ws/sprcode"})
    );
    assert_eq!(round_trip(&restart), restart);
    assert_eq!(
        serde_json::to_value(Request::LspStatus).unwrap(),
        json!({"command": "lsp_status"})
    );
    let info = LspServerInfo {
        name: "gopls".into(),
        root: "/ws/go".into(),
        state: "failed".into(),
        percent: None,
        reason: Some("no go.mod".into()),
        sessions: vec!["go".into()],
        stderr: vec!["error".into()],
    };
    assert_eq!(info.state_text(), "failed: no go.mod");
    let payload = Payload::Lsp {
        servers: vec![info.clone()],
    };
    assert_eq!(round_trip(&payload), payload);
    let indexing = LspServerInfo {
        state: "indexing".into(),
        percent: Some(42),
        reason: None,
        ..info
    };
    assert_eq!(indexing.state_text(), "indexing 42 %");
    let wire = serde_json::to_value(&indexing).unwrap();
    assert!(wire.get("reason").is_none(), "{wire}");
}

#[test]
fn totals_count_cached_input_and_read_old_logs() {
    // A log of an older sprcode has no cache fields.
    let old: SessionEvent = serde_json::from_str(
        r#"{"event":"usage","input_tokens":10,"output_tokens":1,"context_tokens":11}"#,
    )
    .unwrap();
    let new = SessionEvent::Usage {
        purpose: None,
        input_tokens: 100,
        output_tokens: 2,
        cache_read_tokens: 90,
        cache_write_tokens: 5,
        context_tokens: 102,
        model: String::new(),
    };
    let line = serde_json::to_string(&new).unwrap();
    assert!(line.contains(r#""cache_read_tokens":90"#), "{line}");
    let totals = TokenTotals::of_log(&[old, new]);
    assert_eq!(
        totals,
        TokenTotals {
            input_tokens: 110,
            output_tokens: 3,
            cache_read_tokens: 90,
        }
    );
}

#[test]
fn the_server_hello_may_name_its_user() {
    let hello = ServerHello {
        version: VERSION,
        bridges: Vec::new(),
        features: Vec::new(),
        connection: 0,
        pid: 7,
        user: Some(ServerUser {
            uid: 1000,
            name: "alex".into(),
        }),
    };
    assert_eq!(round_trip(&hello), hello);
    // Without a user the field is left out, and an older server's hello
    // still reads.
    let old = ServerHello {
        user: None,
        ..hello
    };
    assert_eq!(
        serde_json::to_value(&old).unwrap(),
        json!({"version": VERSION, "bridges": [], "features": [], "connection": 0, "pid": 7})
    );
    let older: ServerHello = serde_json::from_value(json!({"version": 18, "pid": 7})).unwrap();
    assert_eq!(older.connection, 0);
    assert!(older.bridges.is_empty());
    let read: ServerHello = serde_json::from_value(json!({"version": 18, "pid": 7})).unwrap();
    assert_eq!(read.user, None);
}

#[test]
fn background_requests_and_answers() {
    let list = Request::Background {
        session: "s".into(),
        id: None,
        full: false,
    };
    assert_eq!(
        serde_json::to_value(&list).unwrap(),
        json!({"command": "background", "session": "s"})
    );
    assert_eq!(round_trip(&list), list);
    let info = crate::tools::jobs::JobInfo {
        id: "bg1".into(),
        command: "npm run dev".into(),
        started: 1,
        end: None,
        ended: None,
        bytes: 3,
    };
    let payload = Payload::Background(Box::new(BackgroundInfo {
        commands: vec![info.clone()],
        details: Some(crate::tools::jobs::JobDetails {
            info,
            cwd: "~/ws".into(),
            pid: Some(7),
            read: 1,
            output: "hi".into(),
            cut: false,
        }),
        now: 9,
    }));
    assert_eq!(round_trip(&payload), payload);
}

#[test]
fn the_command_list_names_every_request() {
    // serde names the commands it knows in its error for an unknown one.
    let e = serde_json::from_value::<Request>(json!({"command": "no-such-command"}))
        .unwrap_err()
        .to_string();
    let expected = e
        .split("expected one of ")
        .nth(1)
        .unwrap_or_else(|| panic!("{e}"));
    let mut known: Vec<&str> = expected
        .split(", ")
        .map(|name| name.trim().trim_matches('`'))
        .map(|name| name.split('`').next().unwrap_or(name))
        .collect();
    known.sort_unstable();
    let mut listed = COMMANDS.to_vec();
    listed.sort_unstable();
    assert_eq!(listed, known);
}

#[test]
fn incoming_messages_are_sorted_as_the_contract_says() {
    let request = incoming(json!({"type": "request", "id": 3, "request": {"command": "list"}}));
    assert_eq!(
        request,
        Ok(Incoming::Request {
            id: 3,
            request: Box::new(Request::List { label: None })
        })
    );
    let refused = |value| match incoming(value) {
        Ok(Incoming::Refused { id, error }) => (id, error.code, error.usage),
        other => panic!("{other:?}"),
    };
    // An unknown command is unsupported, the connection goes on.
    assert_eq!(
        refused(json!({"type": "request", "id": 4, "request": {"command": "fly"}})),
        (4, ErrorCode::Unsupported, false)
    );
    // A known command with a missing field, or no command, is usage.
    assert_eq!(
        refused(
            json!({"type": "request", "id": 5, "request": {"command": "rename", "session": "a"}})
        ),
        (5, ErrorCode::Usage, true)
    );
    assert_eq!(
        refused(json!({"type": "request", "id": 6, "request": {}})),
        (6, ErrorCode::Usage, true)
    );
    assert_eq!(
        refused(json!({"type": "request", "id": 7})),
        (7, ErrorCode::Usage, true)
    );
    // Unknown fields of a known command are ignored.
    assert!(matches!(
        incoming(json!({"type": "request", "id": 8, "request": {"command": "list", "new": 1}})),
        Ok(Incoming::Request { id: 8, .. })
    ));
    assert_eq!(
        incoming(json!({"type": "ping"})),
        Ok(Incoming::Ignored("ping".to_owned()))
    );
    assert_eq!(
        incoming(json!({"type": "hello", "version": 1})),
        Ok(Incoming::Hello)
    );
    // The connection cannot go on after these.
    assert!(incoming(json!([1, 2])).is_err());
    assert!(incoming(json!({"id": 1})).is_err());
    assert!(incoming(json!({"type": "request", "request": {"command": "list"}})).is_err());
    assert!(
        incoming(json!({"type": "request", "id": "1", "request": {"command": "list"}})).is_err()
    );
}

#[test]
fn unknown_values_from_the_server_read_as_unknown() {
    let event = |event| server_message(json!({"type": "event", "session": 1, "event": event}));
    let unknown_event = ServerMessage::Event {
        seq: None,
        session: 1,
        replay: false,
        event: SessionEvent::Unknown,
    };
    assert_eq!(event(json!({"event": "new_thing", "x": 1})), unknown_event);
    // A known event with an unknown nested value is unknown as a whole.
    assert_eq!(
        event(json!({"event": "state", "state": "dreaming"})),
        unknown_event
    );
    // New fields of a known event are ignored.
    assert_eq!(
        event(json!({"event": "state", "state": "idle", "since": 3})),
        ServerMessage::Event {
            seq: None,
            session: 1,
            replay: false,
            event: SessionEvent::State { state: State::Idle },
        }
    );
    assert_eq!(
        server_message(json!({"type": "notice", "notice": {"kind": "new_notice"}})),
        ServerMessage::Notice {
            notice: Notice::Unknown
        }
    );
    assert_eq!(
        server_message(
            json!({"type": "response", "id": 2, "result": {"ok": {"kind": "new_payload"}}})
        ),
        ServerMessage::Response {
            id: 2,
            result: Outcome::Ok(Payload::Unknown),
        }
    );
    assert_eq!(
        server_message(json!({"type": "something_new"})),
        ServerMessage::Unknown
    );
    // An unknown error code reads as failed; an older server sends none.
    let error =
        |result| match server_message(json!({"type": "response", "id": 3, "result": result})) {
            ServerMessage::Response {
                result: Outcome::Error(e),
                ..
            } => e.code,
            other => panic!("{other:?}"),
        };
    assert_eq!(
        error(json!({"error": {"message": "x", "code": "new_code"}})),
        ErrorCode::Failed
    );
    assert_eq!(error(json!({"error": {"message": "x"}})), ErrorCode::Failed);
    assert_eq!(
        error(json!({"error": {"message": "x", "code": "already_answered"}})),
        ErrorCode::AlreadyAnswered
    );
}

#[test]
fn errors_carry_their_code_on_the_wire() {
    let reply = ErrorReply::new(ErrorCode::NameTaken, "the name a is taken");
    assert_eq!(
        serde_json::to_value(&reply).unwrap(),
        json!({"message": "the name a is taken", "code": "name_taken"})
    );
    // `usage` and `config` set `usage`, so the command exits 2.
    assert!(ErrorReply::new(ErrorCode::Config, "bad").usage);
    assert!(ErrorReply::usage("bad").usage);
    assert_eq!(ErrorReply::usage("bad").code, ErrorCode::Usage);
    assert!(!ErrorReply::failed("x").usage);
    let lagging = ServerMessage::Error {
        message: "slow".into(),
        code: ErrorCode::Lagging,
    };
    assert_eq!(
        serde_json::to_value(&lagging).unwrap(),
        json!({"type": "error", "message": "slow", "code": "lagging"})
    );
}

/// Whether every field of `saved` is in `written`, with the same value;
/// `written` may have more. The path of the first difference otherwise.
fn keeps(saved: &serde_json::Value, written: &serde_json::Value, path: &str) -> Result<(), String> {
    use serde_json::Value;
    match (saved, written) {
        (Value::Object(saved), Value::Object(written)) => {
            for (key, value) in saved {
                let at = format!("{path}.{key}");
                let other = written.get(key).ok_or_else(|| format!("{at} is missing"))?;
                keeps(value, other, &at)?;
            }
            Ok(())
        }
        (Value::Array(saved), Value::Array(written)) if saved.len() == written.len() => saved
            .iter()
            .zip(written)
            .enumerate()
            .try_for_each(|(i, (a, b))| keeps(a, b, &format!("{path}[{i}]"))),
        (saved, written) if saved == written => Ok(()),
        (saved, written) => Err(format!("{path}: {saved} became {written}")),
    }
}

/// The contract of bridge version 1 (RFC 0055): each saved line of a
/// released protocol must still parse and keep its fields when written
/// again. A line is never edited after its release; new ones are added.
#[test]
fn bridge_version_one_lines_still_read() {
    let lines = |text: &'static str| {
        text.lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap())
            .collect::<Vec<_>>()
    };
    let client = lines(include_str!("../../tests/protocol/v1/client.jsonl"));
    for saved in &client {
        let message: ClientMessage =
            serde_json::from_value(saved.clone()).unwrap_or_else(|e| panic!("{e}: {saved}"));
        let written = serde_json::to_value(&message).unwrap();
        keeps(saved, &written, "").unwrap_or_else(|e| panic!("{e}: {saved}"));
    }
    let server = lines(include_str!("../../tests/protocol/v1/server.jsonl"));
    for saved in &server {
        let message = server_message(saved.clone());
        let written = serde_json::to_value(&message).unwrap();
        keeps(saved, &written, "").unwrap_or_else(|e| panic!("{e}: {saved}"));
    }
    // Every command, and the kinds of the server's messages, have a line.
    for command in COMMANDS {
        assert!(
            client.iter().any(|l| l["request"]["command"] == *command),
            "no line for {command}"
        );
    }
    for kind in ["hello", "response", "event", "notice", "error"] {
        assert!(
            server.iter().any(|l| l["type"] == kind),
            "no line for {kind}"
        );
    }
}

#[test]
fn instructions_event_request_and_status() {
    use crate::context::instructions::{Change, FileInfo, LeftOut, Source};
    let file = FileInfo {
        source: Source::Project,
        file: "AGENTS.md".into(),
        chars: 4210,
        cut: false,
        hidden: 0,
        hash: "cbf29ce484222325".into(),
        change: Change::Added,
    };
    let event = SessionEvent::Instructions {
        files: vec![file.clone()],
        removed: Vec::new(),
    };
    let value = serde_json::to_value(&event).unwrap();
    assert_eq!(value["event"], "instructions");
    assert_eq!(value["files"][0]["source"], "project");
    assert!(value.get("removed").is_none());
    assert_eq!(
        serde_json::from_value::<SessionEvent>(value).unwrap(),
        event
    );

    let request = Request::Instructions {
        session: "s".into(),
    };
    assert_eq!(
        serde_json::to_value(&request).unwrap(),
        json!({"command": "instructions", "session": "s"})
    );
    assert_eq!(round_trip(&request), request);
    let payload = Payload::Instructions {
        text: Some("AGENTS.md\n\nRun tests.\n".into()),
        files: vec![file.clone()],
    };
    assert_eq!(round_trip(&payload), payload);

    let status = InstructionsStatus {
        on: true,
        files: vec![file],
        left_out: vec![LeftOut {
            source: Source::User,
            file: "~/.config/sprcode/AGENTS.md".into(),
            reason: "not a regular file".into(),
        }],
    };
    let back: InstructionsStatus =
        serde_json::from_value(serde_json::to_value(&status).unwrap()).unwrap();
    assert_eq!(back, status);
}
