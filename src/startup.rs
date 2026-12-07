//! What `sprcode` reads from its process, read once at startup (RFC 0026).
//!
//! [`Startup::from_process`] is the only code that reads the environment
//! variables, the current directory and the temporary directory; everything
//! else gets a [`Startup`] and asks it. Tests build one with
//! [`Startup::from_vars`].

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::io::IsTerminal;
use std::path::{Path, PathBuf};

/// Overrides `default_model`.
pub const MODEL_ENV: &str = "SPRCODE_MODEL";
/// Overrides `tui.theme`.
pub const THEME_ENV: &str = "SPRCODE_THEME";
/// The log filter.
pub const LOG_ENV: &str = "SPRCODE_LOG";
/// The names before 1.2.0 (RFC 0051), read when the new one is not set;
/// removed in the release after.
const OLD_ENV: [(&str, &str); 3] = [
    ("CODEAGENT_MODEL", MODEL_ENV),
    ("CODEAGENT_THEME", THEME_ENV),
    ("CODEAGENT_LOG", LOG_ENV),
];

/// The environment of the process, as `sprcode` uses it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Startup {
    /// Every variable, as it was at startup.
    pub(crate) vars: BTreeMap<OsString, OsString>,
    pub home: Option<PathBuf>,
    /// Absolute, or `None`: a relative one is ignored, as XDG says.
    pub xdg_config_home: Option<PathBuf>,
    pub xdg_state_home: Option<PathBuf>,
    pub xdg_runtime_dir: Option<PathBuf>,
    /// `SPRCODE_MODEL`, not empty.
    pub model: Option<String>,
    /// `SPRCODE_THEME`, not empty.
    pub theme: Option<String>,
    pub current_dir: Option<PathBuf>,
    /// `TMPDIR`, else `/tmp`.
    pub temp_dir: PathBuf,
    pub uid: u32,
    pub stdin_terminal: bool,
    pub stdout_terminal: bool,
    /// The old names read in place of the new ones, for a warning.
    pub old_vars: Vec<&'static str>,
}

impl Default for Startup {
    /// No variables: as [`Startup::from_vars`] with none.
    fn default() -> Startup {
        Startup::from_vars(std::iter::empty::<(OsString, OsString)>())
    }
}

impl Startup {
    /// Reads the process: its variables, directories, user and terminals.
    pub fn from_process() -> Startup {
        let mut startup = Startup::from_vars(std::env::vars_os());
        startup.current_dir = std::env::current_dir().ok();
        startup.temp_dir = std::env::temp_dir();
        startup.uid = nix::unistd::getuid().as_raw();
        startup.stdin_terminal = std::io::stdin().is_terminal();
        startup.stdout_terminal = std::io::stdout().is_terminal();
        startup
    }

    /// A startup with these variables, for tests and for the parts of
    /// [`Startup::from_process`]; no current directory, `/tmp`, user 0, no
    /// terminals.
    pub fn from_vars<K, V>(vars: impl IntoIterator<Item = (K, V)>) -> Startup
    where
        K: Into<OsString>,
        V: Into<OsString>,
    {
        let mut vars: BTreeMap<OsString, OsString> = vars
            .into_iter()
            .map(|(k, v)| (k.into(), v.into()))
            .collect();
        let mut old_vars = Vec::new();
        for (old, new) in OLD_ENV {
            if vars.contains_key(OsStr::new(new)) {
                continue;
            }
            if let Some(value) = vars.get(OsStr::new(old)).cloned() {
                vars.insert(new.into(), value);
                old_vars.push(old);
            }
        }
        let path = |name: &str| {
            vars.get(OsStr::new(name))
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        let absolute = |name: &str| path(name).filter(|p| p.is_absolute());
        let text = |name: &str| {
            vars.get(OsStr::new(name))
                .and_then(|v| v.to_str())
                .filter(|v| !v.trim().is_empty())
                .map(str::to_owned)
        };
        Startup {
            home: path("HOME"),
            xdg_config_home: absolute("XDG_CONFIG_HOME"),
            xdg_state_home: absolute("XDG_STATE_HOME"),
            xdg_runtime_dir: absolute("XDG_RUNTIME_DIR"),
            model: text(MODEL_ENV),
            theme: text(THEME_ENV),
            current_dir: None,
            temp_dir: PathBuf::from("/tmp"),
            uid: 0,
            stdin_terminal: false,
            stdout_terminal: false,
            old_vars,
            vars,
        }
    }

    /// The name of the OS user: `USER`, `LOGNAME`, else the user database's
    /// name for [`Startup::uid`]; `None` when none of them has one.
    pub fn user_name(&self) -> Option<String> {
        let named = |name: &str| self.var(name).filter(|value| !value.trim().is_empty());
        named("USER").or_else(|| named("LOGNAME")).or_else(|| {
            nix::unistd::User::from_uid(nix::unistd::Uid::from_raw(self.uid))
                .ok()
                .flatten()
                .map(|user| user.name)
        })
    }

    /// The warnings for old variable names that were read.
    pub fn old_var_warnings(&self) -> Vec<String> {
        OLD_ENV
            .iter()
            .filter(|(old, _)| self.old_vars.contains(old))
            .map(|(old, new)| format!("{old} is read as {new}; rename it"))
            .collect()
    }

    /// A variable as text; `None` if it is not set or not UTF-8.
    pub fn var(&self, name: &str) -> Option<String> {
        self.vars
            .get(OsStr::new(name))
            .and_then(|v| v.to_str())
            .map(str::to_owned)
    }

    /// A variable as it is.
    pub fn var_os(&self, name: &str) -> Option<&OsStr> {
        self.vars.get(OsStr::new(name)).map(OsString::as_os_str)
    }

    /// [`Startup::var`] as a function, for the code that takes a getter.
    pub fn getenv(&self) -> impl Fn(&str) -> Option<String> + '_ {
        |name| self.var(name)
    }

