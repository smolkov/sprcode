//! Snapshots for undo (RFC 0045; see `spec/sessions.md`, "Undo"): one per
//! user turn in `snapshots/` of the session's directory, with what the file
//! tools were about to change, and the old contents as `blobs/<sha256>`.

use std::collections::HashSet;
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use crate::clock::now_ms;
use crate::config::Tool;
use crate::git::Until;
use crate::image::{hex, sha256, size_text};
use crate::sync::lock;
use crate::tools::Env;
use crate::tools::changes::Changes;
use crate::tools::record::{Change, Recorder};
use crate::tools::todo::Task;
use crate::turn::UserInput;

use super::commands::{Command, Commands};
use super::worktree::{Recorded, Worktree};

/// The directory in the session's.
const SNAPSHOTS: &str = "snapshots";
const BLOBS: &str = "blobs";
/// The version of the files.
const FORMAT: u32 = 1;

/// The most turns kept.
pub const MAX_TURNS: usize = 20;
/// The largest file saved or hashed, in bytes.
pub const MAX_FILE: u64 = 8 << 20;
/// The most bytes of contents kept for one session.
pub const MAX_SESSION: u64 = 256 << 20;
/// How long snapshots stay after the newest one was made, in milliseconds.
pub const MAX_AGE: u64 = 30 * 24 * 60 * 60 * 1000;

/// What is at a path, as far as undo needs to tell it from something else.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum State {
    Missing,
    File {
        hash: String,
    },
    Link {
        target: String,
    },
    Dir,
    /// Not looked into: a file over [`MAX_FILE`], a FIFO, a device, or one
    /// that cannot be read.
    Other {
        size: u64,
        modified: u64,
    },
}

impl State {
    /// Looks at `path`; a link is not followed, and nothing is opened that
    /// could block.
    pub fn of(path: &Path) -> State {
        let meta = match fs::symlink_metadata(path) {
            Ok(meta) => meta,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return State::Missing,
            // A parent that is a file: nothing is there either.
            Err(e) if e.kind() == io::ErrorKind::NotADirectory => return State::Missing,
            Err(_) => {
                return State::Other {
                    size: 0,
                    modified: 0,
                };
            }
        };
        let other = State::Other {
            size: meta.len(),
            modified: meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .and_then(|d| u64::try_from(d.as_nanos()).ok())
                .unwrap_or(0),
        };
        if meta.is_dir() {
            return State::Dir;
        }
        if meta.is_symlink() {
            return match fs::read_link(path).ok().and_then(|t| text(&t)) {
                Some(target) => State::Link { target },
                None => other,
            };
        }
        if !meta.is_file() || meta.len() > MAX_FILE {
            return other;
        }
        match read_file(path) {
            Ok(bytes) => State::File { hash: hash(&bytes) },
            Err(_) => other,
        }
    }
}

/// What was at a path before a change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "was", rename_all = "snake_case")]
pub enum Old {
    Missing,
    File {
        hash: String,
        mode: u32,
    },
    Link {
        target: String,
    },
    /// A file a command changed, in the repository of the workspace.
    Object {
        id: String,
        hash: String,
        /// `None` keeps the mode of the file that is there.
        mode: Option<u32>,
        executable: bool,
    },
    Dir {
        mode: u32,
    },
    /// It could not be saved.
    Lost {
        why: String,
    },
}

impl Old {
    /// What is at the path once this is put back.
    pub fn state(&self) -> Option<State> {
        Some(match self {
            Old::Missing => State::Missing,
            Old::File { hash, .. } | Old::Object { hash, .. } => State::File { hash: hash.clone() },
            Old::Link { target } => State::Link {
                target: target.clone(),
            },
            Old::Dir { .. } => State::Dir,
            Old::Lost { .. } => return None,
        })
    }
}

/// One entry of something deleted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub path: String,
    pub old: Old,
}

/// One change of a turn, with resolved paths.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Saved {
    pub tool: Tool,
    #[serde(flatten)]
    pub kind: Kind,
    /// Directories made for it, outermost first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dirs: Vec<String>,
    /// The tool finished it; a crash or an error leaves it open.
    #[serde(default)]
    pub done: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "snake_case")]
