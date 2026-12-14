//! The running MCP servers of a sprcode server, one process per server and
//! workspace, shared by the sessions of that workspace.
//!
//! - A server starts on the first [`Pool::get`] for its key; callers that
//!   come while it starts wait for the same start. [`Pool::prepare`]
//!   starts the servers a session or a turn needs, without waiting.
//! - A server that exited is started again once on the next `get`; after
//!   a second exit within [`CRASH_WINDOW`] it stays failed until
//!   [`Pool::restart`] or a changed `[mcp.servers.NAME]`
//!   ([`Pool::apply_config`]). A start that fails counts as an exit.
//! - [`Pool::reap`] stops servers that were not used for the idle time.

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::future::BoxFuture;
use indexmap::IndexMap;
use tokio::task::AbortHandle;

use super::server::{LeftOut, Server, Setup, State, Tool};
use super::{Error, MAX_TOOLS_ALL, Result};
use crate::config::{Mcp, McpServer, McpStart};
use crate::sync::lock;

/// A server not used for this long is stopped.
pub const IDLE: Duration = Duration::from_secs(5 * 60);

/// Two exits within this time leave a server failed.
pub const CRASH_WINDOW: Duration = Duration::from_secs(60);

/// Starts a server; [`Server::start`] outside the tests.
pub type Starter = Arc<dyn Fn(Setup) -> BoxFuture<'static, Result<Server>> + Send + Sync>;

/// Server name and workspace.
pub type Key = (String, PathBuf);

/// What `sprcode mcp` shows of one server process, or of a server that
/// has no process (`workspace` is `None`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessStatus {
    pub name: String,
    pub workspace: Option<PathBuf>,
    pub state: PoolState,
    /// Sessions that used it, by id, sorted.
    pub sessions: Vec<String>,
    /// The names of the tools offered.
    pub tools: Vec<String>,
    /// Tools not offered, and why.
    pub left_out: Vec<LeftOut>,
    /// The last lines of its standard error, safe for a terminal.
    pub stderr: Vec<String>,
}

/// A server's state as the pool sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PoolState {
    /// Not running: never started, stopped, or gone after an exit.
    Stopped,
    /// Being started; also while its slot is busy.
    Starting,
    Ready,
    /// Exited twice within [`CRASH_WINDOW`], or failed to start twice; or
    /// the process is gone and the next use starts it again. Why.
    Failed(String),
}

#[derive(Default)]
struct Slot {
    server: Option<Arc<Server>>,
    /// Exits and failed starts within the window.
    crashes: VecDeque<Instant>,
    /// Set when it stays failed.
    failed: Option<String>,
    /// The reason of the last failed start, shown until the next start.
    last_error: Option<String>,
    last_used: Option<Instant>,
    sessions: BTreeSet<String>,
    /// The last stderr lines of a server that is gone.
    stderr: Vec<String>,
}

struct Entry {
    setup: Setup,
    slot: tokio::sync::Mutex<Slot>,
}

struct Config {
    mcp: Mcp,
    remove_env: Vec<String>,
}

struct Inner {
    entries: Mutex<IndexMap<Key, Arc<Entry>>>,
    config: Mutex<Config>,
    starter: Starter,
    idle: Duration,
}

/// The pool; clones share it.
#[derive(Clone)]
pub struct Pool {
    inner: Arc<Inner>,
}

impl Default for Pool {
    fn default() -> Pool {
        Pool::new()
    }
}

impl Pool {
    /// A pool that starts server processes.
    pub fn new() -> Pool {
        let starter: Starter = Arc::new(|setup: Setup| {
            Box::pin(async move { Server::start(&setup).await })
                as BoxFuture<'static, Result<Server>>
        });
        Pool::with_starter(starter, IDLE)
    }

    /// A pool with its own way to start servers and idle time; for tests.
    pub fn with_starter(starter: Starter, idle: Duration) -> Pool {
        Pool {
            inner: Arc::new(Inner {
                entries: Mutex::new(IndexMap::new()),
                config: Mutex::new(Config {
                    mcp: Mcp::default(),
                    remove_env: Vec::new(),
                }),
                starter,
                idle,
            }),
        }
    }

