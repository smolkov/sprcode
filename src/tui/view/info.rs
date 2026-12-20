//! The session row of the footer (RFC 0050, RFC 0052): the server's user
//! when it is not the TUI's, the workspace, the git state, the agent, the
//! model, the position among the sessions, others waiting, context usage,
//! tokens used. The session's name is left out when the workspace's last
//! directory says it. On a narrow terminal the parts are left out in the
//! order of [`DROPS`]; what is still too long is cut at the end.

use ratatui::style::Style;
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthStr;

use crate::config::Colour;
use crate::text::tokens;
use crate::tui::app::App;
use crate::tui::style::{Colouring, colour_of};
use crate::tui::wrap::fit;

/// A part of the row, and whether it is left out on a narrow terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Name,
    /// The server's user and the path.
    Workspace,
    /// The branch, with ahead and behind and an operation in progress.
    Git,
    Agent,
    Position,
    Other,
    Tokens,
}

/// What a piece of the row is, and so how it is coloured.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tone {
    Dim,
    Agent,
    /// The icon before the branch.
    Icon,
    /// The branch.
    Accent,
    /// Ahead and behind.
    Counts,
    /// An operation in progress, a context from 80 %.
    Warning,
    /// A context from 95 %.
    Error,
    /// `root:` before the path.
    User,
    Path,
    Model,
    /// `session` before the position.
    Label,
}

/// A piece of a part; `gap` is whether a space comes before it.
#[derive(Debug, Clone)]
struct Piece {
    text: String,
    tone: Tone,
    gap: bool,
}

/// A part of the row: its pieces.
#[derive(Debug, Clone)]
struct Item {
    part: Part,
    pieces: Vec<Piece>,
}

impl Item {
    fn new(part: Part, text: String, tone: Tone) -> Item {
        Item {
            part,
            pieces: vec![Piece {
                text,
                tone,
                gap: false,
            }],
        }
    }

    fn push(&mut self, text: String, tone: Tone, gap: bool) {
        self.pieces.push(Piece { text, tone, gap });
    }

    fn text(&self) -> String {
        let mut text = String::new();
        for (i, piece) in self.pieces.iter().enumerate() {
            if i > 0 && piece.gap {
                text.push(' ');
            }
            text.push_str(&piece.text);
        }
        text
    }
}

/// What is left out on a narrow terminal, in this order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Drop {
    Part(Part),
    /// A piece of a part; the rest of it stays.
    Piece(Tone),
    /// The path shortened as `fish` does: `~/w/r/sprcode`.
    ShortPath,
}

const DROPS: [Drop; 8] = [
    Drop::Part(Part::Tokens),
    Drop::Piece(Tone::Label),
    Drop::Piece(Tone::User),
    Drop::ShortPath,
    Drop::Part(Part::Workspace),
    Drop::Piece(Tone::Counts),
    Drop::Part(Part::Agent),
    Drop::Part(Part::Git),
];

/// The most cells of the server's user name.
pub const USER_CELLS: usize = 16;

/// The path with every directory but the last cut to its first character,
/// a leading `.` kept: `~/ws/rust/sprcode` is `~/w/r/sprcode`.
pub fn short_path(path: &str) -> String {
    let parts: Vec<&str> = path.split('/').collect();
    let last = parts.len().saturating_sub(1);
    let short: Vec<String> = parts
        .iter()
        .enumerate()
        .map(|(i, part)| {
            if i == last || *part == "~" {
                return (*part).to_owned();
            }
            let mut chars = part.chars();
            match chars.next() {
                Some('.') => chars.next().map_or(".".to_owned(), |c| format!(".{c}")),
                Some(c) => c.to_string(),
                None => String::new(),
            }
        })
        .collect();
    short.join("/")
}

/// Whether the session's name only repeats the workspace's last directory.
fn name_in_path(app: &App) -> bool {
    let session = &app.session;
    let last = session
        .path
        .file_name()
        .and_then(|n| n.to_str())
        .or_else(|| session.workspace.rsplit('/').next());
    last == Some(session.name.as_str())
}

