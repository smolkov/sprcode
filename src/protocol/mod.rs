//! Messages between clients and the server (see `spec/protocol.md`): one
//! JSON object per line over the Unix socket. The first
//! message in each direction is `hello` with the protocol version.

mod stats;
#[cfg(test)]
mod tests;
mod undo;

pub use stats::{
    AnswerCounts, ClientInfo, DayTokens, DirInfo, GitStatus, GlobalStats, GlobalTotals,
    InstructionsStatus, LimitsInfo, ModelStatus, ModelTotals, Range, RunningTurn, SessionCounts,
    SessionStatus, Stats, ToolCounts, TurnCounts,
};

pub use undo::{UndoByCommand, UndoFailure, UndoPlan};

use std::path::PathBuf;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::events::{Answer, Question, SessionEvent, State};

/// The protocol version; a new message or event kind needs a new one.
/// Programs released apart from `sprcode` speak a bridge version instead
/// (RFC 0055).
pub const VERSION: u32 = 26;

/// The bridge versions this server speaks (RFC 0055).
pub const BRIDGES: &[u32] = &[1];

/// The features this server has, for clients that check them instead of
/// the protocol version (RFC 0055).
pub const FEATURES: &[&str] = &[
    "seq",
    "client_id",
    "watch",
    "labels",
    "mcp",
    "instructions",
    "undo",
    "compact",
    "saved_rules",
    "undo_commands",
    "command_changes",
];

/// The longest message accepted, in bytes.
pub const MAX_LINE: usize = 16 << 20;

/// What kind of program a client is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClientKind {
    Tui,
    Chat,
    Cli,
    Bridge,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientHello {
    /// The exact protocol version; a bridge may leave it out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<u32>,
    /// The bridge version a `bridge` client speaks (RFC 0055).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bridge: Option<u32>,
    /// For a transport that checks it; ignored over the Unix socket.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth: Option<String>,
    pub kind: ClientKind,
    /// Shown as who answered a question: `tui pts/3`, `sprcode chat`.
    pub name: String,
    /// Whether it answers questions; clients that only watch get no
    /// choices.
    pub answers: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerHello {
    pub version: u32,
    /// The bridge versions it speaks; none from an older server.
    #[serde(default)]
    pub bridges: Vec<u32>,
    /// Its features (RFC 0055).
    #[serde(default)]
    pub features: Vec<String>,
    /// The number of this connection: the server's start time in
    /// milliseconds, plus one for each connection after the first.
    #[serde(default)]
    pub connection: u64,
    pub pid: u32,
    /// The OS user the server runs as (RFC 0052); `None` from an older
    /// server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<ServerUser>,
}

/// The OS user a server runs as: whose rights its tools have and whose home
/// `~` is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerUser {
    pub uid: u32,
    /// From `USER`, `LOGNAME` or the user database; not cleaned.
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMessage {
    Hello(ClientHello),
    /// Gets exactly one `response` with the same id.
    Request {
        id: u64,
        request: Request,
    },
}

/// An image sent with a message: the number of its placeholder and the
/// bytes in base64. The server checks the type and size itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Upload {
    pub number: u32,
    pub data: String,
}

impl Upload {
    pub fn of(numbered: &crate::image::Numbered) -> Upload {
        Upload {
            number: numbered.number,
            data: numbered.image.base64(),
        }
    }

    /// The image, checked; the error is for the user.
    pub fn image(&self) -> Result<crate::image::Numbered, String> {
        let bytes = crate::image::base64_decode(&self.data)
            .ok_or_else(|| format!("image #{}: not base64", self.number))?;
        let image = crate::image::Image::from_bytes(bytes)
            .map_err(|e| format!("image #{}: {e}", self.number))?;
        Ok(crate::image::Numbered {
            number: self.number,
            image,
        })
    }
}

