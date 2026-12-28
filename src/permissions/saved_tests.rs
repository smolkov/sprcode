//! Saved "always" answers (RFC 0064): the file, its checks, scopes, the
//! rules that may not be saved, and how they are checked with the others.

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::config::permissions::parse_for_test;
use crate::config::{Action, Rule, Source, Tool};

use super::saved::{self, Entry, SavedRules, Scope};
use super::*;

/// A config directory with `permissions.toml`, and a workspace.
struct Fx {
    _tmp: tempfile::TempDir,
    dir: PathBuf,
    file: PathBuf,
    ws: PathBuf,
}

impl Fx {
    fn new() -> Fx {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        let dir = base.join("config/sprcode");
        let ws = base.join("ws");
        fs::create_dir_all(&dir).unwrap();
        fs::create_dir_all(ws.join("sub")).unwrap();
        Fx {
            file: dir.join(saved::FILE_NAME),
            dir,
            ws,
            _tmp: tmp,
        }
    }

    fn write(&self, text: &str) {
        fs::write(&self.file, text).unwrap();
        fs::set_permissions(&self.file, fs::Permissions::from_mode(0o600)).unwrap();
    }

    fn rules(&self, workspace: &Path) -> (Vec<String>, Vec<String>) {
        let handle = SavedRules::new(Some(self.file.clone()), workspace, None);
        let (rules, notices) = handle.refresh();
        (rules.iter().map(Rule::to_string).collect(), notices)
    }
}

fn rule(text: &str) -> Rule {
    Rule::parse_session(text, None).unwrap()
}

#[test]
fn rules_too_wide_to_save() {
    for wide in [
        "run_command",
        "run_command(*)",
        "run_command(**)",
        "run_command(bash)",
        "run_command(/bin/sh)",
        "run_command(python **)",
        "run_command(sudo)",
        "run_command(* test)",
        "run_command(python3 -c)",
        "run_command(python3.12 -c)",
        "run_command(/usr/bin/python3 -c)",
        "run_command(node -e)",
        "run_command(perl -w -e)",
        "run_command(php8.2 -r)",
        "run_command(env python3)",
        "run_command(env FOO=1 python3 -c)",
        "run_command(timeout 10 node -e)",
        "run_command(nice -n 5 bash)",
        "run_command(sudo -u bob python3 -c)",
        "run_command(sudo -E)",
        "run_command(env FOO=1)",
        "run_command(awk)",
        "run_command(npx)",
        "run_command(eval)",
        "fetch_url",
        "edit",
        "read_file",
    ] {
        assert!(saved::too_wide(&rule(wide)), "{wide}");
        assert_eq!(
            saved::refusal(&rule(wide), Scope::Workspace).as_deref(),
            Some(saved::TOO_WIDE),
            "{wide}"
        );
    }
    for narrow in [
        "run_command(cargo test)",
        "run_command(bash ./build.sh)",
        "run_command(sudo apt update)",
        "run_command(make)",
        "run_command(python3 -m pytest)",
        "run_command(python3 x.py)",
        "run_command(python3 -c 'print(1)')",
        "run_command(env FOO=1 cargo test)",
        "run_command(timeout 10 cargo test)",
        "run_command(sudo -u bob apt update)",
        "run_command(git grep python)",
        "run_command(cargo run --bin node)",
        "fetch_url(docs.rs)",
        "fetch_url(*.docs.rs)",
        "edit(./**)",
        "edit_file(src/**)",
    ] {
        assert!(!saved::too_wide(&rule(narrow)), "{narrow}");
        assert_eq!(saved::refusal(&rule(narrow), Scope::Workspace), None);
    }
    // A path means something else in each workspace.
    for path in ["edit(./**)", "edit_file(src/**)", "write_file(./a.txt)"] {
        let why = saved::refusal(&rule(path), Scope::Everywhere).unwrap();
        assert!(why.contains("names paths"), "{why}");
    }
    for everywhere in ["run_command(cargo test)", "fetch_url(docs.rs)"] {
        assert_eq!(saved::refusal(&rule(everywhere), Scope::Everywhere), None);
    }
}

#[test]
fn scopes_offered_for_a_proposal() {
    let all = vec![None, Some(Scope::Workspace), Some(Scope::Everywhere)];
    assert_eq!(saved::scopes_for(&["run_command(cargo test)".into()]), all);
    assert_eq!(
        saved::scopes_for(&["edit_file(src/**)".into()]),
        vec![None, Some(Scope::Workspace)]
    );
    // A command with a redirection: the file rule holds for this workspace.
    assert_eq!(
        saved::scopes_for(&["run_command(echo)".into(), "write_file(./out)".into()]),
        vec![None, Some(Scope::Workspace)]
    );
    assert_eq!(
        saved::scopes_for(&["run_command(python)".into()]),
        vec![None]
    );
    assert_eq!(saved::scopes_for(&["not a rule((".into()]), vec![None]);
    assert_eq!(saved::scopes_for(&[]), vec![None]);
}

