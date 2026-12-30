//! Going back over the last turns (RFC 0045; see `spec/sessions.md`,
//! "Undo"): the plan from the snapshots and the files as they are now, and
//! applying it, which can go on after a crash from `undo.json`.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

use crate::config::{Action, Tool};
use crate::events::{CallState, SessionEvent};
use crate::git::Until;
use crate::permissions::{Checker, resolve_path};
use crate::protocol::{UndoByCommand, UndoFailure, UndoPlan};
use crate::tools::todo::Task;
use crate::turn::UserInput;

use super::commands::Command;
use super::worktree::{Difference, ObjectKind, Touched, Worktree};

use super::snapshot::{Kind, Old, Saved, Snapshot, Snapshots, State, rebase, write_private};

/// The undo that is being applied, in the session's directory.
const PENDING: &str = "undo.json";
const FORMAT: u32 = 1;

const CHANGED: &str = "it changed meanwhile";
const DIR_THERE: &str = "a directory is there now";
const LINK_THERE: &str = "a link is there now";
const SOMETHING_THERE: &str = "something else is there now";
/// The most time for reading what commands changed.
const READING: Duration = Duration::from_secs(60);
const GONE: &str = "its saved files are gone";
const ELSEWHERE: &str = "its directory was replaced";

/// One thing to do. `seen` is what must be there for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
enum Step {
    /// Puts `old` at `path`; [`Old::Missing`] removes what is there.
    Put { path: String, old: Old, seen: State },
    /// Moves `from` back to `to`.
    Back {
        from: String,
        to: String,
        seen: State,
        /// What is at `to` and is replaced.
        there: State,
        /// What is at `from` once the whole change is undone.
        after: Option<State>,
    },
    /// Whether a file is executable; `seen` is its content.
    Executable {
        path: String,
        executable: bool,
        seen: State,
    },
    /// The mode of a directory, after its entries.
    Mode { path: String, mode: u32 },
    /// Removes a directory that was made for a change, if it is empty.
    RemoveDir { path: String },
}

/// The steps that undo one change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Steps {
    tool: Tool,
    steps: Vec<Step>,
}

/// A plan as `undo.json` keeps it, with how far it got.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pending {
    format: u32,
    /// The number of the first undone turn.
    pub first: u64,
    /// How many turns.
    pub turns: u64,
    /// The turns whose snapshots go.
    snapshots: Vec<u64>,
    /// Records of the history that stay.
    pub records: usize,
    pub message: UserInput,
    pub tasks: Vec<Task>,
    pub context_tokens: u64,
    changes: Vec<Steps>,
    /// Changes undone so far.
    next: usize,
    /// What could not be put back.
    pub failed: Vec<UndoFailure>,
}

/// What the user is shown, and what is done when they agree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub view: UndoPlan,
    pub pending: Pending,
    /// Ids of the background commands to stop.
    pub jobs: Vec<String>,
}

impl Plan {
    /// Whether `other`, made later, would do the same to the same files.
    pub fn same(&self, other: &Plan) -> bool {
        // A background command that ended meanwhile changes nothing.
        let view = UndoPlan {
            id: self.view.id.clone(),
            stale: self.view.stale,
            stopped: self.view.stopped.clone(),
            ..other.view.clone()
        };
        self.pending == other.pending && self.view == view
    }
}

/// The turns of a log that are not undone: the first and the last event of
/// each, as a range.
pub fn live_turns(log: &[SessionEvent]) -> Vec<std::ops::Range<usize>> {
    let mut turns: Vec<std::ops::Range<usize>> = Vec::new();
    // A turn goes on until the next message or undo.
    let mut open = false;
    for (at, event) in log.iter().enumerate() {
        let starts = matches!(event, SessionEvent::UserMessage { .. });
        let undone = match event {
            SessionEvent::Undone { turns, .. } => Some(*turns),
            _ => None,
        };
        if (starts || undone.is_some())
            && std::mem::take(&mut open)
            && let Some(last) = turns.last_mut()
        {
            last.end = at;
        }
        if starts {
            turns.push(at..log.len());
            open = true;
        }
        if let Some(n) = undone {
            let n = usize::try_from(n).unwrap_or(usize::MAX);
            turns.truncate(turns.len().saturating_sub(n));
        }
    }
    turns
}

/// The snapshots that can be undone now, oldest first: those of the last
/// turns, without a gap.
fn usable(mut snapshots: Vec<Snapshot>, live: usize) -> Vec<Snapshot> {
    let mut wanted = live;
    let mut from = snapshots.len();
    for snapshot in snapshots.iter().rev() {
        if wanted == 0 || snapshot.before != wanted - 1 {
            break;
        }
        wanted -= 1;
        from -= 1;
    }
    snapshots.split_off(from)
}

