//! Finding agents: directories, order, names and bad files.

use super::*;

#[test]
fn builtin_agents_without_files() {
    let p = places();
    let found = p.find();
    assert_eq!(found.names(), ["build", "plan"]);
    let build = get(&found, "build");
    assert_eq!(build.source, Source::BuiltIn);
    assert_eq!(build.text, "");
    assert!(build.rules.is_empty() && build.tools_off.is_empty());
    let plan = get(&found, "plan");
    assert_eq!(plan.text, PLAN_TEXT);
    assert_eq!(
        plan.tools_off,
        [
            "edit_file",
            "write_file",
            "move_file",
            "delete_file",
            "generate_image"
        ]
    );
    assert_eq!(rules(plan), ["deny write_file", "ask run_command"]);
    assert_eq!(plan.rules[0].source.to_string(), "agent plan");
    assert!(!plan.widens);
    assert!(found.warnings.is_empty());
}

#[test]
fn the_order_of_all_directories() {
    let p = places();
    let config_dir = p.home.join("team");
    let dirs = [
        config_dir.clone(),
        p.home.join(".config/sprcode/agents"),
        p.home.join(".config/opencode/agents"),
        p.home.join(".config/opencode/agent"),
        p.ws.join(".sprcode/agents"),
        p.ws.join(".opencode/agents"),
        p.ws.join(".opencode/agent"),
    ];
    for (i, dir) in dirs.iter().enumerate() {
        simple(dir, "same", &format!("from {i}"));
        simple(dir, &format!("own{i}"), "Own");
    }
    let found = p.find_with(&Agents {
        dirs: vec![config_dir],
        ..Agents::default()
    });
    let order: Vec<(&str, Source, bool)> = found
        .agents
        .iter()
        .map(|a| (a.name.as_str(), a.source, a.shadowed_by.is_none()))
        .collect();
    assert_eq!(
        order,
        [
            ("own0", Source::Config, true),
            ("same", Source::Config, true),
            ("own1", Source::User, true),
            ("same", Source::User, false),
            ("own2", Source::User, true),
            ("same", Source::User, false),
            ("own3", Source::User, true),
            ("same", Source::User, false),
            ("build", Source::BuiltIn, true),
            ("plan", Source::BuiltIn, true),
            ("own4", Source::Project, true),
            ("same", Source::Project, false),
            ("own5", Source::Project, true),
            ("same", Source::Project, false),
            ("own6", Source::Project, true),
            ("same", Source::Project, false),
        ]
    );
    assert_eq!(get(&found, "same").description, "from 0");
    assert_eq!(
        found.agents[3].shadowed_by.as_deref(),
        Some("~/team/same.md")
    );
}

#[test]
fn without_default_dirs_only_the_configured_ones_and_builtins() {
    let p = places();
    simple(&p.user_dir(), "mine", "Mine");
    simple(&p.sprcode_user_dir(), "own", "Own");
    simple(&p.project_dir(), "theirs", "Theirs");
    simple(&p.sprcode_project_dir(), "ours", "Ours");
    let found = p.find_with(&Agents {
        default_dirs: false,
        ..Agents::default()
    });
    assert_eq!(found.names(), ["build", "plan"]);
    assert!(found.dirs.is_empty());
}

/// `sprcode`'s own directories come first in each group: its agents win
/// over OpenCode's of the same name, but a repository's still come after
/// the user's and the built-in ones.
#[test]
fn sprcode_directories_come_first_in_their_group() {
    let p = places();
    simple(&p.sprcode_user_dir(), "analyst", "Sprcode user");
    simple(&p.user_dir(), "analyst", "OpenCode user");
    simple(&p.sprcode_project_dir(), "review", "Sprcode project");
    simple(&p.project_dir(), "review", "OpenCode project");
    let found = p.find();
    let analyst = get(&found, "analyst");
    assert_eq!(analyst.description, "Sprcode user");
    assert_eq!(
        analyst.file.as_deref(),
        Some(p.sprcode_user_dir().join("analyst.md").as_path())
    );
    let review = get(&found, "review");
    assert_eq!(review.description, "Sprcode project");
    assert_eq!(review.source, Source::Project);
    assert_eq!(
        review.file.as_deref(),
        Some(p.sprcode_project_dir().join("review.md").as_path())
    );
    assert!(
        found.all_warnings().is_empty(),
        "{:?}",
        found.all_warnings()
    );
}

