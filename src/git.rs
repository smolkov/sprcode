//! Running `git` safely, for `sprcode commit` (`spec/commit.md`, "Git")
//! and for the git state of a session's workspace (RFC 0050): fixed
//! arguments, no shell, standard input closed, and options that keep the
//! repository's configuration from running programs.

use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{RecvTimeoutError, SyncSender};
use std::time::{Duration, Instant};

use tokio::io::{AsyncRead, AsyncReadExt};
use tokio_util::sync::CancellationToken;

use crate::error::{Error, Result};
use crate::protocol::{GitInfo, GitOperation};

/// Options for every `git` call: no program from the repository's config
/// runs (`spec/commit.md`, "Git").
const SAFE: [&str; 6] = [
    "--no-pager",
    "-c",
    "core.fsmonitor=false",
    "-c",
    "core.quotepath=false",
    "--literal-pathspecs",
];

/// The environment of every `git` call.
const ENV: [(&str, &str); 4] = [
    ("GIT_PAGER", "cat"),
    ("GIT_TERMINAL_PROMPT", "0"),
    ("GIT_OPTIONAL_LOCKS", "0"),
    ("LC_ALL", "C"),
];

/// What one call gave.
pub struct Out {
    pub ok: bool,
    pub text: String,
    pub error: String,
}

/// Runs `git -C dir ARGS` with the safe options, without a shell.
pub fn run(dir: &Path, args: &[&str]) -> Result<Out> {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(SAFE)
        .args(args)
        .envs(ENV)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| match e.kind() {
            io::ErrorKind::NotFound => Error::Failed("git not found".into()),
            _ => Error::Failed(format!("git: {e}")),
        })?;
    Ok(Out {
        ok: output.status.success(),
        text: String::from_utf8_lossy(&output.stdout).into_owned(),
        error: String::from_utf8_lossy(&output.stderr).into_owned(),
    })
}

/// Why a call of [`Private`] gave nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallError {
    /// `git` is not in the `PATH`.
    NotFound,
    TimedOut,
    Cancelled,
    Failed(String),
}

/// How long a call may take, and what stops it before.
#[derive(Debug, Clone)]
pub struct Until {
    pub deadline: Instant,
    pub cancel: CancellationToken,
}

impl Until {
    /// `Err` once the time is over or the work is cancelled.
    pub fn check(&self) -> std::result::Result<(), CallError> {
        if self.cancel.is_cancelled() {
            Err(CallError::Cancelled)
        } else if Instant::now() >= self.deadline {
            Err(CallError::TimedOut)
        } else {
            Ok(())
        }
    }
}

/// The most output of one call of [`Private`].
const PRIVATE_OUTPUT: u64 = 64 << 20;
/// How often a waiting call looks at its [`Until`].
const POLL: Duration = Duration::from_millis(20);

/// A Git repository of the server's own (RFC 0066), apart from the user's:
/// no setting, hook or variable of the user or the workspace counts. The
/// calls block; they run off the async threads.
#[derive(Debug, Clone)]
pub struct Private {
    /// `git`; another program in tests.
    pub program: PathBuf,
    pub git_dir: PathBuf,
    pub work_tree: PathBuf,
    /// The provider keys and [`own_variables`].
    pub remove_env: Vec<String>,
}

impl Private {
    fn command(&self, index: Option<&Path>, args: &[&str]) -> Command {
        // `nice` is replaced by `git`, so stopping it stops `git`.
        let mut command = Command::new("nice");
        command.args(["-n", "10"]).arg(&self.program).args(args);
        for name in &self.remove_env {
            command.env_remove(name);
        }
        command
            .envs(ENV)
            .env("GIT_DIR", &self.git_dir)
            .env("GIT_WORK_TREE", &self.work_tree)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_ATTR_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            // Before Git 2.32 only these keep the user's settings out.
            .env("HOME", "/dev/null")
            .env("XDG_CONFIG_HOME", "/dev/null")
            // References are files; older versions know nothing else.
            .env("GIT_DEFAULT_REF_FORMAT", "files")
            .current_dir(self.git_dir.parent().unwrap_or(&self.git_dir))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(index) = index {
            command.env("GIT_INDEX_FILE", index);
        }
        command
    }

