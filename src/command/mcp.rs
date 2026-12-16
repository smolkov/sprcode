//! `sprcode mcp`, `sprcode mcp restart NAME`, `sprcode mcp stop NAME`: the
//! MCP servers of the user file (RFC 0057); `sprcode mcp add` and `remove`
//! write them into it (RFC 0061). See `spec/command.md`.

use std::path::Path;

use clap::{Args, Subcommand, ValueEnum};
use serde_json::{Value, json};

use super::{Context, Execute};
use crate::client::{unexpected, with_client};
use crate::config::{self, McpStart, edit::McpEntry, mcp};
use crate::error::{Error, Result};
use crate::output::{Align, columns, note, write_stdout};
use crate::protocol::{McpServerInfo, Payload, Request};
use crate::text::safe::terminal;

/// Lines of standard error the table shows per process; `--json` has all.
const STDERR_SHOWN: usize = 5;

#[derive(Debug, Args)]
pub struct Mcp {
    #[command(subcommand)]
    pub action: Option<McpAction>,
    /// Print a JSON array instead of the table.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Subcommand)]
pub enum McpAction {
    /// Stop all processes of a server and start them again; it forgets
    /// that it failed.
    Restart {
        #[arg(value_name = "NAME")]
        name: String,
    },
    /// Stop all processes of a server; they start again when a session
    /// needs them.
    Stop {
        #[arg(value_name = "NAME")]
        name: String,
    },
    /// Add a server to the user file: `sprcode mcp add NAME -- PROGRAM
    /// [ARGS...]`.
    Add {
        #[arg(value_name = "NAME")]
        name: String,
        /// A variable added to the server's environment; can be repeated.
        #[arg(short, long = "env", value_name = "KEY=VALUE", value_parser = parse_env)]
        env: Vec<(String, String)>,
        /// Seconds one call may take, 1–600 (default 30).
        #[arg(long, value_name = "SECS", value_parser = clap::value_parser!(i64).range(1..=600))]
        timeout: Option<i64>,
        /// When it starts: at the first turn (default) or with a session.
        #[arg(long, value_enum, value_name = "WHEN")]
        start: Option<StartArg>,
        /// The program and its arguments, after `--`; run without a shell.
        #[arg(last = true, required = true, num_args = 1.., value_name = "COMMAND")]
        command: Vec<String>,
    },
    /// Remove a server from the user file; its processes stop.
    #[command(visible_alias = "rm")]
    Remove {
        #[arg(value_name = "NAME")]
        name: String,
    },
}

/// `--start` of `sprcode mcp add`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum StartArg {
    FirstUse,
    Session,
}

impl StartArg {
    fn start(self) -> McpStart {
        match self {
            StartArg::FirstUse => McpStart::FirstUse,
            StartArg::Session => McpStart::Session,
        }
    }
}

/// `KEY=VALUE`, split at the first `=`; the key must not be empty.
fn parse_env(text: &str) -> std::result::Result<(String, String), String> {
    match text.split_once('=') {
        Some((key, value)) if !key.is_empty() => Ok((key.to_owned(), value.to_owned())),
        _ => Err(format!("`{text}` is not KEY=VALUE")),
    }
}

/// The table `sprcode mcp add` writes. A later `--env` of a key replaces
/// an earlier one.
pub fn entry(
    env: &[(String, String)],
    timeout: Option<i64>,
    start: Option<StartArg>,
    command: &[String],
) -> McpEntry {
    let mut vars: Vec<(String, String)> = Vec::new();
    for (key, value) in env {
        match vars.iter_mut().find(|(k, _)| k == key) {
            Some(old) => old.1.clone_from(value),
            None => vars.push((key.clone(), value.clone())),
        }
    }
    McpEntry {
        command: command.to_vec(),
        env: vars,
        timeout,
        start: start.map(|s| s.start().as_str().to_owned()),
    }
}

