//! Requests of one connection: sessions are created, resumed from disk
//! when a request names a saved one, killed, renamed, exported, imported.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::clock::{now_ms, now_secs, today};
use crate::config::{self, Config, LoadOptions};
use crate::events::{SessionEvent, State};
use crate::permissions::{SessionRules, Workspace, resolve_path};
use crate::protocol::{
    AgentsInfo, BackgroundInfo, DirInfo, ErrorCode, ErrorReply, LimitsInfo, ModelInfo, ModelStatus,
    Notice, Outcome, Payload, Range, Request, SessionInfo, SessionStatus, SkillsInfo, Stats,
    Status, Upload,
};
use crate::scratch::Scratch;
use crate::session::global::{self, Part, Summary};
use crate::session::snapshot::Snapshots;
use crate::session::store::{self, Meta, Store};
use crate::session::undo::{self, Pending};
use crate::session::worktree::Worktree;
use crate::session::{self, GitSettings, GitSource, SessionHandle, Spec};
use crate::skills::{self, Active, Found as FoundSkills};
use crate::tools::Env;
use crate::tools::lsp::LspEnv;
use crate::tools::record::Recording;
use crate::turn::{Runner, Setup, UserInput, system_prompt};

use super::{Conn, Counted, Entry, Shared, Slot, broadcast, busy, check_name, error_lines, lock};

type Reply = std::result::Result<Payload, ErrorReply>;

/// A session found by name.
enum Found {
    Running(SessionHandle),
    Saved,
}

/// At most 8 labels, each of `[a-z0-9._-]` and 1 to 32 characters
/// (RFC 0055).
fn check_labels(labels: &[String]) -> std::result::Result<(), ErrorReply> {
    if labels.len() > 8 {
        return Err(ErrorReply::usage("at most 8 labels"));
    }
    for label in labels {
        let ok = (1..=32).contains(&label.len())
            && label
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b));
        if !ok {
            return Err(ErrorReply::usage(format!(
                "invalid label `{label}`: 1 to 32 characters of a-z, 0-9, `.`, `_` and `-`"
            )));
        }
    }
    Ok(())
}

/// A `client_id` is 1 to 64 printable ASCII characters (RFC 0055).
fn check_client_id(id: &str) -> std::result::Result<(), ErrorReply> {
    let ok = (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_graphic() || b == b' ');
    if ok {
        Ok(())
    } else {
        Err(ErrorReply::usage(
            "invalid client_id: 1 to 64 printable ASCII characters",
        ))
    }
}

fn no_session(name: &str) -> ErrorReply {
    ErrorReply::new(
        ErrorCode::UnknownSession,
        format!("no session named {name}"),
    )
}

/// What a session needs from the configuration: its agent and where it
/// works.
struct Built {
    agent: Runner,
    place: String,
    path: PathBuf,
    /// `provider/model`.
    model: String,
    /// What the agent records for undo (RFC 0045); `None` when the session
    /// is not saved.
    snapshots: Option<Arc<Snapshots>>,
}

impl Shared {
    /// The MCP servers, with the names of the sessions that use them.
    fn mcp_status(&self, errors: Vec<String>) -> Payload {
        use crate::mcp::pool::PoolState;
        let sessions = lock(&self.sessions);
        let servers = self
            .mcp
            .status()
            .into_iter()
            .map(|s| {
                let (state, reason) = match s.state {
                    PoolState::Stopped => ("stopped", None),
                    PoolState::Starting => ("starting", None),
                    PoolState::Ready => ("ready", None),
                    PoolState::Failed(why) => ("failed", Some(crate::mcp::one_line(&why))),
                };
                let names = s
                    .sessions
                    .iter()
                    .filter_map(|id| id.parse::<u64>().ok())
                    .filter_map(|id| sessions.get(id).map(|e| e.name.clone()))
                    .collect();
                crate::protocol::McpServerInfo {
                    name: s.name,
                    workspace: s.workspace,
                    state: state.to_owned(),
                    reason,
                    sessions: names,
                    tools: s.tools,
                    left_out: s
                        .left_out
                        .into_iter()
                        .map(|l| crate::protocol::McpLeftOut {
                            name: l.name,
                            reason: l.reason,
                        })
                        .collect(),
                    stderr: s.stderr,
                }
            })
            .collect();
        Payload::Mcp { servers, errors }
    }

    /// The language servers, with the names of the sessions that use them.
    fn lsp_status(&self) -> Payload {
        use crate::lsp::pool::PoolState;
        use crate::lsp::server::State;
        let sessions = lock(&self.sessions);
        let servers = self
            .lsp
            .status()
            .into_iter()
            .map(|s| {
                let (state, percent, reason) = match s.state {
                    PoolState::Starting | PoolState::Running(State::Starting) => {
                        ("starting", None, None)
                    }
                    PoolState::Running(State::Indexing { percent }) => ("indexing", percent, None),
                    PoolState::Running(State::Ready) => ("ready", None, None),
                    PoolState::Running(State::Failed(why)) | PoolState::Failed(why) => {
                        ("failed", None, Some(why))
                    }
                    PoolState::Stopped => ("stopped", None, None),
                };
                let names = s
                    .sessions
                    .iter()
                    .filter_map(|id| id.parse::<u64>().ok())
                    .filter_map(|id| sessions.get(id).map(|e| e.name.clone()))
                    .collect();
                crate::protocol::LspServerInfo {
                    name: s.name,
                    root: s.root,
                    state: state.to_owned(),
                    percent,
                    reason,
                    sessions: names,
                    stderr: s.stderr,
                }
            })
            .collect();
        Payload::Lsp { servers }
    }

    /// The configuration for a workspace: the kept user file and the
    /// workspace's project file.
    fn config(&self, workspace: &Path) -> std::result::Result<Config, ErrorReply> {
        super::refresh(self);
        let (path, text) = {
            let user = lock(&self.config);
            (user.path.clone(), user.text.clone())
        };
        let options = LoadOptions {
            workspace: workspace.to_path_buf(),
            ..self.load.clone()
        };
        config::load_with_user_text(&path, &text, &options)
            .map_err(|e| ErrorReply::new(ErrorCode::Config, error_lines(&e).join("\n")))
    }

    /// The skills found for `workspace` with the current configuration.
    fn skills(&self, workspace: &Path) -> std::result::Result<FoundSkills, ErrorReply> {
        let config = self.config(workspace)?;
        Ok(skills::find_for(&config, workspace, &self.load.env))
    }

    /// The active skills of a session, running or saved; a saved one is
    /// not resumed.
    async fn active_skills(&self, name: &str) -> std::result::Result<Vec<Active>, ErrorReply> {
        match self.find(name)? {
            (_, Found::Running(handle)) => handle.skills().await.map_err(session::error),
            (id, Found::Saved) => {
                let store = lock(&self.sessions).get(id).and_then(|e| e.store.clone());
                let Some(store) = store else {
                    return Ok(Vec::new());
                };
                let log: Vec<SessionEvent> = store
                    .stamped()
                    .map_err(ErrorReply::failed)?
                    .into_iter()
                    .map(|s| s.event)
                    .collect();
                Ok(crate::events::active_skills(&log))
            }
        }
    }

    /// The agents found for `workspace` with the current configuration.
    fn agents(&self, workspace: &Path) -> std::result::Result<crate::agents::Found, ErrorReply> {
        let config = self.config(workspace)?;
        Ok(crate::agents::find_for(&config, workspace, &self.load.env))
    }

