//! MCP servers of the user file in the sprcode server (RFC 0057): started
//! with a session or a turn, listed, stopped and restarted by requests.

use super::*;
use crate::protocol::McpServerInfo;

/// An MCP server in `sh`: the handshake and one tool, then it waits.
const SERVER: &str = r#"
read l
printf '%s\n' '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-06-18","capabilities":{"tools":{}}}}'
read l
read l
printf '%s\n' '{"jsonrpc":"2.0","id":2,"result":{"tools":[{"name":"env","inputSchema":{"type":"object"}}]}}'
echo "ready on stdio" >&2
while read l; do :; done
"#;

async fn mcp(c: &mut Client, request: Request) -> Vec<McpServerInfo> {
    match c.request(request).await.unwrap() {
        Payload::Mcp { servers, errors } => {
            assert!(errors.is_empty(), "{errors:?}");
            servers
        }
        other => panic!("{other:?}"),
    }
}

/// Asks `mcp_status` until server `name` has a row in `state`.
async fn wait_state(c: &mut Client, name: &str, state: &str) -> McpServerInfo {
    let until = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        let servers = mcp(c, Request::McpStatus).await;
        if let Some(row) = servers.iter().find(|s| s.name == name && s.state == state) {
            return row.clone();
        }
        assert!(std::time::Instant::now() < until, "{servers:?}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn mcp_servers_start_with_a_session_or_a_turn() {
    let fx = Fixture::start(vec![Script::new(vec![say("hi")])]).await;
    let mut c = fx.client("tui", true).await;
    let script = fx.tmp.path().join("mcp.sh");
    fs::write(&script, SERVER).unwrap();
    let script = script.display();
    fs::write(
        &fx.config,
        format!(
            "{CONFIG}\n[mcp.servers.eager]\ncommand = [\"sh\", \"{script}\"]\nstart = \"session\"\n\n\
             [mcp.servers.lazy]\ncommand = [\"sh\", \"{script}\"]\n"
        ),
    )
    .unwrap();
    assert_eq!(notice(&mut c).await, Notice::ConfigReloaded);

    // Listed before they run.
    let servers = mcp(&mut c, Request::McpStatus).await;
    let names: Vec<(&str, &str)> = servers
        .iter()
        .map(|s| (s.name.as_str(), s.state.as_str()))
        .collect();
    assert_eq!(names, [("eager", "stopped"), ("lazy", "stopped")]);
    assert_eq!(servers[0].workspace, None);

    new_session(&mut c, &fx.ws, Some("s")).await;
    let mut eager = wait_state(&mut c, "eager", "ready").await;
    // The script writes its standard error after the tool list: the server
    // may be ready before that line is read.
    let until = std::time::Instant::now() + Duration::from_secs(5);
    while eager.stderr.is_empty() && std::time::Instant::now() < until {
        tokio::time::sleep(Duration::from_millis(20)).await;
        eager = wait_state(&mut c, "eager", "ready").await;
    }
    assert_eq!(eager.tools, ["env"]);
    assert_eq!(eager.sessions, ["s"]);
    // The server keeps the canonical path: on macOS /var is /private/var.
    let ws = fs::canonicalize(&fx.ws).unwrap();
    assert_eq!(eager.workspace.as_deref(), Some(ws.as_path()));
    assert_eq!(eager.stderr, ["ready on stdio"]);
    let servers = mcp(&mut c, Request::McpStatus).await;
    assert_eq!(servers[1].state, "stopped");

    send(&mut c, "s", "hello").await;
    wait_state(&mut c, "lazy", "ready").await;

    let servers = mcp(
        &mut c,
        Request::McpStop {
            name: "eager".into(),
        },
    )
    .await;
    assert_eq!(servers[0].state, "stopped");
    mcp(
        &mut c,
        Request::McpRestart {
            name: "eager".into(),
        },
    )
    .await;
    wait_state(&mut c, "eager", "ready").await;

    let e = c
        .request(Request::McpStop {
            name: "nope".into(),
        })
        .await
        .unwrap_err();
    assert!(e.to_string().contains("no MCP server nope in [mcp]"), "{e}");
    fx.stop().await;
}
