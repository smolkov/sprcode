//! A session's conversation as a stream of text for `sprcode chat`: user
//! messages, model text as it arrives, tool lines, notices.

use std::collections::{HashMap, VecDeque};

use crate::events::{CallState, SessionEvent};
use crate::tools::changes::Changes;
use crate::tools::{plural, todo};

use super::ansi::{BOLD, DIM, GREEN, RED, YELLOW, paint};
use super::events::tool_line;
use super::fences::Fences;
use super::highlight::Code;
use super::safe::terminal;

/// The files the line of a command's changes names (RFC 0065).
const CHANGED_FILES: usize = 5;

/// Turns session events into text. Questions are not shown here; the
/// chat shows them with its dialog.
#[derive(Debug, Default)]
pub struct Conversation {
    unicode: bool,
    colour: bool,
    /// Summaries of calls, by id, from their earlier events.
    summaries: HashMap<String, String>,
    /// The last text written did not end with a newline.
    mid_line: bool,
    /// Messages this client sent and whose echo is still to come.
    sent: VecDeque<String>,
    /// Code blocks of the model text, highlighted as they stream.
    fences: Fences,
}

impl Conversation {
    pub fn new(unicode: bool, colour: bool, code: Option<Code>) -> Conversation {
        Conversation {
            unicode,
            colour,
            fences: Fences::new(code),
            ..Conversation::default()
        }
    }

    /// A message this client sent: the terminal shows it already, so its
    /// `user_message` event is not shown again.
    pub fn sent(&mut self, text: &str) {
        self.sent.push_back(text.to_owned());
    }

    /// Whether the cursor is in the middle of a line of model text.
    pub fn mid_line(&self) -> bool {
        self.mid_line
    }

    /// Ends a started line, so that other output starts on its own line.
    pub fn break_line(&mut self) -> &'static str {
        if std::mem::take(&mut self.mid_line) {
            "\n"
        } else {
            ""
        }
    }

    fn paint(&self, colour: &str, text: &str) -> String {
        paint(colour, text, self.colour)
    }

    /// The text this event adds; `replay` for events from the log.
    pub fn event(&mut self, event: &SessionEvent, replay: bool) -> String {
        match event {
            SessionEvent::UserMessage { text, .. } => {
                if !replay && self.sent.front() == Some(text) {
                    self.sent.pop_front();
                    return String::new();
                }
                let prompt = self.paint(BOLD, ">");
                format!("{}{prompt} {}\n", self.break_line(), terminal(text))
            }
            SessionEvent::TextDelta { text } => {
                if text.is_empty() {
                    return String::new();
                }
                // Escape sequences are left out (RFC 0035); one cut between
                // two parts loses its ESC here and cannot act.
                let text = terminal(text);
                let text = self.fences.push(&text);
                self.wrote(&text);
                text
            }
            SessionEvent::TextDone { .. } => self.end_text(),
            SessionEvent::TurnEnd(_) => {
                // A turn cancelled in the middle of a message.
                let rest = self.fences.finish();
                self.wrote(&rest);
                rest
            }
            SessionEvent::ToolCall(call) => {
                if let Some(summary) = &call.summary {
                    self.summaries.insert(call.id.clone(), summary.clone());
                }
                // A done task list shows as its `todo_changed` line.
                if !call.state.is_final()
                    || (call.name == todo::NAME && call.state == CallState::Done)
                {
                    return String::new();
                }
                let summary = self.summaries.get(&call.id).map(String::as_str);
                let line = terminal(&tool_line(call, summary, self.unicode)).into_owned();
                let colour = match call.state {
                    CallState::Done => GREEN,
                    CallState::Error => RED,
                    _ => YELLOW,
                };
                let mut out = format!("{}{}\n", self.break_line(), self.paint(colour, &line));
                if let Some(changes) = &call.changes {
                    let line = changed_line(changes, self.unicode);
                    out.push_str(&format!("{}\n", self.paint(DIM, &terminal(&line))));
                }
                out
            }
            SessionEvent::Notice { text } => self.note(text),
            SessionEvent::Error { message } => {
                let line = format!("sprcode: error: {}", terminal(message));
                format!("{}{}\n", self.break_line(), self.paint(RED, &line))
            }
            SessionEvent::Retry {
                attempt,
                max,
                reason,
            } => self.note(&crate::events::retry_text(*attempt, *max, reason)),
            SessionEvent::ModelChanged { model, .. } => self.note(&format!("model is now {model}")),
            SessionEvent::SkillsChanged { added, removed } => {
                self.note(&crate::skills::change_text(added, removed))
            }
            SessionEvent::AgentChanged { from, agent } => {
                self.note(&terminal(&crate::agents::change_text(from, &agent.name)))
            }
            SessionEvent::Instructions { files, removed } => {
                let text = crate::context::instructions::change_text(files, removed);
                text.lines().map(|line| self.note(line)).collect()
            }
            SessionEvent::TodoChanged { items } => {
                let separator = if self.unicode { "·" } else { "-" };
                let line = terminal(&todo::change_line(items, separator)).into_owned();
                format!("{}{}\n", self.break_line(), self.paint(DIM, &line))
            }
            SessionEvent::Undone { turns, .. } => self.note(&crate::events::undone_text(*turns)),
            SessionEvent::Compacting { .. } => {
                if replay {
                    String::new()
                } else {
                    self.note("shortening the conversation")
                }
            }
            SessionEvent::Compacted {
                before_tokens,
                after_tokens,
                ..
            } => self.note(&crate::events::compacted_text(
                *before_tokens,
                *after_tokens,
            )),
            SessionEvent::Renamed { name } => self.note(&format!("session renamed to {name}")),
            SessionEvent::Ended { reason } => self.note(&format!("session ended: {reason}")),
            SessionEvent::Unknown => {
                // A newer server's event: for `sprcode`'s own clients a bug.
                tracing::warn!("unknown event from the server");
                String::new()
            }
            SessionEvent::State { .. }
            | SessionEvent::Question(_)
            | SessionEvent::QuestionClosed { .. }
            | SessionEvent::Usage { .. }
            | SessionEvent::ImagesMade { .. } => String::new(),
        }
    }

    /// Notes where the cursor is after writing model text.
    fn wrote(&mut self, text: &str) {
        if !text.is_empty() {
            self.mid_line = !text.ends_with('\n');
        }
    }

    /// The end of a message: what the fences held back, then a newline.
    fn end_text(&mut self) -> String {
        let mut out = self.fences.finish();
        self.wrote(&out);
        out.push_str(self.break_line());
        out
    }

    /// `sprcode: <text>`, dimmed.
    pub fn note(&mut self, text: &str) -> String {
        let line = format!("sprcode: {}", terminal(text));
        format!("{}{}\n", self.break_line(), self.paint(DIM, &line))
    }
}

/// `  changed src/parse.rs +2 −2, new src/a.rs +9 −0, 1 more file`.
fn changed_line(changes: &Changes, unicode: bool) -> String {
    let mut parts: Vec<String> = changes
        .files
        .iter()
        .take(CHANGED_FILES)
        .map(|f| f.title(" ", unicode))
        .collect();
    let named = parts.len();
    let more = changes.files.len().saturating_add(changes.more) - named;
    if more > 0 {
        parts.push(plural(more, "more file", "more files"));
    }
    format!("  changed {}", parts.join(", "))
}
