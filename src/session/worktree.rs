//! What commands changed (RFC 0066; see `spec/sessions.md`, "Undo"): the
//! states of a workspace as trees in a Git repository of the server's own,
//! one per workspace, shared by its sessions. The user's `.git` is never
//! written. Everything here blocks and runs off the async threads.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, BufRead, Read};
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::sync::mpsc::SyncSender;
use std::time::{Duration, Instant, SystemTime};

use nix::fcntl::{Flock, FlockArg};
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use crate::config::{Action, Tool};
use crate::git::{CallError, Private, Until};
use crate::image::{hex, sha256};
use crate::tools::Env;
use crate::tools::walk::walk;

use super::snapshot::{MAX_FILE, write_private};

/// The directory of all workspaces, in the state directory.
pub const WORKSPACES: &str = "workspaces";
const REFS: &str = "git/refs/sprcode";
/// The reference on the newest state of a session. It keeps the contents
/// that only the session's index names: `git prune` knows no other index.
const LAST: &str = "last";
/// The oldest Git with SHA-256 objects.
const OLDEST_GIT: (u32, u32) = (2, 29);

/// Settings of the repository, written again each time it is opened.
const CONFIG: &str = "\
[core]
	repositoryformatversion = 1
	bare = false
	filemode = true
	symlinks = true
	ignorecase = false
	compression = 1
	autocrlf = false
	safecrlf = false
	fsmonitor = false
	untrackedCache = false
	hooksPath = /dev/null
	attributesFile = /dev/null
	excludesFile = /dev/null
	protectNTFS = false
	protectHFS = false
	fsync = loose-object
	fsyncMethod = batch
[extensions]
	objectformat = sha256
[gc]
	auto = 0
[maintenance]
	auto = false
";
/// Files are stored byte for byte and no filter runs: this file wins over
/// every `.gitattributes` of the workspace.
const ATTRIBUTES: &str = "* -text -eol -filter -ident -working-tree-encoding\n";

/// What bounds the states; less in tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub files: usize,
    pub file: u64,
    /// The contents of one workspace on disk, in bytes.
    pub disk: u64,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            files: 50_000,
            file: MAX_FILE,
            disk: 1 << 30,
        }
    }
}

/// Why a state was not recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Skip {
    NoGit,
    OldGit(String),
    TooMany(usize),
    TooBig(u64),
    Slow,
    /// The first state is not there yet.
    Starting,
    Cancelled,
    Failed(String),
}

impl Skip {
    /// As the plan shows it.
    pub fn reason(&self) -> String {
        match self {
            Skip::NoGit => "git not found".into(),
            Skip::OldGit(version) => format!("git {version} is too old"),
            Skip::TooMany(most) => {
                format!(
                    "more than {} files in the workspace",
                    crate::tools::group(*most)
                )
            }
            Skip::TooBig(most) => format!(
                "the saved files take more than {}",
                crate::image::size_text(*most)
            ),
            Skip::Slow => "saving the files took too long".into(),
            Skip::Starting => "the first copy of the files was not ready".into(),
            Skip::Cancelled => "cancelled".into(),
            // What `git` said is in the log.
            Skip::Failed(_) => "the files could not be saved".into(),
        }
    }

    /// The next command would fare the same.
    pub fn lasts(&self) -> bool {
        matches!(
            self,
            Skip::NoGit | Skip::OldGit(_) | Skip::TooMany(_) | Skip::TooBig(_)
        )
    }
}

impl From<CallError> for Skip {
    fn from(e: CallError) -> Skip {
        match e {
            CallError::NotFound => Skip::NoGit,
            CallError::TimedOut => Skip::Slow,
            CallError::Cancelled => Skip::Cancelled,
            CallError::Failed(why) => Skip::Failed(why),
        }
    }
}

fn failed(path: &Path) -> impl Fn(io::Error) -> Skip + '_ {
    move |e| Skip::Failed(format!("{}: {e}", path.display()))
}

/// Tells one version of a file that is not saved from another.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Mark {
    size: u64,
    inode: u64,
    modified: (i64, i64),
}

