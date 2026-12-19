//! A question as text, in the layout of `spec/command-chat.md`.

use std::fmt::Write as _;

use crate::config::Action;
use crate::events::{AskUser, Choice, Permission, Question, QuestionKind};
use crate::permissions::Decision;
use crate::tools::{Details, PathDetails, group};

use super::ansi::{diff_colour, paint};
use super::cut;
use super::highlight::Code;

/// New file content shown before `… N more lines`.
const CONTENT_LINES: usize = 40;
/// Width of the label column.
const LABEL: usize = 9;

/// How a question is shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Style {
    /// First word of the header: `sprcode`, or the session name.
    pub name: String,
    /// The workspace as shown (`~/ws/rust/sprcode`).
    pub place: String,
    pub unicode: bool,
    /// ANSI colours for diffs.
    pub colour: bool,
    /// Syntax highlighting of diffs, new files, commands and code blocks
    /// (RFC 0060); `None` without colour or with `tui.syntax_highlight =
    /// false`.
    pub code: Option<Code>,
    /// Whether `v` shows cut content in a pager.
    pub pager: bool,
}

/// The question and its choices; `place` is the workspace as shown
/// (`~/ws/rust/sprcode`).
pub fn render_question(question: &Question, place: &str, unicode: bool) -> String {
    render_question_styled(
        question,
        &Style {
            name: "sprcode".to_owned(),
            place: place.to_owned(),
            unicode,
            colour: false,
            code: None,
            pager: false,
        },
    )
}

/// The most a question's `text` holds on the wire (RFC 0055).
pub const WIRE_TEXT_MAX: usize = 64 * 1024;

/// The question as plain text, for a client that does not know its kind
/// (RFC 0055): as `sprcode chat` shows it, without colours, at most
/// [`WIRE_TEXT_MAX`] bytes, cut at a line with a last line `… cut`.
pub fn wire_text(question: &Question) -> String {
    let name = if question.session.name.is_empty() {
        "sprcode".to_owned()
    } else {
        question.session.name.clone()
    };
    let text = render_question_styled(
        question,
        &Style {
            name,
            place: question.session.workspace.clone(),
            unicode: true,
            colour: false,
            code: None,
            pager: false,
        },
    );
    cut_text(text, WIRE_TEXT_MAX)
}

/// `text` cut to at most `max` bytes at the end of a line, with `… cut`
/// as its last line.
fn cut_text(text: String, max: usize) -> String {
    const MARK: &str = "… cut\n";
    if text.len() <= max {
        return text;
    }
    let mut end = max.saturating_sub(MARK.len());
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    let kept = text.get(..end).unwrap_or_default();
    let kept = match kept.rfind('\n') {
        Some(newline) => kept.get(..=newline).unwrap_or_default(),
        None => kept,
    };
    format!("{kept}{MARK}")
}

/// The question and its choices, in a given style.
pub fn render_question_styled(question: &Question, style: &Style) -> String {
    let unicode = style.unicode;
    // Hidden characters are shown, so a command cannot hide part of itself
    // (RFC 0035).
    let (shown, hidden) = super::safe::visible_question(question, unicode);
    let question = &shown;
    let rule = if unicode { "──" } else { "--" };
    let mut out = format!(
        "{rule} {} {} {} {} {} {rule}\n",
        style.name,
        dot(unicode),
        style.place,
        dot(unicode),
        question.id
    );
    if let Some(note) = super::safe::hidden_note(hidden, unicode) {
        let _ = writeln!(out, "{note}");
    }
    match &question.kind {
        QuestionKind::Permission(p) => permission(&mut out, question, p, style),
        QuestionKind::Limit(_) => {
            let _ = writeln!(out, "{}", question.summary);
        }
        QuestionKind::AskUser(a) => {
            ask_intro(&mut out, a, style);
            out.push_str(&ask_block(a, 0));
            return out;
        }
    }
    out.push_str(&choices(&question.choices));
    out.push('\n');
    out
}

/// The context and the model's text of a question from the model.
fn ask_intro(out: &mut String, a: &AskUser, style: &Style) {
    let unicode = style.unicode;
    if let Some(text) = &a.text {
        let first = text
            .lines()
            .find(|l| !l.trim().is_empty())
            .unwrap_or_default();
        label(out, "model", &format!("\"{}\"", cut(first, 200, unicode)));
    }
    if let Some(context) = &a.context {
        // Its code blocks highlighted by their fence.
        let context = match style.code {
            Some(code) => {
                let mut fences = super::fences::Fences::new(Some(code));
                let mut text = fences.push(context);
                text.push_str(&fences.finish());
                text
            }
            None => context.clone(),
        };
        for line in context.lines() {
            let _ = writeln!(out, "  {line}");
        }
    }
}

