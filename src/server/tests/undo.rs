//! Undo through the protocol (RFC 0045).

use super::*;
use crate::protocol::UndoPlan;

const ALLOW: &str = "[permissions.allow]\nedit = [\"**\"]\nrun_command = [\"echo\", \"sleep\"]\n";

async fn fixture(scripts: Vec<Arc<Script>>) -> Fixture {
    let fx = Fixture::start(scripts).await;
    fs::write(&fx.config, format!("{CONFIG}\n{ALLOW}")).unwrap();
    fx
}

async fn plan(c: &mut Client, turns: u64) -> std::result::Result<UndoPlan, Error> {
    let request = Request::UndoPlan {
        session: "ws".into(),
        turns,
    };
    c.request(request).await.map(|payload| match payload {
        Payload::UndoPlan(plan) => *plan,
        other => panic!("{other:?}"),
    })
}

async fn apply(c: &mut Client, id: &str) -> std::result::Result<Payload, Error> {
    c.request(Request::UndoApply {
        session: "ws".into(),
        plan: id.into(),
    })
    .await
}

fn history(fx: &Fixture) -> Vec<crate::turn::Record> {
    let (store, _) = store::list(&fx.sessions_dir()).remove(0);
    store.bundle().unwrap().history
}

async fn undone(c: &mut Client) -> (SessionEvent, Vec<SessionEvent>) {
    until(c, |e, _| {
        matches!(e, SessionEvent::Undone { .. }).then(|| e.clone())
    })
    .await
}

#[tokio::test]
async fn a_turn_is_undone_and_stays_undone() {
    let first = Script::new(vec![
        say("hello"),
        write_call("c1", "made.txt"),
        say("done"),
        say("again"),
    ]);
    let second = Script::new(vec![say("after")]);
    let mut fx = fixture(vec![first.clone(), second.clone()]).await;
    let mut c = fx.client("tui", true).await;
    new_session(&mut c, &fx.ws, None).await;
    attach(&mut c, "ws").await;
    send(&mut c, "ws", "one").await;
    turn_end(&mut c).await;
    let kept = history(&fx);
    send(&mut c, "ws", "two").await;
    turn_end(&mut c).await;
    assert!(fx.ws.join("made.txt").exists());

    let shown = plan(&mut c, 1).await.unwrap();
    assert_eq!(shown.delete, ["made.txt"]);
    assert_eq!(shown.message, "two");
    // Nothing happened yet.
    assert!(fx.ws.join("made.txt").exists());
    let Payload::Undone { text, failed, .. } = apply(&mut c, &shown.id).await.unwrap() else {
        panic!();
    };
    assert_eq!((text.as_str(), failed.len()), ("two", 0));
    assert!(!fx.ws.join("made.txt").exists());
    assert_eq!(history(&fx), kept);
    let (event, before) = undone(&mut c).await;
    assert!(matches!(
        event,
        SessionEvent::Undone { turns: 1, first: 2, ref text, .. } if text == "two"
    ));
    assert!(before.contains(&SessionEvent::State {
        state: State::Working
    }));
    // A plan counts once.
    assert!(apply(&mut c, &shown.id).await.is_err());

    // The model does not hear of the turn again.
    send(&mut c, "ws", "three").await;
    turn_end(&mut c).await;
    let request = first.requests.lock().unwrap().last().unwrap().clone();
    let sent = format!("{:?}", request.messages);
    assert!(sent.contains("three") && !sent.contains("two"), "{sent}");

    // The log has it all, and a resume is the same.
    fx.restart().await;
    let mut c = fx.client("tui", true).await;
    attach(&mut c, "ws").await;
    let (_, before) = undone(&mut c).await;
    assert!(format!("{before:?}").contains("made.txt"));
    let shown = plan(&mut c, 2).await.unwrap();
    assert_eq!(shown.message, "one");
    assert!(plan(&mut c, 3).await.is_err());
    fx.stop().await;
}

#[tokio::test]
async fn a_plan_gets_old() {
    let script = Script::new(vec![write_call("c1", "a.txt"), say("ok"), say("more")]);
    let fx = fixture(vec![script]).await;
    let mut c = fx.client("tui", true).await;
    new_session(&mut c, &fx.ws, None).await;
    attach(&mut c, "ws").await;
    assert!(plan(&mut c, 1).await.is_err());
    send(&mut c, "ws", "one").await;
    turn_end(&mut c).await;
    let shown = plan(&mut c, 1).await.unwrap();
    // By a file.
    fs::write(fx.ws.join("a.txt"), "the user's").unwrap();
    let Payload::UndoPlan(new) = apply(&mut c, &shown.id).await.unwrap() else {
        panic!();
    };
    assert!(new.stale);
    assert_eq!(new.changed_later, ["a.txt"]);
    assert!(fx.ws.join("a.txt").exists());
    // By a message.
    send(&mut c, "ws", "two").await;
    turn_end(&mut c).await;
    let Payload::UndoPlan(new) = apply(&mut c, &new.id).await.unwrap() else {
        panic!();
    };
    assert_eq!((new.message.as_str(), new.delete.len()), ("two", 0));
    fx.stop().await;
}

