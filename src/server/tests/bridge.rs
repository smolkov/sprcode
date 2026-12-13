//! The stable client API (RFC 0055) against the in-process server: raw
//! JSON lines, as a program released apart from `sprcode` sends them.

use serde_json::Value;
use tokio::io::BufReader;
use tokio::net::unix::{OwnedReadHalf, OwnedWriteHalf};

use super::*;

/// A client that writes and reads JSON values, no `sprcode` types.
pub(super) struct Raw {
    reader: BufReader<OwnedReadHalf>,
    writer: OwnedWriteHalf,
}

impl Raw {
    /// Connects and says `hello`; returns the server's answer to it.
    pub(super) async fn connect(fx: &Fixture, hello: Value) -> (Raw, Value) {
        let stream = UnixStream::connect(socket_path(&fx.dir)).await.unwrap();
        let (read, writer) = stream.into_split();
        let mut raw = Raw {
            reader: BufReader::new(read),
            writer,
        };
        raw.send(hello).await;
        let answer = raw.line().await.expect("no answer to hello");
        (raw, answer)
    }

    /// Connects as a client of this version.
    pub(super) async fn exact(fx: &Fixture) -> Raw {
        let hello = json!({"type": "hello", "version": protocol::VERSION, "kind": "cli",
                           "name": "raw", "answers": true});
        let (raw, answer) = Raw::connect(fx, hello).await;
        assert_eq!(answer["type"], "hello", "{answer}");
        raw
    }

    pub(super) async fn send(&mut self, value: Value) {
        protocol::write(&mut self.writer, &value).await.unwrap();
    }

    /// The next message; `None` when the server closed the connection.
    pub(super) async fn line(&mut self) -> Option<Value> {
        tokio::time::timeout(WAIT, protocol::read::<Value, _>(&mut self.reader))
            .await
            .expect("nothing from the server in time")
            .unwrap()
    }

    /// Sends a request and returns its `result`; what comes before it is
    /// passed over.
    pub(super) async fn request(&mut self, id: u64, request: Value) -> Value {
        self.request_seeing(id, request).await.0
    }

    /// Sends a request and returns its `result` and what came before it.
    pub(super) async fn request_seeing(&mut self, id: u64, request: Value) -> (Value, Vec<Value>) {
        self.send(json!({"type": "request", "id": id, "request": request}))
            .await;
        let mut before = Vec::new();
        loop {
            let line = self.line().await.expect("connection closed");
            if line["type"] == "response" && line["id"] == id {
                return (line["result"].clone(), before);
            }
            before.push(line);
        }
    }
}

pub(super) fn code(result: &Value) -> &str {
    result["error"]["code"]
        .as_str()
        .unwrap_or_else(|| panic!("not an error: {result}"))
}

#[tokio::test]
async fn unknown_requests_and_messages_do_not_end_the_connection() {
    let fx = Fixture::start(vec![]).await;
    let mut raw = Raw::exact(&fx).await;
    let fly = raw
        .request(1, json!({"command": "fly", "to": "mars"}))
        .await;
    assert_eq!(code(&fly), "unsupported");
    assert!(fly["error"].get("usage").is_none(), "{fly}");
    let wrong = raw
        .request(2, json!({"command": "rename", "session": "a"}))
        .await;
    assert_eq!(code(&wrong), "usage");
    assert_eq!(wrong["error"]["usage"], true);
    raw.send(json!({"type": "ping", "from": "the future"}))
        .await;
    let list = raw
        .request(3, json!({"command": "list", "new_filter": 1}))
        .await;
    assert_eq!(list["ok"]["kind"], "sessions", "{list}");
    fx.stop().await;
}