/// Session commands. Sessions are named by their current name.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case")]
pub enum Request {
    New {
        /// Absolute path of the workspace.
        workspace: PathBuf,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        /// `provider/model` or the short form; `None` for `default_model`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
        /// Skills to turn on (RFC 0023).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        skills: Vec<String>,
        /// The agent (RFC 0036); `None` for `agents.default`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        agent: Option<String>,
        /// Labels a program finds its sessions by (RFC 0055): at most 8,
        /// each of `[a-z0-9._-]` and at most 32 characters.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        labels: Vec<String>,
    },
    List {
        /// Only the sessions with this label (RFC 0055).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
    },
    Kill {
        session: String,
    },
    Rename {
        session: String,
        name: String,
    },
    /// Answered with the session's info, then its event log and live
    /// events.
    Attach {
        session: String,
        /// Only the events after this number (RFC 0055).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        since: Option<u64>,
    },
    Detach {
        session: String,
    },
    Send {
        session: String,
        text: String,
        /// Images of the message, for its `[Image #N]` placeholders
        /// (RFC 0034).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        images: Vec<Upload>,
        /// The client's id of this message, 1 to 64 printable ASCII
        /// characters: a retry with the same id is not queued again
        /// (RFC 0055).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        client_id: Option<String>,
    },
    SetModel {
        session: String,
        model: String,
    },
    Cancel {
        session: String,
    },
    /// The skills found for a workspace, and with `session` its active
    /// ones (RFC 0023).
    Skills {
        workspace: PathBuf,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        session: Option<String>,
    },
    /// Sets a session's active skills: `names` is the whole list. Answered
    /// like `skills`.
    SetSkills {
        session: String,
        names: Vec<String>,
    },
    /// The agents found for a workspace, and with `session` its agent
    /// (RFC 0036).
    Agents {
        workspace: PathBuf,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        session: Option<String>,
    },
    /// Sets a session's agent; a saved session is resumed. Answered like
    /// `agents`.
    SetAgent {
        session: String,
        name: String,
    },
    /// Makes an image with the session's image model and writes it to
    /// `path` in its workspace (`/image-gen`, RFC 0047): the user asked,
    /// so there is no question; the workspace boundary and the deny rules
    /// hold. Answered with `done`; the log gets a notice.
    GenerateImage {
        session: String,
        path: String,
        prompt: String,
    },
    /// Answers the open question; the response says whether it counted.
    Answer {
        session: String,
        question: String,
        answer: Answer,
    },
    /// Writes a session, running or saved, to one file.
    Export {
        session: String,
        /// Absolute path of the file.
        path: PathBuf,
    },
    /// Adds a saved session from a file written by `export`.
    Import {
        /// Absolute path of the file.
        path: PathBuf,
        /// Default: the name in the file, made unique.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
    Status,
    /// The full status of a session, running or saved, with its statistics;
    /// a saved session is not resumed.
    SessionStatus {
        session: String,
    },
    /// Statistics over the logs of all saved sessions.
    GlobalStats {
        range: Range,
        /// The client's time zone, in seconds east of UTC: it sets the days.
        #[serde(default)]
        offset: i64,
    },
    /// The models of the server's configuration. With `workspace`, the
    /// default is the one new sessions there get: its project file counts.
    Models {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        workspace: Option<PathBuf>,
    },
    /// The language servers the server runs (RFC 0019).
    LspStatus,
    /// Stops a language server and starts it again; it forgets its crashes.
    LspRestart {
        name: String,
        /// Absolute path of its project root.
        root: PathBuf,
    },
    /// Stops a language server; it starts again when the model uses it.
    LspStop {
        name: String,
        root: PathBuf,
    },
    /// The MCP servers of the user file and their processes (RFC 0057).
    McpStatus,
    /// Stops all processes of an MCP server and starts them again; they
    /// forget their exits.
    McpRestart {
        name: String,
    },
    /// Stops all processes of an MCP server; they start again when a
    /// session needs them.
    McpStop {
        name: String,
    },
    /// Stops a background command of a running session (RFC 0046).
    StopCommand {
        session: String,
        id: String,
    },
    /// The background commands of a running session (RFC 0056).
    Background {
        session: String,
        /// The command to say all about.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        /// With all its kept output, not only the end.
        #[serde(default, skip_serializing_if = "is_false")]
        full: bool,
    },
    /// The project instructions a running session sent at its last turn
    /// (RFC 0038).
    Instructions {
        session: String,
    },
    /// The permission rules in effect for a session, in the order they win
    /// (RFC 0064). Answered with `permissions`; a saved session is resumed.
    Permissions {
        session: String,
    },
    /// Removes a saved rule of the session's workspace, or the one for
    /// every workspace (RFC 0064). Answered like `permissions`.
    RemoveSavedRule {
        session: String,
        rule: String,
        scope: crate::permissions::Scope,
    },
    /// Shortens the conversation of an idle session (RFC 0062): the model
    /// gets a summary in place of the earlier messages. Answered with
    /// `done` once it starts; `compacted` or a notice follows.
    Compact {
        session: String,
        /// What the summary should keep.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hint: Option<String>,
    },
    /// What undoing the last turns would do (RFC 0045). Answered with
    /// `undo_plan`; nothing is changed.
    UndoPlan {
        session: String,
        #[serde(default = "one", skip_serializing_if = "is_one")]
        turns: u64,
    },
    /// Does what a plan says. Answered with `undone`, or with a new
    /// `undo_plan` that is `stale` when something changed since.
    UndoApply {
        session: String,
        /// The `id` of the plan.
        plan: String,
    },
    /// Starts or stops the server-wide notices of all sessions' states and
    /// questions (RFC 0055). Turning it on first sends the whole state;
    /// the response comes after it.
    Watch {
        on: bool,
    },
    /// Stops the server; running sessions stop and stay saved.
    Stop,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMessage {
    Hello(ServerHello),
    Response {
        id: u64,
        result: Outcome,
    },
    /// An event of an attached session.
    Event {
        /// The session's id (names can change).
        session: u64,
        /// The event's number in its session, rising (RFC 0055); `None` for
        /// the `text_delta` made up before a saved `text_done`, and from an
        /// older server.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seq: Option<u64>,
        /// Part of the log sent on attach, not a live event.
        #[serde(default, skip_serializing_if = "is_false")]
        replay: bool,
        #[serde(deserialize_with = "lenient")]
        event: SessionEvent,
    },
    Notice {
        #[serde(deserialize_with = "lenient")]
        notice: Notice,
    },
    /// The connection cannot go on, e.g. a version mismatch.
    Error {
        message: String,
        /// `unsupported`, `version`, `invalid` or `lagging` (RFC 0055);
        /// `failed` from an older server.
        #[serde(default)]
        code: ErrorCode,
    },
    /// A message this client does not know (RFC 0055): a newer server's.
    #[serde(other)]
    Unknown,
}

/// A value that has a place for what a reader does not know (RFC 0055).
pub trait HasUnknown {
    fn unknown() -> Self;
}

impl HasUnknown for SessionEvent {
    fn unknown() -> Self {
        SessionEvent::Unknown
    }
}

impl HasUnknown for Notice {
    fn unknown() -> Self {
        Notice::Unknown
    }
}

impl HasUnknown for Payload {
    fn unknown() -> Self {
        Payload::Unknown
    }
}

/// Reads a value from the wire; one that does not parse, also because a
/// value nested in it is not known, is `Unknown` as a whole (RFC 0055).
fn lenient<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: DeserializeOwned + HasUnknown,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).unwrap_or_else(|e| {
        tracing::debug!("unknown value from the server: {e}");
        T::unknown()
    }))
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

