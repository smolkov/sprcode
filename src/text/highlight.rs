//! Syntax highlighting for the text clients (RFC 0060): the shared
//! highlighter ([`crate::highlight`]) with its styles written as SGR escape
//! sequences. Each styled piece ends with a reset, so no line leaves a
//! colour open. The text is cleaned of escape sequences and controls before
//! it gets here (`spec/command.md`, RFC 0035).

use std::fmt::Write as _;

use syntect::highlighting::{self as sh, FontStyle};
use syntect::parsing::SyntaxReference;

use crate::highlight::{self as core, CodeTheme, Colouring, Ink, Span, nearest_256};

use super::ansi::{DIM, GREEN, RED, RESET, paint};

/// How the text clients colour code; `None` of it is off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Code {
    theme: CodeTheme,
    colouring: Colouring,
}

impl Code {
    /// The `ansi` theme, when `tui.syntax_highlight` is on and the output
    /// takes colour; `colorterm` is `COLORTERM`. Loads the grammars.
    pub fn detect(syntax_highlight: bool, colour: bool, colorterm: Option<&str>) -> Option<Code> {
        Code::new(
            CodeTheme::Ansi,
            Colouring::detect(colour && syntax_highlight, colorterm),
        )
    }

    /// A theme and the colours shown; `None` without colour or theme.
    pub fn new(theme: CodeTheme, colouring: Colouring) -> Option<Code> {
        if theme == CodeTheme::Off || colouring == Colouring::None {
            return None;
        }
        core::load();
        Some(Code { theme, colouring })
    }

    /// The complete lines of `text` (the last one needs no newline),
    /// highlighted; `None` when they are not.
    fn lines(
        &self,
        key: &str,
        grammar: Option<&'static SyntaxReference>,
        text: &str,
    ) -> Option<Vec<String>> {
        let mut complete = text.to_owned();
        if !complete.ends_with('\n') {
            complete.push('\n');
        }
        let done = core::highlight(self.theme, key, grammar, &complete)?;
        Some(
            done.lines
                .iter()
                .map(|spans| line(spans, self.colouring))
                .collect(),
        )
    }

    /// Code of a fence's language (`rust`, `ts`).
    pub fn fence(&self, language: &str, text: &str) -> Option<Vec<String>> {
        self.lines(&format!("fence:{language}"), core::by_token(language), text)
    }

    /// The last line of a fence's code that grows line by line: `text`
    /// ends with a newline. The lines before come from the cache.
    pub fn fence_last(&self, language: &str, text: &str) -> Option<String> {
        let key = format!("fence:{language}");
        let done = core::highlight(self.theme, &key, core::by_token(language), text)?;
        done.lines.last().map(|spans| line(spans, self.colouring))
    }

    /// A file's text, by its name, else its first line.
    pub fn file(&self, path: &str, text: &str) -> Option<Vec<String>> {
        let grammar = core::by_path(path, text.lines().next());
        self.lines(&format!("file:{path}"), grammar, text)
    }

    /// A command, as shell.
    pub fn command(&self, text: &str) -> Option<Vec<String>> {
        self.lines("shell", core::shell(), text)
    }

    /// A unified diff, line by line: `@@` cyan, the `+` and `-` markers green
    /// and red and the code after them highlighted, the old and the new side
    /// of each hunk apart. The `---` and `+++` header and a file of no known
    /// language keep whole-line colours.
    pub fn diff(&self, path: &str, text: &str) -> Vec<String> {
        let grammar = core::by_path(path, None);
        let lines: Vec<&str> = text.lines().collect();
        let mut out = Vec::with_capacity(lines.len());
        let mut at = 0;
        while at < lines.len() {
            let start = at;
            at += 1;
            while lines.get(at).is_some_and(|l| !l.starts_with("@@")) {
                at += 1;
            }
            let hunk = lines.get(start..at).unwrap_or_default();
            self.hunk(&mut out, hunk, path, grammar);
        }
        out
    }

