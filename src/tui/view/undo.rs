//! The undo box (see `spec/tui-boxes.md`, "Undo"; RFC 0045): what going
//! back would do, before it is done.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use crate::text::safe::visible;
use crate::tui::app::App;
use crate::tui::app::undo::UndoBox;
use crate::tui::wrap::{Piece, fit, wrap};

/// Cells of the labels, with the mark before them.
const LABEL: usize = 16;

/// The most cells of a command before its files.
const COMMAND: usize = 48;

/// A text on one line, with its hidden characters shown.
fn one_line(text: &str, unicode: bool) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    visible(&line, unicode).0.into_owned()
}

/// The rows of the plan, without the keys.
fn lines(app: &App, open: &UndoBox, width: usize) -> Vec<Line<'static>> {
    let look = &app.settings.look;
    let (styles, unicode) = (&look.styles, look.symbols.unicode);
    let plan = &open.plan;
    let mut out = Vec::new();
    if plan.stale {
        out.push(Line::styled(
            fit(
                "Something changed since; this is the plan now.",
                width,
                look.symbols.more,
            ),
            styles.warning,
        ));
    }
    let mut row = |mark: &str, label: &str, values: &[String], note: &str, style: Style| {
        if values.is_empty() {
            return;
        }
        let first: Piece = (format!("{mark:<2}{label:<w$}", w = LABEL - 2), styles.dim);
        let rest: Piece = (" ".repeat(LABEL), styles.dim);
        let shown: Vec<String> = values.iter().map(|v| one_line(v, unicode)).collect();
        let text = format!("{}{note}", shown.join(", "));
        out.extend(wrap(&[(text, style)], width, &first, &rest));
    };
    row("", "put back", &plan.put_back, "", styles.text);
    row("", "delete", &plan.delete, "", styles.text);
    row("", "move back", &plan.move_back, "", styles.text);
    for (at, by) in plan.by_commands.iter().enumerate() {
        let command = fit(&one_line(&by.command, unicode), COMMAND, look.symbols.more);
        // Every file is named: some hold an edit made meanwhile.
        let mut files = by.put_back.clone();
        files.extend(by.delete.iter().map(|path| format!("delete {path}")));
        if let Some(first) = files.first_mut() {
            *first = format!("{command}: {first}");
        }
        let label = if at == 0 { "by commands" } else { "" };
        row("", label, &files, "", styles.text);
    }
    row(
        "!",
        "changed later",
        &plan.changed_later,
        if unicode {
            " — what changed since the turn is lost"
        } else {
            " - what changed since the turn is lost"
        },
        styles.warning,
    );
    let lost: Vec<String> = plan
        .lost
        .iter()
        .map(|l| format!("{} ({})", l.path, l.why))
        .collect();
    row("", "not put back", &lost, "", styles.warning);
    row("", "stays", &plan.commands, "", styles.text);
    row("", "stops", &plan.stopped, "", styles.text);
    if out.is_empty() {
        out.push(Line::styled(
            "No file changes; only the conversation goes back.",
            styles.dim,
        ));
    }
    out
}

/// The rows the box wants (RFC 0024).
pub fn wanted(app: &App, width: usize) -> usize {
    app.undo_box
        .as_ref()
        .map_or(0, |open| lines(app, open, width).len() + 1)
}

pub fn draw(app: &App, frame: &mut Frame<'_>, area: Rect) {
    let Some(open) = &app.undo_box else {
        return;
    };
    let look = &app.settings.look;
    let (width, height) = (usize::from(area.width), usize::from(area.height));
    let turns = match open.plan.turns {
        1 => "1 turn".to_owned(),
        n => format!("{n} turns"),
    };
    let message = one_line(&open.plan.message, look.symbols.unicode);
    let title = format!(" Undo {turns}: \"{message}\" ");
    let title = fit(&title, width.saturating_sub(4), look.symbols.more);
    let area = super::open_panel(frame, area, (Line::raw(title), None), look);
    let all = lines(app, open, width);
    let room = height.saturating_sub(1);
    let top = open.top.min(all.len().saturating_sub(room));
    let more = all.len() > room;
    let mut rows: Vec<Line<'static>> = all.into_iter().skip(top).take(room).collect();
    rows.resize(room, Line::raw(""));
    let keys = if open.applying {
        "undoing…"
    } else if more {
        "[Enter] undo  [Esc] back  [Up Down] scroll"
    } else {
        "[Enter] undo  [Esc] back"
    };
    rows.push(Line::styled(
        fit(keys, width, look.symbols.more),
        look.styles.accent,
    ));
    frame.render_widget(Paragraph::new(rows), area);
}
