use super::*;

fn sandbox(network: bool, hide: Vec<PathBuf>) -> Sandbox {
    Sandbox { network, hide }
}

#[test]
fn bwrap_arguments_bind_the_writable_dirs_after_the_hidden_ones() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("secrets");
    std::fs::create_dir(&dir).unwrap();
    let file = tmp.path().join(".netrc");
    std::fs::write(&file, "machine x").unwrap();
    let gone = tmp.path().join("missing");
    let ws = tmp.path().join("ws");
    let writable = Writable {
        dirs: vec![ws.clone()],
    };
    let args = bwrap_args(
        &sandbox(false, vec![dir.clone(), file.clone(), gone]),
        &ws,
        &writable,
    );
    let s = |p: &Path| p.to_string_lossy().into_owned();
    let mut want: Vec<String> = [
        "--die-with-parent",
        "--new-session",
        "--unshare-pid",
        "--ro-bind",
        "/",
        "/",
        "--dev",
        "/dev",
        "--proc",
        "/proc",
        "--tmpfs",
        "/tmp",
        "--unshare-net",
        "--tmpfs",
    ]
    .iter()
    .map(|a| (*a).to_owned())
    .collect();
    want.extend([s(&dir), "--ro-bind".into(), "/dev/null".into(), s(&file)]);
    want.extend(["--bind".into(), s(&ws), s(&ws), "--chdir".into(), s(&ws)]);
    assert_eq!(args, want);
    // With the network, no `--unshare-net`.
    let args = bwrap_args(&sandbox(true, vec![]), &ws, &writable);
    assert!(!args.contains(&"--unshare-net".to_owned()));
}

#[test]
fn removed_variables_come_from_the_providers_and_the_known_list() {
    let config = crate::config::load_for_test(
        r#"
default_model = "p/m"

[providers.p]
api = "anthropic"
api_key_env = "MY_ANTHROPIC_KEY"

[providers.p.models.m]
id = "m"
context_window = 1000

[run_command]
keep_env = ["OPENAI_API_KEY"]
"#,
    );
    let names = removed_env(&config);
    assert!(names.contains(&"ANTHROPIC_API_KEY".to_owned()));
    assert!(names.contains(&"GEMINI_API_KEY".to_owned()));
    assert!(names.contains(&"MY_ANTHROPIC_KEY".to_owned()));
    assert!(!names.contains(&"OPENAI_API_KEY".to_owned()), "kept");
    assert!(!names.contains(&"GITHUB_TOKEN".to_owned()), "tasks need it");
}

#[test]
fn the_shell_command_removes_the_variables() {
    let children = Children {
        remove_env: vec!["ANTHROPIC_API_KEY".into()],
        sandbox: None,
    };
    let command = shell(&children, "true", Path::new("/"), &Writable::default());
    let removed: Vec<_> = command
        .as_std()
        .get_envs()
        .filter(|(_, v)| v.is_none())
        .map(|(k, _)| k.to_string_lossy().into_owned())
        .collect();
    assert_eq!(removed, ["ANTHROPIC_API_KEY"]);
    assert_eq!(command.as_std().get_program(), "sh");
}

#[test]
fn a_missing_bwrap_is_said_and_nothing_runs_without_the_sandbox() {
    let children = Children {
        remove_env: vec![],
        sandbox: Some(sandbox(true, vec![])),
    };
    let mut command = shell(&children, "true", Path::new("/"), &Writable::default());
    assert_eq!(command.as_std().get_program(), "bwrap");
    command.env("PATH", "/nonexistent");
    let e = command.spawn().unwrap_err();
    assert_eq!(
        start_error(&children, &e).unwrap(),
        "sandbox: bwrap not found; install bubblewrap or set sandbox.enabled = false"
    );
    assert_eq!(start_error(&Children::default(), &e), None);
}

#[test]
fn the_old_codeagent_directories_are_hidden_too() {
    let home = Path::new("/home/u");
    let out = hidden(Some(home), None, Path::new("/run/x"), &[]);
    for rel in [
        ".config/sprcode",
        ".config/codeagent",
        ".local/state/codeagent",
    ] {
        assert!(out.contains(&home.join(rel)), "{rel}: {out:?}");
    }
}

#[test]
fn a_hidden_place_in_a_writable_directory_stays_hidden() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    let ssh = home.join(".ssh");
    let runtime = tmp.path().join("run");
    let scratch = runtime.join("scratch");
    std::fs::create_dir_all(&ssh).unwrap();
    std::fs::create_dir_all(&scratch).unwrap();
    let writable = Writable {
        dirs: vec![home.clone(), scratch.clone()],
    };
    let args = bwrap_args(
        &sandbox(true, vec![runtime.clone(), ssh.clone()]),
        &home,
        &writable,
    );
    let at = |flag: &str, p: &Path| {
        let p = p.to_string_lossy().into_owned();
        args.windows(2)
            .position(|w| w[0] == flag && w[1] == p)
            .unwrap_or_else(|| panic!("{flag} {p}: {args:?}"))
    };
    // The home directory is bound before its .ssh is hidden; the runtime
    // directory is hidden before the scratch directory in it is bound.
    assert!(at("--bind", &home) < at("--tmpfs", &ssh));
    assert!(at("--tmpfs", &runtime) < at("--bind", &scratch));
}

#[test]
fn the_config_directory_in_use_is_hidden() {
    let home = Path::new("/home/u");
    assert_eq!(
        config_places(Path::new("/srv/conf/sprcode/config.toml"), Some(home)),
        [PathBuf::from("/srv/conf/sprcode")]
    );
    // In the home directory itself: only the two files.
    assert_eq!(
        config_places(Path::new("/home/u/sprcode.toml"), Some(home)),
        [
            PathBuf::from("/home/u/sprcode.toml"),
            PathBuf::from("/home/u/permissions.toml"),
        ]
    );
    assert!(config_places(Path::new("/config.toml"), Some(home)).is_empty());
    assert!(config_places(Path::new("config.toml"), Some(home)).is_empty());
}

/// With `bwrap` and user namespaces: a command in a workspace that holds
/// a hidden place neither sees nor writes it.
#[test]
fn bwrap_keeps_a_hidden_place_in_the_workspace_hidden() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = tmp.path().canonicalize().unwrap();
    let hidden_dir = ws.join(".config/sprcode");
    std::fs::create_dir_all(&hidden_dir).unwrap();
    std::fs::write(hidden_dir.join("permissions.toml"), "secret").unwrap();
    let writable = Writable {
        dirs: vec![ws.clone()],
    };
    let mut args = bwrap_args(&sandbox(true, vec![hidden_dir.clone()]), &ws, &writable);
    args.extend([
        "--".into(),
        "sh".into(),
        "-c".into(),
        "cat .config/sprcode/permissions.toml; echo x > .config/sprcode/permissions.toml".into(),
    ]);
    let out = match std::process::Command::new("bwrap").args(&args).output() {
        Ok(out) => out,
        Err(e) => {
            eprintln!("skipped: bwrap not found: {e}");
            return;
        }
    };
    let stderr = String::from_utf8_lossy(&out.stderr);
    if stderr.contains("bwrap:") {
        eprintln!("skipped: bwrap cannot run here: {stderr}");
        return;
    }
    assert!(!String::from_utf8_lossy(&out.stdout).contains("secret"));
    assert_eq!(
        std::fs::read_to_string(hidden_dir.join("permissions.toml")).unwrap(),
        "secret"
    );
}
