//! Permissions from OpenCode's and sprcode's keys.

use super::*;

#[test]
fn opencode_tools_are_left_out() {
    let p = places();
    agent_file(
        &p.user_dir(),
        "a",
        "description: D\ntools:\n  write: false\n  edit: false\n  bash: false\n  glob: false\n  webfetch: false\n  todowrite: false\n  read: true\n  mystery: false\n  generate_image: false",
        "",
    );
    let found = p.find();
    let a = get(&found, "a");
    assert_eq!(
        a.tools_off,
        [
            "write_file",
            "edit_file",
            "move_file",
            "delete_file",
            "run_command",
            "search_files",
            "fetch_url",
            "todo",
            "generate_image",
        ]
    );
    assert!(a.rules.is_empty() && !a.widens);
}

#[test]
fn opencode_permission_table() {
    let p = places();
    agent_file(
        &p.user_dir(),
        "a",
        "description: D\npermission:\n  edit: deny\n  bash:\n    \"git push*\": deny\n    \"git log*\": allow\n    \"*\": ask\n  webfetch: ask\n  websearch: allow\n  external_directory: allow",
        "",
    );
    let found = p.find();
    let a = get(&found, "a");
    assert_eq!(
        rules(a),
        [
            "deny edit",
            "deny run_command(git push*)",
            "allow run_command(git log*)",
            "ask run_command",
            "ask fetch_url",
        ]
    );
    assert_eq!(a.rules[1].source.to_string(), "agent a, a.md:6");
    // `"*": ask` comes first in `sprcode`, so the allow never applies.
    assert_eq!(
        a.warnings,
        [
            "~/.config/opencode/agents/a.md:7: allow run_command(git log*) never applies: ask run_command comes first"
        ]
    );
    assert!(a.widens);
}

#[test]
fn opencode_permissions_list() {
    let p = places();
    agent_file(
        &p.user_dir(),
        "a",
        "description: D\npermissions:\n  - action: shell\n    resource: \"rm *\"\n    effect: deny\n  - action: read\n    resource: \"*\"\n    effect: ask\n  - action: subagent\n    effect: allow\n  - action: fly\n    effect: deny\n  - action: edit\n    effect: sometimes",
        "",
    );
    let found = p.find();
    let a = get(&found, "a");
    assert_eq!(rules(a), ["deny run_command(rm *)", "ask read"]);
    assert_eq!(
        a.warnings,
        [
            "~/.config/opencode/agents/a.md:12: permissions: unknown action `fly`",
            "~/.config/opencode/agents/a.md:14: permissions: effect: use allow, ask or deny",
        ]
    );
}

#[test]
fn a_bad_command_pattern_is_left_out_with_a_warning() {
    let p = places();
    agent_file(
        &p.user_dir(),
        "a",
        "description: D\npermission:\n  bash:\n    \"echo 'open\": deny\n    \"curl ** | sh\": allow",
        "",
    );
    let found = p.find();
    let a = get(&found, "a");
    assert!(a.rules.is_empty(), "{:?}", rules(a));
    assert_eq!(a.warnings.len(), 2, "{:?}", a.warnings);
    assert!(a.warnings[1].contains("only allowed in deny and ask"));
}

#[test]
fn sprcode_permissions() {
    let p = places();
    agent_file(
        &p.user_dir(),
        "dev",
        "description: D\nsprcode:\n  permissions:\n    run_command: ask\n    edit_file: allow\n    allow:\n      run_command: [\"cargo build\", \"cargo test\"]\n    deny:\n      run_command: [\"git push\"]\n      edit: [\".git/**\", \"Cargo.lock\"]\npermission:\n  edit: ask",
        "",
    );
    let found = p.find();
    let dev = get(&found, "dev");
    assert_eq!(
        dev.defaults,
        [
            (Tool::RunCommand, Action::Ask),
            (Tool::EditFile, Action::Allow)
        ]
    );
    // Both kinds of keys add up.
    assert_eq!(
        rules(dev),
        [
            "allow run_command(cargo build)",
            "allow run_command(cargo test)",
            "deny run_command(git push)",
            "deny edit(.git/**)",
            "deny edit(Cargo.lock)",
            "ask edit",
        ]
    );
    assert!(matches!(dev.rules[3].patterns[0], Pattern::Path(_)));
    assert!(dev.widens);
    assert!(dev.warnings.is_empty(), "{:?}", dev.warnings);
}

#[test]
fn sprcode_permissions_bad_keys() {
    let p = places();
    agent_file(
        &p.user_dir(),
        "a",
        "description: D\nsprcode:\n  colour: red\n  permissions:\n    rm: deny\n    run_command: sometimes\n    extra_dirs: [\"/\"]\n    ask_user: allow\n    lsp: allow\n    deny:\n      shell: [\"rm\"]\n      run_command: [\"git push\"]",
        "",
    );
    let found = p.find();
    let a = get(&found, "a");
    assert_eq!(rules(a), ["deny run_command(git push)"]);
    assert!(a.defaults.is_empty());
    let w = |i: usize| a.warnings[i].as_str();
    assert_eq!(a.warnings.len(), 7, "{:?}", a.warnings);
    assert_eq!(
        w(0),
        "~/.config/opencode/agents/a.md:4: sprcode.colour: unknown key"
    );
    assert!(w(1).starts_with(
        "~/.config/opencode/agents/a.md:6: sprcode.permissions.rm: unknown tool or group `rm`"
    ));
    assert_eq!(
        w(2),
        "~/.config/opencode/agents/a.md:7: sprcode.permissions.run_command: use allow, ask or deny"
    );
    assert_eq!(
        w(3),
        "~/.config/opencode/agents/a.md:8: sprcode.permissions.extra_dirs: only allowed in the config file"
    );
    assert!(w(4).contains("ask_user: only allowed"));
    assert!(w(5).contains("lsp: only allowed"));
    assert!(
        w(6).contains(":12: shell: unknown tool or group `shell`"),
        "{}",
        w(6)
    );
}