pub enum Kind {
    Write {
        path: String,
        old: Old,
        /// The hash of the last write of the turn.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        new: Option<String>,
        /// What was there when the turn ended, wherever later moves of the
        /// turn took it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        end: Option<State>,
    },
    Move {
        from: String,
        to: String,
        /// The file or link it replaced.
        replaced: Old,
    },
    /// The path itself first, then what was below it, parents first.
    Delete { entries: Vec<Entry> },
    /// A foreground command (RFC 0066).
    Command(Box<Command>),
}

/// The state of a session before a turn, and the turn's file changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    format: u32,
    /// The number of the turn; never given twice in a session.
    pub turn: u64,
    /// Milliseconds since 1970.
    pub at: u64,
    /// Turns the conversation had before it, undone ones not counted: two
    /// snapshots with a turn between them that has none can be told.
    pub before: usize,
    /// Records in `history.jsonl` before the turn.
    pub records: usize,
    /// The message, with its secrets hidden and without image bytes.
    pub message: UserInput,
    pub tasks: Vec<Task>,
    pub context_tokens: u64,
    #[serde(default)]
    pub changes: Vec<Saved>,
}

impl Snapshot {
    pub fn new(
        turn: u64,
        before: usize,
        records: usize,
        message: UserInput,
        tasks: Vec<Task>,
        context_tokens: u64,
    ) -> Snapshot {
        Snapshot {
            format: FORMAT,
            turn,
            at: now_ms(),
            before,
            records,
            message,
            tasks,
            context_tokens,
            changes: Vec::new(),
        }
    }

    fn blobs(&self) -> impl Iterator<Item = &str> {
        self.changes
            .iter()
            .flat_map(|change| -> Box<dyn Iterator<Item = &Old>> {
                match &change.kind {
                    Kind::Write { old, .. } => Box::new(std::iter::once(old)),
                    Kind::Move { replaced, .. } => Box::new(std::iter::once(replaced)),
                    Kind::Delete { entries } => Box::new(entries.iter().map(|e| &e.old)),
                    Kind::Command(_) => Box::new(std::iter::empty()),
                }
            })
            .filter_map(|old| match old {
                Old::File { hash, .. } => Some(hash.as_str()),
                _ => None,
            })
    }
}

#[derive(Default)]
struct Inner {
    /// The snapshot of the running turn.
    current: Option<Snapshot>,
    /// The last change given to `before` was kept.
    open: bool,
    /// The state before the command that runs, and its place among the
    /// changes and among the commands of the turn.
    running: Option<(usize, usize, Recorded)>,
    /// What to tell the user, and whether that was done.
    problem: Option<String>,
    told: bool,
    /// The history could not be saved: the numbers of records are wrong.
    off: bool,
    /// [`MAX_SESSION`]; less in tests.
    most: u64,
}

/// The snapshots of one session.
pub struct Snapshots {
    dir: PathBuf,
    /// Changes in the scratch directory are not kept.
    scratch: Option<PathBuf>,
    inner: Mutex<Inner>,
    /// The repository with what commands changed (RFC 0066).
    tree: Option<Worktree>,
    /// Records commands; `None` when that is turned off.
    commands: Option<Arc<Commands>>,
}

impl Snapshots {
    /// `session` is the session's directory.
    pub fn new(session: &Path, scratch: Option<PathBuf>) -> Snapshots {
        Snapshots {
            dir: session.join(SNAPSHOTS),
            scratch,
            inner: Mutex::new(Inner {
                most: MAX_SESSION,
                ..Inner::default()
            }),
            tree: None,
            commands: None,
        }
    }

    /// With the repository of the workspace; `record` says whether new
    /// commands are recorded in it.
    pub fn with_commands(mut self, tree: Worktree, record: bool) -> Snapshots {
        self.commands = record.then(|| Arc::new(Commands::new(tree.clone())));
        self.tree = Some(tree);
        self
    }

