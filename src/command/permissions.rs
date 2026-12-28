//! `sprcode permissions [DIR]`, `sprcode permissions remove RULE`: the
//! saved "always" answers (RFC 0064). Works on the file itself, without
//! the server; running sessions see a change at their next call. See
//! `spec/command.md`.

use std::path::{Path, PathBuf};

use clap::{Args, Subcommand, ValueHint};
use serde_json::{Value, json};

use super::{Context, Execute};
use crate::error::{Error, Result};
use crate::output::{Align, columns, note, write_stdout};
use crate::permissions::saved::{self, Entry};

#[derive(Debug, Args)]
#[command(args_conflicts_with_subcommands = true)]
pub struct Permissions {
    #[command(subcommand)]
    pub action: Option<PermissionsAction>,
    /// The workspace (default: the current directory).
    #[arg(value_name = "DIR", value_hint = ValueHint::DirPath)]
    pub dir: Option<PathBuf>,
    /// Every saved rule, of every workspace; a workspace that no longer
    /// exists is marked.
    #[arg(long)]
    pub all: bool,
    /// Print a JSON array instead of the table.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Subcommand)]
pub enum PermissionsAction {
    /// Remove a saved rule of a workspace, or the one for every workspace.
    #[command(visible_alias = "rm")]
    Remove {
        /// The rule, as listed: `run_command(cargo test)`.
        #[arg(value_name = "RULE")]
        rule: String,
        /// The rule saved for every workspace.
        #[arg(long)]
        everywhere: bool,
        /// The workspace (default: the current directory).
        #[arg(value_name = "DIR", value_hint = ValueHint::DirPath)]
        dir: Option<PathBuf>,
    },
}

impl Permissions {
    /// The file of saved rules next to the user file.
    fn file(ctx: &Context) -> Result<PathBuf> {
        ctx.paths
            .user_file
            .as_deref()
            .and_then(saved::file_for)
            .ok_or_else(|| {
                Error::Usage(
                    "cannot find the user config file: neither XDG_CONFIG_HOME nor HOME is set"
                        .to_owned(),
                )
            })
    }

    /// `DIR`, or the current directory, resolved as sessions resolve
    /// their workspace. A `DIR` that is gone is taken as written, so that
    /// its rules can still be removed.
    fn workspace(ctx: &Context, dir: Option<&Path>) -> Result<PathBuf> {
        match (ctx.workspace(dir), dir) {
            (Ok(dir), _) => Ok(dir),
            (Err(_), Some(dir)) if dir.is_absolute() && !dir.exists() => Ok(dir.to_path_buf()),
            (Err(e), _) => Err(e),
        }
    }

    fn list(&self, ctx: &Context) -> Result<()> {
        let file = Self::file(ctx)?;
        let entries = saved::read(&file)
            .map_err(Error::Failed)?
            .unwrap_or_default();
        let workspace = if self.all {
            if self.dir.is_some() {
                return Err(Error::Usage(
                    "--all lists every workspace; give no DIR".into(),
                ));
            }
            None
        } else {
            Some(Self::workspace(ctx, self.dir.as_deref())?)
        };
        let shown: Vec<&Entry> = entries
            .iter()
            .filter(|e| workspace.as_deref().is_none_or(|w| e.holds_in(w)))
            .collect();
        let home = ctx.startup.home.as_deref();
        let text = if self.json {
            render_json(&shown)
        } else {
            render_table(&shown, self.all, home)
        };
        if shown.is_empty() && !self.json {
            let place = match &workspace {
                Some(w) => format!("for {}", ctx.startup.tilde(w)),
                None => format!("in {}", ctx.startup.tilde(&file)),
            };
            note(&format!("no saved rules {place}"));
            return Ok(());
        }
        write_stdout(&text)
    }

    fn remove(ctx: &Context, rule: &str, everywhere: bool, dir: Option<&Path>) -> Result<()> {
        let file = Self::file(ctx)?;
        let workspace = if everywhere {
            if dir.is_some() {
                return Err(Error::Usage(
                    "--everywhere is the rule for every workspace; give no DIR".into(),
                ));
            }
            None
        } else {
            Some(Self::workspace(ctx, dir)?)
        };
        let removed = saved::remove(&file, rule, workspace.as_deref()).map_err(Error::Failed)?;
        let rule = shown(&saved::normalize(rule));
        let place = match &workspace {
            Some(w) => format!("for {}", ctx.startup.tilde(w)),
            None => "for every workspace".to_owned(),
        };
        if removed == 0 {
            return Err(Error::Usage(format!(
                "no saved rule `{rule}` {place}; sprcode permissions{} lists them",
                if everywhere { " --all" } else { "" }
            )));
        }
        write_stdout(&format!("removed allow {rule} {place}\n"))
    }
}

impl Execute for Permissions {
    fn name(&self) -> &'static str {
        match self.action {
            None => "permissions",
            Some(PermissionsAction::Remove { .. }) => "permissions remove",
        }
    }