/// The workspace: `root:` when the server runs as another user, the path.
fn workspace_item(app: &App) -> Item {
    let mut item = Item {
        part: Part::Workspace,
        pieces: Vec::new(),
    };
    if let Some(user) = app.server_user.as_ref().filter(|_| app.settings.tui.user) {
        item.push(format!("{user}:"), Tone::User, false);
    }
    item.push(app.session.workspace.clone(), Tone::Path, false);
    item
}

/// The git part: an icon, the branch in `accent`, ahead and behind dim, an
/// operation in progress in `warning`.
fn git_item(app: &App) -> Option<Item> {
    let info = app.git()?;
    let symbols = &app.settings.look.symbols;
    let text = crate::text::git::GitText::new(info, symbols.unicode);
    let mut item = Item::new(Part::Git, symbols.branch.to_owned(), Tone::Icon);
    item.push(text.branch, Tone::Accent, false);
    if let Some(counts) = text.counts {
        item.push(counts, Tone::Counts, true);
    }
    if let Some(operation) = text.operation {
        item.push(operation, Tone::Warning, true);
    }
    Some(item)
}

/// `anthropic/` dim, `sonnet` in `model`.
fn model_item(model: &str) -> Item {
    match model.split_once('/') {
        Some((provider, name)) => {
            let mut item = Item::new(Part::Other, format!("{provider}/"), Tone::Dim);
            item.push(name.to_owned(), Tone::Model, false);
            item
        }
        None => Item::new(Part::Other, model.to_owned(), Tone::Model),
    }
}

/// `12.3k/200k 6%`, in `warning` from 80 % and in `error` from 95 %.
fn context_item(used: u64, window: u64, estimated: bool) -> Item {
    let percent = used.saturating_mul(100).checked_div(window).unwrap_or(0);
    let about = if estimated { "~" } else { "" };
    let tone = match percent {
        95.. => Tone::Error,
        80.. => Tone::Warning,
        _ => Tone::Dim,
    };
    Item::new(
        Part::Other,
        format!("{about}{}/{} {percent}%", tokens(used), tokens(window)),
        tone,
    )
}

/// The parts of `~/ws/project · ⎇ main ↑2 · build · anthropic/sonnet ·
/// session 1/3 ●1 · 12.3k/200k 6% · in 45.1k out 3.2k`.
fn parts(app: &App) -> Vec<Item> {
    let symbols = &app.settings.look.symbols;
    let session = &app.session;
    let mut parts = Vec::new();
    if !name_in_path(app) {
        parts.push(Item::new(Part::Name, session.name.clone(), Tone::Dim));
    }
    parts.push(workspace_item(app));
    parts.extend(git_item(app));
    parts.push(Item::new(
        Part::Agent,
        crate::text::safe::terminal(&session.agent).into_owned(),
        Tone::Agent,
    ));
    parts.push(model_item(&session.model));
    if let Some(place) = app.place {
        let mut item = Item::new(Part::Position, "session".to_owned(), Tone::Label);
        item.push(
            format!("{}/{}", place.position, place.total),
            Tone::Dim,
            true,
        );
        if place.waiting > 0 {
            item.push(format!("{}{}", symbols.dot, place.waiting), Tone::Dim, true);
        }
        parts.push(item);
    }
    match app.context_window() {
        Some(window) => parts.push(context_item(
            app.context_tokens,
            window,
            app.context_estimated,
        )),
        // A model the server does not list: the size without a limit.
        None if app.context_tokens > 0 => {
            parts.push(Item::new(
                Part::Other,
                format!(
                    "{}{}",
                    if app.context_estimated { "~" } else { "" },
                    tokens(app.context_tokens)
                ),
                Tone::Dim,
            ));
        }
        None => {}
    }
    if let Some(usage) = app.usage {
        parts.push(Item::new(
            Part::Tokens,
            format!(
                "in {} out {}",
                tokens(usage.input_tokens),
                tokens(usage.output_tokens)
            ),
            Tone::Dim,
        ));
    }
    parts
}

