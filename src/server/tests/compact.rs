//! `compact` through the protocol (RFC 0062).

use super::*;

async fn compact(c: &mut Client, hint: Option<&str>) -> std::result::Result<Payload, Error> {
    c.request(Request::Compact {
        session: "ws".into(),
        hint: hint.map(str::to_owned),
    })
    .await
}

async fn info(c: &mut Client) -> SessionInfo {
    match c.request(Request::List { label: None }).await.unwrap() {
        Payload::Sessions { sessions } => sessions.into_iter().next().unwrap(),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn compact_shortens_an_idle_session_and_the_info_says_so() {
    let script = Script::new(vec![say("one"), Step::Hang, say("SUMMARY"), say("after")]);
    let mut fx = Fixture::start(vec![script.clone()]).await;
    let mut c = fx.client("tui", true).await;
    new_session(&mut c, &fx.ws, None).await;
    attach(&mut c, "ws").await;
    // Nothing to shorten yet.
    let e = compact(&mut c, None).await.unwrap_err();
    assert!(e.to_string().contains("nothing to shorten yet"), "{e}");
    send(&mut c, "ws", "first").await;
    turn_end(&mut c).await;
    // Not while a turn runs.
    send(&mut c, "ws", "second").await;
    until(&mut c, |e, _| {
        matches!(e, SessionEvent::UserMessage { text, .. } if text == "second").then_some(())
    })
    .await;
    let e = compact(&mut c, None).await.unwrap_err();
    assert!(e.to_string().contains("a turn is running"), "{e}");
    c.request(Request::Cancel {
        session: "ws".into(),
    })
    .await
    .unwrap();
    turn_end(&mut c).await;
    until(&mut c, |e, _| {
        matches!(e, SessionEvent::State { state: State::Idle }).then_some(())
    })
    .await;
    assert!(info(&mut c).await.compacted.is_none());

    compact(&mut c, Some("keep it short")).await.unwrap();
    let (messages, before) = until(&mut c, |e, _| match e {
        SessionEvent::Compacted { messages, .. } => Some(*messages),
        _ => None,
    })
    .await;
    assert_eq!(messages, 1);
    assert!(before.contains(&SessionEvent::State {
        state: State::Working
    }));
    until(&mut c, |e, _| {
        matches!(e, SessionEvent::State { state: State::Idle }).then_some(())
    })
    .await;
    let compacted = info(&mut c).await.compacted.unwrap();
    assert_eq!((compacted.times, compacted.messages), (1, 1));
    // No turn was counted.
    assert_eq!(info(&mut c).await.turns, 2);

    // The next turn sends the head; a resumed session keeps it.
    send(&mut c, "ws", "third").await;
    turn_end(&mut c).await;
    let sent = format!(
        "{:?}",
        script.requests.lock().unwrap().last().unwrap().messages
    );
    assert!(sent.contains("SUMMARY"), "{sent}");
    fx.restart().await;
    let mut c = fx.client("tui", true).await;
    let session = attach(&mut c, "ws").await;
    assert_eq!(session.compacted.map(|c| c.times), Some(1));
    fx.stop().await;
}

#[tokio::test]
async fn an_undo_before_the_shortening_takes_it_away() {
    let script = Script::new(vec![
        say("one"),
        say("two"),
        say("SUMMARY"),
        say("three"),
        say("again"),
    ]);
    let fx = Fixture::start(vec![script.clone()]).await;
    let mut c = fx.client("tui", true).await;
    new_session(&mut c, &fx.ws, None).await;
    attach(&mut c, "ws").await;
    for text in ["first", "second"] {
        send(&mut c, "ws", text).await;
        turn_end(&mut c).await;
    }
    compact(&mut c, None).await.unwrap();
    until(&mut c, |e, _| {
        matches!(e, SessionEvent::Compacted { .. }).then_some(())
    })
    .await;
    send(&mut c, "ws", "third").await;
    turn_end(&mut c).await;
    assert!(info(&mut c).await.compacted.is_some());
    // Undoing the last turn keeps it; the one before it does not.
    let Payload::UndoPlan(plan) = c
        .request(Request::UndoPlan {
            session: "ws".into(),
            turns: 2,
        })
        .await
        .unwrap()
    else {
        panic!();
    };
    c.request(Request::UndoApply {
        session: "ws".into(),
        plan: plan.id,
    })
    .await
    .unwrap();
    assert!(info(&mut c).await.compacted.is_none());
    send(&mut c, "ws", "fourth").await;
    turn_end(&mut c).await;
    let sent = format!(
        "{:?}",
        script.requests.lock().unwrap().last().unwrap().messages
    );
    assert!(
        !sent.contains("SUMMARY") && sent.contains("first"),
        "{sent}"
    );
    fx.stop().await;
}
