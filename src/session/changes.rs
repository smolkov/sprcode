//! What a command changed, for the conversation (RFC 0065): the two states
//! recorded around it (RFC 0066) as diffs. Nothing here fails: what cannot
//! be compared in time is named without a diff.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::path::Path;

use similar::{ChangeTag, TextDiff};

use crate::git::Until;
use crate::tools::Env;
use crate::tools::changes::{ChangeKind, Changes, FileChange};

use super::worktree::{
    Difference, Mark, Object, ObjectKind, Recorded, TOO_LARGE, Touched, Worktree, object_name,
};

/// The most files named for one command.
const MAX_FILES: usize = 200;
/// The largest file with a diff, in bytes.
const MAX_FILE: u64 = 512 << 10;
/// The most bytes of all diffs of one command.
const MAX_DIFFS: usize = 256 << 10;

const NOT_COMPARED: &str = "not compared";

/// Replaces the secrets of a text.
pub type Hide<'a> = &'a dyn Fn(&str) -> String;

/// What is known about one command.
pub struct Around<'a> {
    pub before: &'a Recorded,
    pub after: &'a Recorded,
    pub diff: &'a [Difference],
    /// Files that neither state holds.
    pub touched: &'a [(String, Touched)],
    /// New files that may be older than the command.
    pub older: &'a [String],
}

/// A file to compare, and which contents it waits for.
struct Work {
    at: usize,
    old: Option<String>,
    new: Option<String>,
    link: bool,
}

pub fn changes(
    tree: &Worktree,
    env: &Env,
    around: &Around<'_>,
    hide: Hide<'_>,
    until: &Until,
) -> Changes {
    let mut found = list(tree, env, around);
    let mut work = Vec::new();
    found.sort_by(|a, b| a.0.path.cmp(&b.0.path));
    let more = found.len().saturating_sub(MAX_FILES);
    found.truncate(MAX_FILES);
    let mut files = Vec::with_capacity(found.len());
    for (at, (file, sides)) in found.into_iter().enumerate() {
        if let Some((old, new, link)) = sides {
            work.push(Work { at, old, new, link });
        }
        files.push(file);
    }
    compare(tree, &mut files, work, hide, until);
    for file in &mut files {
        file.path = hide(&file.path);
        if let ChangeKind::Renamed { from } = &mut file.kind {
            *from = hide(from);
        }
    }
    Changes { files, more }
}

/// The contents to read, old and new, and whether they are of a link.
type Sides = Option<(Option<String>, Option<String>, bool)>;