    #[cfg(test)]
    pub fn with_recorder(mut self, tree: Worktree, commands: Commands) -> Snapshots {
        self.commands = Some(Arc::new(commands));
        self.tree = Some(tree);
        self
    }

    pub fn tree(&self) -> Option<&Worktree> {
        self.tree.as_ref()
    }

    #[cfg(test)]
    pub fn set_most(&self, most: u64) {
        lock(&self.inner).most = most;
    }

    /// Starts the snapshot of a turn. If it cannot be saved, the turn has
    /// none.
    pub fn begin(&self, snapshot: Snapshot) {
        let mut inner = lock(&self.inner);
        inner.current = None;
        if inner.off {
            return;
        }
        match self.write(&snapshot) {
            Ok(()) => inner.current = Some(snapshot),
            Err(e) => problem(&mut inner, &e),
        }
    }

    /// The history could not be saved, so going back to a number of its
    /// records would be wrong: no more undo in this session until it is
    /// loaded again.
    pub fn turn_off(&self) {
        let mut inner = lock(&self.inner);
        inner.off = true;
        inner.current = None;
        if let Err(e) = remove_dir(&self.dir) {
            tracing::warn!("removing snapshots: {e}");
        }
        if let Some(tree) = &self.tree
            && let Err(e) = tree.remove(None)
        {
            tracing::warn!("removing saved states: {e}");
        }
    }

    /// The saved snapshots, oldest first. One that cannot be read ends the
    /// list before it: going back over it would miss its changes.
    pub fn list(&self) -> Vec<Snapshot> {
        let mut found = Vec::new();
        for turn in self.turns().into_iter().rev() {
            match self.read(turn) {
                Ok(snapshot) => found.push(snapshot),
                Err(e) => {
                    tracing::warn!("snapshot left out: {e}");
                    break;
                }
            }
        }
        found.reverse();
        found
    }