/// The plan to go back `turns` turns, or why that is not possible.
/// `running` has the running background commands, as id and command.
pub fn plan(
    id: String,
    turns: u64,
    store: &Snapshots,
    log: &[SessionEvent],
    running: &[(String, String)],
    checker: &Checker<'_>,
) -> Result<Plan, String> {
    let live = live_turns(log);
    let mut snapshots = usable(store.list(), live.len());
    let have = snapshots.len();
    let wanted = usize::try_from(turns).unwrap_or(usize::MAX);
    if have == 0 {
        return Err(if live.is_empty() {
            "there is no turn to undo".into()
        } else {
            "no turn can be undone: there are no snapshots of the last turns".into()
        });
    }
    if wanted == 0 {
        return Err("at least 1 turn".into());
    }
    if wanted > have {
        let what = if have == 1 { "turn" } else { "turns" };
        return Err(format!("only the last {have} {what} can be undone"));
    }
    let undone = snapshots.split_off(have - wanted);
    let Some(first) = undone.first() else {
        return Err("there is no turn to undo".into());
    };
    let mut builder = Builder::new(checker);
    // What to say of each command of each turn, in order.
    let mut said: Vec<Vec<(&Command, Said)>> = Vec::new();
    for snapshot in undone.iter().rev() {
        let mut of_turn = Vec::new();
        for change in snapshot.changes.iter().rev() {
            if let Kind::Command(command) = &change.kind {
                of_turn.push((&**command, builder.command(command, store.tree())));
            } else {
                builder.change(change);
            }
        }
        of_turn.reverse();
        said.push(of_turn);
    }
    said.reverse();
    let ranges = live.get(live.len() - wanted..).unwrap_or_default();
    let (commands, jobs) = commands(log, ranges, &said);
    let stopped: Vec<&(String, String)> =
        running.iter().filter(|(id, _)| jobs.contains(id)).collect();
    let mut view = UndoPlan {
        id,
        turns,
        message: first.message.text.clone(),
        commands,
        stopped: stopped.iter().map(|(_, c)| c.clone()).collect(),
        changed_later: std::mem::take(&mut builder.changed).into_iter().collect(),
        lost: std::mem::take(&mut builder.lost),
        move_back: std::mem::take(&mut builder.moved),
        ..UndoPlan::default()
    };
    let mut groups: IndexMap<usize, UndoByCommand> = IndexMap::new();
    for (path, delete) in std::mem::take(&mut builder.effects) {
        if let Some((number, command)) = builder.by_command.get(&path) {
            // Made by one command and removed by a later one.
            if builder.is_there_already(&path) {
                continue;
            }
            let group = groups.entry(*number).or_insert_with(|| UndoByCommand {
                command: command.clone(),
                ..UndoByCommand::default()
            });
            if delete {
                group.delete.push(path);
            } else {
                group.put_back.push(path);
            }
        } else if delete {
            view.delete.push(path);
        } else {
            view.put_back.push(path);
        }
    }
    // The oldest command first, as they ran.
    groups.sort_by(|a, _, b, _| b.cmp(a));
    view.by_commands = groups.into_values().collect();
    Ok(Plan {
        pending: Pending {
            format: FORMAT,
            first: first.turn,
            turns,
            snapshots: undone.iter().map(|s| s.turn).collect(),
            records: first.records,
            message: first.message.clone(),
            tasks: first.tasks.clone(),
            context_tokens: first.context_tokens,
            changes: builder.out,
            next: 0,
            failed: view.lost.clone(),
        },
        jobs: stopped.iter().map(|(id, _)| id.clone()).collect(),
        view,
    })
}

/// What the plan says of a recorded command.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Said {
    /// Its changes are undone, or named as lost.
    Undone,
    /// It changed nothing in the workspace.
    Nothing,
    /// Its changes stay, with the reason.
    Stays(String),
}

/// The commands that ran in `turns` of the log and whose effects stay, and
/// the ids of those that were started in the background. `said` has the
/// recorded ones of each turn.
fn commands(
    log: &[SessionEvent],
    turns: &[std::ops::Range<usize>],
    said: &[Vec<(&Command, Said)>],
) -> (Vec<String>, Vec<String>) {
    let mut ran = Vec::new();
    let mut jobs = Vec::new();
    for (turn, range) in turns.iter().enumerate() {
        let mut recorded = said.get(turn).map(Vec::as_slice).unwrap_or_default();
        // Calls that run: some providers use an id again in a later answer.
        let mut open: HashSet<&str> = HashSet::new();
        for event in log.get(range.clone()).unwrap_or_default() {
            let SessionEvent::ToolCall(call) = event else {
                continue;
            };
            if call.name != "run_command" {
                continue;
            }
            if call.state == CallState::Running {
                if !open.insert(&call.id) {
                    continue;
                }
                let Some(command) = call.arguments.get("command").and_then(|c| c.as_str()) else {
                    continue;
                };
                // They were recorded in the order they ran.
                let found = recorded
                    .iter()
                    .position(|(c, _)| c.call == call.id && c.command == command);
                let what = found.and_then(|at| {
                    let what = recorded.get(at).map(|(_, said)| said);
                    recorded = recorded.get(at + 1..).unwrap_or_default();
                    what
                });
                match what {
                    Some(Said::Undone) => {}
                    Some(Said::Stays(why)) => ran.push(format!("{command} ({why})")),
                    Some(Said::Nothing) | None => ran.push(command.to_owned()),
                }
            } else {
                open.remove(call.id.as_str());
                if let Some(job) = call
                    .result
                    .as_ref()
                    .and_then(|r| crate::tools::jobs::started_id(&r.text))
                {
                    jobs.push(job);
                }
            }
        }
    }
    (ran, jobs)
}