#[tokio::test]
async fn not_while_a_turn_runs() {
    let script = Script::new(vec![Step::Hang]);
    let fx = fixture(vec![script]).await;
    let mut c = fx.client("tui", true).await;
    new_session(&mut c, &fx.ws, None).await;
    attach(&mut c, "ws").await;
    send(&mut c, "ws", "one").await;
    until(&mut c, |e, _| {
        matches!(e, SessionEvent::UserMessage { .. }).then_some(())
    })
    .await;
    let e = plan(&mut c, 1).await.unwrap_err();
    assert!(e.to_string().contains("a turn is running"), "{e}");
    c.request(Request::Cancel {
        session: "ws".into(),
    })
    .await
    .unwrap();
    turn_end(&mut c).await;
    // A cancelled turn has a snapshot too.
    assert_eq!(plan(&mut c, 1).await.unwrap().message, "one");
    fx.stop().await;
}

/// What a turn left besides files: its rules, its tasks, its background
/// commands; the tokens spent stay counted.
#[tokio::test]
async fn rules_tasks_and_commands() {
    let call = |id: &str, name: &str, arguments: serde_json::Value| {
        Step::Events(vec![
            Ok(Event::ToolCallStart {
                id: id.into(),
                name: name.into(),
            }),
            Ok(Event::ToolCallEnd {
                id: id.into(),
                arguments,
                signature: None,
            }),
            Ok(Event::Usage {
                input_tokens: 100,
                output_tokens: 10,
                cache_read_tokens: 0,
                cache_write_tokens: 0,
            }),
            Ok(Event::Done {
                stop_reason: StopReason::ToolUse,
            }),
        ])
    };
    let todo = |text: &str| json!({"items": [{"text": text, "state": "active"}]});
    let script = Script::new(vec![
        call("c1", "todo", todo("first")),
        say("ok"),
        call("c2", "todo", todo("second")),
        call(
            "c3",
            "run_command",
            json!({"command": "sleep 30", "background": true}),
        ),
        write_call("c4", "f.txt"),
        say("ok"),
        write_call("c5", "f.txt"),
    ]);
    let fx = Fixture::start(vec![script]).await;
    fs::write(
        &fx.config,
        format!("{CONFIG}\n[permissions.allow]\nrun_command = [\"sleep\"]\n"),
    )
    .unwrap();
    let mut c = fx.client("tui", true).await;
    new_session(&mut c, &fx.ws, None).await;
    attach(&mut c, "ws").await;
    send(&mut c, "ws", "one").await;
    turn_end(&mut c).await;
    send(&mut c, "ws", "two").await;
    let q = question(&mut c).await;
    let always = Answer::AllowAlways {
        rules: vec!["write_file(f.txt)".into()],
        save: None,
    };
    answer(&mut c, "ws", &q.id, always).await.unwrap();
    turn_end(&mut c).await;
    let used = c.list().await.unwrap()[0].usage;
    assert!(used.input_tokens >= 300);
    let shown = plan(&mut c, 1).await.unwrap();
    assert_eq!(shown.commands, ["sleep 30"]);
    assert_eq!(shown.stopped, ["sleep 30"]);
    apply(&mut c, &shown.id).await.unwrap();
    let (event, _) = undone(&mut c).await;
    assert!(matches!(
        event,
        SessionEvent::Undone {
            context_tokens: 110,
            ..
        }
    ));
    let (tasks, _) = until(&mut c, |e, _| match e {
        SessionEvent::TodoChanged { items } => Some(items.clone()),
        _ => None,
    })
    .await;
    assert_eq!(tasks[0].text, "first");
    let info = c.list().await.unwrap().remove(0);
    assert_eq!((info.usage, info.background_running), (used, 0));
    assert_eq!(info.state, State::Idle);
    // The "always" of the undone turn is gone: it asks again.
    send(&mut c, "ws", "three").await;
    let q = question(&mut c).await;
    assert!(q.summary.contains("f.txt"), "{}", q.summary);
    answer(&mut c, "ws", &q.id, Answer::Cancel).await.unwrap();
    turn_end(&mut c).await;
    fx.stop().await;
}