#[test]
fn a_rule_holds_in_its_workspace_only() {
    let f = Fx::new();
    let ws = f.ws.display();
    f.write(&format!(
        "version = 1\n\
         [[rule]]\nallow = \"run_command(cargo test)\"\nworkspace = \"{ws}\"\nadded = \"2026-12-19\"\n\
         [[rule]]\nallow = \"fetch_url(docs.rs)\"\nadded = \"2026-12-20\"\n\
         [[rule]]\nallow = \"run_command(make)\"\nworkspace = \"{ws}/sub\"\n"
    ));
    let (rules, notices) = f.rules(&f.ws);
    assert_eq!(
        rules,
        ["allow run_command(cargo test)", "allow fetch_url(docs.rs)"]
    );
    assert!(notices.is_empty(), "{notices:?}");
    // A directory below is another workspace.
    let (rules, _) = f.rules(&f.ws.join("sub"));
    assert_eq!(
        rules,
        ["allow fetch_url(docs.rs)", "allow run_command(make)"]
    );
    // The source says the scope and the date.
    let handle = SavedRules::new(Some(f.file.clone()), &f.ws, None);
    let (rules, _) = handle.refresh();
    assert_eq!(
        rules.first().unwrap().source,
        Source::Saved {
            everywhere: false,
            added: "2026-12-19".into()
        }
    );
    assert_eq!(
        rules.get(1).unwrap().source.to_string(),
        "saved (everywhere)"
    );
}

#[test]
fn a_workspace_named_through_a_link_is_not_the_same() {
    let f = Fx::new();
    let link = f.dir.join("link");
    symlink(&f.ws, &link).unwrap();
    f.write(&format!(
        "version = 1\n[[rule]]\nallow = \"run_command(cargo test)\"\nworkspace = \"{}\"\n",
        link.display()
    ));
    // Sessions compare their resolved workspace with the path as written.
    assert!(f.rules(&f.ws).0.is_empty());
}

#[test]
fn rules_that_may_not_be_saved_are_left_out_with_a_notice() {
    let f = Fx::new();
    let ws = f.ws.display();
    f.write(&format!(
        "version = 1\n\
         [[rule]]\ndeny = \"run_command(rm)\"\n\
         [[rule]]\nallow = \"run_command(bash)\"\n\
         [[rule]]\nallow = \"edit(./**)\"\n\
         [[rule]]\nallow = \"edit(./**)\"\nworkspace = \"{ws}\"\n\
         [[rule]]\nallow = \"run_command(a | b)\"\n\
         [[rule]]\nallow = \"run_command(ls)\"\nexcept = [\"ls -R\"]\n\
         [[rule]]\nallow = \"run_command(cargo test)\"\n"
    ));
    let (rules, notices) = f.rules(&f.ws);
    assert_eq!(rules, ["allow edit(./**)", "allow run_command(cargo test)"]);
    assert_eq!(notices.len(), 5, "{notices:?}");
    let all = notices.join("\n");
    for part in [
        "without `allow` (deny)",
        "run_command(bash)` is left out: too wide",
        "edit(./**)` is left out: edit(./**) names paths",
        "`|` is only allowed in deny and ask rules",
        "unknown keys except",
    ] {
        assert!(all.contains(part), "{part}: {all}");
    }
}