/// The changed files, those to compare with their contents.
fn list(tree: &Worktree, env: &Env, around: &Around<'_>) -> Vec<(FileChange, Sides)> {
    let mut found = Vec::new();
    let root = env.workspace.root();
    let older: HashSet<&str> = around.older.iter().map(String::as_str).collect();
    let marks: HashMap<Mark, &str> = around
        .before
        .unsaved
        .iter()
        .map(|(path, mark)| (*mark, path.as_str()))
        .collect();
    let empty = object_name(b"");
    // Deleted files by content: a new one with the same was renamed.
    let mut gone: HashMap<&str, VecDeque<&Difference>> = HashMap::new();
    for d in around.diff {
        if let (Some(old), None) = (&d.old, &d.new)
            && old.id != empty
            && !is_there(root, &d.path)
        {
            gone.entry(&old.id).or_default().push_back(d);
        }
    }
    let mut renamed: HashSet<&str> = HashSet::new();
    for d in around.diff {
        let (Some(new), None) = (&d.new, &d.old) else {
            continue;
        };
        let source = gone.get_mut(new.id.as_str()).and_then(|list| {
            let at = list.iter().position(|g| {
                let link = |o: &Option<Object>| o.as_ref().map(|o| o.kind == ObjectKind::Link);
                link(&g.old) == link(&d.new)
            })?;
            list.remove(at)
        });
        if let Some(source) = source {
            renamed.insert(&source.path);
            renamed.insert(&d.path);
            let kind = ChangeKind::Renamed {
                from: source.path.clone(),
            };
            let note = source.old.as_ref().and_then(|old| mode_note(old, new));
            found.push((named(&d.path, kind, note), None));
        }
    }
    for d in around.diff {
        if renamed.contains(d.path.as_str()) {
            continue;
        }
        let (kind, note) = match (&d.old, &d.new) {
            (None, None) => continue,
            (Some(_), None) => match around.after.unsaved.get(&d.path) {
                // Still there, but not in the state any more.
                Some(mark) => {
                    let why = tree.why_unsaved(env, &d.path, mark);
                    found.push((named(&d.path, ChangeKind::Changed, Some(why.into())), None));
                    continue;
                }
                // The command changed what is ignored, not this file.
                None if is_there(root, &d.path) => continue,
                None => (ChangeKind::Deleted, None),
            },
            (None, Some(_)) => {
                if let Some(why) = moved_in(tree, env, &marks, &d.path) {
                    found.push((named(&d.path, ChangeKind::Created, Some(why.into())), None));
                    continue;
                }
                if older.contains(d.path.as_str()) {
                    let note = "may be older than the command".to_owned();
                    found.push((named(&d.path, ChangeKind::Created, Some(note)), None));
                    continue;
                }
                (ChangeKind::Created, None)
            }
            (Some(old), Some(new)) => {
                // It took the place of another file.
                if let Some(why) = moved_in(tree, env, &marks, &d.path) {
                    found.push((named(&d.path, ChangeKind::Changed, Some(why.into())), None));
                    continue;
                }
                (ChangeKind::Changed, mode_note(old, new))
            }
        };
        let id = |o: &Option<Object>| o.as_ref().map(|o| o.id.clone());
        let is_link = |o: &Option<Object>| o.as_ref().is_some_and(|o| o.kind == ObjectKind::Link);
        let (old, new) = (id(&d.old), id(&d.new));
        let link = is_link(&d.old) || is_link(&d.new);
        let same = old == new && !link;
        let sides = (!same).then_some((old, new, link));
        found.push((named(&d.path, kind, note), sides));
    }
    // One line per file: a file that was not saved before is in the diff as
    // a new one, and here as a changed one.
    let touched: HashSet<&str> = around.touched.iter().map(|(p, _)| p.as_str()).collect();
    found.retain(|(file, _)| !touched.contains(file.path.as_str()));
    for (path, what) in around.touched {
        let kind = match what {
            Touched::Created => ChangeKind::Created,
            Touched::Changed => ChangeKind::Changed,
            // Ignored now, and still there.
            Touched::Deleted if is_there(root, path) => continue,
            Touched::Deleted => ChangeKind::Deleted,
        };
        let mark = around
            .after
            .unsaved
            .get(path)
            .or_else(|| around.before.unsaved.get(path));
        let why = mark.map_or(NOT_COMPARED, |mark| tree.why_unsaved(env, path, mark));
        found.push((named(path, kind, Some(why.into())), None));
    }
    found
}

fn named(path: &str, kind: ChangeKind, note: Option<String>) -> FileChange {
    FileChange {
        path: path.to_owned(),
        kind,
        added: 0,
        removed: 0,
        diff: None,
        note,
    }
}

/// Whether something other than a directory is at `path`, not through a
/// link on the way.
fn is_there(root: &Path, path: &str) -> bool {
    let path = root.join(path);
    fs::symlink_metadata(&path).is_ok_and(|m| !m.is_dir())
        && path
            .parent()
            .is_some_and(|dir| dir.canonicalize().is_ok_and(|real| real == dir))
}

/// Why a file that was moved here from a place that is not saved has no
/// diff: a renamed `.env` stays protected. `marks` has those files.
fn moved_in(
    tree: &Worktree,
    env: &Env,
    marks: &HashMap<Mark, &str>,
    path: &str,
) -> Option<&'static str> {
    let meta = fs::symlink_metadata(env.workspace.root().join(path)).ok()?;
    let mark = Mark::of(&meta);
    Some(tree.why_unsaved(env, marks.get(&mark)?, &mark))
}

