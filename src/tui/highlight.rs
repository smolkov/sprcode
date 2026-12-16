//! Syntax highlighting in the TUI: the shared highlighter
//! ([`crate::highlight`]) with its styles mapped to `ratatui` styles. Until
//! the grammars are loaded, code is shown in its plain style.

use ratatui::style::{Color, Modifier, Style};
use syntect::highlighting::{self as sh, FontStyle};
use syntect::parsing::SyntaxReference;

use crate::highlight::{self as core, Colouring, Ink, nearest_256};
pub use crate::highlight::{CodeTheme, by_path, by_token, load, shell};

use super::wrap::Piece;

/// What highlighting needs from the look: part of [`super::style::Styles`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Syntax {
    pub theme: CodeTheme,
    pub colouring: Colouring,
}

impl Syntax {
    pub const OFF: Syntax = Syntax {
        theme: CodeTheme::Off,
        colouring: Colouring::None,
    };
}

/// A colour of a theme as the terminal shows it.
fn colour(c: sh::Color, colouring: Colouring) -> Option<Color> {
    match core::ink(c) {
        Ink::Terminal(n) => Some(match n {
            0 => Color::Black,
            1 => Color::Red,
            2 => Color::Green,
            3 => Color::Yellow,
            4 => Color::Blue,
            5 => Color::Magenta,
            6 => Color::Cyan,
            7 => Color::Gray,
            8 => Color::DarkGray,
            n => Color::Indexed(n),
        }),
        Ink::Default => None,
        Ink::Rgb(r, g, b) if colouring == Colouring::TrueColour => Some(Color::Rgb(r, g, b)),
        Ink::Rgb(r, g, b) => Some(Color::Indexed(nearest_256(r, g, b))),
    }
}

fn style_of(s: sh::Style, base: Style, colouring: Colouring) -> Style {
    let mut style = base;
    if let Some(fg) = colour(s.foreground, colouring) {
        style = style.fg(fg);
    } else {
        style.fg = None;
    }
    if s.font_style.contains(FontStyle::BOLD) {
        style = style.add_modifier(Modifier::BOLD);
    }
    if s.font_style.contains(FontStyle::ITALIC) {
        style = style.add_modifier(Modifier::ITALIC);
    }
    style
}

