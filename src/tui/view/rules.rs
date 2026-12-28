//! The permissions box (see `spec/tui-boxes.md`, "Permissions"; RFC 0064).

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;
use unicode_width::UnicodeWidthStr;

use crate::permissions::Scope;
use crate::protocol::RuleInfo;
use crate::tui::app::App;
use crate::tui::rules::{Row, RulesBox};
use crate::tui::style::Look;
use crate::tui::wrap::fit;

/// The rows that are not rules: filter and a blank line; the line about
/// the selected rule, the status line and the keys.
const CHROME: usize = 5;
const FILTER: &str = "Filter: ";

/// A text from the server, hidden characters made visible (RFC 0035).
fn safe(text: &str, look: &Look) -> String {
    crate::text::safe::visible(text, look.symbols.unicode)
        .0
        .into_owned()
}

/// A path as `~/…` in the home directory, else as it is.
fn shown(app: &App, path: &std::path::Path) -> String {
    let home = app.settings.theming.home.as_deref();
    crate::skills::display(path, std::path::Path::new(""), home)
}

/// The rule as its row shows it: with its exceptions; a default as the
/// tool's name.
fn rule_text(rule: &RuleInfo, look: &Look) -> String {
    let mut text = safe(&rule.rule, look);
    if !rule.except.is_empty() {
        text.push_str(" except ");
        text.push_str(&safe(&rule.except.join(", "), look));
    }
    text
}

/// Where the rule comes from, as its row shows it.
fn source_text(rule: &RuleInfo) -> String {
    if rule.source == "default" {
        return rule.action.name().to_owned();
    }
    match &rule.saved {
        Some(saved) if !saved.added.is_empty() => format!("{}  {}", rule.source, saved.added),
        _ => rule.source.clone(),
    }
}

/// The rows, and which line holds the selected one.
fn list(app: &App, rules: &RulesBox, width: usize) -> (Vec<Line<'static>>, usize) {
    let look = &app.settings.look;
    let more = look.symbols.more;
    let rows = rules.rows();
    let selected = rules.selected_row();
    // The rule column is at most half the width, so the source shows.
    let rule_width = rows
        .iter()
        .filter_map(|r| match r {
            Row::Rule(rule) => Some(rule_text(rule, look).width()),
            Row::Heading(_) => None,
        })
        .max()
        .unwrap_or(0)
        .min(width / 2);
    let mut lines = Vec::new();
    let mut at = 0;
    for (i, row) in rows.iter().enumerate() {
        let rule = match row {
            Row::Heading(name) => {
                lines.push(Line::styled((*name).to_owned(), look.styles.heading));
                continue;
            }
            Row::Rule(rule) => rule,
        };
        let is_selected = selected == Some(i);
        let pointer = if is_selected {
            look.symbols.pointer
        } else {
            " "
        };
        let text = fit(&rule_text(rule, look), rule_width, more);
        let pad = rule_width.saturating_sub(text.width());
        let line = format!(
            "{pointer} {text}{}   {}",
            " ".repeat(pad),
            source_text(rule)
        );
        let style = if is_selected {
            at = lines.len();
            look.styles.selection
        } else if rule.saved.is_some() {
            look.styles.accent
        } else if rule.source == "default" || rule.source == "built-in" {
            look.styles.dim
        } else {
            look.styles.text
        };
        lines.push(Line::styled(fit(line.trim_end(), width, more), style));
    }
    (lines, at)
}

