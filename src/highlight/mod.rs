//! Syntax highlighting of code (see `spec/tui-settings.md`, "Syntax
//! highlighting"), shared by the TUI and the text clients: the grammars and
//! themes of `syntect`, loaded once; the grammar of a fence or a file; and
//! highlighted lines with the theme's styles, cached, and going on from where
//! they stopped when a text grows (a code block while it streams). The
//! clients map the styles to their own output.

mod themes;

use std::collections::{HashMap, VecDeque};
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex, OnceLock};

use syntect::highlighting::{self as sh, HighlightIterator, HighlightState, Theme, ThemeSet};
use syntect::parsing::{ParseState, ScopeStack, SyntaxReference, SyntaxSet};

#[cfg(test)]
pub(crate) use themes::{OWN_PALETTES, palette_theme, rgb};

/// More lines than this are not highlighted.
pub const MAX_LINES: usize = 5000;
/// A line longer than this ends the highlighting of its text: grammars get
/// slow on such lines.
pub const MAX_LINE: usize = 2000;
/// Highlighted texts kept.
const CACHE: usize = 512;
/// Texts that may grow, for a prefix match.
const GROWING: usize = 8;

/// Which colours code gets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CodeTheme {
    /// `tui.syntax_highlight = false`, `NO_COLOR`.
    Off,
    /// `sprcode`'s own theme on the terminal's 16 colours.
    Ansi,
    /// A theme of `syntect`, by name.
    Named(&'static str),
}

/// What colours the terminal shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Colouring {
    /// `NO_COLOR`, or standard output is not a terminal: attributes only.
    None,
    /// `#rrggbb` is shown as the nearest of the 256 colours.
    Ansi256,
    /// `COLORTERM` is `truecolor` or `24bit`.
    TrueColour,
}

impl Colouring {
    pub fn detect(colour: bool, colorterm: Option<&str>) -> Colouring {
        match colorterm {
            _ if !colour => Colouring::None,
            Some("truecolor" | "24bit") => Colouring::TrueColour,
            _ => Colouring::Ansi256,
        }
    }
}

/// The nearest colour of the 6×6×6 cube (16–231) and the grey ramp
/// (232–255), by distance in RGB.
pub fn nearest_256(r: u8, g: u8, b: u8) -> u8 {
    const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    let distance = |(r2, g2, b2): (u8, u8, u8)| {
        let d = |a: u8, b: u8| (i32::from(a) - i32::from(b)).pow(2);
        d(r, r2) + d(g, g2) + d(b, b2)
    };
    let level = |c: u8| {
        LEVELS
            .iter()
            .enumerate()
            .min_by_key(|(_, l)| (i32::from(**l) - i32::from(c)).abs())
            .map_or(0, |(i, _)| i)
    };
    let (ri, gi, bi) = (level(r), level(g), level(b));
    let at = |i: usize| LEVELS.get(i).copied().unwrap_or(0);
    let cube = (at(ri), at(gi), at(bi));
    let cube_index = 16 + 36 * ri + 6 * gi + bi;
    let grey_step = ((u32::from(r) + u32::from(g) + u32::from(b)) / 3).saturating_sub(3) / 10;
    let grey_step = grey_step.min(23);
    let grey_level = u8::try_from(8 + 10 * grey_step).unwrap_or(238);
    let grey = (grey_level, grey_level, grey_level);
    let index = if distance(grey) < distance(cube) {
        232 + usize::try_from(grey_step).unwrap_or(0)
    } else {
        cube_index
    };
    u8::try_from(index).unwrap_or(231)
}

/// A colour of a syntax theme, as a client shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Ink {
    /// The terminal's own foreground.
    Default,
    /// One of the terminal's colours by index: 0–7, 8 the bright black.
    Terminal(u8),
    /// A colour of its own; shown as the nearest of the 256 colours without
    /// true colour.
    Rgb(u8, u8, u8),
}

/// The [`Ink`] of a theme's colour: the alpha 0 marks a terminal colour by
/// its index in `r`, 1 the terminal's foreground (the `ansi` theme).
pub fn ink(c: sh::Color) -> Ink {
    match c.a {
        0 => Ink::Terminal(c.r),
        1 => Ink::Default,
        _ => Ink::Rgb(c.r, c.g, c.b),
    }
}

/// A piece of a highlighted line, without its newline.
pub type Span = (String, sh::Style);

/// A highlighted text: its complete lines, and the last line without its
/// newline, if any, unstyled until it is complete.
#[derive(Debug, Clone)]
pub struct Highlighted {
    pub lines: Arc<Vec<Vec<Span>>>,
    pub open: String,
}

