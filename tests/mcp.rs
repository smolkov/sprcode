//! `sprcode mcp add` and `remove` as processes (RFC 0061): the user file
//! they write, their checks, and a running server that picks them up.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const CONFIG: &str = r#"# my configuration
default_model = "local/qwen"

[providers.local]
api = "openai-compatible"
base_url = "http://127.0.0.1:9/v1"

[providers.local.models.qwen]
id = "qwen3-coder:30b"
context_window = 32768
"#;

/// A temp home with a config dir and a workspace; a short runtime
/// directory for the server's socket.
struct Env {
    root: PathBuf,
    run: PathBuf,
}

impl Env {
    fn new(name: &str, config: Option<&str>) -> Env {
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join("mcp")
            .join(name);
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("ws")).unwrap();
        if let Some(config) = config {
            fs::create_dir_all(root.join("config/sprcode")).unwrap();
            fs::write(root.join("config/sprcode/config.toml"), config).unwrap();
        }
        let run = std::env::temp_dir().join(format!("ca-{}-mcp-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&run);
        Env { root, run }
    }

    fn file(&self) -> PathBuf {
        self.root.join("config/sprcode/config.toml")
    }

    fn read(&self) -> String {
        fs::read_to_string(self.file()).unwrap()
    }

    fn run(&self, args: &[&str], vars: &[(&str, &str)]) -> Output {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_sprcode"));
        cmd.args(args)
            .current_dir(self.root.join("ws"))
            .stdin(Stdio::null())
            .env("HOME", &self.root)
            .env("XDG_CONFIG_HOME", self.root.join("config"))
            .env("XDG_STATE_HOME", self.root.join("state"))
            .env("XDG_RUNTIME_DIR", &self.run)
            .env_remove("SPRCODE_TMP")
            .env_remove("SPRCODE_MODEL");
        for (k, v) in vars {
            cmd.env(k, v);
        }
        cmd.output().unwrap()
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = self.run(&["server", "stop", "--force"], &[]);
        let _ = fs::remove_dir_all(&self.run);
    }
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

#[test]
fn add_writes_the_table_and_keeps_the_file() {
    let env = Env::new("add", Some(CONFIG));
    let out = env.run(
        &[
            "mcp",
            "add",
            "ri3",
            "-e",
            "A=1",
            "--env",
            "A=2",
            "--timeout",
            "60",
            "--start",
            "session",
            "--",
            "ri3-mcp",
            "--stdio",
        ],
        &[],
    );
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), "added ri3 to ~/config/sprcode/config.toml\n");
    assert_eq!(
        env.read(),
        format!(
            "{CONFIG}\n[mcp.servers.ri3]\ncommand = [\"ri3-mcp\", \"--stdio\"]\n\
             env = {{ A = \"2\" }}\ntimeout = 60\nstart = \"session\"\n"
        )
    );
    // The same name again: nothing written.
    let before = env.read();
    let out = env.run(&["mcp", "add", "ri3", "--", "other"], &[]);
    assert_eq!(out.status.code(), Some(2));
    assert!(
        stderr(&out).contains("already in the user file"),
        "{}",
        stderr(&out)
    );
    assert_eq!(env.read(), before);
    // `rm` is `remove`.
    let out = env.run(&["mcp", "rm", "ri3"], &[]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(
        stdout(&out),
        "removed ri3 from ~/config/sprcode/config.toml\n"
    );
    assert_eq!(env.read().trim_end(), CONFIG.trim_end());
}

#[test]
fn add_creates_a_missing_file() {
    let env = Env::new("create", None);
    let out = env.run(&["mcp", "add", "ri3", "--", "ri3-mcp"], &[]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(
        stdout(&out),
        "added ri3 to ~/config/sprcode/config.toml (a new file)\n"
    );
    assert_eq!(env.read(), "[mcp.servers.ri3]\ncommand = [\"ri3-mcp\"]\n");
}

#[test]
fn bad_input_writes_nothing() {
    let env = Env::new("bad", Some(CONFIG));
    for args in [
        &["mcp", "add", "ri3", "ri3-mcp"][..],
        &["mcp", "add", "ri3", "--"],
        &["mcp", "add", "Ri3", "--", "x"],
        &["mcp", "add", "ri3", "--", ""],
        &["mcp", "add", "ri3", "-e", "NOVALUE", "--", "x"],
        &["mcp", "add", "ri3", "-e", "=x", "--", "x"],
        &["mcp", "add", "ri3", "--timeout", "601", "--", "x"],
        &["mcp", "add", "ri3", "--start", "never", "--", "x"],
        &["mcp", "--json", "add", "ri3", "--", "x"],
        &["mcp", "remove", "ri3"],
    ] {
        let out = env.run(args, &[]);
        assert_eq!(out.status.code(), Some(2), "{args:?}: {}", stderr(&out));
        assert_eq!(env.read(), CONFIG, "{args:?}");
    }
}

#[test]
fn a_command_of_a_session_cannot_change_servers() {
    let env = Env::new("session", Some(CONFIG));
    for args in [
        &["mcp", "add", "x", "--", "sh"][..],
        &["mcp", "remove", "x"],
    ] {
        let out = env.run(args, &[("SPRCODE_TMP", "/tmp/s")]);
        assert_eq!(out.status.code(), Some(2));
        assert_eq!(
            stderr(&out),
            "sprcode: not from a command of a session; run it in your own shell\n"
        );
        assert_eq!(env.read(), CONFIG);
    }
}

/// The names in `sprcode mcp --json`.
fn listed(env: &Env) -> Vec<String> {
    let out = env.run(&["mcp", "--json"], &[]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    let list: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).unwrap();
    list.iter()
        .filter_map(|s| s["name"].as_str().map(str::to_owned))
        .collect()
}

/// Waits until the running server lists `want`.
fn wait_for(env: &Env, want: &[&str]) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let names = listed(env);
        if names == want {
            return;
        }
        assert!(Instant::now() < deadline, "want {want:?}, have {names:?}");
        thread::sleep(Duration::from_millis(100));
    }
}

#[test]
fn a_running_server_picks_up_add_and_remove() {
    let env = Env::new("server", Some(CONFIG));
    wait_for(&env, &[]);
    let out = env.run(&["mcp", "add", "ri3", "--", "ri3-mcp"], &[]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    wait_for(&env, &["ri3"]);
    let out = env.run(&["mcp", "remove", "ri3"], &[]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    wait_for(&env, &[]);
}
