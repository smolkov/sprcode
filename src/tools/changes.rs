//! What a command changed in the workspace, as the user sees it (RFC 0065;
//! see `spec/tools-run.md`, "Changes of a command"). The model never gets
//! it.

use serde::{Deserialize, Serialize};

use crate::text::safe::visible;

/// The changes of one command, sorted by path.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Changes {
    pub files: Vec<FileChange>,
    /// Files left out of the list.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub more: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileChange {
    /// Relative to the workspace.
    pub path: String,
    #[serde(flatten)]
    pub kind: ChangeKind,
    /// Lines; 0 without a diff, unless only its size left it out.
    #[serde(default)]
    pub added: usize,
    #[serde(default)]
    pub removed: usize,
    /// Hunks of a unified diff, without the lines that name the file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff: Option<String>,
    /// Why there is no diff, or what it does not say: `binary`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ChangeKind {
    Created,
    Changed,
    Deleted,
    Renamed { from: String },
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

impl Changes {
    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && self.more == 0
    }

    /// `changed 3 files  +14 −9`.
    pub fn headline(&self, unicode: bool) -> String {
        let files = self.files.len().saturating_add(self.more);
        let sum = |count: fn(&FileChange) -> usize| {
            self.files
                .iter()
                .fold(0usize, |sum, f| sum.saturating_add(count(f)))
        };
        format!(
            "changed {files} {}{}",
            if files == 1 { "file" } else { "files" },
            lines(sum(|f| f.added), sum(|f| f.removed), "  ", unicode)
        )
    }
}

impl FileChange {
    /// `src/parse.rs`, `new src/a.rs`, `deleted b`, `a → b`. A name cannot
    /// break the line or hide a part of itself.
    pub fn name(&self, unicode: bool) -> String {
        let path = one_line(&self.path, unicode);
        match &self.kind {
            ChangeKind::Created => format!("new {path}"),
            ChangeKind::Changed => path,
            ChangeKind::Deleted => format!("deleted {path}"),
            ChangeKind::Renamed { from } => {
                let arrow = if unicode { "→" } else { "->" };
                format!("{} {arrow} {path}", one_line(from, unicode))
            }
        }
    }

    /// The name with its counts after `gap`, and its note: `b  (binary)`.
    pub fn title(&self, gap: &str, unicode: bool) -> String {
        let note = match &self.note {
            Some(note) => format!("{gap}({})", one_line(note, unicode)),
            None => String::new(),
        };
        let counts = lines(self.added, self.removed, gap, unicode);
        format!("{}{counts}{note}", self.name(unicode))
    }
}

fn lines(added: usize, removed: usize, gap: &str, unicode: bool) -> String {
    if added == 0 && removed == 0 {
        return String::new();
    }
    let minus = if unicode { '−' } else { '-' };
    format!("{gap}+{added} {minus}{removed}")
}

/// `text` on one line, its hidden characters visible.
fn one_line(text: &str, unicode: bool) -> String {
    let (text, _) = visible(text, unicode);
    text.replace('\n', "\\n").replace('\t', "\\t")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, kind: ChangeKind) -> FileChange {
        FileChange {
            path: path.into(),
            kind,
            added: 2,
            removed: 1,
            diff: None,
            note: None,
        }
    }

    #[test]
    fn names_stay_on_one_line() {
        let odd = file("a\nb\u{1b}[2J\u{202e}\u{200b}", ChangeKind::Created);
        assert_eq!(odd.name(true), "new a\\nb␛[2J⟨U+202E⟩⟨U+200B⟩");
        let from = ChangeKind::Renamed { from: "x".into() };
        let mut moved = file("y", from);
        assert_eq!(moved.title(" ", true), "x → y +2 −1");
        moved.note = Some("binary".into());
        (moved.added, moved.removed) = (0, 0);
        assert_eq!(moved.title("  ", false), "x -> y  (binary)");
    }

    #[test]
    fn the_headline_counts_all_files() {
        let mut changes = Changes {
            files: vec![file("a", ChangeKind::Changed)],
            more: 0,
        };
        assert_eq!(changes.headline(true), "changed 1 file  +2 −1");
        changes.more = 4;
        assert_eq!(changes.headline(false), "changed 5 files  +2 -1");
    }

    #[test]
    fn the_form_of_the_protocol() {
        let from = ChangeKind::Renamed { from: "x".into() };
        let changes = Changes {
            files: vec![file("y", from)],
            more: 0,
        };
        let value = serde_json::to_value(&changes).unwrap();
        let expected = serde_json::json!({"files": [
            {"path": "y", "kind": "renamed", "from": "x", "added": 2, "removed": 1}
        ]});
        assert_eq!(value, expected);
        assert_eq!(serde_json::from_value::<Changes>(value).unwrap(), changes);
    }
}
