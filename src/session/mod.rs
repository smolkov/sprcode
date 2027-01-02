//! A session as an actor (see `spec/sessions.md`): one task owns its agent,
//! state, message queue, event log and open question. Clients reach it
//! through a [`SessionHandle`]; it publishes events to every attached
//! client.

mod activity;
mod changes;
pub mod commands;
pub mod git;
pub mod global;
mod outbox;
mod questions;
pub mod snapshot;
pub mod store;
pub mod undo;
mod undoing;
pub mod worktree;

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use futures_util::future::BoxFuture;
use tokio::sync::{mpsc, oneshot};
use tokio::task::{JoinError, JoinHandle};
use tokio_util::sync::CancellationToken;

use crate::config::Model;
use crate::events::{Answer, Closed, EventSink, Question, Reply, SessionEvent, SessionRef, State};
use crate::protocol::{
    ClientInfo, ErrorCode, ErrorReply, Notice, Outcome, Payload, Replay, ServerMessage,
    SessionInfo, Stats,
};
use crate::provider::Provider;
use crate::skills::Active;
use crate::turn::{AgentHandle, Asker, CancelReason, ModelHandle, Runner, SkillsHandle, UserInput};

use git::GitWatch;
pub use git::{GitSettings, GitSource};
use questions::{Pending, Questions};

pub use outbox::{ClientId, MAX_QUEUED, Outbox, OutboxReceiver};
pub use store::{Meta, Store};
pub use undoing::{Applied, Undone, checker};

const GONE: &str = "the session has ended";

/// A connection that watches all sessions (RFC 0055).
#[derive(Debug, Clone)]
pub struct Watcher {
    pub outbox: Outbox,
    /// Whether it answers questions; one that does not gets them without
    /// choices.
    pub answers: bool,
}

/// The watchers of the server, shared by its sessions.
pub type Watchers = Arc<std::sync::Mutex<HashMap<ClientId, Watcher>>>;

/// What a new or resumed session starts with.
pub struct Spec {
    pub id: u64,
    /// Name, workspace, model, turns, queued messages.
    pub meta: Meta,
    /// Where it is saved; `None` keeps it in memory only.
    pub store: Option<Store>,
    /// What undo needs (RFC 0045), with `store`; `agent` records into it.
    pub snapshots: Option<Arc<snapshot::Snapshots>>,
    /// With its history and session rules, if resumed.
    pub agent: Runner,
    /// The event log so far, if resumed.
    pub log: Vec<SessionEvent>,
    /// The number of each event of `log` (RFC 0055); `None` for one that has
    /// none (the `text_delta` made up before a saved `text_done`).
    pub seqs: Vec<Option<u64>>,
    /// The number the next event gets.
    pub next_seq: u64,
    /// Counted from the log, with its times.
    pub stats: Stats,
    /// Where the git state is read (RFC 0050); `None` never reads it.
    pub git: Option<GitSource>,
    /// Who gets the session's state and questions without attaching.
    pub watchers: Watchers,
}

/// What a running session says about itself for `session_status`.
pub struct Report {
    pub info: SessionInfo,
    pub stats: Stats,
    pub clients: Vec<ClientInfo>,
    pub skills: Vec<Active>,
    /// Background commands (RFC 0046).
    pub background: Vec<crate::tools::jobs::JobInfo>,
    /// The git state's extra parts (RFC 0050).
    pub git: Option<crate::protocol::GitStatus>,
    /// The project instructions (RFC 0038); `on` is the server's to set.
    pub instructions: crate::protocol::InstructionsStatus,
    /// The text the model got at the last turn; `None` before one.
    pub instructions_text: Option<String>,
}

/// The background commands of a session, and what hides the secrets in
/// their output.
pub struct Background {
    pub jobs: Arc<crate::tools::jobs::Jobs>,
    pub secrets: Option<Arc<crate::secrets::Redactor>>,
}

/// Commands to a session.
enum Msg {
    /// `/image-gen` (RFC 0047).
    GenerateImage {
        path: String,
        prompt: String,
        reply: oneshot::Sender<Result<(), String>>,
    },
    Jobs {
        reply: oneshot::Sender<Background>,
    },
    /// The rules in effect (RFC 0064).
    Rules {
        reply: oneshot::Sender<crate::tools::Env>,
    },
    /// Shortens the conversation (RFC 0062); refused while a turn runs.
    Compact {
        hint: Option<String>,
        reply: oneshot::Sender<Result<(), String>>,
    },
    /// What undoing the last turns would do (RFC 0045).
    UndoPlan {
        turns: u64,
        reply: oneshot::Sender<Result<crate::protocol::UndoPlan, String>>,
    },
    UndoApply {
        plan: String,
        reply: oneshot::Sender<Result<Applied, String>>,
    },
    Attach {
        outbox: Outbox,
        answers: bool,
        /// The id of the attach request; the session sends its response
        /// before the log, so the client gets them in order.
        request: u64,
        /// Only events after this number (RFC 0055).
        since: Option<u64>,
    },
    Detach {
        client: ClientId,
    },
    /// Sends a new watcher the session's state and open question.
    Watch {
        watcher: Watcher,
        reply: oneshot::Sender<()>,
    },
    Send {
        input: UserInput,
        /// `true` when its `client_id` was seen before: not queued.
        reply: oneshot::Sender<bool>,
    },
    Cancel,
    SetModel {
        model: String,
        provider: Arc<dyn Provider>,
        config: Model,
    },
    /// The whole new list of active skills; `found` has the skills found
    /// now, for names not active yet.
    SetSkills {
        names: Vec<String>,
        found: Vec<Active>,
        found_names: Vec<String>,
        reply: oneshot::Sender<Result<Vec<Active>, String>>,
    },
    Skills {
        reply: oneshot::Sender<Vec<Active>>,
    },
    /// Sets the agent (RFC 0036); with `model`, the agent's model too.
    /// `notices` go into the log after the change.
    SetAgent {
        agent: Box<crate::agents::Applied>,
        model: Option<(String, Arc<dyn Provider>, Model)>,
        notices: Vec<String>,
        reply: oneshot::Sender<()>,
    },
    /// The agent as the session keeps it; `None` is `build`.
    Agent {
        reply: oneshot::Sender<Option<crate::agents::Chosen>>,
    },
    Rename {
        name: String,
    },
    Answer {
        question: String,
        answer: Answer,
        by: String,
        connection: ClientId,
        reply: oneshot::Sender<Result<(), ErrorReply>>,
    },
    Info {
        reply: oneshot::Sender<SessionInfo>,
    },
    Report {
        reply: oneshot::Sender<Report>,
    },
    Kill {
        reason: String,
        /// Keep the saved files and leave `ended` out of them: the server
        /// stops, the session can be resumed.
        keep: bool,
        reply: oneshot::Sender<()>,
    },
}

