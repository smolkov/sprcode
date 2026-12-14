//! `[mcp]`: MCP servers whose tools `sprcode` can use (RFC 0057).
//!
//! Only the user file may name an MCP server: a server is a program that
//! runs as the user, outside the sandbox. `[mcp]` in a project file is
//! rejected by the caller.

use std::time::Duration;

use indexmap::IndexMap;
use toml::Spanned;

use super::errors::{ConfigError, FileCtx};
use super::file::{McpFile, McpServerFile};
use super::int_key;

/// Longest server name.
pub const NAME_MAX: usize = 32;

/// Seconds per call when `timeout` is not set.
pub const DEFAULT_TIMEOUT: u64 = 30;

/// `[mcp]` as loaded.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Mcp {
    /// `[mcp.servers.NAME]`, in file order.
    pub servers: IndexMap<String, McpServer>,
}

/// One `[mcp.servers.NAME]` table.
#[derive(Debug, Clone, PartialEq)]
pub struct McpServer {
    /// Program and arguments, run without a shell.
    pub command: Vec<String>,
    /// Added to the cleaned environment.
    pub env: Vec<(String, String)>,
    /// Longest wait for the answer of one call.
    pub timeout: Duration,
    pub start: McpStart,
}

/// When a server starts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum McpStart {
    /// When a turn of a session of the workspace starts.
    #[default]
    FirstUse,
    /// When a session of the workspace starts or is resumed.
    Session,
}

impl McpStart {
    pub fn as_str(self) -> &'static str {
        match self {
            McpStart::FirstUse => "first-use",
            McpStart::Session => "session",
        }
    }
}

/// Whether `name` is a valid server name: `[a-z0-9-]`, 1 to
/// [`NAME_MAX`] characters.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= NAME_MAX
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// Builds `[mcp]` of the user file.
pub(super) fn build(ctx: FileCtx<'_>, file: Option<McpFile>, errors: &mut Vec<ConfigError>) -> Mcp {
    let mut mcp = Mcp::default();
    let Some(file) = file else {
        return mcp;
    };
    for (name, spanned) in file.servers {
        let span = spanned.span();
        let key = format!("mcp.servers.{name}");
        let before = errors.len();
        if !valid_name(&name) {
            errors.push(ctx.error(
                Some(span.clone()),
                Some(key.clone()),
                format!(
                    "name `{name}` may only have lowercase letters, digits and `-`, \
                     at most {NAME_MAX} characters"
                ),
            ));
        }
        let server = build_server(ctx, &key, spanned.into_inner(), errors);
        if errors.len() == before
            && let Some(server) = server
        {
            mcp.servers.insert(name, server);
        }
    }
    mcp
}

fn build_server(
    ctx: FileCtx<'_>,
    key: &str,
    file: McpServerFile,
    errors: &mut Vec<ConfigError>,
) -> Option<McpServer> {
    let command = match file.command {
        None => {
            errors.push(ctx.error(None, Some(key.to_owned()), "missing command"));
            None
        }
        Some(command) => {
            let span = command.span();
            let words: Vec<String> = command
                .into_inner()
                .into_iter()
                .map(Spanned::into_inner)
                .collect();
            if words.first().is_none_or(String::is_empty) {
                errors.push(ctx.error(
                    Some(span),
                    Some(format!("{key}.command")),
                    "the program must not be empty",
                ));
                None
            } else {
                Some(words)
            }
        }
    };

    let mut env = Vec::new();
    if let Some(table) = file.env {
        let span = table.span();
        for (name, value) in table.into_inner() {
            if name.is_empty() || name.contains('=') || name.contains('\0') || value.contains('\0')
            {
                errors.push(ctx.error(
                    Some(span.clone()),
                    Some(format!("{key}.env")),
                    format!("`{name}` is not a variable name"),
                ));
            }
            env.push((name, value));
        }
    }

    let timeout = int_key(
        ctx,
        &file.timeout,
        format!("{key}.timeout"),
        1..=600,
        30,
        errors,
    );
    let timeout = Duration::from_secs(u64::try_from(timeout).unwrap_or(DEFAULT_TIMEOUT));

    let start = match file.start {
        None => McpStart::default(),
        Some(start) => match start.get_ref().as_str() {
            "first-use" => McpStart::FirstUse,
            "session" => McpStart::Session,
            other => {
                errors.push(ctx.error(
                    Some(start.span()),
                    Some(format!("{key}.start")),
                    format!("`{other}`: write \"first-use\" or \"session\""),
                ));
                McpStart::default()
            }
        },
    };

    Some(McpServer {
        command: command?,
        env,
        timeout,
        start,
    })
}