#[tokio::test]
async fn a_message_that_cannot_be_read_ends_the_connection() {
    let fx = Fixture::start(vec![]).await;
    for bad in [
        json!(["not", "an", "object"]),
        json!({"no": "type"}),
        json!({"type": "request", "request": {"command": "list"}}),
    ] {
        let mut raw = Raw::exact(&fx).await;
        raw.send(bad.clone()).await;
        let error = raw.line().await.expect("an error");
        assert_eq!(error["type"], "error", "{bad}: {error}");
        assert_eq!(error["code"], "invalid", "{bad}: {error}");
        assert_eq!(raw.line().await, None, "{bad}");
    }
    // A second hello is said, and the connection goes on.
    let mut raw = Raw::exact(&fx).await;
    raw.send(
        json!({"type": "hello", "version": protocol::VERSION, "kind": "cli",
                    "name": "raw", "answers": false}),
    )
    .await;
    let error = raw.line().await.expect("an error");
    assert_eq!(error["code"], "invalid", "{error}");
    let list = raw.request(1, json!({"command": "list"})).await;
    assert_eq!(list["ok"]["kind"], "sessions", "{list}");
    fx.stop().await;
}

#[tokio::test]
async fn errors_say_what_went_wrong() {
    let fx = Fixture::start(vec![]).await;
    let mut raw = Raw::exact(&fx).await;
    let kill = raw
        .request(1, json!({"command": "kill", "session": "nope"}))
        .await;
    assert_eq!(code(&kill), "unknown_session");
    let ws = fx.ws.display().to_string();
    let new = raw
        .request(2, json!({"command": "new", "workspace": ws, "name": "a"}))
        .await;
    assert_eq!(new["ok"]["kind"], "session", "{new}");
    let again = raw
        .request(3, json!({"command": "new", "workspace": ws, "name": "a"}))
        .await;
    assert_eq!(code(&again), "name_taken");
    let answer = raw
        .request(
            4,
            json!({"command": "answer", "session": "a", "question": "q1",
                   "answer": {"choice": "allow"}}),
        )
        .await;
    assert_eq!(code(&answer), "unknown_question");
    let model = raw
        .request(
            5,
            json!({"command": "set_model", "session": "a", "model": "fake/none"}),
        )
        .await;
    assert_eq!(code(&model), "usage");
    fx.stop().await;
}

pub(super) fn bridge_hello(bridge: Value) -> Value {
    json!({"type": "hello", "kind": "bridge", "bridge": bridge, "name": "ri3-agent",
           "answers": true, "auth": "ignored over the socket"})
}

#[tokio::test]
async fn a_bridge_connects_without_the_exact_version() {
    let fx = Fixture::start(vec![]).await;
    let (mut raw, hello) = Raw::connect(&fx, bridge_hello(json!(1))).await;
    assert_eq!(hello["type"], "hello", "{hello}");
    assert_eq!(hello["bridges"], json!([1]));
    assert!(hello["features"].is_array(), "{hello}");
    let list = raw.request(1, json!({"command": "list"})).await;
    assert_eq!(list["ok"]["kind"], "sessions", "{list}");
    // A bridge that sends the version too is still a bridge.
    let mut both = bridge_hello(json!(1));
    both["version"] = json!(3);
    let (_, hello) = Raw::connect(&fx, both).await;
    assert_eq!(hello["type"], "hello", "{hello}");
    fx.stop().await;
}

#[tokio::test]
async fn a_bridge_version_not_spoken_is_unsupported() {
    let fx = Fixture::start(vec![]).await;
    for bridge in [json!(2), json!("1"), json!(null)] {
        let (mut raw, error) = Raw::connect(&fx, bridge_hello(bridge.clone())).await;
        assert_eq!(error["type"], "error", "{bridge}: {error}");
        assert_eq!(error["code"], "unsupported", "{bridge}: {error}");
        let message = error["message"].as_str().unwrap();
        assert!(message.contains("bridge version 1"), "{message}");
        assert_eq!(raw.line().await, None);
    }
    // Other kinds need the exact version, also with a `bridge` field.
    let hello = json!({"type": "hello", "kind": "cli", "bridge": 1, "name": "x", "answers": false});
    let (_, error) = Raw::connect(&fx, hello).await;
    assert_eq!(error["code"], "version", "{error}");
    fx.stop().await;
}