#[test]
fn anything_wrong_with_the_file_gives_no_rules() {
    const GOOD: &str = "version = 1\n[[rule]]\nallow = \"run_command(cargo test)\"\n";
    let good = GOOD;
    type Make<'a> = Box<dyn Fn(&Fx) + 'a>;
    let cases: Vec<(&str, Make<'_>)> = vec![
        (
            "unknown version",
            Box::new(|f: &Fx| f.write(&good.replace("version = 1", "version = 2"))),
        ),
        (
            "no version",
            Box::new(|f: &Fx| f.write(&good.replace("version = 1\n", ""))),
        ),
        ("not toml", Box::new(|f: &Fx| f.write("version = = 1"))),
        (
            "unknown key",
            Box::new(|f: &Fx| f.write(&good.replace("version = 1", "version = 1\nextra = 1"))),
        ),
        (
            "too many rules",
            Box::new(|f: &Fx| {
                let one = "[[rule]]\nallow = \"run_command(cargo test)\"\n";
                f.write(&format!(
                    "version = 1\n{}",
                    one.repeat(saved::MAX_RULES + 1)
                ));
            }),
        ),
        (
            "too large",
            Box::new(|f: &Fx| {
                let padding = "#".repeat(usize::try_from(saved::MAX_BYTES).unwrap());
                f.write(&format!("{good}{padding}\n"));
            }),
        ),
        (
            "writable by others",
            Box::new(|f: &Fx| {
                f.write(good);
                fs::set_permissions(&f.file, fs::Permissions::from_mode(0o620)).unwrap();
            }),
        ),
        (
            "a link",
            Box::new(|f: &Fx| {
                let real = f.dir.join("real.toml");
                fs::write(&real, good).unwrap();
                fs::set_permissions(&real, fs::Permissions::from_mode(0o600)).unwrap();
                symlink(&real, &f.file).unwrap();
            }),
        ),
        (
            "a directory",
            Box::new(|f: &Fx| fs::create_dir(&f.file).unwrap()),
        ),
    ];
    for (name, make) in cases {
        let f = Fx::new();
        make(&f);
        let (rules, notices) = f.rules(&f.ws);
        assert!(rules.is_empty(), "{name}: {rules:?}");
        assert_eq!(notices.len(), 1, "{name}: {notices:?}");
        assert!(
            notices[0].starts_with("saved permission rules are not used: "),
            "{name}: {notices:?}"
        );
        // Nothing is written into a file that cannot be read.
        if f.file.is_file() && !f.file.is_symlink() {
            let before = fs::read(&f.file).unwrap();
            assert!(
                saved::save(&f.file, &["run_command(make)".into()], None, "2026-12-28").is_err(),
                "{name}"
            );
            assert_eq!(fs::read(&f.file).unwrap(), before, "{name}");
        }
    }
    // No file: no rules, nothing to say.
    let f = Fx::new();
    assert_eq!(f.rules(&f.ws), (Vec::new(), Vec::new()));
}

#[test]
fn saving_and_removing() {
    let f = Fx::new();
    saved::save(
        &f.file,
        &["run_command(cargo test)".into(), "write_file(./out)".into()],
        Some(&f.ws),
        "2026-12-28",
    )
    .unwrap();
    // The same rule again, also written with `allow `, is not added twice.
    saved::save(
        &f.file,
        &["allow run_command(cargo test)".into()],
        Some(&f.ws),
        "2026-12-29",
    )
    .unwrap();
    saved::save(
        &f.file,
        &["run_command(cargo test)".into()],
        None,
        "2026-12-29",
    )
    .unwrap();
    let mode = fs::metadata(&f.file).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    let text = fs::read_to_string(&f.file).unwrap();
    assert!(text.starts_with("# Written by sprcode"), "{text}");
    let entries = saved::read(&f.file).unwrap().unwrap();
    assert_eq!(
        entries,
        [
            Entry {
                allow: Some("run_command(cargo test)".into()),
                workspace: Some(f.ws.clone()),
                added: "2026-12-28".into(),
                other: toml::Table::new(),
            },
            Entry {
                allow: Some("write_file(./out)".into()),
                workspace: Some(f.ws.clone()),
                added: "2026-12-28".into(),
                other: toml::Table::new(),
            },
            Entry {
                allow: Some("run_command(cargo test)".into()),
                workspace: None,
                added: "2026-12-29".into(),
                other: toml::Table::new(),
            },
        ]
    );
    // Removing names the scope: the other one stays.
    assert_eq!(
        saved::remove(&f.file, "run_command(cargo test)", None).unwrap(),
        1
    );
    assert_eq!(
        saved::remove(&f.file, "run_command(cargo test)", None).unwrap(),
        0
    );
    assert_eq!(
        saved::remove(&f.file, "allow run_command(cargo test)", Some(&f.ws)).unwrap(),
        1
    );
    let (rules, _) = f.rules(&f.ws);
    assert_eq!(rules, ["allow write_file(./out)"]);
}

#[test]
fn entries_sprcode_does_not_know_are_kept_when_it_writes() {
    let f = Fx::new();
    f.write("version = 1\n[[rule]]\ndeny = \"run_command(rm)\"\nnote = \"mine\"\n");
    saved::save(&f.file, &["run_command(make)".into()], None, "2026-12-28").unwrap();
    let entries = saved::read(&f.file).unwrap().unwrap();
    assert_eq!(entries.len(), 2);
    let kept = entries.first().unwrap();
    assert_eq!(kept.allow, None);
    assert_eq!(
        kept.other.get("deny").and_then(|v| v.as_str()),
        Some("run_command(rm)")
    );
    assert_eq!(
        kept.other.get("note").and_then(|v| v.as_str()),
        Some("mine")
    );
}

