//! Undoing what commands changed (RFC 0066), with real commands and `git`.

use super::*;
use crate::session::commands::Commands;
use crate::session::worktree::Worktree;
use crate::tools::record::Recorder;

const RULES: &str = "\
[permissions]
run_command = \"allow\"
[permissions.allow]
read = [\"**\"]
edit = [\"**\"]
[permissions.deny]
read = [\"secret*\"]
";

pub(super) fn fixture() -> Fx {
    with(|_, _| {})
}

/// `change` gets the repository and its recorder first.
pub(super) fn with(change: impl FnOnce(&mut Worktree, &mut Commands)) -> Fx {
    let mut fx = Fx::new();
    fx.env.permissions = Arc::new(parse_for_test(RULES, None));
    let state = fx.session.parent().unwrap().join("state");
    let mut tree = Worktree::new(&state, fx.env.workspace.root(), "s", Vec::new());
    let mut commands = Commands::new(tree.clone());
    // Machines that run the tests are busy.
    commands.set_wait(Duration::from_secs(60));
    change(&mut tree, &mut commands);
    let store = Snapshots::new(&fx.session, None).with_recorder(tree, commands);
    fx.store = Arc::new(store);
    fx.env.record = Recording::new(fx.store.clone());
    fx
}

impl Fx {
    /// Runs a command as a turn does.
    async fn sh(&mut self, command: &str) {
        self.sh_with(command, "c1", CancellationToken::new()).await;
    }

    pub(super) async fn sh_with(&mut self, command: &str, id: &str, cancel: CancellationToken) {
        let arguments = json!({"command": command, "timeout_s": 1});
        let Prepared::Ready(call) = tools::prepare(&self.env, "run_command", &arguments) else {
            panic!("{command}");
        };
        let event = |state| {
            SessionEvent::ToolCall(ToolCallEvent {
                changes: None,
                id: id.into(),
                name: "run_command".into(),
                state,
                summary: None,
                arguments: arguments.clone(),
                output: None,
                result: None,
                details: None,
            })
        };
        self.log.push(event(CallState::Running));
        let record = self.env.record.clone();
        record.command_starts(&self.env, id, command, &cancel).await;
        call.run(&self.env, cancel).await;
        self.changes = record.command_ended(&self.env, None).await;
        self.log.push(event(CallState::Done));
    }

    /// A turn with only this command.
    pub(super) async fn command(&mut self, command: &str) {
        self.begin(command);
        self.sh(command).await;
        self.store_end();
    }

    pub(super) fn git(&self, args: &[&str]) {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(self.env.workspace.root())
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}");
    }

    fn mode(&self, name: &str) -> u32 {
        fs::symlink_metadata(self.path(name))
            .unwrap()
            .permissions()
            .mode()
            & 0o777
    }

    pub(super) fn chmod(&self, name: &str, mode: u32) {
        fs::set_permissions(self.path(name), fs::Permissions::from_mode(mode)).unwrap();
    }
}

fn lost(plan: &Plan) -> Vec<String> {
    plan.view
        .lost
        .iter()
        .map(|l| format!("{}: {}", l.path, l.why))
        .collect()
}

#[tokio::test]
async fn files_links_and_modes_come_back() {
    let mut fx = fixture();
    fx.write("a", "one\n");
    fx.write("gone/deep", "g");
    fx.write("private", "p");
    fx.chmod("private", 0o600);
    fx.write("kept", "k");
    fx.chmod("kept", 0o640);
    fx.write("run", "r");
    fx.chmod("run", 0o644);
    fx.write("was file", "f");
    fx.write("dir/x", "x");
    symlink("a", fx.path("link")).unwrap();
    let command = "echo two > a; rm -r gone private; echo z > kept; chmod +x run; \
                   rm 'was file'; mkdir 'was file'; echo i > 'was file/in'; \
                   rm -r dir; mkdir other; ln -s other dir; ln -sf kept link; echo n > new; \
                   ln -s a made";
    fx.command(command).await;
    assert_eq!(fx.read("a").unwrap(), "two\n");
    let plan = fx.plan(1);
    assert!(plan.view.changed_later.is_empty(), "{:?}", plan.view);
    assert!(plan.view.lost.is_empty(), "{:?}", plan.view);
    assert!(plan.view.commands.is_empty(), "{:?}", plan.view);
    let [by] = &plan.view.by_commands[..] else {
        panic!("{:?}", plan.view);
    };
    assert_eq!(by.command, command);
    let sorted = |list: &[String]| {
        let mut list = list.to_vec();
        list.sort();
        list
    };
    assert_eq!(sorted(&by.delete), ["dir", "made", "new", "was file/in"]);
    assert_eq!(
        sorted(&by.put_back),
        [
            "a",
            "dir/x",
            "gone/deep",
            "kept",
            "link",
            "private",
            "run",
            "was file"
        ]
    );
    assert_eq!(fx.apply(plan), Vec::<String>::new());
    assert_eq!(fx.read("a").unwrap(), "one\n");
    assert_eq!(fx.read("gone/deep").unwrap(), "g");
    assert_eq!(
        (fx.read("private").unwrap().as_str(), fx.mode("private")),
        ("p", 0o600)
    );
    assert_eq!(
        (fx.read("kept").unwrap().as_str(), fx.mode("kept")),
        ("k", 0o640)
    );
    assert_eq!(fx.mode("run") & 0o111, 0);
    assert_eq!(fx.read("was file").unwrap(), "f");
    assert!(!fs::symlink_metadata(fx.path("dir")).unwrap().is_symlink());
    assert_eq!(fx.read("dir/x").unwrap(), "x");
    assert_eq!(fs::read_link(fx.path("link")).unwrap(), Path::new("a"));
    assert!(fx.read("new").is_none());
    assert!(fs::symlink_metadata(fx.path("made")).is_err());
}

#[tokio::test]
async fn edits_and_commands_go_back_in_order() {
    let mut fx = fixture();
    fx.write("a", "0\n");
    fx.write("b", "0\n");
    fx.begin("go");
    fx.call("write_file", &write("a", "1\n").1).await;
    fx.sh("echo 2 > a; echo 9 > b").await;
    fx.call("write_file", &write("a", "3\n").1).await;
    // The same id again, as some providers do.
    fx.sh("echo 4 >> a; echo c > c").await;
    fx.store_end();
    fx.command("rm c; echo 5 > b").await;
    let plan = fx.plan(2);
    let view = &plan.view;
    assert!(view.changed_later.is_empty(), "{view:?}");
    // One result per path; `c` came and went.
    assert_eq!(view.put_back, ["a"]);
    assert_eq!(view.by_commands.len(), 1, "{view:?}");
    assert_eq!(view.by_commands[0].put_back, ["b"]);
    assert!(view.by_commands[0].delete.is_empty() && view.delete.is_empty());
    fx.undo(1);
    assert_eq!(fx.read("b").unwrap(), "9\n");
    assert_eq!(fx.read("c").unwrap(), "c\n");
    fx.undo(1);
    assert_eq!(fx.read("a").unwrap(), "0\n");
    assert_eq!(fx.read("b").unwrap(), "0\n");
    assert!(fx.read("c").is_none());
}

#[tokio::test]
async fn edits_of_the_user_are_not_the_commands() {
    let mut fx = fixture();
    fx.write("a", "0");
    fx.write("mine", "0");
    fx.begin("go");
    fx.sh("echo 1 > a").await;
    // Between two commands: one file no command touches, one that both do.
    fx.write("mine", "the user's");
    fx.write("a", "the user's");
    fx.sh("echo 2 > a").await;
    fx.store_end();
    let plan = fx.plan(1);
    assert_eq!(plan.view.changed_later, ["a"]);
    assert!(fx.apply(plan).is_empty());
    assert_eq!(fx.read("a").unwrap(), "0");
    assert_eq!(fx.read("mine").unwrap(), "the user's");
    // And after the turn.
    fx.command("echo 1 > a").await;
    fx.write("a", "later");
    assert_eq!(fx.plan(1).view.changed_later, ["a"]);
}

#[tokio::test]
async fn failed_timed_out_and_cancelled_commands_count() {
    let mut fx = fixture();
    fx.write("a", "0");
    fx.command("echo 1 > a; exit 3").await;
    fx.command("echo 2 > a; sleep 30").await;
    let cancel = CancellationToken::new();
    let stop = cancel.clone();
    let path = fx.path("a");
    let watch = tokio::spawn(async move {
        while fs::read_to_string(&path).unwrap() != "3\n" {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        stop.cancel();
    });
    fx.begin("cancelled");
    fx.sh_with("echo 3 > a; sleep 30", "c1", cancel).await;
    fx.store_end();
    watch.await.unwrap();
    for wanted in ["2\n", "1\n", "0"] {
        fx.undo(1);
        assert_eq!(fx.read("a").unwrap(), wanted);
    }
}

#[tokio::test]
async fn a_moved_head_is_only_named() {
    let mut fx = fixture();
    fx.git(&["init", "-q", "-b", "main"]);
    fx.write("a", "main");
    fx.git(&["add", "a"]);
    fx.git(&["commit", "-q", "-m", "1"]);
    fx.git(&["checkout", "-q", "-b", "other"]);
    fx.write("a", "other");
    fx.git(&["commit", "-q", "-a", "-m", "2"]);
    fx.command("git checkout -q main").await;
    let plan = fx.plan(1);
    assert_eq!(
        plan.view.commands,
        ["git checkout -q main (it moved HEAD, so its files stay)"]
    );
    assert!(plan.view.by_commands.is_empty());
    assert!(fx.apply(plan).is_empty());
    assert_eq!(fx.read("a").unwrap(), "main");
    // A commit changes no files, so it does not hold up the others.
    fx.begin("go");
    fx.sh("echo new > a").await;
    fx.sh("git -c user.name=t -c user.email=t@t commit -qam 3")
        .await;
    fx.store_end();
    let plan = fx.plan(1);
    assert_eq!(plan.view.commands.len(), 1, "{:?}", plan.view);
    assert!(!plan.view.commands[0].contains('('), "{:?}", plan.view);
    assert!(fx.apply(plan).is_empty());
    assert_eq!(fx.read("a").unwrap(), "main");
}

#[tokio::test]
async fn files_of_the_user_are_never_deleted() {
    let mut fx = fixture();
    fx.write(".gitignore", "data/\n");
    fx.write("data/mine", "precious");
    fx.write("../outside", "the only copy");
    // Old enough to be told from what the command makes.
    tokio::time::sleep(Duration::from_millis(60)).await;
    // Ignored files come into view.
    fx.command("echo > .gitignore").await;
    let plan = fx.plan(1);
    assert!(plan.view.by_commands.iter().all(|b| b.delete.is_empty()));
    assert!(lost(&plan)[0].starts_with("data/mine: may be older than"));
    fx.apply(plan);
    assert_eq!(fx.read("data/mine").unwrap(), "precious");
    // Moved in from elsewhere, next to a file that is really new and one
    // that has another name now.
    fx.write("name", "n");
    tokio::time::sleep(Duration::from_millis(60)).await;
    fx.command("mv ../outside in; echo x > new; mv name renamed")
        .await;
    let plan = fx.plan(1);
    let made = fs::metadata(fx.path("in")).unwrap().created().is_ok();
    if !made {
        eprintln!("skipped: this file system knows no birth times");
        return;
    }
    assert_eq!(plan.view.by_commands[0].delete, ["new", "renamed"]);
    assert_eq!(lost(&plan).len(), 1);
    fx.apply(plan);
    assert_eq!(fx.read("in").unwrap(), "the only copy");
    assert_eq!(fx.read("name").unwrap(), "n");
}

#[tokio::test]
async fn a_file_not_saved_is_named() {
    let mut fx = fixture();
    fx.write("secret", "KEY=1");
    fx.command("echo KEY=2 > secret; echo y > secret2").await;
    let plan = fx.plan(1);
    let lost = lost(&plan);
    assert_eq!(lost.len(), 2, "{lost:?}");
    assert!(lost[0].starts_with("secret: changed by echo"), "{lost:?}");
    assert!(lost[1].starts_with("secret2: created by"), "{lost:?}");
    assert!(plan.view.by_commands.is_empty() && plan.view.commands.is_empty());
}

#[tokio::test]
async fn a_directory_that_became_a_link_does_not_lead_away() {
    let mut fx = fixture();
    fx.write("hooks/pre-commit", "old");
    fx.command("echo new > hooks/pre-commit; echo x > hooks/made")
        .await;
    fs::rename(fx.path("hooks"), fx.path("away")).unwrap();
    fs::create_dir_all(fx.path(".git/hooks")).unwrap();
    symlink(".git/hooks", fx.path("hooks")).unwrap();
    let plan = fx.plan(1);
    assert!(plan.view.by_commands.is_empty(), "{:?}", plan.view);
    // Behind the link there is no `made`.
    assert_eq!(fx.apply(plan).len(), 1);
    assert!(!fx.path(".git/hooks/pre-commit").exists());
    // Also when it happens after the plan.
    fs::remove_file(fx.path("hooks")).unwrap();
    fx.write("hooks/a", "0");
    fx.command("echo 1 > hooks/a").await;
    let plan = fx.plan(1);
    fs::remove_dir_all(fx.path("hooks")).unwrap();
    symlink(".git/hooks", fx.path("hooks")).unwrap();
    assert_eq!(fx.apply(plan).len(), 1);
    assert!(!fx.path(".git/hooks/a").exists());
}

#[tokio::test]
async fn deny_rules_of_now_count() {
    let mut fx = fixture();
    fx.write("a", "0");
    fx.command("echo 1 > a; echo 1 > b").await;
    let rules = format!("{RULES}edit = [\"a\", \"b\"]\n");
    fx.env.permissions = Arc::new(parse_for_test(&rules, None));
    let plan = fx.plan(1);
    assert_eq!(plan.view.lost.len(), 2, "{:?}", plan.view);
    fx.apply(plan);
    assert_eq!(fx.read("a").unwrap(), "1\n");
    assert!(fx.read("b").is_some());
}

#[tokio::test]
async fn a_changed_entry_cannot_lead_out_of_the_workspace() {
    let mut fx = fixture();
    fx.write("a", "0");
    fx.command("echo 1 > a").await;
    let file = fx.session.join("snapshots/1.json");
    let text = fs::read_to_string(&file).unwrap();
    let mut value: Value = serde_json::from_str(&text).unwrap();
    value["changes"][0]["touched"] = json!([["../../etc/passwd", "changed"]]);
    value["changes"][0]["before"] = json!("--output=/tmp/x");
    fs::write(&file, value.to_string()).unwrap();
    let plan = fx.plan(1);
    assert!(plan.view.lost.is_empty(), "{:?}", plan.view);
    assert_eq!(
        plan.view.commands,
        ["echo 1 > a (its saved files are gone)"]
    );
}

#[tokio::test]
async fn a_crash_after_each_step_ends_the_same() {
    for crash in 0..4usize {
        let mut fx = fixture();
        fx.write("a", "0");
        fx.write("b", "0");
        fx.begin("go");
        fx.sh("echo 1 > a; rm b; echo n > n").await;
        fx.sh("echo 2 > a; chmod +x a").await;
        fx.store_end();
        let whole = fx.plan(1).pending;
        // The first changes are done, and `undo.json` does not say so.
        let mut part = whole.clone();
        part.changes.truncate(crash);
        part.put_back(&fx.session, &fx.store, &fx.env.checker());
        whole.write(&fx.session).unwrap();
        let mut again = Pending::read(&fx.session).unwrap().unwrap();
        again.put_back(&fx.session, &fx.store, &fx.env.checker());
        assert_eq!(fx.read("a").unwrap(), "0", "{crash}");
        assert_eq!(fx.read("b").unwrap(), "0", "{crash}");
        assert!(fx.read("n").is_none(), "{crash}");
    }
}

#[tokio::test]
async fn a_server_that_stopped_during_a_command() {
    let mut fx = fixture();
    fx.write("a", "0");
    fx.begin("go");
    fx.call("write_file", &write("a", "1").1).await;
    let none = CancellationToken::new();
    fx.env
        .record
        .command_starts(&fx.env, "c1", "make", &none)
        .await;
    fx.log.push(SessionEvent::ToolCall(ToolCallEvent {
        changes: None,
        id: "c1".into(),
        name: "run_command".into(),
        state: CallState::Running,
        summary: None,
        arguments: json!({"command": "make"}),
        output: None,
        result: None,
        details: None,
    }));
    let plan = fx.plan(1);
    assert_eq!(
        plan.view.commands,
        ["make (the server stopped while it ran)"]
    );
    assert_eq!(plan.view.put_back, ["a"]);
}

#[tokio::test]
async fn without_git_commands_run_and_are_named() {
    let mut fx = with(|tree, commands| {
        tree.set_program(Path::new("/nonexistent/git"));
        *commands = Commands::new(tree.clone());
    });
    fx.write("a", "0");
    fx.command("echo 1 > a").await;
    assert_eq!(fx.read("a").unwrap(), "1\n");
    let plan = fx.plan(1);
    assert_eq!(plan.view.commands.len(), 1);
    assert!(plan.view.by_commands.is_empty());
    // Undo works without it, so nobody has to know.
    assert_eq!(fx.store.take_problem(), None);
}

#[tokio::test]
async fn a_git_that_hangs_holds_up_nothing() {
    let slow = tempfile::tempdir().unwrap();
    let program = slow.path().join("git");
    fs::write(&program, "#!/bin/sh\nexec sleep 60\n").unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    let mut fx = with(|tree, commands| {
        tree.set_program(&program);
        *commands = Commands::new(tree.clone());
        commands.set_wait(Duration::from_millis(200));
    });
    let started = Instant::now();
    fx.command("echo 1 > a").await;
    assert!(started.elapsed() < Duration::from_secs(20));
    let plan = fx.plan(1);
    assert_eq!(
        plan.view.commands,
        ["echo 1 > a (the first copy of the files was not ready)"]
    );
}

#[tokio::test]
async fn too_many_files_are_said_once() {
    let mut fx = with(|tree, commands| {
        tree.limits.files = 1;
        *commands = Commands::new(tree.clone());
        commands.set_wait(Duration::from_secs(60));
    });
    fx.write("a", "0");
    fx.write("b", "0");
    fx.command("echo 1 > a").await;
    let said = fx.store.take_problem().unwrap();
    assert!(said.contains("more than 1 files"), "{said}");
    fx.command("echo 2 > a").await;
    assert_eq!(fx.store.take_problem(), None);
}

#[tokio::test]
async fn old_turns_lose_their_states_with_their_snapshots() {
    let mut fx = fixture();
    fx.command("echo 1 > a").await;
    fx.command("echo 2 > a").await;
    let tree = fx.store.tree().unwrap().clone();
    let mut turns = tree.turns();
    turns.sort_unstable();
    assert_eq!(turns, [1, 2]);
    fx.store.remove(&[1]).unwrap();
    assert_eq!(tree.turns(), [2]);
    fx.store.turn_off();
    assert!(tree.turns().is_empty());
}