    /// Runs `git ARGS` with `input` and returns its output.
    pub fn call(
        &self,
        index: Option<&Path>,
        args: &[&str],
        input: Vec<u8>,
        until: &Until,
    ) -> std::result::Result<Vec<u8>, CallError> {
        let mut output = None;
        self.stream(
            index,
            args,
            input,
            until,
            |mut out, send| {
                let mut bytes = Vec::new();
                let read = out
                    .by_ref()
                    .take(PRIVATE_OUTPUT + 1)
                    .read_to_end(&mut bytes);
                let _ = send.send(read.map(|_| bytes));
            },
            |read: io::Result<Vec<u8>>| {
                output = Some(read);
                true
            },
        )?;
        match output {
            Some(Ok(bytes)) if bytes.len() as u64 > PRIVATE_OUTPUT => {
                Err(CallError::Failed("git: too much output".into()))
            }
            Some(Ok(bytes)) => Ok(bytes),
            Some(Err(e)) => Err(CallError::Failed(format!("git: {e}"))),
            None => Err(CallError::Failed("git: no output".into())),
        }
    }

    /// Runs `git ARGS` with `input`. `read` turns its output into parts on
    /// a thread of its own, `each` takes them; `false` ends the call.
    pub fn stream<T: Send + 'static>(
        &self,
        index: Option<&Path>,
        args: &[&str],
        input: Vec<u8>,
        until: &Until,
        read: impl FnOnce(std::process::ChildStdout, SyncSender<T>) + Send + 'static,
        mut each: impl FnMut(T) -> bool,
    ) -> std::result::Result<(), CallError> {
        until.check()?;
        let mut child = self
            .command(index, args)
            .spawn()
            .map_err(|e| match e.kind() {
                io::ErrorKind::NotFound => CallError::NotFound,
                _ => CallError::Failed(format!("git: {e}")),
            })?;
        let (Some(mut stdin), Some(stdout), Some(stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            stop(&mut child);
            return Err(CallError::Failed("git: no pipes".into()));
        };
        // Threads of their own, so that no full pipe holds up another.
        let write = std::thread::spawn(move || {
            // It may end before it read everything; its status says so.
            let _ = io::Write::write_all(&mut stdin, &input);
        });
        let error = std::thread::spawn(move || {
            let mut stderr = stderr;
            let mut text = Vec::new();
            let _ = stderr.by_ref().take(64 << 10).read_to_end(&mut text);
            // The rest is read too, so that it does not wait.
            let _ = io::copy(&mut stderr, &mut io::sink());
            String::from_utf8_lossy(&text).into_owned()
        });
        let (send, receive) = std::sync::mpsc::sync_channel(1);
        let reader = std::thread::spawn(move || read(stdout, send));
        let mut ended = false;
        let result = loop {
            if let Err(e) = until.check() {
                break Err(e);
            }
            match receive.recv_timeout(POLL) {
                Ok(part) => {
                    if !each(part) {
                        ended = true;
                        break Ok(());
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break Ok(()),
            }
        };
        // A part that waits to be taken must not hold up its thread.
        drop(receive);
        let status = match &result {
            // The output is closed; the end follows at once.
            Ok(()) => wait(&mut child, until),
            Err(e) => {
                stop(&mut child);
                Err(e.clone())
            }
        };
        let _ = write.join();
        let _ = reader.join();
        let error = error.join().unwrap_or_default();
        let status = status?;
        if status.success() || ended {
            return Ok(());
        }
        // `nice` could not start it.
        if status.code() == Some(127) {
            return Err(CallError::NotFound);
        }
        let what = args.first().copied().unwrap_or("");
        let line = error.lines().last().unwrap_or("").trim();
        Err(CallError::Failed(format!("git {what}: {}", clean(line))))
    }
}

/// Waits for the end of `child`, as long as `until` allows.
fn wait(child: &mut Child, until: &Until) -> std::result::Result<ExitStatus, CallError> {
    let mut pause = Duration::from_micros(200);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) => {}
            Err(e) => {
                stop(child);
                return Err(CallError::Failed(format!("git: {e}")));
            }
        }
        if let Err(e) = until.check() {
            stop(child);
            return Err(e);
        }
        std::thread::sleep(pause);
        pause = (pause * 2).min(POLL);
    }
}

fn stop(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// The variables a [`Private`] repository must not see: every `GIT_*` one
/// among `names`, as `GIT_OBJECT_DIRECTORY` would lead elsewhere.
pub fn own_variables(names: impl Iterator<Item = String>) -> Vec<String> {
    names.filter(|name| name.starts_with("GIT_")).collect()
}

/// The commit `HEAD` of the repository that holds `dir`, the user's;
/// `None` without a repository or a commit. `remove_env` as in [`Private`].
pub fn head(
    program: &Path,
    dir: &Path,
    remove_env: &[String],
    until: &Until,
) -> std::result::Result<Option<String>, CallError> {
    let mut command = Command::new(program);
    command.arg("-C").arg(dir).args(SAFE);
    command.args(["rev-parse", "--verify", "--quiet", "HEAD"]);
    for name in remove_env {
        command.env_remove(name);
    }
    let mut child = command
        .envs(ENV)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| match e.kind() {
            io::ErrorKind::NotFound => CallError::NotFound,
            _ => CallError::Failed(format!("git: {e}")),
        })?;
    // One line: it fits into the pipe.
    let status = wait(&mut child, until)?;
    let mut text = String::new();
    if let Some(out) = child.stdout.take() {
        let _ = out.take(1024).read_to_string(&mut text);
    }
    let id = text.trim();
    Ok((status.success() && !id.is_empty()).then(|| id.to_owned()))
}

