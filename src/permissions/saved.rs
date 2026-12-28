//! Saved "always" answers (RFC 0064; see `spec/config-permissions.md`,
//! "Saved rules"): `allow` rules in `permissions.toml` next to the user file,
//! for one workspace or for every one. Only `sprcode` writes the file.

use std::fs::{self, OpenOptions};
use std::io::Read;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::config::{Pattern, Rule, Source, Tool};

use super::shell;

/// The name of the file, in the directory of the user file.
pub const FILE_NAME: &str = "permissions.toml";
/// The largest file read.
pub const MAX_BYTES: u64 = 1 << 20;
/// The most rules in the file.
pub const MAX_RULES: usize = 1000;
/// The version of the file's format.
const VERSION: i64 = 1;
/// The first line of a file `sprcode` writes.
const HEADER: &str = "# Written by sprcode; see \"sprcode permissions\".\n";

/// The message for a rule refused for saving.
pub const TOO_WIDE: &str =
    "too wide to save; keep it for this session, or write it into the user file";

/// Programs that run whatever they are given, by their name without a
/// version (`python3.12` is `python`): a rule that names one of them with
/// nothing but options after it is not saved.
const WIDE_PROGRAMS: [&str; 28] = [
    "sh", "bash", "zsh", "dash", "fish", "ksh", "mksh", "ash", "csh", "tcsh", "busybox", "eval",
    "source", ".", "su", "ssh", "python", "perl", "ruby", "node", "deno", "bun", "php", "awk",
    "gawk", "mawk", "npx", "bunx",
];

/// Programs that run the command after their own options and values:
/// looked through for the program they run, and too wide alone (`sudo`,
/// `env`, `xargs`).
const WRAPPERS: [&str; 15] = [
    "sudo", "doas", "env", "command", "builtin", "exec", "nice", "nohup", "time", "timeout",
    "xargs", "watch", "setsid", "stdbuf", "ionice",
];

/// The file of saved rules for the user file at `user_file`.
pub fn file_for(user_file: &Path) -> Option<PathBuf> {
    user_file.parent().map(|dir| dir.join(FILE_NAME))
}

/// For how long an "always" answer holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// Every session in this workspace.
    Workspace,
    /// Every session of the user.
    Everywhere,
}

impl Scope {
    /// `this workspace`, `everywhere`.
    pub fn label(self) -> &'static str {
        match self {
            Scope::Workspace => "this workspace",
            Scope::Everywhere => "everywhere",
        }
    }
}

/// One `[[rule]]` of the file.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Entry {
    /// The rule, `run_command(cargo test)`; `None` for an entry without
    /// `allow`.
    pub allow: Option<String>,
    /// `None`: every workspace.
    pub workspace: Option<PathBuf>,
    /// `YYYY-MM-DD`.
    pub added: String,
    /// Keys `sprcode` does not know, such as `deny`: the entry is left
    /// out, and kept when the file is written.
    pub other: toml::Table,
}

impl Entry {
    fn from_table(mut table: toml::Table) -> Entry {
        let mut take = |key: &str| match table.remove(key) {
            Some(toml::Value::String(s)) => Some(Ok(s)),
            Some(other) => Some(Err(other)),
            None => None,
        };
        let allow = take("allow");
        let workspace = take("workspace");
        let added = take("added");
        let mut entry = Entry::default();
        // A value of the wrong type stays among the other keys: the entry
        // is left out and kept as it was.
        match allow {
            Some(Ok(s)) => entry.allow = Some(s),
            Some(Err(v)) => {
                table.insert("allow".into(), v);
            }
            None => {}
        }
        match workspace {
            Some(Ok(s)) => entry.workspace = Some(PathBuf::from(s)),
            Some(Err(v)) => {
                table.insert("workspace".into(), v);
            }
            None => {}
        }
        match added {
            Some(Ok(s)) => entry.added = s,
            Some(Err(v)) => {
                table.insert("added".into(), v);
            }
            None => {}
        }
        entry.other = table;
        entry
    }

    fn to_table(&self) -> toml::Table {
        let mut table = toml::Table::new();
        if let Some(allow) = &self.allow {
            table.insert("allow".into(), toml::Value::String(allow.clone()));
        }
        if let Some(workspace) = &self.workspace {
            table.insert(
                "workspace".into(),
                toml::Value::String(workspace.to_string_lossy().into_owned()),
            );
        }
        if !self.added.is_empty() {
            table.insert("added".into(), toml::Value::String(self.added.clone()));
        }
        for (key, value) in &self.other {
            table.insert(key.clone(), value.clone());
        }
        table
    }