/// Makes the steps, newest change first.
struct Builder<'a> {
    checker: &'a Checker<'a>,
    out: Vec<Steps>,
    /// How many steps there are, to number them.
    count: usize,
    /// The numbers of the puts of each path and what they leave there.
    puts: HashMap<String, Vec<(usize, State)>>,
    /// The moves back, `from` and `to`, in order.
    backs: Vec<(usize, PathBuf, PathBuf)>,
    /// What happens to a path in the end: deleted, or put back.
    effects: IndexMap<String, bool>,
    moved: Vec<String>,
    changed: indexmap::IndexSet<String>,
    lost: Vec<UndoFailure>,
    /// Paths whose newer change cannot be undone: what is there is that
    /// change's, not one made later.
    stuck: HashSet<String>,
    /// How many commands there are, to number them.
    commands: usize,
    /// The newest command that changed a path, by the shown path, while no
    /// file tool did.
    by_command: HashMap<String, (usize, String)>,
    /// The shown paths that file tools changed.
    by_tools: HashSet<String>,
    /// The paths whose newest put is for a command.
    recorded: HashSet<String>,
}

impl<'a> Builder<'a> {
    fn new(checker: &'a Checker<'a>) -> Builder<'a> {
        Builder {
            checker,
            out: Vec::new(),
            count: 0,
            puts: HashMap::new(),
            backs: Vec::new(),
            effects: IndexMap::new(),
            moved: Vec::new(),
            changed: indexmap::IndexSet::new(),
            lost: Vec::new(),
            stuck: HashSet::new(),
            commands: 0,
            by_command: HashMap::new(),
            by_tools: HashSet::new(),
            recorded: HashSet::new(),
        }
    }

    fn shown(&self, path: &str) -> String {
        self.checker.workspace.locate(Path::new(path)).display()
    }

    fn lose(&mut self, path: &str, why: impl Into<String>) {
        let path_shown = self.shown(path);
        self.stuck.insert(path.to_owned());
        if !self.lost.iter().any(|l| l.path == path_shown) {
            self.lost.push(UndoFailure {
                path: path_shown,
                why: why.into(),
            });
        }
    }

    /// Adds a step, and remembers what it does to its path.
    fn push(&mut self, steps: &mut Vec<Step>, step: Step) {
        self.count += 1;
        match &step {
            Step::Put { path, old, .. } => {
                if let Some(state) = old.state() {
                    let puts = self.puts.entry(path.clone()).or_default();
                    puts.push((self.count, state));
                }
            }
            Step::Back { from, to, .. } => {
                self.backs.push((self.count, from.into(), to.into()));
            }
            Step::Executable { .. } | Step::Mode { .. } | Step::RemoveDir { .. } => {}
        }
        steps.push(step);
    }

    /// The newest put of `path` before step `before`.
    fn last_put(&self, path: &Path, before: usize) -> Option<&(usize, State)> {
        let puts = self.puts.get(path.to_str()?)?;
        puts.iter().rev().find(|(n, _)| *n < before)
    }

    /// What is at `path` after the steps so far, and whether that is what
    /// is on the disk now.
    fn at(&self, path: &str) -> (State, bool) {
        let mut path = PathBuf::from(path);
        let mut before = usize::MAX;
        for (number, from, to) in self.backs.iter().rev() {
            // A put after this move is what counts.
            if let Some((n, state)) = self.last_put(&path, before)
                && n > number
            {
                return (state.clone(), false);
            }
            before = *number;
            if let Some(earlier) = rebase(&path, to, from) {
                path = earlier;
            } else if path.starts_with(from) {
                return (State::Missing, false);
            }
        }
        if let Some((_, state)) = self.last_put(&path, before) {
            return (state.clone(), false);
        }
        // Below something that is removed: a link in the place of a
        // directory must not be looked through.
        if self.removed_above(&path).is_some() {
            return (State::Missing, false);
        }
        let stuck = path.to_str().is_some_and(|p| self.stuck.contains(p));
        (State::of(&path), !stuck)
    }

    /// Plans to put `old` at `path`; `known` is what the turn may have left
    /// there. `true` when there is something to do.
    fn put(
        &mut self,
        steps: &mut Vec<Step>,
        tool: Tool,
        path: &str,
        old: &Old,
        known: &[&State],
    ) -> bool {
        if let Old::Lost { why } = old {
            self.lose(path, why.clone());
            return false;
        }
        let (seen, on_disk) = self.at(path);
        if Some(&seen) == old.state().as_ref() {
            return false;
        }
        if let Err(why) = self.allowed(tool, path) {
            self.lose(path, why);
            return false;
        }
        let blocked = match (&seen, old) {
            (State::Dir, _) => Some(DIR_THERE),
            (State::Missing, _) => None,
            (_, Old::Dir { .. }) => Some(SOMETHING_THERE),
            // One that a command left is known; the link itself goes.
            (State::Link { .. }, Old::Object { .. } | Old::Missing)
                if on_disk
                    && known.contains(&&seen)
                    && matches!((tool, old), (Tool::DeleteFile, _) | (_, Old::Object { .. })) =>
            {
                None
            }
            (State::Link { .. }, Old::File { .. } | Old::Object { .. } | Old::Missing)
                if on_disk =>
            {
                Some(LINK_THERE)
            }
            _ => None,
        };
        if let Some(why) = blocked {
            self.lose(path, why);
            return false;
        }
        // The state before a recorded command says what was there, too.
        let told = on_disk || self.recorded.contains(path);
        if told && !known.contains(&&seen) {
            let shown = self.shown(path);
            self.changed.insert(shown);
        }
        self.recorded.remove(path);
        self.push(
            steps,
            Step::Put {
                path: path.to_owned(),
                old: old.clone(),
                seen,
            },
        );
        true
    }

    fn effect(&mut self, path: &str, delete: bool) {
        let shown = self.shown(path);
        self.by_command.remove(&shown);
        self.by_tools.insert(shown.clone());
        self.effects.insert(shown, delete);
    }

    /// The highest directory above `path` that a step removes.
    fn removed_above(&self, path: &Path) -> Option<PathBuf> {
        let mut above: Vec<&Path> = path.ancestors().skip(1).collect();
        above.reverse();
        above
            .into_iter()
            .find(|dir| {
                self.last_put(dir, usize::MAX)
                    .is_some_and(|(_, state)| *state == State::Missing)
            })
            .map(Path::to_path_buf)
    }

    /// As [`allowed`], for the time when the steps so far are done.
    fn allowed(&self, tool: Tool, path: &str) -> Result<(), String> {
        match self.removed_above(Path::new(path)) {
            // Its directories are made anew there.
            Some(above) => allowed_at(self.checker, tool, path, &above),
            None => allowed(self.checker, tool, path),
        }
    }

    /// Whether a path is already as the steps would leave it.
    fn is_there_already(&self, shown: &str) -> bool {
        let path = self.checker.workspace.root().join(shown);
        // Its executable bit may be all that differs.
        let bit = |s: &Step| matches!(s, Step::Executable { path: p, .. } if Path::new(p) == path);
        if self.out.iter().flat_map(|c| &c.steps).any(bit) {
            return false;
        }
        self.last_put(&path, usize::MAX)
            .is_some_and(|(_, state)| *state == State::of(&path))
    }

    /// Plans to undo what a command changed.
    fn command(&mut self, command: &Command, tree: Option<&Worktree>) -> Said {
        self.commands += 1;
        if let Some(why) = &command.why {
            return Said::Stays(why.clone());
        }
        let (Some(before), Some(after)) = (&command.before, &command.after) else {
            return Said::Stays("the server stopped while it ran".into());
        };
        for (path, touched) in &command.touched {
            let what = match touched {
                Touched::Created => "created",
                Touched::Changed => "changed",
                Touched::Deleted => "deleted",
            };
            let path = self.in_workspace(path);
            if let Some(path) = path {
                self.lose(&path, format!("{what} by {}", command.command));
            }
        }
        if before == after {
            return if command.touched.is_empty() {
                Said::Nothing
            } else {
                Said::Undone
            };
        }
        if command.moved_head {
            return Said::Stays("it moved HEAD, so its files stay".into());
        }
        let until = Until {
            deadline: Instant::now() + READING,
            cancel: tokio_util::sync::CancellationToken::new(),
        };
        let read = tree.ok_or(()).and_then(|tree| {
            let diff = tree.compare(before, after, &until).map_err(|e| {
                tracing::warn!("comparing what a command changed: {e:?}");
            })?;
            let contents = Contents::read(tree, &diff, &until)?;
            Ok((diff, contents))
        });
        let Ok((diff, contents)) = read else {
            return Said::Stays(GONE.into());
        };
        self.undo_command(command, &diff, &contents);
        Said::Undone
    }

    /// An entry of a tree as an absolute path; `None` when it would lead
    /// out of the workspace.
    fn in_workspace(&self, path: &str) -> Option<String> {
        let plain = |c| matches!(c, std::path::Component::Normal(_));
        if path.is_empty() || !Path::new(path).components().all(plain) {
            return None;
        }
        let path = self.checker.workspace.root().join(path);
        path.to_str().map(str::to_owned)
    }

    fn undo_command(&mut self, command: &Command, diff: &[Difference], contents: &Contents) {
        let older: HashSet<&str> = command.older.iter().map(String::as_str).collect();
        let (mut deletes, mut puts) = (Vec::new(), Vec::new());
        let mut done = Vec::new();
        // What it created goes first: it may be in the way.
        for d in diff.iter().filter(|d| d.old.is_none()) {
            let Some(path) = self.in_workspace(&d.path) else {
                continue;
            };
            if older.contains(d.path.as_str()) {
                self.lose(&path, format!("may be older than {}", command.command));
                continue;
            }
            let new = contents.state(d.new.as_ref());
            let known: Vec<&State> = new.iter().collect();
            if self.put(&mut deletes, Tool::DeleteFile, &path, &Old::Missing, &known) {
                done.push((path, true));
            }
        }
        // A directory where a file was: only when nothing else is in it.
        let files: HashSet<&str> = diff
            .iter()
            .filter(|d| d.old.is_some())
            .map(|d| d.path.as_str())
            .collect();
        let mut dirs: Vec<&Path> = diff
            .iter()
            .filter(|d| d.old.is_none())
            .flat_map(|d| Path::new(&d.path).ancestors().skip(1))
            .filter(|dir| {
                dir.ancestors()
                    .any(|a| a.to_str().is_some_and(|a| files.contains(a)))
            })
            .collect();
        dirs.sort_by_key(|dir| (std::cmp::Reverse(dir.components().count()), *dir));
        dirs.dedup();
        for dir in dirs {
            let Some(path) = dir.to_str().and_then(|d| self.in_workspace(d)) else {
                continue;
            };
            if State::of(Path::new(&path)) != State::Dir {
                continue;
            }
            self.count += 1;
            let removed = self.puts.entry(path.clone()).or_default();
            removed.push((self.count, State::Missing));
            deletes.push(Step::RemoveDir { path });
        }
        for d in diff.iter().filter(|d| d.old.is_some()) {
            let Some(path) = self.in_workspace(&d.path) else {
                continue;
            };
            let old = contents.old(d, command.modes.get(&d.path).copied());
            let new = contents.state(d.new.as_ref());
            let known: Vec<&State> = match (&new, &d.new) {
                (Some(state), _) => vec![state],
                (None, None) => vec![&State::Missing],
                (None, Some(_)) => Vec::new(),
            };
            let mut changed = self.put(&mut puts, Tool::WriteFile, &path, &old, &known);
            if let (Some(executable), Old::Object { hash, .. }) = (changed_bit(d), &old)
                && !changed
                && !self.stuck.contains(&path)
            {
                let seen = State::File { hash: hash.clone() };
                puts.push(Step::Executable {
                    path: path.clone(),
                    executable,
                    seen,
                });
                changed = true;
            }
            if changed {
                done.push((path, false));
            }
        }
        for (path, delete) in done {
            let shown = self.shown(&path);
            self.recorded.insert(path);
            if !self.by_tools.contains(&shown) {
                let by = (self.commands, command.command.clone());
                self.by_command.entry(shown.clone()).or_insert(by);
            }
            self.effects.insert(shown, delete);
        }
        for (tool, steps) in [(Tool::DeleteFile, deletes), (Tool::WriteFile, puts)] {
            if !steps.is_empty() {
                self.out.push(Steps { tool, steps });
            }
        }
    }

    fn change(&mut self, change: &Saved) {
        let mut steps = Vec::new();
        match &change.kind {
            Kind::Write {
                path,
                old,
                new,
                end,
            } => {
                let new = new.clone().map(|hash| State::File { hash });
                let known: Vec<&State> = new.iter().chain(end).collect();
                if self.put(&mut steps, change.tool, path, old, &known) {
                    self.effect(path, *old == Old::Missing);
                }
            }
            Kind::Move { from, to, replaced } => {
                self.moved(&mut steps, change, from, to, replaced);
            }
            // Planned by `Builder::command`.
            Kind::Command(_) => return,
            Kind::Delete { entries } => {
                let mut put = 0;
                for entry in entries {
                    if self.put(
                        &mut steps,
                        change.tool,
                        &entry.path,
                        &entry.old,
                        &[&State::Missing],
                    ) {
                        put += 1;
                    }
                }
                let made: HashSet<String> = steps
                    .iter()
                    .filter_map(|s| match s {
                        Step::Put { path, .. } => Some(path.clone()),
                        _ => None,
                    })
                    .collect();
                for entry in entries.iter().rev() {
                    if let Old::Dir { mode } = entry.old
                        && made.contains(&entry.path)
                    {
                        steps.push(Step::Mode {
                            path: entry.path.clone(),
                            mode,
                        });
                    }
                }
                if let Some(root) = entries.first()
                    && put > 0
                {
                    if matches!(root.old, Old::Dir { .. }) {
                        let shown = format!("{}/", self.shown(&root.path));
                        self.effects.insert(shown, false);
                    } else {
                        self.effect(&root.path, false);
                    }
                }
            }
        }
        for dir in change.dirs.iter().rev() {
            steps.push(Step::RemoveDir { path: dir.clone() });
        }
        self.out.push(Steps {
            tool: change.tool,
            steps,
        });
    }

    fn moved(
        &mut self,
        steps: &mut Vec<Step>,
        change: &Saved,
        from: &str,
        to: &str,
        replaced: &Old,
    ) {
        let (seen, _) = self.at(to);
        let (there, on_disk) = self.at(from);
        // The server stopped, or the move failed, before it was made.
        if !change.done && there != State::Missing {
            return;
        }
        let refused = allowed(self.checker, change.tool, from)
            .and_then(|()| allowed(self.checker, change.tool, to));
        if let Err(why) = refused {
            self.lose(to, why);
            return;
        }
        if seen == State::Missing {
            self.lose(to, "it is no longer there");
        } else if there == State::Dir {
            self.lose(from, DIR_THERE);
            return;
        } else if there != State::Missing && seen == State::Dir {
            self.lose(from, SOMETHING_THERE);
            return;
        } else {
            if there != State::Missing && on_disk {
                let shown = self.shown(from);
                self.changed.insert(shown);
            }
            self.moved
                .push(format!("{} → {}", self.shown(to), self.shown(from)));
            self.push(
                steps,
                Step::Back {
                    from: to.to_owned(),
                    to: from.to_owned(),
                    seen,
                    there,
                    after: replaced.state(),
                },
            );
        }
        if *replaced != Old::Missing
            && self.put(steps, change.tool, to, replaced, &[&State::Missing])
        {
            self.effect(to, false);
        }
    }
}

