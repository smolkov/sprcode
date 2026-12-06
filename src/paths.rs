//! Every directory and file `sprcode` uses, from the [`Startup`] (RFC 0026;
//! see `spec/config.md`, "Files", and `spec/sessions.md`, "Server").

use std::path::{Path, PathBuf};

use crate::startup::Startup;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Paths {
    /// `--config FILE`, else `$XDG_CONFIG_HOME/sprcode/config.toml`, else
    /// `~/.config/sprcode/config.toml`; `None` without either variable.
    pub user_file: Option<PathBuf>,
    /// `$XDG_STATE_HOME/sprcode`, else `~/.local/state/sprcode`.
    pub state: Option<PathBuf>,
    /// The saved sessions, in the state directory.
    pub sessions: Option<PathBuf>,
    /// The log file, in the state directory.
    pub log: Option<PathBuf>,
    /// `$XDG_RUNTIME_DIR/sprcode`, else `/tmp/sprcode-$UID`.
    pub runtime: PathBuf,
    pub socket: PathBuf,
    pub lock: PathBuf,
}

impl Paths {
    pub fn new(startup: &Startup, config_file: Option<&Path>) -> Paths {
        let user_file = match config_file {
            Some(file) => Some(file.to_path_buf()),
            None => startup
                .xdg_config_home
                .clone()
                .or_else(|| startup.home.as_ref().map(|h| h.join(".config")))
                .map(|base| base.join("sprcode").join("config.toml")),
        };
        let state = startup
            .xdg_state_home
            .clone()
            .or_else(|| startup.home.as_ref().map(|h| h.join(".local/state")))
            .map(|base| base.join("sprcode"));
        let runtime = match &startup.xdg_runtime_dir {
            Some(dir) => dir.join("sprcode"),
            None => startup.temp_dir.join(format!("sprcode-{}", startup.uid)),
        };
        Paths {
            user_file,
            sessions: state.as_ref().map(|s| s.join("sessions")),
            log: state.as_ref().map(|s| s.join("sprcode.log")),
            state,
            socket: runtime.join("server.sock"),
            lock: runtime.join("server.lock"),
            runtime,
        }
    }

    /// The paths of the server's runtime directory `dir`, for a server or
    /// client told where it is (tests).
    pub fn in_runtime(dir: &Path) -> Paths {
        Paths {
            socket: dir.join("server.sock"),
            lock: dir.join("server.lock"),
            runtime: dir.to_path_buf(),
            ..Paths::default()
        }
    }
}

/// The name before 1.2.0, when `sprcode` was `codeagent` (RFC 0051). The
/// move and the fallbacks of the old name are removed in the release after.
pub const OLD_NAME: &str = "codeagent";
const NAME: &str = "sprcode";
/// The project directory: `.sprcode` in the workspace.
pub const PROJECT_DIR: &str = ".sprcode";
/// The project directory before 1.2.0, read when there is no `.sprcode`.
pub const OLD_PROJECT_DIR: &str = ".codeagent";

/// The project directory of `workspace`: `.sprcode`, or `.codeagent` when
/// only that one exists; the flag says it is the old one.
pub fn project_dir(workspace: &Path) -> (PathBuf, bool) {
    let new = workspace.join(PROJECT_DIR);
    let old = workspace.join(OLD_PROJECT_DIR);
    if std::fs::symlink_metadata(&new).is_err() && std::fs::symlink_metadata(&old).is_ok() {
        (old, true)
    } else {
        (new, false)
    }
}

/// The warning for a workspace that still has the old project directory.
pub fn old_project_dir_warning() -> String {
    format!("{OLD_PROJECT_DIR}/ is read as {PROJECT_DIR}/; rename it")
}

/// What [`move_old_dirs`] did with one directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Moved {
    /// Renamed from the first path to the second.
    Done(PathBuf, PathBuf),
    /// Left where it is, and why.
    Kept(PathBuf, String),
}

