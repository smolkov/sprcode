//! Code blocks of model text, highlighted while the text streams (RFC 0060,
//! `spec/command-chat.md`). Text outside a fence is written as it arrives;
//! a line that may open a fence is held back until it is clear. Inside a
//! fence, each line is held back until its newline and then written
//! highlighted; what is left is written at the end of the message, also
//! when the fence never closes. Fence lines are dim. The text is cleaned
//! before it gets here.

use super::ansi::{DIM, paint};
use super::highlight::Code;

/// An open fence.
#[derive(Debug)]
struct Open {
    /// `` ` `` or `~`, and how many.
    mark: char,
    len: usize,
    language: String,
    /// The code so far, complete lines.
    body: String,
}

/// The state of one message.
#[derive(Debug, Default)]
pub struct Fences {
    code: Option<Code>,
    /// The start of a line held back.
    held: String,
    /// The current line is written as it comes: it opens no fence.
    passing: bool,
    open: Option<Open>,
}

impl Fences {
    /// Without `code`, text passes unchanged.
    pub fn new(code: Option<Code>) -> Fences {
        Fences {
            code,
            ..Fences::default()
        }
    }

    /// A piece of the message; returns what may be written now.
    pub fn push(&mut self, text: &str) -> String {
        if self.code.is_none() {
            return text.to_owned();
        }
        let mut out = String::new();
        for piece in text.split_inclusive('\n') {
            let complete = piece.ends_with('\n');
            if self.passing {
                out.push_str(piece);
                self.passing = !complete;
                continue;
            }
            self.held.push_str(piece);
            if complete {
                let line = std::mem::take(&mut self.held);
                out.push_str(&self.line(&line));
            } else if self.open.is_none() && !may_open(&self.held) {
                out.push_str(&std::mem::take(&mut self.held));
                self.passing = true;
            }
        }
        out
    }

    /// The end of the message: what is held back, and a fresh state.
    pub fn finish(&mut self) -> String {
        let held = std::mem::take(&mut self.held);
        let out = if held.is_empty() {
            String::new()
        } else if self.open.is_some() {
            // The last line of an open fence, without its newline.
            let mut line = self.line(&format!("{held}\n"));
            line.pop();
            line
        } else {
            held
        };
        *self = Fences::new(self.code);
        out
    }

    /// A complete line, with its newline.
    fn line(&mut self, line: &str) -> String {
        let text = line.strip_suffix('\n').unwrap_or(line);
        match &mut self.open {
            None => match opening(text) {
                Some(open) => {
                    self.open = Some(open);
                    format!("{}\n", paint(DIM, text, true))
                }
                None => line.to_owned(),
            },
            Some(open) if closes(text, open.mark, open.len) => {
                self.open = None;
                format!("{}\n", paint(DIM, text, true))
            }
            Some(open) => {
                open.body.push_str(text);
                open.body.push('\n');
                let highlighted = self
                    .code
                    .filter(|_| !open.language.is_empty())
                    .and_then(|code| code.fence_last(&open.language, &open.body));
                match highlighted {
                    Some(h) => format!("{h}\n"),
                    None => line.to_owned(),
                }
            }
        }
    }
}

/// The line without up to three spaces of indentation; `None` with more.
fn unindent(line: &str) -> Option<&str> {
    let rest = line.trim_start_matches(' ');
    (line.len() - rest.len() <= 3).then_some(rest)
}

/// Whether the start of a line may still become a fence line.
fn may_open(start: &str) -> bool {
    match unindent(start) {
        None => false,
        Some("") => true,
        Some(rest) => {
            let mark = rest.chars().next().unwrap_or(' ');
            if mark != '`' && mark != '~' {
                return false;
            }
            let run = rest.chars().take_while(|c| *c == mark).count();
            run >= 3 || run == rest.chars().count()
        }
    }
}

/// The fence a line opens: three or more `` ` `` or `~`, then the info
/// string, whose first word is the language.
fn opening(line: &str) -> Option<Open> {
    let rest = unindent(line)?;
    let mark = rest.chars().next().filter(|c| *c == '`' || *c == '~')?;
    let len = rest.chars().take_while(|c| *c == mark).count();
    if len < 3 {
        return None;
    }
    let info = rest.get(len..).unwrap_or_default().trim();
    if mark == '`' && info.contains('`') {
        return None;
    }
    let language = info
        .split([' ', ',', '{'])
        .next()
        .unwrap_or_default()
        .to_owned();
    Some(Open {
        mark,
        len,
        language,
        body: String::new(),
    })
}

