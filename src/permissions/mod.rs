//! Permission checks for tool calls (see `spec/config-permissions.md`):
//! the workspace boundary, rules, command splitting and session rules.

mod check;
mod command_pattern;
mod host_pattern;
pub mod listing;
mod path_pattern;
pub mod saved;
mod session;
pub mod shell;
mod workspace;

#[cfg(test)]
mod saved_tests;
#[cfg(test)]
mod tests;

pub use check::{Checker, CommandDecision, Decision, PartDecision, Reason, RedirectDecision};
pub use command_pattern::CommandPattern;
pub use host_pattern::HostPattern;
pub use path_pattern::{PathInfo, PathPattern, below, literal};
pub use saved::{SavedRules, Scope};
pub use session::{Proposal, SessionRules, command_proposals, move_proposals, path_proposals};
pub use workspace::{Area, Resolved, Workspace, resolve_path};