/// The time limit of one read of the state.
pub const TIME_LIMIT: Duration = Duration::from_secs(2);

/// The most output one read of the state takes, over all its calls.
pub const OUTPUT_LIMIT: usize = 64 * 1024;

/// The `git` program a server runs for the state, and the time limit of
/// one read; another program in tests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    pub path: std::path::PathBuf,
    pub time_limit: Duration,
}

impl Default for Program {
    fn default() -> Self {
        Program {
            path: "git".into(),
            time_limit: TIME_LIMIT,
        }
    }
}

/// The longest branch name kept, in characters; the clients cut it to
/// their width.
const NAME_LIMIT: usize = 256;

/// Files whose presence names an operation in progress, checked in this
/// order.
const IN_PROGRESS: [(&str, GitOperation); 6] = [
    ("rebase-merge", GitOperation::Rebase),
    ("rebase-apply", GitOperation::Rebase),
    ("MERGE_HEAD", GitOperation::Merge),
    ("CHERRY_PICK_HEAD", GitOperation::CherryPick),
    ("REVERT_HEAD", GitOperation::Revert),
    ("BISECT_LOG", GitOperation::Bisect),
];

/// The git state of a workspace, with what only the status box shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitRead {
    pub info: GitInfo,
    /// The upstream's short name: `origin/main`.
    pub upstream: Option<String>,
}

/// Why there is no git state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoState {
    NotRepository,
    NotFound,
    TimedOut,
    Failed(String),
}

impl NoState {
    /// As the status box shows it.
    pub fn reason(&self) -> String {
        match self {
            NoState::NotRepository => "not a repository".to_owned(),
            NoState::NotFound => "git not found".to_owned(),
            NoState::TimedOut => "timed out".to_owned(),
            NoState::Failed(why) => why.clone(),
        }
    }
}

/// Reads the git state of the repository that holds `dir`, without
/// looking at the work tree or the index, and without writing. `remove_env`
/// are the variables the session's children do not get (the provider
/// keys). At most [`TIME_LIMIT`] and [`OUTPUT_LIMIT`].
pub async fn state(dir: &Path, remove_env: &[String]) -> std::result::Result<GitRead, NoState> {
    state_with(Path::new("git"), TIME_LIMIT, dir, remove_env).await
}

/// [`state`] with another `git` program and time limit, for tests.
pub async fn state_with(
    program: &Path,
    time_limit: Duration,
    dir: &Path,
    remove_env: &[String],
) -> std::result::Result<GitRead, NoState> {
    let mut git = Git {
        program,
        dir,
        remove_env,
        budget: OUTPUT_LIMIT,
    };
    match tokio::time::timeout(time_limit, read(&mut git)).await {
        Ok(result) => result,
        Err(_) => Err(NoState::TimedOut),
    }
}

/// The calls of one read, and what is left of its output budget.
struct Git<'a> {
    program: &'a Path,
    dir: &'a Path,
    remove_env: &'a [String],
    budget: usize,
}