fn mode_note(old: &Object, new: &Object) -> Option<String> {
    match (old.kind, new.kind) {
        (ObjectKind::File { executable: old }, ObjectKind::File { executable: new })
            if old != new =>
        {
            let mode = |x| if x { "755" } else { "644" };
            Some(format!("mode {} → {}", mode(old), mode(new)))
        }
        _ => None,
    }
}

/// Reads the contents of `work` and adds the diffs to `files`.
fn compare(
    tree: &Worktree,
    files: &mut [FileChange],
    work: Vec<Work>,
    hide: Hide<'_>,
    until: &Until,
) {
    for item in &work {
        if let Some(file) = files.get_mut(item.at) {
            file.note.get_or_insert_with(|| NOT_COMPARED.to_owned());
        }
    }
    let ids: Vec<String> = work
        .iter()
        .flat_map(|w| w.old.iter().chain(&w.new))
        .cloned()
        .collect();
    let mut queue = work.into_iter();
    let mut current = queue.next();
    let mut got: Vec<Result<Vec<u8>, String>> = Vec::new();
    let mut room = MAX_DIFFS;
    let result = tree.contents_up_to(MAX_FILE, &ids, until, |_, content| {
        got.push(content);
        let Some(item) = &current else { return };
        let wanted = usize::from(item.old.is_some()) + usize::from(item.new.is_some());
        if got.len() < wanted {
            return;
        }
        let mut sides = std::mem::take(&mut got).into_iter();
        let old = item.old.as_ref().and_then(|_| sides.next());
        let new = item.new.as_ref().and_then(|_| sides.next());
        if let Some(file) = files.get_mut(item.at)
            && until.check().is_ok()
        {
            one(file, item.link, old, new, hide, &mut room, until);
        }
        current = queue.next();
    });
    if let Err(skip) = result {
        tracing::debug!("not every change of a command was compared: {skip:?}");
    }
}

type Side = Option<Result<Vec<u8>, String>>;

/// Compares the two contents of one file.
fn one(
    file: &mut FileChange,
    link: bool,
    old: Side,
    new: Side,
    hide: Hide<'_>,
    room: &mut usize,
    until: &Until,
) {
    let mode = file.note.take().filter(|n| n != NOT_COMPARED);
    let (old, new) = match (old.transpose(), new.transpose()) {
        (Ok(old), Ok(new)) => (old, new),
        (Err(why), _) | (_, Err(why)) => {
            let why = if why == TOO_LARGE {
                "too large"
            } else {
                NOT_COMPARED
            };
            file.note = Some(why.to_owned());
            return;
        }
    };
    if link {
        let target = new.and_then(|new| String::from_utf8(new).ok());
        file.note = Some(match target {
            // A file that took the place of a link has no target.
            Some(target) if target.len() <= 4096 && !target.contains('\n') => {
                format!("link, now {}", hide(&target))
            }
            _ => "link".to_owned(),
        });
        return;
    }
    let text = |side: Option<Vec<u8>>| {
        let text = String::from_utf8(side.unwrap_or_default()).ok()?;
        (!text.contains('\0')).then_some(text)
    };
    let (Some(old), Some(new)) = (text(old), text(new)) else {
        file.note = Some("binary".to_owned());
        return;
    };
    // Before the comparison: a secret of several lines is none any more
    // once each has a `+` before it.
    let (old, new) = (hide(&old), hide(&new));
    file.note = mode;
    if old == new {
        if file.kind == ChangeKind::Changed {
            file.note = Some("only hidden secrets changed".to_owned());
        }
        return;
    }
    let diff = TextDiff::configure()
        .deadline(until.deadline)
        .diff_lines(old.as_str(), new.as_str());
    for change in diff.iter_all_changes() {
        match change.tag() {
            ChangeTag::Insert => file.added += 1,
            ChangeTag::Delete => file.removed += 1,
            ChangeTag::Equal => {}
        }
    }
    let text = diff.unified_diff().context_radius(3).to_string();
    match room.checked_sub(text.len()) {
        Some(left) => {
            *room = left;
            file.diff = Some(text);
        }
        None => file.note = Some("diff too large".to_owned()),
    }
}