fn one() -> u64 {
    1
}

fn is_one(n: &u64) -> bool {
    *n == 1
}

fn is_false(b: &bool) -> bool {
    !b
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    #[serde(deserialize_with = "lenient")]
    Ok(Payload),
    Error(ErrorReply),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorReply {
    /// For people; may change. Programs read `code`.
    pub message: String,
    /// The request itself was wrong (unknown model, bad name, invalid
    /// configuration): exit `2`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub usage: bool,
    /// What went wrong (RFC 0055); `failed` from an older server.
    #[serde(default)]
    pub code: ErrorCode,
}

/// What went wrong, for programs (RFC 0055): the codes of an error reply
/// and of the `error` that closes a connection. A code a client does not
/// know reads as `failed`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// The request is wrong: a bad name, an unknown model, agent or skill.
    Usage,
    /// The configuration is not valid.
    Config,
    /// An unknown command or bridge version.
    Unsupported,
    UnknownSession,
    SessionEnded,
    NameTaken,
    /// The question is not open, or closed without an answer.
    UnknownQuestion,
    /// Another client answered first.
    AlreadyAnswered,
    /// The question does not accept the answer; it stays open.
    InvalidAnswer,
    /// `error` only: the client's exact protocol version differs.
    Version,
    /// `error` only: a message that cannot be read, a second `hello`.
    Invalid,
    /// `error` only: the client fell too far behind and is closed.
    Lagging,
    /// Everything else.
    #[default]
    #[serde(other)]
    Failed,
}

impl Payload {
    /// `done`, the answer to most requests.
    pub const fn done() -> Payload {
        Payload::Done { duplicate: false }
    }
}

impl ErrorReply {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> ErrorReply {
        ErrorReply {
            message: message.into(),
            usage: matches!(code, ErrorCode::Usage | ErrorCode::Config),
            code,
        }
    }

    pub fn failed(message: impl Into<String>) -> ErrorReply {
        ErrorReply::new(ErrorCode::Failed, message)
    }

