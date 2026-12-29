//! `[tools] disabled` (RFC 0067).

use super::*;

fn off(names: &str) -> Config {
    ok(&with(&format!("[tools]\ndisabled = [{names}]\n")))
}

#[test]
fn disabled_tools_are_read_once_each() {
    assert!(ok(BASE).tools_off.is_empty());
    assert!(ok(BASE).lsp.enabled);
    let config = off("\"fetch_url\", \"todo\", \"ask_user\", \"fetch_url\"");
    assert_eq!(config.tools_off, ["fetch_url", "todo", "ask_user"]);
    assert!(config.lsp.enabled);
    // Every tool with permission rules has a name here.
    for tool in Tool::ALL {
        let config = off(&format!("\"{tool}\""));
        assert_eq!(config.tools_off.first().unwrap(), tool.name());
    }
}

#[test]
fn run_command_takes_command_output_along_and_lsp_its_servers() {
    assert_eq!(
        off("\"run_command\"").tools_off,
        ["run_command", "command_output"]
    );
    assert!(!off("\"lsp\"").lsp.enabled);
}

#[test]
fn disabled_errors_name_the_line() {
    let e = errs(
        &with(
            "[tools]\ndisabled = [\n\"todo\",\n\"fetch\",\n\"report\",\n\"command_output\",\n]\n",
        ),
        None,
    );
    assert_eq!(e.len(), 3, "{e:?}");
    let first = with("").lines().count();
    for (error, text) in e.iter().zip([
        "tools.disabled: unknown tool `fetch`; tools are read_file, ",
        "tools.disabled: `report` cannot be disabled",
        "tools.disabled: `command_output` cannot be disabled on its own; disable `run_command`",
    ]) {
        assert!(error.contains(text), "{error}");
    }
    let line = |error: &str| -> usize {
        let digits = error.split(':').nth(1).unwrap();
        digits.trim().parse().unwrap()
    };
    assert_eq!(line(&e[1]), line(&e[0]) + 1, "{e:?}");
    assert_eq!(line(&e[2]), line(&e[0]) + 2, "{e:?}");
    assert!(line(&e[0]) > first, "{e:?}");
}

#[test]
fn a_project_file_cannot_disable_tools() {
    let e = errs(BASE, Some("[tools]\ndisabled = [\"todo\"]\n"));
    assert!(
        e.iter()
            .any(|e| e.contains("tools: only allowed in the user file")),
        "{e:?}"
    );
}
