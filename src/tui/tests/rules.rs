//! The permissions box and the scope of an "always" answer (RFC 0064).

#![allow(clippy::wildcard_imports)]

use super::keys::command;
use super::*;
use crate::config::Action;
use crate::permissions::Scope;
use crate::protocol::{PermissionsInfo, RuleInfo, SavedRuleInfo};

fn rule(action: Action, rule: &str, source: &str) -> RuleInfo {
    RuleInfo {
        action,
        rule: rule.into(),
        source: source.into(),
        file: None,
        except: Vec::new(),
        saved: None,
    }
}

fn rules_found() -> PermissionsInfo {
    let mut env = rule(Action::Deny, "read(.env*)", "config.toml:12");
    env.file = Some("/home/u/.config/sprcode/config.toml".into());
    env.except = vec![".env.example".into()];
    let mut saved = rule(
        Action::Allow,
        "run_command(cargo test)",
        "saved (workspace)",
    );
    saved.saved = Some(SavedRuleInfo {
        scope: Scope::Workspace,
        added: "2026-12-19".into(),
    });
    let mut everywhere = rule(Action::Allow, "fetch_url(docs.rs)", "saved (everywhere)");
    everywhere.saved = Some(SavedRuleInfo {
        scope: Scope::Everywhere,
        added: "2026-12-20".into(),
    });
    PermissionsInfo {
        workspace: "/ws/project".into(),
        rules: vec![
            env,
            rule(Action::Deny, "edit(.git, .git/**)", "built-in"),
            rule(Action::Ask, "run_command(git push)", "agent plan"),
            rule(Action::Allow, "edit_file(src/**)", "session"),
            saved,
            everywhere,
            rule(Action::Allow, "read_file", "default"),
            rule(Action::Ask, "edit_file", "default"),
        ],
        saved_file: Some("/home/u/.config/sprcode/permissions.toml".into()),
        saved_error: None,
        left_out: Vec::new(),
    }
}

fn request() -> Request {
    Request::Permissions {
        session: "project".into(),
    }
}

fn answer(info: PermissionsInfo) -> Input {
    Input::Response {
        request: request(),
        result: Ok(Payload::Permissions(Box::new(info))),
    }
}

fn open(info: PermissionsInfo) -> App {
    let mut app = app();
    assert_eq!(requests(&command(&mut app, "/permissions")), [request()]);
    assert!(app.rules_box.is_none(), "it opens with the answer");
    app.update(answer(info));
    assert!(app.rules_box.is_some());
    app
}

fn chosen(app: &App) -> String {
    app.rules_box
        .as_ref()
        .unwrap()
        .chosen()
        .unwrap()
        .rule
        .clone()
}

#[test]
fn frame_rules_box() {
    let mut app = open(rules_found());
    insta::assert_snapshot!(screen(&mut app, 80, 24));
}

#[test]
fn frame_rules_box_ascii() {
    let mut app = App::new(
        settings(false, true),
        attachment(Vec::new()),
        Instant::now(),
    );
    command(&mut app, "/permissions");
    let mut info = rules_found();
    info.saved_error = Some("saved permission rules are not used: version 2".into());
    app.update(answer(info));
    let text = screen(&mut app, 80, 24);
    assert!(text.is_ascii(), "{text}");
    insta::assert_snapshot!(text);
}

#[test]
fn the_filter_looks_at_rules_and_sources() {
    let mut app = open(rules_found());
    typed(&mut app, "saved");
    assert_eq!(chosen(&app), "run_command(cargo test)");
    app.update(key(KeyCode::Down));
    assert_eq!(chosen(&app), "fetch_url(docs.rs)");
    app.update(key(KeyCode::Down));
    assert_eq!(chosen(&app), "fetch_url(docs.rs)");
    typed(&mut app, "xyz");
    assert!(app.rules_box.as_ref().unwrap().chosen().is_none());
    assert!(screen(&mut app, 80, 24).contains("no rule"));
}

#[test]
fn delete_removes_a_saved_rule_after_yes() {
    let mut app = open(rules_found());
    typed(&mut app, "cargo");
    // Any other key keeps it.
    assert!(requests(&app.update(key(KeyCode::Delete))).is_empty());
    assert!(
        screen(&mut app, 100, 24)
            .contains("Remove saved rule allow run_command(cargo test) for this workspace? y yes")
    );
    assert!(requests(&app.update(ch('n'))).is_empty());
    assert!(app.rules_box.as_ref().unwrap().confirm.is_none());
    app.update(key(KeyCode::Delete));
    let effects = app.update(ch('y'));
    let sent = requests(&effects);
    assert_eq!(
        sent,
        [Request::RemoveSavedRule {
            session: "project".into(),
            rule: "run_command(cargo test)".into(),
            scope: Scope::Workspace,
        }]
    );
    // The answer is the list without it.
    let mut after = rules_found();
    after.rules.retain(|r| r.rule != "run_command(cargo test)");
    app.update(Input::Response {
        request: sent.into_iter().next().unwrap(),
        result: Ok(Payload::Permissions(Box::new(after))),
    });
    let open = app.rules_box.as_ref().unwrap();
    assert!(
        open.info
            .rules
            .iter()
            .all(|r| r.rule != "run_command(cargo test)")
    );
    assert!(!open.asking);
}