static SYNTAXES: OnceLock<SyntaxSet> = OnceLock::new();
static THEMES: OnceLock<ThemeSet> = OnceLock::new();
static ANSI: OnceLock<Theme> = OnceLock::new();
static OWN: OnceLock<Vec<(&'static str, Theme)>> = OnceLock::new();

/// Loads the grammars and themes; it takes a moment, so the clients call it
/// in the background. Later calls return at once.
pub fn load() {
    SYNTAXES.get_or_init(two_face::syntax::extra_newlines);
    THEMES.get_or_init(ThemeSet::load_defaults);
    ANSI.get_or_init(themes::ansi_theme);
    OWN.get_or_init(themes::own_themes);
}

/// The theme of a [`CodeTheme`], once loaded.
fn theme(code: CodeTheme) -> Option<&'static Theme> {
    match code {
        CodeTheme::Off => None,
        CodeTheme::Ansi => ANSI.get(),
        CodeTheme::Named(name) => OWN
            .get()?
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, t)| t)
            .or_else(|| THEMES.get()?.themes.get(name)),
    }
}

/// The grammar of a fence's info string: `rust`, `rs`, `py`, `sh`.
pub fn by_token(token: &str) -> Option<&'static SyntaxReference> {
    let syntaxes = SYNTAXES.get()?;
    let token = token
        .split([' ', ',', '{'])
        .next()
        .unwrap_or_default()
        .trim();
    if token.is_empty() {
        return None;
    }
    let lower = token.to_lowercase();
    let alias = match lower.as_str() {
        "shell" | "bash" | "zsh" | "console" | "shellsession" => "sh",
        "golang" => "go",
        "js" | "javascript" | "jsx" | "node" => "js",
        "ts" | "typescript" => "ts",
        "tsx" => "tsx",
        "c++" | "cpp" => "cpp",
        "py" | "python3" => "py",
        "yml" => "yaml",
        "jsonc" | "json5" => "json",
        other => other,
    };
    syntaxes
        .find_syntax_by_token(alias)
        .or_else(|| syntaxes.find_syntax_by_extension(alias))
}

/// The grammar of a file, by its name, else by its first line
/// (`#!/bin/sh`).
pub fn by_path(path: &str, first_line: Option<&str>) -> Option<&'static SyntaxReference> {
    let syntaxes = SYNTAXES.get()?;
    let name = path.rsplit('/').next().unwrap_or(path);
    let by_name = match name {
        "Makefile" | "makefile" | "GNUmakefile" => syntaxes.find_syntax_by_extension("make"),
        "Dockerfile" => syntaxes.find_syntax_by_name("Dockerfile"),
        _ => None,
    };
    let extension = name.rsplit_once('.').map(|(_, e)| e);
    by_name
        .or_else(|| extension.and_then(|e| syntaxes.find_syntax_by_extension(e)))
        .or_else(|| extension.and_then(by_token))
        .or_else(|| first_line.and_then(|l| syntaxes.find_syntax_by_first_line(l)))
}

/// The shell, for commands.
pub fn shell() -> Option<&'static SyntaxReference> {
    SYNTAXES.get()?.find_syntax_by_extension("sh")
}

/// A text highlighted so far: its lines, and the states after its last
/// complete line, to go on from.
struct Done {
    language: String,
    theme: CodeTheme,
    /// The complete lines highlighted, with their newlines.
    text: String,
    lines: Arc<Vec<Vec<Span>>>,
    parse: ParseState,
    highlight: HighlightState,
}

#[derive(Default)]
struct Cache {
    done: HashMap<u64, (Arc<Done>, u64)>,
    /// The keys of the last texts that may grow, newest last.
    growing: VecDeque<u64>,
    clock: u64,
}

thread_local! {
    /// Lines highlighted on this thread since its start, for tests of the
    /// cache: tests run on threads of their own.
    static COUNT: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

static CACHE_STATE: OnceLock<Mutex<Cache>> = OnceLock::new();

fn cache() -> std::sync::MutexGuard<'static, Cache> {
    CACHE_STATE
        .get_or_init(|| Mutex::new(Cache::default()))
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn key(language: &str, theme: CodeTheme, text: &str) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    language.hash(&mut hasher);
    theme.hash(&mut hasher);
    text.hash(&mut hasher);
    hasher.finish()
}

/// Lines highlighted so far, for tests of the cache.
#[cfg(test)]
pub fn count() -> u64 {
    COUNT.with(std::cell::Cell::get)
}

/// Highlights `text` in the grammar `language` (a key of the caller: a
/// fence token or a path) with `code`'s theme. `None` when it is not
/// highlighted: off, not loaded yet, no grammar, or too long.
pub fn highlight(
    code: CodeTheme,
    language: &str,
    grammar: Option<&'static SyntaxReference>,
    text: &str,
) -> Option<Highlighted> {
    let theme = theme(code)?;
    let grammar = grammar?;
    let syntaxes = SYNTAXES.get()?;
    if text.lines().count() > MAX_LINES {
        return None;
    }
    let complete = match text.rfind('\n') {
        Some(at) => text.get(..=at).unwrap_or_default(),
        None => "",
    };
    let open = text.get(complete.len()..).unwrap_or_default();
    let done = done(code, language, grammar, complete, theme, syntaxes)?;
    Some(Highlighted {
        lines: done.lines.clone(),
        open: open.to_owned(),
    })
}