    /// Takes the `[mcp]` of a (re)loaded configuration and the variables
    /// to remove from a server's environment. The processes of a server
    /// whose table changed or is gone stop; returns their names.
    pub async fn apply_config(&self, mcp: &Mcp, remove_env: Vec<String>) -> Vec<String> {
        {
            let mut config = lock(&self.inner.config);
            config.mcp = mcp.clone();
            config.remove_env = remove_env;
        }
        let gone: Vec<(Key, Arc<Entry>)> = {
            let mut entries = lock(&self.inner.entries);
            let keys: Vec<Key> = entries
                .iter()
                .filter(|((name, workspace), entry)| {
                    self.setup(name, workspace)
                        .is_none_or(|setup| setup != entry.setup)
                })
                .map(|(key, _)| key.clone())
                .collect();
            keys.into_iter()
                .filter_map(|key| entries.shift_remove(&key).map(|e| (key, e)))
                .collect()
        };
        let mut names = Vec::new();
        for ((name, _), entry) in gone {
            stop_slot(&mut *entry.slot.lock().await).await;
            if !names.contains(&name) {
                names.push(name);
            }
        }
        names
    }

    /// The names of the servers in `[mcp]`, in file order.
    pub fn names(&self) -> Vec<String> {
        lock(&self.inner.config)
            .mcp
            .servers
            .keys()
            .cloned()
            .collect()
    }

    /// What starts server `name` for `workspace`, from the configuration.
    fn setup(&self, name: &str, workspace: &Path) -> Option<Setup> {
        let config = lock(&self.inner.config);
        let server: &McpServer = config.mcp.servers.get(name)?;
        Some(Setup {
            name: name.to_owned(),
            command: server.command.clone(),
            env: server.env.clone(),
            workspace: workspace.to_owned(),
            timeout: server.timeout,
            remove_env: config.remove_env.clone(),
        })
    }

    /// The server `name` for `workspace`, started when it does not run, for
    /// `session`.
    pub async fn get(&self, name: &str, workspace: &Path, session: &str) -> Result<Arc<Server>> {
        let Some(setup) = self.setup(name, workspace) else {
            return Err(Error::Unknown(format!("no MCP server {name} in [mcp]")));
        };
        let entry = self.entry(setup);
        let mut slot = entry.slot.lock().await;
        slot.sessions.insert(session.to_owned());
        slot.last_used = Some(Instant::now());
        if let Some(reason) = &slot.failed {
            return Err(Error::Failed(reason.clone()));
        }
        if let Some(server) = &slot.server {
            match server.state() {
                State::Failed(reason) => {
                    slot.stderr = server.stderr();
                    slot.server = None;
                    slot.last_error = Some(reason.clone());
                    if crashed(&mut slot, Instant::now()) {
                        slot.failed = Some(reason.clone());
                        return Err(Error::Failed(reason));
                    }
                }
                _ => return Ok(Arc::clone(server)),
            }
        }
        self.start_slot(&entry, &mut slot).await
    }

    async fn start_slot(&self, entry: &Entry, slot: &mut Slot) -> Result<Arc<Server>> {
        match (self.inner.starter)(entry.setup.clone()).await {
            Ok(server) => {
                let server = Arc::new(server);
                slot.server = Some(Arc::clone(&server));
                slot.last_error = None;
                slot.last_used = Some(Instant::now());
                Ok(server)
            }
            Err(err) => {
                slot.last_error = Some(err.to_string());
                if crashed(slot, Instant::now()) {
                    slot.failed = Some(err.to_string());
                }
                Err(err)
            }
        }
    }

    /// Starts, without waiting, the servers that `event` needs for a
    /// session of `workspace`: on [`McpStart::Session`] (a session starts
    /// or is resumed) those with `start = "session"`; on
    /// [`McpStart::FirstUse`] (a turn starts) all of them. A server that
    /// runs is only marked as used.
    pub fn prepare(&self, workspace: &Path, session: &str, event: McpStart) {
        let names: Vec<String> = lock(&self.inner.config)
            .mcp
            .servers
            .iter()
            .filter(|(_, s)| event == McpStart::FirstUse || s.start == McpStart::Session)
            .map(|(name, _)| name.clone())
            .collect();
        for name in names {
            let pool = self.clone();
            let workspace = workspace.to_owned();
            let session = session.to_owned();
            tokio::spawn(async move {
                if let Err(err) = pool.get(&name, &workspace, &session).await {
                    tracing::warn!(server = %name, "MCP server did not start: {err}");
                }
            });
        }
    }