    /// The variables that are valid UTF-8, as name and value.
    pub fn vars(&self) -> impl Iterator<Item = (String, String)> + '_ {
        self.vars.iter().filter_map(|(name, value)| {
            Some((name.to_str()?.to_owned(), value.to_str()?.to_owned()))
        })
    }

    /// The variables, owned, for a getter that must outlive `self`.
    pub fn getenv_owned(&self) -> impl Fn(&str) -> Option<String> + Send + Sync + 'static {
        let copy = self.clone();
        move |name| copy.var(name)
    }

    /// Without `SPRCODE_MODEL` and `SPRCODE_THEME`: the server's, which takes them
    /// from each client instead.
    pub fn for_server(&self) -> Startup {
        Startup {
            model: None,
            theme: None,
            ..self.clone()
        }
    }

    /// `~/x` for a path in the home directory, for messages.
    pub fn tilde(&self, path: &Path) -> String {
        match self.home.as_deref().and_then(|h| path.strip_prefix(h).ok()) {
            Some(rest) if rest.as_os_str().is_empty() => "~".to_owned(),
            Some(rest) => format!("~/{}", rest.display()),
            None => path.display().to_string(),
        }
    }
}

/// The path of the running `sprcode`, to start a server with.
pub fn current_exe() -> std::io::Result<PathBuf> {
    std::env::current_exe()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variables_and_their_rules() {
        let s = Startup::from_vars([
            ("HOME", "/home/u"),
            ("XDG_CONFIG_HOME", "relative/config"),
            ("XDG_STATE_HOME", "/state"),
            ("XDG_RUNTIME_DIR", ""),
            ("SPRCODE_MODEL", "  "),
            ("SPRCODE_THEME", "nord"),
            ("LANG", "C.UTF-8"),
        ]);
        assert_eq!(s.home.as_deref(), Some(Path::new("/home/u")));
        assert_eq!(s.xdg_config_home, None, "relative: ignored");
        assert_eq!(s.xdg_state_home.as_deref(), Some(Path::new("/state")));
        assert_eq!(s.xdg_runtime_dir, None, "empty: not set");
        assert_eq!(s.model, None, "blank: not set");
        assert_eq!(s.theme.as_deref(), Some("nord"));
        assert_eq!(s.var("LANG").as_deref(), Some("C.UTF-8"));
        assert_eq!(s.var("NOPE"), None);
        assert_eq!((s.getenv())("LANG").as_deref(), Some("C.UTF-8"));
        let server = s.for_server();
        assert_eq!(server.theme, None);
        assert_eq!(server.var("SPRCODE_THEME").as_deref(), Some("nord"));
    }

    #[test]
    fn the_user_name_comes_from_user_then_logname() {
        let s = Startup::from_vars([("USER", "alex"), ("LOGNAME", "other")]);
        assert_eq!(s.user_name().as_deref(), Some("alex"));
        let s = Startup::from_vars([("USER", " "), ("LOGNAME", "other")]);
        assert_eq!(s.user_name().as_deref(), Some("other"));
        // Without either: the user database's name of the uid, here root's.
        let s = Startup::from_vars(std::iter::empty::<(OsString, OsString)>());
        assert_eq!(s.uid, 0);
        assert_eq!(s.user_name().as_deref(), Some("root"));
    }

    #[test]
    fn tilde() {
        let s = Startup::from_vars([("HOME", "/home/u")]);
        assert_eq!(s.tilde(Path::new("/home/u")), "~");
        assert_eq!(s.tilde(Path::new("/home/u/ws/x")), "~/ws/x");
        assert_eq!(s.tilde(Path::new("/opt/x")), "/opt/x");
        assert_eq!(Startup::default().tilde(Path::new("/home/u")), "/home/u");
    }

    #[test]
    fn old_variable_names_are_read_when_the_new_ones_are_unset() {
        let s = Startup::from_vars([
            ("CODEAGENT_MODEL", "a/b"),
            ("CODEAGENT_THEME", "nord"),
            ("SPRCODE_THEME", "dark"),
            ("CODEAGENT_LOG", "debug"),
        ]);
        assert_eq!(s.model.as_deref(), Some("a/b"));
        assert_eq!(s.theme.as_deref(), Some("dark"));
        assert_eq!(s.var(LOG_ENV).as_deref(), Some("debug"));
        assert_eq!(
            s.old_var_warnings(),
            [
                "CODEAGENT_MODEL is read as SPRCODE_MODEL; rename it",
                "CODEAGENT_LOG is read as SPRCODE_LOG; rename it",
            ]
        );
        assert!(Startup::default().old_var_warnings().is_empty());
    }
}