    /// The turns that have a file, in order.
    fn turns(&self) -> Vec<u64> {
        let mut turns: Vec<u64> = fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let name = e.file_name();
                name.to_str()?.strip_suffix(".json")?.parse().ok()
            })
            .collect();
        turns.sort_unstable();
        turns
    }

    fn file(&self, turn: u64) -> PathBuf {
        self.dir.join(format!("{turn}.json"))
    }

    fn read(&self, turn: u64) -> Result<Snapshot, String> {
        let path = self.file(turn);
        let failed = |e: String| format!("{}: {e}", path.display());
        let bytes = fs::read(&path).map_err(|e| failed(e.to_string()))?;
        let snapshot: Snapshot =
            serde_json::from_slice(&bytes).map_err(|e| failed(e.to_string()))?;
        if snapshot.format != FORMAT {
            return Err(failed(format!("format {}", snapshot.format)));
        }
        Ok(snapshot)
    }

    fn write(&self, snapshot: &Snapshot) -> Result<(), String> {
        let bytes = serde_json::to_vec(snapshot).map_err(|e| e.to_string())?;
        write_private(&self.dir, &self.file(snapshot.turn), &bytes)
    }

    /// Removes the snapshots of `turns`, then the contents nothing names.
    pub fn remove(&self, turns: &[u64]) -> Result<(), String> {
        for turn in turns {
            remove_file(&self.file(*turn))?;
        }
        self.sweep();
        Ok(())
    }

    /// The content with this hash, checked.
    pub fn blob(&self, wanted: &str) -> Result<Vec<u8>, String> {
        // The name comes from a file: it must not lead elsewhere.
        if wanted.len() != 64 || !wanted.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("the saved content has no valid name".into());
        }
        let bytes = read_file(&self.dir.join(BLOBS).join(wanted))
            .map_err(|e| format!("the saved content: {e}"))?;
        if hash(&bytes) == wanted {
            Ok(bytes)
        } else {
            Err("the saved content was changed".into())
        }
    }

    /// The content of a file a command changed, checked against its name.
    pub fn object(&self, id: &str) -> Result<Vec<u8>, String> {
        let gone = || "the saved content is gone".to_owned();
        let tree = self.tree.as_ref().ok_or_else(gone)?;
        let until = Until {
            deadline: Instant::now() + Duration::from_secs(10),
            cancel: CancellationToken::new(),
        };
        let mut found = Err(gone());
        tree.contents(&[id.to_owned()], &until, |_, content| found = content)
            .map_err(|e| e.reason())?;
        found
    }

    fn save_blob(&self, bytes: &[u8]) -> Result<String, String> {
        let name = hash(bytes);
        let dir = self.dir.join(BLOBS);
        let path = dir.join(&name);
        // A file cut by a power loss is written again.
        if fs::symlink_metadata(&path).is_ok_and(|m| m.is_file() && m.len() == bytes.len() as u64) {
            return Ok(name);
        }
        write_private(&dir, &path, bytes)?;
        Ok(name)
    }

    /// The bytes of all contents.
    fn size_of_blobs(&self) -> u64 {
        dir_size(&self.dir.join(BLOBS))
    }

    /// Removes contents no snapshot names. Keeps all of them when a
    /// snapshot cannot be read.
    fn sweep(&self) {
        if let Some(tree) = &self.tree {
            let turns = self.turns();
            let mut gone = tree.turns();
            gone.retain(|turn| !turns.contains(turn));
            if let Err(e) = tree.remove(Some(&gone)) {
                tracing::warn!("removing saved states: {e}");
            }
        }
        let mut used = HashSet::new();
        for turn in self.turns() {
            match self.read(turn) {
                Ok(snapshot) => used.extend(snapshot.blobs().map(str::to_owned)),
                Err(e) => {
                    tracing::warn!("contents of snapshots kept: {e}");
                    return;
                }
            }
        }
        for entry in fs::read_dir(self.dir.join(BLOBS))
            .into_iter()
            .flatten()
            .flatten()
        {
            let named = entry.file_name().to_str().is_some_and(|n| used.contains(n));
            if !named && let Err(e) = remove_file(&entry.path()) {
                tracing::warn!("removing the content of a snapshot: {e}");
            }
        }
    }

    /// Makes room for `bytes` more by dropping the oldest snapshots, never
    /// the one of the running turn; `false` when that is not enough.
    fn make_room(&self, inner: &Inner, bytes: u64) -> bool {
        let current = inner.current.as_ref().map(|s| s.turn);
        if bytes > inner.most {
            return false;
        }
        loop {
            if self.size_of_blobs().saturating_add(bytes) <= inner.most {
                return true;
            }
            let Some(oldest) = self.turns().into_iter().find(|t| Some(*t) != current) else {
                return false;
            };
            if let Err(e) = self.remove(&[oldest]) {
                tracing::warn!("removing a snapshot: {e}");
                return false;
            }
        }
    }

    /// The old content of `path`, saved.
    fn save(&self, path: &Path) -> Old {
        let lost = |why: String| Old::Lost { why };
        let meta = match fs::symlink_metadata(path) {
            Ok(meta) => meta,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Old::Missing,
            Err(e) => return lost(e.to_string()),
        };
        let mode = meta.permissions().mode() & 0o7777;
        if meta.is_dir() {
            return Old::Dir { mode };
        }
        if meta.is_symlink() {
            return match fs::read_link(path).ok().and_then(|t| text(&t)) {
                Some(target) => Old::Link { target },
                None => lost("the link's target is not text".into()),
            };
        }
        if !meta.is_file() {
            return lost("not a regular file".into());
        }
        if meta.len() > MAX_FILE {
            return lost(size_text(meta.len()));
        }
        match read_file(path).map_err(|e| e.to_string()) {
            Ok(bytes) => match self.save_blob(&bytes) {
                Ok(hash) => Old::File { hash, mode },
                Err(e) => lost(format!("not saved: {e}")),
            },
            Err(e) => lost(e),
        }
    }

    /// What is saved for `change`; `None` when nothing has to be.
    fn saved(&self, inner: &mut Inner, tool: Tool, change: Change<'_>) -> Option<Saved> {
        let size = total(change);
        let room = self.make_room(inner, size);
        let save = |path: &Path| {
            if room {
                self.save(path)
            } else {
                Old::Lost {
                    why: size_text(size),
                }
            }
        };
        let (kind, dirs) = match change {
            Change::Write { path, dirs } => {
                let path_text = lossy(path);
                // A second write of the same file, with no move or delete
                // in between, keeps the first content.
                let changes = inner.current.as_mut().map(|s| &mut s.changes)?;
                let again = changes
                    .iter_mut()
                    .rev()
                    .take_while(|c| matches!(c.kind, Kind::Write { .. }))
                    .find(|c| matches!(&c.kind, Kind::Write { path, .. } if *path == path_text));
                if let Some(saved) = again {
                    saved.dirs.extend(dirs.iter().map(|d| lossy(d)));
                    return None;
                }
                let old = save(path);
                let kind = Kind::Write {
                    path: path_text,
                    old: text(path).map_or_else(not_text, |_| old),
                    new: None,
                    end: None,
                };
                (kind, dirs)
            }
            Change::Move { from, to, dirs } => {
                let names = text(from).and_then(|_| text(to));
                let replaced = match names {
                    Some(_) => save(to),
                    None => not_text(),
                };
                let kind = Kind::Move {
                    from: lossy(from),
                    to: lossy(to),
                    replaced,
                };
                (kind, dirs)
            }
            Change::Delete { path } => {
                let mut paths = vec![path.to_path_buf()];
                below(path, &mut paths);
                let entries = paths
                    .iter()
                    .map(|path| Entry {
                        path: lossy(path),
                        old: match text(path) {
                            Some(_) => save(path),
                            None => not_text(),
                        },
                    })
                    .collect();
                (Kind::Delete { entries }, [].as_slice())
            }
        };
        Some(Saved {
            tool,
            kind,
            dirs: dirs.iter().map(|d| lossy(d)).collect(),
            done: false,
        })
    }

    fn in_scratch(&self, path: &Path) -> bool {
        self.scratch.as_ref().is_some_and(|s| path.starts_with(s))
    }

    fn ignored(&self, change: Change<'_>) -> bool {
        match change {
            Change::Write { path, .. } | Change::Delete { path } => self.in_scratch(path),
            Change::Move { from, to, .. } => self.in_scratch(from) && self.in_scratch(to),
        }
    }

    /// Writes the snapshot of the running turn again.
    fn save_current(&self, inner: &mut Inner) {
        if let Some(snapshot) = &inner.current
            && let Err(e) = self.write(snapshot)
        {
            problem(inner, &e);
        }
    }
}

