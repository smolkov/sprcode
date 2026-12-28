//! Shortening the conversation (RFC 0062): by size, after `ContextTooLong`,
//! and on `/compact`.

use super::*;
use crate::events::{CompactReason, UsagePurpose};
use crate::turn::compact::{self, FIXED_LINE};

/// An answer with tool calls whose request the provider counted as
/// `input` tokens.
fn calls_counted(list: &[(&str, &str, Value)], input: u64) -> Step {
    let mut events = Vec::new();
    for (id, name, arguments) in list {
        events.extend(call(id, name, arguments.clone()));
    }
    events.push(Ok(Event::Usage {
        input_tokens: input,
        output_tokens: 10,
        cache_read_tokens: 0,
        cache_write_tokens: 0,
    }));
    events.push(Ok(Event::Done {
        stop_reason: StopReason::ToolUse,
    }));
    Step::Events(events)
}

/// An answer the provider does not count.
fn plain(text_: &str, list: &[(&str, &str, Value)]) -> Step {
    let mut events = Vec::new();
    if !text_.is_empty() {
        events.push(text(text_));
    }
    for (id, name, arguments) in list {
        events.extend(call(id, name, arguments.clone()));
    }
    events.push(Ok(Event::Done {
        stop_reason: if list.is_empty() {
            StopReason::EndTurn
        } else {
            StopReason::ToolUse
        },
    }));
    Step::Events(events)
}

fn too_long() -> Step {
    Step::Events(vec![Err(ProviderError::new(
        ErrorKind::ContextTooLong,
        "prompt is too long",
    ))])
}

fn journal(f: &mut Fixture) -> Arc<Mutex<Vec<Record>>> {
    let records = Arc::new(Mutex::new(Vec::new()));
    let sink = records.clone();
    f.agent
        .set_journal(Arc::new(move |r| sink.lock().unwrap().push(r)));
    records
}

/// Gives the session a model with this window.
fn set_window(f: &Fixture, name: &str, window: u64) {
    let (provider, model) = f.agent.model().get();
    f.agent.model().set(
        provider,
        Model {
            context_window: window,
            ..model
        },
        name.to_owned(),
    );
}

/// The estimate of the system prompt and the tools alone.
fn fixed_tokens(f: &mut Fixture) -> u64 {
    let system = f.agent.system().to_owned();
    compact::estimate(&system, &f.agent.tool_specs(), &[])
}

fn compactions(events: &[SessionEvent]) -> Vec<(CompactReason, u64)> {
    events
        .iter()
        .filter_map(|e| match e {
            SessionEvent::Compacted {
                reason, messages, ..
            } => Some((*reason, *messages)),
            _ => None,
        })
        .collect()
}

fn first_text(message: &Message) -> &str {
    match message.content.first() {
        Some(Block::Text { text }) => text,
        _ => "",
    }
}

fn last_text(message: &Message) -> &str {
    match message.content.last() {
        Some(Block::Text { text }) => text,
        _ => "",
    }
}

const PROMPT_START: &str = "[sprcode: the conversation has grown too long";

#[tokio::test]
async fn near_the_window_the_conversation_is_shortened() {
    // The provider counts 170 000 tokens: past 80 % of 200 000.
    let mut f = Fixture::new(vec![
        calls_counted(&[("c1", "list_files", json!({}))], 170_000),
        say("SUMMARY of the work"),
        say("done"),
    ]);
    let records = journal(&mut f);
    let (end, events) = f.turn("task", &no_questions()).await;
    assert_eq!(end.reason, EndReason::Done);
    // The summary counts as a request of the turn.
    assert_eq!(end.requests, 3);
    let requests = f.requests();
    assert_eq!(requests.len(), 3);
    // The summary request is the next request as it would go, and asks.
    let summary = &requests[1];
    assert_eq!(summary.system, requests[0].system);
    assert_eq!(summary.tools, requests[0].tools);
    assert_eq!(summary.messages[0], requests[0].messages[0]);
    assert_eq!(summary.messages.len(), 3);
    assert!(last_text(&summary.messages[2]).starts_with(PROMPT_START));
    assert_eq!(summary.max_output_tokens, Some(1000));
    // Then the head, which ends with the message of the turn.
    let after = &requests[2];
    let head = first_text(&after.messages[0]);
    assert!(head.starts_with(FIXED_LINE), "{head}");
    assert!(head.contains("<summary>\nSUMMARY of the work\n</summary>"));
    assert_eq!(last_text(&after.messages[0]), "task");
    assert_eq!(after.messages[1..], f.messages()[1..3]);
    // The history keeps all of it; the record says where the cut is.
    assert_eq!(f.messages().len(), 4);
    let saved: Vec<Record> = records
        .lock()
        .unwrap()
        .iter()
        .filter(|r| matches!(r, Record::Compacted(_)))
        .cloned()
        .collect();
    let [Record::Compacted(c)] = saved.as_slice() else {
        panic!("{saved:?}");
    };
    assert_eq!((c.first_kept, c.keeps_message), (1, Some(0)));
    // The events: started, its tokens, done; its text is not streamed.
    assert!(events.contains(&SessionEvent::Compacting {
        reason: CompactReason::Size
    }));
    assert!(events.iter().any(|e| matches!(
        e,
        SessionEvent::Usage {
            purpose: Some(UsagePurpose::Compaction),
            ..
        }
    )));
    assert_eq!(compactions(&events), [(CompactReason::Size, 0)]);
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, SessionEvent::TextDelta { text } if text.contains("SUMMARY")))
    );
    let info = f.agent.compacted_info().unwrap();
    assert_eq!((info.times, info.messages), (1, 0));

    // The next turn sends the same head; a resumed session too.
    f.script.steps.lock().unwrap().push_back(say("ok"));
    f.turn("next", &no_questions()).await;
    let requests = f.requests();
    let next = requests.last().unwrap();
    assert_eq!(first_text(&next.messages[0]), head);
    let mut resumed = Fixture::new(Vec::new());
    let saved = records.lock().unwrap().clone();
    assert!(resumed.agent.restore(saved, 2, None).is_empty());
    let settings = crate::config::HistorySettings::default();
    assert_eq!(
        resumed.agent.history().for_request(&settings),
        f.agent.history().for_request(&settings)
    );
    assert_eq!(resumed.agent.compacted_info(), f.agent.compacted_info());
    // A record that does not fit is left out with a notice.
    let mut broken = Fixture::new(Vec::new());
    let problems = broken.agent.restore(
        vec![
            Record::Message(Message::user("a")),
            Record::Compacted(c.clone()),
        ],
        1,
        None,
    );
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(broken.agent.history().compaction().is_none());
}

