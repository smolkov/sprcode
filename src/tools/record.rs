//! What the file tools say before they change something, so that a turn can
//! be undone (RFC 0045; see `spec/sessions.md`, "Undo"). The tools know no
//! sessions: the session gives them a [`Recorder`] in their `Env`.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use tokio_util::sync::CancellationToken;

use crate::config::Tool;
use crate::secrets::Redactor;

use super::Env;
use super::changes::Changes;

/// A change a tool is about to make, with resolved paths.
#[derive(Debug, Clone, Copy)]
pub enum Change<'a> {
    /// A file is created or replaced.
    Write {
        path: &'a Path,
        /// Directories made for it, outermost first.
        dirs: &'a [PathBuf],
    },
    /// Something is moved; a file or link at `to` is replaced.
    Move {
        from: &'a Path,
        to: &'a Path,
        dirs: &'a [PathBuf],
    },
    /// Something is deleted, a directory with all below it.
    Delete { path: &'a Path },
}

/// Keeps what is needed to put changes back. A failure never stops the
/// tool; the recorder remembers it and says so once.
pub trait Recorder: Send + Sync {
    /// Called before the change; returns once the old content is on disk.
    fn before(&self, tool: Tool, change: Change<'_>);
    /// A file now has this content.
    fn wrote(&self, path: &Path, content: &[u8]);
    /// The last change given to `before` was made completely.
    fn done(&self);
    /// Why `change` could not be put back, for the permission question:
    /// `412.0 MB`.
    fn refuses(&self, change: Change<'_>) -> Option<String>;
    /// A turn starts: a command may come (RFC 0066).
    fn turn_started(&self, _env: &Env) {}
    /// A foreground command is about to run. Returns once the state of the
    /// workspace before it is on disk, or after a short time without.
    fn command_starts(&self, _env: &Env, _call: &str, _command: &str, _cancel: &CancellationToken) {
    }
    /// The command ended, however it did. Returns what it changed, with the
    /// secrets replaced by `hide` (RFC 0065); `None` when it changed nothing
    /// or was not recorded.
    fn command_ended(&self, _env: &Env, _hide: &dyn Fn(&str) -> String) -> Option<Changes> {
        None
    }
    /// The turn ended, however it did.
    fn turn_ended(&self);
    /// A problem to tell the user, once.
    fn take_problem(&self) -> Option<String>;
}

/// The recorder of a session, or none (`sprcode run`, `/image-gen`).
#[derive(Clone, Default)]
pub struct Recording(Option<Arc<dyn Recorder>>);

impl fmt::Debug for Recording {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Recording({})", self.0.is_some())
    }
}

impl Recording {
    pub fn new(recorder: Arc<dyn Recorder>) -> Recording {
        Recording(Some(recorder))
    }

    pub fn before(&self, tool: Tool, change: Change<'_>) {
        if let Some(recorder) = &self.0 {
            recorder.before(tool, change);
        }
    }

    pub fn wrote(&self, path: &Path, content: &[u8]) {
        if let Some(recorder) = &self.0 {
            recorder.wrote(path, content);
        }
    }

    pub fn done(&self) {
        if let Some(recorder) = &self.0 {
            recorder.done();
        }
    }

    pub fn refuses(&self, change: Change<'_>) -> Option<String> {
        self.0.as_ref()?.refuses(change)
    }

    pub fn take_problem(&self) -> Option<String> {
        self.0.as_ref()?.take_problem()
    }

    pub fn turn_started(&self, env: &Env) {
        if let Some(recorder) = &self.0 {
            recorder.turn_started(env);
        }
    }

    /// Off the async threads: it reads the workspace.
    pub async fn command_starts(
        &self,
        env: &Env,
        call: &str,
        command: &str,
        cancel: &CancellationToken,
    ) {
        let Some(recorder) = self.0.clone() else {
            return;
        };
        let (env, cancel) = (env.clone(), cancel.clone());
        let (call, command) = (call.to_owned(), command.to_owned());
        let work = move || recorder.command_starts(&env, &call, &command, &cancel);
        if let Err(e) = tokio::task::spawn_blocking(work).await {
            tracing::error!("the start of a command was not recorded: {e}");
        }
    }

    pub async fn command_ended(
        &self,
        env: &Env,
        secrets: Option<Arc<Redactor>>,
    ) -> Option<Changes> {
        let recorder = self.0.clone()?;
        let env = env.clone();
        let work = move || {
            let hide = |text: &str| match &secrets {
                Some(secrets) => secrets.hide_from_user(text),
                None => text.to_owned(),
            };
            recorder.command_ended(&env, &hide)
        };
        tokio::task::spawn_blocking(work).await.unwrap_or_else(|e| {
            tracing::error!("the end of a command was not recorded: {e}");
            None
        })
    }

    /// Tells the recorder that the turn ended, off the async threads: it
    /// reads the files the turn wrote.
    pub async fn turn_ended(&self) {
        if let Some(recorder) = self.0.clone()
            && let Err(e) = tokio::task::spawn_blocking(move || recorder.turn_ended()).await
        {
            tracing::error!("the end of the turn was not recorded: {e}");
        }
    }
}