/// The contents of what a command changed: their hashes, as undo compares
/// files, and the targets of links.
#[derive(Default)]
struct Contents {
    hashes: HashMap<String, String>,
    targets: HashMap<String, String>,
}

impl Contents {
    fn read(tree: &Worktree, diff: &[Difference], until: &Until) -> Result<Contents, ()> {
        let mut out = Contents::default();
        let mut links = HashSet::new();
        let mut ids: Vec<String> = Vec::new();
        for object in diff.iter().flat_map(|d| [&d.old, &d.new]).flatten() {
            ids.push(object.id.clone());
            if object.kind == ObjectKind::Link {
                links.insert(object.id.clone());
            }
        }
        ids.sort();
        ids.dedup();
        tree.contents(&ids, until, |id, content| {
            let Ok(bytes) = content else { return };
            out.hashes
                .insert(id.to_owned(), super::snapshot::hash(&bytes));
            if links.contains(id)
                && let Ok(target) = String::from_utf8(bytes)
            {
                out.targets.insert(id.to_owned(), target);
            }
        })
        .map_err(|e| tracing::warn!("reading what a command changed: {e:?}"))?;
        Ok(out)
    }

    fn state(&self, object: Option<&super::worktree::Object>) -> Option<State> {
        let object = object?;
        Some(match object.kind {
            ObjectKind::Link => State::Link {
                target: self.targets.get(&object.id)?.clone(),
            },
            ObjectKind::File { .. } => State::File {
                hash: self.hashes.get(&object.id)?.clone(),
            },
        })
    }

