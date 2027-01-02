//! Recording what the commands of a session change (RFC 0066): a state of
//! the workspace before and after each one. The first state of a session
//! reads every file, so a thread of its own makes it when a turn starts.

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use crate::git::Until;
use crate::sync::lock;
use crate::tools::Env;
use crate::tools::changes::Changes;
use crate::tools::record::Recording;

use super::changes::{Around, Hide, changes};
use super::worktree::{Difference, Recorded, Skip, Touched, Worktree, touched};

/// The most time a command waits for one state.
const WAIT: Duration = Duration::from_secs(2);
/// The most time of the first state.
const FIRST: Duration = Duration::from_secs(600);
/// After so many states in a row that failed, there are no more.
const FAILURES: u32 = 3;
/// File times are those of the last tick of the kernel's clock, a little
/// before the time a program reads.
const TICK: Duration = Duration::from_millis(20);

/// A command of a turn, as its snapshot keeps it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Command {
    /// The id of its call; not unique with every provider.
    pub call: String,
    pub command: String,
    /// The trees of the workspace; without `after`, it did not end or
    /// `why` says more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
    /// Modes of files before that are neither `644` nor `755`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub modes: BTreeMap<String, u32>,
    /// What it did to files that are not saved.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub touched: Vec<(String, Touched)>,
    /// Files that are new in the tree, but may be older than the command.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub older: Vec<String>,
    /// It moved `HEAD` of the user's repository and changed files.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub moved_head: bool,
    /// Why it was not recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Phase {
    /// The next state is a first one.
    Cold,
    /// The first state is being made.
    Busy,
    Ready,
    /// No more states in this session.
    Off(Skip),
}

struct Status {
    phase: Phase,
    failures: u32,
    /// What to tell the user, and whether that was done.
    notice: Option<String>,
    told: bool,
}

/// Records the commands of one session.
pub struct Commands {
    tree: Worktree,
    status: Mutex<Status>,
    changed: Condvar,
    /// Stops the thread of the first state.
    stop: CancellationToken,
    /// [`WAIT`]; less in tests.
    wait: Duration,
}

impl Commands {
    pub fn new(tree: Worktree) -> Commands {
        Commands {
            tree,
            status: Mutex::new(Status {
                phase: Phase::Cold,
                failures: 0,
                notice: None,
                told: false,
            }),
            changed: Condvar::new(),
            stop: CancellationToken::new(),
            wait: WAIT,
        }
    }

    #[cfg(test)]
    pub fn set_wait(&mut self, wait: Duration) {
        self.wait = wait;
    }

    /// Starts the first state, unless it is there or on its way.
    pub fn warm(self: &Arc<Self>, env: &Env) {
        {
            let mut status = lock(&self.status);
            if status.phase != Phase::Cold {
                return;
            }
            status.phase = Phase::Busy;
        }
        let (this, mut env) = (self.clone(), env.clone());
        // It holds the snapshots, whose end stops this thread.
        env.record = Recording::default();
        std::thread::spawn(move || {
            let until = Until {
                deadline: Instant::now() + FIRST,
                cancel: this.stop.clone(),
            };
            let result = this
                .tree
                .record(&env, None, &until)
                .and_then(|_| this.tree.trim(None, &until));
            let mut status = lock(&this.status);
            match result {
                Ok(()) => status.phase = Phase::Ready,
                Err(skip) => status.failed(&skip),
            }
            drop(status);
            this.changed.notify_all();
        });
    }

    fn until(&self, cancel: &CancellationToken) -> Until {
        Until {
            deadline: Instant::now() + self.wait,
            cancel: cancel.clone(),
        }
    }