/// The complete lines of a text, highlighted: from the cache, by going on
/// from a text it starts with, or from the start.
fn done(
    code: CodeTheme,
    language: &str,
    grammar: &'static SyntaxReference,
    text: &str,
    theme: &'static Theme,
    syntaxes: &'static SyntaxSet,
) -> Option<Arc<Done>> {
    let id = key(language, code, text);
    let start = {
        let mut cache = cache();
        cache.clock += 1;
        let clock = cache.clock;
        if let Some((done, used)) = cache.done.get_mut(&id) {
            *used = clock;
            return Some(done.clone());
        }
        cache
            .growing
            .iter()
            .rev()
            .filter_map(|k| cache.done.get(k).map(|(d, _)| d.clone()))
            .find(|d| d.language == language && d.theme == code && text.starts_with(&d.text))
    };
    let highlighter = sh::Highlighter::new(theme);
    let (mut lines, mut parse, mut state, from) = match &start {
        Some(d) => (
            (*d.lines).clone(),
            d.parse.clone(),
            d.highlight.clone(),
            d.text.len(),
        ),
        None => (
            Vec::new(),
            ParseState::new(grammar),
            HighlightState::new(&highlighter, ScopeStack::new()),
            0,
        ),
    };
    let mut counted = 0;
    for line in text.get(from..).unwrap_or_default().split_inclusive('\n') {
        if line.len() > MAX_LINE {
            return None;
        }
        let ops = parse.parse_line(line, syntaxes).ok()?;
        let spans: Vec<Span> = HighlightIterator::new(&mut state, &ops, line, &highlighter)
            .map(|(style, part)| (part.trim_end_matches('\n').to_owned(), style))
            .filter(|(part, _)| !part.is_empty())
            .collect();
        lines.push(spans);
        counted += 1;
    }
    let done = Arc::new(Done {
        language: language.to_owned(),
        theme: code,
        text: text.to_owned(),
        lines: Arc::new(lines),
        parse,
        highlight: state,
    });
    COUNT.with(|c| c.set(c.get() + counted));
    let mut cache = cache();
    let clock = cache.clock;
    cache.done.insert(id, (done.clone(), clock));
    cache.growing.retain(|k| *k != id);
    cache.growing.push_back(id);
    while cache.growing.len() > GROWING {
        cache.growing.pop_front();
    }
    if cache.done.len() > CACHE
        && let Some(oldest) = cache
            .done
            .iter()
            .min_by_key(|(_, (_, used))| *used)
            .map(|(k, _)| *k)
    {
        cache.done.remove(&oldest);
    }
    Some(done)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rust(text: &str) -> Option<Highlighted> {
        load();
        highlight(CodeTheme::Ansi, "core-rust", by_token("rust"), text)
    }

    #[test]
    fn complete_lines_are_styled_and_the_open_line_is_kept() {
        let done = rust("fn main() {}\nlet").unwrap();
        assert_eq!(done.lines.len(), 1);
        let joined: String = done.lines[0].iter().map(|(t, _)| t.as_str()).collect();
        assert_eq!(joined, "fn main() {}");
        assert_eq!(done.open, "let");
        let fn_style = done.lines[0].iter().find(|(t, _)| t == "fn").unwrap().1;
        assert_eq!(ink(fn_style.foreground), Ink::Terminal(5));
    }

    #[test]
    fn nothing_when_off_unknown_or_over_the_limits() {
        load();
        let code = "fn a() {}\n";
        assert!(highlight(CodeTheme::Off, "rust", by_token("rust"), code).is_none());
        assert!(highlight(CodeTheme::Ansi, "rust", None, code).is_none());
        assert!(
            highlight(
                CodeTheme::Named("no such theme"),
                "rust",
                by_token("rust"),
                code
            )
            .is_none()
        );
        assert!(rust(&format!("let a = \"{}\";\n", "x".repeat(MAX_LINE))).is_none());
        assert!(rust(&"a\n".repeat(MAX_LINES + 1)).is_none());
        assert!(rust(&"a\n".repeat(MAX_LINES)).is_some());
    }

    #[test]
    fn the_cache_returns_the_same_lines_and_a_growing_text_goes_on() {
        load();
        let text: String = (0..40).map(|i| format!("let y{i} = {i};\n")).collect();
        let whole = highlight(CodeTheme::Ansi, "core-grow", by_token("rust"), &text).unwrap();
        let before = count();
        let again = highlight(CodeTheme::Ansi, "core-grow", by_token("rust"), &text).unwrap();
        assert!(Arc::ptr_eq(&whole.lines, &again.lines));
        assert_eq!(count(), before);
        let mut grown = String::new();
        let first = count();
        let mut last = None;
        for line in text.split_inclusive('\n') {
            grown.push_str(line);
            last = highlight(CodeTheme::Ansi, "core-grown", by_token("rust"), &grown);
        }
        assert_eq!(last.unwrap().lines, whole.lines);
        assert_eq!(count() - first, 40);
    }

    /// The languages that must load: each finds its grammar, and a line of
    /// it parses with `fancy-regex`.
    #[test]
    fn the_main_languages_load_and_parse() {
        load();
        let syntaxes = SYNTAXES.get().unwrap();
        for (token, name, line) in [
            ("rust", "Rust", "fn main() {}\n"),
            ("toml", "TOML", "[package]\nname = \"a\"\n"),
            ("ts", "TypeScript", "const a: number = 1;\n"),
            ("tsx", "TypeScriptReact", "const a = <div>hi</div>;\n"),
            ("py", "Python", "def a(): pass\n"),
            ("go", "Go", "func main() {}\n"),
            ("sh", "Bourne Again Shell (bash)", "echo hi | wc -l\n"),
            ("yaml", "YAML", "a: [1, 2]\n"),
            ("json", "JSON", "{\"a\": 1}\n"),
            ("md", "Markdown", "# Title\n"),
            ("dockerfile", "Dockerfile", "FROM rust:1\n"),
            ("make", "Makefile", "all:\n\techo hi\n"),
        ] {
            let grammar = by_token(token).unwrap_or_else(|| panic!("{token}"));
            assert_eq!(grammar.name, name, "{token}");
            let mut parse = ParseState::new(grammar);
            for part in line.split_inclusive('\n') {
                assert!(parse.parse_line(part, syntaxes).is_ok(), "{token}: {part}");
            }
        }
    }

    #[test]
    fn files_by_name() {
        load();
        let name = |path: &str| by_path(path, None).map(|s| s.name.as_str());
        assert_eq!(name("Cargo.toml"), Some("TOML"));
        assert_eq!(name("src/app.ts"), Some("TypeScript"));
        assert_eq!(name("src/App.tsx"), Some("TypeScriptReact"));
        assert_eq!(name("Dockerfile"), Some("Dockerfile"));
        assert_eq!(name("main.tf"), Some("Terraform"));
        assert_eq!(name("Makefile"), Some("Makefile"));
    }

    /// The colours of a snippet: more than one when it is highlighted.
    fn colours(token: &str, code: &str) -> std::collections::HashSet<Ink> {
        load();
        let done = highlight(CodeTheme::Ansi, token, by_token(token), code).unwrap();
        done.lines
            .iter()
            .flatten()
            .map(|(_, style)| ink(style.foreground))
            .collect()
    }

    #[test]
    fn toml_and_tsx_are_highlighted() {
        assert!(colours("toml", "[package]\nname = \"a\" # n\nversion = 1\n").len() > 1);
        assert!(
            colours(
                "tsx",
                "export function A(): JSX.Element {\n  return <div id=\"a\">{1}</div>;\n}\n"
            )
            .len()
                > 1
        );
    }

    #[test]
    fn inks_of_theme_colours() {
        let c = |r, g, b, a| sh::Color { r, g, b, a };
        assert_eq!(ink(c(3, 0, 0, 0)), Ink::Terminal(3));
        assert_eq!(ink(c(0, 0, 0, 1)), Ink::Default);
        assert_eq!(ink(c(1, 2, 3, 0xff)), Ink::Rgb(1, 2, 3));
    }
}
#[cfg(test)]
mod licences {
    /// The notices of the grammars of `two-face`, as `licenses/grammars.md`
    /// lists them.
    fn listing() -> String {
        let mut md = String::from(
            "# Licences of the grammars\n\n\
             `sprcode` embeds the syntax grammars of `two-face`, curated by the\n\
             [`bat` project](https://github.com/sharkdp/bat). Their licences\n\
             follow. Generated: `cargo test --lib write_grammar_licences -- --ignored`.\n\n",
        );
        for licence in two_face::acknowledgement::listing().for_syntaxes() {
            licence.write_md(&mut md);
        }
        md
    }

    const PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/licenses/grammars.md");

    #[test]
    fn the_grammar_licences_are_listed() {
        let listed = std::fs::read_to_string(PATH).unwrap_or_default();
        assert!(
            listed == listing(),
            "licenses/grammars.md is out of date: cargo test --lib write_grammar_licences -- --ignored"
        );
    }

    #[test]
    #[ignore]
    fn write_grammar_licences() {
        std::fs::write(PATH, listing()).unwrap();
    }
}