    /// What was at the path of `d`; `mode` is that of its file, when a tree
    /// does not hold it.
    fn old(&self, d: &Difference, mode: Option<u32>) -> Old {
        let lost = || Old::Lost {
            why: "the saved content is gone or was changed".into(),
        };
        let Some(object) = &d.old else {
            return Old::Missing;
        };
        match (object.kind, self.state(Some(object))) {
            (ObjectKind::Link, Some(State::Link { target })) => Old::Link { target },
            (ObjectKind::File { executable }, Some(State::File { hash })) => Old::Object {
                id: object.id.clone(),
                hash,
                // A file that is still there keeps its mode.
                mode: match d.new.as_ref().map(|n| n.kind) {
                    Some(ObjectKind::File { .. }) => None,
                    _ => mode,
                },
                executable,
            },
            _ => lost(),
        }
    }
}

/// The executable bit a file had, when the command changed it.
fn changed_bit(d: &Difference) -> Option<bool> {
    match (d.old.as_ref()?.kind, d.new.as_ref()?.kind) {
        (ObjectKind::File { executable: old }, ObjectKind::File { executable: new }) => {
            (old != new).then_some(old)
        }
        _ => None,
    }
}

/// `mode` with or without the right to execute, for whoever may read.
fn with_bit(mode: u32, executable: bool) -> u32 {
    if executable {
        mode | ((mode & 0o444) >> 2)
    } else {
        mode & !0o111
    }
}

