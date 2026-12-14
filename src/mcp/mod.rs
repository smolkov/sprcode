//! MCP servers (RFC 0057): the client side of the Model Context Protocol,
//! tools only, over the `stdio` transport.
//!
//! - [`server`]: one server process: start, the `initialize` handshake,
//!   its tools, calls and their cancellation, stop.
//! - [`pool`]: the running servers, one per server and workspace, shared
//!   by the sessions of that workspace, restarted once, stopped when idle.
//!
//! The JSON-RPC connection is the one of the LSP client
//! ([`crate::lsp::transport`]) with line framing. What the tools mean to a
//! turn is RFC 0054's part.

pub mod pool;
pub mod server;

#[cfg(test)]
pub(crate) mod fake;
#[cfg(test)]
mod tests;

/// The MCP protocol version `sprcode` asks for.
pub const PROTOCOL_VERSION: &str = "2025-06-18";

/// The protocol versions `sprcode` accepts in the server's answer. Tools,
/// their listing and their calls are the same in all of them.
pub const PROTOCOL_VERSIONS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];

/// Largest message, without its line end.
pub const MAX_MESSAGE: usize = 4 << 20;

/// Most tools offered by one server.
pub const MAX_TOOLS: usize = 64;

/// Most tools offered by all servers of a workspace together.
pub const MAX_TOOLS_ALL: usize = 128;

/// Longest tool name.
pub const MAX_NAME: usize = 64;

/// Longest description, in characters; a longer one is cut.
pub const MAX_DESCRIPTION: usize = 2000;

/// Largest input schema, as JSON.
pub const MAX_SCHEMA: usize = 64 << 10;

/// Calls at once per server; another one waits.
pub const MAX_CALLS: usize = 4;

/// Errors of talking to an MCP server. They never end a session.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// The connection is gone: the server exited, crashed or sent a
    /// malformed message. The text says why.
    #[error("{0}")]
    Closed(String),

    /// No answer within the timeout.
    #[error("no answer within {0} s")]
    Timeout(u64),

    /// The caller cancelled the call.
    #[error("cancelled")]
    Cancelled,

    /// The server answered with a JSON-RPC error.
    #[error("{message}")]
    Server { code: i64, message: String },

    /// The server's answer has an unexpected shape, or it does not speak
    /// what `sprcode` needs.
    #[error("{0}")]
    Protocol(String),

    /// The server could not be started.
    #[error("{0}")]
    Start(String),

    /// It failed twice and stays stopped until it is restarted. Why.
    #[error("{0}; it failed twice and stays stopped until `sprcode mcp restart`")]
    Failed(String),

    /// No such server in `[mcp]`, or no process of it.
    #[error("{0}")]
    Unknown(String),
}

impl From<crate::lsp::Error> for Error {
    fn from(err: crate::lsp::Error) -> Error {
        use crate::lsp::Error as L;
        match err {
            L::Closed(reason) => Error::Closed(reason),
            L::Timeout(s) => Error::Timeout(s),
            L::Server { code, message } => Error::Server { code, message },
            L::Protocol(text) | L::Io(text) => Error::Protocol(text),
            L::Start(text) => Error::Start(text),
            L::Indexing { .. } => Error::Protocol("the server reports work in progress".into()),
        }
    }
}

/// `Result` of this module.
pub type Result<T> = std::result::Result<T, Error>;

/// Text of an MCP server made safe for one line of a terminal: without
/// escape sequences and control characters, line ends as spaces.
pub fn one_line(text: &str) -> String {
    let flat: String = text
        .chars()
        .map(|c| {
            if matches!(c, '\n' | '\r' | '\t') {
                ' '
            } else {
                c
            }
        })
        .collect();
    crate::text::safe::terminal(&flat).into_owned()
}