/// Whether a line closes a fence of `len` `mark`s.
fn closes(line: &str, mark: char, len: usize) -> bool {
    let Some(rest) = unindent(line) else {
        return false;
    };
    let run = rest.chars().take_while(|c| *c == mark).count();
    run >= len && rest.get(run..).unwrap_or_default().trim().is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::highlight::{CodeTheme, Colouring};

    fn code() -> Option<Code> {
        Code::new(CodeTheme::Ansi, Colouring::Ansi256)
    }

    fn whole(text: &str) -> String {
        let mut f = Fences::new(code());
        let mut out = f.push(text);
        out.push_str(&f.finish());
        out
    }

    const MESSAGE: &str =
        "Here:\n\n```rust\nfn main() {\n    let s = \"grüße\"; // ok\n}\n```\nDone ~~ `x`.\n";

    #[test]
    fn code_blocks_are_highlighted_and_fences_dim() {
        let out = whole(MESSAGE);
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines[0], "Here:");
        assert_eq!(lines[2], "\x1b[2m```rust\x1b[0m");
        assert!(lines[3].starts_with("\x1b[35mfn\x1b[0m"), "{:?}", lines[3]);
        assert!(
            lines[4].contains("\x1b[32m\"grüße\"\x1b[0m"),
            "{:?}",
            lines[4]
        );
        assert_eq!(lines[6], "\x1b[2m```\x1b[0m");
        assert_eq!(lines[7], "Done ~~ `x`.");
    }

    #[test]
    fn pieces_give_the_same_output_as_the_whole() {
        let whole = whole(MESSAGE);
        let chars: Vec<char> = MESSAGE.chars().collect();
        for size in [1, 2, 3, 5, 7, 11] {
            let mut f = Fences::new(code());
            let mut out = String::new();
            for piece in chars.chunks(size) {
                out.push_str(&f.push(&piece.iter().collect::<String>()));
            }
            out.push_str(&f.finish());
            assert_eq!(out, whole, "pieces of {size}");
        }
    }

    #[test]
    fn text_outside_fences_is_not_held_back() {
        let mut f = Fences::new(code());
        assert_eq!(f.push("Hello, wor"), "Hello, wor");
        assert_eq!(f.push("ld\n``"), "ld\n");
        // A line of two backticks may still open a fence; inline code not.
        assert_eq!(f.push("x"), "``x");
        assert_eq!(f.push(" and `y`\n"), " and `y`\n");
        // Inside a fence a line waits for its newline.
        assert_eq!(f.push("```py\n"), "\x1b[2m```py\x1b[0m\n");
        assert_eq!(f.push("x = 1"), "");
        assert!(f.push("\n").contains("x"));
    }

    #[test]
    fn an_unclosed_fence_is_flushed_at_the_end() {
        let mut f = Fences::new(code());
        let mut out = f.push("```rust\nlet a = 1;\nlet b");
        assert!(!out.contains("let b"));
        out.push_str(&f.finish());
        assert!(out.ends_with("\x1b[36mlet\x1b[0m b"), "{out:?}");
        // The next message starts fresh: no fence open.
        assert_eq!(f.push("plain\n"), "plain\n");
    }

    #[test]
    fn off_and_unknown_languages_pass_unchanged() {
        let mut off = Fences::new(None);
        assert_eq!(off.push(MESSAGE), MESSAGE);
        let text = "```nolang\nx y\n```\n";
        assert_eq!(
            whole(text),
            "\x1b[2m```nolang\x1b[0m\nx y\n\x1b[2m```\x1b[0m\n"
        );
        // Indented four spaces: not a fence.
        assert_eq!(whole("    ```rust\n"), "    ```rust\n");
        // A longer fence is closed only by as many marks.
        let out = whole("````\n```\n````\n");
        assert_eq!(out, "\x1b[2m````\x1b[0m\n```\n\x1b[2m````\x1b[0m\n");
    }
}