/// The tools whose changes are recorded.
const TOOLS: &[Tool] = &[
    Tool::EditFile,
    Tool::WriteFile,
    Tool::MoveFile,
    Tool::DeleteFile,
    Tool::GenerateImage,
];

/// Whether `path` may be changed back now: inside the boundary, no `deny`
/// rule for the tool that changed it, and its directory still the same
/// place.
fn allowed(checker: &Checker<'_>, tool: Tool, path: &str) -> Result<(), String> {
    allowed_at(checker, tool, path, Path::new(path))
}

/// [`allowed`], when `at`, which is `path` or above it, is gone by then.
fn allowed_at(checker: &Checker<'_>, tool: Tool, path: &str, at: &Path) -> Result<(), String> {
    // The name comes from a file: another tool has weaker rules.
    if !TOOLS.contains(&tool) {
        return Err(format!("{} changes no files", tool.name()));
    }
    let path = Path::new(path);
    let Some(parent) = at.parent() else {
        return Err(ELSEWHERE.into());
    };
    if !path.is_absolute() || resolve_path(parent) != parent {
        return Err(ELSEWHERE.into());
    }
    let decision = checker.check_path(tool, &checker.workspace.locate(path));
    if decision.action == Action::Deny {
        return Err(format!("denied: {}", decision.reason));
    }
    Ok(())
}

