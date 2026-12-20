//! The conversation of a session.

use std::collections::HashMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use serde_json::Value;

use crate::config::HistorySettings;
use crate::provider::{Block, Message, Role};
use crate::tools::group;
use crate::tools::todo::{self, Task};

/// The result given to tool calls that a stopped server left without one.
pub const INTERRUPTED: &str = "not run or interrupted: the server stopped during this turn";

/// One change of a session's history, as saved in its file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "record", rename_all = "snake_case")]
pub enum Record {
    Message(Message),
    /// The whole output of a call whose result for the model was cut.
    Full {
        call_id: String,
        text: String,
    },
    /// Allow rules added to the session (`allow_always`), as text.
    Rules {
        rules: Vec<String>,
    },
    /// The conversation was shortened (RFC 0062); the last one counts.
    Compacted(Compaction),
}

/// What the model gets in place of the messages before `first_kept`
/// (RFC 0062): one head, then the kept messages.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Compaction {
    /// The number of the first message sent after the head, from 0.
    pub first_kept: usize,
    /// The text of the head: the fixed line, the summary and the parts
    /// made by `sprcode`.
    pub head: String,
    /// The message of the turn that ran, when it lies before the cut: its
    /// blocks end the head.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keeps_message: Option<usize>,
    /// Seconds since 1970; `0` when not known.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub at: u64,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

impl Compaction {
    /// How many messages of the history are no longer sent.
    pub fn left_out(&self) -> usize {
        self.first_kept
            .saturating_sub(usize::from(self.keeps_message.is_some()))
    }
}

/// Whether the history may be cut before message `at`: before an answer,
/// or before a user message with text and without tool results, so that a
/// tool call is never parted from its result.
pub fn is_cut(messages: &[Message], at: usize) -> bool {
    if at == 0 {
        return false;
    }
    let Some(message) = messages.get(at) else {
        return false;
    };
    message.role == Role::Assistant || is_user_text(message)
}

/// A message the user wrote: text, and no tool results.
pub fn is_user_text(message: &Message) -> bool {
    message.role == Role::User
        && message
            .content
            .iter()
            .any(|b| matches!(b, Block::Text { .. }))
        && !message
            .content
            .iter()
            .any(|b| matches!(b, Block::ToolResult { .. }))
}

/// Puts the head in front of `kept`: into its first message when that is
/// a user message, else as a message of its own.
pub fn with_head(mut kept: Vec<Message>, head: Vec<Block>) -> Vec<Message> {
    if head.is_empty() {
        return kept;
    }
    match kept.first_mut() {
        Some(first) if first.role == Role::User => {
            let rest = std::mem::take(&mut first.content);
            first.content = head;
            first.content.extend(rest);
        }
        _ => kept.insert(
            0,
            Message {
                role: Role::User,
                content: head,
            },
        ),
    }
    kept
}

/// Receives every change of the history as it happens.
pub type Journal = Arc<dyn Fn(Record) + Send + Sync>;

/// The messages sent to the model, and the full output of tool calls whose
/// result for the model was cut.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct History {
    messages: Vec<Message>,
    full: HashMap<String, String>,
    /// The last compaction (RFC 0062); `None` sends the whole history.
    compaction: Option<Compaction>,
    /// How many compactions the history has had.
    compactions: u32,
}

impl History {
    pub fn messages(&self) -> &[Message] {
        &self.messages
    }

    /// The whole output of a tool call, for display.
    pub fn full_output(&self, call_id: &str) -> Option<&str> {
        self.full.get(call_id).map(String::as_str).or_else(|| {
            self.messages
                .iter()
                .flat_map(|m| &m.content)
                .find_map(|b| match b {
                    Block::ToolResult {
                        call_id: id,
                        content,
                        ..
                    } if id == call_id => Some(content.as_str()),
                    _ => None,
                })
        })
    }

    /// The compaction in use, if any.
    pub fn compaction(&self) -> Option<&Compaction> {
        self.compaction.as_ref()
    }