impl Mark {
    pub fn of(meta: &fs::Metadata) -> Mark {
        Mark {
            size: meta.size(),
            inode: meta.ino(),
            modified: (meta.mtime(), meta.mtime_nsec()),
        }
    }
}

/// A recorded state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recorded {
    pub tree: String,
    /// When it was complete.
    pub at: SystemTime,
    /// Files that are not in the tree, relative to the workspace.
    pub unsaved: HashMap<String, Mark>,
    /// Modes a tree does not hold: neither `644` nor `755`.
    pub modes: HashMap<String, u32>,
    /// The commit of the user's `HEAD`.
    pub head: Option<String>,
}

/// One side of a change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Object {
    pub id: String,
    pub kind: ObjectKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjectKind {
    File { executable: bool },
    Link,
}

/// A path that differs between two states, relative to the workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Difference {
    pub path: String,
    pub old: Option<Object>,
    pub new: Option<Object>,
}

/// What a command did to a file that is not saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Touched {
    Created,
    Changed,
    Deleted,
}

/// What the walk found.
#[derive(Default)]
struct Found {
    /// To be saved.
    paths: Vec<String>,
    unsaved: HashMap<String, Mark>,
    modes: HashMap<String, u32>,
}

const CHANGED: &str = "the saved content was changed";
/// Said of a content over the limit of [`Worktree::contents_up_to`].
pub const TOO_LARGE: &str = "the saved content is too large";

/// The states of one session in the repository of its workspace.
#[derive(Debug, Clone)]
pub struct Worktree {
    /// `workspaces/<hash of the path>`.
    dir: PathBuf,
    root: PathBuf,
    /// The name of the session's directory.
    session: String,
    git: Private,
    pub limits: Limits,
}

impl Worktree {
    /// `state` is the state directory, `root` the workspace, resolved.
    pub fn new(state: &Path, root: &Path, session: &str, remove_env: Vec<String>) -> Worktree {
        let name = hex(&sha256(root.as_os_str().as_encoded_bytes()));
        let dir = state.join(WORKSPACES).join(name);
        Worktree {
            git: Private {
                program: "git".into(),
                git_dir: dir.join("git"),
                work_tree: root.to_path_buf(),
                remove_env,
            },
            dir,
            root: root.to_path_buf(),
            session: session.to_owned(),
            limits: Limits::default(),
        }
    }

    #[cfg(test)]
    pub fn set_program(&mut self, program: &Path) {
        self.git.program = program.to_path_buf();
    }

    fn index(&self) -> PathBuf {
        self.dir.join("index").join(&self.session)
    }

    fn refs(&self) -> PathBuf {
        self.dir.join(REFS).join(&self.session)
    }

    /// Whether the session has recorded a state, so that the next one only
    /// reads what changed.
    #[cfg(test)]
    pub fn is_warm(&self) -> bool {
        self.index().is_file() && self.refs().join(LAST).is_file()
    }

    /// Records the workspace as it is now, under `turn` and `name`
    /// (`3-before`); without them only as the session's newest state.
    pub fn record(
        &self,
        env: &Env,
        place: Option<(u64, &str)>,
        until: &Until,
    ) -> Result<Recorded, Skip> {
        let _lock = self.open(until)?;
        let head = crate::git::head(&self.git.program, &self.root, &self.git.remove_env, until)?;
        let found = self.find(env, until)?;
        let tree = match self.save(&found, place, until) {
            Ok(tree) => tree,
            Err(e) => {
                // An index that names contents that are gone would fail
                // each time; the next state starts from the files.
                if matches!(e, Skip::Failed(_)) {
                    let _ = fs::remove_file(self.index());
                }
                return Err(e);
            }
        };
        Ok(Recorded {
            tree,
            at: SystemTime::now(),
            unsaved: found.unsaved,
            modes: found.modes,
            head,
        })
    }

