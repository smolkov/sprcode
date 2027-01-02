//! Session events and questions: what the agent loop emits and asks,
//! and what sessions, the protocol and clients pass on (see `spec/agent-loop.md`,
//! "Events").

use std::fmt;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::mpsc;

mod question;

use crate::tools::Details;
use crate::tools::changes::Changes;

pub use question::{
    ASK_USER_CHOICES, Answer, AskCall, AskUser, CallInfo, Choice, Closed, LIMIT_CHOICES,
    LSP_START_CHOICES, Limit, PERMISSION_CHOICES, Permission, Question, QuestionKind, Reply,
    SessionRef, TurnInfo,
};

/// What a session is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Idle,
    Working,
    Waiting,
    /// Only in the session list: saved on disk, not loaded; any command
    /// that names it resumes it.
    Saved,
}

/// The state of a tool call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CallState {
    /// Streamed by the model, not checked yet.
    Pending,
    /// A permission question is open.
    Waiting,
    Running,
    Done,
    Error,
    Denied,
    Cancelled,
}

impl CallState {
    pub fn is_final(self) -> bool {
        matches!(
            self,
            CallState::Done | CallState::Error | CallState::Denied | CallState::Cancelled
        )
    }
}

/// The result of a tool call, as shown to the user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallResult {
    /// The whole result, up to 1 MiB.
    pub text: String,
    pub is_error: bool,
}

/// One change of a tool call.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolCallEvent {
    /// The call's id from the model.
    pub id: String,
    pub name: String,
    pub state: CallState,
    /// One line, once the call is prepared: `src/main.rs (lines 1–40)`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// `null` until the model has sent them.
    pub arguments: Value,
    /// New output of a running command.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
    /// Set in the final state.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<CallResult>,
    /// What the call does, as a permission question shows it: the diff of an
    /// edit, the command and its directory. Sent once the call is prepared.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<Box<Details>>,
    /// What a command changed in the workspace; only in its final state
    /// (RFC 0065).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changes: Option<Box<Changes>>,
}

/// Where a user message came from (RFC 0055); empty for one of
/// `sprcode run` and of an older `sprcode`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Origin {
    /// The connection that sent it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection: Option<u64>,
    /// The client's id that makes a retried `send` safe.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
}

/// How a turn ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EndReason {
    Done,
    Cancelled,
    Limit,
    Failed,
}

/// The end of a turn, with what it used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnEnd {
    pub reason: EndReason,
    pub requests: u32,
    pub tool_calls: u32,
    pub input_tokens: u64,
    pub output_tokens: u64,
    /// The part of `input_tokens` read from the prompt cache; missing in a
    /// log of an older `sprcode`.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub cache_read_tokens: u64,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

/// Why the conversation was shortened (RFC 0062).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompactReason {
    /// It neared the context window.
    Size,
    /// The provider said the request is too long.
    TooLong,
    /// `/compact`.
    User,
}

/// What a request was for, when not for the conversation itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UsagePurpose {
    /// The summary of a compaction (RFC 0062): its tokens count, its size
    /// is not the context's.
    Compaction,
}

/// The line for a `compacted` event: `conversation shortened: 161k → 24k
/// tokens`.
pub fn compacted_text(before: u64, after: u64) -> String {
    format!(
        "conversation shortened: {} → {} tokens",
        short_tokens(before),
        short_tokens(after)
    )
}