    /// How many compactions the history has had.
    pub fn compactions(&self) -> u32 {
        self.compactions
    }

    /// Takes a compaction; one whose numbers do not fit the history is
    /// refused with the reason.
    pub fn set_compaction(&mut self, compaction: Compaction) -> Result<(), String> {
        let len = self.messages.len();
        if !is_cut(&self.messages, compaction.first_kept) {
            return Err(format!(
                "message {} of {len} is no place to cut",
                compaction.first_kept
            ));
        }
        if let Some(k) = compaction.keeps_message {
            let fits = k < compaction.first_kept && self.messages.get(k).is_some_and(is_user_text);
            if !fits {
                return Err(format!("message {k} is not a message of the user"));
            }
        }
        self.compaction = Some(compaction);
        self.compactions += 1;
        Ok(())
    }

    /// The head that stands for the messages before the cut: its text, then
    /// the blocks of the kept message of the turn.
    pub fn head_blocks(&self) -> Vec<Block> {
        let Some(c) = &self.compaction else {
            return Vec::new();
        };
        let mut blocks = vec![Block::Text {
            text: c.head.clone(),
        }];
        if let Some(message) = c.keeps_message.and_then(|k| self.messages.get(k)) {
            blocks.extend(message.content.iter().cloned());
        }
        blocks
    }

    pub fn push(&mut self, role: Role, content: Vec<Block>) {
        if !content.is_empty() {
            self.messages.push(Message { role, content });
        }
    }

    /// Keeps the full output of a call when it differs from what the model
    /// got; returns whether it was kept.
    pub fn keep_full(&mut self, call_id: &str, model_text: &str, full: String) -> bool {
        if full == model_text {
            return false;
        }
        self.full.insert(call_id.to_owned(), full);
        true
    }

    /// The messages as the next request sends them: the head of the last
    /// compaction in place of the messages before its cut (RFC 0062), and
    /// old tool results replaced with placeholders, in steps (RFC 0008,
    /// RFC 0028). The history itself keeps every message and result.
    pub fn for_request(&self, settings: &HistorySettings) -> Vec<Message> {
        let mut messages = self.trimmed(settings);
        let Some(c) = &self.compaction else {
            return messages;
        };
        let kept = messages.split_off(c.first_kept.min(messages.len()));
        with_head(kept, self.head_blocks())
    }

    /// The first message after the cut, or 0.
    pub fn first_kept(&self) -> usize {
        self.compaction.as_ref().map_or(0, |c| c.first_kept)
    }

    /// All messages with old tool results as placeholders, and pointers to
    /// calls that are trimmed or before the cut rewritten; without the
    /// head.
    pub fn trimmed(&self, settings: &HistorySettings) -> Vec<Message> {
        let calls = Calls::of(&self.messages, settings);
        let line = calls.trim_line(settings);
        let first_kept = self.first_kept();
        let mut messages = self.messages.clone();
        if line == 0 && first_kept == 0 {
            return messages;
        }
        for message in &mut messages {
            for block in &mut message.content {
                let Block::ToolResult {
                    call_id,
                    content,
                    is_error,
                } = block
                else {
                    continue;
                };
                let Some(call) = calls.by_id.get(call_id.as_str()) else {
                    continue;
                };
                if call.exchange < line && call.trimmable {
                    *content = placeholder(call, content, *is_error);
                } else if let Some(earlier) = unchanged_target(content)
                    && calls.by_id.get(earlier).is_some_and(|e| {
                        (e.exchange < line && e.trimmable) || e.message < first_kept
                    })
                {
                    *content = format!(
                        "[unchanged since your read_file call {earlier}, which was trimmed; \
                         call the tool again if you need it]"
                    );
                }
            }
        }
        messages
    }

