//! Undo in the protocol (RFC 0045; see `spec/protocol.md`).

use serde::{Deserialize, Serialize};

/// What going back would do. Paths are as the tools show them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UndoPlan {
    /// Names the plan in `undo_apply`.
    pub id: String,
    pub turns: u64,
    /// The message of the first turn undone.
    pub message: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub put_back: Vec<String>,
    /// Files created in those turns.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub delete: Vec<String>,
    /// `new → old`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub move_back: Vec<String>,
    /// Files that only commands changed (RFC 0066), by command.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub by_commands: Vec<UndoByCommand>,
    /// Someone changed these since; undoing loses that.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changed_later: Vec<String>,
    /// These cannot be put back.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lost: Vec<UndoFailure>,
    /// Commands that ran and whose effects stay, some with the reason in
    /// parentheses.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commands: Vec<String>,
    /// Background commands that are stopped.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stopped: Vec<String>,
    /// The answer to `undo_apply`: something changed since the plan it
    /// named, nothing was done, and this is the new one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stale: bool,
}

/// What undo does to the files a command changed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UndoByCommand {
    pub command: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub put_back: Vec<String>,
    /// Files the command created.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub delete: Vec<String>,
}

/// A path that was not put back, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UndoFailure {
    pub path: String,
    pub why: String,
}