#[test]
fn two_writers_at_once_both_save() {
    let f = Fx::new();
    let threads: Vec<_> = (0..8)
        .map(|i| {
            let file = f.file.clone();
            std::thread::spawn(move || {
                saved::save(
                    &file,
                    &[format!("run_command(job {i})")],
                    None,
                    "2026-12-28",
                )
                .unwrap();
            })
        })
        .collect();
    for t in threads {
        t.join().unwrap();
    }
    assert_eq!(saved::read(&f.file).unwrap().unwrap().len(), 8);
}

#[test]
fn a_file_that_cannot_be_written_is_an_error() {
    let f = Fx::new();
    // A directory in its place of the lock and the file.
    fs::create_dir(&f.file).unwrap();
    assert!(saved::save(&f.file, &["run_command(make)".into()], None, "2026-12-28").is_err());
    let missing = Path::new("/proc/no-such-dir/sprcode").join(saved::FILE_NAME);
    assert!(saved::save(&missing, &["run_command(make)".into()], None, "2026-12-28").is_err());
}

#[test]
fn a_change_is_seen_at_the_next_reading_and_said_once() {
    let f = Fx::new();
    let handle = SavedRules::new(Some(f.file.clone()), &f.ws, None);
    assert!(handle.refresh().0.is_empty());
    saved::save(
        &f.file,
        &["run_command(make)".into()],
        Some(&f.ws),
        "2026-12-28",
    )
    .unwrap();
    let (rules, notices) = handle.refresh();
    assert_eq!(rules.len(), 1);
    assert!(notices.is_empty());
    // Unchanged: the same rules, read once.
    let (again, _) = handle.refresh();
    assert!(Arc::ptr_eq(&rules, &again));
    // Broken: said once, then not again until it changes.
    f.write("version = 9\n");
    let (rules, notices) = handle.refresh();
    assert!(rules.is_empty());
    assert_eq!(notices.len(), 1);
    assert!(handle.refresh().1.is_empty());
    assert_eq!(
        handle.state().error.as_deref(),
        notices.first().map(String::as_str)
    );
    saved::remove(&f.file, "run_command(make)", Some(&f.ws)).unwrap_err();
    // Another size: a rewrite in place within one tick of the clock keeps
    // the time.
    f.write("version = 1\n\n");
    let (rules, notices) = handle.refresh();
    assert!(rules.is_empty() && notices.is_empty());
    assert_eq!(handle.state().error, None);
}

#[test]
fn saved_off_reads_nothing() {
    let f = Fx::new();
    saved::save(&f.file, &["run_command(make)".into()], None, "2026-12-28").unwrap();
    let user_file = f.dir.join("config.toml");
    let ws = Workspace::new(&f.ws, &[], None).unwrap();
    let on = parse_for_test("", None);
    let off = parse_for_test("[permissions]\nsaved = false\n", None);
    let handle = SavedRules::for_session(&user_file, &on, &ws);
    assert_eq!(handle.file(), Some(f.file.as_path()));
    assert_eq!(handle.refresh().0.len(), 1);
    let handle = SavedRules::for_session(&user_file, &off, &ws);
    assert_eq!(handle.file(), None);
    assert!(handle.refresh().0.is_empty());
}

