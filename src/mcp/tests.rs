use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, duplex, split};
use tokio_util::sync::CancellationToken;

use super::fake::*;
use super::pool::{Pool, PoolState};
use super::server::{Server, Setup, State, call_result, check_tools};
use super::*;
use crate::config::{Mcp, McpServer, McpStart};
use crate::lsp::transport::read_line_message;

fn setup(timeout: Duration) -> Setup {
    Setup {
        name: "fake".into(),
        command: vec!["fake-mcp".into()],
        env: Vec::new(),
        workspace: PathBuf::from("/tmp"),
        timeout,
        remove_env: Vec::new(),
    }
}

async fn server_with(handler: Handler, timeout: Duration) -> (Server, Fake) {
    let (fake, reader, writer) = Fake::start(handler);
    let server = Server::over(&setup(timeout), reader, writer).await.unwrap();
    (server, fake)
}

async fn server() -> (Server, Fake) {
    server_with(standard(), Duration::from_secs(5)).await
}

async fn start_err(handler: Handler) -> Error {
    let (_fake, reader, writer) = Fake::start(handler);
    match Server::over(&setup(Duration::from_secs(5)), reader, writer).await {
        Ok(_) => panic!("started"),
        Err(err) => err,
    }
}

#[tokio::test]
async fn handshake_lists_the_tools() {
    let (server, fake) = server().await;
    let init = fake.wait_for("initialize").await;
    assert_eq!(init["protocolVersion"], PROTOCOL_VERSION);
    assert_eq!(init["capabilities"], json!({}));
    assert_eq!(init["clientInfo"]["name"], "sprcode");
    assert_eq!(
        fake.methods(),
        ["initialize", "notifications/initialized", "tools/list"]
    );
    assert_eq!(server.state(), State::Ready);
    let names: Vec<String> = server.tools().offered.into_iter().map(|t| t.name).collect();
    assert_eq!(names, ["echo", "slow"]);
    assert_eq!(server.tools().offered[0].description, "The echo tool.");
}

#[tokio::test]
async fn an_older_protocol_version_is_accepted() {
    let handler: Handler = Arc::new(|method, _| match method {
        "initialize" => Some(Ok(initialize_answer("2025-03-26"))),
        "tools/list" => Some(Ok(json!({"tools": []}))),
        _ => None,
    });
    let (server, _fake) = server_with(handler, Duration::from_secs(5)).await;
    assert_eq!(server.state(), State::Ready);
}

#[tokio::test]
async fn a_wrong_protocol_version_fails() {
    let handler: Handler = Arc::new(|method, _| match method {
        "initialize" => Some(Ok(initialize_answer("1999-01-01"))),
        _ => None,
    });
    let err = start_err(handler).await;
    assert!(
        err.to_string().contains("speaks MCP version 1999-01-01"),
        "{err}"
    );
}

#[tokio::test]
async fn a_server_without_tools_fails() {
    let handler: Handler = Arc::new(|method, _| match method {
        "initialize" => Some(Ok(json!({
            "protocolVersion": "2025-06-18",
            "capabilities": {"prompts": {}},
        }))),
        _ => None,
    });
    assert_eq!(
        start_err(handler).await,
        Error::Protocol("it offers no tools".into())
    );
}

#[tokio::test]
async fn the_tool_list_is_followed_through_its_pages() {
    let handler: Handler = Arc::new(|method, params| match method {
        "initialize" => Some(Ok(initialize_answer("2025-06-18"))),
        "tools/list" => match params.get("cursor").and_then(Value::as_str) {
            None => Some(Ok(json!({"tools": [tool("a")], "nextCursor": "p2"}))),
            Some("p2") => Some(Ok(json!({"tools": [tool("b")], "nextCursor": "p3"}))),
            Some(_) => Some(Ok(json!({"tools": [tool("c")]}))),
        },
        _ => None,
    });
    let (server, fake) = server_with(handler, Duration::from_secs(5)).await;
    let names: Vec<String> = server.tools().offered.into_iter().map(|t| t.name).collect();
    assert_eq!(names, ["a", "b", "c"]);
    assert_eq!(fake.count("tools/list"), 3);
}