    /// The agent of a session, running or saved; `None` is `build`. A
    /// saved one is not resumed.
    async fn current_agent(
        &self,
        name: &str,
    ) -> std::result::Result<Option<crate::agents::Chosen>, ErrorReply> {
        match self.find(name)? {
            (_, Found::Running(handle)) => handle.agent().await.map_err(session::error),
            (id, Found::Saved) => {
                let store = lock(&self.sessions).get(id).and_then(|e| e.store.clone());
                let Some(store) = store else {
                    return Ok(None);
                };
                let log: Vec<SessionEvent> = store
                    .stamped()
                    .map_err(ErrorReply::failed)?
                    .into_iter()
                    .map(|s| s.event)
                    .collect();
                Ok(crate::events::current_agent(&log))
            }
        }
    }

    /// Sets agent `name` of `workspace` for a running session, read from
    /// its file now.
    async fn set_agent(&self, handle: &SessionHandle, workspace: &Path, name: &str) -> Reply {
        let config = self.config(workspace)?;
        let found = crate::agents::find_for(&config, workspace, &self.load.env);
        self.apply_agent(handle, &config, &found, name, Vec::new(), false)
            .await
    }

    /// Sets agent `name` of `found` for a running session: its model when
    /// it names one, unless `keep_model` (a model the user gave wins), and
    /// `notices` in the log after the change.
    async fn apply_agent(
        &self,
        handle: &SessionHandle,
        config: &Config,
        found: &crate::agents::Found,
        name: &str,
        mut notices: Vec<String>,
        keep_model: bool,
    ) -> Reply {
        let agent = found
            .get(name)
            .ok_or_else(|| ErrorReply::usage(found.unknown(name)))?;
        let chosen = agent.chosen();
        let model = match agent.model.as_ref().filter(|_| !keep_model) {
            Some(model_ref) => {
                let Some((provider_config, model_config)) = config.model(model_ref) else {
                    return Err(ErrorReply::usage(format!("unknown model `{model_ref}`")));
                };
                let provider = (self.providers)(provider_config).map_err(|e| {
                    ErrorReply::failed(format!("provider {}: {e}", provider_config.name))
                })?;
                Some((model_ref.to_string(), provider, model_config.clone()))
            }
            None => None,
        };
        let widening = chosen.widening();
        if !widening.is_empty() {
            notices.push(format!(
                "agent {name} widens permissions: {}",
                widening.join(", ")
            ));
        }
        let home = self.load.env.home.as_deref();
        let (applied, problems) = crate::agents::Applied::new(chosen.clone(), home);
        notices.extend(problems);
        handle
            .set_agent(applied, model, notices)
            .await
            .map_err(session::error)?;
        Ok(Payload::Agents(Box::new(AgentsInfo::new(
            found,
            Some(Some(&chosen)),
            home,
        ))))
    }

    /// Sets the active skills of a running session to `names`.
    async fn set_skills(
        &self,
        handle: &SessionHandle,
        workspace: &Path,
        names: Vec<String>,
    ) -> Reply {
        let found = self.skills(workspace)?;
        let candidates: Vec<Active> = names.iter().filter_map(|n| found.activate(n)).collect();
        let found_names = found.names().into_iter().map(str::to_owned).collect();
        let active = handle
            .set_skills(names, candidates, found_names)
            .await
            .map_err(ErrorReply::usage)?;
        Ok(Payload::Skills(Box::new(SkillsInfo::new(
            &found,
            &active,
            self.load.env.home.as_deref(),
        ))))
    }

    /// An agent for `workspace` with model `model` (`provider/model` or
    /// the short form; `None` for `default_model`).
    /// `id` is the session's: it names the session among the users of a
    /// language server.
    /// `store`: where the session is saved, which names its scratch
    /// directory.
    fn build(
        &self,
        id: u64,
        store: Option<&Store>,
        workspace: &Path,
        model: Option<&str>,
    ) -> std::result::Result<Built, ErrorReply> {
        let config = self.config(workspace)?;
        let model_ref = match model {
            Some(text) => config.resolve_model(text).map_err(ErrorReply::usage)?,
            None => config.default_model.clone(),
        };
        let Some((provider_config, model_config)) = config.model(&model_ref) else {
            return Err(ErrorReply::usage(format!("unknown model `{model_ref}`")));
        };
        let provider = (self.providers)(provider_config)
            .map_err(|e| ErrorReply::failed(format!("provider {}: {e}", provider_config.name)))?;
        let (permissions, mut ws) = self.place(&config, id, store, workspace)?;
        let saved = Arc::new(crate::permissions::SavedRules::for_session(
            &config.user_file,
            &permissions,
            &ws,
        ));
        let snapshots = store.map(|store| {
            let scratch = ws.scratch().map(|s| resolve_path(&s.path()));
            let snapshots = Snapshots::new(store.dir(), scratch);
            Arc::new(self.with_commands(snapshots, &config, store, &ws))
        });
        // No provider keys for commands; maybe the sandbox (RFC 0035).
        ws = ws.with_children(crate::child::Children::from_config(
            &config,
            self.load.env.home.as_deref(),
            self.sessions_dir.parent(),
            &self.runtime,
        ));
        let place = ws.tilde(ws.root());
        let path = ws.root().to_path_buf();
        // MCP servers with `start = "session"` (RFC 0057).
        self.mcp
            .prepare(&path, &id.to_string(), crate::config::McpStart::Session);
        let mut agent = Runner::new(Setup {
            provider,
            model: model_config.clone(),
            model_name: model_ref.to_string(),
            limits: config.limits,
            history: config.history,
            system: system_prompt(&ws, &today()),
            instructions: crate::context::instructions::places(&config, &ws),
            can_ask: true,
            secrets: crate::secrets::Redactor::from_config(
                &config.secrets,
                config.providers.values(),
                self.load.env.vars(),
            )
            .map(Arc::new),
            env: Env {
                jobs: Arc::default(),
                images: crate::tools::generate_image::ImageEnv::from_config(
                    &config,
                    &self.load.env,
                ),
                record: match &snapshots {
                    Some(snapshots) => Recording::new(snapshots.clone()),
                    None => Recording::default(),
                },
                permissions: Arc::new(permissions),
                session: Arc::new(SessionRules::default()),
                workspace: Arc::new(ws),
                saved,
                saved_rules: Arc::default(),
                tools_off: Arc::new(config.tools_off.clone()),
                lsp: Some(Arc::new(LspEnv::new(
                    self.lsp.clone(),
                    &config.lsp,
                    self.load.env.var_os("PATH"),
                    id.to_string(),
                    true,
                    false,
                ))),
            },
        });
        agent.share_question_ids(self.questions.clone());
        Ok(Built {
            agent,
            place,
            path,
            model: model_ref.to_string(),
            snapshots,
        })
    }

    /// The `GIT_*` variables of the server, which its own repositories
    /// must not see.
    pub(super) fn git_variables(&self) -> Vec<String> {
        crate::git::own_variables(self.load.env.vars().map(|(name, _)| name))
    }

