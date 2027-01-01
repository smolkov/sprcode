//! States recorded, compared, read back and removed, with the real `git`.

use std::os::unix::fs::{PermissionsExt, symlink};
use std::process::Command;
use std::sync::Arc;

use crate::config::permissions::parse_for_test;
use crate::permissions::Workspace;

use super::*;

struct Fx {
    tmp: tempfile::TempDir,
    env: Env,
    tree: Worktree,
}

fn until() -> Until {
    Until {
        deadline: Instant::now() + Duration::from_secs(60),
        cancel: CancellationToken::new(),
    }
}

impl Fx {
    fn new() -> Fx {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("ws");
        fs::create_dir_all(&root).unwrap();
        let rules =
            "[permissions]\nread_file = \"allow\"\n[permissions.deny]\nread = [\".env*\"]\n";
        let env = Env {
            permissions: Arc::new(parse_for_test(rules, None)),
            session: Arc::default(),
            workspace: Arc::new(Workspace::new(&root, &[], None).unwrap()),
            lsp: None,
            jobs: Arc::default(),
            record: Default::default(),
            images: None,
            saved: Arc::default(),
            saved_rules: Arc::default(),
            tools_off: Arc::default(),
        };
        let tree = Fx::session(&tmp, &env, "one");
        Fx { tmp, env, tree }
    }

    fn session(tmp: &tempfile::TempDir, env: &Env, name: &str) -> Worktree {
        Worktree::new(
            &tmp.path().join("state"),
            env.workspace.root(),
            name,
            Vec::new(),
        )
    }

    fn path(&self, name: &str) -> PathBuf {
        self.env.workspace.root().join(name)
    }