    /// The id of an earlier `read_file` call with the same arguments and
    /// the same result `text`, whose result the next request still sends
    /// whole (RFC 0028, "Reading an unchanged file again").
    pub fn unchanged_read(
        &self,
        arguments: &Value,
        text: &str,
        settings: &HistorySettings,
    ) -> Option<String> {
        let wanted = read_key(arguments)?;
        let calls = Calls::of(&self.messages, settings);
        let line = calls.trim_line(settings);
        let first_kept = self.first_kept();
        let mut found = None;
        for block in self.messages.iter().flat_map(|m| &m.content) {
            let Block::ToolResult {
                call_id,
                content,
                is_error: false,
            } = block
            else {
                continue;
            };
            let Some(call) = calls.by_id.get(call_id.as_str()) else {
                continue;
            };
            if call.name == "read_file"
                && read_key(call.arguments) == Some(wanted.clone())
                && content == text
                && !(call.exchange < line && call.trimmable)
                && call.message >= first_kept
            {
                found = Some(call_id.clone());
            }
        }
        found
    }

    /// The model's task list: that of the last `todo` call that worked.
    pub fn tasks(&self) -> Vec<Task> {
        let worked = |at: usize, id: &str| {
            self.messages.get(at + 1).is_some_and(|next| {
                next.content.iter().any(|b| {
                    matches!(b, Block::ToolResult { call_id, is_error: false, .. } if call_id == id)
                })
            })
        };
        self.messages
            .iter()
            .enumerate()
            .rev()
            .flat_map(|(at, m)| m.content.iter().rev().map(move |b| (at, b)))
            .find_map(|(at, block)| match block {
                Block::ToolCall {
                    id,
                    name,
                    arguments,
                    ..
                } if name == todo::NAME && worked(at, id) => todo::check(arguments).ok(),
                _ => None,
            })
            .unwrap_or_default()
    }

    /// Results for the tool calls of the last message if they have none:
    /// a server that stopped during a turn leaves them so.
    pub fn missing_results(&self) -> Vec<Block> {
        let Some(last) = self.messages.last() else {
            return Vec::new();
        };
        if last.role != Role::Assistant {
            return Vec::new();
        }
        last.content
            .iter()
            .filter_map(|b| match b {
                Block::ToolCall { id, .. } => Some(Block::ToolResult {
                    call_id: id.clone(),
                    content: INTERRUPTED.to_owned(),
                    is_error: true,
                }),
                _ => None,
            })
            .collect()
    }
}

/// The start of the result of a repeated read of an unchanged file.
const UNCHANGED: &str = "unchanged since your read_file call ";
const UNCHANGED_END: &str = "; the content above is current";

/// The result of a repeated read of an unchanged file: a pointer to the
/// earlier call.
pub fn unchanged_result(earlier: &str) -> String {
    format!("{UNCHANGED}{earlier}{UNCHANGED_END}")
}

/// The call an unchanged-read result points to.
fn unchanged_target(content: &str) -> Option<&str> {
    content.strip_prefix(UNCHANGED)?.strip_suffix(UNCHANGED_END)
}

/// `read_file` arguments with their defaults, to compare two calls.
fn read_key(arguments: &Value) -> Option<(String, u64, u64)> {
    let path = arguments.get("path")?.as_str()?.to_owned();
    let offset = arguments.get("offset").map_or(Some(1), Value::as_u64)?;
    let limit = arguments.get("limit").map_or(Some(2000), Value::as_u64)?;
    Some((path, offset, limit))
}

/// A tool call of the history, for trimming.
struct CallInfo<'a> {
    name: &'a str,
    arguments: &'a Value,
    /// Which answer with tool calls it belongs to, counted from 0.
    exchange: usize,
    /// The number of the message with the call.
    message: usize,
    /// Its result is larger than `min_chars`.
    trimmable: bool,
    /// Characters of its result.
    chars: usize,
}

struct Calls<'a> {
    by_id: HashMap<&'a str, CallInfo<'a>>,
    /// Number of answers with tool calls.
    exchanges: usize,
}