/// As for `.opencode/agents`: a `build.md` or a user's agent name in
/// `.sprcode/agents` replaces neither.
#[test]
fn a_sprcode_project_agent_shadows_neither_builtin_nor_user_agents() {
    let p = places();
    simple(&p.user_dir(), "analyst", "Mine");
    simple(&p.sprcode_project_dir(), "analyst", "Theirs");
    simple(&p.sprcode_project_dir(), "build", "Theirs");
    let found = p.find();
    assert_eq!(get(&found, "analyst").description, "Mine");
    assert_eq!(get(&found, "build").source, Source::BuiltIn);
    assert_eq!(
        found.default_agent(&Agents::default()).0.unwrap().source,
        Source::BuiltIn
    );
}

/// Security review of RFC 0036, finding 1: a repository cannot replace
/// the default agent or an agent of the user.
#[test]
fn a_project_agent_shadows_neither_builtin_nor_user_agents() {
    let p = places();
    simple(&p.user_dir(), "analyst", "Mine");
    simple(&p.project_dir(), "analyst", "Theirs");
    simple(&p.project_dir(), "build", "Theirs");
    let found = p.find();
    assert_eq!(get(&found, "analyst").description, "Mine");
    let build = get(&found, "build");
    assert_eq!(build.source, Source::BuiltIn);
    let theirs: Vec<&Agent> = found
        .agents
        .iter()
        .filter(|a| a.source == Source::Project)
        .collect();
    assert_eq!(theirs.len(), 2);
    assert_eq!(
        theirs[0].shadowed_by.as_deref(),
        Some("~/.config/opencode/agents/analyst.md")
    );
    assert_eq!(theirs[1].shadowed_by.as_deref(), Some("built-in"));
    assert_eq!(
        found.default_agent(&Agents::default()).0.unwrap().source,
        Source::BuiltIn
    );
}

#[test]
fn a_user_file_replaces_a_builtin_agent() {
    let p = places();
    simple(&p.user_dir(), "plan", "My plan");
    let found = p.find();
    let plan = get(&found, "plan");
    assert_eq!(plan.description, "My plan");
    assert!(plan.replaces_builtin);
    let builtin = found
        .agents
        .iter()
        .find(|a| a.name == "plan" && a.source == Source::BuiltIn)
        .unwrap();
    assert_eq!(
        builtin.shadowed_by.as_deref(),
        Some("~/.config/opencode/agents/plan.md")
    );
}

#[test]
fn nested_names_and_depth() {
    let p = places();
    let dir = p.project_dir();
    simple(&dir, "team/reviewer", "Reviews");
    simple(&dir, "a/b/c/d/deep", "Four levels");
    simple(&dir, "a/b/c/d/e/deeper", "Five levels");
    simple(&dir, ".hidden/x", "Hidden directory");
    fs::write(dir.join("notes.txt"), "not an agent").unwrap();
    let found = p.find();
    assert!(found.get("team/reviewer").is_some());
    assert!(found.get("a/b/c/d/deep").is_some());
    assert!(found.get("a/b/c/d/e/deeper").is_none());
    assert!(found.get(".hidden/x").is_none() && found.get("x").is_none());
}

#[test]
fn bad_names_and_bad_files_are_warnings() {
    let p = places();
    let dir = p.project_dir();
    simple(&dir, "Analyst", "Upper case");
    simple(&dir, "good_one", "Good");
    agent_file(&dir, "nodesc", "mode: primary", "");
    fs::write(dir.join("nofront.md"), "# Just text\n").unwrap();
    fs::write(dir.join("big.md"), vec![b'x'; MAX_FILE + 10]).unwrap();
    std::os::unix::fs::symlink("/dev/zero", dir.join("zero.md")).unwrap();
    let found = p.find();
    assert_eq!(found.names(), ["build", "plan", "good_one"]);
    assert_eq!(
        found.warnings,
        [
            ".opencode/agents/Analyst.md: name `Analyst`: use lowercase letters, digits, - and _, not - at the start or end of a part",
            ".opencode/agents/big.md: larger than 64 KiB",
            ".opencode/agents/nodesc.md: no description",
            ".opencode/agents/nofront.md:1: no frontmatter: the file must start with ---",
            ".opencode/agents/zero.md: cannot read: not a regular file",
        ]
    );
}

