//! The prompt bar: what is asked and which keys answer.

use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use crate::events::{Choice, QuestionKind};
use crate::permissions::Scope;
use crate::tools::Details;
use crate::tui::prompt::{Mode, Prompt};
use crate::tui::style::Look;
use crate::tui::wrap::{Piece, plain, wrap};

const EXPLAIN: &str = "Message to the model: ";

/// The rows of the bar in `width` cells.
pub fn lines(prompt: &Prompt, width: usize, look: &Look) -> Vec<Line<'static>> {
    let mut out = Vec::new();
    if let Some(note) = crate::text::safe::hidden_note(prompt.hidden, look.symbols.unicode) {
        out.extend(plain(&note, width, look.styles.warning));
    }
    if let Some(error) = &prompt.error {
        out.extend(plain(
            &format!("not accepted: {error}"),
            width,
            look.styles.error,
        ));
    }
    match &prompt.mode {
        Mode::Choices => choices(&mut out, prompt, width, look),
        Mode::Always { proposal, scope } => {
            always(&mut out, prompt, (*proposal, *scope), width, look);
        }
        Mode::Explain(editor) => {
            // A long message scrolls in its one row, with the cursor.
            let (rows, (row, _)) = editor.rows(width.saturating_sub(EXPLAIN.len()));
            let shown = rows.get(row).cloned().unwrap_or_default();
            out.push(Line::from(vec![
                Span::styled(EXPLAIN, look.styles.accent),
                Span::styled(shown, look.styles.text),
            ]));
        }
    }
    out
}

/// The cursor while a message to the model is typed.
pub fn cursor(prompt: &Prompt, area: Rect) -> Option<(u16, u16)> {
    let Mode::Explain(editor) = &prompt.mode else {
        return None;
    };
    let width = usize::from(area.width);
    let (_, (_, cell)) = editor.rows(width.saturating_sub(EXPLAIN.len()));
    let note_rows = crate::text::safe::hidden_note(prompt.hidden, true)
        .map_or(0, |n| plain(&n, width, Default::default()).len());
    let error_rows = note_rows
        + prompt.error.as_ref().map_or(0, |e| {
            plain(&format!("not accepted: {e}"), width, Default::default()).len()
        });
    Some((
        area.x + u16::try_from(EXPLAIN.len() + cell).ok()?,
        area.y + u16::try_from(error_rows).ok()?,
    ))
}

fn keys_piece(text: String, look: &Look) -> Piece {
    (text, look.styles.accent)
}

fn choices(out: &mut Vec<Line<'static>>, prompt: &Prompt, width: usize, look: &Look) {
    let question = &prompt.shown;
    let none: Piece = (String::new(), look.styles.text);
    let mut head: Vec<Piece> = Vec::new();
    let mut keys = Vec::new();
    match &question.kind {
        QuestionKind::Permission(p) => {
            if let Details::LspStart { command, .. } = &p.details {
                // `Start language server rust-analyzer in ~/ws/sprcode?`
                let mut summary = question.summary.clone();
                if let Some(first) = summary.get(..1) {
                    summary = format!(
                        "{}{}?",
                        first.to_uppercase(),
                        summary.get(1..).unwrap_or("")
                    );
                }
                out.extend(wrap(&[(summary, look.styles.text)], width, &none, &none));
                head.push((format!("command: {}  ", command.join(" ")), look.styles.dim));
                head.push((
                    "It may run build scripts and macros of the project.".to_owned(),
                    look.styles.warning,
                ));
            } else {
                // `edit: src/parse.rs`; the rule text keeps `edit_file`.
                let tool = p.call.tool.name();
                let summary = match question.summary.strip_prefix(tool) {
                    Some(rest) if rest.starts_with(':') => {
                        format!("{}{rest}", p.call.tool.label())
                    }
                    _ => question.summary.clone(),
                };
                head.push((format!("{summary}  "), look.styles.text));
                head.push((format!("asks: {}", p.reason_text), look.styles.dim));
            }
            if let Some(why) = &p.not_undone {
                out.extend(plain(
                    &format!("cannot be undone: {why}"),
                    width,
                    look.styles.warning,
                ));
            }
            for choice in &question.choices {
                let label = match choice {
                    Choice::Allow => "[y] yes",
                    Choice::AllowAlways if prompt.can_always() => "[a] always",
                    Choice::Deny => "[n] no",
                    Choice::DenyMessage => "[e] explain",
                    Choice::Cancel => "[Esc] cancel",
                    _ => continue,
                };
                keys.push(label);
            }
        }
        QuestionKind::Limit(limit) => {
            head.push((
                format!(
                    "Turn limit reached ({} requests, {} tool calls). Continue?",
                    limit.requests, limit.tool_calls
                ),
                look.styles.text,
            ));
            keys.extend(["[y] yes", "[n] stop"]);
        }
        // Drawn as a box (`view::ask`); the bar is not shown.
        QuestionKind::AskUser(_) => {
            head.push((question.summary.clone(), look.styles.text));
        }
    }
    out.extend(wrap(&head, width, &none, &none));
    let keys = keys_piece(keys.join("  "), look);
    out.extend(wrap(&[keys], width, &none, &none));
}

fn always(
    out: &mut Vec<Line<'static>>,
    prompt: &Prompt,
    (proposal, scope): (usize, usize),
    width: usize,
    look: &Look,
) {
    let none: Piece = (String::new(), look.styles.text);
    let proposals = prompt.proposals();
    let rules = proposals
        .get(proposal)
        .map(|rules| rules.join(", "))
        .unwrap_or_default();
    let head = [
        ("Always allow: ".to_owned(), look.styles.dim),
        (rules, look.styles.text),
    ];
    out.extend(wrap(&head, width, &none, &none));
    // For how long (RFC 0064): only when it may be saved.
    let scopes = prompt.scopes(proposal);
    if scopes.len() > 1 {
        let (open, close) = if look.symbols.unicode {
            ("‹", "›")
        } else {
            ("<", ">")
        };
        let mut line: Vec<Piece> = vec![("For: ".to_owned(), look.styles.dim)];
        for (i, s) in scopes.iter().enumerate() {
            let label = s.map_or("this session", Scope::label);
            if i == scope {
                line.push((format!("{open}{label}{close}"), look.styles.accent));
            } else {
                line.push((format!(" {label} "), look.styles.text));
            }
            line.push((" ".to_owned(), look.styles.text));
        }
        out.extend(wrap(&line, width, &none, &none));
        let meaning = match scopes.get(scope).copied().flatten() {
            Some(Scope::Workspace) if !prompt.place.is_empty() => {
                Some(format!("later sessions in {} will not ask", prompt.place))
            }
            Some(Scope::Workspace) => Some("later sessions in this workspace will not ask".into()),
            Some(Scope::Everywhere) => {
                Some("later sessions in every workspace will not ask".into())
            }
            None => None,
        };
        if let Some(meaning) = meaning {
            out.extend(plain(&meaning, width, look.styles.warning));
        }
    }
    let mut keys = Vec::new();
    if proposals.len() > 1 {
        keys.push(format!(
            "({}/{})  [Tab] wider",
            proposal + 1,
            proposals.len()
        ));
    }
    if scopes.len() > 1 {
        let arrows = if look.symbols.unicode {
            "[←/→]"
        } else {
            "[Left/Right]"
        };
        keys.push(format!("{arrows} change"));
    }
    keys.push("[Enter] confirm  [Esc] back".to_owned());
    out.extend(wrap(
        &[keys_piece(keys.join("  "), look)],
        width,
        &none,
        &none,
    ));
}