/// `161k`, `1.2M`, `950`.
fn short_tokens(n: u64) -> String {
    if n >= 1_000_000 {
        let tenths = n / 100_000;
        format!("{}.{}M", tenths / 10, tenths % 10)
    } else if n >= 1_000 {
        format!("{}k", n / 1_000)
    } else {
        n.to_string()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum SessionEvent {
    State {
        state: State,
    },
    UserMessage {
        text: String,
        /// The images of the message, without their bytes (RFC 0034).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        images: Vec<crate::image::Numbered>,
        /// Where it came from (RFC 0055).
        #[serde(flatten)]
        origin: Origin,
    },
    TextDelta {
        text: String,
    },
    /// The end of a text block, with its whole text.
    TextDone {
        text: String,
    },
    ToolCall(ToolCallEvent),
    Question(Box<Question>),
    QuestionClosed {
        id: String,
        #[serde(flatten)]
        closed: Closed,
    },
    Notice {
        text: String,
    },
    Usage {
        /// All input of the request, cached or not.
        input_tokens: u64,
        output_tokens: u64,
        /// The part of the input read from the prompt cache; missing in a
        /// log of an older `sprcode`.
        #[serde(default, skip_serializing_if = "is_zero")]
        cache_read_tokens: u64,
        /// The part of the input written to the prompt cache.
        #[serde(default, skip_serializing_if = "is_zero")]
        cache_write_tokens: u64,
        /// Input plus output tokens of the last request.
        context_tokens: u64,
        /// The `provider/model` of the request; empty in a log of an older
        /// `sprcode`.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        model: String,
        /// Not for the conversation: its size is not the context's
        /// (RFC 0062).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        purpose: Option<UsagePurpose>,
    },
    /// The conversation is being shortened (RFC 0062).
    Compacting {
        reason: CompactReason,
    },
    /// The conversation was shortened (RFC 0062): the model gets a summary
    /// in place of `messages` earlier messages. The history keeps them.
    Compacted {
        reason: CompactReason,
        /// Estimated tokens of the request before and after.
        before_tokens: u64,
        after_tokens: u64,
        /// How many messages are no longer sent.
        messages: u64,
        /// The summary the model wrote, secrets hidden.
        summary: String,
    },
    /// An image model made images (RFC 0047): `generate_image` or
    /// `/image-gen`. Not a request of the chat model, so not a `usage`.
    ImagesMade {
        /// `provider/model` of the image model.
        model: String,
        images: u64,
        #[serde(default, skip_serializing_if = "is_zero")]
        input_tokens: u64,
        #[serde(default, skip_serializing_if = "is_zero")]
        output_tokens: u64,
    },
    Error {
        message: String,
    },
    /// A model request failed and is tried again; `attempt` counts from 1.
    Retry {
        attempt: u32,
        max: u32,
        reason: String,
    },
    TurnEnd(TurnEnd),
    /// The session's model changed; applies from the next request.
    ModelChanged {
        /// The old `provider/model`; empty in a log of an older `sprcode`.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        from: String,
        /// `provider/model`.
        model: String,
    },
    /// The session's active skills changed (RFC 0023); applies from the
    /// next request. Added skills carry the text the session uses.
    SkillsChanged {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        added: Vec<crate::skills::Active>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        removed: Vec<String>,
    },
    /// The session's agent changed (RFC 0036); applies from the next
    /// turn. Carries the agent as read from its file then, so that resume
    /// and export keep it.
    AgentChanged {
        /// The agent before.
        from: String,
        agent: Box<crate::agents::Chosen>,
    },
    /// The project instructions changed since the last such event, or
    /// came for the first time (RFC 0038): before the first request of the
    /// turn that sends them. Names, sizes and hashes; never the text.
    Instructions {
        /// The files sent from now on, each marked how it changed.
        #[serde(default)]
        files: Vec<crate::context::instructions::FileInfo>,
        /// Files that went away.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        removed: Vec<String>,
    },
    /// The model's task list, whole; replaces the last one (RFC 0046).
    TodoChanged {
        items: Vec<crate::tools::todo::Task>,
    },
    /// The last turns were undone (RFC 0045): clients drop their entries.
    /// The log keeps them, before this.
    Undone {
        /// How many turns, of those not undone before.
        turns: u64,
        /// The number of the first of them.
        first: u64,
        /// The message of that turn.
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        images: Vec<crate::image::Numbered>,
        /// The size of the context before it.
        context_tokens: u64,
    },
    Renamed {
        name: String,
    },
    /// The session ended: `killed`, `server stopped`, `failed`.
    Ended {
        reason: String,
    },
    /// An event this client does not know (RFC 0055): a newer server's.
    /// Never in a saved log: loading one fails.
    #[serde(other)]
    Unknown,
}

/// The notice for a `retry` event: `retrying (2/3): rate limited`.
pub fn retry_text(attempt: u32, max: u32, reason: &str) -> String {
    format!("retrying ({attempt}/{max}): {reason}")
}

/// The line for an `undone` event: `undone: the last 2 turns`.
pub fn undone_text(turns: u64) -> String {
    match turns {
        1 => "undone: the last turn".to_owned(),
        n => format!("undone: the last {n} turns"),
    }
}

/// Where the loop sends its events. Sending never blocks for long; events
/// for a receiver that is gone are dropped.
#[derive(Clone)]
pub struct EventSink(Target);

#[derive(Clone)]
enum Target {
    Channel(mpsc::UnboundedSender<SessionEvent>),
    /// Called at once, in the loop's task: for output that must stay in
    /// order with what an asker writes (`sprcode run`).
    Call(Arc<dyn Fn(SessionEvent) + Send + Sync>),
}

impl fmt::Debug for EventSink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("EventSink")
    }
}

impl EventSink {
    pub fn channel() -> (EventSink, mpsc::UnboundedReceiver<SessionEvent>) {
        let (tx, rx) = mpsc::unbounded_channel();
        (EventSink(Target::Channel(tx)), rx)
    }

    /// Calls `f` for each event, as it is emitted. `f` must be quick.
    pub fn call(f: impl Fn(SessionEvent) + Send + Sync + 'static) -> EventSink {
        EventSink(Target::Call(Arc::new(f)))
    }

    pub fn emit(&self, event: SessionEvent) {
        match &self.0 {
            Target::Channel(tx) => {
                let _ = tx.send(event);
            }
            Target::Call(f) => f(event),
        }
    }

    pub fn notice(&self, text: impl Into<String>) {
        self.emit(SessionEvent::Notice { text: text.into() });
    }
}

/// The active skills a session log leaves.
pub fn active_skills(log: &[SessionEvent]) -> Vec<crate::skills::Active> {
    crate::skills::replay(log.iter().filter_map(|event| match event {
        SessionEvent::SkillsChanged { added, removed } => {
            Some((added.as_slice(), removed.as_slice()))
        }
        _ => None,
    }))
}

/// The agent a session log leaves: the last `agent_changed`; `None` for
/// `build`, also for a session of an older `sprcode`.
pub fn current_agent(log: &[SessionEvent]) -> Option<crate::agents::Chosen> {
    log.iter().rev().find_map(|event| match event {
        SessionEvent::AgentChanged { agent, .. } => Some((**agent).clone()),
        _ => None,
    })
}

/// The project instruction files a session log leaves: those of the last
/// `instructions` event.
pub fn last_instructions(log: &[SessionEvent]) -> Vec<crate::context::instructions::FileInfo> {
    log.iter()
        .rev()
        .find_map(|event| match event {
            SessionEvent::Instructions { files, .. } => Some(files.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

/// The task list a session log leaves: the last `todo_changed`.
pub fn last_tasks(log: &[SessionEvent]) -> Vec<crate::tools::todo::Task> {
    log.iter()
        .rev()
        .find_map(|event| match event {
            SessionEvent::TodoChanged { items } => Some(items.clone()),
            _ => None,
        })
        .unwrap_or_default()
}