    pub fn usage(message: impl Into<String>) -> ErrorReply {
        ErrorReply::new(ErrorCode::Usage, message)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Payload {
    Done {
        /// After `send` with a `client_id` the session already had: nothing
        /// was queued (RFC 0055).
        #[serde(default, skip_serializing_if = "is_false")]
        duplicate: bool,
    },
    Session {
        session: Box<SessionInfo>,
        /// After `attach`: whether the log follows from `since` or whole
        /// (RFC 0055).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        replay: Option<Replay>,
    },
    Sessions {
        sessions: Vec<SessionInfo>,
    },
    /// After `import`: the session, and what of the file was left out: its
    /// session rules (RFC 0035), the names of its active skills and the
    /// number of its queued messages (RFC 0048).
    Imported {
        session: Box<SessionInfo>,
        dropped_rules: Vec<String>,
        #[serde(default)]
        dropped_skills: Vec<String>,
        #[serde(default)]
        dropped_queued: usize,
        /// `allow` rules and tool defaults of its agent left out (RFC 0036).
        #[serde(default)]
        dropped_agent_rules: usize,
    },
    Status(Status),
    SessionStatus {
        status: Box<SessionStatus>,
    },
    GlobalStats {
        stats: Box<GlobalStats>,
    },
    /// After `background` (RFC 0056).
    Background(Box<BackgroundInfo>),
    /// After `instructions` (RFC 0038).
    Instructions {
        /// The text the model got at the last turn, secrets hidden; `None`
        /// before the first turn since the session was loaded.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        files: Vec<crate::context::instructions::FileInfo>,
    },
    /// After `permissions` and `remove_saved_rule` (RFC 0064).
    Permissions(Box<PermissionsInfo>),
    /// After `undo_plan`, and after an `undo_apply` that came too late.
    UndoPlan(Box<UndoPlan>),
    /// After `undo_apply`: the message of the first undone turn.
    Undone {
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        images: Vec<Upload>,
        /// What was not put back.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        failed: Vec<UndoFailure>,
    },
    /// The language servers, after `lsp_status`, `lsp_restart`, `lsp_stop`.
    Lsp {
        servers: Vec<LspServerInfo>,
    },
    /// The MCP servers, after `mcp_status`, `mcp_restart`, `mcp_stop`.
    Mcp {
        servers: Vec<McpServerInfo>,
        /// Processes that did not start again after `mcp_restart`.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        errors: Vec<String>,
    },
    /// After `skills` and `set_skills`.
    Skills(Box<SkillsInfo>),
    /// After `agents` and `set_agent` (RFC 0036).
    Agents(Box<AgentsInfo>),
    Models {
        models: Vec<ModelInfo>,
        /// The user config file the server reads.
        config: PathBuf,
        /// What sets the default: the user file, the project file of the
        /// workspace asked about, or `SPRCODE_MODEL`.
        #[serde(default)]
        default_from: DefaultFrom,
    },
    /// A payload this client does not know (RFC 0055).
    #[serde(other)]
    Unknown,
}

/// What follows the response to `attach` (RFC 0055).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Replay {
    /// The events after `since`.
    Since,
    /// The whole log: no `since`, or one beyond the last event.
    Full,
}

/// Where the default model comes from; see `config::DefaultFrom`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DefaultFrom {
    #[default]
    User,
    Project,
    Env,
}

impl From<crate::config::DefaultFrom> for DefaultFrom {
    fn from(from: crate::config::DefaultFrom) -> DefaultFrom {
        match from {
            crate::config::DefaultFrom::User => DefaultFrom::User,
            crate::config::DefaultFrom::Project => DefaultFrom::Project,
            crate::config::DefaultFrom::Env => DefaultFrom::Env,
        }
    }
}

/// The background commands of a session (RFC 0056).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackgroundInfo {
    /// Running and ended, in the order they were started.
    pub commands: Vec<crate::tools::jobs::JobInfo>,
    /// The command asked for; `None` when it is not kept any more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<crate::tools::jobs::JobDetails>,
    /// The server's clock, in milliseconds since 1970, for durations.
    pub now: u64,
}

/// A language server as `/lsp` shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LspServerInfo {
    pub name: String,
    /// Absolute.
    pub root: PathBuf,
    /// `starting`, `indexing`, `ready`, `stopped`, `failed`.
    pub state: String,
    /// While indexing, the last percentage the server gave.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub percent: Option<u32>,
    /// Why it failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The sessions that used it, by name.
    pub sessions: Vec<String>,
    /// The last lines of its standard error, oldest first.
    pub stderr: Vec<String>,
}

impl LspServerInfo {
    /// `ready`, `indexing 42 %`, `failed: no Cargo.toml`.
    pub fn state_text(&self) -> String {
        match (self.state.as_str(), self.percent, &self.reason) {
            ("indexing", Some(p), _) => format!("indexing {p} %"),
            ("failed", _, Some(reason)) => format!("failed: {reason}"),
            (state, ..) => state.to_owned(),
        }
    }
}

/// An MCP server process as `sprcode mcp` shows it, or a server of the
/// user file without a process (RFC 0057). Text from the server is safe
/// for a terminal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpServerInfo {
    pub name: String,
    /// The workspace of the process; absent for a server without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<PathBuf>,
    /// `stopped`, `starting`, `ready`, `failed`.
    pub state: String,
    /// Why it failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The sessions that used it, by name.
    #[serde(default)]
    pub sessions: Vec<String>,
    /// The names of the tools offered.
    #[serde(default)]
    pub tools: Vec<String>,
    /// Tools not offered, and why.
    #[serde(default)]
    pub left_out: Vec<McpLeftOut>,
    /// The last lines of its standard error, oldest first.
    #[serde(default)]
    pub stderr: Vec<String>,
}

/// A tool an MCP server lists but `sprcode` does not offer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpLeftOut {
    pub name: String,
    pub reason: String,
}

impl McpServerInfo {
    /// `ready`, `failed: no config`.
    pub fn state_text(&self) -> String {
        match (self.state.as_str(), &self.reason) {
            ("failed", Some(reason)) => format!("failed: {reason}"),
            (state, _) => state.to_owned(),
        }
    }
}