pub fn is_pending(session: &Path) -> bool {
    fs::symlink_metadata(session.join(PENDING)).is_ok()
}

impl Pending {
    /// The undo a stopped server left, if there is one.
    pub fn read(session: &Path) -> Result<Option<Pending>, String> {
        let path = session.join(PENDING);
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.to_string()),
        };
        let pending: Pending = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        if pending.format != FORMAT {
            return Err(format!("format {}", pending.format));
        }
        Ok(Some(pending))
    }

    pub fn write(&self, session: &Path) -> Result<(), String> {
        let bytes = serde_json::to_vec(self).map_err(|e| e.to_string())?;
        write_private(session, &session.join(PENDING), &bytes)
    }

    /// Puts the files back, as far as that was not done; every path is
    /// checked again just before. What fails is in `failed`.
    pub fn put_back(&mut self, session: &Path, store: &Snapshots, checker: &Checker<'_>) {
        while let Some(change) = self.changes.get(self.next) {
            let mut failed = Vec::new();
            for step in &change.steps {
                if let Err((path, why)) = step.run(change.tool, store, checker) {
                    failed.push(UndoFailure {
                        path: checker.workspace.locate(Path::new(path)).display(),
                        why,
                    });
                }
            }
            self.next += 1;
            for failure in failed {
                if !self.failed.contains(&failure) {
                    self.failed.push(failure);
                }
            }
            if let Err(e) = self.write(session) {
                // A crash now repeats this change, which changes nothing.
                tracing::warn!("saving how far the undo is: {e}");
            }
        }
    }

    /// The last step: the snapshots of the undone turns go, then
    /// `undo.json`.
    pub fn finish(&self, session: &Path, store: &Snapshots) -> Result<(), String> {
        store.remove(&self.snapshots)?;
        discard(session)
    }

    /// The event for the log.
    pub fn event(&self) -> SessionEvent {
        SessionEvent::Undone {
            turns: self.turns,
            first: self.first,
            text: self.message.text.clone(),
            images: self.message.images.clone(),
            context_tokens: self.context_tokens,
        }
    }

    /// The notice about what could not be put back.
    pub fn failures(&self) -> Option<String> {
        if self.failed.is_empty() {
            return None;
        }
        let list: Vec<String> = self
            .failed
            .iter()
            .map(|f| format!("{} ({})", f.path, f.why))
            .collect();
        Some(format!("not put back: {}", list.join(", ")))
    }
}

/// Removes `undo.json`.
pub fn discard(session: &Path) -> Result<(), String> {
    match fs::remove_file(session.join(PENDING)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e.to_string()),
        _ => Ok(()),
    }
}