/// A message sent while the files are put back starts its turn after.
#[tokio::test]
async fn a_message_meanwhile_waits() {
    let script = Script::new(vec![write_call("c1", "a.txt"), say("ok"), say("later")]);
    let fx = fixture(vec![script]).await;
    let mut c = fx.client("tui", true).await;
    let mut other = fx.client("other", true).await;
    new_session(&mut c, &fx.ws, None).await;
    attach(&mut c, "ws").await;
    send(&mut c, "ws", "one").await;
    turn_end(&mut c).await;
    let shown = plan(&mut c, 1).await.unwrap();
    let (applied, ()) = tokio::join!(apply(&mut c, &shown.id), async {
        tokio::time::sleep(Duration::from_millis(1)).await;
        send(&mut other, "ws", "two").await;
    });
    // Whichever came first: never a half of both.
    let was_undone = matches!(applied.unwrap(), Payload::Undone { .. });
    assert_eq!(turn_end(&mut c).await, EndReason::Done);
    assert_eq!(fx.ws.join("a.txt").exists(), !was_undone);
    let last = format!("{:?}", history(&fx).last().unwrap());
    assert!(last.contains("later"), "{last}");
    fx.stop().await;
}

/// The server stopped in the middle: the next load finishes the undo.
#[tokio::test]
async fn a_resume_finishes_it() {
    let scripts = (0..4).map(|_| Script::new(vec![])).collect::<Vec<_>>();
    let first = Script::new(vec![say("hello"), write_call("c1", "a.txt"), say("ok")]);
    let mut all = vec![first];
    all.extend(scripts);
    let mut fx = fixture(all).await;
    let mut c = fx.client("tui", true).await;
    new_session(&mut c, &fx.ws, None).await;
    attach(&mut c, "ws").await;
    send(&mut c, "ws", "one").await;
    turn_end(&mut c).await;
    let kept = history(&fx);
    send(&mut c, "ws", "two").await;
    turn_end(&mut c).await;
    // `undo.json` as `undo_apply` writes it first.
    let (store, _) = store::list(&fx.sessions_dir()).remove(0);
    let log: Vec<SessionEvent> = store
        .stamped()
        .unwrap()
        .into_iter()
        .map(|s| s.event)
        .collect();
    let workspace = crate::permissions::Workspace::new(&fx.ws, &[], None).unwrap();
    let permissions = crate::config::permissions::parse_for_test("[permissions]\n", None);
    let rules = crate::permissions::SessionRules::default();
    let checker = crate::permissions::Checker {
        permissions: &permissions,
        session: &rules,
        workspace: &workspace,
        saved: &[],
    };
    // Written once the session no longer writes: at the stop.
    let snapshots = crate::session::snapshot::Snapshots::new(store.dir(), None);
    let made = tokio::time::timeout(WAIT, async {
        loop {
            match crate::session::undo::plan("p".into(), 1, &snapshots, &log, &[], &checker) {
                Ok(plan) => return plan,
                Err(_) => tokio::time::sleep(Duration::from_millis(10)).await,
            }
        }
    })
    .await
    .unwrap();
    made.pending.write(store.dir()).unwrap();
    fx.restart().await;
    let mut c = fx.client("tui", true).await;
    attach(&mut c, "ws").await;
    undone(&mut c).await;
    assert!(!fx.ws.join("a.txt").exists());
    assert_eq!(history(&fx), kept);
    assert!(!crate::session::undo::is_pending(store.dir()));
    // Once: the next load finds nothing to do, also with the file back.
    made.pending.write(store.dir()).unwrap();
    fs::write(fx.ws.join("a.txt"), "hello\n").unwrap();
    fx.restart().await;
    let mut c = fx.client("tui", true).await;
    attach(&mut c, "ws").await;
    assert!(fx.ws.join("a.txt").exists());
    assert!(!crate::session::undo::is_pending(store.dir()));
    let log = store.stamped().unwrap();
    let count = log
        .iter()
        .filter(|s| matches!(s.event, SessionEvent::Undone { .. }))
        .count();
    assert_eq!(count, 1);
    fx.stop().await;
}