/// From the agent's asker and journal to the session.
enum AskMsg {
    /// Writing the history failed.
    SaveFailed(String),
    Ask {
        question: String,
        reply: oneshot::Sender<Reply>,
    },
    Rejected {
        question: String,
        message: String,
    },
}

/// The way to a running session. Cheap to clone; every call fails with
/// "the session has ended" once it has.
#[derive(Clone)]
pub struct SessionHandle {
    pub id: u64,
    tx: mpsc::UnboundedSender<Msg>,
}

impl SessionHandle {
    fn send(&self, msg: Msg) -> Result<(), String> {
        self.tx.send(msg).map_err(|_| GONE.to_owned())
    }

    /// Attaches a client: the session sends the response to request
    /// `request`, then its event log, then live events.
    /// With `since`, the log only after that event number (RFC 0055).
    pub fn attach(
        &self,
        outbox: Outbox,
        answers: bool,
        request: u64,
        since: Option<u64>,
    ) -> Result<(), String> {
        self.send(Msg::Attach {
            outbox,
            answers,
            request,
            since,
        })
    }

    pub fn detach(&self, client: ClientId) {
        let _ = self.send(Msg::Detach { client });
    }

    /// Sends a new watcher the session's state and open question; returns
    /// once they are queued (RFC 0055).
    pub async fn watch(&self, watcher: Watcher) {
        let (reply, rx) = oneshot::channel();
        if self.send(Msg::Watch { watcher, reply }).is_ok() {
            let _ = rx.await;
        }
    }

    /// A user message: starts a turn, or is queued while one runs.
    /// Returns `true` for a retry of a message with a `client_id` the
    /// session already had, which is not queued again (RFC 0055).
    pub async fn message(&self, input: UserInput) -> Result<bool, String> {
        let (reply, rx) = oneshot::channel();
        self.send(Msg::Send { input, reply })?;
        rx.await.map_err(|_| GONE.to_owned())
    }

    pub fn cancel(&self) -> Result<(), String> {
        self.send(Msg::Cancel)
    }

    pub fn set_model(
        &self,
        model: String,
        provider: Arc<dyn Provider>,
        config: Model,
    ) -> Result<(), String> {
        self.send(Msg::SetModel {
            model,
            provider,
            config,
        })
    }

    /// Sets the active skills: `names` is the whole list. Returns the
    /// active skills after it, or why it was refused.
    pub async fn set_skills(
        &self,
        names: Vec<String>,
        found: Vec<Active>,
        found_names: Vec<String>,
    ) -> Result<Vec<Active>, String> {
        let (reply, rx) = oneshot::channel();
        self.send(Msg::SetSkills {
            names,
            found,
            found_names,
            reply,
        })?;
        rx.await.unwrap_or_else(|_| Err(GONE.to_owned()))
    }

    /// Sets the agent; returns once it is in the log. `model` is the
    /// agent's model, when it names one.
    pub async fn set_agent(
        &self,
        agent: crate::agents::Applied,
        model: Option<(String, Arc<dyn Provider>, Model)>,
        notices: Vec<String>,
    ) -> Result<(), String> {
        let (reply, rx) = oneshot::channel();
        self.send(Msg::SetAgent {
            agent: Box::new(agent),
            model,
            notices,
            reply,
        })?;
        rx.await.map_err(|_| GONE.to_owned())
    }

    /// The agent as the session keeps it; `None` is `build`.
    pub async fn agent(&self) -> Result<Option<crate::agents::Chosen>, String> {
        let (reply, rx) = oneshot::channel();
        self.send(Msg::Agent { reply })?;
        rx.await.map_err(|_| GONE.to_owned())
    }

    /// The active skills.
    pub async fn skills(&self) -> Result<Vec<Active>, String> {
        let (reply, rx) = oneshot::channel();
        self.send(Msg::Skills { reply })?;
        rx.await.map_err(|_| GONE.to_owned())
    }

    pub fn rename(&self, name: String) -> Result<(), String> {
        self.send(Msg::Rename { name })
    }

    /// Answers question `question`; `Ok` once the answer counted, `Err`
    /// with the reason it did not.
    pub async fn answer(
        &self,
        question: String,
        answer: Answer,
        by: String,
        connection: ClientId,
    ) -> Result<(), ErrorReply> {
        let (reply, rx) = oneshot::channel();
        self.send(Msg::Answer {
            question,
            answer,
            by,
            connection,
            reply,
        })
        .map_err(error)?;
        rx.await.unwrap_or_else(|_| Err(gone()))
    }

