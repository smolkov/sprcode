//! Syntax highlighting in questions and answers (RFC 0060).

use super::*;
use crate::highlight::{CodeTheme, Colouring};

fn style(colour: bool, code: Option<Code>) -> Style {
    Style {
        name: "sprcode".into(),
        place: "~/ws".into(),
        unicode: true,
        colour,
        code,
        pager: false,
    }
}

fn code() -> Option<Code> {
    Code::new(CodeTheme::Ansi, Colouring::Ansi256)
}

fn edit(diff: &str) -> Question {
    permission(
        Details::EditFile {
            path: path("src/a.rs"),
            diff: crate::tools::Text::new(diff.into()),
            first_line: 1,
            last_line: 2,
            occurrences: 1,
            size: 3,
            modified: None,
        },
        vec![],
    )
}

const DIFF: &str = "@@ -1,2 +1,2 @@\n-/* old\n+let a = 1;\n fn b() {}\n";

#[test]
fn diffs_in_questions_by_colour_and_setting() {
    let q = edit(DIFF);
    // Highlighted: the markers in their colours, the code after them.
    let on = render_question_styled(&q, &style(true, code()));
    assert!(on.contains("    \x1b[36m@@ -1,2 +1,2 @@\x1b[0m\n"), "{on}");
    assert!(
        on.contains("    \x1b[31m-\x1b[0m\x1b[3;90m/* old\x1b[0m\n"),
        "{on}"
    );
    // The comment opened on the `-` line does not colour the `+` line.
    assert!(
        on.contains("    \x1b[32m+\x1b[0m\x1b[36mlet\x1b[0m a = \x1b[33m1\x1b[0m;\n"),
        "{on}"
    );
    // `syntax_highlight = false`: whole lines in the diff colours, as before.
    let lines = render_question_styled(&q, &style(true, None));
    assert!(
        lines.contains("    \x1b[32m+let a = 1;\x1b[0m\n"),
        "{lines}"
    );
    // No colour (`NO_COLOR`, not a terminal): no escape at all.
    let off = render_question_styled(&q, &style(false, None));
    assert!(!off.contains('\x1b'), "{off}");
    assert!(off.contains("    +let a = 1;\n"), "{off}");
    assert!(Code::detect(true, false, Some("truecolor")).is_none());
    assert!(Code::detect(false, true, Some("truecolor")).is_none());
}

#[test]
fn new_files_by_their_name() {
    let mut details = new_file(1);
    if let Details::WriteFile {
        path: p, content, ..
    } = &mut details
    {
        *p = path("Cargo.toml");
        *content = Some(crate::tools::Text::new("[package]\nname = \"a\"".into()));
    }
    let text = render_question_styled(&permission(details, vec![]), &style(true, code()));
    assert!(
        text.contains("    [package]\n") || text.contains("\x1b["),
        "{text}"
    );
    assert!(text.contains("\x1b[32m\"a\"\x1b[0m"), "{text}");
}

#[test]
fn command_parts_as_shell_and_still_aligned() {
    let part = |text: &str| PartDecision {
        text: text.into(),
        words: vec![],
        assignments: 0,
        decision: Decision {
            action: Action::Ask,
            reason: Reason::Default {
                tool: Tool::RunCommand,
            },
        },
    };
    let details = Details::RunCommand {
        command: "echo \"hi\" && ls".into(),
        cwd: "~/ws".into(),
        timeout_s: 120,
        env: vec![],
        parts: vec![part("echo \"hi\""), part("ls")],
        redirects: vec![],
        sandbox: None,
        background: false,
    };
    let text = render_question_styled(&permission(details, vec![]), &style(true, code()));
    assert!(
        text.contains("  part 1   \x1b[34mecho\x1b[0m \x1b[32m\"hi\"\x1b[0m  ask "),
        "{text}"
    );
    // Padded by the visible width.
    assert!(
        text.contains("  part 2   \x1b[34mls\x1b[0m         ask "),
        "{text}"
    );
}