impl Drop for Snapshots {
    fn drop(&mut self) {
        if let Some(commands) = &self.commands {
            commands.stop();
        }
    }
}

impl Recorder for Snapshots {
    fn before(&self, tool: Tool, change: Change<'_>) {
        let mut inner = lock(&self.inner);
        inner.open = false;
        if inner.current.is_none() || self.ignored(change) {
            return;
        }
        let Some(saved) = self.saved(&mut inner, tool, change) else {
            self.save_current(&mut inner);
            return;
        };
        let failed = olds(&saved.kind).find_map(|old| match old {
            Old::Lost { why } if why.starts_with("not saved: ") => Some(why.clone()),
            _ => None,
        });
        if let Some(why) = failed {
            problem(&mut inner, why.trim_start_matches("not saved: "));
        }
        if let Some(snapshot) = &mut inner.current {
            snapshot.changes.push(saved);
            inner.open = true;
        }
        self.save_current(&mut inner);
    }

    fn wrote(&self, path: &Path, content: &[u8]) {
        let mut inner = lock(&self.inner);
        let wanted = lossy(path);
        let written = inner.current.as_mut().and_then(|s| {
            s.changes
                .iter_mut()
                .rev()
                .find(|c| matches!(&c.kind, Kind::Write { path, .. } if *path == wanted))
        });
        let Some(saved) = written else { return };
        if let Kind::Write { new, .. } = &mut saved.kind {
            *new = Some(hash(content));
        }
        saved.done = true;
        self.save_current(&mut inner);
    }