/// One question from the model with its numbered options and how to
/// answer (see `spec/command-chat.md`).
pub fn ask_block(a: &AskUser, index: usize) -> String {
    let out = ask_block_text(a, index);
    // The model's text, with its hidden characters shown (RFC 0035).
    super::safe::visible(&out, true).0.into_owned()
}

fn ask_block_text(a: &AskUser, index: usize) -> String {
    let mut out = String::new();
    let Some(q) = a.questions.get(index) else {
        return out;
    };
    let of = if a.questions.len() > 1 {
        format!(" ({}/{})", index + 1, a.questions.len())
    } else {
        String::new()
    };
    let _ = writeln!(out, "? Question from the model{of}: {}", q.question);
    for (i, option) in q.options.iter().enumerate() {
        match &option.description {
            Some(d) => {
                let _ = writeln!(out, "  {}) {} — {d}", i + 1, option.label);
            }
            None => {
                let _ = writeln!(out, "  {}) {}", i + 1, option.label);
            }
        }
    }
    let what = if q.multiple {
        "numbers like 1,3 (text after a `:` is added)"
    } else {
        "a number"
    };
    let _ = writeln!(
        out,
        "Answer: {what}, or text of your own; \"s\" skips, \"c\" cancels the turn"
    );
    out
}

fn dot(unicode: bool) -> &'static str {
    if unicode { "·" } else { "-" }
}

fn label(out: &mut String, name: &str, text: &str) {
    let _ = writeln!(out, "  {name:<LABEL$}{text}");
}

/// Whether the question has content that is cut in the text and can be
/// shown whole with `v`.
pub fn has_more(question: &Question) -> bool {
    full_content(question).is_some_and(|text| text.lines().count() > CONTENT_LINES)
}

/// The new file content of a `write_file` question.
pub fn full_content(question: &Question) -> Option<&str> {
    match &question.kind {
        QuestionKind::Permission(p) => match &p.details {
            Details::WriteFile {
                content: Some(content),
                ..
            } => Some(&content.text),
            _ => None,
        },
        QuestionKind::Limit(_) | QuestionKind::AskUser(_) => None,
    }
}

