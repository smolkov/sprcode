//! The bridge contract for sessions (RFC 0055): stable ids, event numbers
//! and `attach since`, `client_id`, `watch`, labels. The connection and its
//! messages are in `bridge.rs`.

use serde_json::Value;

use super::bridge::{Raw, code, is_event, until_line};
use super::*;

/// Events of one session until the next `turn_end`, with their numbers.
async fn events_until_turn_end(raw: &mut Raw) -> Vec<Value> {
    let mut events = Vec::new();
    loop {
        let line = raw.line().await.expect("connection closed");
        if line["type"] == "event" {
            let end = line["event"]["event"] == "turn_end";
            events.push(line);
            if end {
                return events;
            }
        }
    }
}

fn seqs(events: &[Value]) -> Vec<u64> {
    events.iter().filter_map(|e| e["seq"].as_u64()).collect()
}

#[tokio::test]
async fn session_ids_stay_over_a_restart_and_are_not_given_again() {
    let mut fx = Fixture::start(vec![]).await;
    let mut raw = Raw::exact(&fx).await;
    let ws = fx.ws.display().to_string();
    let before = crate::clock::now_ms();
    let a = raw
        .request(1, json!({"command": "new", "workspace": ws, "name": "a"}))
        .await;
    let b = raw
        .request(2, json!({"command": "new", "workspace": ws, "name": "b"}))
        .await;
    let a = a["ok"]["session"]["id"].as_u64().unwrap();
    let b = b["ok"]["session"]["id"].as_u64().unwrap();
    // The creation time in milliseconds, raised until free.
    assert!(a >= before && b > a, "{a} {b}");
    raw.request(3, json!({"command": "kill", "session": "b"}))
        .await;
    drop(raw);
    fx.restart().await;
    let mut raw = Raw::exact(&fx).await;
    let list = raw.request(1, json!({"command": "list"})).await;
    assert_eq!(list["ok"]["sessions"][0]["id"], a, "{list}");
    let c = raw
        .request(2, json!({"command": "new", "workspace": ws, "name": "c"}))
        .await;
    let c = c["ok"]["session"]["id"].as_u64().unwrap();
    assert!(
        c > b,
        "the id of a deleted session is not used again: {c} {b}"
    );
    // An import is another session, with an id of its own.
    let path = fx.tmp.path().join("a.json").display().to_string();
    raw.request(
        3,
        json!({"command": "export", "session": "a", "path": path}),
    )
    .await;
    let imported = raw
        .request(4, json!({"command": "import", "path": path}))
        .await;
    let d = imported["ok"]["session"]["id"].as_u64().unwrap();
    assert!(d > c, "{d} {c}");
    fx.stop().await;
}

#[tokio::test]
async fn a_session_of_an_older_sprcode_gets_an_id_once() {
    let mut fx = Fixture::start(vec![]).await;
    let mut raw = Raw::exact(&fx).await;
    let ws = fx.ws.display().to_string();
    raw.request(1, json!({"command": "new", "workspace": ws, "name": "old"}))
        .await;
    drop(raw);
    fx.restart().await;
    // Make it a file of an older `sprcode`: no id.
    fx.stop.cancel();
    tokio::time::timeout(WAIT, &mut fx.server)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let meta_path = saved_dir(&fx).join("session.json");
    let mut meta: Value = serde_json::from_str(&fs::read_to_string(&meta_path).unwrap()).unwrap();
    meta.as_object_mut().unwrap().remove("id");
    let created = meta["created"].as_u64().unwrap();
    fs::write(&meta_path, meta.to_string()).unwrap();
    let (stop, server) = launch(&fx.dir, &fx.config, &fx.scripts, WAIT).await;
    fx.stop = stop;
    fx.server = server;
    let mut raw = Raw::exact(&fx).await;
    let list = raw.request(1, json!({"command": "list"})).await;
    let id = list["ok"]["sessions"][0]["id"].as_u64().unwrap();
    assert_eq!(id, created * 1000);
    let saved: Value = serde_json::from_str(&fs::read_to_string(&meta_path).unwrap()).unwrap();
    assert_eq!(saved["id"], id, "written, so the next start keeps it");
    fx.stop().await;
}

