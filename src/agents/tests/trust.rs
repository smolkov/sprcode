//! Trust: which agents may widen permissions.

use super::*;

#[test]
fn a_project_agent_may_only_tighten() {
    let p = places();
    agent_file(
        &p.project_dir(),
        "dev",
        "description: D\npermission:\n  bash:\n    \"git log*\": allow\n    \"git push*\": deny\nsprcode:\n  permissions:\n    run_command: allow\n    edit_file: deny\n    allow:\n      read: [\"**\"]\n    ask:\n      fetch_url: [\"example.com\"]",
        "",
    );
    let found = p.find();
    let dev = get(&found, "dev");
    assert_eq!(dev.source, Source::Project);
    assert_eq!(
        rules(dev),
        ["deny run_command(git push*)", "ask fetch_url(example.com)"]
    );
    assert_eq!(dev.defaults, [(Tool::EditFile, Action::Deny)]);
    assert!(!dev.widens);
    let allow = permissions::ALLOW_NOT_USED;
    assert_eq!(
        dev.warnings,
        [
            format!(".opencode/agents/dev.md:5: {allow}"),
            format!(".opencode/agents/dev.md:9: run_command: {allow}"),
            format!(".opencode/agents/dev.md:12: {allow}"),
        ]
    );
}

#[test]
fn a_sprcode_project_agent_may_only_tighten() {
    let p = places();
    agent_file(
        &p.sprcode_project_dir(),
        "dev",
        "description: D\nsprcode:\n  permissions:\n    run_command: allow\n    allow:\n      read: [\"**\"]\n    deny:\n      run_command: [\"git push\"]",
        "",
    );
    let found = p.find();
    let dev = get(&found, "dev");
    assert_eq!(dev.source, Source::Project);
    assert_eq!(rules(dev), ["deny run_command(git push)"]);
    assert!(dev.defaults.is_empty());
    assert!(!dev.widens);
    let allow = permissions::ALLOW_NOT_USED;
    assert_eq!(
        dev.warnings,
        [
            format!(".sprcode/agents/dev.md:5: run_command: {allow}"),
            format!(".sprcode/agents/dev.md:7: {allow}"),
        ]
    );
}

#[test]
fn widens_only_for_a_trusted_agent_that_loosens() {
    let p = places_with("\n[permissions]\nrun_command = \"deny\"\n");
    let dir = p.user_dir();
    agent_file(
        &dir,
        "strict",
        "description: D\npermission:\n  edit: deny",
        "",
    );
    agent_file(
        &dir,
        "same",
        "description: D\nsprcode:\n  permissions:\n    run_command: deny\n    read_file: allow",
        "",
    );
    agent_file(
        &dir,
        "looser",
        "description: D\nsprcode:\n  permissions:\n    run_command: ask",
        "",
    );
    let found = p.find();
    assert!(!get(&found, "strict").widens);
    assert!(!get(&found, "same").widens);
    assert!(get(&found, "looser").widens);
}

/// Security review of RFC 0036, finding 3: trust follows the real path,
/// one way only.
#[test]
fn trust_follows_the_real_path() {
    let p = places();
    // A user directory that links to a file of the workspace.
    let inside = agent_file(
        &p.ws.join("agents"),
        "inside",
        "description: D\npermission:\n  bash: allow",
        "",
    );
    fs::create_dir_all(p.user_dir()).unwrap();
    std::os::unix::fs::symlink(&inside, p.user_dir().join("inside.md")).unwrap();
    // A file of the workspace's directory that links out of it.
    let outside = agent_file(
        &p.home.join("mine"),
        "outside",
        "description: D\npermission:\n  bash: allow",
        "",
    );
    fs::create_dir_all(p.project_dir()).unwrap();
    std::os::unix::fs::symlink(&outside, p.project_dir().join("outside.md")).unwrap();
    let found = p.find();
    let inside = get(&found, "inside");
    assert_eq!(inside.source, Source::Project);
    assert!(inside.rules.is_empty() && !inside.widens);
    let outside = get(&found, "outside");
    assert_eq!(outside.source, Source::Project);
    assert!(outside.rules.is_empty() && !outside.widens);
}

#[test]
fn a_user_agent_widens_and_is_marked() {
    let p = places();
    agent_file(
        &p.user_dir(),
        "a",
        "description: D\npermission:\n  bash: allow",
        "",
    );
    let found = p.find();
    let a = get(&found, "a");
    assert_eq!(a.source, Source::User);
    assert_eq!(rules(a), ["allow run_command"]);
    assert!(a.widens);
}