/// Moves the configuration and state directories of `codeagent` to their
/// new names, once: only when the old one is a directory and the new one
/// does not exist. The state stays while a server of `codeagent` still
/// runs, as it writes there; the log in it gets the new name. Never fails;
/// problems are in the result.
pub fn move_old_dirs(startup: &Startup) -> Vec<Moved> {
    let config = startup
        .xdg_config_home
        .clone()
        .or_else(|| startup.home.as_ref().map(|h| h.join(".config")));
    let state = startup
        .xdg_state_home
        .clone()
        .or_else(|| startup.home.as_ref().map(|h| h.join(".local/state")));
    let old_runtime = match &startup.xdg_runtime_dir {
        Some(dir) => dir.join(OLD_NAME),
        None => startup.temp_dir.join(format!("{OLD_NAME}-{}", startup.uid)),
    };
    let mut moved = Vec::new();
    if let Some(base) = config {
        move_dir(&base.join(OLD_NAME), &base.join(NAME), None, &mut moved);
    }
    if let Some(base) = state {
        let running = old_server_runs(&old_runtime.join("server.sock"));
        move_dir(
            &base.join(OLD_NAME),
            &base.join(NAME),
            running
                .then_some("a codeagent server still runs; stop it with `codeagent server stop`"),
            &mut moved,
        );
        let log = base.join(NAME).join(format!("{OLD_NAME}.log"));
        let new_log = base.join(NAME).join(format!("{NAME}.log"));
        if moved
            .iter()
            .any(|m| matches!(m, Moved::Done(_, new) if new == &base.join(NAME)))
            && std::fs::symlink_metadata(&new_log).is_err()
        {
            // Only a log: a failure leaves the old one, which is harmless.
            let _ = std::fs::rename(&log, &new_log);
        }
    }
    moved
}

fn move_dir(old: &Path, new: &Path, keep: Option<&str>, moved: &mut Vec<Moved>) {
    let is_dir = std::fs::symlink_metadata(old).is_ok_and(|m| m.is_dir());
    if !is_dir || std::fs::symlink_metadata(new).is_ok() {
        return;
    }
    if let Some(why) = keep {
        moved.push(Moved::Kept(old.to_path_buf(), why.to_owned()));
        return;
    }
    match std::fs::rename(old, new) {
        Ok(()) => moved.push(Moved::Done(old.to_path_buf(), new.to_path_buf())),
        Err(e) => moved.push(Moved::Kept(old.to_path_buf(), e.to_string())),
    }
}