    /// Locks the repository, and makes it when there is none.
    fn open(&self, until: &Until) -> Result<Flock<fs::File>, Skip> {
        let index = self.dir.join("index");
        fs::DirBuilder::new()
            .mode(0o700)
            .recursive(true)
            .create(&index)
            .map_err(failed(&index))?;
        let lock = self.lock(until)?;
        let path = self.dir.join("path");
        let root = self.root.as_os_str().as_encoded_bytes();
        match fs::read(&path) {
            Ok(bytes) if bytes == root => {}
            Ok(_) => return Err(Skip::Failed("another workspace is saved there".into())),
            Err(_) => {
                self.check_version(until)?;
                // Of an earlier start that did not finish.
                let _ = fs::remove_dir_all(&self.git.git_dir);
                let args = ["init", "--quiet", "--template=", "--object-format=sha256"];
                self.git.call(None, &args, Vec::new(), until)?;
                crate::files::set_mode(&self.git.git_dir, 0o700)
                    .map_err(failed(&self.git.git_dir))?;
                write_private(&self.dir, &path, root).map_err(Skip::Failed)?;
            }
        }
        for (dir, name, text) in [
            (self.git.git_dir.clone(), "config", CONFIG),
            (self.git.git_dir.join("info"), "attributes", ATTRIBUTES),
        ] {
            let path = dir.join(name);
            if fs::read(&path).ok().as_deref() != Some(text.as_bytes()) {
                write_private(&dir, &path, text.as_bytes()).map_err(Skip::Failed)?;
            }
        }
        Ok(lock)
    }

    fn lock(&self, until: &Until) -> Result<Flock<fs::File>, Skip> {
        lock(&self.dir, until)
    }

    fn check_version(&self, until: &Until) -> Result<(), Skip> {
        let out = self.git.call(None, &["version"], Vec::new(), until)?;
        let text = String::from_utf8_lossy(&out);
        let version = text.split_whitespace().nth(2).unwrap_or("?");
        let mut numbers = version.split('.').map(|n| n.parse::<u32>().ok());
        let found = (
            numbers.next().flatten().unwrap_or(0),
            numbers.next().flatten().unwrap_or(0),
        );
        if found < OLDEST_GIT {
            return Err(Skip::OldGit(crate::git::clean(version)));
        }
        Ok(())
    }

    /// The files of the workspace, as `list_files` finds them.
    fn find(&self, env: &Env, until: &Until) -> Result<Found, Skip> {
        let mut found = Found::default();
        let mut count = 0usize;
        for entry in walk(&self.root, None, env, Tool::ReadFile, false) {
            count += 1;
            if count.is_multiple_of(64) {
                until.check()?;
            }
            // A directory that cannot be read: nothing in it is saved.
            let Ok(entry) = entry else { continue };
            if entry.file_type().is_none_or(|t| t.is_dir()) {
                continue;
            }
            let Ok(relative) = entry.path().strip_prefix(&self.root) else {
                continue;
            };
            // Gone meanwhile.
            let Ok(meta) = fs::symlink_metadata(entry.path()) else {
                continue;
            };
            if found.paths.len() + found.unsaved.len() >= self.limits.files {
                return Err(Skip::TooMany(self.limits.files));
            }
            match relative.to_str() {
                Some(path) if self.is_saved(env, entry.path(), path, &meta) => {
                    let mode = meta.mode() & 0o7777;
                    if meta.is_file() && mode != 0o644 && mode != 0o755 {
                        found.modes.insert(path.to_owned(), mode);
                    }
                    found.paths.push(path.to_owned());
                }
                _ => {
                    let path = relative.to_string_lossy().into_owned();
                    found.unsaved.insert(path, Mark::of(&meta));
                }
            }
        }
        Ok(found)
    }

    fn is_saved(&self, env: &Env, path: &Path, relative: &str, meta: &fs::Metadata) -> bool {
        // Names Git does not take.
        let git_name = |part: &str| part.eq_ignore_ascii_case(".git");
        if relative.split('/').any(git_name) {
            return false;
        }
        if is_denied(env, path) {
            return false;
        }
        if meta.is_symlink() {
            let modules = |part: &str| part.to_ascii_lowercase().starts_with(".git");
            return !relative.rsplit('/').next().is_some_and(modules)
                && fs::read_link(path).is_ok_and(|t| t.to_str().is_some());
        }
        meta.is_file()
            && meta.len() <= self.limits.file
            && nix::unistd::access(path, nix::unistd::AccessFlags::R_OK).is_ok()
    }