#[tokio::test]
async fn attach_since_sends_only_what_was_missed() {
    let mut fx = Fixture::start(vec![
        Script::new(vec![say("one"), say("two")]),
        Script::new(vec![say("three")]),
    ])
    .await;
    let mut raw = Raw::exact(&fx).await;
    let ws = fx.ws.display().to_string();
    raw.request(1, json!({"command": "new", "workspace": ws, "name": "s"}))
        .await;
    let attached = raw
        .request(2, json!({"command": "attach", "session": "s"}))
        .await;
    assert_eq!(attached["ok"]["replay"], "full");
    raw.request(
        3,
        json!({"command": "send", "session": "s", "text": "first"}),
    )
    .await;
    let first = events_until_turn_end(&mut raw).await;
    let numbers = seqs(&first);
    // Every live event has a number, rising, streamed pieces too.
    assert_eq!(numbers.len(), first.len(), "{first:#?}");
    assert!(numbers.windows(2).all(|w| w[0] < w[1]), "{numbers:?}");
    let seen = *numbers.last().unwrap();
    raw.request(
        4,
        json!({"command": "send", "session": "s", "text": "second"}),
    )
    .await;
    let second = events_until_turn_end(&mut raw).await;

    // A client that saw the first turn gets only the second.
    let mut back = Raw::exact(&fx).await;
    let since = back
        .request(
            1,
            json!({"command": "attach", "session": "s", "since": seen}),
        )
        .await;
    assert_eq!(since["ok"]["replay"], "since");
    let missed = events_until_turn_end(&mut back).await;
    let missed_seqs = seqs(&missed);
    // From the one after `seen` (the `idle` that followed the first turn).
    assert_eq!(missed_seqs.first(), Some(&(seen + 1)), "{missed_seqs:?}");
    assert!(seqs(&second).iter().all(|n| missed_seqs.contains(n)));
    assert!(missed.iter().all(|e| e["replay"] == true));

    // Beyond the last event: the whole log.
    let mut lost = Raw::exact(&fx).await;
    let beyond = lost
        .request(
            1,
            json!({"command": "attach", "session": "s", "since": 1_000_000}),
        )
        .await;
    assert_eq!(beyond["ok"]["replay"], "full");
    let all = lost.line().await.unwrap();
    assert_eq!(all["seq"], seqs(&first)[0], "{all}");
    drop((raw, back, lost));

    // After a restart: saved events keep their numbers, the made-up
    // `text_delta` has none and is left out after `since`, and new events
    // come after every number given out before, streamed ones too.
    let last_live = *seqs(&second).last().unwrap();
    // Reserved before use, so a crash cannot give a streamed number twice.
    let meta: Value =
        serde_json::from_str(&fs::read_to_string(saved_dir(&fx).join("session.json")).unwrap())
            .unwrap();
    assert!(
        meta["seq_reserved"].as_u64().unwrap() >= last_live,
        "{meta}"
    );
    fx.restart().await;
    let mut raw = Raw::exact(&fx).await;
    raw.request(
        1,
        json!({"command": "attach", "session": "s", "since": seen}),
    )
    .await;
    let resumed = events_until_turn_end(&mut raw).await;
    assert!(
        resumed.iter().all(|e| e["event"]["event"] != "text_delta"),
        "{resumed:#?}"
    );
    // The same numbers as live, without the streamed piece.
    let live: Vec<u64> = missed_seqs
        .iter()
        .copied()
        .filter(|n| resumed.iter().any(|e| e["seq"] == *n))
        .collect();
    assert_eq!(seqs(&resumed), live);
    assert_eq!(seqs(&resumed).len(), missed_seqs.len() - 1);
    raw.request(
        2,
        json!({"command": "send", "session": "s", "text": "third"}),
    )
    .await;
    let third = events_until_turn_end(&mut raw).await;
    assert!(
        seqs(&third)[0] > last_live,
        "{:?} after {last_live}",
        seqs(&third)
    );
    let log = fs::read_to_string(saved_dir(&fx).join("events.jsonl")).unwrap();
    assert!(log.lines().all(|l| l.contains("\"seq\":")), "{log}");
    fx.stop().await;
}

