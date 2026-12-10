//! The background box (see `spec/tui-boxes.md`, "Background commands"; RFC
//! 0056): the commands in rows, then all about the selected one, then the
//! end of its output.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use unicode_width::UnicodeWidthStr;

use crate::text::status::{bytes, duration};
use crate::tools::jobs::JobInfo;
use crate::tui::app::{App, clock};
use crate::tui::background::BackgroundBox;
use crate::tui::wrap::fit;

/// Rows of the list shown at once, and cells of a command in it.
const LIST_MOST: usize = 6;
const COMMAND_CELLS: usize = 40;
/// Rows of output the box asks for; fewer on a small screen, where it
/// keeps a few before the list gives way.
const OUTPUT_ROWS: usize = 10;
const OUTPUT_LEAST: usize = 3;
/// The rows about the selected command, with the empty one above.
const ABOUT: usize = 5;
/// The empty row and the keys at the end.
const CHROME: usize = 2;
/// Cells of the labels, and before the output.
const LABEL: usize = 11;
const INDENT: usize = 2;

/// `running 2m 05s`, `exit code 0`.
fn state(job: &JobInfo, now: u64) -> String {
    match job.end {
        None => format!("running {}", duration(now.saturating_sub(job.started))),
        Some(end) => end.text(),
    }
}

/// A command on one line.
fn one_line(command: &str) -> String {
    command.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `most` rows of the list around the selected one.
fn list(app: &App, open: &BackgroundBox, width: usize, most: usize) -> Vec<Line<'static>> {
    let look = &app.settings.look;
    let (symbols, styles) = (&look.symbols, &look.styles);
    let commands = open.commands.as_deref().unwrap_or_default();
    let rows: Vec<[String; 4]> = commands
        .iter()
        .map(|job| {
            [
                job.id.clone(),
                fit(&one_line(&job.command), COMMAND_CELLS, symbols.more),
                state(job, open.now),
                bytes(job.bytes),
            ]
        })
        .collect();
    let wide = |column: usize| {
        rows.iter()
            .filter_map(|r| r.get(column))
            .map(|c| c.width())
            .max()
            .unwrap_or(0)
    };
    let widths = [wide(0), wide(1), wide(2), 0];
    let at = open.row();
    let first = (at + 1).saturating_sub(most);
    rows.iter()
        .zip(commands)
        .enumerate()
        .skip(first)
        .take(most)
        .map(|(i, (cells, job))| {
            let mut text = String::from(if i == at { symbols.pointer } else { " " });
            for (n, (cell, width)) in cells.iter().zip(widths).enumerate() {
                text.push_str(if n == 0 { " " } else { "  " });
                text.push_str(cell);
                text.push_str(&" ".repeat(width.saturating_sub(cell.width())));
            }
            let style = if i == at {
                styles.selection
            } else if job.end.is_some() {
                styles.dim
            } else {
                styles.text
            };
            Line::styled(fit(text.trim_end(), width, symbols.more), style)
        })
        .collect()
}

/// The rows about the selected command, after an empty one.
fn about(app: &App, open: &BackgroundBox, width: usize) -> Vec<Line<'static>> {
    let look = &app.settings.look;
    let rule = look.symbols.rule;
    let Some(job) = open.selected() else {
        return Vec::new();
    };
    let offset = app.settings.theming.offset;
    let details = open.details.as_ref();
    let mut started = vec![clock(job.started / 1000, offset)];
    match job.ended {
        None => started.push(state(job, open.now)),
        Some(ended) => {
            started.push(state(job, open.now));
            started.push(format!(
                "ended {} after {}",
                clock(ended / 1000, offset),
                duration(ended.saturating_sub(job.started))
            ));
        }
    }
    if let Some(pid) = details.and_then(|d| d.pid) {
        started.push(format!("pid {pid}"));
    }
    let mut output = bytes(job.bytes);
    if let Some(details) = details {
        output.push_str(&if details.read >= job.bytes {
            format!(" {rule} the model has read all")
        } else {
            format!(" {rule} the model has read {}", bytes(details.read))
        });
    }
    let mut out = vec![Line::raw("")];
    for (label, value) in [
        ("Command", one_line(&job.command)),
        (
            "Directory",
            details.map(|d| d.cwd.clone()).unwrap_or_default(),
        ),
        ("Started", started.join(&format!(" {rule} "))),
        ("Output", output),
    ] {
        out.push(Line::from(vec![
            Span::styled(format!("{label:<LABEL$}"), look.styles.dim),
            Span::styled(
                fit(&value, width.saturating_sub(LABEL), look.symbols.more),
                look.styles.text,
            ),
        ]));
    }
    out
}