#[tokio::test]
async fn images_come_back_and_export_has_no_snapshots() {
    let script = Script::new(vec![say("nice")]);
    let fx = fixture(vec![script]).await;
    fs::write(
        &fx.config,
        CONFIG.replace(
            "default_model = \"fake/one\"",
            "default_model = \"fake/two\"",
        ),
    )
    .unwrap();
    let mut c = fx.client("tui", true).await;
    new_session(&mut c, &fx.ws, None).await;
    attach(&mut c, "ws").await;
    let data = crate::image::base64(&crate::image::fixtures::png(4, 4));
    c.request(Request::Send {
        client_id: None,
        session: "ws".into(),
        text: "see [Image #1]".into(),
        images: vec![crate::protocol::Upload {
            number: 1,
            data: data.clone(),
        }],
    })
    .await
    .unwrap();
    turn_end(&mut c).await;
    let file = fx.tmp.path().join("out.json");
    c.request(Request::Export {
        session: "ws".into(),
        path: file.clone(),
    })
    .await
    .unwrap();
    assert!(!fs::read_to_string(&file).unwrap().contains("snapshot"));
    let shown = plan(&mut c, 1).await.unwrap();
    let Payload::Undone { images, text, .. } = apply(&mut c, &shown.id).await.unwrap() else {
        panic!();
    };
    assert_eq!(text, "see [Image #1]");
    assert_eq!((images.len(), images[0].data == data), (1, true));
    assert!(history(&fx).is_empty());
    fx.stop().await;
}

fn command_call(id: &str, command: &str) -> Step {
    Step::Events(vec![
        Ok(Event::ToolCallStart {
            id: id.into(),
            name: "run_command".into(),
        }),
        Ok(Event::ToolCallEnd {
            id: id.into(),
            arguments: json!({"command": command}),
            signature: None,
        }),
        Ok(Event::Done {
            stop_reason: StopReason::ToolUse,
        }),
    ])
}

/// The repositories of workspaces (RFC 0066).
fn workspaces(fx: &Fixture) -> usize {
    let state = fx.sessions_dir().parent().unwrap().to_path_buf();
    fs::read_dir(state.join("workspaces")).map_or(0, Iterator::count)
}

#[tokio::test]
async fn what_a_command_changed_is_undone_also_after_a_restart() {
    let first = Script::new(vec![
        // The same id in two answers, as some providers give them.
        command_call("call_1", "echo new > a.txt"),
        command_call("call_1", "echo made > b.txt"),
        say("ok"),
    ]);
    let mut fx = fixture(vec![first, Script::new(Vec::new())]).await;
    fs::write(fx.ws.join("a.txt"), "old\n").unwrap();
    let mut c = fx.client("tui", true).await;
    new_session(&mut c, &fx.ws, None).await;
    attach(&mut c, "ws").await;
    send(&mut c, "ws", "go").await;
    turn_end(&mut c).await;
    assert_eq!(fs::read_to_string(fx.ws.join("a.txt")).unwrap(), "new\n");
    fx.restart().await;
    let mut c = fx.client("tui", true).await;
    attach(&mut c, "ws").await;
    let shown = plan(&mut c, 1).await.unwrap();
    assert!(shown.commands.is_empty(), "{shown:?}");
    let by = &shown.by_commands;
    assert_eq!(by.len(), 2, "{shown:?}");
    assert_eq!(by[0].command, "echo new > a.txt");
    assert_eq!(
        (&by[0].put_back[..], &by[1].delete[..]),
        (&["a.txt".into()][..], &["b.txt".into()][..])
    );
    let Payload::Undone { failed, .. } = apply(&mut c, &shown.id).await.unwrap() else {
        panic!();
    };
    assert!(failed.is_empty(), "{failed:?}");
    assert_eq!(fs::read_to_string(fx.ws.join("a.txt")).unwrap(), "old\n");
    assert!(!fx.ws.join("b.txt").exists());
    // The copy of the workspace goes with its last session.
    assert_eq!(workspaces(&fx), 1);
    c.request(Request::Kill {
        session: "ws".into(),
    })
    .await
    .unwrap();
    tokio::time::timeout(WAIT, async {
        while workspaces(&fx) > 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    fx.stop().await;
}

#[tokio::test]
async fn nothing_is_kept_with_undo_commands_off() {
    let script = Script::new(vec![command_call("c1", "echo new > a.txt"), say("ok")]);
    let fx = fixture(vec![script]).await;
    let config = fs::read_to_string(&fx.config).unwrap();
    fs::write(
        &fx.config,
        format!("{config}\n[session]\nundo_commands = false\n"),
    )
    .unwrap();
    let mut c = fx.client("tui", true).await;
    new_session(&mut c, &fx.ws, None).await;
    attach(&mut c, "ws").await;
    send(&mut c, "ws", "go").await;
    turn_end(&mut c).await;
    let shown = plan(&mut c, 1).await.unwrap();
    assert_eq!(shown.commands, ["echo new > a.txt"]);
    assert!(shown.by_commands.is_empty());
    assert_eq!(workspaces(&fx), 0);
    fx.stop().await;
}