#[test]
fn delete_on_other_rules_names_where_they_are() {
    let mut app = open(rules_found());
    assert_eq!(chosen(&app), "read(.env*)");
    app.update(key(KeyCode::Delete));
    assert!(
        screen(&mut app, 100, 24)
            .contains("not a saved rule; change it in /home/u/.config/sprcode/config.toml")
    );
    app.update(key(KeyCode::Down));
    app.update(key(KeyCode::Down));
    app.update(key(KeyCode::Down));
    assert_eq!(chosen(&app), "edit_file(src/**)");
    assert!(requests(&app.update(key(KeyCode::Delete))).is_empty());
    assert!(screen(&mut app, 100, 24).contains("a session rule; it ends with the session"));
}

#[test]
fn a_failed_removal_is_shown_in_the_box() {
    let mut app = open(rules_found());
    typed(&mut app, "docs");
    app.update(key(KeyCode::Delete));
    let request = requests(&app.update(ch('y'))).remove(0);
    app.update(Input::Response {
        request,
        result: Err("no saved rule `fetch_url(docs.rs)` for everywhere".into()),
    });
    assert!(screen(&mut app, 100, 24).contains("no saved rule `fetch_url(docs.rs)`"));
    assert!(app.update(key(KeyCode::Esc)).len() == 1);
    assert!(app.rules_box.is_none());
}

#[test]
fn a_request_that_fails_shows_the_error_and_no_box() {
    let mut app = app();
    command(&mut app, "/permissions");
    app.update(Input::Response {
        request: request(),
        result: Err("no session project".into()),
    });
    assert!(app.rules_box.is_none());
    assert!(screen(&mut app, 80, 24).contains("no session project"));
}

#[test]
fn hidden_characters_in_rules_are_shown() {
    let mut info = rules_found();
    info.rules.insert(
        0,
        rule(Action::Allow, "run_command(echo \u{202e}x)", "session"),
    );
    let mut app = open(info);
    let text = screen(&mut app, 80, 24);
    assert!(text.contains("echo ⟨U+202E⟩x"), "{text}");
}

#[test]
fn a_question_closes_the_box() {
    let mut app = open(rules_found());
    app.update(live(SessionEvent::Question(Box::new(permission()))));
    assert!(app.rules_box.is_none());
}

// The scope of an "always" answer.

#[test]
fn arrows_choose_the_scope_of_always() {
    let mut app = asked();
    app.update(ch('a'));
    let text = screen(&mut app, 80, 24);
    assert!(
        text.contains("For: ‹this session›  this workspace"),
        "{text}"
    );
    // A path rule may not hold everywhere.
    assert!(!text.contains("everywhere"), "{text}");
    app.update(key(KeyCode::Right));
    app.update(key(KeyCode::Right));
    let text = screen(&mut app, 80, 24);
    assert!(text.contains("‹this workspace›"), "{text}");
    assert!(
        text.contains("later sessions in ~/ws/project will not ask"),
        "{text}"
    );
    app.update(key(KeyCode::Tab));
    assert_eq!(
        answer_of(&app.update(key(KeyCode::Enter))),
        Answer::AllowAlways {
            rules: vec!["edit_file(src/**)".into()],
            save: Some(Scope::Workspace),
        }
    );
}

#[test]
fn the_scope_starts_at_this_session_each_time() {
    let mut app = asked();
    app.update(ch('a'));
    app.update(key(KeyCode::Right));
    app.update(key(KeyCode::Esc));
    app.update(ch('a'));
    assert_eq!(
        answer_of(&app.update(key(KeyCode::Enter))),
        Answer::AllowAlways {
            rules: vec!["edit_file(src/parse.rs)".into()],
            save: None,
        }
    );
}

#[test]
fn a_command_may_be_saved_everywhere() {
    let mut question = permission();
    let QuestionKind::Permission(p) = &mut question.kind else {
        panic!("not a permission");
    };
    p.proposals = vec![
        vec!["run_command(cargo test parse)".into()],
        vec!["run_command(cargo test)".into()],
        vec!["run_command(cargo)".into()],
        vec!["run_command(python)".into()],
    ];
    let mut app = app();
    app.update(live(SessionEvent::Question(Box::new(question))));
    app.update(ch('a'));
    app.update(key(KeyCode::Right));
    app.update(key(KeyCode::Right));
    let text = screen(&mut app, 80, 24);
    assert!(text.contains("‹everywhere›"), "{text}");
    assert!(
        text.contains("later sessions in every workspace will not ask"),
        "{text}"
    );
    insta::assert_snapshot!(text);
    // Too wide to save: only this session, and no scope line.
    for _ in 0..3 {
        app.update(key(KeyCode::Tab));
    }
    let text = screen(&mut app, 80, 24);
    assert!(text.contains("Always allow: run_command(python)"), "{text}");
    assert!(!text.contains("For:"), "{text}");
    assert_eq!(
        answer_of(&app.update(key(KeyCode::Enter))),
        Answer::AllowAlways {
            rules: vec!["run_command(python)".into()],
            save: None,
        }
    );
}