    fn hunk(
        &self,
        out: &mut Vec<String>,
        hunk: &[&str],
        path: &str,
        grammar: Option<&'static SyntaxReference>,
    ) {
        // Lines before the first `@@`: the header.
        let in_hunk = hunk.first().is_some_and(|l| l.starts_with("@@"));
        let side = |keep: char| -> String {
            hunk.iter()
                .skip(1)
                .filter(|l| l.starts_with(keep) || l.starts_with(' ') || l.is_empty())
                .map(|l| format!("{}\n", l.get(1..).unwrap_or_default()))
                .collect()
        };
        let key = format!("file:{path}");
        let (old, new) = match grammar {
            Some(_) if in_hunk => (
                self.lines(&key, grammar, &side('-')),
                self.lines(&key, grammar, &side('+')),
            ),
            _ => (None, None),
        };
        let (mut old_at, mut new_at) = (0, 0);
        for (i, line) in hunk.iter().enumerate() {
            if !in_hunk || i == 0 {
                out.push(paint(whole(line), line, true));
                continue;
            }
            let (marker, code) = match line.chars().next() {
                Some('+') => {
                    new_at += 1;
                    (GREEN, new.as_ref().and_then(|n| n.get(new_at - 1)))
                }
                Some('-') => {
                    old_at += 1;
                    (RED, old.as_ref().and_then(|o| o.get(old_at - 1)))
                }
                Some(' ') | None => {
                    old_at += 1;
                    new_at += 1;
                    ("", new.as_ref().and_then(|n| n.get(new_at - 1)))
                }
                // `\ No newline at end of file`.
                Some(_) => {
                    out.push(paint(DIM, line, true));
                    continue;
                }
            };
            match code {
                Some(code) => {
                    let sign = line.get(..1).unwrap_or(" ");
                    out.push(format!("{}{code}", paint(marker, sign, true)));
                }
                None => out.push(paint(whole(line), line, true)),
            }
        }
    }
}

/// The colour of a whole diff line: `@@` cyan, added green, removed red.
fn whole(line: &str) -> &'static str {
    super::ansi::diff_colour(line)
}

/// A highlighted line as text with SGR sequences; neighbours of the same
/// style share one.
fn line(spans: &[Span], colouring: Colouring) -> String {
    let mut runs: Vec<(String, String)> = Vec::new();
    for (text, style) in spans {
        let sgr = sgr(*style, colouring);
        match runs.last_mut() {
            Some((last, run)) if *last == sgr => run.push_str(text),
            _ => runs.push((sgr, text.clone())),
        }
    }
    let mut out = String::new();
    for (sgr, text) in runs {
        if sgr.is_empty() {
            out.push_str(&text);
        } else {
            let _ = write!(out, "\x1b[{sgr}m{text}{RESET}");
        }
    }
    out
}

/// The parameters of the SGR sequence of a style: `35`, `1;38;5;110`;
/// empty for the terminal's own plain text.
fn sgr(style: sh::Style, colouring: Colouring) -> String {
    let mut parts: Vec<String> = Vec::new();
    if style.font_style.contains(FontStyle::BOLD) {
        parts.push("1".to_owned());
    }
    if style.font_style.contains(FontStyle::ITALIC) {
        parts.push("3".to_owned());
    }
    match core::ink(style.foreground) {
        Ink::Default => {}
        Ink::Terminal(n @ 0..=7) => parts.push(format!("{}", 30 + n)),
        Ink::Terminal(n @ 8..=15) => parts.push(format!("{}", 90 + n - 8)),
        Ink::Terminal(n) => parts.push(format!("38;5;{n}")),
        Ink::Rgb(r, g, b) if colouring == Colouring::TrueColour => {
            parts.push(format!("38;2;{r};{g};{b}"));
        }
        Ink::Rgb(r, g, b) => parts.push(format!("38;5;{}", nearest_256(r, g, b))),
    }
    parts.join(";")
}

#[cfg(test)]
mod tests {
    use super::*;

    const RUST: &str = "fn main() {\n    let s = \"hi\"; // note\n}\n";

    fn ansi() -> Code {
        Code::new(CodeTheme::Ansi, Colouring::Ansi256).unwrap()
    }

    #[test]
    fn the_16_colours_of_the_ansi_theme() {
        let lines = ansi().fence("rust", RUST).unwrap();
        assert_eq!(
            lines,
            [
                "\x1b[35mfn\x1b[0m \x1b[34mmain\x1b[0m() {",
                "    \x1b[36mlet\x1b[0m s = \x1b[32m\"hi\"\x1b[0m; \x1b[3;90m// note\x1b[0m",
                "}",
            ]
        );
    }