    pub async fn info(&self) -> Option<SessionInfo> {
        let (reply, rx) = oneshot::channel();
        self.send(Msg::Info { reply }).ok()?;
        rx.await.ok()
    }

    /// Makes an image for the user (`/image-gen`, RFC 0047); returns when
    /// it is written, or why not. The session goes on meanwhile.
    pub async fn generate_image(&self, path: String, prompt: String) -> Result<(), String> {
        let (reply, rx) = oneshot::channel();
        self.send(Msg::GenerateImage {
            path,
            prompt,
            reply,
        })?;
        rx.await.unwrap_or_else(|_| Err(GONE.to_owned()))
    }

    /// The session's background commands, to read or stop one for a client
    /// without holding the session up while it ends.
    pub async fn jobs(&self) -> Option<Background> {
        let (reply, rx) = oneshot::channel();
        self.send(Msg::Jobs { reply }).ok()?;
        rx.await.ok()
    }

    /// What the session's calls are checked with now (RFC 0064).
    pub async fn rules(&self) -> Option<crate::tools::Env> {
        let (reply, rx) = oneshot::channel();
        self.send(Msg::Rules { reply }).ok()?;
        rx.await.ok()
    }

    /// Starts shortening the conversation (RFC 0062); returns once it runs,
    /// or why not.
    pub async fn compact(&self, hint: Option<String>) -> Result<(), String> {
        let (reply, rx) = oneshot::channel();
        self.send(Msg::Compact { hint, reply })?;
        rx.await.unwrap_or_else(|_| Err(GONE.to_owned()))
    }

    /// What undoing the last `turns` turns would do (RFC 0045).
    pub async fn undo_plan(&self, turns: u64) -> Result<crate::protocol::UndoPlan, String> {
        let (reply, rx) = oneshot::channel();
        self.send(Msg::UndoPlan { turns, reply })?;
        rx.await.unwrap_or_else(|_| Err(GONE.to_owned()))
    }

    /// Does what the plan says; returns once it is done.
    pub async fn undo_apply(&self, plan: String) -> Result<Applied, String> {
        let (reply, rx) = oneshot::channel();
        self.send(Msg::UndoApply { plan, reply })?;
        rx.await.unwrap_or_else(|_| Err(GONE.to_owned()))
    }

    pub async fn report(&self) -> Option<Report> {
        let (reply, rx) = oneshot::channel();
        self.send(Msg::Report { reply }).ok()?;
        rx.await.ok()
    }

    /// Ends the session, cancelling a running turn first; returns when it
    /// has ended. With `keep`, the saved files stay valid for a resume.
    pub async fn kill(&self, reason: &str, keep: bool) {
        let (reply, rx) = oneshot::channel();
        if self
            .send(Msg::Kill {
                reason: reason.to_owned(),
                keep,
                reply,
            })
            .is_ok()
        {
            let _ = rx.await;
        }
    }
}

/// Starts the session task. `on_end` runs once it has ended, however it
/// ended (killed, failed, or a bug in the task itself).
pub fn spawn(spec: Spec, on_end: impl FnOnce(u64) + Send + 'static) -> SessionHandle {
    let (tx, rx) = mpsc::unbounded_channel();
    let id = spec.id;
    let actor = Actor::new(spec, rx);
    tracing::info!(session = %actor.meta.name, "session started");
    let task = tokio::spawn(actor.run());
    tokio::spawn(async move {
        if let Err(e) = task.await {
            tracing::error!(session = id, "session task failed: {e}");
        }
        on_end(id);
    });
    SessionHandle { id, tx }
}

/// Answers questions with what clients send, through the session task.
struct SessionAsker {
    tx: mpsc::UnboundedSender<AskMsg>,
}

impl Asker for SessionAsker {
    fn ask<'a>(&'a self, question: &'a Question) -> BoxFuture<'a, Reply> {
        let (reply, rx) = oneshot::channel();
        let sent = self.tx.send(AskMsg::Ask {
            question: question.id.clone(),
            reply,
        });
        Box::pin(async move {
            if sent.is_err() {
                return std::future::pending().await;
            }
            // The session never answers by itself; if it is gone, the
            // turn is being cancelled anyway.
            match rx.await {
                Ok(reply) => reply,
                Err(_) => std::future::pending().await,
            }
        })
    }

    fn reject(&self, question: &Question, _by: &str, message: &str) {
        let _ = self.tx.send(AskMsg::Rejected {
            question: question.id.clone(),
            message: message.to_owned(),
        });
    }
}

struct Turn {
    join: JoinHandle<Runner>,
    cancel: CancellationToken,
}

struct Client {
    outbox: Outbox,
    answers: bool,
}

enum Wake {
    Msg(Option<Msg>),
    Ask(Option<AskMsg>),
    Event(SessionEvent),
    TurnDone(Box<Result<Runner, JoinError>>),
    GitDone(git::Done),
    GitTimer,
}

enum Flow {
    Go,
    Stop,
}