#[tokio::test]
async fn compact_shortens_an_idle_session() {
    let mut f = Fixture::new(vec![say("one"), say("two")]);
    f.turn("first", &no_questions()).await;
    f.turn("second", &no_questions()).await;
    f.script.steps.lock().unwrap().push_back(say("SUMMARY"));
    let (sink, mut rx) = EventSink::channel();
    assert!(f.agent.can_compact());
    let done = f
        .agent
        .compact_now(
            Some("keep the plan".into()),
            &sink,
            CancellationToken::new(),
        )
        .await;
    assert!(done);
    let mut events = Vec::new();
    while let Ok(e) = rx.try_recv() {
        events.push(e);
    }
    // No turn: working, then idle, without `turn_end`.
    assert_eq!(
        events.first(),
        Some(&SessionEvent::State {
            state: State::Working
        })
    );
    assert_eq!(
        events.last(),
        Some(&SessionEvent::State { state: State::Idle })
    );
    assert!(!events.iter().any(|e| matches!(e, SessionEvent::TurnEnd(_))));
    assert_eq!(compactions(&events), [(CompactReason::User, 1)]);
    // The hint goes with the request.
    let requests = f.requests();
    let summary = requests.last().unwrap();
    assert_eq!(summary.messages[..3], requests[1].messages[..]);
    assert_eq!(summary.messages.len(), 5);
    let ask = last_text(summary.messages.last().unwrap());
    assert!(ask.starts_with(PROMPT_START));
    assert!(ask.ends_with("[The user adds for this summary: keep the plan]"));
    // The user's own messages stay word for word.
    let head = &f.agent.history().compaction().unwrap().head;
    assert!(head.contains("<user_messages>\n<message>\nfirst\n</message>\n</user_messages>"));
}

#[tokio::test]
async fn a_failed_summary_leaves_the_history_as_it_was() {
    let empty = Step::Events(done(StopReason::EndTurn));
    let auth = Step::Events(vec![Err(ProviderError::new(ErrorKind::Auth, "bad key"))]);
    for (step, notice) in [
        (
            empty,
            "could not shorten the conversation: the model gave an empty answer",
        ),
        (auth, "could not shorten the conversation: bad key"),
        (Step::Hang(Vec::new()), "shortening cancelled"),
    ] {
        let mut f = Fixture::new(vec![say("one"), say("two"), step]);
        f.turn("first", &no_questions()).await;
        f.turn("second", &no_questions()).await;
        let before = f.agent.history().clone();
        let (sink, mut rx) = EventSink::channel();
        let cancel = CancellationToken::new();
        let token = cancel.clone();
        let (done, ()) = tokio::join!(f.agent.compact_now(None, &sink, cancel), async move {
            tokio::time::sleep(Duration::from_millis(50)).await;
            token.cancel();
        });
        assert!(!done, "{notice}");
        let mut events = Vec::new();
        while let Ok(e) = rx.try_recv() {
            events.push(e);
        }
        assert_eq!(notices(&events), [notice]);
        assert_eq!(f.agent.history(), &before);
        assert!(compactions(&events).is_empty());
    }
}

