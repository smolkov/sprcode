//! Project instructions in the system prompt (RFC 0038): read per turn,
//! the event, the rules, the place in the prompt.

use super::*;
use crate::context::instructions::{Change, FileInfo, Places, Source};

/// A fixture that reads the instructions of its workspace, and of
/// `<tmp>/config` as the user's directory.
fn fixture(steps: Vec<Step>) -> Fixture {
    let mut f = Fixture::new(steps);
    let user = f._tmp.path().join("config");
    fs::create_dir_all(&user).unwrap();
    f.agent.instructions_places = Some(Places {
        workspace: f.root.clone(),
        user: Some((user, "~/.config/sprcode".into())),
    });
    f
}

fn events_of(events: &[SessionEvent]) -> Vec<(Vec<FileInfo>, Vec<String>)> {
    events
        .iter()
        .filter_map(|e| match e {
            SessionEvent::Instructions { files, removed } => Some((files.clone(), removed.clone())),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn without_files_the_prompt_is_the_same() {
    let mut f = fixture(vec![say("ok")]);
    let plain = f.agent.system().to_owned();
    let (_, events) = f.turn("go", &no_questions()).await;
    assert!(events_of(&events).is_empty());
    assert_eq!(f.requests()[0].system, plain);
    assert!(!plain.contains("<instructions"));
}

#[tokio::test]
async fn the_files_go_into_the_prompt_with_one_event() {
    let mut f = fixture(vec![say("ok"), say("ok"), say("ok"), say("ok")]);
    fs::write(
        f._tmp.path().join("config/AGENTS.md"),
        "Answer in German.\n",
    )
    .unwrap();
    f.write("AGENTS.md", "Run cargo test.\n");
    let (_, events) = f.turn("go", &no_questions()).await;
    let system = &f.requests()[0].system;
    let user = system
        .find("<instructions source=\"user\" file=\"~/.config/sprcode/AGENTS.md\">\nAnswer in German.\n</instructions>")
        .unwrap_or_else(|| panic!("{system}"));
    let project = system
        .find("<instructions source=\"project\" file=\"AGENTS.md\">\nRun cargo test.\n</instructions>")
        .unwrap();
    assert!(user < project);
    let seen = events_of(&events);
    assert_eq!(seen.len(), 1);
    let files: Vec<_> = seen[0].0.iter().map(|i| (i.source, i.change)).collect();
    assert_eq!(
        files,
        [
            (Source::User, Change::Added),
            (Source::Project, Change::Added)
        ]
    );

    // Unchanged: no event, the same prompt, so the cache keeps working.
    let (_, events) = f.turn("again", &no_questions()).await;
    assert!(events_of(&events).is_empty());
    assert_eq!(f.requests()[1].system, f.requests()[0].system);

    // Changed: the next turn has the new text and says so.
    f.write("AGENTS.md", "Run cargo test --all.\n");
    let (_, events) = f.turn("more", &no_questions()).await;
    assert!(f.requests()[2].system.contains("Run cargo test --all."));
    let seen = events_of(&events);
    assert_eq!(seen[0].0[1].change, Change::Changed);
    assert_eq!(seen[0].0[0].change, Change::Same);

    // Removed: an event names it, the prompt loses it.
    fs::remove_file(f.root.join("AGENTS.md")).unwrap();
    let (_, events) = f.turn("last", &no_questions()).await;
    assert!(!f.requests()[3].system.contains("Run cargo test"));
    assert_eq!(events_of(&events)[0].1, ["AGENTS.md"]);
}

#[tokio::test]
async fn a_change_during_the_turn_waits_for_the_next() {
    let mut f = fixture(vec![
        calls(&[(
            "c1",
            "write_file",
            json!({"path": "AGENTS.md", "content": "new rules\n", "overwrite": true}),
        )]),
        say("done"),
        say("ok"),
    ]);
    f.agent.env.permissions = Arc::new(parse_for_test(
        "[permissions.allow]\nwrite_file = [\"AGENTS.md\"]\n",
        None,
    ));
    f.write("AGENTS.md", "old rules\n");
    f.turn("edit the rules", &no_questions()).await;
    assert!(!last_results(&f)[0].1, "{:?}", last_results(&f));
    let requests = f.requests();
    assert!(requests[1].system.contains("old rules"));
    assert_eq!(requests[0].system, requests[1].system);
    f.turn("go on", &no_questions()).await;
    assert!(f.requests()[2].system.contains("new rules"));
}

#[tokio::test]
async fn a_file_the_rules_ask_for_is_left_out() {
    let mut f = fixture(vec![say("ok")]);
    f.agent.env.permissions = Arc::new(parse_for_test(
        "[permissions.ask]\nread_file = [\"AGENTS.md\"]\n",
        None,
    ));
    f.write("AGENTS.md", "rules\n");
    f.write("CLAUDE.md", "not tried\n");
    let (_, events) = f.turn("go", &no_questions()).await;
    assert!(!f.requests()[0].system.contains("<instructions"));
    assert!(events_of(&events).is_empty());
    let state = f.agent.instructions().get();
    assert_eq!(state.left_out.len(), 1);
    assert!(
        state.left_out[0].reason.starts_with("asks by rule ("),
        "{:?}",
        state.left_out
    );
}

#[tokio::test]
async fn off_reads_nothing() {
    let mut f = fixture(vec![say("ok")]);
    f.agent.instructions_places = None;
    f.write("AGENTS.md", "rules\n");
    let (_, events) = f.turn("go", &no_questions()).await;
    assert!(events_of(&events).is_empty());
    assert!(!f.requests()[0].system.contains("<instructions"));
    assert!(!f.agent.instructions().get().on);
}

#[tokio::test]
async fn a_resumed_session_says_nothing_for_the_same_files() {
    let mut f = fixture(vec![say("ok"), say("ok")]);
    f.write("AGENTS.md", "rules\n");
    let (_, events) = f.turn("go", &no_questions()).await;
    let files = events_of(&events).remove(0).0;
    let mut g = fixture(vec![say("ok")]);
    g.write("AGENTS.md", "rules\n");
    g.agent.set_instructions_seen(files);
    let (_, events) = g.turn("go", &no_questions()).await;
    assert!(events_of(&events).is_empty());
    assert!(g.requests()[0].system.contains("rules"));
}

#[tokio::test]
async fn secrets_are_hidden_and_the_order_is_instructions_agent_skills() {
    let mut f = fixture(vec![say("ok")]);
    f.write("AGENTS.md", &format!("Token: {TEST_SECRET}\n"));
    f.agent.agent().set(Some(
        crate::agents::Applied::new(
            crate::agents::Chosen {
                name: "analyst".into(),
                text: "Analyse.".into(),
                ..crate::agents::Chosen::build()
            },
            None,
        )
        .0,
    ));
    f.agent.skills().set(vec![crate::skills::Active {
        name: "pdf".into(),
        dir: "/nowhere/pdf".into(),
        text: "Do PDF.".into(),
    }]);
    f.turn("go", &no_questions()).await;
    let system = &f.requests()[0].system;
    assert!(!system.contains(TEST_SECRET));
    let ins = system.find("<instructions source=\"project\"").unwrap();
    let agent = system.find("<agent name=\"analyst\"").unwrap();
    let skills = system.find("<skill name=\"pdf\"").unwrap();
    assert!(ins < agent && agent < skills, "{system}");
    assert!(!f.agent.instructions().get().text.contains(TEST_SECRET));
}

#[tokio::test]
async fn a_small_window_cuts_the_file() {
    let mut f = fixture(vec![say("ok")]);
    let (provider, mut model) = f.agent.model().get();
    model.context_window = 100;
    f.agent.model().set(provider, model, "test/small".into());
    f.write("AGENTS.md", &"x".repeat(100));
    let (_, events) = f.turn("go", &no_questions()).await;
    let info = &events_of(&events)[0].0[0];
    assert!(info.cut);
    assert_eq!(info.chars, 40);
    assert!(
        f.requests()[0]
            .system
            .contains("[cut at 40 characters; read the rest with read_file]")
    );
}