    /// Why a file is in no state, for the user.
    pub fn why_unsaved(&self, env: &Env, path: &str, mark: &Mark) -> &'static str {
        if is_denied(env, &self.root.join(path)) {
            "protected file"
        } else if mark.size > self.limits.file {
            "too large"
        } else {
            "not compared"
        }
    }

    /// Stores the contents and the tree of `found`.
    fn save(
        &self,
        found: &Found,
        place: Option<(u64, &str)>,
        until: &Until,
    ) -> Result<String, Skip> {
        let index = self.index();
        // Of a call that was stopped: nothing else runs under the lock.
        remove_if_there(&with_end(&index, ".lock"))?;
        if !index.is_file()
            && let Some(newest) = self.newest_index()
        {
            copy_index(&newest, &index).map_err(failed(&index))?;
        }
        let at = Some(index.as_path());
        // What is gone leaves first: Git stops at a path below something
        // that is a link now.
        let known = self.git.call(at, &["ls-files", "-z"], Vec::new(), until)?;
        let there: HashSet<&[u8]> = found.paths.iter().map(String::as_bytes).collect();
        let gone: Vec<u8> = known
            .split_inclusive(|b| *b == 0)
            .filter(|p| !there.contains(p.strip_suffix(&[0]).unwrap_or(p)))
            .flatten()
            .copied()
            .collect();
        if !gone.is_empty() {
            let args = ["update-index", "--force-remove", "-z", "--stdin"];
            self.git.call(at, &args, gone, until)?;
        }
        let mut input = Vec::new();
        for path in &found.paths {
            input.extend_from_slice(path.as_bytes());
            input.push(0);
        }
        let args = [
            "update-index",
            "--add",
            "--remove",
            "--replace",
            "-z",
            "--stdin",
        ];
        self.git.call(at, &args, input, until)?;
        let out = self.git.call(at, &["write-tree"], Vec::new(), until)?;
        let tree = String::from_utf8_lossy(&out).trim().to_owned();
        if !is_id(&tree) {
            return Err(Skip::Failed("git write-tree: no tree".into()));
        }
        let mut names = vec![format!("refs/sprcode/{}/{LAST}", self.session)];
        if let Some((turn, name)) = place {
            names.push(format!("refs/sprcode/{}/{turn}/{name}", self.session));
        }
        let mut input = String::new();
        for name in &names {
            remove_if_there(&self.git.git_dir.join(format!("{name}.lock")))?;
            input.push_str(&format!("update {name} {tree}\n"));
        }
        self.git
            .call(None, &["update-ref", "--stdin"], input.into_bytes(), until)?;
        Ok(tree)
    }

    /// The index of another session written last.
    fn newest_index(&self) -> Option<PathBuf> {
        fs::read_dir(self.dir.join("index"))
            .ok()?
            .flatten()
            .filter(|e| !e.file_name().as_encoded_bytes().ends_with(b".lock"))
            .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
            .max()
            .map(|(_, path)| path)
    }

    /// Whether the contents of `tree` are still there.
    pub fn has(&self, tree: &str, until: &Until) -> bool {
        is_id(tree)
            && self
                .git
                .call(None, &["cat-file", "-e", tree], Vec::new(), until)
                .is_ok()
    }

    /// What differs between two trees.
    pub fn compare(
        &self,
        before: &str,
        after: &str,
        until: &Until,
    ) -> Result<Vec<Difference>, Skip> {
        // The names come from a file: they must not be options.
        if !is_id(before) || !is_id(after) {
            return Err(Skip::Failed("a state has no valid name".into()));
        }
        if before == after {
            return Ok(Vec::new());
        }
        let args = ["diff-tree", "-r", "-z", "--no-renames", before, after];
        let out = self.git.call(None, &args, Vec::new(), until)?;
        let mut parts = out.split(|b| *b == 0);
        let mut found = Vec::new();
        while let Some(head) = parts.next().filter(|h| !h.is_empty()) {
            let broken = || Skip::Failed("git diff-tree: not understood".into());
            let head = std::str::from_utf8(head).map_err(|_| broken())?;
            let path = parts.next().ok_or_else(broken)?;
            let path = std::str::from_utf8(path).map_err(|_| broken())?;
            let mut fields = head.trim_start_matches(':').split(' ');
            let mut field = || fields.next().ok_or_else(broken);
            let (old_mode, new_mode) = (field()?, field()?);
            let (old_id, new_id) = (field()?, field()?);
            found.push(Difference {
                path: path.to_owned(),
                old: object(old_mode, old_id).ok_or_else(broken)?,
                new: object(new_mode, new_id).ok_or_else(broken)?,
            });
        }
        Ok(found)
    }

    /// Reads the contents of `ids`, in order, each checked against its
    /// name. One is in memory at a time.
    pub fn contents(
        &self,
        ids: &[String],
        until: &Until,
        mut each: impl FnMut(&str, Result<Vec<u8>, String>),
    ) -> Result<(), Skip> {
        self.contents_up_to(self.limits.file, ids, until, |id, content| {
            // No larger one was saved.
            each(
                id,
                content.map_err(|why| {
                    if why == TOO_LARGE {
                        CHANGED.into()
                    } else {
                        why
                    }
                }),
            );
        })
    }

    /// As [`Worktree::contents`]; one over `most` bytes is [`TOO_LARGE`].
    pub fn contents_up_to(
        &self,
        most: u64,
        ids: &[String],
        until: &Until,
        mut each: impl FnMut(&str, Result<Vec<u8>, String>),
    ) -> Result<(), Skip> {
        let mut input = String::new();
        for id in ids {
            if !is_id(id) {
                return Err(Skip::Failed("a content has no valid name".into()));
            }
            input.push_str(id);
            input.push('\n');
        }
        if ids.is_empty() {
            return Ok(());
        }
        let count = ids.len();
        let mut wanted = ids.iter();
        self.git.stream(
            None,
            &["cat-file", "--batch"],
            input.into_bytes(),
            until,
            move |out, send| read_objects(out, count, most, &send),
            |content: Result<Vec<u8>, String>| {
                let Some(id) = wanted.next() else {
                    return false;
                };
                let content = content.and_then(|bytes| {
                    if object_name(&bytes) == *id {
                        Ok(bytes)
                    } else {
                        Err(CHANGED.into())
                    }
                });
                each(id, content);
                true
            },
        )?;
        for id in wanted {
            each(id, Err("the saved content is gone".into()));
        }
        Ok(())
    }

    /// Removes the states of `turns`, or all of the session with `None`.
    pub fn remove(&self, turns: Option<&[u64]>) -> Result<(), String> {
        if !self.dir.is_dir() {
            return Ok(());
        }
        match turns {
            Some(turns) => {
                for turn in turns {
                    remove_tree(&self.refs().join(turn.to_string()))?;
                }
                Ok(())
            }
            None => {
                remove_tree(&self.refs())?;
                remove_if_there(&self.index()).map_err(|e| e.reason())
            }
        }
    }

    /// The turns of this session that have states.
    pub fn turns(&self) -> Vec<u64> {
        fs::read_dir(self.refs())
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| e.file_name().to_str()?.parse().ok())
            .collect()
    }

    /// Brings the repository below its limit: the oldest turns of all its
    /// sessions lose their states, never `current` of this one.
    pub fn trim(&self, current: Option<u64>, until: &Until) -> Result<(), Skip> {
        let _lock = self.lock(until)?;
        if size(&self.git.git_dir) <= self.limits.disk {
            return Ok(());
        }
        let keep = current.map(|turn| self.refs().join(turn.to_string()));
        let mut turns = Vec::new();
        for session in subdirs(&self.dir.join(REFS)) {
            for turn in subdirs(&session) {
                if Some(&turn) == keep.as_ref() {
                    continue;
                }
                let at = fs::metadata(&turn).and_then(|m| m.modified());
                turns.push((at.unwrap_or(SystemTime::UNIX_EPOCH), turn));
            }
        }
        turns.sort();
        let mut turns = turns.into_iter().map(|(_, dir)| dir).peekable();
        loop {
            // Some at once: looking for what is unused reads every tree.
            for dir in turns.by_ref().take(4) {
                remove_tree(&dir).map_err(Skip::Failed)?;
            }
            prune(&self.git, until)?;
            if size(&self.git.git_dir) <= self.limits.disk {
                return Ok(());
            }
            if turns.peek().is_none() {
                return Err(Skip::TooBig(self.limits.disk));
            }
        }
    }
}