/// Highlights `text` in the grammar `language` (a key of the caller:
/// a fence token or a path), one list of pieces per line. Pieces over
/// `base` take the theme's colours. `None` when it is not highlighted: off,
/// not loaded yet, no grammar, or too long. A last line without its newline
/// is in `base`, until it is complete.
pub fn highlight(
    syntax: Syntax,
    language: &str,
    grammar: Option<&'static SyntaxReference>,
    text: &str,
    base: Style,
) -> Option<Vec<Vec<Piece>>> {
    let done = core::highlight(syntax.theme, language, grammar, text)?;
    let mut lines: Vec<Vec<Piece>> = done
        .lines
        .iter()
        .map(|line| {
            line.iter()
                .map(|(text, style)| (text.clone(), style_of(*style, base, syntax.colouring)))
                .collect()
        })
        .collect();
    if !done.open.is_empty() {
        lines.push(vec![(done.open, base)]);
    }
    Some(lines)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::highlight::{MAX_LINE, MAX_LINES, OWN_PALETTES, count, palette_theme, rgb};

    fn on() -> Syntax {
        load();
        Syntax {
            theme: CodeTheme::Ansi,
            colouring: Colouring::Ansi256,
        }
    }

    fn rust(text: &str) -> Vec<Vec<Piece>> {
        highlight(on(), "rust", by_token("rust"), text, Style::new()).unwrap()
    }

    fn style_of_word(lines: &[Vec<Piece>], word: &str) -> Style {
        lines
            .iter()
            .flatten()
            .find(|(text, _)| text.contains(word))
            .map(|(_, s)| *s)
            .unwrap_or_else(|| panic!("no {word} in {lines:?}"))
    }

    /// The colour of each of `words` in `code`, highlighted with `theme`.
    fn colours(theme: CodeTheme, code: &str, words: &[&str]) -> Vec<Option<Color>> {
        load();
        let syntax = Syntax {
            theme,
            colouring: Colouring::TrueColour,
        };
        let lines = highlight(syntax, "rust", by_token("rust"), code, Style::new()).unwrap();
        words
            .iter()
            .map(|word| {
                lines
                    .iter()
                    .flatten()
                    .find(|(text, _)| text.trim() == *word)
                    .and_then(|(_, style)| style.fg)
            })
            .collect()
    }

    const DEFINED: &str = "struct P { x: i32 }\nfn main() { let s = 1; }\n";

    fn rgb_of(hex: u32) -> Option<Color> {
        Some(Color::Rgb(
            ((hex >> 16) & 0xff) as u8,
            ((hex >> 8) & 0xff) as u8,
            (hex & 0xff) as u8,
        ))
    }

    #[test]
    fn own_palettes_give_their_text_keyword_string_and_comment_colours() {
        for (name, palette) in &OWN_PALETTES {
            let theme = palette_theme(name, palette);
            assert_eq!(theme.settings.foreground, Some(rgb(palette.text)), "{name}");
            let c = colours(
                CodeTheme::Named(name),
                "fn a() { let s = \"hi\"; } // note\n",
                &["let", "hi", "note"],
            );
            assert_eq!(c[0], rgb_of(palette.keyword), "{name}: keyword");
            assert_eq!(c[1], rgb_of(palette.string), "{name}: string");
            assert_eq!(c[2], rgb_of(palette.comment), "{name}: comment");
        }
    }

    #[test]
    fn own_themes_colour_keywords_alike_and_type_names_as_types() {
        for (name, _) in &OWN_PALETTES {
            let name = *name;
            let c = colours(
                CodeTheme::Named(name),
                DEFINED,
                &["struct", "fn", "let", "P", "main"],
            );
            assert_eq!(c[0], c[1], "{name}: struct and fn");
            assert_eq!(c[2], c[1], "{name}: let and fn");
            let palette = &OWN_PALETTES.iter().find(|(n, _)| *n == name).unwrap().1;
            let rgb = |hex: u32| {
                Some(Color::Rgb(
                    ((hex >> 16) & 0xff) as u8,
                    ((hex >> 8) & 0xff) as u8,
                    (hex & 0xff) as u8,
                ))
            };
            assert_eq!(c[1], rgb(palette.keyword), "{name}: keyword");
            assert_eq!(c[3], rgb(palette.kind), "{name}: the type name P");
            assert_eq!(c[4], rgb(palette.function), "{name}: the function name");
        }
    }

    #[test]
    fn ansi_colours_definitions_as_keywords_and_type_names_as_types() {
        let c = colours(CodeTheme::Ansi, DEFINED, &["struct", "fn", "P", "i32"]);
        assert_eq!(c[0], Some(Color::Magenta), "struct");
        assert_eq!(c[1], Some(Color::Magenta), "fn");
        assert_eq!(c[2], Some(Color::Cyan), "P");
        assert_eq!(c[3], Some(Color::Cyan), "i32");
    }

    #[test]
    fn rust_keywords_strings_and_comments() {
        let lines = rust("fn main() {\n    let s = \"hi\"; // note\n}\n");
        assert_eq!(lines.len(), 3);
        assert_eq!(style_of_word(&lines, "fn").fg, Some(Color::Magenta));
        assert_eq!(style_of_word(&lines, "hi").fg, Some(Color::Green));
        let comment = style_of_word(&lines, "note");
        assert_eq!(comment.fg, Some(Color::DarkGray));
        assert!(comment.add_modifier.contains(Modifier::ITALIC));
        // The text is all there, in order.
        let joined: Vec<String> = lines
            .iter()
            .map(|l| l.iter().map(|(t, _)| t.as_str()).collect())
            .collect();
        assert_eq!(joined, ["fn main() {", "    let s = \"hi\"; // note", "}"]);
    }

    #[test]
    fn a_string_over_lines_keeps_its_colour() {
        let lines = rust("let s = \"one\ntwo\";\n");
        assert_eq!(style_of_word(&lines, "two").fg, Some(Color::Green));
    }

    #[test]
    fn plain_when_off_unknown_or_too_long() {
        assert!(
            highlight(
                Syntax::OFF,
                "rust",
                by_token("rust"),
                "fn a() {}\n",
                Style::new()
            )
            .is_none()
        );
        assert!(by_token("no-such-language").is_none());
        assert!(highlight(on(), "x", None, "fn a() {}\n", Style::new()).is_none());
        let long = format!("let a = \"{}\";\n", "x".repeat(MAX_LINE));
        assert!(highlight(on(), "rust", by_token("rust"), &long, Style::new()).is_none());
        let many = "a\n".repeat(MAX_LINES + 1);
        assert!(highlight(on(), "rust", by_token("rust"), &many, Style::new()).is_none());
    }

    #[test]
    fn the_open_line_stays_plain_until_it_is_complete() {
        let base = Style::new().fg(Color::Yellow);
        let lines = highlight(on(), "rust", by_token("rust"), "fn a() {}\nlet", base).unwrap();
        assert_eq!(lines.last().unwrap(), &vec![("let".to_owned(), base)]);
    }

    #[test]
    fn languages_by_token_and_path() {
        on();
        for token in [
            "rust", "rs", "py", "python", "sh", "bash", "js", "json", "yaml", "go", "c",
        ] {
            assert!(by_token(token).is_some(), "{token}");
        }
        assert_eq!(
            by_token("rust {.ignore}").map(|s| s.name.as_str()),
            Some("Rust")
        );
        assert_eq!(
            by_path("src/main.rs", None).map(|s| s.name.as_str()),
            Some("Rust")
        );
        assert_eq!(
            by_path("Makefile", None).map(|s| s.name.as_str()),
            Some("Makefile")
        );
        assert!(by_path("script", Some("#!/bin/bash")).is_some());
        assert!(by_path("notes", Some("hello")).is_none());
        assert!(shell().is_some());
    }

    #[test]
    fn a_growing_text_goes_on_from_where_it_stopped() {
        let syntax = on();
        let text: String = (0..50)
            .map(|i| format!("let x{i} = {i}; // grow\n"))
            .collect();
        let whole = highlight(syntax, "grow", by_token("rust"), &text, Style::new()).unwrap();
        // The same text again: from the cache.
        let before = count();
        let again = highlight(syntax, "grow", by_token("rust"), &text, Style::new()).unwrap();
        assert_eq!(again, whole);
        assert_eq!(count(), before);
        // Line by line, as a block streams: each line once.
        let mut grown = String::new();
        let first = count();
        let mut last = Vec::new();
        for line in text.split_inclusive('\n') {
            grown.push_str(line);
            last = highlight(syntax, "grown", by_token("rust"), &grown, Style::new()).unwrap();
        }
        assert_eq!(last, whole);
        // Other tests may highlight at the same time; at most a little more.
        assert!(count() - first < 50 + 20, "{}", count() - first);
    }

    #[test]
    fn named_themes_and_true_colour() {
        load();
        let syntax = Syntax {
            theme: CodeTheme::Named("base16-ocean.dark"),
            colouring: Colouring::TrueColour,
        };
        let lines = highlight(
            syntax,
            "rust",
            by_token("rust"),
            "fn a() {}\n",
            Style::new(),
        )
        .unwrap();
        assert!(matches!(
            style_of_word(&lines, "fn").fg,
            Some(Color::Rgb(..))
        ));
        let indexed = Syntax {
            colouring: Colouring::Ansi256,
            ..syntax
        };
        let lines = highlight(
            indexed,
            "rust",
            by_token("rust"),
            "fn a() {}\n",
            Style::new(),
        )
        .unwrap();
        assert!(matches!(
            style_of_word(&lines, "fn").fg,
            Some(Color::Indexed(_))
        ));
        // The syntax themes of the bundled themes.
        for (name, _) in &OWN_PALETTES {
            let name = *name;
            let own = Syntax {
                theme: CodeTheme::Named(name),
                ..syntax
            };
            let lines =
                highlight(own, "rust", by_token("rust"), "fn a() {}\n", Style::new()).unwrap();
            assert!(
                matches!(style_of_word(&lines, "fn").fg, Some(Color::Rgb(..))),
                "{name}"
            );
        }
        let one_dark = Syntax {
            theme: CodeTheme::Named("atom-one-dark"),
            ..syntax
        };
        let lines = highlight(
            one_dark,
            "rust",
            by_token("rust"),
            "fn a() {}\n",
            Style::new(),
        )
        .unwrap();
        assert_eq!(
            style_of_word(&lines, "fn").fg,
            Some(Color::Rgb(0xc6, 0x78, 0xdd))
        );
        let unknown = Syntax {
            theme: CodeTheme::Named("no such theme"),
            ..syntax
        };
        assert!(
            highlight(
                unknown,
                "rust",
                by_token("rust"),
                "fn a() {}\n",
                Style::new()
            )
            .is_none()
        );
    }
}