#[tokio::test]
async fn a_call_gives_the_text_parts() {
    let (server, fake) = server().await;
    let result = server
        .call("echo", json!({"x": 1}), &CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(result.parts, [r#"{"x":1}"#]);
    assert!(!result.is_error);
    let params = fake.wait_for("tools/call").await;
    assert_eq!(params, json!({"name": "echo", "arguments": {"x": 1}}));
}

#[test]
fn a_result_keeps_text_structured_content_and_is_error() {
    let answer = json!({
        "content": [
            {"type": "text", "text": "one"},
            {"type": "image", "data": "AAAA", "mimeType": "image/png"},
            {"type": "\u{1b}[31mevil", "text": 3},
            {"type": "text", "text": "two"},
        ],
        "structuredContent": {"n": 2},
        "isError": true,
    });
    let result = call_result(&answer).unwrap();
    assert_eq!(
        result.parts,
        ["one", "(image left out)", "(content left out)", "two"]
    );
    assert_eq!(result.structured, Some(json!({"n": 2})));
    assert!(result.is_error);
    assert!(call_result(&json!({"isError": true})).is_err());
}

#[tokio::test]
async fn a_call_that_takes_too_long_is_cancelled() {
    let (server, fake) = server_with(standard(), Duration::from_millis(100)).await;
    let err = server
        .call("slow", json!({}), &CancellationToken::new())
        .await
        .unwrap_err();
    assert_eq!(err, Error::Timeout(1));
    let id = fake.wait_for("tools/call").await;
    assert_eq!(id["name"], "slow");
    let cancelled = fake.wait_for("notifications/cancelled").await;
    assert!(cancelled["requestId"].is_i64(), "{cancelled}");
}

#[tokio::test]
async fn a_cancelled_call_tells_the_server() {
    let (server, fake) = server().await;
    let cancel = CancellationToken::new();
    let call = {
        let cancel = cancel.clone();
        async move { server.call("slow", json!({}), &cancel).await }
    };
    let task = tokio::spawn(call);
    fake.wait_for("tools/call").await;
    cancel.cancel();
    assert_eq!(task.await.unwrap(), Err(Error::Cancelled));
    fake.wait_for("notifications/cancelled").await;
}

#[tokio::test]
async fn a_fifth_call_waits() {
    let (server, fake) = server().await;
    let server = Arc::new(server);
    let first = CancellationToken::new();
    let mut tasks = Vec::new();
    for i in 0..5 {
        let server = Arc::clone(&server);
        let cancel = if i == 0 {
            first.clone()
        } else {
            CancellationToken::new()
        };
        tasks.push(tokio::spawn(async move {
            server.call("slow", json!({"i": i}), &cancel).await
        }));
        if i == 0 {
            fake.wait_count("tools/call", 1).await;
        }
    }
    fake.wait_count("tools/call", 4).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(fake.count("tools/call"), 4);
    first.cancel();
    fake.wait_count("tools/call", 5).await;
    for task in tasks {
        task.abort();
    }
}

#[tokio::test]
async fn a_crash_during_a_call_ends_it() {
    let (server, fake) = server().await;
    let server = Arc::new(server);
    let task = tokio::spawn({
        let server = Arc::clone(&server);
        async move {
            server
                .call("slow", json!({}), &CancellationToken::new())
                .await
        }
    });
    fake.wait_for("tools/call").await;
    drop(fake);
    let err = task.await.unwrap().unwrap_err();
    assert!(matches!(err, Error::Closed(_)), "{err:?}");
    assert!(matches!(server.state(), State::Failed(_)));
}

#[tokio::test]
async fn a_list_change_reloads_the_tools() {
    let tools = Arc::new(Mutex::new(vec![tool("a")]));
    let handler: Handler = {
        let tools = Arc::clone(&tools);
        Arc::new(move |method, _| match method {
            "initialize" => Some(Ok(initialize_answer("2025-06-18"))),
            "tools/list" => Some(Ok(json!({"tools": *tools.lock().unwrap()}))),
            _ => None,
        })
    };
    let (server, fake) = server_with(handler, Duration::from_secs(5)).await;
    assert_eq!(server.tools().offered.len(), 1);
    tools.lock().unwrap().push(tool("b"));
    fake.conn
        .notify("notifications/tools/list_changed", json!({}))
        .unwrap();
    let until = Instant::now() + Duration::from_secs(2);
    while server.tools().offered.len() != 2 {
        assert!(Instant::now() < until, "not reloaded");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

#[tokio::test]
async fn a_request_from_the_server_is_refused_and_ping_answered() {
    let (_server, fake) = server().await;
    let err = fake
        .conn
        .request("sampling/createMessage", json!({}), Duration::from_secs(2))
        .await
        .unwrap_err();
    assert!(
        matches!(err, crate::lsp::Error::Server { code: -32601, .. }),
        "{err:?}"
    );
    let pong = fake
        .conn
        .request("ping", json!({}), Duration::from_secs(2))
        .await
        .unwrap();
    assert_eq!(pong, json!({}));
}

#[test]
fn tools_that_break_the_limits_are_left_out() {
    let mut raw = vec![
        tool("good"),
        tool("bad name"),
        tool(&"x".repeat(65)),
        tool("good"),
        json!({"name": "no_schema"}),
        json!({"name": "array", "inputSchema": {"type": "array"}}),
        json!({"name": "huge", "inputSchema": {
            "type": "object", "description": "y".repeat(MAX_SCHEMA),
        }}),
        json!({"name": "\u{1b}[2Jevil", "inputSchema": {"type": "object"}}),
    ];
    for i in 0..70 {
        raw.push(tool(&format!("t{i}")));
    }
    let tools = check_tools(raw);
    assert_eq!(tools.offered.len(), MAX_TOOLS);
    assert_eq!(tools.offered[0].name, "good");
    let reasons: Vec<(String, String)> = tools
        .left_out
        .iter()
        .map(|l| (l.name.clone(), l.reason.clone()))
        .collect();
    assert!(reasons[0].1.contains("A-Z"), "{reasons:?}");
    assert_eq!(reasons[0].0, "bad name");
    assert!(reasons[1].1.contains("A-Z"));
    assert_eq!(reasons[2].1, "a second tool of that name");
    assert_eq!(reasons[3].1, "no input schema");
    assert_eq!(reasons[4].1, "the input schema is not a JSON object schema");
    assert_eq!(reasons[5].1, "the input schema is over 64 KiB");
    // The name is shown without its escape sequence.
    assert_eq!(reasons[6].0, "evil");
    assert_eq!(tools.left_out.len(), 7 + 7);
    assert_eq!(tools.left_out[7].reason, "more than 64 tools");
}

#[test]
fn a_description_is_cleaned_and_cut() {
    let long = format!("a\u{1b}[31mb\u{7}c\n{}", "d".repeat(3000));
    let tools = check_tools(vec![json!({
        "name": "t", "description": long, "inputSchema": {"type": "object"},
    })]);
    let description = &tools.offered[0].description;
    assert!(description.starts_with("abc\nddd"), "{description:?}");
    assert_eq!(description.chars().count(), MAX_DESCRIPTION);
}

#[test]
fn one_line_removes_escapes_and_line_ends() {
    assert_eq!(one_line("a\u{1b}[31mred\u{1b}[0m\nb\tc"), "ared b c");
}

#[tokio::test]
async fn a_line_over_the_limit_is_refused() {
    let (mut tx, rx) = duplex(64);
    tokio::spawn(async move {
        let _ = tx.write_all(b"\n  \n{\"jsonrpc\":\"2.0\"}\r\n").await;
        let _ = tx.write_all(&[b'x'; 40]).await;
        let _ = tx.write_all(b"\n").await;
    });
    let mut reader = BufReader::new(rx);
    let first = read_line_message(&mut reader, 30).await.unwrap();
    assert_eq!(first, Some(json!({"jsonrpc": "2.0"})));
    let err = read_line_message(&mut reader, 30).await.unwrap_err();
    assert!(err.to_string().contains("over 30 bytes"), "{err}");
}

/// A peer written by hand, to send what a `Connection` would not.
#[tokio::test]
async fn a_too_long_message_fails_the_server() {
    let (client, peer) = duplex(1 << 16);
    let (cr, cw) = split(client);
    let (pr, mut pw) = split(peer);
    tokio::spawn(async move {
        let mut lines = BufReader::new(pr).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let message: Value = serde_json::from_str(&line).unwrap();
            let answer = match message["method"].as_str() {
                Some("initialize") => initialize_answer("2025-06-18"),
                Some("tools/list") => json!({"tools": [tool("big")]}),
                _ => continue,
            };
            let reply = json!({"jsonrpc": "2.0", "id": message["id"], "result": answer});
            pw.write_all(format!("{reply}\n").as_bytes()).await.unwrap();
            if message["method"] == "tools/list" {
                let big = format!(
                    "{{\"jsonrpc\":\"2.0\",\"method\":\"x\",\"params\":\"{}\"}}\n",
                    "z".repeat(MAX_MESSAGE)
                );
                pw.write_all(big.as_bytes()).await.unwrap();
            }
        }
    });
    let server = Server::over(&setup(Duration::from_secs(5)), cr, cw)
        .await
        .unwrap();
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        if let State::Failed(reason) = server.state() {
            assert!(reason.contains("over 4194304 bytes"), "{reason}");
            break;
        }
        assert!(Instant::now() < until, "not failed");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

// The pool.

fn mcp_of(names: &[(&str, McpStart)]) -> Mcp {
    let mut mcp = Mcp::default();
    for (name, start) in names {
        mcp.servers.insert(
            (*name).to_owned(),
            McpServer {
                command: vec![format!("{name}-mcp")],
                env: Vec::new(),
                timeout: Duration::from_secs(5),
                start: *start,
            },
        );
    }
    mcp
}

async fn pool(fakes: &Fakes, names: &[(&str, McpStart)]) -> Pool {
    let pool = Pool::with_starter(fakes.starter(), Duration::from_secs(60));
    pool.apply_config(&mcp_of(names), vec!["SECRET_KEY".into()])
        .await;
    pool
}

const WS: &str = "/ws/a";

#[tokio::test]
async fn the_pool_starts_a_server_once_per_workspace() {
    let fakes = Fakes::new(standard());
    let pool = pool(&fakes, &[("one", McpStart::FirstUse)]).await;
    let a = pool.get("one", Path::new(WS), "1").await.unwrap();
    let b = pool.get("one", Path::new(WS), "2").await.unwrap();
    assert!(Arc::ptr_eq(&a, &b));
    assert_eq!(fakes.starts(), 1);
    pool.get("one", Path::new("/ws/b"), "3").await.unwrap();
    assert_eq!(fakes.starts(), 2);
    let status = pool.status();
    assert_eq!(status.len(), 2);
    assert_eq!(status[0].state, PoolState::Ready);
    assert_eq!(status[0].sessions, ["1", "2"]);
    assert_eq!(status[0].tools, ["echo", "slow"]);
    assert_eq!(
        pool.tools(Path::new(WS))
            .iter()
            .map(|(s, t)| format!("{s}/{}", t.name))
            .collect::<Vec<_>>(),
        ["one/echo", "one/slow"]
    );
    assert!(matches!(
        pool.get("other", Path::new(WS), "1").await,
        Err(Error::Unknown(_))
    ));
}

#[tokio::test]
async fn a_server_that_never_ran_is_listed_as_stopped() {
    let fakes = Fakes::new(standard());
    let pool = pool(&fakes, &[("one", McpStart::FirstUse)]).await;
    let status = pool.status();
    assert_eq!(status.len(), 1);
    assert_eq!(status[0].workspace, None);
    assert_eq!(status[0].state, PoolState::Stopped);
}

#[tokio::test]
async fn a_server_that_exits_twice_stays_failed_until_restarted() {
    let fakes = Fakes::new(standard());
    let pool = pool(&fakes, &[("one", McpStart::FirstUse)]).await;
    let ws = Path::new(WS);
    pool.get("one", ws, "1").await.unwrap();
    fakes.crash_last();
    wait_failed(&pool).await;
    // Started again once.
    pool.get("one", ws, "1").await.unwrap();
    assert_eq!(fakes.starts(), 2);
    fakes.crash_last();
    wait_failed(&pool).await;
    let Err(err) = pool.get("one", ws, "1").await else {
        panic!("started")
    };
    assert!(matches!(err, Error::Failed(_)), "{err:?}");
    assert!(err.to_string().contains("sprcode mcp restart"), "{err}");
    assert_eq!(fakes.starts(), 2);
    assert!(matches!(pool.status()[0].state, PoolState::Failed(_)));
    assert!(pool.restart("one").await.unwrap().is_empty());
    assert_eq!(fakes.starts(), 3);
    assert_eq!(pool.status()[0].state, PoolState::Ready);
    pool.get("one", ws, "1").await.unwrap();
    assert_eq!(fakes.starts(), 3);
}

async fn wait_failed(pool: &Pool) {
    let until = Instant::now() + Duration::from_secs(2);
    while !matches!(pool.status()[0].state, PoolState::Failed(_)) {
        assert!(Instant::now() < until, "not failed");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

#[tokio::test]
async fn a_failed_start_counts_as_an_exit() {
    let fakes = Fakes::new(Arc::new(|method, _| match method {
        "initialize" => Some(Err((-1, "no".into()))),
        _ => None,
    }));
    let pool = pool(&fakes, &[("one", McpStart::FirstUse)]).await;
    let ws = Path::new(WS);
    assert!(pool.get("one", ws, "1").await.is_err());
    assert_eq!(pool.status()[0].state, PoolState::Failed("no".into()));
    assert!(pool.get("one", ws, "1").await.is_err());
    assert!(matches!(
        pool.get("one", ws, "1").await,
        Err(Error::Failed(_))
    ));
    assert_eq!(fakes.starts(), 2);
    fakes.set_handler(standard());
    pool.restart("one").await.unwrap();
    assert_eq!(pool.status()[0].state, PoolState::Ready);
}

#[tokio::test]
async fn stop_and_restart_act_on_all_processes_of_a_server() {
    let fakes = Fakes::new(standard());
    let pool = pool(&fakes, &[("one", McpStart::FirstUse)]).await;
    pool.get("one", Path::new("/ws/a"), "1").await.unwrap();
    pool.get("one", Path::new("/ws/b"), "2").await.unwrap();
    pool.stop("one").await.unwrap();
    assert!(pool.status().iter().all(|s| s.state == PoolState::Stopped));
    pool.restart("one").await.unwrap();
    assert_eq!(fakes.starts(), 4);
    assert!(pool.status().iter().all(|s| s.state == PoolState::Ready));
    assert!(matches!(pool.stop("nope").await, Err(Error::Unknown(_))));
    let fresh = pool_of_one().await;
    assert!(matches!(fresh.restart("one").await, Err(Error::Unknown(_))));
}

async fn pool_of_one() -> Pool {
    pool(&Fakes::new(standard()), &[("one", McpStart::FirstUse)]).await
}

#[tokio::test]
async fn a_changed_table_stops_its_server() {
    let fakes = Fakes::new(standard());
    let pool = pool(
        &fakes,
        &[("one", McpStart::FirstUse), ("two", McpStart::FirstUse)],
    )
    .await;
    pool.get("one", Path::new(WS), "1").await.unwrap();
    pool.get("two", Path::new(WS), "1").await.unwrap();
    let same = mcp_of(&[("one", McpStart::FirstUse), ("two", McpStart::FirstUse)]);
    assert!(
        pool.apply_config(&same, vec!["SECRET_KEY".into()])
            .await
            .is_empty()
    );
    let mut changed = same.clone();
    if let Some(two) = changed.servers.get_mut("two") {
        two.timeout = Duration::from_secs(9);
    }
    assert_eq!(
        pool.apply_config(&changed, vec!["SECRET_KEY".into()]).await,
        ["two"]
    );
    let gone = mcp_of(&[("two", McpStart::FirstUse)]);
    assert_eq!(
        pool.apply_config(&gone, vec!["SECRET_KEY".into()]).await,
        ["one"]
    );
    assert_eq!(pool.names(), ["two"]);
}

#[tokio::test]
async fn prepare_starts_what_a_session_or_a_turn_needs() {
    let fakes = Fakes::new(standard());
    let pool = pool(
        &fakes,
        &[("lazy", McpStart::FirstUse), ("eager", McpStart::Session)],
    )
    .await;
    let ws = Path::new(WS);
    pool.prepare(ws, "1", McpStart::Session);
    wait_ready(&pool, 1).await;
    assert!(pool.running("eager", ws).is_some());
    assert!(pool.running("lazy", ws).is_none());
    pool.prepare(ws, "1", McpStart::FirstUse);
    wait_ready(&pool, 2).await;
    assert_eq!(fakes.starts(), 2);
}

async fn wait_ready(pool: &Pool, n: usize) {
    let until = Instant::now() + Duration::from_secs(2);
    while pool
        .status()
        .iter()
        .filter(|s| s.state == PoolState::Ready)
        .count()
        < n
    {
        assert!(Instant::now() < until, "not ready: {:?}", pool.status());
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

#[tokio::test]
async fn idle_servers_are_reaped() {
    let fakes = Fakes::new(standard());
    let pool = pool(&fakes, &[("one", McpStart::FirstUse)]).await;
    pool.get("one", Path::new(WS), "1").await.unwrap();
    assert!(pool.reap_at(Instant::now()).await.is_empty());
    let later = Instant::now() + Duration::from_secs(61);
    assert_eq!(pool.reap_at(later).await.len(), 1);
    assert_eq!(pool.status()[0].state, PoolState::Stopped);
}

#[tokio::test]
async fn at_most_128_tools_over_all_servers() {
    let many: Vec<Value> = (0..MAX_TOOLS).map(|i| tool(&format!("t{i}"))).collect();
    let fakes = Fakes::new(with_tools(many));
    let pool = pool(
        &fakes,
        &[
            ("a", McpStart::FirstUse),
            ("b", McpStart::FirstUse),
            ("c", McpStart::FirstUse),
        ],
    )
    .await;
    let ws = Path::new(WS);
    for name in ["c", "a", "b"] {
        pool.get(name, ws, "1").await.unwrap();
    }
    assert_eq!(pool.tools(ws).len(), MAX_TOOLS_ALL);
    let status = pool.status();
    assert_eq!(status[0].name, "a");
    assert_eq!(status[0].tools.len(), 64);
    assert_eq!(status[1].tools.len(), 64);
    assert_eq!(status[2].tools.len(), 0);
    assert_eq!(status[2].left_out.len(), 64);
    assert_eq!(
        status[2].left_out[0].reason,
        "more than 128 tools over all servers"
    );
}

// A real process.

fn shell_setup(script: &str) -> Setup {
    Setup {
        name: "sh".into(),
        command: vec!["sh".into(), "-c".into(), script.into()],
        env: vec![("FOO".into(), "bar".into())],
        workspace: std::env::temp_dir(),
        timeout: Duration::from_secs(5),
        remove_env: vec!["HOME".into()],
    }
}

#[tokio::test]
async fn a_process_speaks_mcp_over_its_standard_streams() {
    // Request ids count from 1: initialize, tools/list, tools/call.
    let script = r#"
read l
printf '%s\n' '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-06-18","capabilities":{"tools":{}}}}'
read l
read l
printf '%s\n' '{"jsonrpc":"2.0","id":2,"result":{"tools":[{"name":"env","inputSchema":{"type":"object"}}]}}'
echo "listed" >&2
read l
printf '{"jsonrpc":"2.0","id":3,"result":{"content":[{"type":"text","text":"%s %s"}]}}\n' "$FOO" "${HOME:-none}"
read l
"#;
    let server = Server::start(&shell_setup(script)).await.unwrap();
    let result = server
        .call("env", json!({}), &CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(result.parts, ["bar none"]);
    assert_eq!(server.stderr(), ["listed"]);
    server.stop().await;
}

#[tokio::test]
async fn a_process_that_exits_says_why() {
    let setup = shell_setup("echo 'no config \u{1b}[31mfound' >&2; exit 3");
    let err = match Server::start(&setup).await {
        Ok(_) => panic!("started"),
        Err(err) => err,
    };
    assert!(err.to_string().contains("no config found"), "{err}");
    let missing = Setup {
        command: vec!["/nonexistent/mcp-server".into()],
        ..shell_setup("")
    };
    assert!(matches!(
        Server::start(&missing).await,
        Err(Error::Start(_))
    ));
}

#[test]
fn the_environment_loses_provider_keys_and_sprcode_variables() {
    let config = crate::config::load_for_test(
        r#"
default_model = "a/m"

[providers.a]
api = "anthropic"
api_key_env = "MY_KEY"

[providers.a.models.m]
id = "m"
context_window = 1000
"#,
    );
    let vars = [
        ("SPRCODE_TMP".to_owned(), "/tmp".to_owned()),
        ("HOME".to_owned(), "/home/u".to_owned()),
        ("SPRCODE_SOCKET".to_owned(), "/run".to_owned()),
    ];
    let names = super::server::removed_env(&config, vars.into_iter());
    assert!(names.contains(&"MY_KEY".to_owned()), "{names:?}");
    assert!(names.contains(&"ANTHROPIC_API_KEY".to_owned()));
    assert!(names.contains(&"SPRCODE_TMP".to_owned()));
    assert!(names.contains(&"SPRCODE_SOCKET".to_owned()));
    assert!(!names.contains(&"HOME".to_owned()));
}
