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

/// The project directory: `.sprcode` in the workspace.
pub const PROJECT_DIR: &str = ".sprcode";

/// The project directory of `workspace`.
pub fn project_dir(workspace: &Path) -> PathBuf {
    workspace.join(PROJECT_DIR)
}

/// The project directory before 1.2.0, when `sprcode` was `codeagent`; no
/// longer read since 1.3.0 (RFC 0051).
const OLD_PROJECT_DIR: &str = ".codeagent";

/// A warning when `workspace` has the old project directory and no new
/// one: its rules no longer apply, and the user should know.
pub fn old_project_dir_warning(workspace: &Path) -> Option<String> {
    let exists = |dir: &str| std::fs::symlink_metadata(workspace.join(dir)).is_ok();
    (exists(OLD_PROJECT_DIR) && !exists(PROJECT_DIR))
        .then(|| format!("{OLD_PROJECT_DIR}/ is no longer read; rename it to {PROJECT_DIR}/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_project_dir_is_sprcode() {
        let ws = Path::new("/ws");
        assert_eq!(project_dir(ws), Path::new("/ws/.sprcode"));
    }

    #[test]
    fn the_old_project_dir_is_only_warned_about() {
        let tmp = tempfile::tempdir().unwrap();
        let ws = tmp.path();
        assert_eq!(old_project_dir_warning(ws), None);
        std::fs::create_dir(ws.join(".codeagent")).unwrap();
        assert_eq!(
            old_project_dir_warning(ws).as_deref(),
            Some(".codeagent/ is no longer read; rename it to .sprcode/")
        );
        std::fs::create_dir(ws.join(".sprcode")).unwrap();
        assert_eq!(old_project_dir_warning(ws), None);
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