    /// The server `name` for `workspace` if it runs and has not failed;
    /// never starts one.
    pub fn running(&self, name: &str, workspace: &Path) -> Option<Arc<Server>> {
        let entry = lock(&self.inner.entries)
            .get(&(name.to_owned(), workspace.to_owned()))
            .cloned()?;
        let slot = entry.slot.try_lock().ok()?;
        let server = slot.server.as_ref()?;
        match server.state() {
            State::Ready => Some(Arc::clone(server)),
            _ => None,
        }
    }

    /// The tools of the running servers of `workspace`, in the order of
    /// `[mcp]`, at most [`MAX_TOOLS_ALL`]: server name and tool.
    pub fn tools(&self, workspace: &Path) -> Vec<(String, Tool)> {
        let mut out = Vec::new();
        for name in self.names() {
            if let Some(server) = self.running(&name, workspace) {
                for tool in server.tools().offered {
                    if out.len() < MAX_TOOLS_ALL {
                        out.push((name.clone(), tool));
                    }
                }
            }
        }
        out
    }

    /// Stops the processes of server `name`, forgets their exits and
    /// starts them again. Returns the errors of those that did not start.
    pub async fn restart(&self, name: &str) -> Result<Vec<Error>> {
        let entries = self.entries_of(name)?;
        if entries.is_empty() {
            return Err(Error::Unknown(format!(
                "{name} has not run; it starts with a session that uses it"
            )));
        }
        let mut errors = Vec::new();
        for entry in entries {
            let mut slot = entry.slot.lock().await;
            stop_slot(&mut slot).await;
            slot.crashes.clear();
            slot.failed = None;
            slot.last_used = Some(Instant::now());
            if let Err(err) = self.start_slot(&entry, &mut slot).await {
                errors.push(err);
            }
        }
        Ok(errors)
    }

    /// Stops the processes of server `name`. They start again when a
    /// session needs them.
    pub async fn stop(&self, name: &str) -> Result<()> {
        for entry in self.entries_of(name)? {
            let mut slot = entry.slot.lock().await;
            stop_slot(&mut slot).await;
            slot.last_error = None;
        }
        Ok(())
    }

    fn entries_of(&self, name: &str) -> Result<Vec<Arc<Entry>>> {
        if !lock(&self.inner.config).mcp.servers.contains_key(name) {
            return Err(Error::Unknown(format!("no MCP server {name} in [mcp]")));
        }
        Ok(lock(&self.inner.entries)
            .iter()
            .filter(|((n, _), _)| n == name)
            .map(|(_, e)| Arc::clone(e))
            .collect())
    }

    /// Stops all servers and forgets them: when the sprcode server exits.
    pub async fn stop_all(&self) {
        let entries: Vec<Arc<Entry>> = lock(&self.inner.entries)
            .drain(..)
            .map(|(_, e)| e)
            .collect();
        for entry in entries {
            stop_slot(&mut *entry.slot.lock().await).await;
        }
    }

    /// Stops the servers not used for the idle time. Returns their keys.
    pub async fn reap(&self) -> Vec<Key> {
        self.reap_at(Instant::now()).await
    }

    pub(crate) async fn reap_at(&self, now: Instant) -> Vec<Key> {
        let entries: Vec<(Key, Arc<Entry>)> = lock(&self.inner.entries)
            .iter()
            .map(|(k, e)| (k.clone(), Arc::clone(e)))
            .collect();
        let mut stopped = Vec::new();
        for (key, entry) in entries {
            // A busy slot is in use.
            let Ok(mut slot) = entry.slot.try_lock() else {
                continue;
            };
            let idle = slot
                .last_used
                .is_none_or(|t| now.saturating_duration_since(t) >= self.inner.idle);
            if slot.server.is_some() && idle {
                stop_slot(&mut slot).await;
                stopped.push(key);
            }
        }
        stopped
    }