/// How long the cleaning of one repository may take.
const SWEEP: Duration = Duration::from_secs(120);

/// Removes the states of sessions that `keeps` does not know any more, by
/// workspace and name of the session's directory, then the contents
/// nothing names, and repositories without a session.
pub fn sweep(
    state: &Path,
    remove_env: &[String],
    cancel: &CancellationToken,
    keeps: impl Fn(&Path, &str) -> bool,
) {
    for dir in subdirs(&state.join(WORKSPACES)) {
        let until = Until {
            deadline: Instant::now() + SWEEP,
            cancel: cancel.clone(),
        };
        if let Err(e) = sweep_one(&dir, remove_env, &until, &keeps) {
            tracing::warn!("cleaning {}: {e:?}", dir.display());
        }
    }
}

fn sweep_one(
    dir: &Path,
    remove_env: &[String],
    until: &Until,
    keeps: &impl Fn(&Path, &str) -> bool,
) -> Result<(), Skip> {
    let _lock = lock(dir, until)?;
    let root = fs::read(dir.join("path")).unwrap_or_default();
    let root = PathBuf::from(String::from_utf8_lossy(&root).into_owned());
    let mut names: HashSet<String> = HashSet::new();
    for place in [dir.join("index"), dir.join(REFS)] {
        for entry in fs::read_dir(place).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            names.insert(name.trim_end_matches(".lock").to_owned());
        }
    }
    let all = names.len();
    names.retain(|name| !keeps(&root, name));
    if names.len() == all {
        // The lock file goes with it; who waits for it opens it anew.
        return remove_tree(dir).map_err(Skip::Failed);
    }
    for name in &names {
        remove_tree(&dir.join(REFS).join(name)).map_err(Skip::Failed)?;
        remove_if_there(&dir.join("index").join(name))?;
        remove_if_there(&dir.join("index").join(format!("{name}.lock")))?;
    }
    let git = Private {
        program: "git".into(),
        git_dir: dir.join("git"),
        work_tree: root,
        remove_env: remove_env.to_vec(),
    };
    prune(&git, until)
}

