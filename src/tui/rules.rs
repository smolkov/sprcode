//! The state of the permissions box (see `spec/tui-boxes.md`,
//! "Permissions"; RFC 0064): the rules in effect for the attached session,
//! the filter, the selected row and a removal to confirm. `App` routes
//! keys here; `view::rules` draws it.

use crate::config::Action;
use crate::protocol::{PermissionsInfo, RuleInfo};

use super::editor::{Edit, Editor};

/// A row of the box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row<'a> {
    /// `deny`, `ask`, `allow` or `defaults`.
    Heading(&'static str),
    Rule(&'a RuleInfo),
}

#[derive(Debug, Clone, PartialEq)]
pub struct RulesBox {
    pub info: PermissionsInfo,
    pub filter: Editor,
    /// Among the rules the filter lets through.
    selected: usize,
    /// `d` on a saved rule: removed after `y`.
    pub confirm: Option<RuleInfo>,
    /// What the last `d` or request said; until the next key.
    pub notice: Option<String>,
    /// A request is on its way.
    pub asking: bool,
}

impl RulesBox {
    pub fn new(info: PermissionsInfo) -> RulesBox {
        RulesBox {
            info,
            filter: Editor::default(),
            selected: 0,
            confirm: None,
            notice: None,
            asking: false,
        }
    }

    /// A newer answer: the selection stays on its rule if it can.
    pub fn set(&mut self, info: PermissionsInfo) {
        let chosen = self.chosen().cloned();
        self.info = info;
        self.asking = false;
        let rules = self.rules();
        self.selected = chosen
            .and_then(|c| {
                rules
                    .iter()
                    .position(|r| r.rule == c.rule && r.source == c.source)
            })
            .unwrap_or(0)
            .min(rules.len().saturating_sub(1));
    }

    fn matches(&self, rule: &RuleInfo) -> bool {
        let filter = self.filter.text().to_lowercase();
        filter.is_empty()
            || rule.rule.to_lowercase().contains(&filter)
            || rule.source.to_lowercase().contains(&filter)
            || rule.action.name().contains(&filter)
    }

    /// The rules the filter lets through, in the order of the answer.
    pub fn rules(&self) -> Vec<&RuleInfo> {
        self.info.rules.iter().filter(|r| self.matches(r)).collect()
    }

    /// The rows: a heading before each group, then its rules.
    pub fn rows(&self) -> Vec<Row<'_>> {
        let mut rows = Vec::new();
        let mut group = None;
        for rule in self.rules() {
            let heading = group_of(rule);
            if group != Some(heading) {
                group = Some(heading);
                rows.push(Row::Heading(heading));
            }
            rows.push(Row::Rule(rule));
        }
        rows
    }

    /// The index in [`RulesBox::rows`] of the selected rule.
    pub fn selected_row(&self) -> Option<usize> {
        self.rows()
            .iter()
            .enumerate()
            .filter(|(_, r)| matches!(r, Row::Rule(_)))
            .nth(self.selected)
            .map(|(i, _)| i)
    }

    /// The selected rule; `None` if the filter matches nothing.
    pub fn chosen(&self) -> Option<&RuleInfo> {
        self.rules().get(self.selected).copied()
    }

    pub fn up(&mut self) {
        self.selected = self.selected.saturating_sub(1);
        self.notice = None;
    }

    pub fn down(&mut self) {
        let last = self.rules().len().saturating_sub(1);
        self.selected = (self.selected + 1).min(last);
        self.notice = None;
    }

    /// A key that edits the filter; the selection goes to the first match.
    pub fn edit(&mut self, edit: Edit) {
        if edit != Edit::Newline {
            self.filter.edit(edit);
            self.selected = 0;
            self.notice = None;
        }
    }

    /// Pasted text goes to the filter, as one line.
    pub fn paste(&mut self, text: &str) {
        self.filter.paste(&text.replace(['\r', '\n'], " "));
        self.selected = 0;
    }

    /// `d`: a saved rule waits for `y`; any other rule says where it can
    /// be changed.
    pub fn remove(&mut self) {
        let Some(rule) = self.chosen().cloned() else {
            return;
        };
        if rule.saved.is_some() {
            self.confirm = Some(rule);
            self.notice = None;
            return;
        }
        self.notice = Some(match (&rule.file, rule.source.as_str()) {
            (Some(file), _) => format!("not a saved rule; change it in {}", file.display()),
            (None, "session") => "a session rule; it ends with the session".to_owned(),
            (None, "default") => {
                "a tool's default; set it in [permissions] of the user file".to_owned()
            }
            (None, "built-in") => {
                "a built-in rule; permissions.builtin_except in the user file lifts some".to_owned()
            }
            (None, source) => format!("not a saved rule ({source})"),
        });
    }

    /// The number of rules of each action, defaults left out.
    pub fn counts(&self) -> (usize, usize, usize) {
        let count = |action: Action| {
            self.info
                .rules
                .iter()
                .filter(|r| r.action == action && r.source != "default")
                .count()
        };
        (
            count(Action::Deny),
            count(Action::Ask),
            count(Action::Allow),
        )
    }
}

/// The group a rule is listed in.
fn group_of(rule: &RuleInfo) -> &'static str {
    if rule.source == "default" {
        return "defaults";
    }
    rule.action.name()
}