/// The style of the agent's name: its colour, when it has one and the
/// terminal shows colours.
fn agent_style(app: &App, dim: Style) -> Style {
    let colouring = app.settings.theming.colouring;
    match app.agent_color.as_deref().and_then(rgb) {
        Some((r, g, b)) if colouring != Colouring::None => {
            dim.fg(colour_of(Colour::Rgb(r, g, b), colouring))
        }
        _ => dim,
    }
}

/// `#rrggbb` as its parts.
fn rgb(text: &str) -> Option<(u8, u8, u8)> {
    let hex = text.strip_prefix('#')?;
    if hex.len() != 6 || !hex.is_ascii() {
        return None;
    }
    let part = |at: usize| u8::from_str_radix(hex.get(at..at + 2)?, 16).ok();
    Some((part(0)?, part(2)?, part(4)?))
}

/// Leaves one thing out of `parts`.
fn drop(parts: &mut Vec<Item>, drop: Drop) {
    match drop {
        Drop::Part(gone) => parts.retain(|item| item.part != gone),
        Drop::Piece(tone) => {
            for item in parts.iter_mut() {
                item.pieces.retain(|piece| piece.tone != tone);
                // The first piece left needs no space before it.
                if let Some(first) = item.pieces.first_mut() {
                    first.gap = false;
                }
            }
            parts.retain(|item| !item.pieces.is_empty());
        }
        Drop::ShortPath => {
            for piece in parts
                .iter_mut()
                .flat_map(|item| item.pieces.iter_mut())
                .filter(|piece| piece.tone == Tone::Path)
            {
                piece.text = short_path(&piece.text);
            }
        }
    }
}

/// The row at `width` cells: the path in `path`, the model in `model`, the
/// agent in its colour, the branch in `accent`, the rest dim; an operation
/// in progress and a full context in `warning` or `error`.
pub fn line(app: &App, width: usize) -> Line<'static> {
    let look = &app.settings.look;
    let styles = &look.styles;
    let dim = styles.dim;
    let separator = format!(" {} ", look.symbols.separator);
    let mut parts = parts(app);
    let joined = |parts: &[Item]| {
        let texts: Vec<String> = parts.iter().map(Item::text).collect();
        texts.join(&separator)
    };
    for step in DROPS {
        if joined(&parts).width() <= width {
            break;
        }
        drop(&mut parts, step);
    }
    if joined(&parts).width() > width {
        return Line::styled(fit(&joined(&parts), width, look.symbols.more), dim);
    }
    let style = |tone: Tone| match tone {
        Tone::Dim | Tone::Icon | Tone::Counts | Tone::Label => dim,
        Tone::Agent => agent_style(app, dim),
        Tone::Accent => styles.accent,
        Tone::Warning => styles.warning,
        Tone::Error => styles.error,
        Tone::User | Tone::Path => styles.path,
        Tone::Model => styles.model,
    };
    let mut spans = Vec::new();
    for (i, item) in parts.into_iter().enumerate() {
        if i > 0 {
            spans.push(Span::styled(separator.clone(), dim));
        }
        for (j, piece) in item.pieces.into_iter().enumerate() {
            if j > 0 && piece.gap {
                spans.push(Span::styled(" ", dim));
            }
            spans.push(Span::styled(piece.text, style(piece.tone)));
        }
    }
    Line::from(spans)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours() {
        assert_eq!(rgb("#7aa2f7"), Some((0x7a, 0xa2, 0xf7)));
        assert_eq!(rgb("7aa2f7"), None);
        assert_eq!(rgb("#7aa2f"), None);
        assert_eq!(rgb("#ééé"), None);
    }
}