    fn done(&self) {
        let mut inner = lock(&self.inner);
        if !std::mem::take(&mut inner.open) {
            return;
        }
        if let Some(last) = inner.current.as_mut().and_then(|s| s.changes.last_mut()) {
            last.done = true;
        }
        self.save_current(&mut inner);
    }

    fn refuses(&self, change: Change<'_>) -> Option<String> {
        let inner = lock(&self.inner);
        if inner.current.is_none() || self.ignored(change) {
            return None;
        }
        let size = total(change);
        if size > inner.most {
            return Some(size_text(size));
        }
        let (path, whole) = match change {
            Change::Write { path, .. } => (path, true),
            Change::Move { to, .. } => (to, true),
            Change::Delete { path } => (path, false),
        };
        let mut paths = vec![path.to_path_buf()];
        if !whole {
            below(path, &mut paths);
        }
        let large: Vec<(PathBuf, u64)> = paths
            .into_iter()
            .filter_map(|p| {
                let meta = fs::symlink_metadata(&p).ok()?;
                (meta.is_file() && meta.len() > MAX_FILE).then_some((p, meta.len()))
            })
            .collect();
        let (first, size) = large.first()?;
        if first == path {
            return Some(size_text(*size));
        }
        let name = first.strip_prefix(path).unwrap_or(first).display();
        let more = match large.len() {
            1 => String::new(),
            n => format!(" and {} more", n - 1),
        };
        Some(format!("{name}{more}, {}", size_text(*size)))
    }

    fn turn_started(&self, env: &Env) {
        if let Some(commands) = &self.commands
            && lock(&self.inner).current.is_some()
        {
            commands.warm(env);
        }
    }

    fn command_starts(&self, env: &Env, call: &str, command: &str, cancel: &CancellationToken) {
        let Some(commands) = &self.commands else {
            return;
        };
        let place = {
            let mut inner = lock(&self.inner);
            inner.running = None;
            let Some(current) = &inner.current else {
                return;
            };
            let is_command = |c: &&Saved| matches!(c.kind, Kind::Command(_));
            (
                current.turn,
                current.changes.iter().filter(is_command).count(),
            )
        };
        // Not under the lock: it can take two seconds.
        let state = commands.before(env, place, cancel);
        let mut entry = Command {
            call: call.to_owned(),
            command: command.to_owned(),
            ..Command::default()
        };
        match &state {
            Ok(state) => entry.before = Some(state.tree.clone()),
            Err(skip) => entry.why = Some(skip.reason()),
        }
        let mut inner = lock(&self.inner);
        let Some(current) = &mut inner.current else {
            return;
        };
        current.changes.push(Saved {
            tool: Tool::RunCommand,
            kind: Kind::Command(Box::new(entry)),
            dirs: Vec::new(),
            done: false,
        });
        let at = current.changes.len() - 1;
        inner.running = state.ok().map(|state| (at, place.1, state));
        self.save_current(&mut inner);
    }

    fn command_ended(&self, env: &Env, hide: &dyn Fn(&str) -> String) -> Option<Changes> {
        let commands = self.commands.as_ref()?;
        let (at, number, before, turn, mut entry) = {
            let mut inner = lock(&self.inner);
            let (at, number, before) = inner.running.take()?;
            let current = inner.current.as_ref()?;
            let Some(Kind::Command(entry)) = current.changes.get(at).map(|c| &c.kind) else {
                return None;
            };
            (at, number, before, current.turn, entry.clone())
        };
        let changes = match commands.after(env, (turn, number), &before, &mut entry, hide) {
            Ok(changes) => Some(changes),
            Err(skip) => {
                entry.why = Some(skip.reason());
                None
            }
        };
        let mut inner = lock(&self.inner);
        if let Some(saved) = inner.current.as_mut().and_then(|s| s.changes.get_mut(at)) {
            saved.kind = Kind::Command(entry);
            saved.done = true;
        }
        self.save_current(&mut inner);
        changes.filter(|c| !c.is_empty())
    }