    #[test]
    fn rgb_themes_in_256_and_true_colour() {
        let theme = CodeTheme::Named("atom-one-dark");
        let true_colour = Code::new(theme, Colouring::TrueColour).unwrap();
        let first = &true_colour.fence("rust", "fn a() {}\n").unwrap()[0];
        assert!(
            first.starts_with("\x1b[38;2;198;120;221mfn\x1b[0m"),
            "{first:?}"
        );
        let indexed = Code::new(theme, Colouring::Ansi256).unwrap();
        let first = &indexed.fence("rust", "fn a() {}\n").unwrap()[0];
        let index = nearest_256(198, 120, 221);
        assert!(
            first.starts_with(&format!("\x1b[38;5;{index}mfn\x1b[0m")),
            "{first:?}"
        );
    }

    #[test]
    fn every_line_closes_what_it_opens() {
        for code in [
            ansi(),
            Code::new(CodeTheme::Named("nord"), Colouring::TrueColour).unwrap(),
        ] {
            for line in code.fence("rust", RUST).unwrap() {
                if let Some(at) = line.rfind("\x1b[") {
                    assert_eq!(&line[at..at + RESET.len()], RESET, "{line:?}");
                }
            }
        }
    }

    #[test]
    fn off_without_colour_or_setting() {
        assert!(Code::new(CodeTheme::Ansi, Colouring::None).is_none());
        assert!(Code::detect(false, true, None).is_none());
        assert!(Code::detect(true, false, None).is_none());
        assert_eq!(
            Code::detect(true, true, Some("truecolor")),
            Code::new(CodeTheme::Ansi, Colouring::TrueColour)
        );
        assert!(ansi().fence("no-such-language", "x\n").is_none());
    }

    #[test]
    fn cleaned_input_stays_clean() {
        // What the cleaning leaves of a sequence: visible text, no ESC.
        let cleaned = "let a = \"\\x1b[31m\"; ␛[2J\n";
        for line in ansi().fence("rust", cleaned).unwrap() {
            let without_sgr = strip(&line);
            assert!(!without_sgr.contains('\x1b'), "{line:?}");
            assert_eq!(without_sgr, cleaned.trim_end());
        }
    }

    /// The text of a line without the SGR sequences this module writes.
    fn strip(line: &str) -> String {
        let mut out = String::new();
        let mut rest = line;
        while let Some(at) = rest.find("\x1b[") {
            out.push_str(&rest[..at]);
            let after = &rest[at..];
            let end = after.find('m').unwrap();
            rest = &after[end + 1..];
        }
        out.push_str(rest);
        out
    }

    #[test]
    fn diffs_keep_markers_and_highlight_each_side() {
        let diff = "--- a/x.rs\n+++ b/x.rs\n@@ -1,2 +1,2 @@\n-/* open\n+let a = 1;\n fn b() {}\n";
        let lines = ansi().diff("x.rs", diff);
        assert_eq!(lines[0], "\x1b[31m--- a/x.rs\x1b[0m");
        assert_eq!(lines[1], "\x1b[32m+++ b/x.rs\x1b[0m");
        assert_eq!(lines[2], "\x1b[36m@@ -1,2 +1,2 @@\x1b[0m");
        assert!(
            lines[3].starts_with("\x1b[31m-\x1b[0m\x1b[3;90m"),
            "{:?}",
            lines[3]
        );
        // The comment opened on the `-` line does not reach the `+` line.
        assert!(
            lines[4].starts_with("\x1b[32m+\x1b[0m\x1b[36mlet\x1b[0m"),
            "{:?}",
            lines[4]
        );
        assert!(lines[5].starts_with(" \x1b[35mfn\x1b[0m"), "{:?}", lines[5]);
        let text: Vec<String> = lines.iter().map(|l| strip(l)).collect();
        assert_eq!(text, diff.lines().collect::<Vec<_>>());
    }

    #[test]
    fn diffs_of_unknown_files_keep_whole_line_colours() {
        let diff = "@@ -1 +1 @@\n-old\n+new\n same\n";
        assert_eq!(
            ansi().diff("notes", diff),
            [
                "\x1b[36m@@ -1 +1 @@\x1b[0m",
                "\x1b[31m-old\x1b[0m",
                "\x1b[32m+new\x1b[0m",
                " same",
            ]
        );
    }

    #[test]
    fn commands_as_shell() {
        let lines = ansi().command("echo \"hi\" | wc -l").unwrap();
        assert_eq!(lines.len(), 1);
        assert!(lines[0].contains("\x1b[32m\"hi\"\x1b[0m"), "{:?}", lines[0]);
        assert_eq!(strip(&lines[0]), "echo \"hi\" | wc -l");
    }
}