struct Actor {
    id: u64,
    meta: Meta,
    store: Option<Store>,
    snapshots: Option<Arc<snapshot::Snapshots>>,
    /// The last plan shown, and how many were made.
    undo_plan: Option<undo::Plan>,
    undo_plans: u64,
    /// Undo requests that came between the last event of a turn and the
    /// end of its task.
    deferred: Vec<Msg>,
    /// Writing failed last time; said once until it works again.
    save_failed: bool,
    model_handle: ModelHandle,
    skills_handle: SkillsHandle,
    agent_handle: AgentHandle,
    /// What the last turn read of the project instructions (RFC 0038).
    instructions: crate::turn::InstructionsHandle,
    /// The rules in effect (RFC 0064).
    rules: crate::turn::RulesHandle,
    /// The agent as set; `None` is `build`.
    chosen: Option<crate::agents::Chosen>,
    /// Active skills, in the order turned on.
    skills: Vec<Active>,
    cancel_reason: CancelReason,
    /// `None` while a turn has it.
    agent: Option<Runner>,
    turn: Option<Turn>,
    state: State,
    /// What the turn does now; `None` outside a turn.
    activity: Option<String>,
    queue: VecDeque<UserInput>,
    log: Vec<SessionEvent>,
    /// The number of each event of `log` (RFC 0055).
    seqs: Vec<Option<u64>>,
    next_seq: u64,
    stats: Stats,
    clients: HashMap<ClientId, Client>,
    questions: Questions,
    rx: mpsc::UnboundedReceiver<Msg>,
    ask_rx: mpsc::UnboundedReceiver<AskMsg>,
    events: mpsc::UnboundedReceiver<SessionEvent>,
    sink: EventSink,
    asker: Arc<SessionAsker>,
    /// Hides secrets in queued messages before they are saved (RFC 0030).
    secrets: Option<Arc<crate::secrets::Redactor>>,
    /// The background commands; they end with the session (RFC 0046).
    jobs: Arc<crate::tools::jobs::Jobs>,
    /// What `/image-gen` checks and writes with: the session's workspace
    /// and rules as it started (RFC 0047).
    tools_env: crate::tools::Env,
    /// The git state of the workspace (RFC 0050).
    git: GitWatch,
    git_rx: mpsc::UnboundedReceiver<git::Done>,
    watchers: Watchers,
}

impl Actor {
    fn new(spec: Spec, rx: mpsc::UnboundedReceiver<Msg>) -> Actor {
        let (sink, events) = EventSink::channel();
        let (ask_tx, ask_rx) = mpsc::unbounded_channel();
        let mut agent = spec.agent;
        if let Some(store) = spec.store.clone() {
            let tx = ask_tx.clone();
            agent.set_journal(Arc::new(move |record| {
                if let Err(e) = store.append_record(&record) {
                    let _ = tx.send(AskMsg::SaveFailed(e));
                }
            }));
        }
        // A turn a stopped server left open gets results for its calls.
        agent.repair();
        // The instruction files the log knows: unchanged ones bring no new
        // notice after a restart (RFC 0038).
        agent.set_instructions_seen(crate::events::last_instructions(&spec.log));
        let instructions = agent.instructions();
        let rules = agent.rules();
        let jobs = agent.env().jobs.clone();
        let tools_env = crate::tools::Env {
            // `/image-gen` is not a part of a turn.
            record: crate::tools::record::Recording::default(),
            ..agent.env().clone()
        };
        jobs.continue_after(crate::tools::jobs::last_started(&spec.log));
        // The skills of the log, with the text saved there.
        let skills = crate::events::active_skills(&spec.log);
        let skills_handle = agent.skills();
        if !skills.is_empty() {
            skills_handle.set(skills.clone());
        }
        // The agent of the log, with the text and rules saved there.
        let agent_handle = agent.agent();
        let chosen = crate::events::current_agent(&spec.log);
        if let Some(chosen) = &chosen {
            let home = agent
                .env()
                .workspace
                .home()
                .map(std::path::Path::to_path_buf);
            let (applied, problems) = crate::agents::Applied::new(chosen.clone(), home.as_deref());
            for problem in problems {
                tracing::warn!("{problem}");
            }
            agent_handle.set(Some(applied));
        }
        let queue = spec.meta.queued.iter().cloned().collect();
        let (git, git_rx) = GitWatch::new(spec.git, &spec.meta.name);
        // The log is the truth: this covers a session of an older `sprcode`, and a
        // crash between writing an event and writing the meta.
        let mut meta = Meta {
            usage: spec.stats.tokens,
            ..spec.meta
        };
        if let Some(chosen) = &chosen {
            meta.agent.clone_from(&chosen.name);
        }
        // The history is the truth for the shortening, too (RFC 0062).
        meta.compacted = agent.compacted_info();
        Actor {
            id: spec.id,
            meta,
            store: spec.store,
            snapshots: spec.snapshots,
            undo_plan: None,
            undo_plans: 0,
            deferred: Vec::new(),
            save_failed: false,
            model_handle: agent.model(),
            skills_handle,
            agent_handle,
            instructions,
            rules,
            chosen,
            skills,
            cancel_reason: agent.cancel_reason(),
            secrets: agent.secrets(),
            agent: Some(agent),
            turn: None,
            state: State::Idle,
            activity: None,
            queue,
            log: spec.log,
            seqs: spec.seqs,
            next_seq: spec.next_seq.max(1),
            stats: spec.stats,
            clients: HashMap::new(),
            questions: Questions::default(),
            rx,
            ask_rx,
            events,
            sink,
            asker: Arc::new(SessionAsker { tx: ask_tx }),
            jobs,
            tools_env,
            git,
            git_rx,
            watchers: spec.watchers,
        }
    }