    fn turn_ended(&self) {
        let mut inner = lock(&self.inner);
        inner.running = None;
        let Some(snapshot) = &mut inner.current else {
            return;
        };
        let ends: Vec<Option<State>> = (0..snapshot.changes.len())
            .map(|at| {
                let Kind::Write { path, .. } = &snapshot.changes.get(at)?.kind else {
                    return None;
                };
                now_at(path, snapshot.changes.get(at + 1..)?).map(|p| State::of(&p))
            })
            .collect();
        for (change, state) in snapshot.changes.iter_mut().zip(ends) {
            if let Kind::Write { end, .. } = &mut change.kind {
                *end = state;
            }
        }
        let recorded = snapshot
            .changes
            .iter()
            .any(|c| matches!(&c.kind, Kind::Command(c) if c.before.is_some()));
        let turn = snapshot.turn;
        self.save_current(&mut inner);
        inner.current = None;
        let turns = self.turns();
        let old = turns.len().saturating_sub(MAX_TURNS);
        for turn in turns.iter().take(old) {
            if let Err(e) = remove_file(&self.file(*turn)) {
                tracing::warn!("removing a snapshot: {e}");
            }
        }
        self.sweep();
        if recorded && let Some(commands) = &self.commands {
            commands.trim(turn);
        }
    }

    fn take_problem(&self) -> Option<String> {
        let problem = lock(&self.inner).problem.take();
        problem.or_else(|| self.commands.as_ref()?.take_notice())
    }
}

/// Remembers the first problem of the session, to tell it once.
fn problem(inner: &mut Inner, error: &str) {
    tracing::error!("cannot save what undo needs: {error}");
    if !std::mem::replace(&mut inner.told, true) {
        inner.problem = Some(format!(
            "cannot save what undo needs: {error}; some changes cannot be undone"
        ));
    }
}

fn olds(kind: &Kind) -> Box<dyn Iterator<Item = &Old> + '_> {
    match kind {
        Kind::Write { old, .. } => Box::new(std::iter::once(old)),
        Kind::Move { replaced, .. } => Box::new(std::iter::once(replaced)),
        Kind::Delete { entries } => Box::new(entries.iter().map(|e| &e.old)),
        Kind::Command(_) => Box::new(std::iter::empty()),
    }
}

/// Where what was written to `path` is after `later` changes; `None` when
/// one of them replaced or deleted it.
fn now_at(path: &str, later: &[Saved]) -> Option<PathBuf> {
    let mut at = PathBuf::from(path);
    for change in later.iter().filter(|c| c.done) {
        match &change.kind {
            Kind::Write { path, .. } => {
                if at == Path::new(path) {
                    return None;
                }
            }
            Kind::Move { from, to, .. } => {
                if let Some(moved) = rebase(&at, Path::new(from), Path::new(to)) {
                    at = moved;
                } else if at.starts_with(to) {
                    return None;
                }
            }
            Kind::Delete { entries } => {
                if entries.first().is_some_and(|e| at.starts_with(&e.path)) {
                    return None;
                }
            }
            // What it left there is what the turn left.
            Kind::Command(_) => {}
        }
    }
    Some(at)
}

/// `path` below `to` instead of `from`, if it is `from` or below it.
pub fn rebase(path: &Path, from: &Path, to: &Path) -> Option<PathBuf> {
    let rest = path.strip_prefix(from).ok()?;
    Some(if rest.as_os_str().is_empty() {
        to.to_path_buf()
    } else {
        to.join(rest)
    })
}

/// The bytes of the files `change` takes away, those too large to save not
/// counted.
fn total(change: Change<'_>) -> u64 {
    let size = |path: &Path| {
        fs::symlink_metadata(path)
            .ok()
            .filter(|m| m.is_file() && m.len() <= MAX_FILE)
            .map_or(0, |m| m.len())
    };
    match change {
        Change::Write { path, .. } => size(path),
        Change::Move { to, .. } => size(to),
        Change::Delete { path } => {
            let mut paths = vec![path.to_path_buf()];
            below(path, &mut paths);
            paths.iter().map(|p| size(p)).sum()
        }
    }
}