    /// `snapshots` with the repository that keeps what commands change
    /// (RFC 0066), in the state directory.
    fn with_commands(
        &self,
        snapshots: Snapshots,
        config: &Config,
        store: &Store,
        workspace: &Workspace,
    ) -> Snapshots {
        let (Some(state), Some(session)) = (
            self.sessions_dir.parent(),
            store.dir().file_name().and_then(|n| n.to_str()),
        ) else {
            return snapshots;
        };
        let mut remove_env = crate::child::removed_env(config);
        remove_env.extend(self.git_variables());
        let tree = Worktree::new(state, workspace.root(), session, remove_env);
        snapshots.with_commands(tree, config.undo_commands)
    }

    /// The permissions and the workspace of a session: what its tools are
    /// checked with, and what undo is.
    fn place(
        &self,
        config: &Config,
        id: u64,
        store: Option<&Store>,
        workspace: &Path,
    ) -> std::result::Result<(config::Permissions, Workspace), ErrorReply> {
        let mut permissions = config.permissions.clone();
        if let Some(state) = self.sessions_dir.parent() {
            permissions.deny_state(state);
        }
        if let Some(file) = crate::permissions::saved::file_for(&config.user_file) {
            permissions.deny_saved_file(&file);
        }
        let mut ws = Workspace::new(
            workspace,
            &config.permissions.extra_dirs,
            self.load.env.home.clone(),
        )
        .map_err(|e| ErrorReply::failed(format!("{}: {e}", workspace.display())))?;
        if config.scratch {
            ws = ws.with_scratch(self.scratch(id, store));
        }
        Ok((permissions, ws))
    }

    /// Goes on with an undo that a stopped server left (RFC 0045): the
    /// files and the history, before the session is loaded. `log` is the
    /// saved log. Returns it for the events that are still missing.
    fn unfinished_undo(
        &self,
        id: u64,
        store: &Store,
        workspace: &Path,
    ) -> std::result::Result<Option<(Pending, Arc<Snapshots>)>, ErrorReply> {
        let mut pending = match Pending::read(store.dir()) {
            Ok(Some(pending)) => pending,
            Ok(None) => return Ok(None),
            Err(e) => {
                tracing::error!("an unfinished undo cannot be read and is left out: {e}");
                undo::discard(store.dir()).map_err(ErrorReply::failed)?;
                return Ok(None);
            }
        };
        let config = self.config(workspace)?;
        let (permissions, ws) = self.place(&config, id, Some(store), workspace)?;
        let snapshots = Snapshots::new(store.dir(), None);
        let snapshots = Arc::new(self.with_commands(snapshots, &config, store, &ws));
        let logged = store.stamped().map_err(ErrorReply::failed)?.iter().any(
            |s| matches!(&s.event, SessionEvent::Undone { first, .. } if *first == pending.first),
        );
        // With the event in the log, the files and the history are done,
        // and new turns may have come.
        if logged {
            if let Err(e) = pending.finish(store.dir(), &snapshots) {
                tracing::warn!("removing an undo that is done: {e}");
            }
            return Ok(None);
        }
        let session = SessionRules::default();
        let checker = crate::permissions::Checker {
            permissions: &permissions,
            session: &session,
            workspace: &ws,
            saved: &[],
        };
        pending.put_back(store.dir(), &snapshots, &checker);
        store
            .cut_history(pending.records)
            .map_err(ErrorReply::failed)?;
        Ok(Some((pending, snapshots)))
    }

    /// The scratch directory of session `id`, named after its saved
    /// directory, or after the server and the id when it is not saved.
    fn scratch(&self, id: u64, store: Option<&Store>) -> Scratch {
        let memory = format!("mem-{}-{id}", std::process::id());
        let key = match store {
            Some(store) => Scratch::key_of(store.dir(), &memory),
            None => memory,
        };
        Scratch::new(&self.runtime, &key)
    }

    /// Where a session in `workspace` reads its git state (RFC 0050): the
    /// setting and the provider keys come from the configuration of the
    /// workspace as it is when they are read.
    fn git_source(self: &Arc<Self>, workspace: &Path) -> GitSource {
        let weak = Arc::downgrade(self);
        let dir = workspace.to_path_buf();
        let settings: crate::session::git::SettingsFn = Arc::new(move || {
            let shared = weak.upgrade()?;
            let config = shared.config(&dir).ok()?;
            Some(GitSettings {
                enabled: config.tui.git,
                remove_env: crate::child::removed_env(&config),
            })
        });
        GitSource {
            dir: workspace.to_path_buf(),
            program: self.git.clone(),
            settings,
        }
    }

    /// Starts the session task. When it ends by itself (a failure), the
    /// session becomes saved again if its files are there.
    fn spawn(self: &Arc<Self>, mut spec: Spec) -> SessionHandle {
        spec.git = Some(self.git_source(&spec.meta.workspace));
        let weak = Arc::downgrade(self);
        session::spawn(spec, move |id| {
            let Some(shared) = weak.upgrade() else {
                return;
            };
            let mut sessions = lock(&shared.sessions);
            let Some(entry) = sessions.get_mut(id) else {
                return;
            };
            match entry.store.as_ref().map(Store::read_meta) {
                Some(Ok(meta)) => entry.slot = Slot::Saved(Box::new(meta)),
                _ => {
                    sessions.remove(id);
                }
            }
        })
    }

    fn find(&self, name: &str) -> std::result::Result<(u64, Found), ErrorReply> {
        let sessions = lock(&self.sessions);
        let (id, entry) = sessions.by_name(name).ok_or_else(|| no_session(name))?;
        let found = match &entry.slot {
            Slot::Running(handle) => Found::Running(handle.clone()),
            Slot::Saved(_) => Found::Saved,
        };
        Ok((id, found))
    }

    /// The running session `name`, resumed from disk if it is saved;
    /// `model` replaces its model.
    async fn running(
        self: &Arc<Self>,
        name: &str,
        model: Option<&str>,
    ) -> std::result::Result<SessionHandle, ErrorReply> {
        let (id, store, meta) = {
            let sessions = lock(&self.sessions);
            let (id, entry) = sessions.by_name(name).ok_or_else(|| no_session(name))?;
            match (&entry.slot, &entry.store) {
                (Slot::Running(handle), _) => return Ok(handle.clone()),
                (Slot::Saved(meta), Some(store)) => (id, store.clone(), (**meta).clone()),
                (Slot::Saved(_), None) => return Err(no_session(name)),
            }
        };
        let handle = self.resume(id, store, &meta, model)?;
        let placed = {
            let mut sessions = lock(&self.sessions);
            match sessions.get_mut(id) {
                Some(entry) if matches!(entry.slot, Slot::Saved(_)) => {
                    entry.slot = Slot::Running(handle.clone());
                    return Ok(handle);
                }
                Some(entry) => entry.handle().cloned(),
                None => None,
            }
        };
        // Resumed by another request meanwhile, or removed: this copy goes.
        handle.kill("resumed twice", true).await;
        placed.ok_or_else(|| no_session(name))
    }

