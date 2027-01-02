//! What a turn records for undo (RFC 0045).

use super::*;
use crate::session::snapshot::{Kind, MAX_FILE, Old, Snapshot, Snapshots, State as FileState};
use crate::tools::record::Recording;

/// The fixture with a snapshot begun, and its store.
fn recording(steps: Vec<Step>) -> (Fixture, Arc<Snapshots>) {
    let mut f = Fixture::new(steps);
    let store = Arc::new(Snapshots::new(&f._tmp.path().join("session"), None));
    f.agent.env.record = Recording::new(store.clone());
    store.begin(Snapshot::new(1, 0, 0, "go".into(), Vec::new(), 0));
    (f, store)
}

fn only(store: &Snapshots) -> Snapshot {
    let mut all = store.list();
    assert_eq!(all.len(), 1);
    all.remove(0)
}

fn write(id: &'static str, path: &str) -> (&'static str, &'static str, Value) {
    let arguments = json!({"path": path, "content": "new\n", "overwrite": true});
    (id, "write_file", arguments)
}

#[tokio::test]
async fn allowed_changes_are_recorded_and_denied_ones_not() {
    let (mut f, store) = recording(vec![
        calls(&[write("c1", "a.txt"), write("c2", "b.txt")]),
        // A command of the turn changes the file after the tool.
        calls(&[(
            "c3",
            "run_command",
            json!({"command": "echo formatted > a.txt"}),
        )]),
        say("ok"),
    ]);
    f.write("a.txt", "old\n");
    let asker = TestAsker::answers(vec![Answer::Allow, Answer::Deny, Answer::Allow]);
    f.turn("go", &asker).await;
    assert!(!f.root.join("b.txt").exists());
    let snapshot = only(&store);
    assert_eq!(snapshot.changes.len(), 1, "{snapshot:?}");
    let Kind::Write { old, new, end, .. } = &snapshot.changes[0].kind else {
        panic!("{snapshot:?}");
    };
    let Old::File { hash, .. } = old else {
        panic!("{old:?}");
    };
    assert_eq!(store.blob(hash).unwrap(), b"old\n");
    // What the formatter left is known, and is not what the tool wrote.
    let Some(FileState::File { hash: at_end }) = end else {
        panic!("{end:?}");
    };
    assert_eq!(fs::read(f.root.join("a.txt")).unwrap(), b"formatted\n");
    assert_ne!(new.as_ref(), Some(at_end));
}

#[tokio::test]
async fn a_cancelled_turn_has_its_end() {
    let (mut f, store) = recording(vec![calls(&[write("c1", "a.txt")]), Step::Hang(vec![])]);
    let cancel = CancellationToken::new();
    let stop = cancel.clone();
    let path = f.root.join("a.txt");
    let watch = tokio::spawn(async move {
        while !path.exists() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
        stop.cancel();
    });
    let asker = TestAsker::answers(vec![Answer::Allow]);
    let (end, _) = f.turn_with("go", &asker, cancel).await;
    watch.await.unwrap();
    assert_eq!(end.reason, EndReason::Cancelled);
    assert!(matches!(
        &only(&store).changes[0].kind,
        Kind::Write {
            old: Old::Missing,
            end: Some(FileState::File { .. }),
            ..
        }
    ));
}

#[tokio::test]
async fn the_question_says_what_cannot_be_undone() {
    let (mut f, _store) = recording(vec![
        calls(&[
            ("c1", "delete_file", json!({"path": "big"})),
            write("c2", "small"),
        ]),
        say("ok"),
    ]);
    let big = fs::File::create(f.root.join("big")).unwrap();
    big.set_len(MAX_FILE + 1).unwrap();
    f.write("small", "x");
    let asker = TestAsker::answers(vec![Answer::Deny, Answer::Deny]);
    f.turn("go", &asker).await;
    let said: Vec<Option<String>> = asker
        .asked()
        .iter()
        .map(|q| match &q.kind {
            QuestionKind::Permission(p) => p.not_undone.clone(),
            other => panic!("{other:?}"),
        })
        .collect();
    assert!(
        said[0].as_deref().is_some_and(|s| s.contains("8")),
        "{said:?}"
    );
    assert_eq!(said[1], None);
    let text = crate::text::render_question(&asker.asked()[0], "", true);
    assert!(text.contains("cannot be undone: "), "{text}");
}

/// RFC 0065: the user sees what a command changed, the model does not.
#[tokio::test]
async fn the_last_event_of_a_command_has_its_changes() {
    use crate::session::commands::Commands;
    use crate::session::worktree::Worktree;

    let run = |id, command: &str| (id, "run_command", json!({"command": command}));
    let mut f = Fixture::new(vec![
        calls(&[run("c1", "echo new > a.txt"), run("c2", "true")]),
        say("ok"),
    ]);
    f.write("a.txt", "old\n");
    let state = f._tmp.path().join("state");
    let tree = Worktree::new(&state, f.agent.env.workspace.root(), "s", Vec::new());
    let mut commands = Commands::new(tree.clone());
    commands.set_wait(std::time::Duration::from_secs(60));
    let store = Snapshots::new(&f._tmp.path().join("session"), None).with_recorder(tree, commands);
    let store = Arc::new(store);
    f.agent.env.record = Recording::new(store.clone());
    store.begin(Snapshot::new(1, 0, 0, "go".into(), Vec::new(), 0));
    let asker = TestAsker::answers(vec![Answer::Allow, Answer::Allow]);
    let (_, events) = f.turn("go", &asker).await;
    let found: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            SessionEvent::ToolCall(call) => Some((call.id.as_str(), call.state, &call.changes)),
            _ => None,
        })
        .filter(|(_, state, changes)| state.is_final() || changes.is_some())
        .collect();
    assert_eq!(found.len(), 2, "{found:?}");
    let changes = found[0].2.as_ref().unwrap();
    assert_eq!((found[0].0, found[0].1), ("c1", CallState::Done));
    assert_eq!(changes.files[0].path, "a.txt");
    assert_eq!(
        changes.files[0].diff.as_deref(),
        Some("@@ -1 +1 @@\n-old\n+new\n")
    );
    assert!(found[1].2.is_none());
    for (text, _) in last_results(&f) {
        assert!(!text.contains("a.txt") && !text.contains("new"), "{text}");
    }
}