#[tokio::test]
async fn a_retried_send_is_queued_once() {
    let mut fx = Fixture::start(vec![Script::new(vec![
        say("one"),
        say("two"),
        say("three"),
    ])])
    .await;
    let mut raw = Raw::exact(&fx).await;
    let ws = fx.ws.display().to_string();
    raw.request(1, json!({"command": "new", "workspace": ws, "name": "s"}))
        .await;
    raw.request(2, json!({"command": "attach", "session": "s"}))
        .await;
    let send = |id: u64, client_id: &str| {
        json!({"command": "send", "session": "s", "text": format!("m{id}"),
               "client_id": client_id})
    };
    let first = raw.request(3, send(3, "msg-1")).await;
    assert_eq!(first["ok"], json!({"kind": "done"}));
    let message = until_line(&mut raw, |l| is_event(l, "user_message")).await;
    assert_eq!(message["event"]["client_id"], "msg-1");
    events_until_turn_end(&mut raw).await;
    let again = raw.request(4, send(4, "msg-1")).await;
    assert_eq!(again["ok"], json!({"kind": "done", "duplicate": true}));
    let bad = raw.request(5, send(5, "")).await;
    assert_eq!(code(&bad), "usage");
    let bad = raw.request(6, send(6, "tab\there")).await;
    assert_eq!(code(&bad), "usage");
    drop(raw);

    // Kept over a restart.
    fx.restart().await;
    let mut raw = Raw::exact(&fx).await;
    let after = raw.request(1, send(1, "msg-1")).await;
    assert_eq!(after["ok"]["duplicate"], true, "{after}");
    // The 65th forgets the first.
    let meta_path = saved_dir(&fx).join("session.json");
    let mut meta: Value = serde_json::from_str(&fs::read_to_string(&meta_path).unwrap()).unwrap();
    assert_eq!(meta["client_ids"], json!(["msg-1"]));
    drop(raw);
    fx.stop.cancel();
    tokio::time::timeout(WAIT, &mut fx.server)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let ids: Vec<String> = (1..=64).map(|i| format!("msg-{i}")).collect();
    meta["client_ids"] = json!(ids);
    fs::write(&meta_path, meta.to_string()).unwrap();
    let (stop, server) = launch(&fx.dir, &fx.config, &fx.scripts, WAIT).await;
    fx.stop = stop;
    fx.server = server;
    let mut raw = Raw::exact(&fx).await;
    raw.request(1, json!({"command": "attach", "session": "s"}))
        .await;
    let new = raw.request(2, send(2, "msg-65")).await;
    assert_eq!(new["ok"], json!({"kind": "done"}));
    events_until_turn_end(&mut raw).await;
    let forgotten = raw.request(3, send(3, "msg-1")).await;
    assert_eq!(
        forgotten["ok"],
        json!({"kind": "done"}),
        "the first was forgotten"
    );
    events_until_turn_end(&mut raw).await;
    // Export leaves the kept ids out.
    let path = fx.tmp.path().join("s.json");
    let p = path.display().to_string();
    raw.request(4, json!({"command": "export", "session": "s", "path": p}))
        .await;
    let bundle: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert!(
        bundle["meta"].get("client_ids").is_none(),
        "{}",
        bundle["meta"]
    );
    fx.stop().await;
}

fn is_notice(line: &Value, kind: &str) -> bool {
    line["type"] == "notice" && line["notice"]["kind"] == kind
}