    fn write(&self, name: &str, content: impl AsRef<[u8]>) {
        let path = self.path(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    fn record(&self) -> Recorded {
        self.tree.record(&self.env, None, &until()).unwrap()
    }

    fn diff(&self, a: &Recorded, b: &Recorded) -> Vec<Difference> {
        self.tree.compare(&a.tree, &b.tree, &until()).unwrap()
    }

    fn names(&self, a: &Recorded, b: &Recorded) -> Vec<String> {
        self.diff(a, b).into_iter().map(|d| d.path).collect()
    }

    fn content(&self, id: &str) -> Result<Vec<u8>, String> {
        let mut got = None;
        self.tree
            .contents(&[id.to_owned()], &until(), |_, c| got = Some(c))
            .unwrap();
        got.unwrap()
    }

    fn git(&self, dir: &Path, args: &[&str]) {
        let out = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[test]
fn created_changed_deleted_links_and_modes() {
    let fx = Fx::new();
    fx.write("a", "one");
    fx.write("gone", "old");
    fx.write("run", "x");
    fx.write("d/f", "in a directory");
    fx.write("odd", "x");
    fs::set_permissions(fx.path("odd"), fs::Permissions::from_mode(0o600)).unwrap();
    symlink("a", fx.path("link")).unwrap();
    let before = fx.record();
    // The others depend on the umask.
    assert_eq!(before.modes.get("odd"), Some(&0o600));
    fx.write("a", "two");
    fx.write("new\nline \\ name", "n");
    fx.write("git~1", "n");
    fs::remove_file(fx.path("gone")).unwrap();
    fs::set_permissions(fx.path("run"), fs::Permissions::from_mode(0o755)).unwrap();
    fs::remove_file(fx.path("link")).unwrap();
    symlink("d", fx.path("link")).unwrap();
    let after = fx.record();
    let diff = fx.diff(&before, &after);
    let get = |name: &str| diff.iter().find(|d| d.path == name).unwrap();
    assert_eq!(diff.len(), 6, "{diff:?}");
    let a = get("a");
    assert_eq!(fx.content(&a.old.as_ref().unwrap().id).unwrap(), b"one");
    assert_eq!(fx.content(&a.new.as_ref().unwrap().id).unwrap(), b"two");
    assert_eq!(get("new\nline \\ name").old, None);
    assert_eq!(get("git~1").old, None);
    assert_eq!(get("gone").new, None);
    let run = get("run");
    let kind = |o: &Option<Object>| o.as_ref().unwrap().kind;
    assert_eq!(kind(&run.old), ObjectKind::File { executable: false });
    assert_eq!(kind(&run.new), ObjectKind::File { executable: true });
    let link = get("link");
    assert_eq!(kind(&link.old), ObjectKind::Link);
    assert_eq!(fx.content(&link.old.as_ref().unwrap().id).unwrap(), b"a");
}

#[test]
fn files_become_directories_and_directories_links() {
    let fx = Fx::new();
    fx.write("f", "file");
    fx.write("d/x", "x");
    fx.write("e/x", "y");
    let before = fx.record();
    fs::remove_file(fx.path("f")).unwrap();
    fx.write("f/inner", "i");
    fs::remove_dir_all(fx.path("d")).unwrap();
    symlink("e", fx.path("d")).unwrap();
    let middle = fx.record();
    let mut names = fx.names(&before, &middle);
    names.sort();
    assert_eq!(names, ["d", "d/x", "f", "f/inner"]);
    fs::remove_file(fx.path("d")).unwrap();
    fs::remove_dir_all(fx.path("f")).unwrap();
    fx.write("d/x", "x");
    fx.write("f", "file");
    assert_eq!(fx.record().tree, before.tree);
}

#[test]
fn a_change_of_the_same_size_right_after_a_state_is_seen() {
    let fx = Fx::new();
    fx.write("a", "000");
    let mut last = fx.record();
    for n in 1..20 {
        fx.write("a", format!("{n:03}"));
        let now = fx.record();
        assert_eq!(fx.names(&last, &now), ["a"], "{n}");
        last = now;
    }
}

/// The copy of an index must be as old as the index: Git trusts the times of
/// files that are older than it.
#[test]
fn a_new_session_sees_a_change_right_after_the_state_it_starts_from() {
    let fx = Fx::new();
    // The state and both contents within one second, as Git compares those.
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap();
    let rest = Duration::from_secs(1) - Duration::from_nanos(now.subsec_nanos().into());
    // File times lag behind by a tick of the kernel.
    std::thread::sleep(rest + Duration::from_millis(50));
    fx.write("a", "one");
    fx.record();
    fx.write("a", "two");
    std::thread::sleep(Duration::from_millis(1100));
    let other = Fx::session(&fx.tmp, &fx.env, "two");
    let first = other.record(&fx.env, None, &until()).unwrap();
    fx.write("a", "three");
    let second = other.record(&fx.env, None, &until()).unwrap();
    let diff = fx.diff(&first, &second);
    let old = diff[0].old.as_ref().unwrap();
    assert_eq!(fx.content(&old.id).unwrap(), b"two");
}

#[test]
fn attributes_of_the_workspace_do_not_count() {
    let fx = Fx::new();
    let marker = fx.tmp.path().join("ran");
    fx.write(
        ".gitattributes",
        "*.txt text eol=crlf ident filter=evil\n*.u working-tree-encoding=UTF-16\n",
    );
    fx.git(fx.env.workspace.root(), &["init", "-q"]);
    let evil = format!("touch {}; cat", marker.display());
    let root = fx.env.workspace.root().to_path_buf();
    fx.git(&root, &["config", "filter.evil.clean", &evil]);
    fx.git(&root, &["config", "core.fsmonitor", &evil]);
    let before = fx.record();
    fx.write("a.txt", "one\r\ntwo\n$Id$\n");
    fx.write("b.u", [0xff, 0x00, 0x01]);
    let after = fx.record();
    for d in fx.diff(&before, &after) {
        let bytes = fs::read(fx.path(&d.path)).unwrap();
        let new = d.new.unwrap();
        assert_eq!(new.id, object_name(&bytes), "{}", d.path);
        assert_eq!(fx.content(&new.id).unwrap(), bytes);
    }
    assert!(!marker.exists());
}

#[test]
fn hooks_and_settings_planted_in_the_repository_do_not_count() {
    let fx = Fx::new();
    fx.write("a", "1");
    fx.record();
    let marker = fx.tmp.path().join("ran");
    let git = fx.tree.git.git_dir.clone();
    fs::create_dir_all(git.join("hooks")).unwrap();
    let hook = git.join("hooks/reference-transaction");
    fs::write(&hook, format!("#!/bin/sh\ntouch {}\n", marker.display())).unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(
        git.join("config"),
        "[core]\n\trepositoryformatversion = 1\n",
    )
    .unwrap();
    fs::write(git.join("info/attributes"), "* filter=x\n").unwrap();
    fx.write("a", "2");
    fx.record();
    assert!(!marker.exists());
    assert_eq!(fs::read_to_string(git.join("config")).unwrap(), CONFIG);
}

#[test]
fn the_users_repository_stays_as_it_is() {
    fn all(dir: &Path, out: &mut Vec<(PathBuf, Vec<u8>, SystemTime)>) {
        for e in fs::read_dir(dir).unwrap().flatten() {
            if e.path().is_dir() {
                all(&e.path(), out);
            } else {
                let at = e.metadata().unwrap().modified().unwrap();
                out.push((e.path(), fs::read(e.path()).unwrap(), at));
            }
        }
        out.sort();
    }
    let fx = Fx::new();
    let root = fx.env.workspace.root().to_path_buf();
    fx.git(&root, &["init", "-q"]);
    fx.write("a", "1");
    // A repository in the workspace is plain files.
    fx.git(&root, &["init", "-q", "sub"]);
    fx.write("sub/f", "1");
    fx.git(&root.join("sub"), &["add", "f"]);
    fx.git(&root.join("sub"), &["commit", "-q", "-m", "x"]);
    let mut was = Vec::new();
    all(&root.join(".git"), &mut was);
    let before = fx.record();
    assert_eq!(before.head, None);
    fx.write("sub/f", "2");
    fx.write("a", "2");
    let after = fx.record();
    assert_eq!(fx.names(&before, &after), ["a", "sub/f"]);
    let mut is = Vec::new();
    all(&root.join(".git"), &mut is);
    assert_eq!(was, is);
    fx.git(&root, &["add", "a"]);
    fx.git(&root, &["commit", "-q", "-m", "x"]);
    assert!(fx.record().head.is_some());
}

#[test]
fn what_cannot_be_saved_does_not_stop_the_others() {
    let mut fx = Fx::new();
    fx.tree.limits.file = 10;
    fx.write(".env", "SECRET=1");
    fx.write("large", "12345678901");
    fx.write("shut", "x");
    fs::set_permissions(fx.path("shut"), fs::Permissions::from_mode(0o000)).unwrap();
    fx.write(".GIT/f", "x");
    symlink("a", fx.path(".gitmodules")).unwrap();
    let fifo = Command::new("mkfifo").arg(fx.path("fifo")).status();
    let fifo = fifo.is_ok_and(|s| s.success());
    fx.write("ok", "1");
    let before = fx.record();
    // Root reads every file.
    let shut = fs::read(fx.path("shut")).is_err();
    let mut wanted = vec![".GIT/f", ".env", ".gitmodules", "large"];
    wanted.extend(shut.then_some("shut"));
    wanted.extend(fifo.then_some("fifo"));
    wanted.sort_unstable();
    let mut got: Vec<&str> = before.unsaved.keys().map(String::as_str).collect();
    got.sort_unstable();
    assert_eq!(got, wanted);
    fx.write(".env", "SECRET=22");
    fx.write("ok", "2");
    fx.write("large2", "12345678901");
    fs::remove_file(fx.path("large")).unwrap();
    let after = fx.record();
    let diff = fx.diff(&before, &after);
    assert_eq!(diff.len(), 1);
    assert_eq!(
        touched(&before, &after, &diff),
        [
            (".env".to_owned(), Touched::Changed),
            ("large".to_owned(), Touched::Deleted),
            ("large2".to_owned(), Touched::Created),
        ]
    );
}

#[test]
fn ignored_files_are_left_out() {
    let fx = Fx::new();
    fx.write(".gitignore", "target/\n");
    fx.write("a", "1");
    let before = fx.record();
    fx.write("target/x", "1");
    let after = fx.record();
    assert_eq!(before.tree, after.tree);
    assert!(after.unsaved.is_empty());
}

#[test]
fn limits_time_and_cancel() {
    let mut fx = Fx::new();
    for n in 0..5 {
        fx.write(&format!("f{n}"), n.to_string());
    }
    fx.tree.limits.files = 4;
    let e = fx.tree.record(&fx.env, None, &until()).unwrap_err();
    assert_eq!(e, Skip::TooMany(4));
    assert!(e.lasts());
    fx.tree.limits.files = 5;
    let late = Until {
        deadline: Instant::now(),
        cancel: CancellationToken::new(),
    };
    let e = fx.tree.record(&fx.env, None, &late).unwrap_err();
    assert_eq!(e, Skip::Slow);
    let stopped = until();
    stopped.cancel.cancel();
    let e = fx.tree.record(&fx.env, None, &stopped).unwrap_err();
    assert_eq!(e, Skip::Cancelled);
    fx.record();
}

fn program(fx: &Fx, name: &str, body: &str) -> PathBuf {
    let path = fx.tmp.path().join(name);
    fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

#[test]
fn without_git_with_an_old_one_and_with_one_that_hangs() {
    let mut fx = Fx::new();
    fx.write("a", "1");
    fx.tree.set_program(&fx.tmp.path().join("none"));
    let e = fx.tree.record(&fx.env, None, &until()).unwrap_err();
    assert_eq!(e, Skip::NoGit);
    let old = program(&fx, "old", "echo git version 2.28.1");
    fx.tree.set_program(&old);
    let e = fx.tree.record(&fx.env, None, &until()).unwrap_err();
    assert_eq!(e, Skip::OldGit("2.28.1".into()));
    let hangs = program(&fx, "hangs", "exec sleep 60");
    fx.tree.set_program(&hangs);
    let started = Instant::now();
    let short = Until {
        deadline: started + Duration::from_millis(300),
        cancel: CancellationToken::new(),
    };
    let e = fx.tree.record(&fx.env, None, &short).unwrap_err();
    assert_eq!(e, Skip::Slow);
    assert!(started.elapsed() < Duration::from_secs(10));
    fx.tree.set_program(Path::new("git"));
    fx.record();
}

#[test]
fn locks_of_a_stopped_call_and_a_broken_index_heal() {
    let fx = Fx::new();
    fx.write("a", "1");
    let first = fx.record();
    fs::write(with_end(&fx.tree.index(), ".lock"), "").unwrap();
    fs::write(fx.tree.refs().join("last.lock"), "").unwrap();
    assert_eq!(fx.record().tree, first.tree);
    fs::write(fx.tree.index(), "broken").unwrap();
    assert!(fx.tree.record(&fx.env, None, &until()).is_err());
    assert_eq!(fx.record().tree, first.tree);
}

#[test]
fn removing_one_session_leaves_the_other_whole() {
    let fx = Fx::new();
    fx.write("only", "one session names this");
    fx.write("s/t", "x");
    fx.record();
    let two = Fx::session(&fx.tmp, &fx.env, "two");
    fx.write("only", "changed");
    two.record(&fx.env, Some((1, "0-before")), &until())
        .unwrap();
    assert!(two.is_warm());
    let state = fx.tmp.path().join("state");
    let cancel = CancellationToken::new();
    // Session one goes; the contents only its index named go too.
    let old = object_name(b"one session names this");
    assert!(fx.content(&old).is_ok());
    sweep(&state, &[], &cancel, |root, name| {
        assert_eq!(root, fx.env.workspace.root());
        name == "two"
    });
    assert!(!fx.tree.is_warm());
    let mut got = None;
    two.contents(std::slice::from_ref(&old), &until(), |_, c| got = Some(c))
        .unwrap();
    assert!(got.unwrap().is_err());
    // The other one goes on, although nothing of its files changed.
    fx.write("n", "new");
    let now = two.record(&fx.env, Some((1, "0-after")), &until()).unwrap();
    assert!(two.has(&now.tree, &until()));
    assert_eq!(two.turns(), [1]);
    sweep(&state, &[], &cancel, |_, _| false);
    assert_eq!(subdirs(&state.join(WORKSPACES)), Vec::<PathBuf>::new());
    fx.record();
}

#[test]
fn over_the_disk_limit_the_oldest_turns_lose_their_states() {
    let mut fx = Fx::new();
    let mut trees = Vec::new();
    for turn in 1..=8u64 {
        // Not compressible.
        let bytes: Vec<u8> = (0..2000u64)
            .flat_map(|n| sha256(&(turn * 10_000 + n).to_le_bytes()))
            .collect();
        fx.write("a", bytes);
        let place = Some((turn, "0-before"));
        trees.push(fx.tree.record(&fx.env, place, &until()).unwrap().tree);
        std::thread::sleep(Duration::from_millis(15));
    }
    fx.tree.limits.disk = 300_000;
    fx.tree.trim(Some(8), &until()).unwrap();
    assert!(!fx.tree.has(&trees[0], &until()));
    assert!(fx.tree.has(&trees[7], &until()));
    fx.tree.limits.disk = 10;
    let e = fx.tree.trim(Some(8), &until()).unwrap_err();
    assert_eq!(e, Skip::TooBig(10));
    assert_eq!(fx.tree.turns(), [8]);
}

#[test]
fn a_changed_object_or_name_is_refused() {
    let fx = Fx::new();
    fx.write("a", "1");
    let state = fx.record();
    // Another content under the name.
    let (one, two) = (object_name(b"1"), object_name(b"2"));
    fx.write("a", "2");
    fx.record();
    let file = |id: &str| {
        fx.tree
            .git
            .git_dir
            .join("objects")
            .join(&id[..2])
            .join(&id[2..])
    };
    fs::remove_file(file(&one)).unwrap();
    fs::copy(file(&two), file(&one)).unwrap();
    let got = fx
        .tree
        .contents(std::slice::from_ref(&one), &until(), |_, c| {
            assert!(c.is_err());
        });
    // Git may stop at it, or give it: neither is used.
    let _ = got;
    let e = fx.tree.compare("--output=/tmp/x", &state.tree, &until());
    assert!(e.is_err());
    assert!(!fx.tree.has("HEAD", &until()));
    assert!(
        fx.tree
            .contents(&["HEAD".into()], &until(), |_, _| {})
            .is_err()
    );
}

#[test]
fn the_repository_is_private() {
    let fx = Fx::new();
    fx.write("a", "1");
    fx.record();
    for dir in [&fx.tree.dir, &fx.tree.git.git_dir] {
        assert_eq!(fs::metadata(dir).unwrap().mode() & 0o777, 0o700);
    }
}

/// By hand, with the store on a disk: `SPRCODE_BENCH=/dir/on/disk cargo test
/// --release worktree::tests::times -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement"]
fn times() {
    let base = PathBuf::from(std::env::var_os("SPRCODE_BENCH").unwrap());
    let count: usize = std::env::var("SPRCODE_BENCH_FILES").map_or(50_000, |n| n.parse().unwrap());
    let mut fx = Fx::new();
    let tmp = tempfile::tempdir_in(base).unwrap();
    let root = tmp.path().join("ws");
    for n in 0..count {
        let dir = root.join(format!("d{}/e{}", n / 2000, n / 40 % 50));
        if n % 40 == 0 {
            fs::create_dir_all(&dir).unwrap();
        }
        let line = format!("fn number_{n}() {{ println!(\"{}\"); }}\n", n * 7919);
        fs::write(dir.join(format!("f{n}.rs")), line.repeat(1 + n % 200)).unwrap();
    }
    fx.env.workspace = Arc::new(Workspace::new(&root, &[], None).unwrap());
    fx.tree = Fx::session(&tmp, &fx.env, "one");
    let time = |what: &str| {
        let started = Instant::now();
        let long = Until {
            deadline: started + Duration::from_secs(600),
            cancel: CancellationToken::new(),
        };
        let state = fx.tree.record(&fx.env, None, &long).unwrap();
        println!("{what}: {:?}", started.elapsed());
        state
    };
    time("first state");
    let before = time("nothing changed");
    time("nothing changed again");
    for n in (0..count).step_by(count / 100) {
        let dir = root.join(format!("d{}/e{}", n / 2000, n / 40 % 50));
        fs::write(dir.join(format!("f{n}.rs")), "changed\n").unwrap();
    }
    let after = time("100 files changed");
    let started = Instant::now();
    fx.find_only();
    println!("the walk alone: {:?}", started.elapsed());
    let started = Instant::now();
    assert_eq!(fx.diff(&before, &after).len(), 100);
    println!("compare: {:?}", started.elapsed());
    println!("on disk: {} bytes", size(&fx.tree.git.git_dir));
    let started = Instant::now();
    prune(&fx.tree.git, &until()).unwrap();
    println!("prune: {:?}", started.elapsed());
}

impl Fx {
    fn find_only(&self) {
        self.tree.find(&self.env, &until()).unwrap();
    }
}