/// The skills of a workspace, and of a session (RFC 0023).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillsInfo {
    /// In order of priority.
    pub skills: Vec<SkillInfo>,
    /// The directories searched, in order of priority.
    pub dirs: Vec<PathBuf>,
    /// Skipped files, directories that cannot be read.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    /// The session's active skills, in the order turned on.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub active: Vec<ActiveSkill>,
    /// The server's home directory, to show paths as `~/…`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub home: Option<PathBuf>,
}

/// The agents found for a workspace (RFC 0036).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AgentsInfo {
    /// In order of priority, the shadowed ones too.
    pub agents: Vec<AgentInfo>,
    /// The directories searched, in order of priority.
    pub dirs: Vec<PathBuf>,
    /// Skipped files and keys left out, one line each.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    /// The session's agent, when a session was named.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current: Option<CurrentAgent>,
    /// The server's home directory, to show paths as `~/…`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub home: Option<PathBuf>,
}

/// An agent found, or built in.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentInfo {
    pub name: String,
    pub description: String,
    pub mode: crate::agents::Mode,
    pub source: crate::agents::Source,
    /// `None` when built in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<PathBuf>,
    /// `provider/model`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Tools not offered.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<String>,
    /// Tool defaults and rules as text: `run_command = ask`,
    /// `deny edit(**)`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub hidden: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub widens: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub replaces_builtin: bool,
    /// Where the agent of the same name that wins is, or `built-in`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadowed_by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

/// The agent of a session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CurrentAgent {
    pub name: String,
    pub source: crate::agents::Source,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<PathBuf>,
    /// Its file has other instructions or rules now than the session uses.
    #[serde(default, skip_serializing_if = "is_false")]
    pub changed_on_disk: bool,
    /// Not found any more under its name where it was.
    #[serde(default, skip_serializing_if = "is_false")]
    pub missing: bool,
}

impl AgentsInfo {
    /// The round of `Shift-Tab`, as `Found::round` makes it: the built-in
    /// agents first, then the found ones; not shadowed, not subagents, not
    /// hidden.
    pub fn round(&self) -> Vec<&str> {
        let listed = |a: &&AgentInfo| {
            a.shadowed_by.is_none() && a.mode != crate::agents::Mode::Subagent && !a.hidden
        };
        let builtin = |a: &&AgentInfo| a.source == crate::agents::Source::BuiltIn;
        let first = self.agents.iter().filter(listed).filter(builtin);
        let rest = self.agents.iter().filter(listed).filter(|a| !builtin(a));
        first.chain(rest).map(|a| a.name.as_str()).collect()
    }

    /// The agent after `current` in [`AgentsInfo::round`], round the end;
    /// the first one when `current` is not in it. `None` without agents.
    pub fn next_after(&self, current: &str) -> Option<&str> {
        let round = self.round();
        let next = match round.iter().position(|n| *n == current) {
            Some(at) => round.get(at + 1).or(round.first()),
            None => round.first(),
        };
        next.copied()
    }

    /// The agent of that name that can be set: not shadowed, not a
    /// subagent. Hidden ones count.
    pub fn get(&self, name: &str) -> Option<&AgentInfo> {
        self.agents.iter().find(|a| {
            a.name == name && a.shadowed_by.is_none() && a.mode != crate::agents::Mode::Subagent
        })
    }

    /// The answer for `found`, with the session's agent when there is one
    /// (`None` in `current`: no session named; `Some(None)`: `build`).
    pub fn new(
        found: &crate::agents::Found,
        current: Option<Option<&crate::agents::Chosen>>,
        home: Option<&std::path::Path>,
    ) -> AgentsInfo {
        let agents = found
            .agents
            .iter()
            .map(|a| {
                let defaults = a
                    .defaults
                    .iter()
                    .map(|(tool, action)| format!("{} = {action}", tool.name()));
                AgentInfo {
                    name: a.name.clone(),
                    description: a.description.clone(),
                    mode: a.mode,
                    source: a.source,
                    file: a.file.clone(),
                    model: a.model.as_ref().map(ToString::to_string),
                    tools: a.tools_off.clone(),
                    rules: defaults
                        .chain(a.rules.iter().map(ToString::to_string))
                        .collect(),
                    hidden: a.hidden,
                    widens: a.widens,
                    replaces_builtin: a.replaces_builtin,
                    shadowed_by: a.shadowed_by.clone(),
                    color: a.color.clone(),
                }
            })
            .collect();
        let current = current.map(|chosen| {
            let build = crate::agents::Chosen::build();
            let chosen = chosen.unwrap_or(&build);
            let now = found.get(&chosen.name);
            let same_place = now.is_some_and(|a| a.file == chosen.file);
            CurrentAgent {
                name: chosen.name.clone(),
                source: chosen.source,
                file: chosen.file.clone(),
                changed_on_disk: same_place
                    && now.is_some_and(|a| {
                        let mut fresh = a.chosen();
                        fresh.imported = chosen.imported;
                        &fresh != chosen
                    }),
                missing: !same_place,
            }
        });
        AgentsInfo {
            agents,
            dirs: found.dirs.iter().map(|d| d.path.clone()).collect(),
            warnings: found.all_warnings(),
            current,
            home: home.map(std::path::Path::to_path_buf),
        }
    }
}