/// Whether a server answers on the socket.
fn old_server_runs(socket: &Path) -> bool {
    std::os::unix::net::UnixStream::connect(socket).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home(root: &Path) -> Startup {
        let mut s = Startup::from_vars([("HOME", root.as_os_str())]);
        s.temp_dir = root.join("tmp");
        s
    }

    #[test]
    fn old_dirs_move_once() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        std::fs::create_dir_all(root.join(".config/codeagent")).unwrap();
        std::fs::write(root.join(".config/codeagent/config.toml"), "x").unwrap();
        std::fs::create_dir_all(root.join(".local/state/codeagent/sessions")).unwrap();
        std::fs::write(root.join(".local/state/codeagent/codeagent.log"), "l").unwrap();
        let moved = move_old_dirs(&home(root));
        assert_eq!(
            moved,
            [
                Moved::Done(root.join(".config/codeagent"), root.join(".config/sprcode")),
                Moved::Done(
                    root.join(".local/state/codeagent"),
                    root.join(".local/state/sprcode")
                ),
            ]
        );
        assert!(root.join(".config/sprcode/config.toml").is_file());
        assert!(root.join(".local/state/sprcode/sessions").is_dir());
        assert!(root.join(".local/state/sprcode/sprcode.log").is_file());
        assert!(!root.join(".local/state/sprcode/codeagent.log").exists());
        // Once: nothing is left to move.
        assert!(move_old_dirs(&home(root)).is_empty());
        // A new directory is never replaced.
        std::fs::create_dir_all(root.join(".config/codeagent")).unwrap();
        assert!(move_old_dirs(&home(root)).is_empty());
        assert!(root.join(".config/codeagent").is_dir());
    }

    #[test]
    fn the_state_stays_while_an_old_server_runs() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        std::fs::create_dir_all(root.join(".local/state/codeagent")).unwrap();
        let s = home(root);
        let runtime = root.join("tmp").join(format!("codeagent-{}", s.uid));
        std::fs::create_dir_all(&runtime).unwrap();
        let _listener =
            std::os::unix::net::UnixListener::bind(runtime.join("server.sock")).unwrap();
        let moved = move_old_dirs(&s);
        assert!(
            matches!(&moved[..], [Moved::Kept(p, why)] if p.ends_with(".local/state/codeagent") && why.contains("codeagent server stop")),
            "{moved:?}"
        );
        assert!(root.join(".local/state/codeagent").is_dir());
    }

    /// The fallbacks to `codeagent` live for one release (RFC 0051).
    #[test]
    fn the_old_name_goes_after_1_2() {
        let version = env!("CARGO_PKG_VERSION");
        let mut parts = version.split('.').map(|p| p.parse::<u32>().unwrap());
        let (major, minor) = (parts.next().unwrap(), parts.next().unwrap());
        assert!(
            (major, minor) <= (1, 2),
            "{version}: remove the move from `codeagent` (paths.rs), the old \
             variables (startup.rs), `.codeagent/`, the `codeagent:` agent key, the \
             old hidden directories (child.rs), the Debian `conflicts`, and \
             their spec and readme text; see tests/ci.sh"
        );
    }

    #[test]
    fn the_old_project_dir_is_read_only_without_a_new_one() {
        let tmp = tempfile::tempdir().unwrap();
        let ws = tmp.path();
        assert_eq!(project_dir(ws), (ws.join(".sprcode"), false));
        std::fs::create_dir(ws.join(".codeagent")).unwrap();
        assert_eq!(project_dir(ws), (ws.join(".codeagent"), true));
        std::fs::create_dir(ws.join(".sprcode")).unwrap();
        assert_eq!(project_dir(ws), (ws.join(".sprcode"), false));
    }

    #[test]
    fn from_xdg_variables() {
        let mut s = Startup::from_vars([
            ("HOME", "/home/u"),
            ("XDG_CONFIG_HOME", "/cfg"),
            ("XDG_STATE_HOME", "/st"),
            ("XDG_RUNTIME_DIR", "/run/user/7"),
        ]);
        s.uid = 7;
        let p = Paths::new(&s, None);
        assert_eq!(
            p.user_file.as_deref(),
            Some(Path::new("/cfg/sprcode/config.toml"))
        );
        assert_eq!(p.state.as_deref(), Some(Path::new("/st/sprcode")));
        assert_eq!(
            p.sessions.as_deref(),
            Some(Path::new("/st/sprcode/sessions"))
        );
        assert_eq!(p.log.as_deref(), Some(Path::new("/st/sprcode/sprcode.log")));
        assert_eq!(p.runtime, Path::new("/run/user/7/sprcode"));
        assert_eq!(p.socket, Path::new("/run/user/7/sprcode/server.sock"));
        assert_eq!(p.lock, Path::new("/run/user/7/sprcode/server.lock"));
    }

    #[test]
    fn from_home_and_temp() {
        let mut s = Startup::from_vars([("HOME", "/home/u"), ("XDG_STATE_HOME", "rel")]);
        s.uid = 1000;
        s.temp_dir = PathBuf::from("/var/tmp");
        let p = Paths::new(&s, None);
        assert_eq!(
            p.user_file.as_deref(),
            Some(Path::new("/home/u/.config/sprcode/config.toml"))
        );
        assert_eq!(
            p.state.as_deref(),
            Some(Path::new("/home/u/.local/state/sprcode"))
        );
        assert_eq!(p.runtime, Path::new("/var/tmp/sprcode-1000"));
        let p = Paths::new(&s, Some(Path::new("/x/c.toml")));
        assert_eq!(p.user_file.as_deref(), Some(Path::new("/x/c.toml")));
    }

    #[test]
    fn without_home() {
        let p = Paths::new(&Startup::default(), None);
        assert_eq!(p.user_file, None);
        assert_eq!(p.state, None);
        assert_eq!(p.log, None);
        assert_eq!(p.runtime, Path::new("/tmp/sprcode-0"));
    }
}
