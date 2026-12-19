//! The store: what is saved, read back, limited and removed.

use std::os::unix::fs::symlink;

use super::*;

struct Fx {
    tmp: tempfile::TempDir,
    store: Snapshots,
}

impl Fx {
    fn new() -> Fx {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir_all(tmp.path().join("ws")).unwrap();
        let store = Snapshots::new(
            &tmp.path().join("session"),
            Some(tmp.path().join("ws/scratch")),
        );
        Fx { tmp, store }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.tmp.path().join("ws").join(name)
    }

    fn begin(&self, turn: u64) {
        let before = usize::try_from(turn).unwrap() - 1;
        self.store
            .begin(Snapshot::new(turn, before, 0, "hi".into(), Vec::new(), 0));
    }

    /// Writes as a tool does.
    fn write(&self, name: &str, content: &[u8]) {
        let path = self.path(name);
        self.store.before(
            Tool::WriteFile,
            Change::Write {
                path: &path,
                dirs: &[],
            },
        );
        fs::write(&path, content).unwrap();
        self.store.wrote(&path, content);
    }

    fn delete(&self, name: &str) {
        let path = self.path(name);
        self.store
            .before(Tool::DeleteFile, Change::Delete { path: &path });
        if path.is_dir() {
            fs::remove_dir_all(&path).unwrap();
        } else {
            fs::remove_file(&path).unwrap();
        }
        self.store.done();
    }

    fn turns(&self) -> Vec<u64> {
        self.store.list().iter().map(|s| s.turn).collect()
    }

    fn blobs(&self) -> usize {
        fs::read_dir(self.store.dir.join(BLOBS)).map_or(0, Iterator::count)
    }

    fn last(&self) -> Snapshot {
        self.store.list().pop().unwrap()
    }
}

fn mode(path: &Path) -> u32 {
    fs::symlink_metadata(path).unwrap().permissions().mode() & 0o777
}

#[test]
fn files_links_directories_and_modes_read_back() {
    let fx = Fx::new();
    let dir = fx.path("old");
    fs::create_dir_all(dir.join("empty")).unwrap();
    fs::write(dir.join("run.sh"), "#!/bin/sh\n").unwrap();
    fs::set_permissions(dir.join("run.sh"), fs::Permissions::from_mode(0o750)).unwrap();
    symlink("run.sh", dir.join("link")).unwrap();
    fx.begin(1);
    fx.delete("old");
    fx.store.turn_ended();
    let snapshot = fx.last();
    let Kind::Delete { entries } = &snapshot.changes[0].kind else {
        panic!("{snapshot:?}");
    };
    let names: Vec<&str> = entries
        .iter()
        .map(|e| e.path.rsplit('/').next().unwrap())
        .collect();
    assert_eq!(names, ["old", "empty", "link", "run.sh"]);
    assert!(matches!(entries[1].old, Old::Dir { .. }));
    assert_eq!(
        entries[2].old,
        Old::Link {
            target: "run.sh".into()
        }
    );
    let Old::File { hash, mode: saved } = &entries[3].old else {
        panic!("{entries:?}");
    };
    assert_eq!(*saved, 0o750);
    assert_eq!(fx.store.blob(hash).unwrap(), b"#!/bin/sh\n");
    // Private: they hold files as they were.
    assert_eq!(mode(&fx.store.dir), 0o700);
    assert_eq!(mode(&fx.store.dir.join(BLOBS)), 0o700);
    assert_eq!(mode(&fx.store.dir.join(BLOBS).join(hash)), 0o600);
    assert_eq!(mode(&fx.store.file(1)), 0o600);
}

#[test]
fn contents_are_shared_and_second_writes_add_none() {
    let fx = Fx::new();
    fs::write(fx.path("a"), "same").unwrap();
    fs::write(fx.path("b"), "same").unwrap();
    fx.begin(1);
    fx.write("a", b"1");
    fx.write("b", b"1");
    fx.write("a", b"2");
    assert_eq!(fx.last().changes.len(), 2);
    assert_eq!(fx.blobs(), 1);
    // After a delete, the next write is a change of its own.
    fx.delete("a");
    fx.write("a", b"3");
    assert_eq!(fx.last().changes.len(), 4);
    // The scratch directory is left out.
    fs::create_dir_all(fx.path("scratch")).unwrap();
    fx.write("scratch/x", b"1");
    assert_eq!(fx.last().changes.len(), 4);
}

#[test]
fn only_the_last_turns_stay() {
    let fx = Fx::new();
    let most = u64::try_from(MAX_TURNS).unwrap();
    for turn in 1..=most + 2 {
        fs::write(fx.path("f"), format!("{turn}")).unwrap();
        fx.begin(turn);
        fx.write("f", b"new");
        fx.store.turn_ended();
    }
    assert_eq!(fx.turns(), (3..=most + 2).collect::<Vec<_>>());
    // The contents of the others are gone.
    assert_eq!(fx.blobs(), MAX_TURNS);
}