    async fn run(mut self) {
        // A resumed session is no longer `saved` for the watchers.
        self.notify_state();
        // Messages queued before a stop run now.
        self.next_turn();
        self.git.trigger(true);
        loop {
            let deadline = self.git.deadline(!self.clients.is_empty());
            let wake = tokio::select! {
                msg = self.rx.recv() => Wake::Msg(msg),
                msg = self.ask_rx.recv() => Wake::Ask(msg),
                Some(event) = self.events.recv() => Wake::Event(event),
                done = join(&mut self.turn) => Wake::TurnDone(Box::new(done)),
                Some(done) = self.git_rx.recv() => Wake::GitDone(done),
                () = git::until(deadline) => Wake::GitTimer,
            };
            let flow = match wake {
                Wake::Msg(Some(msg)) => self.handle(msg).await,
                // Every handle is gone: the server is stopping.
                Wake::Msg(None) => {
                    self.end("server stopped", true).await;
                    Flow::Stop
                }
                Wake::Ask(Some(msg)) => {
                    self.handle_ask(msg);
                    Flow::Go
                }
                Wake::Ask(None) => Flow::Go,
                Wake::Event(event) => {
                    self.publish(event);
                    Flow::Go
                }
                Wake::TurnDone(done) => {
                    self.turn = None;
                    let mut flow = self.turn_done(*done);
                    for msg in std::mem::take(&mut self.deferred) {
                        if matches!(flow, Flow::Go) {
                            flow = self.handle_undo(msg).await;
                        }
                    }
                    flow
                }
                Wake::GitDone(done) => {
                    self.git.done(done);
                    Flow::Go
                }
                Wake::GitTimer => {
                    self.git.timer();
                    Flow::Go
                }
            };
            if let Flow::Stop = flow {
                return;
            }
        }
    }

    /// Handles `undo_plan` and `undo_apply`.
    async fn handle_undo(&mut self, msg: Msg) -> Flow {
        match msg {
            Msg::UndoPlan { turns, reply } => {
                let _ = reply.send(self.undo_plan(turns).await);
            }
            Msg::UndoApply { plan, reply } => {
                let _ = reply.send(self.undo_apply(&plan).await);
            }
            _ => {}
        }
        Flow::Go
    }

    async fn handle(&mut self, msg: Msg) -> Flow {
        match msg {
            // The clients see `idle` a moment before the task has ended.
            msg @ (Msg::UndoPlan { .. } | Msg::UndoApply { .. }) => {
                if self.turn.is_some() && self.state == State::Idle {
                    self.deferred.push(msg);
                } else {
                    return self.handle_undo(msg).await;
                }
            }
            Msg::Compact { hint, reply } => {
                let _ = reply.send(self.compact(hint));
            }
            Msg::Attach {
                outbox,
                answers,
                request,
                since,
            } => self.attach(outbox, answers, request, since),
            Msg::Detach { client } => {
                self.clients.remove(&client);
            }
            Msg::Watch { watcher, reply } => {
                watcher.outbox.send(ServerMessage::Notice {
                    notice: self.state_notice(),
                });
                if let Some(question) = self.questions.current() {
                    watcher.outbox.send(ServerMessage::Notice {
                        notice: self.question_notice(question, watcher.answers),
                    });
                }
                let _ = reply.send(());
            }
            Msg::Send { input, reply } => {
                if let Some(id) = &input.origin.client_id {
                    if self.meta.client_ids.contains(id) {
                        let _ = reply.send(true);
                        return Flow::Go;
                    }
                    self.meta.client_ids.push_back(id.clone());
                    while self.meta.client_ids.len() > store::CLIENT_IDS {
                        self.meta.client_ids.pop_front();
                    }
                }
                self.queue.push_back(input);
                // Both write `session.json`, with the id, before the reply:
                // a retry after a restart is safe too.
                if !self.next_turn() {
                    self.save_meta();
                }
                let _ = reply.send(false);
            }
            Msg::Cancel => {
                if let Some(turn) = &self.turn {
                    turn.cancel.cancel();
                }
            }
            Msg::SetModel {
                model,
                provider,
                config,
            } => self.set_model(model, provider, config),
            Msg::SetAgent {
                agent,
                model,
                notices,
                reply,
            } => {
                let from = self.agent_name();
                let chosen = agent.chosen.clone();
                self.agent_handle.set(Some(*agent));
                self.meta.agent.clone_from(&chosen.name);
                self.save_meta();
                self.publish(SessionEvent::AgentChanged {
                    from,
                    agent: Box::new(chosen.clone()),
                });
                for text in notices {
                    self.publish(SessionEvent::Notice { text });
                }
                if let Some((name, provider, config)) = model {
                    if name != self.meta.model {
                        self.publish(SessionEvent::Notice {
                            text: format!("agent {}: model {name}", chosen.name),
                        });
                    }
                    self.set_model(name, provider, config);
                }
                self.chosen = Some(chosen);
                let _ = reply.send(());
            }
            Msg::Agent { reply } => {
                let _ = reply.send(self.chosen.clone());
            }
            Msg::SetSkills {
                names,
                found,
                found_names,
                reply,
            } => {
                let names_ref: Vec<&str> = found_names.iter().map(String::as_str).collect();
                let result = crate::skills::apply(&self.skills, &names, &found, &names_ref);
                let answer = result.map(
                    |crate::skills::Applied {
                         active: next,
                         added,
                         removed,
                     }| {
                        if !added.is_empty() || !removed.is_empty() {
                            self.skills.clone_from(&next);
                            self.skills_handle.set(next.clone());
                            self.publish(SessionEvent::SkillsChanged { added, removed });
                        }
                        next
                    },
                );
                let _ = reply.send(answer);
            }
            Msg::Skills { reply } => {
                let _ = reply.send(self.skills.clone());
            }
            Msg::Rename { name } => {
                self.meta.name.clone_from(&name);
                self.save_meta();
                self.questions.rename(&name);
                self.publish(SessionEvent::Renamed { name });
                self.notify_state();
            }
            Msg::Answer {
                question,
                answer,
                by,
                connection,
                reply,
            } => self.questions.answer(
                Pending {
                    question,
                    answer,
                    by,
                    connection,
                    reply,
                },
                &self.meta.name,
            ),
            Msg::Info { reply } => {
                let _ = reply.send(self.info());
            }
            Msg::Rules { reply } => {
                let env = self.rules.get().unwrap_or_else(|| self.tools_env.clone());
                let _ = reply.send(env);
            }
            Msg::Jobs { reply } => {
                let _ = reply.send(Background {
                    jobs: self.jobs.clone(),
                    secrets: self.secrets.clone(),
                });
            }
            Msg::GenerateImage {
                path,
                prompt,
                reply,
            } => {
                let env = self.tools_env.clone();
                let sink = self.sink.clone();
                tokio::spawn(async move {
                    let output = crate::tools::generate_image::for_user(&env, &path, &prompt).await;
                    if let Some(made) = &output.made {
                        sink.emit(SessionEvent::ImagesMade {
                            model: made.model.clone(),
                            images: made.images,
                            input_tokens: made.input_tokens,
                            output_tokens: made.output_tokens,
                        });
                    }
                    // Not for the model: a notice in the log only.
                    let result = if output.is_error {
                        Err(output.full)
                    } else {
                        sink.notice(output.full);
                        Ok(())
                    };
                    let _ = reply.send(result);
                });
            }
            Msg::Report { reply } => {
                let mut clients: Vec<ClientInfo> = self
                    .clients
                    .values()
                    .map(|c| ClientInfo {
                        name: c.outbox.name.clone(),
                        answers: c.answers,
                    })
                    .collect();
                clients.sort_by(|a, b| a.name.cmp(&b.name));
                let read = self.instructions.get();
                let (instructions, instructions_text) = if read.read {
                    (
                        crate::protocol::InstructionsStatus {
                            on: read.on,
                            files: read.files,
                            left_out: read.left_out,
                        },
                        Some(read.text),
                    )
                } else {
                    (
                        crate::protocol::InstructionsStatus {
                            on: read.on,
                            files: crate::events::last_instructions(&self.log),
                            left_out: Vec::new(),
                        },
                        None,
                    )
                };
                let _ = reply.send(Report {
                    info: self.info(),
                    stats: self.stats.clone(),
                    clients,
                    skills: self.skills.clone(),
                    background: self.jobs.infos(),
                    git: self.git.status(),
                    instructions,
                    instructions_text,
                });
            }
            Msg::Kill {
                reason,
                keep,
                reply,
            } => {
                if !keep {
                    // The files are about to go; nothing more to write.
                    self.store = None;
                }
                self.end(&reason, keep).await;
                let _ = reply.send(());
                return Flow::Stop;
            }
        }
        Flow::Go
    }

