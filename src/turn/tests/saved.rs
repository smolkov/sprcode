//! Saved "always" answers (RFC 0064): saving from a question, another
//! running session that stops asking, rules too wide to save, a file that
//! cannot be written.

use crate::permissions::saved::{self, SavedRules, Scope};

use super::*;

/// The fixture with saved rules in `file`.
fn with_saved(steps: Vec<Step>, file: &std::path::Path) -> Fixture {
    let mut f = Fixture::new(steps);
    f.agent.env.saved = Arc::new(SavedRules::new(Some(file.to_path_buf()), &f.root, None));
    f
}

fn run(id: &str) -> Step {
    calls(&[(id, "run_command", json!({"command": "true"}))])
}

#[tokio::test]
async fn a_saved_rule_holds_in_running_sessions_until_it_is_removed() {
    let config = tempfile::tempdir().unwrap();
    let file = config.path().join(saved::FILE_NAME);
    // A session that runs already, in another workspace.
    let mut other = with_saved(vec![run("o1"), say("ok"), run("o2"), say("ok")], &file);
    let mut f = with_saved(
        vec![
            calls(&[
                ("c1", "run_command", json!({"command": "true"})),
                ("c2", "run_command", json!({"command": "true"})),
            ]),
            say("done"),
        ],
        &file,
    );
    let asker = TestAsker::answers(vec![Answer::AllowAlways {
        rules: vec!["run_command(true)".into()],
        save: Some(Scope::Everywhere),
    }]);
    let (end, events) = f.turn("run", &asker).await;
    assert_eq!(end.reason, EndReason::Done);
    // Asked once: the second call is allowed by the saved rule.
    assert_eq!(asker.asked().len(), 1);
    assert_eq!(last_results(&f)[1], ("exit code 0".into(), false));
    assert!(
        notices(&events).contains(&"saved for everywhere: allow run_command(true)".to_owned()),
        "{:?}",
        notices(&events)
    );
    // Not a session rule: removing it from the file removes it.
    assert!(f.agent.env().session.rules().is_empty());
    let entries = saved::read(&file).unwrap().unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].allow.as_deref(), Some("run_command(true)"));
    assert_eq!(entries[0].workspace, None);

    // The other session does not ask any more.
    other.turn("run", &no_questions()).await;
    assert_eq!(last_results(&other)[0], ("exit code 0".into(), false));

    // Removed: it asks again at its next call.
    saved::remove(&file, "run_command(true)", None).unwrap();
    let asker = TestAsker::answers(vec![Answer::Allow]);
    other.turn("run", &asker).await;
    assert_eq!(asker.asked().len(), 1);
}

#[tokio::test]
async fn a_rule_saved_for_the_workspace_names_it() {
    let config = tempfile::tempdir().unwrap();
    let file = config.path().join(saved::FILE_NAME);
    let mut f = with_saved(
        vec![
            calls(&[("c1", "write_file", json!({"path": "a.txt", "content": "a"}))]),
            say("done"),
        ],
        &file,
    );
    let asker = TestAsker::answers(vec![
        // A path rule is for one workspace only.
        Answer::AllowAlways {
            rules: vec!["write_file(./a.txt)".into()],
            save: Some(Scope::Everywhere),
        },
        Answer::AllowAlways {
            rules: vec!["write_file(./a.txt)".into()],
            save: Some(Scope::Workspace),
        },
    ]);
    f.turn("write", &asker).await;
    let rejected = asker.rejected();
    assert_eq!(rejected.len(), 1);
    assert!(rejected[0].contains("names paths"), "{rejected:?}");
    let entries = saved::read(&file).unwrap().unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].workspace.as_deref(), Some(f.root.as_path()));
    assert_eq!(entries[0].added, crate::clock::today());
}

#[tokio::test]
async fn too_wide_rules_are_not_saved() {
    let config = tempfile::tempdir().unwrap();
    let file = config.path().join(saved::FILE_NAME);
    let mut f = with_saved(
        vec![
            calls(&[("c1", "run_command", json!({"command": "perl -e 1"}))]),
            say("done"),
        ],
        &file,
    );
    let asker = TestAsker::answers(vec![
        Answer::AllowAlways {
            rules: vec!["run_command(perl)".into()],
            save: Some(Scope::Workspace),
        },
        Answer::AllowAlways {
            rules: vec!["run_command".into()],
            save: Some(Scope::Workspace),
        },
        // The same rule for this session is fine.
        Answer::AllowAlways {
            rules: vec!["run_command(perl)".into()],
            save: None,
        },
    ]);
    f.turn("run", &asker).await;
    let rejected = asker.rejected();
    assert_eq!(rejected.len(), 2, "{rejected:?}");
    assert!(
        rejected
            .iter()
            .all(|r| r.contains("too wide to save; keep it for this session")),
        "{rejected:?}"
    );
    assert!(!file.exists());
    assert_eq!(f.agent.env().session.rules().len(), 1);
}

#[tokio::test]
async fn nothing_is_saved_with_saved_rules_off() {
    let mut f = Fixture::new(vec![run("c1"), say("done")]);
    let asker = TestAsker::answers(vec![
        Answer::AllowAlways {
            rules: vec!["run_command(true)".into()],
            save: Some(Scope::Workspace),
        },
        Answer::Allow,
    ]);
    f.turn("run", &asker).await;
    assert_eq!(
        asker.rejected(),
        ["saved rules are off (permissions.saved = false)"]
    );
}

#[tokio::test]
async fn a_file_that_cannot_be_written_keeps_the_rule_for_the_session() {
    let config = tempfile::tempdir().unwrap();
    // A file where the directory should be.
    let blocker = config.path().join("sprcode");
    fs::write(&blocker, "").unwrap();
    let file = blocker.join(saved::FILE_NAME);
    let mut f = with_saved(
        vec![
            calls(&[
                ("c1", "run_command", json!({"command": "true"})),
                ("c2", "run_command", json!({"command": "true"})),
            ]),
            say("done"),
        ],
        &file,
    );
    let asker = TestAsker::answers(vec![Answer::AllowAlways {
        rules: vec!["run_command(true)".into()],
        save: Some(Scope::Workspace),
    }]);
    let (_, events) = f.turn("run", &asker).await;
    assert_eq!(asker.asked().len(), 1);
    assert_eq!(f.agent.env().session.rules().len(), 1);
    let notice = notices(&events)
        .into_iter()
        .find(|n| n.starts_with("not saved: "))
        .unwrap();
    assert!(
        notice.ends_with("; for this session only: allow run_command(true)"),
        "{notice}"
    );
}