impl<'a> Calls<'a> {
    fn of(messages: &'a [Message], settings: &HistorySettings) -> Calls<'a> {
        let mut by_id = HashMap::new();
        let mut exchanges = 0;
        for (at, message) in messages.iter().enumerate() {
            let mut has_calls = false;
            for block in &message.content {
                match block {
                    Block::ToolCall {
                        id,
                        name,
                        arguments,
                        ..
                    } => {
                        has_calls = true;
                        by_id.insert(
                            id.as_str(),
                            CallInfo {
                                name,
                                arguments,
                                exchange: exchanges,
                                message: at,
                                trimmable: false,
                                chars: 0,
                            },
                        );
                    }
                    Block::ToolResult {
                        call_id, content, ..
                    } => {
                        if let Some(call) = by_id.get_mut(call_id.as_str()) {
                            call.chars = content.chars().count();
                            // A pointer to an earlier read is rewritten,
                            // not trimmed.
                            call.trimmable = call.chars > settings.min_chars
                                && unchanged_target(content).is_none();
                        }
                    }
                    Block::Text { .. } | Block::Image(_) => {}
                }
            }
            if has_calls {
                exchanges += 1;
            }
        }
        Calls { by_id, exchanges }
    }

    /// The first answer whose results are sent whole: results of earlier
    /// answers are trimmed. The line moves only when the results not yet
    /// trimmed pass `trim_after`, and then to `keep_results` answers before
    /// the newest (see [`keep_from`]); so it stays put between steps and the request keeps its
    /// start for the prompt cache. It is replayed from the history alone,
    /// so a resumed session trims the same results.
    fn trim_line(&self, settings: &HistorySettings) -> usize {
        if !settings.trim_results {
            return 0;
        }
        let mut sizes = vec![0usize; self.exchanges];
        for call in self.by_id.values() {
            if call.trimmable
                && let Some(size) = sizes.get_mut(call.exchange)
            {
                *size += call.chars;
            }
        }
        let mut line = 0;
        let mut untrimmed = 0usize;
        for (k, size) in sizes.iter().enumerate() {
            untrimmed += size;
            if untrimmed > settings.trim_after {
                let new = keep_from(&sizes, line, k + 1, settings);
                if new > line {
                    let cut: usize = sizes.get(line..new).unwrap_or_default().iter().sum();
                    untrimmed = untrimmed.saturating_sub(cut);
                    line = new;
                }
            }
        }
        line
    }
}

/// The first of the answers `line..end` that stays whole: the newest
/// `keep_results`. With the default, those beyond the newest two only while
/// all fit into half of `trim_after`: otherwise large results would pass it
/// at once again, and a small window.
fn keep_from(sizes: &[usize], line: usize, end: usize, settings: &HistorySettings) -> usize {
    let oldest = end.saturating_sub(settings.keep_results).max(line);
    if !settings.fit_results {
        return oldest;
    }
    let mut chars = 0usize;
    let mut first = end;
    for (kept, size) in sizes
        .get(oldest..end)
        .unwrap_or_default()
        .iter()
        .rev()
        .enumerate()
    {
        chars = chars.saturating_add(*size);
        if kept >= 2 && chars > settings.trim_after / 2 {
            break;
        }
        first = first.saturating_sub(1);
    }
    first
}

/// What the model gets instead of an old result.
fn placeholder(call: &CallInfo<'_>, content: &str, is_error: bool) -> String {
    let error = if is_error { "an error" } else { "not an error" };
    format!(
        "[trimmed {}: {} characters, {error}; call the tool again if you need it]",
        call_text(call.name, call.arguments),
        group(content.chars().count())
    )
}

/// `read_file src/a.rs offset 1 limit 2000`: the tool, its main argument,
/// then the others as `key value`, each cut to 80 characters.
fn call_text(name: &str, arguments: &Value) -> String {
    const MAIN: [&str; 3] = ["path", "command", "pattern"];
    let value = |v: &Value| {
        let text = match v {
            Value::String(s) => s.split_whitespace().collect::<Vec<_>>().join(" "),
            other => other.to_string(),
        };
        if text.chars().count() > 80 {
            format!("{}…", text.chars().take(80).collect::<String>())
        } else {
            text
        }
    };
    let mut out = name.to_owned();
    let Value::Object(map) = arguments else {
        return out;
    };
    let main = MAIN.iter().find_map(|k| map.get(*k).map(|v| (*k, v)));
    if let Some((_, v)) = main {
        out.push(' ');
        out.push_str(&value(v));
    }
    for (key, v) in map {
        if main.is_some_and(|(k, _)| k == key) {
            continue;
        }
        out.push_str(&format!(" {key} {}", value(v)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn settings(keep: usize, after: usize) -> HistorySettings {
        HistorySettings {
            trim_results: true,
            keep_results: keep,
            fit_results: false,
            min_chars: 10,
            trim_after: after,
            fit_window: false,
            ..HistorySettings::default()
        }
    }

    /// A history of `results.len()` answers with one `read_file` call each.
    fn history(results: &[&str]) -> History {
        let mut h = History::default();
        h.push(
            Role::User,
            vec![Block::Text {
                text: "task".into(),
            }],
        );
        for (i, result) in results.iter().enumerate() {
            let id = format!("c{i}");
            h.push(
                Role::Assistant,
                vec![Block::ToolCall {
                    id: id.clone(),
                    name: "read_file".into(),
                    arguments: json!({"path": format!("f{i}.rs"), "limit": 50}),
                    signature: None,
                }],
            );
            h.push(
                Role::User,
                vec![Block::ToolResult {
                    call_id: id,
                    content: (*result).to_owned(),
                    is_error: i == 0,
                }],
            );
        }
        h
    }

    fn contents(messages: &[Message]) -> Vec<String> {
        messages
            .iter()
            .flat_map(|m| &m.content)
            .filter_map(|b| match b {
                Block::ToolResult { content, .. } => Some(content.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn nothing_is_trimmed_below_trim_after() {
        let big = "x".repeat(100);
        let h = history(&[&big, &big, &big]);
        assert_eq!(h.for_request(&settings(1, 1_000)), h.messages());
    }

    #[test]
    fn trimming_happens_in_steps() {
        let big = "x".repeat(100);
        let s = settings(1, 250);
        // 100 + 100 = 200: not yet.
        let two = history(&[&big, &big]);
        assert_eq!(two.for_request(&s), two.messages());
        // 300 > 250: all but the newest answer are trimmed.
        let three = history(&[&big, &big, &big]);
        let sent = contents(&three.for_request(&s));
        assert_eq!(
            sent[0],
            "[trimmed read_file f0.rs limit 50: 100 characters, an error; call the tool again if you need it]"
        );
        assert!(
            sent[1].starts_with("[trimmed read_file f1.rs limit 50: 100 characters, not an error")
        );
        assert_eq!(sent[2], big);
        // The line stays while the untrimmed part (100 + 100) is below
        // trim_after: the start of the request does not change.
        let four = history(&[&big, &big, &big, &big]);
        let sent4 = contents(&four.for_request(&s));
        assert_eq!(sent4[..2], sent[..2]);
        assert_eq!(sent4[2], big);
        assert_eq!(sent4[3], big);
        // The next step moves it again.
        let five = history(&[&big, &big, &big, &big, &big]);
        let sent5 = contents(&five.for_request(&s));
        assert!(sent5[3].starts_with("[trimmed"));
        assert_eq!(sent5[4], big);
        // The history keeps everything.
        assert!(contents(five.messages()).iter().all(|c| *c == big));
    }

    /// The default keeps many small answers, but of large ones only what
    /// fits into half of `trim_after`, and two at least.
    #[test]
    fn the_default_keeps_what_fits() {
        let whole = |sizes: &[usize], s: &HistorySettings| {
            let texts: Vec<String> = sizes.iter().map(|n| "x".repeat(*n)).collect();
            let texts: Vec<&str> = texts.iter().map(String::as_str).collect();
            contents(&history(&texts).for_request(s))
                .iter()
                .filter(|c| !c.starts_with("[trimmed"))
                .count()
        };
        let fits = HistorySettings {
            fit_results: true,
            ..settings(20, 1_000)
        };
        // 11 × 100 > 1 000: five fit into 500.
        assert_eq!(whole(&[100; 11], &fits), 5);
        // A large one goes, the small ones after it stay.
        let mut sizes = vec![900];
        sizes.extend([20; 22]);
        assert_eq!(whole(&sizes, &fits), 22);
        // 700 + 21 × 30 > 1 300: the newest 20 are 600, which fits.
        let wide = HistorySettings {
            trim_after: 1_300,
            ..fits
        };
        let mut sizes = vec![700];
        sizes.extend([30; 21]);
        assert_eq!(whole(&sizes, &wide), 20);
        // Two stay, however large.
        assert_eq!(whole(&[900; 4], &fits), 2);
        // A value that is set is used as written.
        assert_eq!(whole(&[900; 22], &settings(20, 1_000)), 20);
    }

    #[test]
    fn small_results_and_switched_off() {
        let big = "x".repeat(100);
        let h = history(&["small", &big, &big, &big]);
        let sent = contents(&h.for_request(&settings(1, 150)));
        assert_eq!(sent[0], "small");
        assert!(sent[1].starts_with("[trimmed"));
        let off = HistorySettings {
            trim_results: false,
            ..settings(1, 150)
        };
        assert_eq!(h.for_request(&off), h.messages());
    }

    #[test]
    fn unchanged_reads() {
        let text = "     1→fn main() {}".repeat(3);
        let mut h = history(&["x", &text]);
        let s = settings(1, 1_000_000);
        let args = json!({"path": "f1.rs", "limit": 50});
        assert_eq!(h.unchanged_read(&args, &text, &s), Some("c1".into()));
        // Other arguments, other text, or defaults spelled out.
        assert_eq!(h.unchanged_read(&json!({"path": "f1.rs"}), &text, &s), None);
        assert_eq!(h.unchanged_read(&args, "changed", &s), None);
        assert_eq!(
            h.unchanged_read(
                &json!({"path": "f1.rs", "offset": 1, "limit": 50}),
                &text,
                &s
            ),
            Some("c1".into())
        );
        // Once the earlier result is trimmed, the content is read again,
        // and an older pointer to it says so.
        h.push(
            Role::Assistant,
            vec![Block::ToolCall {
                id: "c2".into(),
                name: "read_file".into(),
                arguments: args.clone(),
                signature: None,
            }],
        );
        h.push(
            Role::User,
            vec![Block::ToolResult {
                call_id: "c2".into(),
                content: unchanged_result("c1"),
                is_error: false,
            }],
        );
        let big = "y".repeat(500);
        let mut more = h.clone();
        for i in 3..6 {
            let id = format!("c{i}");
            more.push(
                Role::Assistant,
                vec![Block::ToolCall {
                    id: id.clone(),
                    name: "list_files".into(),
                    arguments: json!({}),
                    signature: None,
                }],
            );
            more.push(
                Role::User,
                vec![Block::ToolResult {
                    call_id: id,
                    content: big.clone(),
                    is_error: false,
                }],
            );
        }
        let s = settings(1, 600);
        assert_eq!(more.unchanged_read(&args, &text, &s), None);
        let sent = contents(&more.for_request(&s));
        assert_eq!(
            sent[2],
            "[unchanged since your read_file call c1, which was trimmed; call the tool again if you need it]"
        );
    }

    #[test]
    fn call_texts() {
        assert_eq!(
            call_text(
                "run_command",
                &json!({"timeout_s": 5, "command": "cargo  test\nparse"})
            ),
            "run_command cargo test parse timeout_s 5"
        );
        let long = "a".repeat(100);
        assert_eq!(
            call_text("search_files", &json!({"pattern": long})),
            format!("search_files {}…", "a".repeat(80))
        );
        assert_eq!(call_text("list_files", &json!({})), "list_files");
    }
}