    /// Sets the model; a change goes into the log.
    fn set_model(&mut self, model: String, provider: Arc<dyn Provider>, config: Model) {
        // The same name may come with a reloaded configuration.
        self.model_handle.set(provider, config, model.clone());
        if model != self.meta.model {
            let from = std::mem::replace(&mut self.meta.model, model.clone());
            self.save_meta();
            self.publish(SessionEvent::ModelChanged { from, model });
        }
    }

    /// The agent's name; `build` when none was set.
    fn agent_name(&self) -> String {
        match &self.chosen {
            Some(chosen) => chosen.name.clone(),
            None => crate::config::DEFAULT_AGENT.to_owned(),
        }
    }

    fn info(&self) -> SessionInfo {
        let mut info = self.meta.info(
            self.id,
            self.state,
            self.queue.len(),
            self.questions.current().map(wire_question),
        );
        info.running = self
            .activity
            .clone()
            .map(|activity| crate::protocol::RunningInfo {
                turn_started: self.stats.turn.and_then(|t| t.started),
                activity,
            });
        info.git = self.git.info();
        info.background_running = self.jobs.running();
        info
    }

    fn attach(&mut self, outbox: Outbox, answers: bool, request: u64, since: Option<u64>) {
        // `since` beyond the last event: the client knows another log (the
        // server's numbers before a crash, another session), so all of it.
        let last = self.seqs.iter().flatten().max().copied().unwrap_or(0);
        let since = since.filter(|&since| since <= last);
        outbox.send_always(ServerMessage::Response {
            id: request,
            result: Outcome::Ok(Payload::Session {
                session: Box::new(self.info()),
                replay: Some(if since.is_some() {
                    Replay::Since
                } else {
                    Replay::Full
                }),
            }),
        });
        for (event, seq) in self.log.iter().zip(&self.seqs) {
            if let Some(since) = since
                && seq.is_none_or(|seq| seq <= since)
            {
                continue;
            }
            outbox.send_always(ServerMessage::Event {
                session: self.id,
                seq: *seq,
                replay: true,
                event: for_client(event, answers),
            });
        }
        self.clients.insert(outbox.id, Client { outbox, answers });
    }

    /// The watchers now.
    fn watchers(&self) -> Vec<Watcher> {
        crate::sync::lock(&self.watchers)
            .values()
            .cloned()
            .collect()
    }

    /// Sends a notice to every watcher.
    fn notify(&self, notice: &Notice) {
        for watcher in self.watchers() {
            watcher.outbox.send(ServerMessage::Notice {
                notice: notice.clone(),
            });
        }
    }

    /// Tells the watchers the session's state (RFC 0055).
    fn notify_state(&self) {
        self.notify(&self.state_notice());
    }

