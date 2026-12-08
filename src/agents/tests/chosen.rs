//! The chosen agent of a session.

use super::*;

fn chosen_with_rules() -> Chosen {
    let p = places();
    agent_file(
        &p.user_dir(),
        "dev",
        "description: D\nmodel: local/qwen\nsprcode:\n  permissions:\n    edit_file: allow\n    run_command: ask\n    allow:\n      run_command: [\"cargo test\"]\n    deny:\n      run_command: [\"git push\"]",
        "Build things.",
    );
    get(&p.find(), "dev").chosen()
}

#[test]
fn chosen_keeps_what_was_read() {
    let c = chosen_with_rules();
    assert_eq!(c.name, "dev");
    assert_eq!(c.source, Source::User);
    assert_eq!(c.text, "Build things.");
    assert_eq!(c.model.as_deref(), Some("local/qwen"));
    assert_eq!(c.rules.len(), 2);
    assert_eq!(c.rules[0].pattern.as_deref(), Some("cargo test"));
    assert_eq!(c.rules[0].line, Some(9));
    let (rules, problems) = c.parsed_rules(None);
    assert!(problems.is_empty());
    assert_eq!(
        rules.iter().map(ToString::to_string).collect::<Vec<_>>(),
        [
            "allow run_command(cargo test)",
            "deny run_command(git push)"
        ]
    );
    assert_eq!(rules[1].source.to_string(), "agent dev, dev.md:11");
    assert_eq!(
        c.widening(),
        ["allow run_command(cargo test)", "edit_file = allow"]
    );
    // Saved and read back the same.
    let json = serde_json::to_string(&c).unwrap();
    assert_eq!(serde_json::from_str::<Chosen>(&json).unwrap(), c);
}

#[test]
fn an_imported_agent_only_tightens() {
    let (c, dropped) = chosen_with_rules().imported();
    assert_eq!(dropped, 2);
    assert!(c.imported && !c.trusted());
    assert_eq!(c.rules.len(), 1);
    assert_eq!(c.defaults.len(), 1);
    assert!(c.widening().is_empty());
    // Even an allow rule put back into the file is not used.
    let mut forged = c.clone();
    forged.rules.push(SavedRule {
        action: Action::Allow,
        tool: "run_command".into(),
        pattern: None,
        line: None,
    });
    let (rules, _) = forged.parsed_rules(None);
    assert!(rules.iter().all(|r| r.action != Action::Allow));
}

#[test]
fn the_build_agent_and_a_saved_event_without_fields() {
    let build = Chosen::build();
    assert_eq!(build.name, "build");
    let json = serde_json::to_string(&build).unwrap();
    assert_eq!(json, r#"{"name":"build","source":"built-in"}"#);
    assert_eq!(serde_json::from_str::<Chosen>(&json).unwrap(), build);
}

/// The key `codeagent:` of agent files before 1.2.0 is no longer read, but
/// warned about: its rules would otherwise stop silently (RFC 0051).
#[test]
fn the_old_codeagent_key_is_only_warned_about() {
    let p = places();
    agent_file(
        &p.user_dir(),
        "dev",
        "description: D\ncodeagent:\n  permissions:\n    deny:\n      run_command: [\"git push\"]",
        "",
    );
    let found = p.find();
    let dev = get(&found, "dev");
    assert!(rules(dev).is_empty(), "{:?}", rules(dev));
    assert_eq!(
        dev.warnings,
        ["~/.config/opencode/agents/dev.md:3: codeagent: is no longer read; rename it to sprcode:"]
    );
}