fn permission(out: &mut String, question: &Question, p: &Permission, style: &Style) {
    let unicode = style.unicode;
    let _ = writeln!(out, "{}", question.summary);
    if let Some(why) = &p.not_undone {
        label(out, "undo", &format!("cannot be undone: {why}"));
    }
    match &p.details {
        Details::RunCommand {
            cwd,
            timeout_s,
            parts,
            redirects,
            sandbox,
            background,
            ..
        } => {
            let sandbox = sandbox
                .as_ref()
                .map(|s| format!(", in {s}"))
                .unwrap_or_default();
            let when = if *background {
                "in the background, until stopped or the session ends".to_owned()
            } else {
                format!("timeout {timeout_s} s")
            };
            label(out, "in", &format!("{cwd}, {when}{sandbox}"));
            let width = parts
                .iter()
                .map(|p| p.text.chars().count())
                .max()
                .unwrap_or(0);
            for (i, part) in parts.iter().enumerate() {
                let shown = command(style.code, &part.text);
                let pad = width.saturating_sub(part.text.chars().count());
                let text = format!("{shown}{:pad$}  {}", "", decision(&part.decision));
                label(out, &format!("part {}", i + 1), &text);
            }
            for r in redirects {
                let arrow = if r.write { ">" } else { "<" };
                let path = if r.path.is_empty() {
                    &r.target
                } else {
                    &r.path
                };
                label(
                    out,
                    if r.write { "writes" } else { "reads" },
                    &format!("{arrow} {path}  {}", decision(&r.decision)),
                );
            }
        }
        Details::ReadFile {
            path,
            first_line,
            last_line,
            lines,
            ..
        } => {
            let of = lines
                .map(|n| format!(" of {}", group(n)))
                .unwrap_or_default();
            label(
                out,
                "file",
                &format!("{}, lines {first_line}–{last_line}{of}", where_(path)),
            );
            label(out, "asks", &p.reason_text);
        }
        Details::ListFiles { path, pattern } => {
            label(out, "in", &format!("{}, pattern {pattern}", where_(path)));
            label(out, "asks", &p.reason_text);
        }
        Details::Lsp {
            path,
            operation,
            server,
            ..
        } => {
            let file = path.as_ref().map(where_).unwrap_or_default();
            label(out, "lsp", &format!("{server}: {operation} {file}"));
            label(out, "asks", &p.reason_text);
        }
        Details::LspStart {
            command, root, env, ..
        } => {
            label(out, "command", &command.join(" "));
            label(out, "in", root);
            for (name, value) in env {
                label(out, "env", &format!("{name}={value}"));
            }
            let _ = writeln!(out, "  It may run build scripts and macros of the project.");
        }
        Details::SearchFiles {
            path,
            pattern,
            ignore_case,
            glob,
        } => {
            let mut text = format!("{pattern} in {}", where_(path));
            if *ignore_case {
                text.push_str(", ignoring case");
            }
            if let Some(glob) = glob {
                let _ = write!(text, ", files {glob}");
            }
            label(out, "search", &text);
            label(out, "asks", &p.reason_text);
        }
        Details::EditFile {
            path,
            diff,
            occurrences,
            ..
        } => {
            let times = if *occurrences == 1 {
                String::new()
            } else {
                format!(", {occurrences} occurrences")
            };
            label(out, "file", &format!("{}{times}", where_(path)));
            label(out, "asks", &p.reason_text);
            diff_block(out, &path.resolved, &diff.text, style);
        }
        Details::MoveFile {
            from,
            to,
            kind,
            entries,
            listed,
            replaces,
            created_dirs,
        } => {
            let what = if kind == "file" {
                String::new()
            } else {
                format!("{kind} ")
            };
            label(
                out,
                "move",
                &format!(
                    "{what}{} → {}{}",
                    where_(from),
                    where_(to),
                    count(*entries, kind)
                ),
            );
            if *replaces {
                label(out, "replaces", &where_(to));
            }
            if !created_dirs.is_empty() {
                label(out, "creates", &created_dirs.join(", "));
            }
            label(out, "asks", &p.reason_text);
            entry_list(out, listed, *entries, unicode);
        }
        Details::GenerateImage {
            paths,
            prompt,
            model,
            size,
            count,
            background,
            format,
            references,
            mask,
            replaces,
        } => {
            let mut what = format!("{model}, {format} {size}");
            if *count > 1 {
                let _ = write!(what, ", {count} images");
            }
            if let Some(background) = background {
                let _ = write!(what, ", {background} background");
            }
            label(out, "image", &what);
            for path in paths {
                label(
                    out,
                    if *replaces { "file" } else { "new file" },
                    &where_(path),
                );
            }
            for path in references {
                label(out, "sends", &where_(path));
            }
            if let Some(mask) = mask {
                label(out, "mask", &where_(mask));
            }
            label(out, "asks", &p.reason_text);
            // The whole prompt: it is what the user pays for.
            block(out, &prompt.text);
        }
        Details::FetchUrl { url, host, private } => {
            label(out, "fetch", url);
            if *private {
                label(
                    out,
                    "host",
                    &format!("{host}, may be a local or private address: a rule names it"),
                );
            }
            label(out, "asks", &p.reason_text);
            let _ = writeln!(
                out,
                "  The whole URL goes to {host}; check that it carries nothing private."
            );
        }
        Details::DeleteFile {
            path,
            kind,
            entries,
            listed,
        } => {
            label(
                out,
                "delete",
                &format!("{kind} {}{}", where_(path), count(*entries, kind)),
            );
            label(out, "asks", &p.reason_text);
            entry_list(out, listed, *entries, unicode);
        }
        Details::WriteFile {
            path,
            exists,
            content,
            diff,
            lines,
            created_dirs,
        } => {
            let what = if *exists { "replace" } else { "new file" };
            label(
                out,
                what,
                &format!("{} ({} lines)", where_(path), group(*lines)),
            );
            if !created_dirs.is_empty() {
                label(out, "creates", &created_dirs.join(", "));
            }
            label(out, "asks", &p.reason_text);
            if let Some(diff) = diff {
                diff_block(out, &path.resolved, &diff.text, style);
            }
            if let Some(content) = content {
                let all: Vec<&str> = content.text.lines().collect();
                let shown = all.iter().take(CONTENT_LINES).copied().collect::<Vec<_>>();
                let shown = shown.join("\n");
                match style
                    .code
                    .and_then(|code| code.file(&path.resolved, &shown))
                {
                    Some(lines) => block(out, &lines.join("\n")),
                    None => block(out, &shown),
                }
                if all.len() > CONTENT_LINES {
                    let more = if unicode { "…" } else { "..." };
                    let view = if style.pager { ", [v] view all" } else { "" };
                    let _ = writeln!(
                        out,
                        "{more} {} more lines{view}",
                        group(all.len() - CONTENT_LINES)
                    );
                }
            }
        }
    }
    if let Some(text) = &p.text {
        let first = text
            .lines()
            .find(|l| !l.trim().is_empty())
            .unwrap_or_default();
        label(out, "model", &format!("\"{}\"", cut(first, 200, unicode)));
    }
}