    /// Loads a saved session and starts it.
    fn resume(
        self: &Arc<Self>,
        id: u64,
        store: Store,
        meta: &Meta,
        model: Option<&str>,
    ) -> std::result::Result<SessionHandle, ErrorReply> {
        let failed = |why: String| {
            ErrorReply::failed(format!(
                "cannot resume {}: {why}; it stays saved",
                meta.name
            ))
        };
        if !meta.workspace.is_dir() {
            return Err(failed(format!(
                "its workspace {} is not a directory",
                meta.workspace.display()
            )));
        }
        let unfinished = self.unfinished_undo(id, &store, &meta.workspace)?;
        let loaded = store.load().map_err(failed)?;
        let built = match self.build(
            id,
            Some(&store),
            &meta.workspace,
            Some(model.unwrap_or(&meta.model)),
        ) {
            Ok(built) => built,
            Err(e) if model.is_none() => {
                return Err(ErrorReply::usage(format!(
                    "cannot resume {}: {}; choose another model: sprcode chat {} --model PROVIDER/MODEL",
                    meta.name, e.message, meta.name
                )));
            }
            Err(e) => return Err(e),
        };
        let mut agent = built.agent;
        let problems = agent.restore(
            loaded.history,
            loaded.meta.turns,
            self.load.env.home.as_deref(),
        );
        let mut events = loaded.events;
        let mut seqs = loaded.seqs;
        let mut next_seq = loaded.next_seq;
        let mut stats = loaded.stats;
        let tasks = crate::events::last_tasks(&events);
        let mut log = |event: SessionEvent, stats: &mut Stats| {
            if let Err(e) = store.append_event(&event, next_seq) {
                tracing::warn!("saving an event of the resume: {e}");
            }
            stats.count(&event, Some(now_ms()));
            events.push(event);
            seqs.push(Some(next_seq));
            next_seq += 1;
        };
        for text in problems {
            log(SessionEvent::Notice { text }, &mut stats);
        }
        if let Some((pending, snapshots)) = unfinished {
            log(pending.event(), &mut stats);
            if tasks != pending.tasks {
                let items = pending.tasks.clone();
                log(SessionEvent::TodoChanged { items }, &mut stats);
            }
            if let Some(text) = pending.failures() {
                log(SessionEvent::Notice { text }, &mut stats);
            }
            if let Err(e) = pending.finish(store.dir(), &snapshots) {
                tracing::warn!("removing an undo that is done: {e}");
            }
        }
        let mut meta = loaded.meta;
        if built.model != meta.model {
            let changed = SessionEvent::ModelChanged {
                from: std::mem::take(&mut meta.model),
                model: built.model.clone(),
            };
            log(changed, &mut stats);
        }
        meta.model = built.model;
        meta.place = built.place;
        if let Err(e) = store.write_meta(&meta) {
            tracing::warn!("saving {}: {e}", meta.name);
        }
        tracing::info!(session = %meta.name, model = %meta.model, "session resumed");
        Ok(self.spawn(Spec {
            id,
            meta,
            store: Some(store),
            snapshots: built.snapshots,
            agent,
            log: events,
            seqs,
            next_seq,
            stats,
            git: None,
            watchers: self.watchers.clone(),
        }))
    }

    /// The models of the current configuration, as the requests will use
    /// them; the default is the one of `workspace` when it is given.
    fn models(&self, workspace: Option<&Path>) -> Reply {
        // Models come only from the user file; without a workspace any will
        // do, and the default is the user file's or `SPRCODE_MODEL`.
        let temp = self.load.env.temp_dir.clone();
        let config = self.config(workspace.unwrap_or(&temp))?;
        let mut models = Vec::new();
        for provider in config.providers.values() {
            // Image models are no session's model (RFC 0047).
            for model in provider
                .models
                .values()
                .filter(|m| m.kind == config::ModelKind::Chat)
            {
                models.push(model_info(&config, provider, model, &self.load.env));
            }
        }
        let path = lock(&self.config).path.clone();
        Ok(Payload::Models {
            models,
            config: path,
            default_from: config.default_from.into(),
        })
    }