fn prune(git: &Private, until: &Until) -> Result<(), Skip> {
    git.call(None, &["prune", "--expire=now"], Vec::new(), until)?;
    Ok(())
}

/// Waits for the lock of the repository in `dir`.
fn lock(dir: &Path, until: &Until) -> Result<Flock<fs::File>, Skip> {
    let path = dir.join("lock");
    loop {
        let file = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
            .map_err(failed(&path))?;
        match Flock::lock(file, FlockArg::LockExclusiveNonblock) {
            Ok(lock) => {
                // The directory may have been removed meanwhile.
                let held = lock.metadata().map_err(failed(&path))?.ino();
                if fs::metadata(&path).is_ok_and(|m| m.ino() == held) {
                    return Ok(lock);
                }
                if !dir.is_dir() {
                    return Err(Skip::Failed("the saved states were removed".into()));
                }
            }
            Err((_, nix::errno::Errno::EWOULDBLOCK)) => {}
            Err((_, e)) => return Err(Skip::Failed(format!("{}: {e}", path.display()))),
        }
        until.check()?;
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Reads `count` answers of `cat-file --batch`.
fn read_objects(
    out: std::process::ChildStdout,
    count: usize,
    most: u64,
    send: &SyncSender<Result<Vec<u8>, String>>,
) {
    let mut out = io::BufReader::new(out);
    for _ in 0..count {
        let content = match read_object(&mut out, most) {
            Ok(content) => content,
            Err(e) => {
                tracing::warn!("reading saved contents: {e}");
                return;
            }
        };
        if send.send(content).is_err() {
            return;
        }
    }
}

/// One answer: `<id> blob <size>`, the bytes and a newline, or
/// `<id> missing`. The outer error ends the reading.
fn read_object(out: &mut impl BufRead, most: u64) -> io::Result<Result<Vec<u8>, String>> {
    let mut head = String::new();
    out.by_ref().take(1024).read_line(&mut head)?;
    if head.is_empty() {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    let mut fields = head.split_whitespace().skip(1);
    let kind = fields.next().unwrap_or("");
    let Some(size) = fields.next().and_then(|s| s.parse::<u64>().ok()) else {
        return Ok(Err("the saved content is gone".into()));
    };
    if kind != "blob" || size > most {
        io::copy(
            &mut out.by_ref().take(size.saturating_add(1)),
            &mut io::sink(),
        )?;
        let why = if kind == "blob" { TOO_LARGE } else { CHANGED };
        return Ok(Err(why.into()));
    }
    let mut bytes = Vec::new();
    out.by_ref().take(size).read_to_end(&mut bytes)?;
    let mut end = [0u8; 1];
    out.read_exact(&mut end)?;
    Ok(Ok(bytes))
}

/// The name Git gives a file with this content.
pub fn object_name(bytes: &[u8]) -> String {
    let mut whole = format!("blob {}\0", bytes.len()).into_bytes();
    whole.extend_from_slice(bytes);
    hex(&sha256(&whole))
}

fn is_id(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The object of one side of a difference; the outer `None` when it is
/// neither a file nor a link.
fn object(mode: &str, id: &str) -> Option<Option<Object>> {
    let kind = match mode {
        "000000" => return Some(None),
        "100644" => ObjectKind::File { executable: false },
        "100755" => ObjectKind::File { executable: true },
        "120000" => ObjectKind::Link,
        _ => return None,
    };
    is_id(id).then(|| {
        Some(Object {
            id: id.to_owned(),
            kind,
        })
    })
}

/// Whether `read_file` may not read `path`.
fn is_denied(env: &Env, path: &Path) -> bool {
    let located = env.workspace.locate(path);
    let rules = env.checker().rules_for_path(Tool::ReadFile, &located);
    rules.action == Action::Deny
}

/// What happened to the files that neither state holds.
pub fn touched(before: &Recorded, after: &Recorded, diff: &[Difference]) -> Vec<(String, Touched)> {
    let in_tree: HashMap<&str, &Difference> = diff.iter().map(|d| (d.path.as_str(), d)).collect();
    let mut found = Vec::new();
    for (path, mark) in &before.unsaved {
        match after.unsaved.get(path) {
            Some(now) if now == mark => {}
            Some(_) => found.push((path.clone(), Touched::Changed)),
            // It can be saved now, so it is something else.
            None if in_tree.contains_key(path.as_str()) => {
                found.push((path.clone(), Touched::Changed));
            }
            None => found.push((path.clone(), Touched::Deleted)),
        }
    }
    for path in after.unsaved.keys() {
        // With an old content in the tree it can be put back.
        let saved = in_tree.get(path.as_str()).is_some_and(|d| d.old.is_some());
        if !saved && !before.unsaved.contains_key(path) {
            found.push((path.clone(), Touched::Created));
        }
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
}

/// Copies an index with its time: Git reads a file again that changed in the
/// second the index was written, and a newer copy would hide such a change.
fn copy_index(from: &Path, to: &Path) -> io::Result<()> {
    let modified = fs::metadata(from)?.modified()?;
    // Under the name of Git's lock, so that a stopped call leaves no index
    // with a wrong time.
    let part = with_end(to, ".lock");
    fs::copy(from, &part)?;
    fs::OpenOptions::new()
        .write(true)
        .open(&part)?
        .set_modified(modified)?;
    fs::rename(&part, to)
}

fn with_end(path: &Path, end: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(end);
    name.into()
}

fn remove_if_there(path: &Path) -> Result<(), Skip> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(failed(path)(e)),
        _ => Ok(()),
    }
}

fn remove_tree(path: &Path) -> Result<(), String> {
    match fs::remove_dir_all(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(format!("{}: {e}", path.display())),
        _ => Ok(()),
    }
}

fn subdirs(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .collect()
}

/// The bytes of the files below `dir`.
fn size(dir: &Path) -> u64 {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => size(&e.path()),
            _ => e.metadata().map_or(0, |m| m.len()),
        })
        .sum()
}

#[cfg(test)]
mod tests;