/// A skill found on disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillInfo {
    pub name: String,
    pub description: String,
    pub dir: PathBuf,
    pub source: crate::skills::Source,
    /// The directory of the skill of the same name that wins.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadowed_by: Option<PathBuf>,
}

/// An active skill of a session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveSkill {
    pub name: String,
    pub dir: PathBuf,
    /// Estimated tokens of its text.
    pub tokens: u64,
    /// Its `SKILL.md` has other instructions now than the session uses.
    #[serde(default, skip_serializing_if = "is_false")]
    pub changed_on_disk: bool,
    /// Not found any more where it was.
    #[serde(default, skip_serializing_if = "is_false")]
    pub missing: bool,
}

impl SkillsInfo {
    /// The answer for `found` and a session's active skills.
    pub fn new(
        found: &crate::skills::Found,
        active: &[crate::skills::Active],
        home: Option<&std::path::Path>,
    ) -> SkillsInfo {
        SkillsInfo {
            home: home.map(std::path::Path::to_path_buf),
            skills: found
                .skills
                .iter()
                .map(|s| SkillInfo {
                    name: s.name.clone(),
                    description: s.description.clone(),
                    dir: s.dir.clone(),
                    source: s.source,
                    shadowed_by: s.shadowed_by.clone(),
                })
                .collect(),
            dirs: found.dirs.iter().map(|d| d.path.clone()).collect(),
            warnings: found.warnings.clone(),
            active: active
                .iter()
                .map(|a| ActiveSkill {
                    name: a.name.clone(),
                    dir: a.dir.clone(),
                    tokens: a.tokens(),
                    changed_on_disk: found.changed_on_disk(a),
                    missing: found.missing(a),
                })
                .collect(),
        }
    }

    /// The names that can be turned on: found and not shadowed.
    pub fn names(&self) -> Vec<&str> {
        self.skills
            .iter()
            .filter(|s| s.shadowed_by.is_none())
            .map(|s| s.name.as_str())
            .collect()
    }
}

/// A configured model, in config order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelInfo {
    /// `provider/model`.
    pub model: String,
    pub provider: String,
    pub name: String,
    pub id: String,
    pub context_window: u64,
    pub default: bool,
    /// The key's status as in `sprcode models --json`; `api_key_cmd` is not run.
    pub key: String,
}

/// Tokens a session has used, summed over its requests from `usage` events
/// (see `spec/sessions.md`, "Persistence"). Input counts the history again with
/// each request, so this is neither the context size nor a bill.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenTotals {
    pub input_tokens: u64,
    pub output_tokens: u64,
    /// The part of the input read from the prompt cache.
    #[serde(default)]
    pub cache_read_tokens: u64,
}

impl TokenTotals {
    /// Adds a `usage` event; other events change nothing.
    pub fn count(&mut self, event: &SessionEvent) {
        if let SessionEvent::Usage {
            input_tokens,
            output_tokens,
            cache_read_tokens,
            ..
        } = event
        {
            self.input_tokens = self.input_tokens.saturating_add(*input_tokens);
            self.output_tokens = self.output_tokens.saturating_add(*output_tokens);
            self.cache_read_tokens = self.cache_read_tokens.saturating_add(*cache_read_tokens);
        }
    }

    /// The sum over a session's log.
    pub fn of_log(log: &[SessionEvent]) -> TokenTotals {
        let mut totals = TokenTotals::default();
        for event in log {
            totals.count(event);
        }
        totals
    }
}

/// A session as `sprcode ls` and the session list show it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionInfo {
    pub id: u64,
    pub name: String,
    /// As shown: `~/ws/rust/sprcode`.
    pub workspace: String,
    pub path: PathBuf,
    /// `provider/model`.
    pub model: String,
    pub state: State,
    /// Seconds since 1970.
    pub created: u64,
    /// Seconds since 1970 at the last change; `0` from an older server.
    #[serde(default)]
    pub updated: u64,
    /// Turns started so far.
    #[serde(default)]
    pub turns: u64,
    /// Messages waiting for the running turn to end.
    pub queued: usize,
    /// The open question, if the session waits.
    pub question: Option<Question>,
    pub usage: TokenTotals,
    /// The scratch directory (RFC 0029), when it exists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tmp: Option<PathBuf>,
    /// The session's agent (RFC 0036); empty from an older server.
    #[serde(default)]
    pub agent: String,
    /// What a session in a turn does now (RFC 0036); `None` when idle or
    /// saved, and from an older server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub running: Option<RunningInfo>,
    /// The git state of the workspace (RFC 0050); `None` for a saved
    /// session, outside a repository, with `[tui] git = false`, and from an
    /// older server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git: Option<GitInfo>,
    /// Background commands that run now (RFC 0056); 0 for a saved session.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub background_running: usize,
    /// The labels it was created with (RFC 0055).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<String>,
    /// The conversation was shortened (RFC 0062); `None` when not, and from
    /// an older server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compacted: Option<CompactedInfo>,
}