    /// The status of the server, as `status` returns it.
    async fn server_status(&self) -> Status {
        let (sessions, running) = {
            let all = lock(&self.sessions);
            (all.len(), all.handles().len())
        };
        Status {
            pid: std::process::id(),
            sessions,
            running,
            busy: busy(self).await,
            clients: lock(&self.clients).len(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
        }
    }

    /// The full status of a session; a saved one is counted from its log
    /// and stays saved.
    /// The background commands of a running session (RFC 0056). A saved
    /// session has none: they ended with it.
    async fn background(&self, name: &str, id: Option<&str>, full: bool) -> Reply {
        let mut commands = Vec::new();
        let mut details = None;
        if let (_, Found::Running(handle)) = self.find(name)? {
            let found = handle.jobs().await.ok_or_else(session::gone)?;
            commands = found.jobs.infos();
            if let Some(raw) = id.and_then(|id| found.jobs.details(id, full)) {
                // Up to 1 MiB to clean and search for secrets.
                let read =
                    tokio::task::spawn_blocking(move || raw.finish(found.secrets.as_deref()))
                        .await
                        .map_err(|e| ErrorReply::failed(format!("cannot read the output: {e}")))?;
                details = Some(read);
            }
        }
        Ok(Payload::Background(Box::new(BackgroundInfo {
            commands,
            details,
            now: now_ms(),
        })))
    }

    /// The project instructions a running session sent (RFC 0038); a
    /// saved session has sent none since it was loaded.
    async fn instructions(&self, name: &str) -> Reply {
        let (text, files) = match self.find(name)? {
            (_, Found::Running(handle)) => {
                let report = handle.report().await.ok_or_else(session::gone)?;
                (report.instructions_text, report.instructions.files)
            }
            (_, Found::Saved) => (None, Vec::new()),
        };
        Ok(Payload::Instructions { text, files })
    }

    /// The rules in effect for a session (RFC 0064); a saved one is
    /// resumed.
    async fn permissions(self: &Arc<Self>, name: &str) -> Reply {
        let handle = self.running(name, None).await?;
        let env = handle.rules().await.ok_or_else(session::gone)?;
        let info = tokio::task::spawn_blocking(move || crate::permissions::listing::info(&env))
            .await
            .map_err(|e| ErrorReply::failed(format!("cannot list the rules: {e}")))?;
        Ok(Payload::Permissions(Box::new(info)))
    }

    /// Removes a saved rule of a session's workspace, or the one for every
    /// workspace (RFC 0064); answered with the rules then in effect.
    async fn remove_saved_rule(
        self: &Arc<Self>,
        name: &str,
        rule: String,
        scope: crate::permissions::Scope,
    ) -> Reply {
        let handle = self.running(name, None).await?;
        let env = handle.rules().await.ok_or_else(session::gone)?;
        let info = tokio::task::spawn_blocking(move || {
            let Some(file) = env.saved.file() else {
                return Err(ErrorReply::usage(
                    "saved rules are off here (permissions.saved = false)",
                ));
            };
            let workspace = match scope {
                crate::permissions::Scope::Workspace => Some(env.saved.workspace()),
                crate::permissions::Scope::Everywhere => None,
            };
            let removed = crate::permissions::saved::remove(file, &rule, workspace)
                .map_err(ErrorReply::failed)?;
            if removed == 0 {
                return Err(ErrorReply::usage(format!(
                    "no saved rule `{rule}` for {}",
                    scope.label()
                )));
            }
            Ok(crate::permissions::listing::info(&env))
        })
        .await
        .map_err(|e| ErrorReply::failed(format!("cannot remove the rule: {e}")))??;
        Ok(Payload::Permissions(Box::new(info)))
    }

    async fn session_status(&self, name: &str) -> Reply {
        let (id, found) = self.find(name)?;
        let (store, saved) = {
            let sessions = lock(&self.sessions);
            let entry = sessions.get(id).ok_or_else(|| no_session(name))?;
            let saved = match &entry.slot {
                Slot::Saved(meta) => Some((**meta).clone()),
                Slot::Running(_) => None,
            };
            (entry.store.clone(), saved)
        };
        let mut background = Vec::new();
        let mut git_status = None;
        let mut instructions = crate::protocol::InstructionsStatus::default();
        let (session, stats, clients, active) = match (found, saved) {
            (Found::Running(handle), _) => {
                let report = handle.report().await.ok_or_else(session::gone)?;
                background = report.background;
                git_status = report.git;
                instructions = report.instructions;
                (report.info, report.stats, report.clients, report.skills)
            }
            (Found::Saved, Some(meta)) => {
                let stats = match &store {
                    Some(store) => store.stats().map_err(ErrorReply::failed)?,
                    None => Stats::default(),
                };
                let mut info = meta.info(id, State::Saved, meta.queued.len(), None);
                info.usage = stats.tokens;
                if let Some(store) = &store {
                    let log: Vec<SessionEvent> = store
                        .stamped()
                        .unwrap_or_default()
                        .into_iter()
                        .map(|s| s.event)
                        .collect();
                    instructions.files = crate::events::last_instructions(&log);
                }
                let active = self.active_skills(name).await.unwrap_or_default();
                (info, stats, Vec::new(), active)
            }
            (Found::Saved, None) => return Err(no_session(name)),
        };
        // What the configuration says now for this workspace; a workspace
        // that is gone still has a status.
        let config = self.config(&session.path).ok();
        let model = config.as_ref().and_then(|config| {
            let model_ref = config.resolve_model(&session.model).ok()?;
            let (provider, model) = config.model(&model_ref)?;
            Some(ModelStatus {
                info: model_info(config, provider, model, &self.load.env),
                api: provider.api.name().to_owned(),
                base_url: provider.base_url.clone(),
                temperature: model.temperature,
                max_output_tokens: model.max_output_tokens,
                max_retries: provider.max_retries,
            })
        });
        let home = self.load.env.home.as_deref();
        let extra_dirs = config
            .as_ref()
            .map(|config| {
                config
                    .permissions
                    .extra_dirs
                    .iter()
                    .map(|dir| DirInfo {
                        path: tilde(&dir.path, home),
                        read_only: dir.access == crate::config::Access::Read,
                        exists: dir.path.is_dir(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let skills = match &config {
            Some(config) if !active.is_empty() => {
                let found = skills::find_for(config, &session.path, &self.load.env);
                SkillsInfo::new(&found, &active, None).active
            }
            _ => SkillsInfo::new(&FoundSkills::default(), &active, None).active,
        };
        let limits = config.as_ref().map(|config| LimitsInfo {
            max_requests: config.limits.max_requests,
            max_tool_calls: config.limits.max_tool_calls,
        });
        let scratch = Some(self.scratch(id, store.as_ref())).filter(Scratch::exists);
        // On or off as the configuration says now: it applies to the next
        // session loaded.
        instructions.on = config.as_ref().is_some_and(|c| c.instructions);
        Ok(Payload::SessionStatus {
            status: Box::new(SessionStatus {
                session,
                stats,
                clients,
                dir: store.as_ref().map(|s| tilde(s.dir(), home)),
                size: store.as_ref().map(Store::size),
                extra_dirs,
                scratch: scratch.as_ref().map(|s| s.path().display().to_string()),
                scratch_size: scratch.as_ref().map(Scratch::size),
                skills,
                instructions: Some(instructions),
                model,
                limits,
                background,
                git: git_status,
                now: now_ms(),
                server: self.server_status().await,
            }),
        })
    }

    /// The summary of a session's log, counted again only when the log
    /// changed.
    fn summary(&self, store: &Store) -> Result<Arc<Summary>, String> {
        let mark = store.log_mark();
        if let Some(counted) = lock(&self.summaries).get(store.dir())
            && counted.mark == mark
            && mark.is_some()
        {
            return Ok(counted.summary.clone());
        }
        let summary = Arc::new(Summary::of_store(store)?);
        lock(&self.summaries).insert(
            store.dir().to_path_buf(),
            Counted {
                mark,
                summary: summary.clone(),
            },
        );
        Ok(summary)
    }

    /// Statistics over the logs of all saved sessions.
    fn global_stats(&self, range: Range, offset: i64) -> Payload {
        let stores: Vec<(Store, bool)> = lock(&self.sessions)
            .iter()
            .filter_map(|(_, entry)| {
                let running = matches!(entry.slot, Slot::Running(_));
                entry.store.clone().map(|store| (store, running))
            })
            .collect();
        let mut summaries = Vec::new();
        let mut skipped = 0;
        for (store, running) in &stores {
            match self.summary(store) {
                Ok(summary) => summaries.push((summary, *running)),
                Err(e) => {
                    tracing::warn!("global statistics: {e}");
                    skipped += 1;
                }
            }
        }
        // Sessions that are gone keep no summary.
        lock(&self.summaries).retain(|dir, _| stores.iter().any(|(s, _)| s.dir() == dir));
        let configured: std::collections::HashSet<String> = self
            .config(&self.load.env.temp_dir.clone())
            .map(|config| {
                config
                    .providers
                    .values()
                    .flat_map(|p| p.models.values().map(|m| format!("{}/{}", p.name, m.name)))
                    .collect()
            })
            .unwrap_or_default();
        let parts: Vec<Part<'_>> = summaries
            .iter()
            .map(|(summary, running)| Part {
                summary,
                running: *running,
            })
            .collect();
        let stats = global::combine(
            &parts,
            &global::Request {
                range,
                offset,
                now: now_ms(),
                configured: &|name| configured.contains(name),
                skipped,
            },
        );
        Payload::GlobalStats {
            stats: Box::new(stats),
        }
    }

    async fn list(&self) -> Vec<SessionInfo> {
        type Listed = (Scratch, Result<SessionHandle, SessionInfo>);
        let entries: Vec<Listed> = lock(&self.sessions)
            .iter()
            .map(|(id, e)| {
                let slot = match &e.slot {
                    Slot::Running(handle) => Ok(handle.clone()),
                    Slot::Saved(meta) => Err(meta.info(id, State::Saved, meta.queued.len(), None)),
                };
                (self.scratch(id, e.store.as_ref()), slot)
            })
            .collect();
        let mut sessions = Vec::new();
        for (scratch, slot) in entries {
            let info = match slot {
                Ok(handle) => handle.info().await,
                Err(info) => Some(info),
            };
            if let Some(mut info) = info {
                info.tmp = scratch.exists().then(|| scratch.path());
                sessions.push(info);
            }
        }
        sessions
    }
}

impl Conn {
    /// Handles one request. `None` when the session sends the response
    /// itself (`attach`).
    pub(super) async fn request(&mut self, id: u64, request: Request) -> Option<Outcome> {
        let shared = self.shared.clone();
        let reply: Reply = match request {
            Request::Attach { session, since } => match shared.running(&session, None).await {
                Ok(handle) => match handle.attach(self.outbox.clone(), self.answers, id, since) {
                    Ok(()) => {
                        self.attached.insert(handle.id);
                        return None;
                    }
                    Err(e) => Err(session::error(e)),
                },
                Err(e) => Err(e),
            },
            Request::New {
                workspace,
                name,
                model,
                skills,
                agent,
                labels,
            } => {
                self.new_session(workspace, name, model, skills, agent, labels)
                    .await
            }
            Request::List { label } => {
                let mut sessions = shared.list().await;
                if let Some(label) = label {
                    sessions.retain(|s| s.labels.contains(&label));
                }
                Ok(Payload::Sessions { sessions })
            }
            Request::Kill { session } => self.kill(&session).await,
            Request::StopCommand { session, id } => match shared.find(&session) {
                Ok((_, Found::Running(handle))) => match handle.jobs().await {
                    Some(b) if b.jobs.stop_one(&id).await => Ok(Payload::done()),
                    Some(_) => Err(ErrorReply::usage(format!(
                        "{session} has no running background command {id}"
                    ))),
                    None => Err(session::gone()),
                },
                Ok((_, Found::Saved)) => Err(ErrorReply::usage(format!(
                    "{session} is not running; its background commands ended with it"
                ))),
                Err(e) => Err(e),
            },
            Request::Background { session, id, full } => {
                shared.background(&session, id.as_deref(), full).await
            }
            Request::Instructions { session } => shared.instructions(&session).await,
            Request::Permissions { session } => shared.permissions(&session).await,
            Request::RemoveSavedRule {
                session,
                rule,
                scope,
            } => shared.remove_saved_rule(&session, rule, scope).await,
            Request::Rename { session, name } => self.rename(&session, name),
            Request::Detach { session } => shared.find(&session).map(|(id, found)| {
                if let Found::Running(handle) = found {
                    handle.detach(self.outbox.id);
                }
                self.attached.remove(&id);
                Payload::done()
            }),
            Request::Send {
                session,
                text,
                images,
                client_id,
            } => self.send_message(&session, text, &images, client_id).await,
            Request::SetModel { session, model } => self.set_model(&session, &model).await,
            Request::Skills { workspace, session } => match shared.skills(&workspace) {
                Ok(found) => {
                    let active = match session {
                        Some(name) => shared.active_skills(&name).await,
                        None => Ok(Vec::new()),
                    };
                    let home = shared.load.env.home.as_deref();
                    active.map(|active| {
                        Payload::Skills(Box::new(SkillsInfo::new(&found, &active, home)))
                    })
                }
                Err(e) => Err(e),
            },
            Request::SetSkills { session, names } => match shared.running(&session, None).await {
                Ok(handle) => match handle.info().await {
                    Some(info) => shared.set_skills(&handle, &info.path, names).await,
                    None => Err(session::gone()),
                },
                Err(e) => Err(e),
            },
            Request::Agents { workspace, session } => match shared.agents(&workspace) {
                Ok(found) => {
                    let current = match session {
                        Some(name) => shared.current_agent(&name).await.map(Some),
                        None => Ok(None),
                    };
                    let home = shared.load.env.home.as_deref();
                    current.map(|current| {
                        Payload::Agents(Box::new(AgentsInfo::new(
                            &found,
                            current.as_ref().map(Option::as_ref),
                            home,
                        )))
                    })
                }
                Err(e) => Err(e),
            },
            Request::SetAgent { session, name } => match shared.running(&session, None).await {
                Ok(handle) => match handle.info().await {
                    Some(info) => shared.set_agent(&handle, &info.path, &name).await,
                    None => Err(session::gone()),
                },
                Err(e) => Err(e),
            },
            Request::UndoPlan { session, turns } => match shared.running(&session, None).await {
                Ok(handle) => handle
                    .undo_plan(turns)
                    .await
                    .map(|plan| Payload::UndoPlan(Box::new(plan)))
                    .map_err(session::error),
                Err(e) => Err(e),
            },
            Request::UndoApply { session, plan } => match shared.find(&session) {
                Ok((_, Found::Running(handle))) => handle
                    .undo_apply(plan)
                    .await
                    .map(|applied| match applied {
                        session::Applied::Stale(plan) => Payload::UndoPlan(plan),
                        session::Applied::Undone(undone) => Payload::Undone {
                            text: undone.text,
                            images: undone.images,
                            failed: undone.failed,
                        },
                    })
                    .map_err(session::error),
                Ok((_, Found::Saved)) => Err(ErrorReply::failed(
                    "there is no such plan; ask for it again",
                )),
                Err(e) => Err(e),
            },
            Request::Compact { session, hint } => match shared.running(&session, None).await {
                Ok(handle) => handle
                    .compact(hint)
                    .await
                    .map(|()| Payload::done())
                    .map_err(session::error),
                Err(e) => Err(e),
            },
            Request::GenerateImage {
                session,
                path,
                prompt,
            } => match shared.running(&session, None).await {
                Ok(handle) => handle
                    .generate_image(path, prompt)
                    .await
                    .map(|()| Payload::done())
                    .map_err(session::error),
                Err(e) => Err(e),
            },
            Request::Cancel { session } => match shared.find(&session) {
                Ok((_, Found::Running(handle))) => handle
                    .cancel()
                    .map(|()| Payload::done())
                    .map_err(session::error),
                Ok((_, Found::Saved)) => Ok(Payload::done()),
                Err(e) => Err(e),
            },
            Request::Answer {
                session,
                question,
                answer,
            } => match shared.find(&session) {
                Ok((_, Found::Running(handle))) => handle
                    .answer(question, answer, self.outbox.name.clone(), self.outbox.id)
                    .await
                    .map(|()| Payload::done()),
                Ok((_, Found::Saved)) => Err(ErrorReply::new(
                    ErrorCode::UnknownQuestion,
                    format!("{session} has no open question"),
                )),
                Err(e) => Err(e),
            },
            Request::Export { session, path } => self.export(&session, &path),
            Request::Import { path, name } => self.import(&path, name),
            Request::Status => Ok(Payload::Status(shared.server_status().await)),
            Request::SessionStatus { session } => shared.session_status(&session).await,
            Request::GlobalStats { range, offset } => Ok(shared.global_stats(range, offset)),
            Request::Models { workspace } => shared.models(workspace.as_deref()),
            Request::LspStatus => Ok(shared.lsp_status()),
            Request::McpStatus => Ok(shared.mcp_status(Vec::new())),
            Request::McpRestart { name } => match shared.mcp.restart(&name).await {
                Ok(errors) => Ok(shared.mcp_status(
                    errors
                        .iter()
                        .map(|e| crate::mcp::one_line(&e.to_string()))
                        .collect(),
                )),
                Err(e) => Err(ErrorReply::usage(e.to_string())),
            },
            Request::McpStop { name } => match shared.mcp.stop(&name).await {
                Ok(()) => Ok(shared.mcp_status(Vec::new())),
                Err(e) => Err(ErrorReply::usage(e.to_string())),
            },
            Request::LspRestart { name, root } => match shared.lsp.restart(&name, &root).await {
                Ok(_) => Ok(shared.lsp_status()),
                Err(e) => Err(ErrorReply::failed(format!("{name}: {e}"))),
            },
            Request::LspStop { name, root } => {
                shared.lsp.stop(&name, &root).await;
                Ok(shared.lsp_status())
            }
            Request::Watch { on } => {
                self.watch(on).await;
                Ok(Payload::done())
            }
            Request::Stop => {
                tracing::info!(client = %self.outbox.name, "stop requested");
                shared.stop.cancel();
                Ok(Payload::done())
            }
        };
        Some(match reply {
            Ok(payload) => Outcome::Ok(payload),
            Err(e) => Outcome::Error(e),
        })
    }

    /// Starts or stops watching all sessions (RFC 0055). Turning it on
    /// sends every session's state and open question first: saved ones
    /// from here, running ones from their own task, so they stay in order
    /// with what follows.
    async fn watch(&mut self, on: bool) {
        let shared = self.shared.clone();
        let id = self.outbox.id;
        if !on {
            lock(&shared.watchers).remove(&id);
            return;
        }
        let watcher = session::Watcher {
            outbox: self.outbox.clone(),
            answers: self.answers,
        };
        lock(&shared.watchers).insert(id, watcher.clone());
        let (saved, running): (Vec<_>, Vec<_>) = lock(&shared.sessions)
            .iter()
            .map(|(id, entry)| match &entry.slot {
                Slot::Running(handle) => Err(handle.clone()),
                Slot::Saved(meta) => Ok(Notice::SessionState {
                    session: id,
                    name: entry.name.clone(),
                    state: State::Saved,
                    labels: meta.labels.clone(),
                }),
            })
            .partition(std::result::Result::is_ok);
        for notice in saved.into_iter().flatten() {
            self.outbox
                .send(crate::protocol::ServerMessage::Notice { notice });
        }
        for handle in running.into_iter().filter_map(std::result::Result::err) {
            handle.watch(watcher.clone()).await;
        }
    }

    async fn new_session(
        &mut self,
        workspace: PathBuf,
        name: Option<String>,
        model: Option<String>,
        skills: Vec<String>,
        agent: Option<String>,
        labels: Vec<String>,
    ) -> Reply {
        check_labels(&labels)?;
        let shared = self.shared.clone();
        if !workspace.is_absolute() || !workspace.is_dir() {
            return Err(ErrorReply::usage(format!(
                "{}: not a directory",
                workspace.display()
            )));
        }
        // The agent: named, or `agents.default` (RFC 0036). An unknown name
        // is refused before the session exists; an unknown default is a
        // notice, and `build` runs.
        let config = shared.config(&workspace)?;
        let found_agents = crate::agents::find_for(&config, &workspace, &shared.load.env);
        let (agent_name, agent_notices) = match &agent {
            Some(name) => match found_agents.get(name) {
                Some(a) => (a.name.clone(), Vec::new()),
                None => return Err(ErrorReply::usage(found_agents.unknown(name))),
            },
            None => {
                let (a, warning) = found_agents.default_agent(&config.agents);
                (
                    a.map_or_else(|| config::DEFAULT_AGENT.to_owned(), |a| a.name.clone()),
                    warning.into_iter().collect(),
                )
            }
        };
        // The built-in `build` changes nothing: no event for it.
        let plain_build = found_agents.get(&agent_name).is_none_or(|a| {
            a.source == crate::agents::Source::BuiltIn && a.name == config::DEFAULT_AGENT
        });
        // Unknown skills are refused before the session exists.
        if !skills.is_empty() {
            let found = shared.skills(&workspace)?;
            if let Some(name) = skills.iter().find(|n| found.get(n).is_none()) {
                return Err(ErrorReply::usage(found.unknown(name)));
            }
        }
        let id = shared.new_session_id();
        // A session that cannot be saved still runs, in memory.
        let (store, problem) = match Store::create(&shared.sessions_dir) {
            Ok(store) => (Some(store), None),
            Err(e) => (None, Some(e)),
        };
        let built = match shared.build(id, store.as_ref(), &workspace, model.as_deref()) {
            Ok(built) => built,
            Err(e) => {
                if let Some(store) = &store {
                    let _ = store.remove();
                }
                return Err(e);
            }
        };
        let handle = {
            let mut sessions = lock(&shared.sessions);
            let name = match name {
                Some(name) => {
                    check_name(&name)?;
                    if sessions.is_taken(&name) {
                        if let Some(store) = &store {
                            let _ = store.remove();
                        }
                        return Err(ErrorReply::new(
                            ErrorCode::NameTaken,
                            format!("the name {name} is taken"),
                        ));
                    }
                    name
                }
                None => sessions.unique_name(&super::default_name(&built.path)),
            };
            let meta = Meta {
                id,
                labels,
                ..Meta::new(
                    name.clone(),
                    built.path,
                    built.place,
                    built.model,
                    now_secs(),
                )
            };
            let mut log = Vec::new();
            let mut store = store;
            if let Some(s) = &store
                && let Err(e) = s.write_meta(&meta)
            {
                let _ = s.remove();
                store = None;
                log.push(SessionEvent::Notice {
                    text: format!("cannot save the session: {e}; it lives in memory only"),
                });
            }
            if let Some(e) = problem {
                tracing::error!("cannot save a new session: {e}");
                log.push(SessionEvent::Notice {
                    text: format!("cannot save the session: {e}; it lives in memory only"),
                });
            }
            let seqs = (1..).take(log.len()).map(Some).collect::<Vec<_>>();
            let handle = shared.spawn(Spec {
                id,
                meta,
                // Without its files, the session has nothing to undo.
                snapshots: built.snapshots.filter(|_| store.is_some()),
                store: store.clone(),
                agent: built.agent,
                next_seq: u64::try_from(log.len())
                    .unwrap_or(u64::MAX)
                    .saturating_add(1),
                log,
                seqs,
                stats: Stats::default(),
                git: None,
                watchers: shared.watchers.clone(),
            });
            sessions.insert(
                id,
                Entry {
                    name,
                    store,
                    slot: Slot::Running(handle.clone()),
                },
            );
            handle
        };
        if !plain_build || !agent_notices.is_empty() {
            // A model in the request wins over the agent's.
            let keep_model = model.is_some();
            shared
                .apply_agent(
                    &handle,
                    &config,
                    &found_agents,
                    &agent_name,
                    agent_notices,
                    keep_model,
                )
                .await?;
        }
        if !skills.is_empty() {
            let path = handle.info().await.ok_or_else(session::gone)?.path;
            shared.set_skills(&handle, &path, skills).await?;
        }
        let info = handle.info().await.ok_or_else(session::gone)?;
        tracing::info!(session = %info.name, model = %info.model, "session created");
        broadcast(
            &shared,
            Notice::SessionCreated {
                session: Box::new(info.clone()),
            },
        );
        Ok(Payload::Session {
            replay: None,
            session: Box::new(info),
        })
    }

    /// Ends the session and deletes its files.
    async fn kill(&mut self, name: &str) -> Reply {
        let shared = self.shared.clone();
        let (id, found) = shared.find(name)?;
        if let Found::Running(handle) = found {
            handle.kill("killed", false).await;
        }
        let entry = lock(&shared.sessions).remove(id);
        shared.lsp.forget_session(&id.to_string());
        shared.mcp.forget_session(&id.to_string());
        let store = entry.and_then(|e| e.store);
        if let Err(e) = shared.scratch(id, store.as_ref()).remove() {
            tracing::warn!("removing the scratch directory of {name}: {e}");
        }
        if let Some(store) = store {
            store
                .remove()
                .map_err(|e| ErrorReply::failed(format!("{name} ended, but {e}")))?;
            // Nobody waits for it: it reads the states of every session.
            let shared = shared.clone();
            tokio::task::spawn_blocking(move || super::sweep_states(&shared));
        }
        Ok(Payload::done())
    }

    fn rename(&self, session: &str, name: String) -> Reply {
        check_name(&name)?;
        let mut sessions = lock(&self.shared.sessions);
        if sessions.is_taken(&name) {
            return Err(ErrorReply::new(
                ErrorCode::NameTaken,
                format!("the name {name} is taken"),
            ));
        }
        let (_, entry) = sessions
            .by_name_mut(session)
            .ok_or_else(|| no_session(session))?;
        match &mut entry.slot {
            Slot::Running(handle) => handle.rename(name.clone()).map_err(session::error)?,
            Slot::Saved(meta) => {
                meta.name.clone_from(&name);
                if let Some(store) = &entry.store {
                    store.write_meta(meta).map_err(ErrorReply::failed)?;
                }
            }
        }
        entry.name = name;
        Ok(Payload::done())
    }

    /// Changes the model; a saved session is resumed with the new one,
    /// even if its old model is no longer configured.
    /// A user message, with its images checked (RFC 0034).
    async fn send_message(
        &self,
        session: &str,
        text: String,
        uploads: &[Upload],
        client_id: Option<String>,
    ) -> Reply {
        if let Some(id) = &client_id {
            check_client_id(id)?;
        }
        let origin = crate::events::Origin {
            connection: Some(self.outbox.id),
            client_id,
        };
        let images = uploads
            .iter()
            .map(Upload::image)
            .collect::<Result<Vec<_>, _>>()
            .map_err(ErrorReply::usage)?;
        crate::image::check_message(&images).map_err(ErrorReply::usage)?;
        let input = UserInput {
            text,
            images,
            origin,
        };
        if input.is_empty() {
            return Err(ErrorReply::usage("the message is empty"));
        }
        let shared = self.shared.clone();
        let handle = shared.running(session, None).await?;
        if !input.images.is_empty()
            && let Some(info) = handle.info().await
            && let Some(false) = self.reads_images(&info.model)
        {
            return Err(ErrorReply::usage(format!(
                "{} does not read images; set `images = true` in its model table if it does, \
                 or choose another model",
                info.model
            )));
        }
        // A turn starts: the MCP servers of the workspace (RFC 0057).
        if let Some(info) = handle.info().await {
            shared.mcp.prepare(
                &info.path,
                &info.id.to_string(),
                crate::config::McpStart::FirstUse,
            );
        }
        let duplicate = handle.message(input).await.map_err(session::error)?;
        Ok(Payload::Done { duplicate })
    }

    /// Whether the model `provider/model` reads images; `None` when the
    /// configuration does not name it any more.
    fn reads_images(&self, model: &str) -> Option<bool> {
        let shared = &self.shared;
        let config = shared.config(&shared.load.env.temp_dir.clone()).ok()?;
        let model_ref = config.resolve_model(model).ok()?;
        config.model(&model_ref).map(|(_, m)| m.images)
    }

    async fn set_model(&self, session: &str, model: &str) -> Reply {
        let shared = self.shared.clone();
        match shared.find(session)? {
            (_, Found::Saved) => {
                shared.running(session, Some(model)).await?;
                Ok(Payload::done())
            }
            (_, Found::Running(handle)) => {
                // Models come only from the user file; any workspace will do.
                let config = shared.config(&shared.load.env.temp_dir.clone())?;
                let model_ref = config.resolve_model(model).map_err(ErrorReply::usage)?;
                let Some((provider_config, model_config)) = config.model(&model_ref) else {
                    return Err(ErrorReply::usage(format!("unknown model `{model_ref}`")));
                };
                let provider = (shared.providers)(provider_config).map_err(|e| {
                    ErrorReply::failed(format!("provider {}: {e}", provider_config.name))
                })?;
                handle
                    .set_model(model_ref.to_string(), provider, model_config.clone())
                    .map_err(session::error)?;
                Ok(Payload::done())
            }
        }
    }

    fn export(&self, session: &str, path: &Path) -> Reply {
        if !path.is_absolute() {
            return Err(ErrorReply::usage(format!(
                "{}: not an absolute path",
                path.display()
            )));
        }
        let store = {
            let sessions = lock(&self.shared.sessions);
            let (_, entry) = sessions
                .by_name(session)
                .ok_or_else(|| no_session(session))?;
            entry.store.clone().ok_or_else(|| {
                ErrorReply::failed(format!("{session} is not saved, so it cannot be exported"))
            })?
        };
        let bundle = store.bundle().map_err(ErrorReply::failed)?;
        store::write_bundle_file(path, &bundle).map_err(ErrorReply::failed)?;
        Ok(Payload::done())
    }

    fn import(&self, path: &Path, name: Option<String>) -> Reply {
        let shared = &self.shared;
        let mut bundle = store::read_bundle(path).map_err(ErrorReply::failed)?;
        // Session rules are not imported (RFC 0035), nor active skills and
        // queued messages (RFC 0048).
        let dropped_rules = bundle.take_rules();
        let dropped_skills = bundle.take_skills();
        let dropped_queued = bundle.take_queued();
        // An imported agent may only make permissions stricter (RFC 0036).
        let dropped_agent_rules = bundle.restrict_agents();
        if let Some(name) = &name {
            check_name(name)?;
        }
        let store = Store::create(&shared.sessions_dir).map_err(ErrorReply::failed)?;
        let id = shared.new_session_id();
        let mut sessions = lock(&shared.sessions);
        let name = match name {
            Some(name) if sessions.is_taken(&name) => {
                let _ = store.remove();
                return Err(ErrorReply::new(
                    ErrorCode::NameTaken,
                    format!("the name {name} is taken"),
                ));
            }
            Some(name) => name,
            None => sessions.unique_name(&bundle.meta.name),
        };
        let mut meta = bundle.meta.clone();
        meta.name.clone_from(&name);
        // An import is another session: its own id (RFC 0055).
        meta.id = id;
        meta.client_ids.clear();
        meta.format = store::FORMAT;
        meta.updated = now_secs();
        if let Err(e) = store.write_bundle(&bundle, &meta) {
            let _ = store.remove();
            return Err(ErrorReply::failed(e));
        }
        let info = meta.info(id, State::Saved, meta.queued.len(), None);
        sessions.insert(
            id,
            Entry {
                name,
                store: Some(store),
                slot: Slot::Saved(Box::new(meta)),
            },
        );
        Ok(Payload::Imported {
            session: Box::new(info),
            dropped_rules,
            dropped_skills,
            dropped_queued,
            dropped_agent_rules,
        })
    }
}

/// A configured model as `models` lists it.
fn model_info(
    config: &Config,
    provider: &config::Provider,
    model: &config::Model,
    env: &crate::startup::Startup,
) -> ModelInfo {
    let getenv = env.getenv();
    ModelInfo {
        model: format!("{}/{}", provider.name, model.name),
        provider: provider.name.clone(),
        name: model.name.clone(),
        id: model.id.clone(),
        context_window: model.context_window,
        default: config.default_model.provider == provider.name
            && config.default_model.model == model.name,
        key: provider.key.status(getenv).name().to_owned(),
    }
}

/// A path as shown: `~/ws/shared-lib`.
fn tilde(path: &Path, home: Option<&Path>) -> String {
    match home.and_then(|h| path.strip_prefix(h).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}