    fn run(&self, ctx: &Context) -> Result<()> {
        match &self.action {
            None => self.list(ctx),
            Some(PermissionsAction::Remove {
                rule,
                everywhere,
                dir,
            }) => Self::remove(ctx, rule, *everywhere, dir.as_deref()),
        }
    }
}

/// A text of the file for the terminal: hidden characters made visible.
fn shown(text: &str) -> String {
    crate::text::safe::visible(text, false).0.into_owned()
}

fn tilde(path: &Path, home: Option<&Path>) -> String {
    match home.and_then(|h| path.strip_prefix(h).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".to_owned(),
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

/// `RULE  SCOPE  ADDED`, and with `--all` the workspace.
pub fn render_table(entries: &[&Entry], all: bool, home: Option<&Path>) -> String {
    let mut head = vec!["RULE".to_owned(), "SCOPE".to_owned(), "ADDED".to_owned()];
    if all {
        head.push("WORKSPACE".to_owned());
    }
    let mut rows = vec![head];
    for entry in entries {
        let rule = match &entry.allow {
            Some(rule) => shown(rule),
            None => "(no allow: left out)".to_owned(),
        };
        let scope = match entry.workspace {
            Some(_) => "workspace",
            None => "everywhere",
        };
        let mut row = vec![rule, scope.to_owned(), shown(&entry.added)];
        if all {
            row.push(match &entry.workspace {
                Some(w) if w.is_dir() => shown(&tilde(w, home)),
                Some(w) => format!("{} (gone)", shown(&tilde(w, home))),
                None => "-".to_owned(),
            });
        }
        rows.push(row);
    }
    let mut out = String::new();
    for line in columns(&rows, &[Align::Left, Align::Left, Align::Left]) {
        out.push_str(line.trim_end());
        out.push('\n');
    }
    out
}

/// One object per rule: `rule`, `scope`, `workspace` (or null), `added`,
/// `exists` (whether the workspace is there).
pub fn render_json(entries: &[&Entry]) -> String {
    let list: Vec<Value> = entries
        .iter()
        .map(|e| {
            json!({
                "rule": e.allow,
                "scope": e.scope(),
                "workspace": e.workspace,
                "added": e.added,
                "exists": e.workspace.as_deref().is_none_or(Path::is_dir),
            })
        })
        .collect();
    format!("{}\n", Value::Array(list))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(rule: &str, workspace: Option<&str>) -> Entry {
        Entry {
            allow: Some(rule.to_owned()),
            workspace: workspace.map(PathBuf::from),
            added: "2026-12-19".to_owned(),
            other: toml::Table::new(),
        }
    }

    #[test]
    fn table_and_json() {
        let a = entry("run_command(cargo test)", Some("/home/u/ws/gone-for-sure"));
        let b = entry("fetch_url(docs.rs)", None);
        let c = entry("run_command(echo \u{202e}x)", None);
        let table = render_table(&[&a, &b, &c], true, Some(Path::new("/home/u")));
        assert_eq!(
            table,
            "RULE                         SCOPE       ADDED       WORKSPACE\n\
             run_command(cargo test)      workspace   2026-12-19  ~/ws/gone-for-sure (gone)\n\
             fetch_url(docs.rs)           everywhere  2026-12-19  -\n\
             run_command(echo <U+202E>x)  everywhere  2026-12-19  -\n"
        );
        let json: Value = serde_json::from_str(&render_json(&[&a, &b])).unwrap();
        assert_eq!(
            json,
            json!([
                {"rule": "run_command(cargo test)", "scope": "workspace",
                 "workspace": "/home/u/ws/gone-for-sure", "added": "2026-12-19", "exists": false},
                {"rule": "fetch_url(docs.rs)", "scope": "everywhere",
                 "workspace": null, "added": "2026-12-19", "exists": true}
            ])
        );
    }
}