    /// Runs [`Pool::reap`] every minute (or every tenth of the idle time,
    /// when shorter) until the handle is aborted.
    pub fn spawn_reaper(&self) -> AbortHandle {
        let pool = self.clone();
        let every =
            (self.inner.idle / 10).clamp(Duration::from_millis(10), Duration::from_secs(60));
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(every);
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                tick.tick().await;
                pool.reap().await;
            }
        })
        .abort_handle()
    }

    /// A session ended: it no longer counts as a user of any server.
    pub fn forget_session(&self, session: &str) {
        for entry in lock(&self.inner.entries).values() {
            if let Ok(mut slot) = entry.slot.try_lock() {
                slot.sessions.remove(session);
            }
        }
    }

    /// The servers of `[mcp]` in file order, each with its processes in
    /// the order they were first asked for, or one row without a
    /// workspace when it has none. Tools past [`MAX_TOOLS_ALL`] of a
    /// workspace are left out.
    pub fn status(&self) -> Vec<ProcessStatus> {
        let entries: Vec<(Key, Arc<Entry>)> = lock(&self.inner.entries)
            .iter()
            .map(|(k, e)| (k.clone(), Arc::clone(e)))
            .collect();
        let mut offered: HashMap<PathBuf, usize> = HashMap::new();
        let mut out = Vec::new();
        for name in self.names() {
            let mut any = false;
            for ((n, workspace), entry) in &entries {
                if *n != name {
                    continue;
                }
                any = true;
                let mut row = slot_status(&name, workspace, entry);
                let count = offered.entry(workspace.clone()).or_default();
                let room = MAX_TOOLS_ALL.saturating_sub(*count);
                if row.tools.len() > room {
                    for tool in row.tools.split_off(room) {
                        row.left_out.push(LeftOut {
                            name: tool,
                            reason: format!("more than {MAX_TOOLS_ALL} tools over all servers"),
                        });
                    }
                }
                *count += row.tools.len();
                out.push(row);
            }
            if !any {
                out.push(ProcessStatus {
                    name,
                    workspace: None,
                    state: PoolState::Stopped,
                    sessions: Vec::new(),
                    tools: Vec::new(),
                    left_out: Vec::new(),
                    stderr: Vec::new(),
                });
            }
        }
        out
    }

    fn entry(&self, setup: Setup) -> Arc<Entry> {
        let key = (setup.name.clone(), setup.workspace.clone());
        let mut entries = lock(&self.inner.entries);
        Arc::clone(entries.entry(key).or_insert_with(|| {
            Arc::new(Entry {
                setup,
                slot: tokio::sync::Mutex::new(Slot::default()),
            })
        }))
    }
}

fn slot_status(name: &str, workspace: &Path, entry: &Entry) -> ProcessStatus {
    let mut row = ProcessStatus {
        name: name.to_owned(),
        workspace: Some(workspace.to_owned()),
        state: PoolState::Starting,
        sessions: Vec::new(),
        tools: Vec::new(),
        left_out: Vec::new(),
        stderr: Vec::new(),
    };
    let Ok(slot) = entry.slot.try_lock() else {
        return row;
    };
    row.sessions = slot.sessions.iter().cloned().collect();
    row.stderr = slot.stderr.clone();
    row.state = match (&slot.failed, &slot.server) {
        (Some(reason), _) => PoolState::Failed(reason.clone()),
        (None, Some(server)) => {
            row.stderr = server.stderr();
            match server.state() {
                State::Starting => PoolState::Starting,
                State::Ready => {
                    let tools = server.tools();
                    row.tools = tools.offered.into_iter().map(|t| t.name).collect();
                    row.left_out = tools.left_out;
                    PoolState::Ready
                }
                State::Failed(reason) => PoolState::Failed(reason),
            }
        }
        (None, None) => match &slot.last_error {
            Some(reason) => PoolState::Failed(reason.clone()),
            None => PoolState::Stopped,
        },
    };
    row
}

/// Counts an exit at `now`; whether it is the second within the window.
fn crashed(slot: &mut Slot, now: Instant) -> bool {
    while slot
        .crashes
        .front()
        .is_some_and(|t| now.saturating_duration_since(*t) > CRASH_WINDOW)
    {
        slot.crashes.pop_front();
    }
    slot.crashes.push_back(now);
    slot.crashes.len() >= 2
}

async fn stop_slot(slot: &mut Slot) {
    if let Some(server) = slot.server.take() {
        slot.stderr = server.stderr();
        server.stop().await;
    }
}