    fn state_notice(&self) -> Notice {
        Notice::SessionState {
            session: self.id,
            name: self.meta.name.clone(),
            state: self.state,
            labels: self.meta.labels.clone(),
        }
    }

    /// A question for a watcher: with its plain text, without choices for
    /// one that does not answer.
    fn question_notice(&self, question: &Question, answers: bool) -> Notice {
        let mut question = wire_question(question);
        if !answers {
            question.choices.clear();
        }
        Notice::QuestionOpened {
            session: self.id,
            question: Box::new(question),
        }
    }

    /// The next event number; reserves the next block in `session.json`
    /// first when it is used up, so a resume after a crash never gives a
    /// number twice (RFC 0055).
    fn take_seq(&mut self) -> u64 {
        let seq = self.next_seq;
        self.next_seq += 1;
        if seq > self.meta.seq_reserved {
            self.meta.seq_reserved = seq + store::SEQ_BLOCK - 1;
            self.write_meta();
        }
        seq
    }

    /// Adds an event to the log and sends it to every attached client.
    fn publish(&mut self, mut event: SessionEvent) {
        self.activity = activity::next(self.activity.as_deref(), &event);
        match &mut event {
            SessionEvent::State { state } => {
                self.state = *state;
                self.notify_state();
            }
            SessionEvent::Question(question) => {
                question.session = SessionRef {
                    name: self.meta.name.clone(),
                    workspace: self.meta.place.clone(),
                };
                self.questions.opened((**question).clone());
                for watcher in self.watchers() {
                    watcher.outbox.send(ServerMessage::Notice {
                        notice: self.question_notice(question, watcher.answers),
                    });
                }
            }
            SessionEvent::QuestionClosed { id, closed } => {
                if let Closed::Answered { connection, .. } = closed {
                    *connection = self.questions.answering(id);
                }
                self.questions.closed(id, closed);
                self.notify(&Notice::QuestionClosed {
                    session: self.id,
                    id: id.clone(),
                    closed: Box::new(closed.clone()),
                });
            }
            SessionEvent::ToolCall(call) if git::changes(&call.name, call.state) => {
                self.git.trigger(false);
            }
            SessionEvent::TurnEnd(_) => self.git.turn_ended(),
            SessionEvent::Compacted { messages, .. } => {
                let times = self.meta.compacted.map_or(0, |c| c.times);
                self.meta.compacted = Some(crate::protocol::CompactedInfo {
                    times: times + 1,
                    messages: *messages,
                    at: crate::clock::now_secs(),
                });
                self.save_meta();
                self.notify_state();
            }
            _ => {}
        }
        let seq = self.take_seq();
        for client in self.clients.values() {
            client.outbox.send(ServerMessage::Event {
                session: self.id,
                seq: Some(seq),
                replay: false,
                event: for_client(&event, client.answers),
            });
        }
        // First the event, then the meta: after a crash between the two, the
        // log has the count and the next resume sums it.
        let at = crate::clock::now_ms();
        self.stats.count(&event, Some(at));
        self.save_event(&event, at, seq);
        if matches!(event, SessionEvent::Usage { .. }) {
            self.meta.usage.count(&event);
            self.save_meta();
        }
        self.log.push(event);
        self.seqs.push(Some(seq));
    }

    /// Appends an event to the saved log. `ended` is never saved: a
    /// killed session's files are deleted, a stopped server's sessions
    /// are resumed.
    fn save_event(&mut self, event: &SessionEvent, at: u64, seq: u64) {
        if matches!(event, SessionEvent::Ended { .. }) {
            return;
        }
        let result = match &self.store {
            Some(store) => store.append_stamped(&store::Stamped {
                at: Some(at),
                seq: Some(seq),
                event: event.clone(),
            }),
            None => return,
        };
        self.saved(result);
    }

    /// Writes `session.json` with the current name, model, turns, queue and
    /// token totals, after a change: `updated` becomes now.
    fn save_meta(&mut self) {
        self.meta.updated = crate::clock::now_secs();
        self.write_meta();
    }

    /// Writes `session.json` as it is, `updated` kept: a server that stops
    /// changes no session, and `--continue` and the ages of the session
    /// list depend on it.
    fn write_meta(&mut self) {
        let Some(store) = &self.store else {
            return;
        };
        self.meta.queued = self
            .queue
            .iter()
            .map(|input| UserInput {
                text: match &self.secrets {
                    Some(secrets) => secrets.hide(&input.text),
                    None => input.text.clone(),
                },
                images: input.images.clone(),
                origin: input.origin.clone(),
            })
            .collect();
        // The images of queued messages are saved before the meta that
        // names them.
        for input in &self.queue {
            for numbered in &input.images {
                if let Err(e) = store.save_image(&numbered.image) {
                    tracing::warn!("cannot save an image: {e}");
                }
            }
        }
        let result = store.write_meta(&self.meta);
        self.saved(result);
    }

    fn saved(&mut self, result: Result<(), String>) {
        match result {
            Ok(()) => self.save_failed = false,
            Err(e) => self.save_failed(&e),
        }
    }

    /// Says once that saving fails; the session goes on in memory.
    fn save_failed(&mut self, error: &str) {
        tracing::error!(session = %self.meta.name, "cannot save: {error}");
        if std::mem::replace(&mut self.save_failed, true) {
            return;
        }
        let event = SessionEvent::Notice {
            text: format!("cannot save the session: {error}; it goes on in memory"),
        };
        // Not reserved: saving fails, so the numbers cannot be kept anyway.
        let seq = self.next_seq;
        self.next_seq += 1;
        for client in self.clients.values() {
            client.outbox.send(ServerMessage::Event {
                session: self.id,
                seq: Some(seq),
                replay: false,
                event: event.clone(),
            });
        }
        self.log.push(event);
        self.seqs.push(Some(seq));
    }