#[test]
fn code_blocks_of_ask_user_context() {
    use crate::events::{ASK_USER_CHOICES, AskCall, AskUser};
    let arguments = serde_json::json!({
        "questions": [{"question": "Which?", "header": "Pick",
                       "options": [{"label": "A"}, {"label": "B"}]}],
        "context": "Now:\n```rust\nfn a() {}\n```"
    });
    let asked = crate::tools::ask_user::check(&arguments).unwrap();
    let mut q = permission(new_file(1), vec![]);
    q.choices = ASK_USER_CHOICES.to_vec();
    q.kind = QuestionKind::AskUser(Box::new(AskUser {
        call: AskCall {
            tool: "ask_user".into(),
            id: "c1".into(),
            arguments,
        },
        questions: asked.questions,
        context: asked.context,
        text: None,
    }));
    let text = render_question_styled(&q, &style(true, code()));
    assert!(text.contains("  \x1b[2m```rust\x1b[0m\n"), "{text}");
    assert!(
        text.contains("  \x1b[35mfn\x1b[0m \x1b[34ma\x1b[0m"),
        "{text}"
    );
    let plain = render_question_styled(&q, &style(false, None));
    assert!(plain.contains("  ```rust\n  fn a() {}\n  ```\n"), "{plain}");
}

fn delta(text: &str) -> SessionEvent {
    SessionEvent::TextDelta { text: text.into() }
}

fn done(text: &str) -> SessionEvent {
    SessionEvent::TextDone { text: text.into() }
}

const ANSWER: &str = "Try:\n```rust\nlet s = \"grüße\";\n```\nok";

#[test]
fn answers_streamed_in_pieces_as_whole() {
    let mut whole = Conversation::new(true, true, code());
    let expected = format!(
        "{}{}",
        whole.event(&delta(ANSWER), false),
        whole.event(&done(ANSWER), false)
    );
    assert!(expected.contains("\x1b[36mlet\x1b[0m"), "{expected:?}");
    assert!(expected.ends_with("ok\n"), "{expected:?}");
    let chars: Vec<char> = ANSWER.chars().collect();
    for size in [1, 2, 4, 9] {
        let mut c = Conversation::new(true, true, code());
        let mut out = String::new();
        for piece in chars.chunks(size) {
            out.push_str(&c.event(&delta(&piece.iter().collect::<String>()), false));
        }
        out.push_str(&c.event(&done(ANSWER), false));
        assert_eq!(out, expected, "pieces of {size}");
    }
}

#[test]
fn an_unclosed_fence_ends_with_its_message_or_turn() {
    let mut c = Conversation::new(true, true, code());
    let out = c.event(&delta("```rust\nlet a"), false);
    assert_eq!(out, "\x1b[2m```rust\x1b[0m\n");
    let rest = c.event(&end(EndReason::Cancelled), false);
    assert!(rest.contains("\x1b[36mlet\x1b[0m a"), "{rest:?}");
    assert!(c.mid_line());
    // Without highlighting the text passes as it comes.
    let mut plain = Conversation::new(true, true, None);
    assert_eq!(
        plain.event(&delta("```rust\nlet a"), false),
        "```rust\nlet a"
    );
}

#[test]
fn replayed_answers_are_highlighted_too() {
    let mut c = Conversation::new(true, true, code());
    let out = c.event(&delta(ANSWER), true);
    assert!(out.contains("\x1b[36mlet\x1b[0m"), "{out:?}");
}

#[test]
fn escapes_from_the_model_never_reach_the_output() {
    let mut c = Conversation::new(true, true, code());
    let out = c.event(&delta("```sh\necho \x1b[2J hi\n```\n"), false);
    // Only this module's SGR sequences: each ESC starts `[` digits `m`.
    for (at, _) in out.match_indices('\x1b') {
        let rest = &out[at + 1..];
        let end = rest.find('m').unwrap();
        assert!(
            rest[..end].starts_with('[')
                && rest[1..end].chars().all(|c| c.is_ascii_digit() || c == ';'),
            "{out:?}"
        );
    }
    assert!(!out.contains("[2J"), "{out:?}");
}
