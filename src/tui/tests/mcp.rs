//! The MCP tab of the status box (RFC 0057): `/mcp`, the processes, the
//! tools left out, standard error, restart and stop.

use super::*;
use crate::protocol::{McpLeftOut, McpServerInfo, Payload};
use crate::tui::status::Tab;

fn mcp_server(name: &str, workspace: Option<&str>, state: &str) -> McpServerInfo {
    McpServerInfo {
        name: name.to_owned(),
        workspace: workspace.map(std::path::PathBuf::from),
        state: state.to_owned(),
        reason: None,
        sessions: Vec::new(),
        tools: Vec::new(),
        left_out: Vec::new(),
        stderr: Vec::new(),
    }
}

fn mcp_answer(request: Request, servers: Vec<McpServerInfo>) -> Input {
    Input::Response {
        request,
        result: Ok(Payload::Mcp {
            servers,
            errors: Vec::new(),
        }),
    }
}

fn servers() -> Vec<McpServerInfo> {
    let mut ri3 = mcp_server("ri3", Some("/ws/project"), "ready");
    ri3.tools = vec!["windows".into(), "focus".into()];
    ri3.sessions = vec!["project".into()];
    ri3.left_out = vec![McpLeftOut {
        name: "bad name".into(),
        reason: "the name is not 1 to 64 characters of A-Z, a-z, 0-9, `_` and `-`".into(),
    }];
    ri3.stderr = vec!["listening on stdio".into()];
    let mut web = mcp_server("web", None, "failed");
    web.reason = Some("exited: no config".into());
    web.stderr = vec!["error: no config".into()];
    vec![ri3, web]
}

#[test]
fn mcp_opens_the_tab_and_asks() {
    let mut app = app();
    let effects = command(&mut app, "/mcp");
    assert_eq!(requests(&effects), [Request::McpStatus]);
    assert_eq!(app.status_box.as_ref().map(|b| b.tab), Some(Tab::Mcp));
    assert!(screen(&mut app, 100, 30).contains("asking the server"));
    // Not twice at a time.
    assert!(
        !requests(&app.update(Input::Tick)).contains(&Request::McpStatus),
        "asked twice"
    );
    app.update(mcp_answer(Request::McpStatus, servers()));
    let text = screen(&mut app, 100, 30);
    assert!(
        text.contains("ri3  .  ready  ─ 2 tools  ─ project"),
        "{text}"
    );
    assert!(text.contains("web  -  failed: exited: no config"), "{text}");
    assert!(text.contains("Left out of ri3:"), "{text}");
    assert!(text.contains("listening on stdio"), "{text}");
    // No polling when nothing starts.
    assert!(!requests(&app.update(Input::Tick)).contains(&Request::McpStatus));
    // The Session tab asks for the status once it is shown.
    let effects = app.update(key(KeyCode::Tab));
    assert_eq!(
        requests(&effects),
        [Request::SessionStatus {
            session: "project".into()
        }]
    );
}

#[test]
fn mcp_tab_restarts_and_stops_the_chosen_server() {
    let mut app = app();
    command(&mut app, "/mcp");
    app.update(mcp_answer(Request::McpStatus, servers()));
    app.update(key(KeyCode::Down));
    let text = screen(&mut app, 100, 30);
    assert!(text.contains("Last lines of web:"), "{text}");
    assert!(!text.contains("Left out of ri3"), "{text}");
    assert_eq!(
        requests(&app.update(ch('r'))),
        [Request::McpRestart { name: "web".into() }]
    );
    // One request at a time.
    assert!(requests(&app.update(ch('k'))).is_empty());
    app.update(Input::Response {
        request: Request::McpRestart { name: "web".into() },
        result: Err("no MCP server web in [mcp]".into()),
    });
    assert!(screen(&mut app, 100, 30).contains("no MCP server web in [mcp]"));
    app.update(key(KeyCode::Up));
    assert_eq!(
        requests(&app.update(ch('k'))),
        [Request::McpStop { name: "ri3".into() }]
    );
    let mut stopped = servers();
    stopped[0].state = "starting".into();
    app.update(mcp_answer(Request::McpStop { name: "ri3".into() }, stopped));
    // While one starts, every tick asks again.
    assert!(requests(&app.update(Input::Tick)).contains(&Request::McpStatus));
    assert!(!requests(&app.update(Input::Tick)).contains(&Request::McpStatus));
    app.update(mcp_answer(Request::McpStatus, servers()));
    assert_eq!(requests(&app.update(ch('R'))), [Request::McpStatus]);
}

#[test]
fn mcp_tab_without_servers() {
    let mut app = app();
    command(&mut app, "/mcp");
    app.update(mcp_answer(Request::McpStatus, Vec::new()));
    assert!(screen(&mut app, 100, 24).contains("No MCP server in [mcp] of the user file."));
    assert!(requests(&app.update(ch('r'))).is_empty());
}

#[test]
fn frame_mcp_tab() {
    let mut app = app();
    command(&mut app, "/mcp");
    app.update(mcp_answer(Request::McpStatus, servers()));
    insta::assert_snapshot!(screen(&mut app, 80, 30));
}