async fn read(git: &mut Git<'_>) -> std::result::Result<GitRead, NoState> {
    let dir = git.dir;
    // Whether this is a repository with a work tree, and the paths that
    // name an operation in progress.
    let mut args = vec!["rev-parse", "--show-toplevel"];
    for (name, _) in IN_PROGRESS {
        args.extend(["--git-path", name]);
    }
    let out = git.call(&args).await?;
    if !out.ok {
        return Err(NoState::NotRepository);
    }
    let mut lines = out.text.lines();
    if lines.next().is_none_or(str::is_empty) {
        return Err(NoState::NotRepository);
    }
    // The paths are relative to `dir` or absolute.
    let operation = lines
        .zip(IN_PROGRESS)
        .find(|(path, _)| dir.join(path).exists())
        .map(|(_, (_, operation))| operation);

    let head = git.call(&["symbolic-ref", "--quiet", "HEAD"]).await?;
    let branch_ref = head.ok.then(|| head.text.trim_end().to_owned());
    let Some(branch_ref) = branch_ref else {
        // A detached head: the short commit.
        let out = git.call(&["rev-parse", "--short", "HEAD"]).await?;
        if !out.ok {
            return Err(NoState::Failed(failed("rev-parse", &out)));
        }
        return Ok(GitRead {
            info: GitInfo {
                branch: clean(out.text.trim()),
                detached: true,
                ahead: None,
                behind: None,
                operation,
            },
            upstream: None,
        });
    };
    let branch = clean(
        branch_ref
            .strip_prefix("refs/heads/")
            .unwrap_or(branch_ref.as_str()),
    );
    // The upstream and how far the branch is from it, as last fetched;
    // nothing without one, and before the first commit.
    let format = "--format=%(refname)%00%(upstream:short)%00%(upstream:track,nobracket)";
    let out = git.call(&["for-each-ref", format, &branch_ref]).await?;
    if !out.ok {
        return Err(NoState::Failed(failed("for-each-ref", &out)));
    }
    let (upstream, ahead, behind) = out
        .text
        .lines()
        .find_map(|line| tracking(line, &branch_ref))
        .unwrap_or_default();
    Ok(GitRead {
        info: GitInfo {
            branch,
            detached: false,
            ahead,
            behind,
            operation,
        },
        upstream,
    })
}

impl Git<'_> {
    /// One call, within what is left of the output budget.
    async fn call(&mut self, args: &[&str]) -> std::result::Result<Out, NoState> {
        let mut command = tokio::process::Command::new(self.program);
        command
            .arg("-C")
            .arg(self.dir)
            .args(SAFE)
            .args(args)
            .envs(ENV)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        for name in self.remove_env {
            command.env_remove(name);
        }
        let mut child = command.spawn().map_err(|e| match e.kind() {
            io::ErrorKind::NotFound => NoState::NotFound,
            _ => NoState::Failed(format!("git: {e}")),
        })?;
        let (Some(stdout), Some(stderr)) = (child.stdout.take(), child.stderr.take()) else {
            return Err(NoState::Failed("git: no output".to_owned()));
        };
        let limit = self.budget;
        let (text, error) = tokio::join!(take(stdout, limit), take(stderr, limit));
        let (text, error) = (text?, error?);
        let used = text.len() + error.len();
        if used > limit {
            return Err(NoState::Failed("git: too much output".to_owned()));
        }
        self.budget = limit - used;
        let status = child
            .wait()
            .await
            .map_err(|e| NoState::Failed(format!("git: {e}")))?;
        Ok(Out {
            ok: status.success(),
            text: String::from_utf8_lossy(&text).into_owned(),
            error: String::from_utf8_lossy(&error).into_owned(),
        })
    }
}

/// Up to `limit + 1` bytes of `reader`: one more than allowed says it was
/// too much.
async fn take(
    reader: impl AsyncRead + Unpin,
    limit: usize,
) -> std::result::Result<Vec<u8>, NoState> {
    let mut bytes = Vec::new();
    let most = u64::try_from(limit).unwrap_or(u64::MAX).saturating_add(1);
    reader
        .take(most)
        .read_to_end(&mut bytes)
        .await
        .map_err(|e| NoState::Failed(format!("git: {e}")))?;
    Ok(bytes)
}

fn failed(what: &str, out: &Out) -> String {
    let error = out.error.lines().next().unwrap_or("").trim();
    if error.is_empty() {
        format!("git {what} failed")
    } else {
        format!("git {what}: {}", clean(error))
    }
}

/// A line of `for-each-ref`: the ref, its upstream's short name and
/// `ahead 2, behind 1`; `None` for another ref.
fn tracking(line: &str, branch_ref: &str) -> Option<(Option<String>, Option<u32>, Option<u32>)> {
    let mut fields = line.split('\0');
    if fields.next()? != branch_ref {
        return None;
    }
    let upstream = fields.next().unwrap_or("");
    if upstream.is_empty() {
        return Some((None, None, None));
    }
    let mut ahead = None;
    let mut behind = None;
    for part in fields.next().unwrap_or("").split(',') {
        let mut words = part.split_whitespace();
        let (Some(word), Some(count)) = (words.next(), words.next()) else {
            continue;
        };
        let count = count.parse().ok();
        match word {
            "ahead" => ahead = count,
            "behind" => behind = count,
            _ => {}
        }
    }
    Some((Some(clean(upstream)), ahead, behind))
}

/// A name from the repository, safe for a terminal: without escape
/// sequences and control characters (newlines and tabs too), and at most
/// [`NAME_LIMIT`] characters.
pub fn clean(name: &str) -> String {
    crate::text::safe::terminal(name)
        .chars()
        .filter(|c| !c.is_control())
        .take(NAME_LIMIT)
        .collect()
}

#[cfg(test)]
mod tests;