impl Step {
    /// Does it, unless it is done already. The error names the path.
    fn run(
        &self,
        tool: Tool,
        store: &Snapshots,
        checker: &Checker<'_>,
    ) -> Result<(), (&str, String)> {
        match self {
            Step::Put { path, old, seen } => {
                put(tool, store, checker, path, old, seen).map_err(|why| (path.as_str(), why))
            }
            Step::Back {
                from,
                to,
                seen,
                there,
                after,
            } => {
                let (now, target) = (
                    State::of(Path::new(from.as_str())),
                    State::of(Path::new(to.as_str())),
                );
                // Done before a crash: the thing is back, and `from` is
                // empty or has what the next step put there.
                if target == *seen && (now == State::Missing || Some(&now) == after.as_ref()) {
                    return Ok(());
                }
                let fail = |why: String| (from.as_str(), why);
                if now != *seen || target != *there {
                    return Err(fail(CHANGED.into()));
                }
                allowed(checker, tool, from).map_err(fail)?;
                allowed(checker, tool, to).map_err(fail)?;
                make_parent(to)
                    .and_then(|()| fs::rename(from, to))
                    .map_err(|e| fail(e.to_string()))
            }
            Step::Executable {
                path,
                executable,
                seen,
            } => {
                let fail = |why: String| (path.as_str(), why);
                allowed(checker, tool, path).map_err(fail)?;
                // A regular file: a link has another state.
                if State::of(Path::new(path)) != *seen {
                    return Err(fail(CHANGED.into()));
                }
                let mode = fs::symlink_metadata(path)
                    .map_err(|e| fail(e.to_string()))?
                    .permissions()
                    .mode();
                set_mode(path, with_bit(mode, *executable)).map_err(|e| fail(e.to_string()))
            }
            Step::Mode { path, mode } => {
                let is_dir = State::of(Path::new(path)) == State::Dir;
                if is_dir && allowed(checker, tool, path).is_ok() {
                    set_mode(path, *mode).map_err(|e| (path.as_str(), e.to_string()))?;
                }
                Ok(())
            }
            Step::RemoveDir { path } => {
                // Not empty, gone or a link: it stays.
                if allowed(checker, tool, path).is_ok() {
                    let _ = fs::remove_dir(path);
                }
                Ok(())
            }
        }
    }
}

fn put(
    tool: Tool,
    store: &Snapshots,
    checker: &Checker<'_>,
    path: &str,
    old: &Old,
    seen: &State,
) -> Result<(), String> {
    let now = State::of(Path::new(path));
    if Some(&now) == old.state().as_ref() {
        return Ok(());
    }
    allowed(checker, tool, path)?;
    if now != *seen {
        return Err(CHANGED.into());
    }
    let text = |e: io::Error| e.to_string();
    match old {
        Old::Missing => fs::remove_file(path).map_err(text),
        Old::File { hash, mode } => {
            let bytes = store.blob(hash)?;
            make_parent(path).map_err(text)?;
            let mode = fs::Permissions::from_mode(*mode & 0o7777);
            crate::tools::write_atomic(Path::new(path), &bytes, Some(mode)).map_err(text)
        }
        Old::Object {
            id,
            mode,
            executable,
            hash,
        } => {
            let bytes = store.object(id)?;
            // Both names come from a file.
            if super::snapshot::hash(&bytes) != *hash {
                return Err("the saved content was changed".into());
            }
            make_parent(path).map_err(text)?;
            let there = fs::symlink_metadata(path)
                .ok()
                .filter(fs::Metadata::is_file);
            let there = there.map(|m| m.permissions().mode() & 0o7777);
            let mode = with_bit(mode.or(there).unwrap_or(0o644) & 0o7777, *executable);
            let mode = fs::Permissions::from_mode(mode);
            crate::tools::write_atomic(Path::new(path), &bytes, Some(mode)).map_err(text)
        }
        Old::Link { target } => {
            make_parent(path).map_err(text)?;
            // Through a new name, so that what is there is replaced at once.
            let temp = format!("{path}.sprcode-{}.tmp", std::process::id());
            std::os::unix::fs::symlink(target, &temp).map_err(text)?;
            fs::rename(&temp, path).map_err(|e| {
                let _ = fs::remove_file(&temp);
                e.to_string()
            })
        }
        Old::Dir { mode } => {
            make_parent(path).map_err(text)?;
            // Writable until its entries are there; then `Step::Mode`.
            fs::DirBuilder::new()
                .mode((*mode & 0o777) | 0o700)
                .create(path)
                .map_err(text)
        }
        Old::Lost { why } => Err(why.clone()),
    }
}

fn make_parent(path: &str) -> io::Result<()> {
    match Path::new(path).parent() {
        Some(parent) => fs::create_dir_all(parent),
        None => Ok(()),
    }
}

fn set_mode(path: &str, mode: u32) -> io::Result<()> {
    fs::set_permissions(path, fs::Permissions::from_mode(mode & 0o7777))
}

#[cfg(test)]
mod tests;