/// Saved rules are one more `allow` source: `deny` and `ask` of the files,
/// the agent and the built-in rules still win.
#[test]
fn deny_and_ask_of_every_source_win() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    fs::create_dir_all(root.join(".git")).unwrap();
    let base = parse_for_test(
        "[permissions.deny]\nrun_command = [\"rm\"]\n[permissions.ask]\nrun_command = [\"git push\"]\n",
        None,
    );
    let agent_rule = Rule::from_text(
        Action::Ask,
        "run_command",
        Some("make deploy"),
        Source::Agent {
            name: "plan".into(),
            file: None,
            line: None,
        },
        None,
    )
    .unwrap();
    let permissions = base.with_agent(&[], vec![agent_rule], false);
    let workspace = Workspace::new(&root, &[], None).unwrap();
    let session = SessionRules::default();
    let mut saved_rules = Vec::new();
    for text in [
        "run_command(rm)",
        "run_command(git push)",
        "run_command(make)",
        "run_command(cargo test)",
        "run_command(git)",
        "edit(./**)",
    ] {
        let mut r = rule(text);
        r.source = Source::Saved {
            everywhere: false,
            added: "2026-12-28".into(),
        };
        saved_rules.push(r);
    }
    let checker = Checker {
        permissions: &permissions,
        session: &session,
        workspace: &workspace,
        saved: &saved_rules,
    };
    let action = |c: &str| checker.check_command(c).decision.action;
    assert_eq!(action("rm -rf x"), Action::Deny);
    assert_eq!(action("git push"), Action::Ask);
    assert_eq!(action("make deploy"), Action::Ask);
    assert_eq!(action("make"), Action::Allow);
    assert_eq!(action("cargo test"), Action::Allow);
    // A built-in `ask` for an option that runs another command.
    assert_eq!(action("git -c core.pager=x log"), Action::Ask);
    let allowed = checker.check_command("cargo test").decision;
    assert_eq!(
        allowed.reason.to_string(),
        "rule allow run_command(cargo test) (saved (workspace))"
    );
    // The built-in `deny` for `.git`.
    let git = checker.check_path(Tool::EditFile, &workspace.resolve(".git/config"));
    assert_eq!(git.action, Action::Deny);
    assert_eq!(
        checker
            .check_path(Tool::EditFile, &workspace.resolve("src/a.rs"))
            .action,
        Action::Allow
    );
}

/// The home directory as the workspace: the file of saved rules in it
/// cannot be written by the tools, whatever the rules allow.
#[test]
fn the_file_is_denied_to_the_tools_that_write() {
    let f = Fx::new();
    let home = f.dir.parent().unwrap().parent().unwrap().to_path_buf();
    let mut permissions = parse_for_test(
        "[permissions]\nbuiltin_except = [\"**\"]\n[permissions.allow]\nread = [\"**\"]\nedit = [\"**\"]\nrun_command = [\"cat\", \"echo\"]\n",
        None,
    );
    permissions.deny_saved_file(&f.file);
    let workspace = Workspace::new(&home, &[], None).unwrap();
    let session = SessionRules::default();
    let checker = Checker {
        permissions: &permissions,
        session: &session,
        workspace: &workspace,
        saved: &[],
    };
    let rel = f.file.strip_prefix(&home).unwrap().display().to_string();
    for tool in [
        Tool::EditFile,
        Tool::WriteFile,
        Tool::MoveFile,
        Tool::DeleteFile,
        Tool::GenerateImage,
    ] {
        let d = checker.check_path(tool, &workspace.resolve(&rel));
        assert_eq!(d.action, Action::Deny, "{tool:?}");
        assert!(
            d.denial().contains("saved permission answers"),
            "{}",
            d.denial()
        );
    }
    // Reading it is not a secret.
    assert_eq!(
        checker
            .check_path(Tool::ReadFile, &workspace.resolve(&rel))
            .action,
        Action::Allow
    );
    assert_eq!(
        checker
            .check_command(&format!("echo x > {rel}"))
            .decision
            .action,
        Action::Deny
    );
    assert_eq!(
        checker.check_command("echo x > other").decision.action,
        Action::Allow
    );
}

#[test]
fn a_directory_others_may_write_gives_no_rules_and_is_not_written() {
    let f = Fx::new();
    f.write("version = 1\n[[rule]]\nallow = \"run_command(make)\"\n");
    fs::set_permissions(&f.dir, fs::Permissions::from_mode(0o777)).unwrap();
    let (rules, notices) = f.rules(&f.ws);
    assert!(rules.is_empty());
    assert!(notices[0].contains("others may write it"), "{notices:?}");
    let e = saved::save(
        &f.file,
        &["run_command(cargo test)".into()],
        None,
        "2026-12-28",
    )
    .unwrap_err();
    assert!(e.contains("others may write it"), "{e}");
    assert!(
        !f.dir.join(".permissions.toml.lock").exists(),
        "no lock made"
    );
    // The user's own group may write it, as with a umask of 002.
    fs::set_permissions(&f.dir, fs::Permissions::from_mode(0o775)).unwrap();
    assert_eq!(f.rules(&f.ws).0, ["allow run_command(make)"]);
}

#[test]
fn a_directory_made_for_the_file_is_the_users_alone() {
    let f = Fx::new();
    let file = f.dir.join("new/sprcode").join(saved::FILE_NAME);
    saved::save(&file, &["run_command(make)".into()], None, "2026-12-28").unwrap();
    let mode = fs::metadata(file.parent().unwrap())
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o700);
}