#[tokio::test]
async fn connections_are_numbered_and_messages_say_theirs() {
    let fx = Fixture::start(vec![Script::new(vec![say("hi")])]).await;
    let (mut first, one) = Raw::connect(&fx, bridge_hello(json!(1))).await;
    let (_second, two) = Raw::connect(&fx, bridge_hello(json!(1))).await;
    let one = one["connection"].as_u64().unwrap();
    let two = two["connection"].as_u64().unwrap();
    assert_eq!(two, one + 1);
    // Numbered from the start time, so a restart does not give them again.
    assert!(one >= crate::clock::now_ms() - 60_000, "{one}");
    let ws = fx.ws.display().to_string();
    first
        .request(1, json!({"command": "new", "workspace": ws, "name": "s"}))
        .await;
    first
        .request(2, json!({"command": "attach", "session": "s"}))
        .await;
    first
        .request(
            3,
            json!({"command": "send", "session": "s", "text": "hello"}),
        )
        .await;
    let message = loop {
        let line = first.line().await.expect("connection closed");
        if line["type"] == "event" && line["event"]["event"] == "user_message" {
            break line;
        }
    };
    assert_eq!(message["event"]["connection"], one, "{message}");
    fx.stop().await;
}

/// Reads until a message `f` picks.
pub(super) async fn until_line(raw: &mut Raw, f: impl Fn(&Value) -> bool) -> Value {
    loop {
        let line = raw.line().await.expect("connection closed");
        if f(&line) {
            return line;
        }
    }
}

pub(super) fn is_event(line: &Value, event: &str) -> bool {
    line["type"] == "event" && line["event"]["event"] == event
}

#[tokio::test]
async fn questions_carry_their_plain_text_but_the_log_does_not() {
    let fx = Fixture::start(vec![Script::new(vec![
        write_call("c1", "a.txt"),
        say("ok"),
    ])])
    .await;
    let mut raw = Raw::exact(&fx).await;
    let ws = fx.ws.display().to_string();
    raw.request(1, json!({"command": "new", "workspace": ws, "name": "s"}))
        .await;
    raw.request(2, json!({"command": "attach", "session": "s"}))
        .await;
    raw.request(
        3,
        json!({"command": "send", "session": "s", "text": "write"}),
    )
    .await;
    let live = until_line(&mut raw, |l| is_event(l, "question")).await;
    let question = &live["event"];
    for key in ["id", "session", "summary", "choices", "kind", "plain"] {
        assert!(question.get(key).is_some(), "no {key}: {question}");
    }
    let plain = question["plain"].as_str().unwrap();
    assert!(plain.contains("a.txt"), "{plain}");
    assert!(!plain.contains('\u{1b}'), "no colours: {plain}");

    // The session info and a second client's replay have it too.
    let mut other = Raw::exact(&fx).await;
    let info = other
        .request(1, json!({"command": "attach", "session": "s"}))
        .await;
    assert_eq!(info["ok"]["session"]["question"]["plain"], plain);
    let replayed = until_line(&mut other, |l| is_event(l, "question")).await;
    assert_eq!(replayed["replay"], true);
    assert_eq!(replayed["event"]["plain"], plain);
    let list = other.request(2, json!({"command": "list"})).await;
    assert_eq!(list["ok"]["sessions"][0]["question"]["plain"], plain);

    // A client that does not know the kind answers with a choice that
    // needs no data.
    let id = question["id"].clone();
    let answer = raw
        .request(
            4,
            json!({"command": "answer", "session": "s", "question": id,
                   "answer": {"choice": "allow"}}),
        )
        .await;
    assert_eq!(answer["ok"]["kind"], "done", "{answer}");
    until_line(&mut raw, |l| is_event(l, "turn_end")).await;
    let log = fs::read_to_string(saved_dir(&fx).join("events.jsonl")).unwrap();
    assert!(log.contains("\"event\":\"question\""), "{log}");
    assert!(!log.contains("\"plain\""), "{log}");
    fx.stop().await;
}
