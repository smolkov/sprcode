//! One MCP server: its process, the `initialize` handshake, its tools and
//! their changes, calls and their cancellation, and its stop.

use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use nix::sys::signal::{Signal, killpg};
use nix::unistd::Pid;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::{Semaphore, mpsc};
use tokio::task::AbortHandle;
use tokio_util::sync::CancellationToken;

use super::{
    Error, MAX_CALLS, MAX_DESCRIPTION, MAX_MESSAGE, MAX_NAME, MAX_SCHEMA, MAX_TOOLS,
    PROTOCOL_VERSION, PROTOCOL_VERSIONS, Result, one_line,
};
use crate::lsp::transport::{Connection, Dialect, Framing, Incoming, METHOD_NOT_FOUND};
use crate::sync::lock;

/// Lines of standard error kept for `sprcode mcp`.
pub const STDERR_LINES: usize = 50;

/// Longest standard error line kept; longer ones are cut.
const STDERR_LINE_MAX: usize = 1000;

/// How long the exit of the process is waited for before it is killed.
pub const STOP_WAIT: Duration = Duration::from_secs(2);

/// Waiting for the answers of the handshake and of `tools/list`.
pub const START_TIMEOUT: Duration = Duration::from_secs(30);

/// Pages of `tools/list` followed at most.
const MAX_PAGES: usize = 32;

/// MCP over lines, cancelled with `notifications/cancelled`.
pub(crate) const DIALECT: Dialect = Dialect {
    framing: Framing::Lines { max: MAX_MESSAGE },
    cancel: |id| {
        (
            "notifications/cancelled",
            json!({"requestId": id, "reason": "cancelled by the client"}),
        )
    },
    peer: "MCP server",
};

/// What is needed to start one server for one workspace.
#[derive(Debug, Clone, PartialEq)]
pub struct Setup {
    /// The name in `[mcp.servers.NAME]`.
    pub name: String,
    /// Program and arguments.
    pub command: Vec<String>,
    /// Extra environment variables.
    pub env: Vec<(String, String)>,
    /// The workspace; the process's working directory.
    pub workspace: PathBuf,
    /// Waiting for the answer of each call.
    pub timeout: Duration,
    /// Variables removed from the environment: provider keys and those
    /// that start with `SPRCODE_` ([`removed_env`]).
    pub remove_env: Vec<String>,
}

/// What a server is doing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    /// Started, the handshake or the tool list not done yet.
    Starting,
    Ready,
    /// The connection is gone; why.
    Failed(String),
}

/// A tool the server offers.
#[derive(Debug, Clone, PartialEq)]
pub struct Tool {
    pub name: String,
    /// Cut to [`MAX_DESCRIPTION`] characters, without control characters.
    pub description: String,
    /// A JSON object schema.
    pub input_schema: Value,
}

/// A tool of the server that is not offered, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftOut {
    /// Made safe for a terminal; may be empty.
    pub name: String,
    pub reason: String,
}

/// The tools of a server, after the limits.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tools {
    pub offered: Vec<Tool>,
    pub left_out: Vec<LeftOut>,
}

/// What a call answered, for the caller to clean and show (RFC 0054).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CallResult {
    /// The `text` parts in order, and one line for each other part, such
    /// as `(image left out)`.
    pub parts: Vec<String>,
    /// `structuredContent`, when given.
    pub structured: Option<Value>,
    /// `isError`: the tool reports a failure.
    pub is_error: bool,
}

/// Shared between the server and its tasks.
#[derive(Default)]
struct Status {
    ready: bool,
    tools: Tools,
    stderr: VecDeque<String>,
}

/// The process of a server, killed with its process group when dropped.
struct Process {
    child: Child,
    group: Option<Pid>,
}

impl Process {
    fn signal(&mut self, signal: Signal) {
        if let Some(pid) = self.group {
            // ESRCH: the group is already gone.
            let _ = killpg(pid, signal);
        }
    }

    fn kill(&mut self) {
        self.signal(Signal::SIGKILL);
        self.group = None;
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        self.kill();
    }
}

/// A running MCP server.
pub struct Server {
    name: String,
    workspace: PathBuf,
    conn: Connection,
    status: Arc<Mutex<Status>>,
    calls: Semaphore,
    timeout: Duration,
    process: tokio::sync::Mutex<Option<Process>>,
    tasks: Vec<AbortHandle>,
}

impl Drop for Server {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}