impl Mcp {
    /// `add` and `remove`: write the user file; the server reloads it.
    fn change(&self, ctx: &Context, action: &McpAction) -> Result<()> {
        if ctx.startup.var("SPRCODE_TMP").is_some() {
            return Err(Error::Usage(
                "not from a command of a session; run it in your own shell".to_owned(),
            ));
        }
        if self.json {
            return Err(Error::Usage("--json is only for the list".to_owned()));
        }
        let options = ctx.load_options(ctx.paths.runtime.clone());
        let path = config::user_file_path(&options).map_err(Error::Usage)?;
        let shown = terminal(&ctx.startup.tilde(&path)).into_owned();
        let line = match action {
            McpAction::Add {
                name,
                env,
                timeout,
                start,
                command,
            } => {
                if !mcp::valid_name(name) {
                    return Err(Error::Usage(format!(
                        "name `{}` may only have lowercase letters, digits and `-`, \
                         at most {} characters",
                        terminal(name),
                        mcp::NAME_MAX
                    )));
                }
                if command.first().is_none_or(String::is_empty) {
                    return Err(Error::Usage("the program must not be empty".to_owned()));
                }
                let entry = entry(env, *timeout, *start, command);
                let created =
                    config::save_mcp_server(&options, &path, name, &entry).map_err(Error::Usage)?;
                if created {
                    format!("added {name} to {shown} (a new file)")
                } else {
                    format!("added {name} to {shown}")
                }
            }
            McpAction::Remove { name } => {
                config::remove_mcp_server(&options, &path, name).map_err(Error::Usage)?;
                format!("removed {name} from {shown}")
            }
            McpAction::Restart { .. } | McpAction::Stop { .. } => return Ok(()),
        };
        write_stdout(&format!("{line}\n"))
    }
}

impl Execute for Mcp {
    fn name(&self) -> &'static str {
        match self.action {
            None => "mcp",
            Some(McpAction::Restart { .. }) => "mcp restart",
            Some(McpAction::Stop { .. }) => "mcp stop",
            Some(McpAction::Add { .. }) => "mcp add",
            Some(McpAction::Remove { .. }) => "mcp remove",
        }
    }

    fn run(&self, ctx: &Context) -> Result<()> {
        // Listing starts the server, as `ls` does; stopping does not.
        let (request, start) = match &self.action {
            Some(action @ (McpAction::Add { .. } | McpAction::Remove { .. })) => {
                return self.change(ctx, action);
            }
            None => (Request::McpStatus, true),
            Some(McpAction::Restart { name }) => {
                (Request::McpRestart { name: name.clone() }, false)
            }
            Some(McpAction::Stop { name }) => (Request::McpStop { name: name.clone() }, false),
        };
        let (servers, errors) = with_client(ctx, start, async |client| {
            match client.request(request).await? {
                Payload::Mcp { servers, errors } => Ok((servers, errors)),
                other => Err(unexpected(&other)),
            }
        })?;
        for error in &errors {
            note(&format!("error: {}", terminal(error)));
        }
        let text = if self.json {
            render_json(&servers)
        } else {
            render_table(&servers, ctx.startup.home.as_deref())
        };
        write_stdout(&text)?;
        if errors.is_empty() {
            Ok(())
        } else {
            Err(Error::Failed(format!(
                "{} process(es) did not start again",
                errors.len()
            )))
        }
    }
}