#[tokio::test]
async fn a_watcher_sees_and_answers_the_questions_of_all_sessions() {
    let fx = Fixture::start(vec![
        Script::new(vec![write_call("c1", "a.txt"), say("a done")]),
        Script::new(vec![write_call("c2", "b.txt"), say("b done")]),
    ])
    .await;
    let mut owner = Raw::exact(&fx).await;
    let ws = fx.ws.display().to_string();
    for (id, name) in [(1, "a"), (2, "b"), (3, "idle")] {
        owner
            .request(id, json!({"command": "new", "workspace": ws, "name": name}))
            .await;
    }
    // `a` asks before anyone watches.
    owner
        .request(
            4,
            json!({"command": "send", "session": "a", "text": "write a"}),
        )
        .await;
    let watcher_hello = json!({"type": "hello", "kind": "bridge", "bridge": 1, "name": "panel",
                               "answers": true});
    let (mut panel, hello) = Raw::connect(&fx, watcher_hello).await;
    assert!(
        hello["features"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f == "watch"),
        "{hello}"
    );
    // Wait until `a` asks, so the first notices have its question.
    let started = tokio::time::Instant::now();
    loop {
        let list = owner.request(10, json!({"command": "list"})).await;
        let a = list["ok"]["sessions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["name"] == "a")
            .cloned();
        if a.is_some_and(|a| a["state"] == "waiting") {
            break;
        }
        assert!(started.elapsed() < WAIT, "a never asked");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    // The whole state comes before the response.
    panel
        .send(json!({"type": "request", "id": 1, "request": {"command": "watch", "on": true}}))
        .await;
    let mut before = Vec::new();
    loop {
        let line = panel.line().await.unwrap();
        if line["type"] == "response" {
            assert_eq!(line["result"]["ok"]["kind"], "done", "{line}");
            break;
        }
        before.push(line);
    }
    let states: Vec<&Value> = before
        .iter()
        .filter(|l| is_notice(l, "session_state"))
        .collect();
    let mut names: Vec<&str> = states
        .iter()
        .map(|l| l["notice"]["name"].as_str().unwrap())
        .collect();
    names.sort_unstable();
    assert_eq!(names, ["a", "b", "idle"], "{before:#?}");
    let opened: Vec<&Value> = before
        .iter()
        .filter(|l| is_notice(l, "question_opened"))
        .collect();
    assert_eq!(opened.len(), 1, "{before:#?}");
    let qa = opened[0]["notice"]["question"].clone();
    assert!(qa["plain"].as_str().unwrap().contains("a.txt"));

    // `b` asks while the panel watches; the panel answers both without
    // attaching.
    owner
        .request(
            5,
            json!({"command": "send", "session": "b", "text": "write b"}),
        )
        .await;
    let qb = until_line(&mut panel, |l| is_notice(l, "question_opened")).await;
    let b_id = qb["notice"]["session"].clone();
    let qb = qb["notice"]["question"].clone();
    assert!(qb["plain"].as_str().unwrap().contains("b.txt"));
    let answer = |session: &str, q: &Value| {
        json!({"command": "answer", "session": session, "question": q["id"],
               "answer": {"choice": "allow"}})
    };
    let (done, seen) = panel.request_seeing(2, answer("b", &qb)).await;
    assert_eq!(done["ok"]["kind"], "done", "{done}");
    // The response comes once the answer counted: the close is before it.
    let closed = seen
        .into_iter()
        .find(|l| is_notice(l, "question_closed"))
        .expect("question_closed before the response");
    assert_eq!(closed["notice"]["session"], b_id);
    assert_eq!(closed["notice"]["id"], qb["id"]);
    assert_eq!(closed["notice"]["by"], "panel");
    assert_eq!(closed["notice"]["connection"], hello["connection"]);
    // Another client answers `a` first: the panel's late answer is refused.
    let first = owner.request(6, answer("a", &qa)).await;
    assert_eq!(first["ok"]["kind"], "done", "{first}");
    let late = panel.request(3, answer("a", &qa)).await;
    assert_eq!(code(&late), "already_answered");

    // Turned off: no more notices.
    let off = panel
        .request(4, json!({"command": "watch", "on": false}))
        .await;
    assert_eq!(off["ok"]["kind"], "done");
    owner
        .request(7, json!({"command": "kill", "session": "idle"}))
        .await;
    let list = panel.request(5, json!({"command": "list"})).await;
    assert!(list["ok"]["sessions"].is_array());
    // Nothing but the response came: `request` skips, so read what is left.
    panel
        .send(json!({"type": "request", "id": 6, "request": {"command": "status"}}))
        .await;
    loop {
        let line = panel.line().await.unwrap();
        assert!(
            !is_notice(&line, "session_ended") && !is_notice(&line, "session_state"),
            "{line}"
        );
        if line["type"] == "response" && line["id"] == 6 {
            break;
        }
    }
    fx.stop().await;
}

#[tokio::test]
async fn a_watcher_hears_when_a_session_ends() {
    let fx = Fixture::start(vec![]).await;
    let mut raw = Raw::exact(&fx).await;
    let ws = fx.ws.display().to_string();
    raw.request(1, json!({"command": "new", "workspace": ws, "name": "s"}))
        .await;
    raw.request(2, json!({"command": "watch", "on": true}))
        .await;
    raw.send(json!({"type": "request", "id": 3, "request": {"command": "kill", "session": "s"}}))
        .await;
    let ended = until_line(&mut raw, |l| is_notice(l, "session_ended")).await;
    assert_eq!(ended["notice"]["name"], "s");
    assert_eq!(ended["notice"]["reason"], "killed");
    fx.stop().await;
}

#[tokio::test]
async fn labels_find_the_sessions_of_a_program() {
    let mut fx = Fixture::start(vec![]).await;
    let mut raw = Raw::exact(&fx).await;
    let ws = fx.ws.display().to_string();
    let new = |name: &str, labels: Value| json!({"command": "new", "workspace": ws, "name": name, "labels": labels});
    for bad in [
        json!(["Upper"]),
        json!([""]),
        json!(["a b"]),
        json!(["x".repeat(33)]),
        json!(["a", "b", "c", "d", "e", "f", "g", "h", "i"]),
    ] {
        let refused = raw.request(1, new("bad", bad.clone())).await;
        assert_eq!(code(&refused), "usage", "{bad}");
    }
    raw.request(2, new("ri", json!(["ri3", "ws-2"]))).await;
    raw.request(3, new("plain", json!([]))).await;
    let names = |list: &Value| -> Vec<String> {
        list["ok"]["sessions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["name"].as_str().unwrap().to_owned())
            .collect()
    };
    let only = raw
        .request(4, json!({"command": "list", "label": "ri3"}))
        .await;
    assert_eq!(names(&only), ["ri"]);
    assert_eq!(only["ok"]["sessions"][0]["labels"], json!(["ri3", "ws-2"]));
    let all = raw.request(5, json!({"command": "list"})).await;
    assert_eq!(names(&all).len(), 2);
    let (_, state) = raw
        .request_seeing(6, json!({"command": "watch", "on": true}))
        .await;
    assert!(
        state
            .iter()
            .any(|l| is_notice(l, "session_state")
                && l["notice"]["labels"] == json!(["ri3", "ws-2"])),
        "{state:#?}"
    );

    // Kept by a restart (saved, then resumed), export and import.
    drop(raw);
    fx.restart().await;
    let mut raw = Raw::exact(&fx).await;
    let saved = raw
        .request(1, json!({"command": "list", "label": "ri3"}))
        .await;
    assert_eq!(names(&saved), ["ri"]);
    raw.request(2, json!({"command": "attach", "session": "ri"}))
        .await;
    let resumed = raw
        .request(3, json!({"command": "list", "label": "ri3"}))
        .await;
    assert_eq!(resumed["ok"]["sessions"][0]["state"], "idle");
    let path = fx.tmp.path().join("ri.json");
    let p = path.display().to_string();
    raw.request(4, json!({"command": "export", "session": "ri", "path": p}))
        .await;
    let imported = raw
        .request(
            5,
            json!({"command": "import", "path": p, "name": "ri-copy"}),
        )
        .await;
    assert!(imported.get("ok").is_some(), "{imported}");
    let both = raw
        .request(6, json!({"command": "list", "label": "ws-2"}))
        .await;
    let mut both = names(&both);
    both.sort();
    assert_eq!(both, ["ri", "ri-copy"]);
    fx.stop().await;
}
