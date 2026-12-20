//! The `todo` tool (RFC 0046).

use super::*;
use crate::tools::todo::{Task, TaskState};

fn list() -> Value {
    json!({"items": [
        {"text": "Read the parser", "state": "done"},
        {"text": "Fix the bug", "state": "active"},
        {"text": "Run the tests", "state": "pending"}
    ]})
}

#[tokio::test]
async fn todo_sends_the_list_and_gives_the_counts() {
    let mut f = Fixture::new(vec![
        calls(&[("c1", "todo", list())]),
        calls(&[(
            "c2",
            "todo",
            json!({"items": [{"text": "a", "state": "active"}, {"text": "b", "state": "active"}]}),
        )]),
        say("done"),
    ]);
    let (_, events) = f.turn("go", &no_questions()).await;
    let lists: Vec<&Vec<Task>> = events
        .iter()
        .filter_map(|e| match e {
            SessionEvent::TodoChanged { items } => Some(items),
            _ => None,
        })
        .collect();
    assert_eq!(lists.len(), 1, "a wrong list sends nothing");
    assert_eq!(lists[0].len(), 3);
    assert_eq!(lists[0][1].state, TaskState::Active);
    assert_eq!(crate::events::last_tasks(&events), *lists[0]);
    assert_eq!(
        final_states(&events),
        [
            ("c1".into(), CallState::Done),
            ("c2".into(), CallState::Error)
        ]
    );
    let messages = f.messages();
    let first = messages
        .iter()
        .find(|m| m.role == Role::User && !results(m).is_empty())
        .unwrap();
    assert_eq!(
        results(first),
        [("ok: 1 done, 1 active, 1 pending".to_owned(), false)]
    );
    assert_eq!(
        last_results(&f),
        [(
            "item 2: only one item may be active; mark the others pending or done".to_owned(),
            true
        )]
    );
}

#[tokio::test]
async fn todo_deny_leaves_the_tool_out() {
    let mut f = Fixture::new(vec![calls(&[("c1", "todo", list())]), say("ok")]);
    f.agent.env.permissions = Arc::new(parse_for_test("[permissions]\ntodo = \"deny\"\n", None));
    let (_, events) = f.turn("go", &no_questions()).await;
    assert!(f.requests()[0].tools.iter().all(|t| t.name != "todo"));
    assert_eq!(final_states(&events), [("c1".into(), CallState::Denied)]);
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, SessionEvent::TodoChanged { .. }))
    );
}

/// The notes about open items in the user messages of the last request.
fn notes(f: &Fixture) -> Vec<String> {
    let requests = f.requests();
    let messages = &requests.last().unwrap().messages;
    messages
        .iter()
        .flat_map(|m| &m.content)
        .filter_map(|b| match b {
            Block::Text { text } if text.starts_with("[sprcode: your task list") => {
                Some(text.clone())
            }
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn open_items_are_noted_with_the_next_message() {
    let wrong = json!({"items": [{"text": "", "state": "done"}]});
    let done = json!({"items": [{"text": "Read the parser", "state": "done"}]});
    let mut f = Fixture::new(vec![
        calls(&[("c1", "todo", list())]),
        calls(&[("c2", "todo", wrong)]),
        say("stopped early"),
        calls(&[("c3", "todo", done)]),
        say("ok"),
        say("bye"),
    ]);
    f.turn("go", &no_questions()).await;
    assert!(notes(&f).is_empty());
    let before = f.requests().last().unwrap().messages.clone();

    let (_, events) = f.turn("something else", &no_questions()).await;
    let noted = notes(&f);
    assert_eq!(noted.len(), 1);
    assert!(
        noted[0].contains("2 open items of 3, active: \"Fix the bug\""),
        "{noted:?}"
    );
    // The user's message comes first; clients see only that.
    let request = &f.requests()[3].messages;
    assert_eq!(request[..before.len()], before[..], "the prefix stays");
    assert_eq!(
        request.last().unwrap().content,
        [
            Block::Text {
                text: "something else".into()
            },
            Block::Text {
                text: noted[0].clone()
            }
        ]
    );
    assert!(
        events.iter().any(
            |e| matches!(e, SessionEvent::UserMessage { text, .. } if text == "something else")
        )
    );

    // Everything is done: no second note; the first stays in the history.
    f.turn("bye", &no_questions()).await;
    assert_eq!(notes(&f), noted);
}

#[tokio::test]
async fn no_note_without_the_tool_and_after_a_rewind() {
    let mut f = Fixture::new(vec![
        calls(&[("c1", "todo", list())]),
        say("ok"),
        say("ok"),
        say("ok"),
    ]);
    f.turn("go", &no_questions()).await;
    let allowed = f.agent.env.permissions.clone();
    f.agent.env.permissions = Arc::new(parse_for_test("[permissions]\ntodo = \"deny\"\n", None));
    f.turn("next", &no_questions()).await;
    assert!(notes(&f).is_empty());

    f.agent.env.permissions = allowed;
    f.agent.rewind(Vec::new(), None);
    f.turn("again", &no_questions()).await;
    assert!(notes(&f).is_empty());
}
