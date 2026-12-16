//! `sprcode mcp add` and `remove` on the user file (RFC 0061).

use std::os::unix::fs::{PermissionsExt, symlink};

use super::*;
use crate::config::edit::McpEntry;

fn ri3() -> McpEntry {
    McpEntry {
        command: vec!["ri3-mcp".into(), "--stdio".into()],
        ..McpEntry::default()
    }
}

#[test]
fn a_server_is_added_to_a_file_that_loads() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    fs::write(&path, format!("# keep me\n{BASE}")).unwrap();
    let options = save_options(dir.path(), Environment::default());
    assert!(!save_mcp_server(&options, &path, "ri3", &ri3()).unwrap());
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.starts_with("# keep me\n"), "{text}");
    let config = load(&options).unwrap();
    let server = config.mcp.servers.get("ri3").unwrap();
    assert_eq!(server.command, ["ri3-mcp", "--stdio"]);
    assert_eq!(server.start, McpStart::FirstUse);
    // A second add of the name writes nothing.
    let e = save_mcp_server(&options, &path, "ri3", &ri3()).unwrap_err();
    assert!(e.contains("already in the user file"), "{e}");
    assert_eq!(fs::read_to_string(&path).unwrap(), text);
    // Remove brings the file back.
    remove_mcp_server(&options, &path, "ri3").unwrap();
    assert_eq!(
        fs::read_to_string(&path).unwrap().trim_end(),
        format!("# keep me\n{BASE}").trim_end()
    );
}

#[test]
fn an_invalid_server_leaves_the_file_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    fs::write(&path, BASE).unwrap();
    let options = save_options(dir.path(), Environment::default());
    for (name, entry) in [
        ("Bad_Name", ri3()),
        (
            "ri3",
            McpEntry {
                command: vec![String::new()],
                ..McpEntry::default()
            },
        ),
        (
            "ri3",
            McpEntry {
                timeout: Some(0),
                ..ri3()
            },
        ),
        (
            "ri3",
            McpEntry {
                start: Some("never".into()),
                ..ri3()
            },
        ),
    ] {
        assert!(save_mcp_server(&options, &path, name, &entry).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), BASE);
    }
    let e = remove_mcp_server(&options, &path, "ri3").unwrap_err();
    assert_eq!(e, "ri3: not in [mcp] of the user file");
}

#[test]
fn a_missing_file_is_created_for_its_owner_only() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sprcode/config.toml");
    let options = LoadOptions {
        config_file: Some(path.clone()),
        workspace: dir.path().join("ws"),
        env: Environment::default(),
    };
    let e = remove_mcp_server(&options, &path, "ri3").unwrap_err();
    assert_eq!(e, "ri3: not in [mcp] of the user file");
    assert!(!path.exists());
    assert!(save_mcp_server(&options, &path, "ri3", &ri3()).unwrap());
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "[mcp.servers.ri3]\ncommand = [\"ri3-mcp\", \"--stdio\"]\n"
    );
    let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    // The file has only servers and does not load as a whole; a second
    // server is still added, and a bad one is still refused.
    let web = McpEntry {
        command: vec!["web-mcp".into()],
        ..McpEntry::default()
    };
    assert!(!save_mcp_server(&options, &path, "web", &web).unwrap());
    assert!(save_mcp_server(&options, &path, "BAD", &web).is_err());
    remove_mcp_server(&options, &path, "ri3").unwrap();
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "[mcp.servers.web]\ncommand = [\"web-mcp\"]\n"
    );
}

#[test]
fn a_link_is_written_through() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("real.toml");
    fs::write(&target, BASE).unwrap();
    let path = dir.path().join("config.toml");
    symlink(&target, &path).unwrap();
    let options = save_options(dir.path(), Environment::default());
    save_mcp_server(&options, &path, "ri3", &ri3()).unwrap();
    assert!(
        fs::symlink_metadata(&path)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert!(
        fs::read_to_string(&target)
            .unwrap()
            .contains("[mcp.servers.ri3]")
    );
}