/// How a session's conversation was shortened (RFC 0062).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompactedInfo {
    /// How many times.
    pub times: u32,
    /// Messages the model no longer gets.
    pub messages: u64,
    /// Seconds since 1970 of the last one; `0` when not known.
    #[serde(default)]
    pub at: u64,
}

impl CompactedInfo {
    /// `shortened 2× (182 messages)`.
    pub fn text(&self) -> String {
        let times = if self.times == 1 {
            String::new()
        } else {
            format!(" {}×", self.times)
        };
        let what = if self.messages == 1 {
            "message"
        } else {
            "messages"
        };
        format!("shortened{times} ({} {what} not sent)", self.messages)
    }
}

/// The git state of a session's workspace (RFC 0050).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitInfo {
    /// The branch, or the short commit when `detached`; cleaned of control
    /// characters, not cut.
    pub branch: String,
    #[serde(default)]
    pub detached: bool,
    /// Commits ahead of and behind the upstream, as last fetched; `None`
    /// without an upstream.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ahead: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub behind: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation: Option<GitOperation>,
}

/// An operation in progress in the repository.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GitOperation {
    Merge,
    Rebase,
    CherryPick,
    Revert,
    Bisect,
}

impl GitOperation {
    pub fn name(self) -> &'static str {
        match self {
            GitOperation::Merge => "merge",
            GitOperation::Rebase => "rebase",
            GitOperation::CherryPick => "cherry-pick",
            GitOperation::Revert => "revert",
            GitOperation::Bisect => "bisect",
        }
    }
}

/// What a session in a turn does now, for the Running tab of the agent
/// box (RFC 0036).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunningInfo {
    /// When the turn started, in milliseconds since 1970; `None` when the
    /// log has no time for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_started: Option<u64>,
    /// `thinking`, `writing`, `retrying (2/3)` or the running tool with its
    /// summary: `read_file src/io.c`. An open question is in `question`.
    pub activity: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    pub pid: u32,
    /// Running and saved.
    pub sessions: usize,
    /// Loaded in the server.
    pub running: usize,
    /// Working or waiting for an answer.
    pub busy: usize,
    pub clients: usize,
    /// Version of the server binary.
    pub version: String,
}

/// Server-wide news for every client.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Notice {
    /// The user config file changed and was loaded.
    ConfigReloaded,
    /// The user config file changed but is invalid; the previous one stays.
    ConfigRejected {
        errors: Vec<String>,
    },
    SessionCreated {
        session: Box<SessionInfo>,
    },
    Stopping,
    /// For a watcher (RFC 0055): a session's state now; it replaces what
    /// the client knew of it.
    SessionState {
        /// The session's id.
        session: u64,
        name: String,
        state: State,
        #[serde(default)]
        labels: Vec<String>,
    },
    /// For a watcher: a question opened, as in the `question` event.
    QuestionOpened {
        session: u64,
        question: Box<Question>,
    },
    /// For a watcher: a question closed, as in the `question_closed` event.
    QuestionClosed {
        session: u64,
        id: String,
        #[serde(flatten)]
        closed: Box<crate::events::Closed>,
    },
    /// For a watcher: a running session ended (`killed`, `failed`,
    /// `server stopped`).
    SessionEnded {
        session: u64,
        name: String,
        reason: String,
    },
    /// A notice this client does not know (RFC 0055).
    #[serde(other)]
    Unknown,
}

/// Why reading a message failed.
#[derive(Debug, thiserror::Error)]
pub enum ReadError {
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("message longer than {} MiB", MAX_LINE >> 20)]
    TooLong,
    #[error("invalid message: {0}")]
    Json(#[from] serde_json::Error),
}

/// Reads the next message; `None` at the end of the stream. Empty lines are
/// skipped.
pub async fn read<T, R>(reader: &mut R) -> Result<Option<T>, ReadError>
where
    T: DeserializeOwned,
    R: AsyncBufRead + Unpin,
{
    let mut line = Vec::new();
    loop {
        line.clear();
        let limit = u64::try_from(MAX_LINE).unwrap_or(u64::MAX) + 1;
        let n = (&mut *reader)
            .take(limit)
            .read_until(b'\n', &mut line)
            .await?;
        if n == 0 {
            return Ok(None);
        }
        if line.last() != Some(&b'\n') && line.len() > MAX_LINE {
            return Err(ReadError::TooLong);
        }
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        return Ok(Some(serde_json::from_slice(&line)?));
    }
}

