//! Plans and putting files back, with the real tools.

use std::os::unix::fs::symlink;
use std::sync::Arc;

use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::*;
use crate::config::permissions::parse_for_test;
use crate::events::{CallResult, Origin, ToolCallEvent};
use crate::permissions::{SessionRules, Workspace};
use crate::tools::changes::Changes;
use crate::tools::record::Recording;
use crate::tools::{self, Env, Prepared};

const ALLOW: &str = "[permissions.allow]\nread = [\"**\"]\nedit = [\"**\"]\n";

struct Fx {
    _tmp: tempfile::TempDir,
    env: Env,
    store: Arc<Snapshots>,
    session: PathBuf,
    log: Vec<SessionEvent>,
    /// What the last command changed.
    changes: Option<Changes>,
}

impl Fx {
    fn new() -> Fx {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        fs::create_dir_all(root.join("ws")).unwrap();
        let session = root.join("session");
        let store = Arc::new(Snapshots::new(&session, None));
        let env = Env {
            permissions: Arc::new(parse_for_test(ALLOW, None)),
            session: Arc::new(SessionRules::default()),
            workspace: Arc::new(Workspace::new(&root.join("ws"), &[], None).unwrap()),
            lsp: None,
            jobs: Arc::default(),
            images: None,
            saved: Arc::default(),
            saved_rules: Arc::default(),
            tools_off: Arc::default(),
            record: Recording::new(store.clone()),
        };
        Fx {
            _tmp: tmp,
            env,
            store,
            session,
            log: Vec::new(),
            changes: None,
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.env.workspace.root().join(name)
    }

    fn write(&self, name: &str, content: &str) {
        let path = self.path(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    /// `None` when there is no file.
    fn read(&self, name: &str) -> Option<String> {
        fs::read_to_string(self.path(name)).ok()
    }

    /// A turn with these calls.
    async fn turn(&mut self, text: &str, calls: &[(&str, Value)]) {
        self.begin(text);
        for (name, arguments) in calls {
            self.call(name, arguments).await;
        }
        self.store_end();
    }

    fn begin(&mut self, text: &str) {
        let live = live_turns(&self.log).len();
        let turns = self
            .log
            .iter()
            .filter(|e| matches!(e, SessionEvent::UserMessage { .. }))
            .count();
        let turn = u64::try_from(turns + 1).unwrap();
        self.store.begin(Snapshot::new(
            turn,
            live,
            live * 2,
            text.into(),
            Vec::new(),
            7,
        ));
        self.log.push(message(text));
    }

    async fn call(&self, name: &str, arguments: &Value) {
        let call = match tools::prepare(&self.env, name, arguments) {
            Prepared::Ready(call) => call,
            other => panic!("{name} {arguments}: {other:?}"),
        };
        let out = call.run(&self.env, CancellationToken::new()).await;
        assert!(!out.is_error, "{name} {arguments}: {}", out.text);
    }

    fn store_end(&self) {
        use crate::tools::record::Recorder;
        self.store.turn_ended();
    }

    fn plan(&self, turns: u64) -> Plan {
        self.try_plan(turns).unwrap()
    }

    fn try_plan(&self, turns: u64) -> Result<Plan, String> {
        plan(
            "p".into(),
            turns,
            &self.store,
            &self.log,
            &[],
            &self.env.checker(),
        )
    }

    /// Applies a plan and returns what failed.
    fn apply(&mut self, plan: Plan) -> Vec<String> {
        let mut pending = plan.pending;
        pending.write(&self.session).unwrap();
        pending.put_back(&self.session, &self.store, &self.env.checker());
        self.log.push(pending.event());
        pending.finish(&self.session, &self.store).unwrap();
        assert!(!is_pending(&self.session));
        pending
            .failed
            .iter()
            .map(|f| format!("{}: {}", f.path, f.why))
            .collect()
    }

    fn undo(&mut self, turns: u64) {
        let plan = self.plan(turns);
        assert!(plan.view.changed_later.is_empty(), "{:?}", plan.view);
        assert!(self.apply(plan).is_empty());
    }
}

fn message(text: &str) -> SessionEvent {
    SessionEvent::UserMessage {
        text: text.into(),
        images: Vec::new(),
        origin: Origin::default(),
    }
}

fn write(path: &str, content: &str) -> (&'static str, Value) {
    (
        "write_file",
        json!({"path": path, "content": content, "overwrite": true}),
    )
}

fn edit(path: &str, old: &str, new: &str) -> (&'static str, Value) {
    (
        "edit_file",
        json!({"path": path, "old_text": old, "new_text": new}),
    )
}

fn mv(from: &str, to: &str) -> (&'static str, Value) {
    (
        "move_file",
        json!({"from": from, "to": to, "overwrite": true}),
    )
}

fn delete(path: &str) -> (&'static str, Value) {
    ("delete_file", json!({"path": path, "recursive": true}))
}

#[tokio::test]
async fn every_kind_of_change_is_put_back() {
    let mut fx = Fx::new();
    fx.write("edited", "one\n");
    fs::set_permissions(fx.path("edited"), fs::Permissions::from_mode(0o755)).unwrap();
    fx.write("over", "old");
    fx.write("moved", "m");
    fx.write("target", "t");
    fx.write("gone/deep/file", "g");
    symlink("file", fx.path("gone/deep/link")).unwrap();
    fs::set_permissions(fx.path("gone/deep"), fs::Permissions::from_mode(0o500)).unwrap();
    // Deleting below it needs the right to; the mode comes back after.
    fs::set_permissions(fx.path("gone/deep"), fs::Permissions::from_mode(0o750)).unwrap();
    fx.turn(
        "go",
        &[
            edit("edited", "one", "two"),
            edit("edited", "two", "three"),
            write("over", "new"),
            write("made/dir/file", "x"),
            mv("moved", "target"),
            delete("gone"),
        ],
    )
    .await;
    let plan = fx.plan(1);
    let view = &plan.view;
    assert_eq!(view.put_back, ["gone/", "target", "over", "edited"]);
    assert_eq!(view.delete, ["made/dir/file"]);
    assert_eq!(view.move_back, ["target → moved"]);
    assert!(view.changed_later.is_empty() && view.lost.is_empty());
    assert_eq!(view.message, "go");
    assert!(fx.apply(plan).is_empty());
    assert_eq!(fx.read("edited").unwrap(), "one\n");
    let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&fx.path("edited")), 0o755);
    assert_eq!(fx.read("over").unwrap(), "old");
    assert_eq!(fx.read("moved").unwrap(), "m");
    assert_eq!(fx.read("target").unwrap(), "t");
    assert_eq!(fx.read("gone/deep/link").unwrap(), "g");
    assert_eq!(mode(&fx.path("gone/deep")), 0o750);
    // The directories made for it too.
    assert!(!fx.path("made").exists());
    assert!(fx.store.list().is_empty());
}

#[tokio::test]
async fn an_edit_a_move_and_an_edit() {
    let mut fx = Fx::new();
    fx.write("a", "1");
    fx.turn(
        "go",
        &[
            edit("a", "1", "2"),
            mv("a", "dir/b"),
            edit("dir/b", "2", "3"),
            write("a", "another"),
            mv("dir", "other"),
        ],
    )
    .await;
    fx.undo(1);
    assert_eq!(fx.read("a").unwrap(), "1");
    assert!(!fx.path("dir").exists() && !fx.path("other").exists());
}

#[tokio::test]
async fn several_turns_and_the_one_after_an_undo() {
    let mut fx = Fx::new();
    fx.write("f", "0");
    fx.turn("one", &[write("f", "1")]).await;
    fx.turn("two", &[write("f", "2")]).await;
    fx.turn("three", &[write("f", "3")]).await;
    assert_eq!(
        fx.try_plan(4).unwrap_err(),
        "only the last 3 turns can be undone"
    );
    fx.undo(1);
    assert_eq!(fx.read("f").unwrap(), "2");
    // The number of the undone turn is not used again.
    fx.turn("four", &[write("f", "4")]).await;
    let plan = fx.plan(3);
    assert_eq!((plan.pending.first, plan.pending.records), (1, 0));
    assert_eq!(plan.view.message, "one");
    assert!(plan.view.changed_later.is_empty(), "{:?}", plan.view);
    assert!(fx.apply(plan).is_empty());
    assert_eq!(fx.read("f").unwrap(), "0");
    assert_eq!(fx.try_plan(1).unwrap_err(), "there is no turn to undo");
}

#[tokio::test]
async fn a_turn_without_a_snapshot_ends_what_can_be_undone() {
    let mut fx = Fx::new();
    fx.turn("one", &[write("f", "1")]).await;
    fx.log.push(message("not saved"));
    fx.turn("three", &[write("f", "3")]).await;
    assert_eq!(
        fx.try_plan(2).unwrap_err(),
        "only the last 1 turn can be undone"
    );
    fx.undo(1);
    let e = fx.try_plan(1).unwrap_err();
    assert!(e.contains("no snapshots"), "{e}");
}

#[tokio::test]
async fn what_changed_later_is_a_warning() {
    let mut fx = Fx::new();
    fx.write("mine", "0");
    fx.write("formatted", "0");
    fx.write("away", "0");
    fx.write("deleted", "0");
    fx.begin("go");
    for (name, arguments) in [
        write("mine", "1"),
        write("formatted", "1"),
        mv("away", "there"),
        delete("deleted"),
    ] {
        fx.call(name, &arguments).await;
    }
    // A command of the turn.
    fx.write("formatted", "1 formatted");
    fx.store_end();
    let clean = fx.plan(1);
    assert!(clean.view.changed_later.is_empty(), "{:?}", clean.view);
    // The user, afterwards: a change, and files where the turn left none.
    fx.write("mine", "the user's");
    fx.write("away", "new");
    fx.write("deleted", "new");
    let plan = fx.plan(1);
    assert!(!clean.same(&plan) && plan.same(&fx.plan(1)));
    let mut changed = plan.view.changed_later.clone();
    changed.sort();
    assert_eq!(changed, ["away", "deleted", "mine"]);
    // They agreed to it.
    assert!(fx.apply(plan).is_empty());
    for name in ["mine", "formatted", "away", "deleted"] {
        assert_eq!(fx.read(name).unwrap(), "0", "{name}");
    }
    assert!(!fx.path("there").exists());
}

#[tokio::test]
async fn a_path_changed_after_the_plan_stays() {
    let mut fx = Fx::new();
    fx.write("a", "0");
    fx.write("b", "0");
    fx.turn("go", &[write("a", "1"), write("b", "1")]).await;
    let plan = fx.plan(1);
    fx.write("a", "just now");
    assert_eq!(fx.apply(plan), ["a: it changed meanwhile"]);
    assert_eq!(fx.read("a").unwrap(), "just now");
    assert_eq!(fx.read("b").unwrap(), "0");
}

/// A directory replaced by a link to `.git/hooks`: undo must not write a
/// hook (finding 2 of the review).
#[tokio::test]
async fn links_lead_nowhere() {
    let mut fx = Fx::new();
    fx.write("dir/pre-commit", "evil");
    fx.write("file", "0");
    fx.write(".git/hooks/x", "");
    fx.turn("go", &[write("dir/pre-commit", "1"), write("file", "1")])
        .await;
    let before = fx.plan(1);
    fs::remove_dir_all(fx.path("dir")).unwrap();
    symlink(fx.path(".git/hooks"), fx.path("dir")).unwrap();
    fs::remove_file(fx.path("file")).unwrap();
    symlink(fx.path(".git/config"), fx.path("file")).unwrap();
    // The plan says so …
    let plan = fx.plan(1);
    let lost: Vec<String> = plan.view.lost.iter().map(|l| l.why.clone()).collect();
    assert_eq!(lost, [LINK_THERE, ELSEWHERE]);
    assert!(plan.view.put_back.is_empty());
    // … and a plan from before does not get past it either.
    assert_eq!(fx.apply(before).len(), 2);
    assert!(!fx.path(".git/hooks/pre-commit").exists());
    assert!(!fx.path(".git/config").exists());
}

#[tokio::test]
async fn rules_of_now_count() {
    let mut fx = Fx::new();
    fx.write("a", "0");
    fx.write(".env", "KEY=0");
    fx.turn("go", &[write("a", "1")]).await;
    // Reading `.env` is denied, changing it is not: it can be put back.
    fx.begin("env");
    let path = fx.path(".env");
    let change = crate::tools::record::Change::Write {
        path: &path,
        dirs: &[],
    };
    fx.env.record.before(Tool::WriteFile, change);
    fs::write(&path, "KEY=1").unwrap();
    fx.env.record.wrote(&path, b"KEY=1");
    fx.store_end();
    fx.undo(1);
    assert_eq!(fx.read(".env").unwrap(), "KEY=0");
    fx.env.permissions = Arc::new(parse_for_test("[permissions.deny]\nedit = [\"a\"]\n", None));
    let plan = fx.plan(1);
    assert!(plan.view.lost[0].why.starts_with("denied: "), "{plan:?}");
    fx.apply(plan);
    assert_eq!(fx.read("a").unwrap(), "1");
}

#[tokio::test]
async fn a_changed_undo_file_and_content_do_no_harm() {
    let mut fx = Fx::new();
    fx.write("a", "0");
    fx.turn("go", &[write("a", "1")]).await;
    let plan = fx.plan(1);
    plan.pending.write(&fx.session).unwrap();
    let file = fx.session.join(PENDING);
    let outside = fx.session.join("victim");
    fs::write(&outside, "v").unwrap();
    let text = fs::read_to_string(&file).unwrap();
    let a = fx.path("a").display().to_string();
    for target in [
        outside.display().to_string(),
        fx.path(".git/hooks/post-commit").display().to_string(),
        "a".to_owned(),
    ] {
        fs::write(&file, text.replace(&a, &target)).unwrap();
        let mut pending = Pending::read(&fx.session).unwrap().unwrap();
        pending.put_back(&fx.session, &fx.store, &fx.env.checker());
        assert_eq!(pending.failed.len(), 1, "{target}");
    }
    assert_eq!(fs::read_to_string(&outside).unwrap(), "v");
    assert!(!fx.path(".git").exists());
    // The content was changed.
    let blob = fs::read_dir(fx.session.join("snapshots/blobs"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap();
    fs::write(blob.path(), "x").unwrap();
    let failed = fx.apply(plan);
    assert!(failed[0].contains("was changed"), "{failed:?}");
    assert_eq!(fx.read("a").unwrap(), "1");
    // One that is not readable.
    fs::write(&file, "{").unwrap();
    assert!(Pending::read(&fx.session).is_err());
}

/// The server can stop after every step: going on has the same result.
#[tokio::test]
async fn going_on_after_a_crash() {
    for done in 0..5 {
        for saved in [false, true] {
            let mut fx = Fx::new();
            fx.write("a", "a0");
            fx.write("b", "b0");
            fx.write("dir/c", "c0");
            fx.turn(
                "go",
                &[
                    write("a", "a1"),
                    mv("a", "b"),
                    write("new/n", "n"),
                    delete("dir"),
                ],
            )
            .await;
            let plan = fx.plan(1);
            let mut first = plan.pending.clone();
            first.write(&fx.session).unwrap();
            // Only the first changes, as if the server stopped there;
            // without `saved`, before it wrote how far it was.
            let all = std::mem::take(&mut first.changes);
            first.changes = all.iter().take(done).cloned().collect();
            let before = fs::read(fx.session.join(PENDING)).unwrap();
            first.put_back(&fx.session, &fx.store, &fx.env.checker());
            assert!(first.failed.is_empty());
            let mut next = plan.pending.clone();
            if saved {
                next.next = first.next;
            } else if done > 0 {
                next.next = first.next - 1;
            }
            fs::write(fx.session.join(PENDING), before).unwrap();
            next.put_back(&fx.session, &fx.store, &fx.env.checker());
            assert!(next.failed.is_empty(), "{done} {saved}: {:?}", next.failed);
            assert_eq!(fx.read("a").unwrap(), "a0", "{done} {saved}");
            assert_eq!(fx.read("b").unwrap(), "b0", "{done} {saved}");
            assert_eq!(fx.read("dir/c").unwrap(), "c0", "{done} {saved}");
            assert!(!fx.path("new").exists());
        }
    }
}

#[tokio::test]
async fn a_file_that_cannot_be_written() {
    let mut fx = Fx::new();
    if nix::unistd::getuid().is_root() {
        eprintln!("skipped: root writes everywhere");
        return;
    }
    fx.write("locked/a", "0");
    fx.write("b", "0");
    fx.turn("go", &[write("locked/a", "1"), write("b", "1")])
        .await;
    let plan = fx.plan(1);
    let dir = fx.path("locked");
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o500)).unwrap();
    let failed = fx.apply(plan);
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(failed.len(), 1, "{failed:?}");
    assert!(failed[0].starts_with("locked/a: "), "{failed:?}");
    assert_eq!(fx.read("b").unwrap(), "0");
}

#[test]
fn commands_that_ran_stay() {
    let call = |id: &str, state, result: Option<&str>| {
        SessionEvent::ToolCall(ToolCallEvent {
            changes: None,
            id: id.into(),
            name: "run_command".into(),
            state,
            summary: None,
            arguments: json!({"command": format!("cmd {id}")}),
            output: None,
            result: result.map(|text| CallResult {
                text: text.into(),
                is_error: false,
            }),
            details: None,
        })
    };
    let log = vec![
        message("one"),
        call("a", CallState::Running, None),
        call("a", CallState::Done, Some("ok")),
        message("two"),
        call("b", CallState::Running, None),
        call("b", CallState::Done, Some("started bg3: cmd b\nrunning")),
        call("c", CallState::Denied, Some("denied")),
    ];
    let live = live_turns(&log);
    assert_eq!(live, [0..3, 3..7]);
    let (ran, jobs) = commands(&log, &live[1..], &[]);
    assert_eq!(ran, ["cmd b"]);
    assert_eq!(jobs, ["bg3"]);
}

#[test]
fn undone_turns_are_not_live() {
    let undone = |turns| SessionEvent::Undone {
        turns,
        first: 1,
        text: String::new(),
        images: Vec::new(),
        context_tokens: 0,
    };
    let log = [
        message("1"),
        message("2"),
        message("3"),
        undone(2),
        message("4"),
    ];
    assert_eq!(live_turns(&log), [0..1, 4..5]);
    assert!(live_turns(&[message("1"), undone(5)]).is_empty());
}

/// A changed file cannot name a tool with weaker rules (review of the
/// build): `read_file` may look into `.git`.
#[tokio::test]
async fn only_the_rules_of_the_file_tools_count() {
    let mut fx = Fx::new();
    fx.write("a", "0");
    fx.write(".git/hooks/x", "");
    fx.turn("go", &[write("a", "1")]).await;
    let plan = fx.plan(1);
    plan.pending.write(&fx.session).unwrap();
    let file = fx.session.join(PENDING);
    let hook = fx.path(".git/hooks/post-commit");
    let mut json: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    for tool in ["read_file", "run_command", "search_files"] {
        let change = &mut json["changes"][0];
        change["tool"] = json!(tool);
        change["steps"][0]["path"] = json!(hook);
        change["steps"][0]["seen"] = json!({"is": "missing"});
        fs::write(&file, json.to_string()).unwrap();
        let mut pending = Pending::read(&fx.session).unwrap().unwrap();
        pending.put_back(&fx.session, &fx.store, &fx.env.checker());
        assert!(!hook.exists(), "{tool}");
        assert_eq!(pending.failed.len(), 1, "{tool}");
    }
}

/// Planning stays fast with many deleted entries.
#[tokio::test]
async fn many_entries_are_planned_quickly() {
    let mut fx = Fx::new();
    fx.begin("go");
    for d in 0..20 {
        for i in 0..900 {
            fx.write(&format!("d{d}/{i}"), "x");
        }
        let (name, arguments) = delete(&format!("d{d}"));
        fx.call(name, &arguments).await;
    }
    fx.store_end();
    let start = std::time::Instant::now();
    let plan = fx.plan(1);
    let took = start.elapsed();
    eprintln!("planned in {took:?}");
    assert_eq!(plan.view.put_back.len(), 20);
    assert!(took < std::time::Duration::from_secs(5), "{took:?}");
}

mod changes;
mod commands;