impl Server {
    /// Starts the process of `setup`, does the handshake and lists the
    /// tools. The process gets its own process group, the workspace as its
    /// working directory and the environment of `sprcode` plus
    /// `setup.env`, less `setup.remove_env`. It does not run in the
    /// sandbox.
    pub async fn start(setup: &Setup) -> Result<Server> {
        let Some((program, args)) = setup.command.split_first() else {
            return Err(Error::Start("the command is empty".into()));
        };
        let mut command = Command::new(program);
        for name in &setup.remove_env {
            command.env_remove(name);
        }
        command
            .args(args)
            .envs(setup.env.iter().map(|(k, v)| (k, v)))
            .current_dir(&setup.workspace)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0)
            .kill_on_drop(true);
        let mut child = command
            .spawn()
            .map_err(|e| Error::Start(format!("{program}: {e}")))?;
        let group = child
            .id()
            .and_then(|id| i32::try_from(id).ok())
            .map(Pid::from_raw);
        let (Some(stdin), Some(stdout), Some(stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            return Err(Error::Start(format!("{program}: no standard streams")));
        };
        let process = Process { child, group };
        Server::connect(setup, stdout, stdin, Some(stderr), Some(process)).await
    }

    /// Starts a server that talks over the given streams, without a
    /// process: a server in the same process, for tests.
    #[cfg(test)]
    pub(crate) async fn over<R, W>(setup: &Setup, reader: R, writer: W) -> Result<Server>
    where
        R: AsyncRead + Unpin + Send + 'static,
        W: AsyncWrite + Unpin + Send + 'static,
    {
        Server::connect(setup, reader, writer, None::<tokio::io::Empty>, None).await
    }

    async fn connect<R, W, E>(
        setup: &Setup,
        reader: R,
        writer: W,
        stderr: Option<E>,
        process: Option<Process>,
    ) -> Result<Server>
    where
        R: AsyncRead + Unpin + Send + 'static,
        W: AsyncWrite + Unpin + Send + 'static,
        E: AsyncRead + Unpin + Send + 'static,
    {
        let (conn, incoming) = Connection::with_dialect(reader, writer, DIALECT);
        let status = Arc::new(Mutex::new(Status::default()));
        let mut tasks = vec![
            tokio::spawn(handle_incoming(
                incoming,
                conn.clone(),
                Arc::clone(&status),
                setup.name.clone(),
            ))
            .abort_handle(),
        ];
        let mut stderr_task = stderr.map(|stderr| {
            tokio::spawn(read_stderr(stderr, setup.name.clone(), Arc::clone(&status)))
        });
        if let Some(task) = &stderr_task {
            tasks.push(task.abort_handle());
        }
        let server = Server {
            name: setup.name.clone(),
            workspace: setup.workspace.clone(),
            conn,
            status,
            calls: Semaphore::new(MAX_CALLS),
            timeout: setup.timeout,
            process: tokio::sync::Mutex::new(process),
            tasks,
        };
        match server.handshake().await {
            Ok(()) => Ok(server),
            Err(err) => {
                server.kill().await;
                // The last stderr lines say why; they may still be in the pipe.
                if let Some(task) = stderr_task.as_mut() {
                    let _ = tokio::time::timeout(STOP_WAIT, task).await;
                }
                Err(server.failure_of(err))
            }
        }
    }