/// The commands of [`Request`], as written in a request. A command not in
/// it is `unsupported`; one in it with wrong fields is `usage` (RFC 0055).
pub const COMMANDS: &[&str] = &[
    "new",
    "list",
    "kill",
    "rename",
    "attach",
    "detach",
    "send",
    "set_model",
    "cancel",
    "skills",
    "set_skills",
    "agents",
    "set_agent",
    "generate_image",
    "answer",
    "export",
    "import",
    "status",
    "session_status",
    "global_stats",
    "models",
    "lsp_status",
    "lsp_restart",
    "lsp_stop",
    "mcp_status",
    "mcp_restart",
    "mcp_stop",
    "stop_command",
    "undo_plan",
    "undo_apply",
    "compact",
    "background",
    "instructions",
    "permissions",
    "remove_saved_rule",
    "watch",
    "stop",
];

/// The permission rules in effect for a session (RFC 0064).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermissionsInfo {
    /// The session's workspace.
    pub workspace: PathBuf,
    /// `deny`, `ask`, `allow`, then the tool defaults.
    pub rules: Vec<RuleInfo>,
    /// The file of saved rules; `None` with `saved = false`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_file: Option<PathBuf>,
    /// Why no saved rule is used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_error: Option<String>,
    /// Why single saved rules are left out.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub left_out: Vec<String>,
}

/// One rule in effect, or a tool's default.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleInfo {
    pub action: crate::config::Action,
    /// `run_command(cargo test)`; for a default, the tool's name.
    pub rule: String,
    /// `config.toml:31`, `agent plan`, `session`, `saved (workspace)`,
    /// `built-in`, `default`.
    pub source: String,
    /// The file to change for a rule of a file or an agent file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<PathBuf>,
    /// Patterns it does not hold for.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub except: Vec<String>,
    /// For a saved rule: its scope and date.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved: Option<SavedRuleInfo>,
}

/// A saved rule's scope and the date it was saved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedRuleInfo {
    pub scope: crate::permissions::Scope,
    pub added: String,
}

/// What the server makes of a message from a client after its `hello`
/// (RFC 0055, "Skipping the unknown").
#[derive(Debug, Clone, PartialEq)]
pub enum Incoming {
    Hello,
    Request {
        id: u64,
        request: Box<Request>,
    },
    /// A request that cannot be handled: answered with this error.
    Refused {
        id: u64,
        error: ErrorReply,
    },
    /// A message of a type the server does not know: logged, not answered.
    Ignored(String),
}

/// Sorts a message from a client. `Err` for one the connection cannot go
/// on after: not an object with a `type`, a request without an id.
pub fn incoming(value: serde_json::Value) -> Result<Incoming, String> {
    let kind = value
        .get("type")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| "a message must be a JSON object with a `type`".to_owned())?;
    match kind {
        "hello" => Ok(Incoming::Hello),
        "request" => {
            let id = value
                .get("id")
                .and_then(serde_json::Value::as_u64)
                .ok_or_else(|| "a request needs an `id`".to_owned())?;
            let request = value.get("request").cloned().unwrap_or_default();
            let refused = |code, message: String| {
                Ok(Incoming::Refused {
                    id,
                    error: ErrorReply::new(code, message),
                })
            };
            let Some(command) = request.get("command").and_then(serde_json::Value::as_str) else {
                return refused(ErrorCode::Usage, "a request needs a `command`".to_owned());
            };
            if !COMMANDS.contains(&command) {
                return refused(
                    ErrorCode::Unsupported,
                    format!("unknown command `{command}`"),
                );
            }
            let command = command.to_owned();
            match serde_json::from_value(request) {
                Ok(request) => Ok(Incoming::Request {
                    id,
                    request: Box::new(request),
                }),
                Err(e) => refused(
                    ErrorCode::Usage,
                    format!("invalid `{command}` request: {e}"),
                ),
            }
        }
        other => Ok(Incoming::Ignored(other.to_owned())),
    }
}

/// Reads the next message from the server; one that is JSON but does not
/// parse is [`ServerMessage::Unknown`] (RFC 0055). `None` at the end of the
/// stream.
pub async fn read_server<R>(reader: &mut R) -> Result<Option<ServerMessage>, ReadError>
where
    R: AsyncBufRead + Unpin,
{
    let Some(value) = read::<serde_json::Value, _>(reader).await? else {
        return Ok(None);
    };
    Ok(Some(server_message(value)))
}

/// A message from the server; [`ServerMessage::Unknown`] if it does not
/// parse.
pub fn server_message(value: serde_json::Value) -> ServerMessage {
    serde_json::from_value(value).unwrap_or_else(|e| {
        tracing::debug!("unknown message from the server: {e}");
        ServerMessage::Unknown
    })
}

/// Writes one message and its newline.
pub async fn write<T, W>(writer: &mut W, message: &T) -> std::io::Result<()>
where
    T: Serialize,
    W: AsyncWrite + Unpin,
{
    let mut line = serde_json::to_vec(message).map_err(std::io::Error::other)?;
    line.push(b'\n');
    writer.write_all(&line).await?;
    writer.flush().await
}