/// One line per process: `NAME  WORKSPACE  STATE  TOOLS  SESSIONS`, then
/// the tools left out and the last lines of standard error, indented.
pub fn render_table(servers: &[McpServerInfo], home: Option<&Path>) -> String {
    if servers.is_empty() {
        return "no MCP servers in [mcp] of the user file\n".to_owned();
    }
    let mut rows = vec![vec![
        "NAME".to_owned(),
        "WORKSPACE".to_owned(),
        "STATE".to_owned(),
        "TOOLS".to_owned(),
        "SESSIONS".to_owned(),
    ]];
    for s in servers {
        rows.push(vec![
            terminal(&s.name).into_owned(),
            s.workspace
                .as_deref()
                .map_or_else(|| "-".to_owned(), |w| tilde(w, home)),
            terminal(&s.state_text()).trim().to_owned(),
            s.tools.len().to_string(),
            terminal(&s.sessions.join(", ")).into_owned(),
        ]);
    }
    let lines = columns(
        &rows,
        &[Align::Left, Align::Left, Align::Left, Align::Right],
    );
    let mut out = String::new();
    let mut lines = lines.into_iter();
    if let Some(head) = lines.next() {
        out.push_str(head.trim_end());
        out.push('\n');
    }
    for (line, s) in lines.zip(servers) {
        out.push_str(line.trim_end());
        out.push('\n');
        for left in &s.left_out {
            out.push_str(&format!(
                "    left out {}: {}\n",
                terminal(&left.name),
                terminal(&left.reason)
            ));
        }
        let skip = s.stderr.len().saturating_sub(STDERR_SHOWN);
        for line in s.stderr.iter().skip(skip) {
            out.push_str(&format!("    | {}\n", terminal(line)));
        }
    }
    out
}

fn tilde(path: &Path, home: Option<&Path>) -> String {
    let shown = match home.and_then(|h| path.strip_prefix(h).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".to_owned(),
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    };
    terminal(&shown).into_owned()
}

/// The processes as a JSON array, with absolute paths and all lines of
/// standard error.
pub fn render_json(servers: &[McpServerInfo]) -> String {
    let list: Vec<Value> = servers
        .iter()
        .map(|s| {
            json!({
                "name": s.name,
                "workspace": s.workspace,
                "state": s.state,
                "reason": s.reason,
                "sessions": s.sessions,
                "tools": s.tools,
                "left_out": s.left_out.iter().map(|l| json!({
                    "name": l.name,
                    "reason": l.reason,
                })).collect::<Vec<_>>(),
                "stderr": s.stderr,
            })
        })
        .collect();
    format!("{}\n", Value::Array(list))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::protocol::McpLeftOut;

    fn servers() -> Vec<McpServerInfo> {
        vec![
            McpServerInfo {
                name: "ri3".into(),
                workspace: Some(PathBuf::from("/home/u/ws/a")),
                state: "ready".into(),
                reason: None,
                sessions: vec!["s".into(), "t".into()],
                tools: vec!["windows".into(), "focus".into()],
                left_out: vec![McpLeftOut {
                    name: "bad name".into(),
                    reason: "the name is not valid".into(),
                }],
                stderr: (1..=7).map(|i| format!("line {i}")).collect(),
            },
            McpServerInfo {
                name: "web".into(),
                workspace: None,
                state: "failed".into(),
                reason: Some("exited: no config \u{1b}]52;c;ZXZpbA==\u{7}".into()),
                sessions: Vec::new(),
                tools: Vec::new(),
                left_out: Vec::new(),
                stderr: vec!["\u{1b}[2Jcleared".into()],
            },
        ]
    }

    #[test]
    fn the_table_shows_each_process() {
        let text = render_table(&servers(), Some(Path::new("/home/u")));
        assert_eq!(
            text,
            "NAME  WORKSPACE  STATE                      TOOLS  SESSIONS\n\
             ri3   ~/ws/a     ready                          2  s, t\n    \
             left out bad name: the name is not valid\n    \
             | line 3\n    | line 4\n    | line 5\n    | line 6\n    | line 7\n\
             web   -          failed: exited: no config      0\n    \
             | cleared\n"
        );
        assert!(!text.contains('\u{1b}'));
        assert_eq!(
            render_table(&[], None),
            "no MCP servers in [mcp] of the user file\n"
        );
    }

    #[test]
    fn json_has_everything() {
        let text = render_json(&servers());
        let value: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value[0]["name"], "ri3");
        assert_eq!(value[0]["workspace"], "/home/u/ws/a");
        assert_eq!(value[0]["stderr"].as_array().unwrap().len(), 7);
        assert_eq!(value[0]["left_out"][0]["name"], "bad name");
        assert_eq!(value[1]["workspace"], Value::Null);
        assert_eq!(value[1]["state"], "failed");
    }
}