/// ` (12 entries)` for a directory.
fn count(entries: usize, kind: &str) -> String {
    if kind == "directory" {
        let what = if entries == 1 { "entry" } else { "entries" };
        format!(" ({} {what})", group(entries))
    } else {
        String::new()
    }
}

/// The first entries of a directory that is moved or deleted.
fn entry_list(out: &mut String, listed: &[String], entries: usize, unicode: bool) {
    if listed.is_empty() {
        return;
    }
    block(out, &listed.join("\n"));
    if entries > listed.len() {
        let more = if unicode { "…" } else { "..." };
        let _ = writeln!(out, "{more} {} more", group(entries - listed.len()));
    }
}

/// `src/a.rs`, with `(extra dir)` when it is not in the workspace.
fn where_(path: &PathDetails) -> String {
    match path.area.as_str() {
        "workspace" => path.resolved.clone(),
        "extra_dir" => format!("{} (extra dir)", path.resolved),
        _ => format!("{} (outside)", path.resolved),
    }
}

/// `allow  allow run_command(cargo build)  config.toml:28`
fn decision(decision: &Decision) -> String {
    let action = match decision.action {
        Action::Allow => "allow",
        Action::Ask => "ask  ",
        Action::Deny => "deny ",
    };
    format!("{action}  {}", decision.reason)
}

/// A command part, highlighted as shell when it is one line.
fn command(code: Option<Code>, text: &str) -> String {
    code.and_then(|code| code.command(text))
        .and_then(|lines| match lines.as_slice() {
            [one] => Some(one.clone()),
            _ => None,
        })
        .unwrap_or_else(|| text.to_owned())
}

fn diff_block(out: &mut String, path: &str, text: &str, style: &Style) {
    if let Some(code) = style.code {
        for line in code.diff(path, text) {
            let _ = writeln!(out, "    {line}");
        }
        return;
    }
    if !style.colour {
        block(out, text);
        return;
    }
    for line in text.lines() {
        let _ = writeln!(out, "    {}", paint(diff_colour(line), line, true));
    }
}

fn block(out: &mut String, text: &str) {
    for line in text.lines() {
        let _ = writeln!(out, "    {line}");
    }
}

/// `[y] allow  [a] always  …`
pub(super) fn choices(choices: &[Choice]) -> String {
    choices
        .iter()
        .map(|c| match c {
            Choice::Allow => "[y] allow",
            Choice::AllowAlways => "[a] always",
            Choice::Deny => "[n] deny",
            Choice::DenyMessage => "[e] deny with message",
            Choice::Cancel => "[c] cancel turn",
            Choice::Continue => "[y] continue",
            Choice::Stop => "[n] stop",
            Choice::Reply => "[1-9] answer",
            Choice::Decline => "[s] skip",
        })
        .collect::<Vec<_>>()
        .join("  ")
}

#[cfg(test)]
mod wire_tests {
    use super::cut_text;

    #[test]
    fn long_texts_are_cut_at_a_line() {
        assert_eq!(cut_text("short\n".to_owned(), 100), "short\n");
        let long = "a line of text\n".repeat(100);
        let cut = cut_text(long, 64);
        assert!(cut.len() <= 64, "{}", cut.len());
        assert!(cut.ends_with("a line of text\n… cut\n"), "{cut}");
        // Never inside a character.
        let wide = "ü".repeat(100);
        let cut = cut_text(wide, 21);
        assert!(cut.ends_with("… cut\n") && cut.len() <= 21, "{cut}");
    }
}
