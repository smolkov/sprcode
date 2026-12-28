//! Saved "always" answers through the protocol (RFC 0064): saving from an
//! answer, the `permissions` request, `remove_saved_rule`.

use super::*;
use crate::config::Action;
use crate::permissions::Scope;
use crate::permissions::saved;
use crate::protocol::PermissionsInfo;

async fn permissions(
    c: &mut Client,
    request: Request,
) -> std::result::Result<PermissionsInfo, Error> {
    match c.request(request).await? {
        Payload::Permissions(info) => Ok(*info),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn a_saved_answer_is_listed_and_removed() {
    let script = Script::new(vec![write_call("c1", "a.txt"), say("ok")]);
    let fx = Fixture::start(vec![script]).await;
    let file = fx.tmp.path().join(saved::FILE_NAME);
    let mut c = fx.client("sprcode chat", true).await;
    new_session(&mut c, &fx.ws, Some("s")).await;
    attach(&mut c, "s").await;
    send(&mut c, "s", "go").await;
    let q = question(&mut c).await;
    answer(
        &mut c,
        "s",
        &q.id,
        Answer::AllowAlways {
            rules: vec!["write_file(./a.txt)".into()],
            save: Some(Scope::Workspace),
        },
    )
    .await
    .unwrap();
    assert_eq!(turn_end(&mut c).await, EndReason::Done);
    let entries = saved::read(&file).unwrap().unwrap();
    let ws = fx.ws.canonicalize().unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].workspace.as_deref(), Some(ws.as_path()));

    let info = permissions(
        &mut c,
        Request::Permissions {
            session: "s".into(),
        },
    )
    .await
    .unwrap();
    assert_eq!(info.workspace, ws);
    assert_eq!(info.saved_file.as_deref(), Some(file.as_path()));
    assert_eq!(info.saved_error, None);
    // `deny`, `ask`, `allow`, then the defaults: never back to a looser one.
    let rank = |r: &crate::protocol::RuleInfo| match (r.source.as_str(), r.action) {
        ("default", _) => 3,
        (_, Action::Deny) => 0,
        (_, Action::Ask) => 1,
        (_, Action::Allow) => 2,
    };
    let ranks: Vec<u8> = info.rules.iter().map(rank).collect();
    assert!(ranks.windows(2).all(|w| w[0] <= w[1]), "{ranks:?}");
    let saved_rule = info.rules.iter().find(|r| r.saved.is_some()).unwrap();
    assert_eq!(saved_rule.rule, "write_file(./a.txt)");
    assert_eq!(saved_rule.source, "saved (workspace)");
    assert_eq!(saved_rule.action, Action::Allow);
    // The built-in rules, the one for the file itself among them.
    assert!(info.rules.iter().any(|r| r.source == "built-in"
        && r.action == Action::Deny
        && r.rule.contains(saved::FILE_NAME)));
    assert_eq!(
        info.rules.iter().filter(|r| r.source == "default").count(),
        crate::config::Tool::ALL.len()
    );

    let remove = |scope| Request::RemoveSavedRule {
        session: "s".into(),
        rule: "write_file(./a.txt)".into(),
        scope,
    };
    // Not saved for every workspace.
    let e = permissions(&mut c, remove(Scope::Everywhere))
        .await
        .unwrap_err();
    assert!(e.to_string().contains("no saved rule"), "{e}");
    let info = permissions(&mut c, remove(Scope::Workspace)).await.unwrap();
    assert!(info.rules.iter().all(|r| r.saved.is_none()));
    assert!(saved::read(&file).unwrap().unwrap().is_empty());
    fx.stop().await;
}

#[tokio::test]
async fn a_broken_file_is_reported() {
    let fx = Fixture::start(vec![Script::new(Vec::new())]).await;
    let file = fx.tmp.path().join(saved::FILE_NAME);
    fs::write(&file, "version = 7\n").unwrap();
    fs::set_permissions(
        &file,
        <fs::Permissions as std::os::unix::fs::PermissionsExt>::from_mode(0o600),
    )
    .unwrap();
    let mut c = fx.client("sprcode chat", true).await;
    new_session(&mut c, &fx.ws, Some("s")).await;
    let info = permissions(
        &mut c,
        Request::Permissions {
            session: "s".into(),
        },
    )
    .await
    .unwrap();
    let error = info.saved_error.unwrap();
    assert!(error.contains("version 7 is not known"), "{error}");
    fx.stop().await;
}