    /// The state before a command, as `place` of its turn.
    pub fn before(
        self: &Arc<Self>,
        env: &Env,
        place: (u64, usize),
        cancel: &CancellationToken,
    ) -> Result<Recorded, Skip> {
        self.warm(env);
        let until = self.until(cancel);
        let mut status = lock(&self.status);
        loop {
            match &status.phase {
                Phase::Ready => break,
                Phase::Off(skip) => return Err(skip.clone()),
                // The first state failed; a next command tries again.
                Phase::Cold => return Err(Skip::Starting),
                Phase::Busy => {}
            }
            until.check().map_err(|e| match Skip::from(e) {
                Skip::Slow => Skip::Starting,
                other => other,
            })?;
            // Short, as a cancelled turn does not wake it.
            status = self
                .changed
                .wait_timeout(status, TICK)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        drop(status);
        self.state(env, place, "before", &until)
    }

    /// The state after it, also when the turn was cancelled, and what
    /// changed between the two.
    pub fn after(
        self: &Arc<Self>,
        env: &Env,
        place: (u64, usize),
        before: &Recorded,
        command: &mut Command,
        hide: Hide<'_>,
    ) -> Result<Changes, Skip> {
        let until = self.until(&self.stop);
        let after = self.state(env, place, "after", &until)?;
        let diff = self.tree.compare(&before.tree, &after.tree, &until)?;
        command.touched = touched(before, &after, &diff);
        command.moved_head = before.head != after.head && !diff.is_empty();
        command.modes = diff
            .iter()
            .filter(|d| d.old.is_some())
            .filter_map(|d| Some((d.path.clone(), *before.modes.get(&d.path)?)))
            .collect();
        command.older = older(env, before, &diff);
        let around = Around {
            before,
            after: &after,
            diff: &diff,
            touched: &command.touched,
            older: &command.older,
        };
        // At most a second more for the diffs (RFC 0065).
        let until = Until {
            deadline: Instant::now() + self.wait / 2,
            cancel: self.stop.clone(),
        };
        let changes = changes(&self.tree, env, &around, hide, &until);
        command.after = Some(after.tree);
        Ok(changes)
    }

    fn state(
        self: &Arc<Self>,
        env: &Env,
        (turn, number): (u64, usize),
        end: &str,
        until: &Until,
    ) -> Result<Recorded, Skip> {
        let name = format!("{number}-{end}");
        let result = self.tree.record(env, Some((turn, &name)), until);
        let mut status = lock(&self.status);
        match &result {
            Ok(_) => status.failures = 0,
            Err(Skip::Cancelled) => {}
            Err(skip) => {
                status.failed(skip);
                drop(status);
                // Without a limit of two seconds it gets further.
                self.warm(env);
            }
        }
        result
    }

    /// Brings the repository below its limit on a thread of its own.
    pub fn trim(self: &Arc<Self>, turn: u64) {
        let this = self.clone();
        std::thread::spawn(move || {
            let until = Until {
                deadline: Instant::now() + FIRST,
                cancel: this.stop.clone(),
            };
            match this.tree.trim(Some(turn), &until) {
                Err(skip @ Skip::TooBig(_)) => lock(&this.status).failed(&skip),
                Err(e) => tracing::warn!("cleaning the saved states: {e:?}"),
                Ok(()) => {}
            }
        });
    }

    /// Stops what still runs: the session ended.
    pub fn stop(&self) {
        self.stop.cancel();
    }

    pub fn take_notice(&self) -> Option<String> {
        lock(&self.status).notice.take()
    }
}

impl Status {
    fn failed(&mut self, skip: &Skip) {
        tracing::warn!("what commands change was not recorded: {skip:?}");
        self.failures += 1;
        let ends = skip.lasts() || self.failures >= FAILURES;
        self.phase = if ends {
            Phase::Off(skip.clone())
        } else {
            Phase::Cold
        };
        // Without `git`, undo names the commands, as it did before.
        let quiet = matches!(skip, Skip::NoGit | Skip::OldGit(_) | Skip::Cancelled);
        if ends && !quiet && !std::mem::replace(&mut self.told, true) {
            self.notice = Some(format!(
                "undo will not put back what commands change in this session: {}",
                skip.reason()
            ));
        }
    }
}

/// The files that are new in `diff`, but may be the user's from before the
/// command: ignored ones that came into view, or moved in from elsewhere.
fn older(env: &Env, before: &Recorded, diff: &[Difference]) -> Vec<String> {
    let ignores = |d: &Difference| {
        let name = d.path.rsplit('/').next().unwrap_or("");
        name == ".gitignore" || name == ".ignore"
    };
    let rules_changed = diff.iter().any(ignores);
    let start = before.at.checked_sub(TICK).unwrap_or(before.at);
    let known: std::collections::HashSet<&str> = diff
        .iter()
        .filter_map(|d| Some(d.old.as_ref()?.id.as_str()))
        .collect();
    diff.iter()
        .filter(|d| d.old.is_none())
        .filter(|d| {
            // Renamed in the workspace: undo puts the old one back.
            let renamed = d
                .new
                .as_ref()
                .is_some_and(|n| known.contains(n.id.as_str()));
            let made = || {
                let meta = fs::symlink_metadata(env.workspace.root().join(&d.path)).ok()?;
                meta.created().ok().or_else(|| {
                    let seconds = u64::try_from(meta.ctime()).ok()?;
                    let nanos = u32::try_from(meta.ctime_nsec()).ok()?;
                    UNIX_EPOCH.checked_add(Duration::new(seconds, nanos))
                })
            };
            before.unsaved.contains_key(&d.path)
                || (rules_changed && !ignores(d))
                || (!renamed && made().is_some_and(|at: SystemTime| at < start))
        })
        .map(|d| d.path.clone())
        .collect()
}