#[tokio::test]
async fn the_summary_runs_no_tools_and_hides_secrets() {
    let mut events = vec![text(&format!("SUMMARY with {TEST_SECRET}"))];
    events.extend(call(
        "x1",
        "write_file",
        json!({"path": "x", "content": "x"}),
    ));
    events.extend(done(StopReason::ToolUse));
    let mut f = Fixture::new(vec![say("one"), say("two"), Step::Events(events)]);
    f.turn("first", &no_questions()).await;
    f.turn("second", &no_questions()).await;
    let (sink, mut rx) = EventSink::channel();
    assert!(
        f.agent
            .compact_now(None, &sink, CancellationToken::new())
            .await
    );
    let mut events = Vec::new();
    while let Ok(e) = rx.try_recv() {
        events.push(e);
    }
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, SessionEvent::ToolCall(_)))
    );
    assert!(!f.root.join("x").exists());
    let summary = events
        .iter()
        .find_map(|e| match e {
            SessionEvent::Compacted { summary, .. } => Some(summary.clone()),
            _ => None,
        })
        .unwrap();
    assert!(summary.starts_with("SUMMARY with "), "{summary}");
    assert!(!summary.contains(TEST_SECRET));
    assert!(
        !f.agent
            .history()
            .compaction()
            .unwrap()
            .head
            .contains(TEST_SECRET)
    );
}

#[tokio::test]
async fn a_request_that_is_too_long_is_shortened_and_sent_again_once() {
    let mut f = Fixture::new(vec![
        read_call("c1"),
        too_long(),
        say("SUMMARY"),
        say("done"),
    ]);
    let (end, events) = f.turn("task", &no_questions()).await;
    assert_eq!(end.reason, EndReason::Done);
    assert_eq!(compactions(&events), [(CompactReason::TooLong, 0)]);
    let requests = f.requests();
    assert_eq!(requests.len(), 4);
    assert!(first_text(&requests[3].messages[0]).starts_with(FIXED_LINE));

    // Too long again: the turn fails, after one try.
    let mut f = Fixture::new(vec![
        read_call("c1"),
        too_long(),
        say("SUMMARY"),
        too_long(),
    ]);
    let (end, events) = f.turn("task", &no_questions()).await;
    assert_eq!(end.reason, EndReason::Failed);
    assert_eq!(compactions(&events).len(), 1);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, SessionEvent::Error { message } if message.contains("/compact")))
    );
}

#[tokio::test]
async fn compact_false_only_shortens_on_request() {
    let mut f = Fixture::new(vec![
        calls_counted(&[("c1", "list_files", json!({}))], 170_000),
        too_long(),
    ]);
    f.agent
        .set_history_settings(crate::config::HistorySettings {
            compact: false,
            ..crate::config::HistorySettings::default()
        });
    let (end, events) = f.turn("task", &no_questions()).await;
    assert_eq!(end.reason, EndReason::Failed);
    assert!(compactions(&events).is_empty());
    assert_eq!(f.requests().len(), 2);
}

#[tokio::test]
async fn a_large_newest_exchange_is_not_shortened_again_and_again() {
    let mut f = Fixture::new(vec![
        plain("", &[("c1", "read_file", json!({"path": "big.txt"}))]),
        plain("SUMMARY", &[]),
        plain("", &[("c2", "list_files", json!({}))]),
        plain("done", &[]),
    ]);
    let fixed = fixed_tokens(&mut f);
    set_window(&f, "test/m", 2 * (fixed + 2_000));
    // Its result alone passes the threshold, so the cut cannot free much.
    let chars = 4 * (fixed + 6_000);
    let lines = usize::try_from(chars / 100 + 1).unwrap();
    f.write("big.txt", &format!("{}\n", "y".repeat(99)).repeat(lines));
    let (end, events) = f.turn("task", &no_questions()).await;
    assert_eq!(end.reason, EndReason::Done);
    assert_eq!(compactions(&events).len(), 1);
    assert_eq!(f.requests().len(), 4);
}

#[tokio::test]
async fn a_smaller_model_shortens_at_its_next_request() {
    let mut f = Fixture::new(vec![say("one")]);
    f.turn("first", &no_questions()).await;
    // The count of the larger model is not used for the new one.
    let fixed = fixed_tokens(&mut f);
    set_window(&f, "test/small", fixed + 500);
    f.script
        .steps
        .lock()
        .unwrap()
        .extend([say("SUMMARY"), say("two")]);
    let (end, events) = f.turn("second", &no_questions()).await;
    assert_eq!(end.reason, EndReason::Done);
    assert_eq!(compactions(&events), [(CompactReason::Size, 1)]);
    // The cut is before an answer: the head is a message of its own.
    let requests = f.requests();
    let last = requests.last().unwrap();
    assert!(first_text(&last.messages[0]).starts_with(FIXED_LINE));
    assert_eq!(last.messages[0].content.len(), 1);
    assert_eq!(last.messages[1].role, Role::Assistant);
    assert_eq!(first_text(&last.messages[2]), "second");
}