    fn handle_ask(&mut self, msg: AskMsg) {
        match msg {
            AskMsg::SaveFailed(e) => {
                if let Some(snapshots) = &self.snapshots {
                    snapshots.turn_off();
                }
                self.save_failed(&e);
            }
            AskMsg::Ask { question, reply } => self.questions.ask(question, reply),
            AskMsg::Rejected { question, message } => self.questions.rejected(&question, message),
        }
    }

    /// Starts a turn with the next queued message, if none runs; returns
    /// whether it did.
    fn next_turn(&mut self) -> bool {
        if self.turn.is_some() {
            return false;
        }
        let Some(mut agent) = self.agent.take() else {
            return false;
        };
        let Some(input) = self.queue.pop_front() else {
            self.agent = Some(agent);
            return false;
        };
        self.meta.turns += 1;
        self.save_meta();
        let snapshot = self.snapshot(&input);
        let cancel = CancellationToken::new();
        let sink = self.sink.clone();
        let asker = self.asker.clone();
        let token = cancel.clone();
        let join = tokio::spawn(async move {
            if let Some((snapshots, snapshot)) = snapshot {
                let begun = tokio::task::spawn_blocking(move || snapshots.begin(snapshot));
                if let Err(e) = begun.await {
                    tracing::error!("no snapshot of the turn: {e}");
                }
            }
            agent.run_turn(input, &sink, asker.as_ref(), token).await;
            agent
        });
        self.turn = Some(Turn { join, cancel });
        true
    }

    /// Starts `/compact` as a task, as a turn would run (RFC 0062); no
    /// turn is counted.
    fn compact(&mut self, hint: Option<String>) -> Result<(), String> {
        if self.turn.is_some() || self.state != State::Idle {
            return Err("a turn is running; cancel it first".to_owned());
        }
        let Some(mut agent) = self.agent.take() else {
            return Err("a turn is running; cancel it first".to_owned());
        };
        if !agent.can_compact() {
            self.agent = Some(agent);
            return Err("nothing to shorten yet".to_owned());
        }
        let cancel = CancellationToken::new();
        let sink = self.sink.clone();
        let token = cancel.clone();
        let join = tokio::spawn(async move {
            agent.compact_now(hint, &sink, token).await;
            agent
        });
        self.turn = Some(Turn { join, cancel });
        Ok(())
    }

    fn turn_done(&mut self, done: Result<Runner, JoinError>) -> Flow {
        self.drain_events();
        match done {
            Ok(agent) => {
                self.agent = Some(agent);
                self.next_turn();
                Flow::Go
            }
            Err(e) => {
                tracing::error!(session = %self.meta.name, "turn task failed: {e}");
                self.publish(SessionEvent::Error {
                    message: format!("the session failed: {}", join_error(&e)),
                });
                self.finish("failed");
                Flow::Stop
            }
        }
    }

    fn drain_events(&mut self) {
        while let Ok(event) = self.events.try_recv() {
            self.publish(event);
        }
    }

    /// Cancels a running turn, waits for it, and ends the session.
    async fn end(&mut self, reason: &str, keep: bool) {
        if let Some(turn) = self.turn.take() {
            if keep {
                self.cancel_reason.set("the server stopped");
            }
            turn.cancel.cancel();
            let done = turn.join.await;
            self.drain_events();
            if let Err(e) = done {
                tracing::error!(session = %self.meta.name, "turn task failed: {e}");
            }
        }
        // Background commands end with the session, also on a server stop.
        self.jobs.stop_all().await;
        if keep {
            self.write_meta();
        }
        self.finish(reason);
    }

    fn finish(&mut self, reason: &str) {
        self.questions.end(&gone());
        self.notify(&Notice::SessionEnded {
            session: self.id,
            name: self.meta.name.clone(),
            reason: reason.to_owned(),
        });
        self.publish(SessionEvent::Ended {
            reason: reason.to_owned(),
        });
        tracing::info!(session = %self.meta.name, reason, "session ended");
    }
}

/// The event as a client gets it: a question with its text (RFC 0055),
/// and without choices for clients that only watch.
fn for_client(event: &SessionEvent, answers: bool) -> SessionEvent {
    match event {
        SessionEvent::Question(question) => {
            let mut question = Box::new(wire_question(question));
            if !answers {
                question.choices.clear();
            }
            SessionEvent::Question(question)
        }
        other => other.clone(),
    }
}

/// A question as it goes on the wire: with `plain`, its text, which the
/// log does not keep (RFC 0055).
fn wire_question(question: &Question) -> Question {
    let mut question = question.clone();
    question.plain = crate::text::wire_text(&question);
    question
}

async fn join(turn: &mut Option<Turn>) -> Result<Runner, JoinError> {
    match turn {
        Some(turn) => (&mut turn.join).await,
        None => std::future::pending().await,
    }
}

fn join_error(e: &JoinError) -> String {
    if e.is_panic() {
        "internal error (panic); see the log".to_owned()
    } else {
        e.to_string()
    }
}

/// The error reply for a request to a session that has ended.
pub fn gone() -> ErrorReply {
    ErrorReply::new(ErrorCode::SessionEnded, GONE)
}

/// The error reply for an error of a [`SessionHandle`]: `session_ended`
/// when the session is gone, otherwise `failed`.
pub fn error(message: String) -> ErrorReply {
    if message == GONE {
        gone()
    } else {
        ErrorReply::failed(message)
    }
}