    /// Whether it holds in `workspace` (resolved): the same path, or none.
    pub fn holds_in(&self, workspace: &Path) -> bool {
        self.workspace.as_deref().is_none_or(|w| w == workspace)
    }

    pub fn scope(&self) -> Scope {
        match self.workspace {
            Some(_) => Scope::Workspace,
            None => Scope::Everywhere,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileData {
    version: Option<i64>,
    #[serde(default)]
    rule: Vec<toml::Table>,
}

/// Reads the file: `None` when there is none. An error when it is not a
/// regular file of the user, others may write it, it is too large, does
/// not parse, has too many rules or an unknown version.
pub fn read(file: &Path) -> Result<Option<Vec<Entry>>, String> {
    let Some(text) = read_text(file)? else {
        return Ok(None);
    };
    parse(&text).map(Some)
}

/// The text of the file, after the checks of [`read`].
fn read_text(file: &Path) -> Result<Option<String>, String> {
    let name = file.display();
    if let Some(dir) = file.parent() {
        match check_dir(dir) {
            Ok(()) => {}
            Err(None) => return Ok(None),
            Err(Some(e)) => return Err(e),
        }
    }
    let opened = OpenOptions::new()
        .read(true)
        .custom_flags(nix::fcntl::OFlag::O_NOFOLLOW.bits())
        .open(file);
    let mut opened = match opened {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) if e.raw_os_error() == Some(nix::errno::Errno::ELOOP as i32) => {
            return Err(format!(
                "{name}: a symbolic link; saved rules must be a file"
            ));
        }
        Err(e) => return Err(format!("{name}: {e}")),
    };
    let meta = opened.metadata().map_err(|e| format!("{name}: {e}"))?;
    if !meta.is_file() {
        return Err(format!("{name}: not a regular file"));
    }
    if meta.uid() != nix::unistd::geteuid().as_raw() {
        return Err(format!("{name}: owned by another user"));
    }
    if meta.mode() & 0o022 != 0 {
        return Err(format!(
            "{name}: others may write it; chmod 600 {name} to use it"
        ));
    }
    if meta.len() > MAX_BYTES {
        return Err(format!("{name}: larger than 1 MiB"));
    }
    let mut text = String::new();
    (&mut opened)
        .take(MAX_BYTES + 1)
        .read_to_string(&mut text)
        .map_err(|e| format!("{name}: {e}"))?;
    if text.len() as u64 > MAX_BYTES {
        return Err(format!("{name}: larger than 1 MiB"));
    }
    Ok(Some(text))
}

/// Checks the directory of the file: the user's own, and no one else may
/// write it (the user's own group may), or another user could put a file
/// there or hold the lock.
/// `Err(None)` when it does not exist.
fn check_dir(dir: &Path) -> Result<(), Option<String>> {
    let meta = match fs::metadata(dir) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(None),
        Err(e) => return Err(Some(format!("{}: {e}", dir.display()))),
    };
    if !meta.is_dir() {
        return Err(Some(format!("{}: not a directory", dir.display())));
    }
    if meta.uid() != nix::unistd::geteuid().as_raw() {
        return Err(Some(format!("{}: owned by another user", dir.display())));
    }
    // Group write is fine for the user's own group (a private group, as
    // with a umask of 002); others may not write it.
    let group_writes = meta.mode() & 0o020 != 0 && meta.gid() != nix::unistd::getegid().as_raw();
    if meta.mode() & 0o002 != 0 || group_writes {
        return Err(Some(format!(
            "{}: others may write it; chmod go-w {} to use saved rules",
            dir.display(),
            dir.display()
        )));
    }
    Ok(())
}

/// The entries of a file's text.
pub fn parse(text: &str) -> Result<Vec<Entry>, String> {
    let data: FileData = toml::from_str(text).map_err(|e| e.message().to_owned())?;
    match data.version {
        Some(VERSION) => {}
        Some(v) => return Err(format!("version {v} is not known; this sprcode reads 1")),
        None => return Err("`version` is missing".into()),
    }
    if data.rule.len() > MAX_RULES {
        return Err(format!("more than {MAX_RULES} rules"));
    }
    Ok(data.rule.into_iter().map(Entry::from_table).collect())
}

/// The text of a file with `entries`.
fn render(entries: &[Entry]) -> Result<String, String> {
    let mut root = toml::Table::new();
    root.insert("version".into(), toml::Value::Integer(VERSION));
    root.insert(
        "rule".into(),
        toml::Value::Array(
            entries
                .iter()
                .map(|e| toml::Value::Table(e.to_table()))
                .collect(),
        ),
    );
    let body = toml::to_string(&root).map_err(|e| e.to_string())?;
    Ok(format!("{HEADER}{body}"))
}

/// Why a rule may not be saved for `scope`; `None` when it may.
pub fn refusal(rule: &Rule, scope: Scope) -> Option<String> {
    if too_wide(rule) {
        return Some(TOO_WIDE.to_owned());
    }
    let commands_or_hosts = rule
        .tools
        .iter()
        .all(|t| matches!(t, Tool::RunCommand | Tool::FetchUrl));
    if scope == Scope::Everywhere && !commands_or_hosts {
        return Some(format!(
            "{} names paths, which mean something else in each workspace; save it for this workspace",
            rule.notation()
        ));
    }
    None
}

/// For how long the rules of an "always" answer, in notation, may hold:
/// this session (`None`), then the saved scopes they are narrow enough
/// for. A rule that does not parse may only hold for the session.
pub fn scopes_for(rules: &[String]) -> Vec<Option<Scope>> {
    let mut out = vec![None];
    let parsed: Vec<Rule> = rules
        .iter()
        .filter_map(|r| Rule::parse_session(r, None).ok())
        .collect();
    if parsed.is_empty() || parsed.len() != rules.len() {
        return out;
    }
    for scope in [Scope::Workspace, Scope::Everywhere] {
        if parsed.iter().all(|r| refusal(r, scope).is_none()) {
            out.push(Some(scope));
        }
    }
    out
}

/// Whether a rule is too wide to save: it matches every call of its tool,
/// or names only a program that runs whatever it is given.
pub fn too_wide(rule: &Rule) -> bool {
    if rule.patterns.is_empty() {
        return true;
    }
    rule.patterns.iter().any(|pattern| match pattern {
        Pattern::Command(c) => wide_command(c.text()),
        Pattern::Host(h) => h.text().trim() == "*",
        Pattern::Path(_) => false,
    })
}

fn wide_command(text: &str) -> bool {
    let Ok(mut words) = shell::split_words(text) else {
        return true;
    };
    // `python **` matches what `python` does.
    while words.last().is_some_and(|w| w == "*" || w == "**") {
        words.pop();
    }
    let Some(first) = words.first() else {
        return true;
    };
    if first.contains(['*', '?', '[', '{']) {
        return true;
    }
    // The program, after wrappers and their options and values
    // (`env FOO=1`, `timeout 10`, `nice -n 5`, `sudo -u bob`). An option
    // of a wrapper may take the next word as its value, unless that word
    // is a program of the lists.
    let mut rest = words.iter().map(String::as_str).peekable();
    let mut wrapped = false;
    while let Some(word) = rest.next() {
        let name = program_name(word);
        if WRAPPERS.contains(&name) {
            wrapped = true;
            continue;
        }
        if WIDE_PROGRAMS.contains(&name) {
            // Nothing but options after it, or an option last, which may
            // take the code: `python3 -c`, `perl -w -e`, `node -e`.
            let after: Vec<&str> = rest.collect();
            return after.iter().all(|w| w.starts_with('-'))
                || after.last().is_some_and(|w| w.starts_with('-'));
        }
        if !wrapped {
            return false;
        }
        if word.starts_with('-') {
            if let Some(next) = rest.peek()
                && !next.starts_with('-')
                && !WIDE_PROGRAMS.contains(&program_name(next))
                && !WRAPPERS.contains(&program_name(next))
            {
                rest.next();
            }
            continue;
        }
        if word.contains('=') || looks_like_value(word) {
            continue;
        }
        return false;
    }
    // Only wrappers and their options: `sudo -E`, `env FOO=1`.
    true
}

/// A word's program name without directories and version: `python3.12`
/// and `/usr/bin/python3` are `python`, `php8.2` is `php`.
fn program_name(word: &str) -> &str {
    let name = super::command_pattern::file_name(word);
    let bare = name.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
    if bare.is_empty() { name } else { bare }
}

/// A value of a wrapper: a number or a duration (`10`, `1.5s`, `2m`).
fn looks_like_value(word: &str) -> bool {
    word.trim_end_matches(['s', 'm', 'h', 'd'])
        .chars()
        .all(|c| c.is_ascii_digit() || c == '.')
}

/// The rule of an entry for checking, if it holds in `workspace` and may
/// be saved; otherwise why it is left out.
fn entry_rule(entry: &Entry, home: Option<&Path>) -> Result<Rule, String> {
    let Some(text) = entry.allow.as_deref() else {
        let keys: Vec<&str> = entry.other.keys().map(String::as_str).collect();
        return Err(format!(
            "an entry without `allow` ({}) is left out; only allow rules are saved",
            keys.join(", ")
        ));
    };
    if !entry.other.is_empty() {
        let keys: Vec<&str> = entry.other.keys().map(String::as_str).collect();
        return Err(format!(
            "`{text}` is left out: unknown keys {}",
            keys.join(", ")
        ));
    }
    let mut rule = Rule::parse_session(text, home).map_err(|e| format!("{e}; left out"))?;
    if let Some(why) = refusal(&rule, entry.scope()) {
        return Err(format!("`{text}` is left out: {why}"));
    }
    rule.source = Source::Saved {
        everywhere: entry.workspace.is_none(),
        added: entry.added.clone(),
    };
    Ok(rule)
}

/// The rules of `entries` that hold in `workspace`, and why others that
/// would hold there are left out.
pub fn rules_for(
    entries: &[Entry],
    workspace: &Path,
    home: Option<&Path>,
) -> (Vec<Rule>, Vec<String>) {
    let mut rules = Vec::new();
    let mut problems = Vec::new();
    for entry in entries.iter().filter(|e| e.holds_in(workspace)) {
        match entry_rule(entry, home) {
            Ok(rule) => rules.push(rule),
            Err(why) => problems.push(why),
        }
    }
    (rules, problems)
}

/// The rule's text as the file and the clients compare it: without
/// `allow `, its notation when it parses.
pub fn normalize(text: &str) -> String {
    match Rule::parse_session(text, None) {
        Ok(rule) => rule.notation(),
        Err(_) => text.trim().to_owned(),
    }
}

/// Holds the lock of the file while it is changed.
struct Locked {
    _lock: nix::fcntl::Flock<fs::File>,
}

fn lock(file: &Path) -> Result<Locked, String> {
    let dir = file
        .parent()
        .ok_or_else(|| format!("{}: no directory", file.display()))?;
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?;
    check_dir(dir).map_err(|e| e.unwrap_or_else(|| format!("{}: not found", dir.display())))?;
    let name = file
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let path = dir.join(format!(".{name}.lock"));
    let opened = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(nix::fcntl::OFlag::O_NOFOLLOW.bits())
        .open(&path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let lock = nix::fcntl::Flock::lock(opened, nix::fcntl::FlockArg::LockExclusive)
        .map_err(|(_, e)| format!("{}: {e}", path.display()))?;
    Ok(Locked { _lock: lock })
}

/// Reads the file under the lock, lets `change` change its entries, and
/// writes it again, mode `0600`, when they changed. A file that cannot be
/// read is not written. Returns what `change` returns.
fn change<T>(file: &Path, change: impl FnOnce(&mut Vec<Entry>) -> T) -> Result<T, String> {
    let _locked = lock(file)?;
    let mut entries = read(file)?.unwrap_or_default();
    let before = entries.clone();
    let out = change(&mut entries);
    if entries != before {
        if entries.len() > MAX_RULES {
            return Err(format!("{}: more than {MAX_RULES} rules", file.display()));
        }
        let text = render(&entries)?;
        crate::tools::write_atomic(
            file,
            text.as_bytes(),
            Some(fs::Permissions::from_mode(0o600)),
        )
        .map_err(|e| format!("{}: {e}", file.display()))?;
    }
    Ok(out)
}

/// Saves allow rules for `workspace` (resolved), or for every workspace
/// with `None`. A rule saved already with the same scope is not added
/// again.
pub fn save(
    file: &Path,
    rules: &[String],
    workspace: Option<&Path>,
    added: &str,
) -> Result<(), String> {
    if let Some(workspace) = workspace
        && workspace.to_str().is_none()
    {
        return Err(format!(
            "{}: the workspace path is not UTF-8",
            workspace.display()
        ));
    }
    change(file, |entries| {
        for text in rules {
            let text = normalize(text);
            let known = entries.iter().any(|e| {
                e.allow.as_deref().map(normalize).as_deref() == Some(text.as_str())
                    && e.workspace.as_deref() == workspace
            });
            if !known {
                entries.push(Entry {
                    allow: Some(text),
                    workspace: workspace.map(Path::to_path_buf),
                    added: added.to_owned(),
                    other: toml::Table::new(),
                });
            }
        }
    })
}

/// Removes the saved rule `rule` of `workspace`, or the one for every
/// workspace with `None`. Returns how many entries went.
pub fn remove(file: &Path, rule: &str, workspace: Option<&Path>) -> Result<usize, String> {
    let rule = normalize(rule);
    change(file, |entries| {
        let before = entries.len();
        entries.retain(|e| {
            !(e.allow.as_deref().map(normalize).as_deref() == Some(rule.as_str())
                && e.workspace.as_deref() == workspace)
        });
        before - entries.len()
    })
}

/// What the file looked like when it was read last: a change of any part
/// makes a session read it again.
type Stamp = (Option<SystemTime>, u64, u64);

fn stamp(file: &Path) -> Option<Stamp> {
    let meta = fs::symlink_metadata(file).ok()?;
    Some((meta.modified().ok(), meta.len(), meta.ino()))
}

/// The saved rules of one session: read when the file changes, before each
/// tool call. Shared by the session's turns and its requests.
#[derive(Debug, Default)]
pub struct SavedRules {
    /// `None`: no saved rules (`saved = false`, or no place for the file).
    file: Option<PathBuf>,
    /// The session's workspace, resolved.
    workspace: PathBuf,
    home: Option<PathBuf>,
    state: Mutex<State>,
}

#[derive(Debug, Default)]
struct State {
    read: bool,
    stamp: Option<Stamp>,
    rules: Arc<Vec<Rule>>,
    /// Why the file gives no rules at all.
    error: Option<String>,
    /// Why single rules are left out.
    left_out: Vec<String>,
}

/// What the saved rules of a session are now.
#[derive(Debug, Clone, Default)]
pub struct SavedState {
    pub rules: Arc<Vec<Rule>>,
    pub error: Option<String>,
    pub left_out: Vec<String>,
}

impl SavedRules {
    /// Saved rules from `file` for `workspace` (resolved).
    pub fn new(file: Option<PathBuf>, workspace: &Path, home: Option<PathBuf>) -> SavedRules {
        SavedRules {
            file,
            workspace: workspace.to_path_buf(),
            home,
            state: Mutex::new(State::default()),
        }
    }

    /// The saved rules of a session in `workspace`, with the user file at
    /// `user_file`; none with `saved = false`.
    pub fn for_session(
        user_file: &Path,
        permissions: &crate::config::Permissions,
        workspace: &super::Workspace,
    ) -> SavedRules {
        let file = file_for(user_file).filter(|_| !permissions.saved_off);
        SavedRules::new(
            file,
            workspace.root(),
            workspace.home().map(Path::to_path_buf),
        )
    }

    /// No saved rules: `saved = false`, or a run with nothing to read.
    pub fn off() -> SavedRules {
        SavedRules::default()
    }

    /// The file; `None` when saved rules are off.
    pub fn file(&self) -> Option<&Path> {
        self.file.as_deref()
    }

    pub fn workspace(&self) -> &Path {
        &self.workspace
    }

    /// Reads the file again if it changed. Returns the rules, and the
    /// notices of a new reading: why the file or a rule is left out. Each
    /// is said once, and again after the file changed.
    pub fn refresh(&self) -> (Arc<Vec<Rule>>, Vec<String>) {
        let Some(file) = &self.file else {
            return (Arc::default(), Vec::new());
        };
        let now = stamp(file);
        let mut state = crate::sync::lock(&self.state);
        if state.read && state.stamp == now {
            return (state.rules.clone(), Vec::new());
        }
        state.read = true;
        state.stamp = now;
        let (rules, error, left_out) = match read(file) {
            Ok(None) => (Vec::new(), None, Vec::new()),
            Ok(Some(entries)) => {
                let (rules, left_out) = rules_for(&entries, &self.workspace, self.home.as_deref());
                (rules, None, left_out)
            }
            Err(e) => (
                Vec::new(),
                Some(format!("saved permission rules are not used: {e}")),
                Vec::new(),
            ),
        };
        let mut notices: Vec<String> = error.iter().cloned().collect();
        notices.extend(
            left_out
                .iter()
                .map(|why| format!("saved permission rule: {why}")),
        );
        state.rules = Arc::new(rules);
        state.error = error;
        state.left_out = left_out;
        (state.rules.clone(), notices)
    }

    /// The rules and problems now, the file read again if it changed.
    pub fn state(&self) -> SavedState {
        let (rules, _) = self.refresh();
        let state = crate::sync::lock(&self.state);
        SavedState {
            rules,
            error: state.error.clone(),
            left_out: state.left_out.clone(),
        }
    }
}