/// The last `rows` lines of the output.
fn output(app: &App, open: &BackgroundBox, width: usize, rows: usize) -> Vec<Line<'static>> {
    let look = &app.settings.look;
    let Some(details) = &open.details else {
        return Vec::new();
    };
    let lines: Vec<&str> = details.output.lines().collect();
    let from = lines.len().saturating_sub(rows);
    lines
        .get(from..)
        .unwrap_or_default()
        .iter()
        .map(|line| {
            let line = format!("{}{}", " ".repeat(INDENT), line.replace('\t', "    "));
            Line::styled(fit(&line, width, look.symbols.more), look.styles.dim)
        })
        .collect()
}

/// The rows of the box but the keys, for a box of `height` rows.
fn lines(app: &App, open: &BackgroundBox, width: usize, height: usize) -> Vec<Line<'static>> {
    let dim = app.settings.look.styles.dim;
    let Some(commands) = &open.commands else {
        return vec![Line::styled("asking the server…", dim)];
    };
    if commands.is_empty() {
        return vec![Line::styled(
            "No background commands. The model starts one with run_command.",
            dim,
        )];
    }
    let room = height.saturating_sub(CHROME);
    let most = room
        .saturating_sub(ABOUT + OUTPUT_LEAST)
        .clamp(1, LIST_MOST);
    let mut out = list(app, open, width, most);
    out.extend(about(app, open, width));
    let left = room.saturating_sub(out.len());
    out.extend(output(app, open, width, left));
    out.truncate(room);
    out
}

/// The rows the box wants (RFC 0024). The output always gets its rows, so
/// the box does not change its height with every line.
pub fn wanted(app: &App) -> usize {
    let count = app
        .background_box
        .as_ref()
        .and_then(|b| b.commands.as_ref())
        .map_or(0, Vec::len);
    CHROME
        + match count {
            0 => 1,
            n => n.min(LIST_MOST) + ABOUT + OUTPUT_ROWS,
        }
}

fn keys(app: &App, open: &BackgroundBox, width: usize) -> Line<'static> {
    let look = &app.settings.look;
    let rule = look.symbols.rule;
    if let Some((id, command)) = &open.confirm {
        let answers = format!("? y yes {rule} any other key no");
        let room = width.saturating_sub(answers.width());
        let question = fit(
            &format!("stop {id} ({})", one_line(command)),
            room,
            look.symbols.more,
        );
        return Line::styled(format!("{question}{answers}"), look.styles.warning);
    }
    if let Some(notice) = &open.notice {
        return Line::styled(fit(notice, width, look.symbols.more), look.styles.warning);
    }
    let mut keys = Vec::new();
    if let Some(job) = open.selected() {
        keys.push("Up Down select");
        keys.push("Enter full output");
        if job.end.is_none() {
            keys.push("s stop");
        }
    }
    keys.push("Esc close");
    let keys = keys.join(&format!(" {rule} "));
    Line::styled(fit(&keys, width, look.symbols.more), look.styles.dim)
}

pub fn draw(app: &App, frame: &mut Frame<'_>, area: Rect) {
    let Some(open) = &app.background_box else {
        return;
    };
    let look = &app.settings.look;
    let (width, height) = (usize::from(area.width), usize::from(area.height));
    let running = open
        .commands
        .iter()
        .flatten()
        .filter(|c| c.end.is_none())
        .count();
    let title = match running {
        0 => " Background commands ".to_owned(),
        n => format!(" Background commands {} {n} running ", look.symbols.rule),
    };
    let area = super::open_panel(frame, area, (Line::raw(title), None), look);
    let mut rows = lines(app, open, width, height);
    // The keys stay the last row.
    rows.resize(height.saturating_sub(1), Line::raw(""));
    rows.push(keys(app, open, width));
    frame.render_widget(Paragraph::new(rows), area);
}