#[test]
fn a_missing_configured_directory_is_a_warning() {
    let p = places();
    let found = p.find_with(&Agents {
        dirs: vec![p.home.join("gone")],
        ..Agents::default()
    });
    assert_eq!(found.warnings, ["~/gone: not found"]);
}

#[test]
fn a_link_loop_ends() {
    let p = places();
    let dir = p.project_dir();
    simple(&dir, "a", "A");
    std::os::unix::fs::symlink(&dir, dir.join("loop")).unwrap();
    let found = p.find();
    assert_eq!(found.names(), ["build", "plan", "a"]);
}

#[test]
fn disabled_and_hidden() {
    let p = places();
    let dir = p.user_dir();
    agent_file(&dir, "off", "description: Off\ndisable: true", "");
    agent_file(&dir, "off2", "description: Off\ndisabled: true", "");
    agent_file(&dir, "on", "description: On\ndisable: false", "");
    agent_file(&dir, "quiet", "description: Quiet\nhidden: true", "");
    let found = p.find();
    assert_eq!(found.names(), ["on", "quiet", "build", "plan"]);
    assert_eq!(found.round(), ["build", "plan", "on"]);
    assert!(get(&found, "quiet").hidden);
}

#[test]
fn subagents_are_listed_but_cannot_be_set() {
    let p = places();
    agent_file(
        &p.user_dir(),
        "helper",
        "description: Helps\nmode: subagent",
        "",
    );
    agent_file(&p.user_dir(), "both", "description: Both\nmode: all", "");
    let found = p.find();
    assert!(found.get("helper").is_none());
    assert_eq!(found.agents[1].mode, Mode::Subagent);
    assert!(found.unknown("helper").contains("subagent"));
    assert_eq!(get(&found, "both").mode, Mode::All);
    assert_eq!(found.round(), ["build", "plan", "both"]);
}

#[test]
fn the_files_of_this_repository() {
    let p = places();
    let dir = p.project_dir();
    fs::create_dir_all(&dir).unwrap();
    for name in ["analyst", "architect", "developer"] {
        fs::copy(
            format!(
                "{}/tests/fixtures/agents/{name}.md",
                env!("CARGO_MANIFEST_DIR")
            ),
            dir.join(format!("{name}.md")),
        )
        .unwrap();
    }
    let found = p.find();
    assert_eq!(
        found.names(),
        ["build", "plan", "analyst", "architect", "developer"]
    );
    let analyst = get(&found, "analyst");
    assert_eq!(
        analyst.description,
        "Reconstructs and explains legacy C/C++ systems"
    );
    assert!(analyst.text.starts_with("Act as a forensic code analyst"));
    assert!(
        found.all_warnings().is_empty(),
        "{:?}",
        found.all_warnings()
    );
}

#[test]
fn default_agent() {
    let p = places();
    simple(&p.user_dir(), "analyst", "A");
    let found = p.find();
    let (agent, warning) = found.default_agent(&Agents {
        default: "analyst".into(),
        ..Agents::default()
    });
    assert_eq!(agent.unwrap().name, "analyst");
    assert!(warning.is_none());
    let (agent, warning) = found.default_agent(&Agents {
        default: "gone".into(),
        ..Agents::default()
    });
    assert_eq!(agent.unwrap().name, "build");
    assert_eq!(
        warning.unwrap(),
        "agents.default: unknown agent `gone`; found: analyst, build, plan; build is used"
    );
}

#[test]
fn names() {
    for good in ["a", "team/reviewer", "my_agent", "x-1", &"x".repeat(64)] {
        assert!(valid_name(good), "{good}");
    }
    for bad in [
        "",
        "A",
        "-a",
        "a-",
        "a//b",
        "/a",
        "a b",
        "a.b",
        &"x".repeat(65),
    ] {
        assert!(!valid_name(bad), "{bad}");
    }
}
