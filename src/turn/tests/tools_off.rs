//! `[tools] disabled` (RFC 0067).

use super::*;
use crate::agents::{Applied, Chosen};

fn turn_off(f: &mut Fixture, names: &[&str]) {
    f.agent.env.tools_off = Arc::new(names.iter().map(|n| (*n).to_owned()).collect());
}

fn offered(f: &Fixture) -> Vec<String> {
    f.agent.tool_specs().into_iter().map(|s| s.name).collect()
}

#[tokio::test]
async fn disabled_tools_are_not_offered_and_do_not_run() {
    let mut f = Fixture::new(vec![
        calls(&[
            ("c1", "write_file", json!({"path": "a.txt", "content": "a"})),
            ("c2", "todo", json!({"items": []})),
            ("c3", "nothing", json!({})),
        ]),
        say("ok"),
    ]);
    let before = offered(&f);
    turn_off(&mut f, &["write_file", "todo", "ask_user"]);
    let mut expected = before.clone();
    expected.retain(|n| !["write_file", "todo", "ask_user"].contains(&n.as_str()));
    assert_eq!(expected.len(), before.len() - 3, "{before:?}");
    // The fixture asks for writes: no question may come.
    let (_, events) = f.turn("go", &no_questions()).await;
    let sent: Vec<String> = f.requests()[0]
        .tools
        .iter()
        .map(|t| t.name.clone())
        .collect();
    assert_eq!(sent, expected);
    assert!(!f.root.join("a.txt").exists());
    let r = last_results(&f);
    assert_eq!(
        r[0],
        (
            "write_file is not available: turned off in the configuration".into(),
            true
        )
    );
    assert_eq!(
        r[1].0,
        "todo is not available: turned off in the configuration"
    );
    assert!(r[2].0.starts_with("unknown tool `nothing`"), "{r:?}");
    assert!(
        r[2].0.contains("edit_file") && !r[2].0.contains("write_file"),
        "{r:?}"
    );
    let states = final_states(&events);
    assert_eq!(states[0], ("c1".into(), CallState::Denied));
    assert_eq!(states[1], ("c2".into(), CallState::Denied));
}

#[tokio::test]
async fn an_agent_leaves_out_more_and_turns_nothing_on() {
    let mut f = Fixture::new(vec![
        calls(&[
            ("c1", "edit_file", json!({})),
            ("c2", "fetch_url", json!({})),
        ]),
        say("ok"),
    ]);
    turn_off(&mut f, &["edit_file"]);
    let (applied, problems) = Applied::new(
        Chosen {
            name: "dev".into(),
            tools: vec!["edit_file".into(), "fetch_url".into()],
            ..Chosen::build()
        },
        None,
    );
    assert!(problems.is_empty(), "{problems:?}");
    f.agent.agent().set(Some(applied));
    f.turn("go", &no_questions()).await;
    let names = offered(&f);
    assert!(!names.iter().any(|n| n == "edit_file" || n == "fetch_url"));
    let r = last_results(&f);
    assert_eq!(
        r[0].0,
        "edit_file is not available: turned off in the configuration"
    );
    assert_eq!(
        r[1].0,
        "fetch_url is not available: the agent dev does not use it"
    );
    // Without the agent, the configuration still holds.
    f.agent.agent().set(None);
    f.agent.system();
    let names = offered(&f);
    assert!(!names.iter().any(|n| n == "edit_file"));
    assert!(names.iter().any(|n| n == "fetch_url"));
}