/// What lies below `dir`, parents first; links are not followed. The
/// number is bounded by what `delete_file` takes.
fn below(dir: &Path, out: &mut Vec<PathBuf>) {
    if !fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir()) {
        return;
    }
    let mut names: Vec<PathBuf> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .collect();
    names.sort();
    for path in names {
        if out.len() > crate::tools::MAX_ENTRIES {
            return;
        }
        out.push(path.clone());
        below(&path, out);
    }
}

fn text(path: &Path) -> Option<String> {
    path.to_str().map(str::to_owned)
}

fn lossy(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn not_text() -> Old {
    Old::Lost {
        why: "its name is not text".into(),
    }
}

pub fn hash(bytes: &[u8]) -> String {
    hex(&sha256(bytes))
}

/// A regular file of at most [`MAX_FILE`] bytes.
fn read_file(path: &Path) -> io::Result<Vec<u8>> {
    let most = usize::try_from(MAX_FILE).unwrap_or(usize::MAX);
    let bytes = crate::files::read_regular(path, most)?;
    if bytes.len() > most {
        return Err(io::Error::other("too large"));
    }
    Ok(bytes)
}

fn io_err(path: &Path, e: &io::Error) -> String {
    format!("{}: {e}", path.display())
}

fn remove_file(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(io_err(path, &e)),
        _ => Ok(()),
    }
}

fn remove_dir(path: &Path) -> Result<(), String> {
    match fs::remove_dir_all(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(io_err(path, &e)),
        _ => Ok(()),
    }
}

/// Writes a file of mode `0600` in `dir` (made with mode `0700`), synced,
/// through a temporary file; the rename is synced too.
pub fn write_private(dir: &Path, path: &Path, bytes: &[u8]) -> Result<(), String> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    DirBuilder::new()
        .mode(0o700)
        .recursive(true)
        .create(dir)
        .map_err(|e| io_err(dir, &e))?;
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let temp = dir.join(format!(".{}-{n}.tmp", std::process::id()));
    let result = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&temp, path)?;
        fs::File::open(dir)?.sync_all()
    })();
    result.map_err(|e| {
        let _ = fs::remove_file(&temp);
        io_err(path, &e)
    })
}

/// The bytes of the files in `dir`.
fn dir_size(dir: &Path) -> u64 {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.metadata().ok())
        .filter(std::fs::Metadata::is_file)
        .map(|m| m.len())
        .sum()
}

/// Whether the session in `session` has snapshots.
pub fn has_any(session: &Path) -> bool {
    session.join(SNAPSHOTS).is_dir()
}

/// The bytes of the snapshots of the session in `session`.
pub fn size(session: &Path) -> u64 {
    let dir = session.join(SNAPSHOTS);
    dir_size(&dir) + dir_size(&dir.join(BLOBS))
}

/// Removes the snapshots of the session in `session` when the newest one
/// is older than [`MAX_AGE`]; the conversation stays. An undo that is not
/// finished keeps them.
pub fn expire(session: &Path, now: u64) {
    let snapshots = Snapshots::new(session, None);
    if !snapshots.dir.is_dir() || super::undo::is_pending(session) {
        return;
    }
    let newest = snapshots
        .turns()
        .last()
        .and_then(|turn| snapshots.read(*turn).ok())
        .map(|s| s.at);
    // Without one that can be read, the time of the directory.
    let newest = newest.or_else(|| {
        let modified = fs::metadata(&snapshots.dir).ok()?.modified().ok()?;
        let since = modified.duration_since(std::time::UNIX_EPOCH).ok()?;
        u64::try_from(since.as_millis()).ok()
    });
    if newest.is_some_and(|at| now.saturating_sub(at) > MAX_AGE)
        && let Err(e) = remove_dir(&snapshots.dir)
    {
        tracing::warn!("removing old snapshots: {e}");
    }
}

#[cfg(test)]
mod tests;