    /// `initialize`, `notifications/initialized` and the first tool list.
    async fn handshake(&self) -> Result<()> {
        let params = json!({
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": {},
            "clientInfo": {"name": "sprcode", "version": env!("CARGO_PKG_VERSION")},
        });
        let answer = self
            .conn
            .request("initialize", params, START_TIMEOUT)
            .await?;
        let version = answer
            .get("protocolVersion")
            .and_then(Value::as_str)
            .unwrap_or("");
        if !PROTOCOL_VERSIONS.contains(&version) {
            return Err(Error::Protocol(format!(
                "it speaks MCP version {}, sprcode speaks {}",
                one_line(version),
                PROTOCOL_VERSIONS.join(", ")
            )));
        }
        let has_tools = answer
            .get("capabilities")
            .and_then(|c| c.get("tools"))
            .is_some_and(|t| !t.is_null());
        if !has_tools {
            return Err(Error::Protocol("it offers no tools".into()));
        }
        self.conn.notify("notifications/initialized", json!({}))?;
        let tools = list_tools(&self.conn).await?;
        let mut status = lock(&self.status);
        status.tools = tools;
        status.ready = true;
        Ok(())
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn workspace(&self) -> &Path {
        &self.workspace
    }

    pub fn state(&self) -> State {
        if let Some(reason) = self.conn.closed() {
            return State::Failed(self.with_stderr(reason));
        }
        if lock(&self.status).ready {
            State::Ready
        } else {
            State::Starting
        }
    }

    /// The tools as last listed.
    pub fn tools(&self) -> Tools {
        lock(&self.status).tools.clone()
    }

    /// The last lines of the server's standard error, oldest first, made
    /// safe for a terminal.
    pub fn stderr(&self) -> Vec<String> {
        lock(&self.status).stderr.iter().cloned().collect()
    }

    /// Calls a tool with the arguments as given. At most [`MAX_CALLS`] run
    /// at once; another waits. When the timeout passes or `cancel` fires,
    /// the server gets `notifications/cancelled`.
    pub async fn call(
        &self,
        tool: &str,
        arguments: Value,
        cancel: &CancellationToken,
    ) -> Result<CallResult> {
        let _permit = tokio::select! {
            permit = self.calls.acquire() => {
                permit.map_err(|_| Error::Closed("the server stopped".into()))?
            }
            () = cancel.cancelled() => return Err(Error::Cancelled),
        };
        let params = json!({"name": tool, "arguments": arguments});
        let answer = tokio::select! {
            answer = self.conn.request("tools/call", params, self.timeout) => answer,
            // Dropping the request sends `notifications/cancelled`.
            () = cancel.cancelled() => return Err(Error::Cancelled),
        };
        match answer {
            Ok(answer) => call_result(&answer),
            Err(err) => Err(self.failure_of(err.into())),
        }
    }

    /// Stops the server: `SIGTERM` to its process group, then `SIGKILL`
    /// when it has not exited after [`STOP_WAIT`].
    pub async fn stop(&self) {
        let mut process = self.process.lock().await;
        if let Some(process) = process.as_mut() {
            process.signal(Signal::SIGTERM);
            if tokio::time::timeout(STOP_WAIT, process.child.wait())
                .await
                .is_err()
            {
                process.kill();
            }
            process.kill();
            let _ = process.child.wait().await;
        }
    }

    async fn kill(&self) {
        if let Some(process) = self.process.lock().await.as_mut() {
            process.kill();
            let _ = process.child.wait().await;
        }
    }

    fn failure_of(&self, err: Error) -> Error {
        match err {
            Error::Closed(reason) => Error::Closed(self.with_stderr(reason)),
            other => other,
        }
    }

    /// The last line of standard error says best why a server ended.
    fn with_stderr(&self, reason: String) -> String {
        match lock(&self.status).stderr.back() {
            Some(line) => format!("{reason}: {line}"),
            None => reason,
        }
    }
}

/// What an MCP server's environment loses: the provider keys of
/// `config` (as for `run_command`) and the variables of `vars` that start
/// with `SPRCODE_`.
pub fn removed_env(
    config: &crate::config::Config,
    vars: impl Iterator<Item = (String, String)>,
) -> Vec<String> {
    let mut names = crate::child::removed_env(config);
    for (name, _) in vars {
        if name.starts_with("SPRCODE_") && !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

/// `tools/list`, followed through its pages, with the limits applied.
async fn list_tools(conn: &Connection) -> Result<Tools> {
    let mut raw = Vec::new();
    let mut cursor: Option<String> = None;
    for _ in 0..MAX_PAGES {
        let params = match &cursor {
            Some(cursor) => json!({"cursor": cursor}),
            None => json!({}),
        };
        let answer = conn.request("tools/list", params, START_TIMEOUT).await?;
        let Some(tools) = answer.get("tools").and_then(Value::as_array) else {
            return Err(Error::Protocol("tools/list: no list of tools".into()));
        };
        raw.extend(tools.iter().cloned());
        cursor = answer
            .get("nextCursor")
            .and_then(Value::as_str)
            .map(str::to_owned);
        if cursor.is_none() {
            break;
        }
    }
    Ok(check_tools(raw))
}

/// Keeps the tools that keep the limits, in the server's order.
pub fn check_tools(raw: Vec<Value>) -> Tools {
    let mut tools = Tools::default();
    let mut seen = HashSet::new();
    for value in raw {
        let name = value.get("name").and_then(Value::as_str).unwrap_or("");
        let shown: String = one_line(name).chars().take(MAX_NAME + 1).collect();
        let reason = if !valid_tool_name(name) {
            Some(format!(
                "the name is not 1 to {MAX_NAME} characters of A-Z, a-z, 0-9, `_` and `-`"
            ))
        } else if seen.contains(name) {
            Some("a second tool of that name".to_owned())
        } else if tools.offered.len() >= MAX_TOOLS {
            Some(format!("more than {MAX_TOOLS} tools"))
        } else {
            match value.get("inputSchema") {
                Some(schema) if !is_object_schema(schema) => {
                    Some("the input schema is not a JSON object schema".to_owned())
                }
                Some(schema) if json_len(schema) > MAX_SCHEMA => {
                    Some(format!("the input schema is over {} KiB", MAX_SCHEMA >> 10))
                }
                None => Some("no input schema".to_owned()),
                Some(_) => None,
            }
        };
        if let Some(reason) = reason {
            tools.left_out.push(LeftOut {
                name: shown,
                reason,
            });
            continue;
        }
        seen.insert(name.to_owned());
        let description = value
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("");
        tools.offered.push(Tool {
            name: name.to_owned(),
            description: clean_description(description),
            input_schema: value.get("inputSchema").cloned().unwrap_or(Value::Null),
        });
    }
    tools
}

/// `[A-Za-z0-9_-]`, 1 to [`MAX_NAME`] characters.
pub fn valid_tool_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_NAME
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn is_object_schema(schema: &Value) -> bool {
    schema.is_object() && schema.get("type").and_then(Value::as_str) == Some("object")
}

fn json_len(value: &Value) -> usize {
    serde_json::to_vec(value).map_or(usize::MAX, |v| v.len())
}

/// Without escape sequences and control characters other than newline,
/// cut to [`MAX_DESCRIPTION`] characters.
fn clean_description(text: &str) -> String {
    let flat: String = text
        .chars()
        .map(|c| if matches!(c, '\r' | '\t') { ' ' } else { c })
        .collect();
    crate::text::safe::terminal(&flat)
        .chars()
        .take(MAX_DESCRIPTION)
        .collect()
}

/// The neutral result of a `tools/call` answer.
pub fn call_result(answer: &Value) -> Result<CallResult> {
    let Some(content) = answer.get("content").and_then(Value::as_array) else {
        return Err(Error::Protocol("tools/call: no content".into()));
    };
    let mut result = CallResult {
        is_error: answer.get("isError").and_then(Value::as_bool) == Some(true),
        structured: answer
            .get("structuredContent")
            .filter(|v| !v.is_null())
            .cloned(),
        parts: Vec::new(),
    };
    for part in content {
        let kind = part.get("type").and_then(Value::as_str).unwrap_or("");
        match (kind, part.get("text").and_then(Value::as_str)) {
            ("text", Some(text)) => result.parts.push(text.to_owned()),
            _ => {
                let kind = if !kind.is_empty()
                    && kind.len() <= 32
                    && kind.chars().all(|c| c.is_ascii_lowercase() || c == '_')
                {
                    kind
                } else {
                    "content"
                };
                result.parts.push(format!("({kind} left out)"));
            }
        }
    }
    Ok(result)
}

async fn handle_incoming(
    mut incoming: mpsc::UnboundedReceiver<Incoming>,
    conn: Connection,
    status: Arc<Mutex<Status>>,
    name: String,
) {
    // One reload at a time; a change while one runs reloads again after it.
    let reload = Arc::new(tokio::sync::Mutex::new(()));
    while let Some(message) = incoming.recv().await {
        match message {
            Incoming::Notification { method, params } => match method.as_str() {
                "notifications/tools/list_changed" => {
                    let conn = conn.clone();
                    let status = Arc::clone(&status);
                    let reload = Arc::clone(&reload);
                    let name = name.clone();
                    tokio::spawn(async move {
                        let _one = reload.lock().await;
                        match list_tools(&conn).await {
                            Ok(tools) => lock(&status).tools = tools,
                            Err(err) => {
                                tracing::warn!(server = %name, "MCP tools/list failed: {err}");
                            }
                        }
                    });
                }
                "notifications/message" => {
                    let text = params.get("data").map(Value::to_string).unwrap_or_default();
                    tracing::debug!(server = %name, text = %one_line(&text), "MCP server log");
                }
                _ => {
                    tracing::debug!(server = %name, method = %one_line(&method), "MCP notification ignored");
                }
            },
            Incoming::Request { id, method, .. } => {
                let answer = if method == "ping" {
                    Ok(json!({}))
                } else {
                    tracing::debug!(server = %name, method = %one_line(&method), "MCP server request refused");
                    Err((METHOD_NOT_FOUND, format!("sprcode does not offer {method}")))
                };
                let _ = conn.respond(id, answer);
            }
        }
    }
}

async fn read_stderr<E: AsyncRead + Unpin>(stderr: E, name: String, status: Arc<Mutex<Status>>) {
    let mut reader = BufReader::new(stderr);
    loop {
        let mut line = Vec::new();
        let read = (&mut reader)
            .take(64 << 10)
            .read_until(b'\n', &mut line)
            .await;
        match read {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        let text = one_line(String::from_utf8_lossy(&line).trim_end());
        let text = text.trim();
        if text.is_empty() {
            continue;
        }
        tracing::debug!(server = %name, line = %text, "MCP server stderr");
        let kept: String = text.chars().take(STDERR_LINE_MAX).collect();
        let mut status = lock(&status);
        if status.stderr.len() >= STDERR_LINES {
            status.stderr.pop_front();
        }
        status.stderr.push_back(kept);
    }
}
