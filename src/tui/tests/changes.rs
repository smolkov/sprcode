//! What commands changed (RFC 0065).

#![allow(clippy::wildcard_imports)]

use super::calls::*;
use super::*;
use crate::tools::changes::{ChangeKind, Changes, FileChange};

fn changed_file(path: &str, lines: usize) -> FileChange {
    let added: String = (1..=lines).map(|i| format!("+{path} {i}\n")).collect();
    FileChange {
        path: path.to_owned(),
        kind: ChangeKind::Changed,
        added: lines,
        removed: 1,
        diff: Some(format!("@@ -1 +1,{lines} @@\n-old\n{added}")),
        note: None,
    }
}

/// A finished command that changed `files`.
fn changing(id: &str, files: Vec<FileChange>, more: usize) -> Vec<SessionEvent> {
    let mut events = command_run(id, 1);
    if let Some(SessionEvent::ToolCall(call)) = events.last_mut() {
        call.changes = Some(Box::new(Changes { files, more }));
    }
    events
}

fn several() -> Vec<FileChange> {
    let mut binary = changed_file("logo.png", 0);
    (binary.diff, binary.removed) = (None, 0);
    binary.kind = ChangeKind::Created;
    binary.note = Some("binary".into());
    vec![changed_file("src/a.rs", 2), binary, changed_file("z", 30)]
}

#[test]
fn frame_changes_of_a_command() {
    let mut events = changing("r1", vec![changed_file("src/a.rs", 2)], 0);
    events.extend(changing("r2", several(), 0));
    let mut app = previewing(events);
    let text = screen(&mut app, 80, 34);
    assert!(text.contains("… 29 more lines"), "{text}");
    insta::assert_snapshot!(text);
}

#[test]
fn the_rest_of_the_changes_opens_with_a_click() {
    let mut app = previewing(changing(
        "r1",
        vec![changed_file("a", 9), changed_file("b", 9)],
        3,
    ));
    let text = screen(&mut app, 80, 30);
    // 24 rows, of which 10 are shown.
    assert!(text.contains("… 14 more lines in 5 files"), "{text}");
    let row = row_of(&mut app, "more lines in");
    app.update(mouse(MouseEventKind::Down(MouseButton::Left), 4, row));
    app.update(mouse(MouseEventKind::Up(MouseButton::Left), 4, row));
    let text = screen(&mut app, 80, 50);
    assert!(
        text.contains("exit code 0") && text.contains("+b 9"),
        "{text}"
    );
    assert!(text.contains("… and 3 files more"), "{text}");
}

#[test]
fn a_failed_command_shows_its_changes_and_none_hides_them() {
    let mut events = changing("r1", vec![changed_file("a", 1)], 0);
    if let Some(SessionEvent::ToolCall(call)) = events.last_mut() {
        call.state = CallState::Cancelled;
    }
    let text = screen(&mut previewing(events.clone()), 80, 20);
    assert!(text.contains("+a 1"), "{text}");
    if let Some(SessionEvent::ToolCall(call)) = events.last_mut() {
        call.state = CallState::Error;
    }
    let text = screen(&mut previewing(events.clone()), 80, 20);
    assert!(text.contains("+a 1"), "{text}");
    // `none` of the settings of `app_with`.
    let mut app = app_with(events);
    assert!(!screen(&mut app, 80, 20).contains("changed 1 file"));
    select_last(&mut app);
    app.update(key(KeyCode::Enter));
    assert!(screen(&mut app, 80, 20).contains("changed 1 file"));
}

#[test]
fn a_command_that_changed_files_is_in_no_group() {
    let mut settings = settings(true, true);
    settings.tui.tool_preview = crate::config::ToolPreview::Changes;
    let mut events = command_run("r1", 1);
    events.extend(command_run("r2", 1));
    events.extend(changing("r3", vec![changed_file("a", 1)], 0));
    let mut app = App::new(settings, attachment(events), Instant::now());
    let text = screen(&mut app, 80, 20);
    assert!(
        text.contains("Ran 2 commands") && text.contains("+a 1"),
        "{text}"
    );
}

#[test]
fn diff_has_the_changes_of_commands() {
    let mut events = edited();
    events.extend(changing(
        "r1",
        vec![changed_file("a", 1), changed_file("b", 1)],
        0,
    ));
    let mut app = previewing(events);
    typed(&mut app, "/diff");
    app.update(key(KeyCode::Enter));
    let text = screen(&mut app, 80, 30);
    assert!(text.contains("3 files"), "{text}");
    assert!(
        text.contains("run cargo test parse") && text.contains("+b 1"),
        "{text}"
    );
    assert!(!text.contains("exit code 0"), "{text}");
}

#[test]
fn copying_a_command_leaves_its_changes_out() {
    let mut app = previewing(changing("r1", vec![changed_file("a", 1)], 0));
    select_last(&mut app);
    let copied = copies(&app.update(ch('y')));
    assert_eq!(copied, ["$ cargo test parse\nline 1\nexit code 0"]);
}

/// An imported session can hold any number.
#[test]
fn forged_counts_do_not_overflow() {
    let mut forged = changed_file("a", 1);
    (forged.added, forged.removed) = (usize::MAX, usize::MAX);
    let mut events = changing("r1", vec![forged.clone(), forged.clone()], usize::MAX);
    events.extend(changing("r2", vec![forged], usize::MAX));
    let mut app = previewing(events);
    screen(&mut app, 80, 30);
    typed(&mut app, "/diff");
    app.update(key(KeyCode::Enter));
    assert!(screen(&mut app, 80, 30).contains("Changes of the last turn"));
}