/// The line about the selected rule: a removal to confirm, the last
/// notice, or where the rule is kept.
fn about(app: &App, rules: &RulesBox, width: usize, look: &Look) -> Line<'static> {
    let more = look.symbols.more;
    let rule = look.symbols.rule;
    if let Some(saved) = &rules.confirm {
        let scope = saved.saved.as_ref().map_or(Scope::Workspace, |s| s.scope);
        let text = format!(
            "Remove saved rule allow {} for {}? y yes {rule} other key no",
            safe(&saved.rule, look),
            scope.label()
        );
        return Line::styled(fit(&text, width, more), look.styles.warning);
    }
    if let Some(notice) = &rules.notice {
        return Line::styled(fit(&safe(notice, look), width, more), look.styles.warning);
    }
    let text = match rules.chosen() {
        Some(r) if r.saved.is_some() => rules
            .info
            .saved_file
            .as_ref()
            .map(|f| format!("in {}", shown(app, f)))
            .unwrap_or_default(),
        Some(RuleInfo {
            file: Some(file), ..
        }) => format!("in {}", shown(app, file)),
        _ => String::new(),
    };
    Line::styled(fit(&text, width, more), look.styles.dim)
}

/// The line under the list: the counts, and why saved rules are left out.
fn status(rules: &RulesBox, width: usize, look: &Look) -> Line<'static> {
    let rule = look.symbols.rule;
    let more = look.symbols.more;
    let (deny, ask, allow) = rules.counts();
    let mut text = format!("{deny} deny {rule} {ask} ask {rule} {allow} allow");
    let warning = look.symbols.warning;
    if let Some(error) = &rules.info.saved_error {
        text.push_str(&format!(" {rule} {warning} {}", safe(error, look)));
    } else if let Some(first) = rules.info.left_out.first() {
        text.push_str(&format!(
            " {rule} {warning} {} saved left out: {}",
            rules.info.left_out.len(),
            safe(first, look)
        ));
    } else if rules.info.saved_file.is_none() {
        text.push_str(&format!(" {rule} saved rules off"));
    }
    let style = if rules.info.saved_error.is_some() || !rules.info.left_out.is_empty() {
        look.styles.warning
    } else {
        look.styles.dim
    };
    Line::styled(fit(&text, width, more), style)
}

fn keys(look: &Look) -> Line<'static> {
    let rule = look.symbols.rule;
    let arrows = if look.symbols.unicode {
        "↑↓"
    } else {
        "Up/Down"
    };
    let text = format!("{arrows} select {rule} Delete remove saved rule {rule} Esc close");
    Line::styled(text, look.styles.dim)
}

/// The rows the box wants at `width` cells (RFC 0024).
pub fn wanted(app: &App, width: usize) -> usize {
    let Some(rules) = &app.rules_box else {
        return 0;
    };
    list(app, rules, width).0.len().max(1) + CHROME
}

pub fn draw(app: &App, frame: &mut Frame<'_>, area: Rect) {
    let Some(rules) = &app.rules_box else {
        return;
    };
    let look = &app.settings.look;
    let title = format!(" Permissions for \"{}\" ", app.session.name);
    let width = usize::from(area.width);
    let area = super::open_panel(frame, area, (Line::raw(title), None), look);
    let (rows, selected) = list(app, rules, width);
    let room = usize::from(area.height).saturating_sub(CHROME).max(1);
    let first = (selected + 1).saturating_sub(room);

    let filter_width = width.saturating_sub(FILTER.len()).max(1);
    let (filter_rows, (cursor_row, cursor_cell)) = rules.filter.rows(filter_width);
    let typed = filter_rows.get(cursor_row).cloned().unwrap_or_default();
    let mut lines = vec![Line::styled(format!("{FILTER}{typed}"), look.styles.text)];
    lines.push(Line::raw(""));
    if rows.is_empty() {
        lines.push(Line::styled("no rule", look.styles.dim));
    }
    lines.extend(rows.into_iter().skip(first).take(room));
    lines.resize(area.height.saturating_sub(3).into(), Line::raw(""));
    lines.push(about(app, rules, width, look));
    lines.push(status(rules, width, look));
    lines.push(keys(look));
    frame.render_widget(Paragraph::new(lines), area);
    if let Ok(cell) = u16::try_from(FILTER.len() + cursor_cell) {
        frame.set_cursor_position((area.x + cell, area.y));
    }
}