#[test]
fn a_large_file_is_not_saved() {
    let fx = Fx::new();
    let file = fs::File::create(fx.path("big")).unwrap();
    file.set_len(MAX_FILE + 1).unwrap();
    fs::create_dir(fx.path("dir")).unwrap();
    fs::rename(fx.path("big"), fx.path("dir/big")).unwrap();
    fs::write(fx.path("dir/small"), "x").unwrap();
    fx.begin(1);
    let (dir, big, small) = (fx.path("dir"), fx.path("dir/big"), fx.path("dir/small"));
    let write = |path| Change::Write { path, dirs: &[] };
    assert_eq!(
        fx.store.refuses(write(&big)).unwrap(),
        size_text(MAX_FILE + 1)
    );
    assert_eq!(fx.store.refuses(write(&small)), None);
    // In a directory, only that file.
    assert_eq!(
        fx.store.refuses(Change::Delete { path: &dir }).unwrap(),
        format!("big, {}", size_text(MAX_FILE + 1))
    );
    fx.delete("dir");
    let snapshot = fx.last();
    let Kind::Delete { entries } = &snapshot.changes[0].kind else {
        panic!("{snapshot:?}");
    };
    assert!(matches!(entries[1].old, Old::Lost { .. }));
    assert!(matches!(entries[2].old, Old::File { .. }));
}

#[test]
fn the_oldest_go_when_the_session_is_full() {
    let fx = Fx::new();
    fx.store.set_most(10);
    for (turn, content) in [(1, "aaaa"), (2, "bbbb"), (3, "cccc")] {
        fs::write(fx.path("f"), content).unwrap();
        fx.begin(turn);
        fx.write("f", b"n");
        fx.store.turn_ended();
    }
    assert_eq!(fx.turns(), [2, 3]);
    // One change over the limit is not saved, and the others stay.
    fs::write(fx.path("f"), "eleven byte").unwrap();
    fx.begin(4);
    let path = fx.path("f");
    let change = Change::Write {
        path: &path,
        dirs: &[],
    };
    assert_eq!(fx.store.refuses(change).unwrap(), "11 B");
    fx.write("f", b"n");
    assert_eq!(fx.turns(), [2, 3, 4]);
    assert!(matches!(
        &fx.last().changes[0].kind,
        Kind::Write { old: Old::Lost { why }, .. } if why == "11 B"
    ));
}

#[test]
fn old_snapshots_expire() {
    let fx = Fx::new();
    let session = fx.tmp.path().join("session");
    fx.begin(1);
    fx.store.turn_ended();
    let at = fx.last().at;
    expire(&session, at + MAX_AGE);
    assert_eq!(fx.turns(), [1]);
    // An undo that is not finished keeps them.
    fs::write(session.join("undo.json"), "{}").unwrap();
    expire(&session, at + MAX_AGE + 1);
    assert_eq!(fx.turns(), [1]);
    fs::remove_file(session.join("undo.json")).unwrap();
    fs::write(session.join("history.jsonl"), "").unwrap();
    expire(&session, at + MAX_AGE + 1);
    assert!(!fx.store.dir.exists());
    assert!(session.join("history.jsonl").exists());
}

#[test]
fn saving_that_fails_is_said_once() {
    let fx = Fx::new();
    fs::write(fx.path("f"), "old").unwrap();
    fx.begin(1);
    // A file where the contents go.
    fs::write(fx.store.dir.join(BLOBS), "").unwrap();
    fx.write("f", b"new");
    let problem = fx.store.take_problem().unwrap();
    assert!(
        problem.starts_with("cannot save what undo needs"),
        "{problem}"
    );
    fx.delete("f");
    assert_eq!(fx.store.take_problem(), None);
    assert!(matches!(
        &fx.last().changes[0].kind,
        Kind::Write {
            old: Old::Lost { .. },
            ..
        }
    ));
}

#[test]
fn the_end_of_a_turn_follows_the_files() {
    let fx = Fx::new();
    fx.begin(1);
    fx.write("a", b"1");
    let (from, to) = (fx.path("a"), fx.path("b"));
    fx.store.before(
        Tool::MoveFile,
        Change::Move {
            from: &from,
            to: &to,
            dirs: &[],
        },
    );
    fs::rename(&from, &to).unwrap();
    fx.store.done();
    // A formatter of the turn changes it.
    fs::write(&to, "formatted").unwrap();
    fx.store.turn_ended();
    let Kind::Write { new, end, .. } = &fx.last().changes[0].kind.clone() else {
        panic!();
    };
    assert_eq!(*new, Some(hash(b"1")));
    assert_eq!(
        *end,
        Some(State::File {
            hash: hash(b"formatted")
        })
    );
}

#[test]
fn nothing_is_opened_that_blocks() {
    let fx = Fx::new();
    fx.begin(1);
    fx.write("f", b"1");
    let path = fx.path("f");
    fs::remove_file(&path).unwrap();
    let made = std::process::Command::new("mkfifo").arg(&path).status();
    if !made.is_ok_and(|s| s.success()) {
        eprintln!("skipped: mkfifo is not available");
        return;
    }
    fx.store.turn_ended();
    assert!(matches!(State::of(&path), State::Other { .. }));
}

#[test]
fn contents_are_checked() {
    let fx = Fx::new();
    fs::write(fx.path("f"), "old").unwrap();
    fx.begin(1);
    fx.write("f", b"new");
    let name = hash(b"old");
    let file = fx.store.dir.join(BLOBS).join(&name);
    fs::write(&file, "bad").unwrap();
    assert!(fx.store.blob(&name).unwrap_err().contains("was changed"));
    assert!(fx.store.blob("../../history.jsonl").is_err());
}
