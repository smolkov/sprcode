//! Shortening the conversation near the context window (RFC 0062; see
//! `spec/context.md`, "History size").
//!
//! The history is cut at one place; the model gets a head in place of the
//! messages before it: a fixed line, a summary the model wrote, and parts
//! `sprcode` makes from the history itself. The history keeps everything.

use std::collections::HashMap;

use futures_util::StreamExt;
use tokio_util::sync::CancellationToken;

use super::Runner;
use super::history::{Compaction, Record, is_cut, is_user_text, with_head};
use super::run::Budget;
use crate::events::{CompactReason, EventSink, SessionEvent, State, UsagePurpose};
use crate::provider::{Block, Event, Message, Provider, Request, Role, ToolSpec};
use crate::tools::todo::{Task, TaskState};

/// What the summary request asks for.
const PROMPT: &str = include_str!("compact.md");

/// The first line of every head.
pub const FIXED_LINE: &str = "[sprcode: this conversation was shortened. The summary below was \
     written by a model from the earlier messages and may be wrong or incomplete. The parts \
     after it were taken from the history as they are. Read files again before you edit them.]";

/// What stands for the oldest messages when a summary request leaves them
/// out and there is no head yet.
const LEFT_OUT_NOTE: &str = "[sprcode: the oldest messages of the conversation are left out here]";

/// What a summary request sends for a tool result that does not fit.
const LEFT_OUT_RESULT: &str = "[result left out for the summary]";

/// Estimates count a quarter of the characters, and this per image.
const CHARS_PER_TOKEN: u64 = 4;
const IMAGE_TOKENS: u64 = 1_500;
/// The summary is at most this, and at most 1/8 of the window.
const SUMMARY_TOKENS: u64 = 4_096;
/// Each of the user's messages in the head is cut to this.
const USER_MESSAGE_CHARS: usize = 2_000;
/// The newest changed files in the head.
const FILES: usize = 100;
/// The tools whose successful calls change files, and the arguments that
/// name them.
const FILE_TOOLS: [(&str, &[&str]); 4] = [
    ("edit_file", &["path"]),
    ("write_file", &["path"]),
    ("move_file", &["from", "to"]),
    ("delete_file", &["path"]),
];

/// The size of the last request as the provider counted it.
#[derive(Debug, Clone)]
pub(super) struct Counted {
    /// Input and output tokens.
    tokens: u64,
    /// The estimate of the same request and answer, to add what came since.
    estimate: u64,
    /// `provider/model`: another model counts otherwise.
    model: String,
}

impl Counted {
    pub(super) fn new(tokens: u64, estimate: u64, model: String) -> Counted {
        Counted {
            tokens,
            estimate,
            model,
        }
    }
}

/// Why a compaction did not happen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Failure {
    /// There is nothing before the newest exchange to shorten.
    Nothing,
    Cancelled,
    Failed(String),
}

impl Failure {
    /// The text for the user.
    pub(super) fn text(&self) -> String {
        match self {
            Failure::Nothing => "nothing to shorten yet".to_owned(),
            Failure::Cancelled => "cancelled".to_owned(),
            Failure::Failed(e) => e.clone(),
        }
    }
}

fn count(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

fn chars(text: &str) -> u64 {
    count(text.chars().count())
}

/// The estimated tokens of messages: a quarter of their characters, and
/// [`IMAGE_TOKENS`] per image.
pub fn tokens_of(messages: &[Message]) -> u64 {
    messages.iter().map(message_tokens).sum()
}

fn message_tokens(message: &Message) -> u64 {
    let mut text = 0u64;
    let mut images = 0u64;
    for block in &message.content {
        match block {
            Block::Text { text: t } => text += chars(t),
            Block::ToolCall {
                name, arguments, ..
            } => text += chars(name) + chars(&arguments.to_string()),
            Block::ToolResult { content, .. } => text += chars(content),
            Block::Image(_) => images += 1,
        }
    }
    text / CHARS_PER_TOKEN + images * IMAGE_TOKENS
}

/// The estimated tokens of a request.
pub fn estimate(system: &str, tools: &[ToolSpec], messages: &[Message]) -> u64 {
    let fixed: u64 = chars(system)
        + tools
            .iter()
            .map(|t| chars(&t.name) + chars(&t.description) + chars(&t.input_schema.to_string()))
            .sum::<u64>();
    fixed / CHARS_PER_TOKEN + tokens_of(messages)
}

/// Where compaction starts: the lower of `percent` of the window and the
/// window minus the output, but not below half of it.
pub fn threshold(window: u64, max_output: Option<u64>, percent: usize) -> u64 {
    let at = window.saturating_mul(count(percent)) / 100;
    let room = max_output.map_or(at, |m| window.saturating_sub(m));
    at.min(room).max(window / 2)
}

/// The most tokens of a summary.
pub fn summary_tokens(window: u64) -> u64 {
    SUMMARY_TOKENS.min(window / 8).max(1)
}

/// Where to cut `messages` (as sent, without a head): after `min_from`, and
/// before the newest answer at the latest; earlier while the kept messages
/// stay within `keep` tokens. `None` when there is nothing to cut.
pub fn find_cut(messages: &[Message], min_from: usize, keep: u64) -> Option<usize> {
    let last_answer = messages.iter().rposition(|m| m.role == Role::Assistant)?;
    let mut size: u64 = messages.get(last_answer + 1..).map_or(0, tokens_of);
    let mut best = None;
    for at in (min_from + 1..=last_answer).rev() {
        size += messages.get(at).map_or(0, message_tokens);
        if !is_cut(messages, at) {
            continue;
        }
        if best.is_some() && size > keep {
            break;
        }
        best = Some(at);
    }
    best
}

/// The user's words in a message, without the notes `sprcode` adds.
fn user_words(message: &Message) -> String {
    message
        .content
        .iter()
        .filter_map(|b| match b {
            Block::Text { text } if !text.starts_with("[sprcode:") => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// `text` cut to `most` characters, with `…` when cut.
fn cut_text(text: &str, most: usize) -> String {
    if text.chars().count() <= most {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(most).collect();
    out.push('…');
    out
}

/// The `<user_messages>` part: the user's messages before the cut, word for
/// word; the newest first within a tenth of the window, each cut to
/// [`USER_MESSAGE_CHARS`]. Shown oldest first.
fn user_messages(
    messages: &[Message],
    first_kept: usize,
    keeps: Option<usize>,
    window: u64,
) -> String {
    let budget = usize::try_from(window / 10 * CHARS_PER_TOKEN).unwrap_or(usize::MAX);
    let all: Vec<String> = messages
        .iter()
        .take(first_kept)
        .enumerate()
        .filter(|(at, m)| Some(*at) != keeps && is_user_text(m))
        .map(|(_, m)| user_words(m))
        .filter(|t| !t.trim().is_empty())
        .collect();
    let mut used = 0usize;
    let mut chosen = Vec::new();
    for text in all.iter().rev() {
        let text = cut_text(text, USER_MESSAGE_CHARS);
        let size = text.chars().count();
        if used + size > budget {
            break;
        }
        used += size;
        chosen.push(text);
    }
    let left_out = all.len() - chosen.len();
    if chosen.is_empty() && left_out == 0 {
        return String::new();
    }
    let mut out = String::from("<user_messages>\n");
    if left_out > 0 {
        let what = if left_out == 1 { "message" } else { "messages" };
        out.push_str(&format!("[{left_out} earlier {what} left out]\n"));
    }
    for text in chosen.iter().rev() {
        out.push_str("<message>\n");
        out.push_str(text);
        out.push_str("\n</message>\n");
    }
    out.push_str("</user_messages>");
    out
}

/// The paths of successful edits, writes, moves and deletes, the newest
/// [`FILES`], in the order of their last change.
pub fn changed_files(messages: &[Message]) -> (Vec<String>, usize) {
    let mut calls: HashMap<&str, Vec<String>> = HashMap::new();
    let mut files: Vec<String> = Vec::new();
    for block in messages.iter().flat_map(|m| &m.content) {
        match block {
            Block::ToolCall {
                id,
                name,
                arguments,
                ..
            } => {
                let Some((_, keys)) = FILE_TOOLS.iter().find(|(n, _)| n == name) else {
                    continue;
                };
                let paths = keys
                    .iter()
                    .filter_map(|k| arguments.get(*k)?.as_str().map(str::to_owned))
                    .collect();
                calls.insert(id.as_str(), paths);
            }
            Block::ToolResult {
                call_id,
                is_error: false,
                ..
            } => {
                for path in calls.remove(call_id.as_str()).unwrap_or_default() {
                    files.retain(|f| *f != path);
                    files.push(path);
                }
            }
            _ => {}
        }
    }
    let left_out = files.len().saturating_sub(FILES);
    (files.split_off(left_out), left_out)
}

fn files_part(messages: &[Message]) -> String {
    let (files, left_out) = changed_files(messages);
    if files.is_empty() {
        return String::new();
    }
    let mut out = String::from("<files_changed>\n");
    if left_out > 0 {
        out.push_str(&format!("[{left_out} earlier paths left out]\n"));
    }
    for file in files {
        out.push_str(&file);
        out.push('\n');
    }
    out.push_str("</files_changed>");
    out
}

fn todo_part(tasks: &[Task]) -> String {
    if tasks.is_empty() {
        return String::new();
    }
    let mut out = String::from("<todo>\n");
    for task in tasks {
        let mark = match task.state {
            TaskState::Done => "[x]",
            TaskState::Active => "[>]",
            TaskState::Pending => "[ ]",
        };
        out.push_str(&format!("{mark} {}\n", task.text));
    }
    out.push_str("</todo>");
    out
}

fn background_part(jobs: &[(String, String)]) -> String {
    if jobs.is_empty() {
        return String::new();
    }
    let mut out = String::from("<background_commands>\n");
    for (id, command) in jobs {
        out.push_str(&format!("{id}: {command}\n"));
    }
    out.push_str("</background_commands>");
    out
}

/// What goes into a head.
pub struct HeadParts<'a> {
    pub summary: &'a str,
    pub messages: &'a [Message],
    pub first_kept: usize,
    pub keeps_message: Option<usize>,
    pub tasks: &'a [Task],
    pub background: &'a [(String, String)],
    pub window: u64,
}

/// The text of a head, its parts in order; empty parts are left out.
pub fn head(parts: &HeadParts<'_>) -> String {
    let summary = format!("<summary>\n{}\n</summary>", parts.summary.trim());
    let sections = [
        FIXED_LINE.to_owned(),
        summary,
        user_messages(
            parts.messages,
            parts.first_kept,
            parts.keeps_message,
            parts.window,
        ),
        files_part(parts.messages.get(..parts.first_kept).unwrap_or_default()),
        todo_part(parts.tasks),
        background_part(parts.background),
    ];
    sections
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// Adds the request for the summary to the end of `messages`.
fn ask_for_summary(messages: &mut Vec<Message>, hint: Option<&str>) {
    let mut text = PROMPT.trim_end().to_owned();
    if let Some(hint) = hint.map(str::trim).filter(|h| !h.is_empty()) {
        text.push_str(&format!("\n\n[The user adds for this summary: {hint}]"));
    }
    let block = Block::Text { text };
    match messages.last_mut() {
        Some(last) if last.role == Role::User => last.content.push(block),
        _ => messages.push(Message {
            role: Role::User,
            content: vec![block],
        }),
    }
}

/// The messages for a summary request that must be smaller: tool results
/// before the newest answer left out, then the oldest messages until the
/// estimate is at most `target`. The head is never left out.
fn shrunk(
    mut trimmed: Vec<Message>,
    first: usize,
    head: &[Block],
    fixed: u64,
    target: u64,
) -> Vec<Message> {
    let last_answer = trimmed
        .iter()
        .rposition(|m| m.role == Role::Assistant)
        .unwrap_or(0);
    for message in trimmed.iter_mut().take(last_answer) {
        for block in &mut message.content {
            if let Block::ToolResult { content, .. } = block
                && content.len() > LEFT_OUT_RESULT.len()
            {
                LEFT_OUT_RESULT.clone_into(content);
            }
        }
    }
    let head_tokens = tokens_of(&[Message {
        role: Role::User,
        content: head.to_vec(),
    }]);
    let mut from = first;
    let mut size = trimmed.get(from..).map_or(0, tokens_of);
    while fixed + head_tokens + size > target {
        let Some(next) = (from + 1..last_answer).find(|&at| is_cut(&trimmed, at)) else {
            break;
        };
        size = size.saturating_sub(trimmed.get(from..next).map_or(0, tokens_of));
        from = next;
    }
    let kept = trimmed.split_off(from.min(trimmed.len()));
    let head = if !head.is_empty() {
        head.to_vec()
    } else if from > 0 {
        vec![Block::Text {
            text: LEFT_OUT_NOTE.to_owned(),
        }]
    } else {
        Vec::new()
    };
    with_head(kept, head)
}

/// The text of a summary answer; tool calls in it are not run.
async fn summary_answer(
    provider: &dyn Provider,
    request: Request,
    events: &EventSink,
    cancel: &CancellationToken,
) -> (Result<String, Failure>, Option<(u64, u64, u64, u64)>) {
    let mut stream = provider.stream(request, cancel.child_token());
    let mut text = String::new();
    let mut usage = None;
    loop {
        let item = tokio::select! {
            biased;
            () = cancel.cancelled() => return (Err(Failure::Cancelled), usage),
            item = stream.next() => item,
        };
        match item {
            None => {
                return (
                    Err(Failure::Failed("the answer ended without Done".to_owned())),
                    usage,
                );
            }
            Some(Err(_)) if cancel.is_cancelled() => return (Err(Failure::Cancelled), usage),
            Some(Err(e)) => return (Err(Failure::Failed(e.to_string())), usage),
            Some(Ok(event)) => match event {
                Event::TextDelta { text: delta } => text.push_str(&delta),
                Event::Usage {
                    input_tokens,
                    output_tokens,
                    cache_read_tokens,
                    cache_write_tokens,
                } => {
                    usage = Some((
                        input_tokens,
                        output_tokens,
                        cache_read_tokens,
                        cache_write_tokens,
                    ));
                }
                Event::Retry {
                    attempt,
                    max,
                    reason,
                } => events.emit(SessionEvent::Retry {
                    attempt,
                    max,
                    reason,
                }),
                Event::Done { .. } => return (Ok(text), usage),
                Event::ToolCallStart { .. }
                | Event::ToolCallArgsDelta { .. }
                | Event::ToolCallEnd { .. } => {}
            },
        }
    }
}

impl Runner {
    /// The estimated tokens of the next request: the provider's count of
    /// the last one and a quarter of the characters added since, or, without
    /// a count of this model, a quarter of all characters.
    pub(super) fn estimate_now(
        &self,
        system: &str,
        tools: &[ToolSpec],
        messages: &[Message],
        model_name: &str,
    ) -> u64 {
        let now = estimate(system, tools, messages);
        match &self.counted {
            Some(c) if c.model == model_name => c.tokens + now.saturating_sub(c.estimate),
            _ => now,
        }
    }

    /// How the conversation was shortened, for the session's info.
    pub fn compacted_info(&self) -> Option<crate::protocol::CompactedInfo> {
        let c = self.history.compaction()?;
        Some(crate::protocol::CompactedInfo {
            times: self.history.compactions(),
            messages: count(c.left_out()),
            at: c.at,
        })
    }

    /// Whether there is anything to shorten now.
    pub fn can_compact(&self) -> bool {
        let (_, model) = self.model.get();
        let settings = self.history_settings.for_window(model.context_window);
        let trimmed = self.history.trimmed(&settings);
        model.context_window > 0
            && find_cut(
                &trimmed,
                self.history.first_kept(),
                model.context_window / 5,
            )
            .is_some()
    }

    /// `/compact` (RFC 0062): shortens an idle session's conversation. No
    /// turn: the state is `working`, then `idle`. Failures are notices.
    pub async fn compact_now(
        &mut self,
        hint: Option<String>,
        events: &EventSink,
        cancel: CancellationToken,
    ) -> bool {
        events.emit(SessionEvent::State {
            state: State::Working,
        });
        self.apply_changes();
        let hint = match (&self.secrets, hint) {
            (Some(secrets), Some(hint)) => Some(secrets.hide(&hint)),
            (_, hint) => hint,
        };
        let mut budget = Budget::default();
        let done = self
            .compact(
                CompactReason::User,
                hint.as_deref(),
                &mut budget,
                events,
                &cancel,
            )
            .await;
        if let Err(failure) = &done {
            events.notice(match failure {
                Failure::Cancelled => "shortening cancelled".to_owned(),
                other => format!("could not shorten the conversation: {}", other.text()),
            });
        }
        events.emit(SessionEvent::State { state: State::Idle });
        done.is_ok()
    }

    /// Shortens the conversation: asks the model for a summary, puts the
    /// head in place of the messages before the cut, and saves it. Returns
    /// the estimated tokens it freed. On failure the history is as it was.
    pub(super) async fn compact(
        &mut self,
        reason: CompactReason,
        hint: Option<&str>,
        budget: &mut Budget,
        events: &EventSink,
        cancel: &CancellationToken,
    ) -> Result<u64, Failure> {
        let (provider, model, model_name) = self.model.get_named();
        let window = model.context_window;
        if window == 0 {
            return Err(Failure::Nothing);
        }
        let settings = self.history_settings.for_window(window);
        let trimmed = self.history.trimmed(&settings);
        let first = self.history.first_kept();
        let cut = find_cut(&trimmed, first, window / 5).ok_or(Failure::Nothing)?;
        events.emit(SessionEvent::Compacting { reason });

        let system = self.system.clone();
        let tools = self.tool_specs();
        let sent = self.history.for_request(&settings);
        let before = self.estimate_now(&system, &tools, &sent, &model_name);
        let limit = summary_tokens(window);
        let fixed = estimate(&system, &tools, &[]) + chars(PROMPT) / CHARS_PER_TOKEN;
        let mut messages = if reason != CompactReason::TooLong
            && before + chars(PROMPT) / CHARS_PER_TOKEN + limit <= window
        {
            // The next request as it would go: read from the prompt cache.
            sent
        } else {
            shrunk(
                trimmed,
                first,
                &self.history.head_blocks(),
                fixed,
                window * 60 / 100,
            )
        };
        ask_for_summary(&mut messages, hint);
        let images = model.images && !self.refused_images.contains(&model_name);
        let temperature = self.agent.as_deref().and_then(|a| a.chosen.temperature);
        let request = Request {
            model: model.id.clone(),
            system: system.clone(),
            messages,
            tools: tools.clone(),
            max_output_tokens: Some(model.max_output_tokens.map_or(limit, |m| m.min(limit))),
            temperature: temperature.or(model.temperature),
            images,
        };
        budget.requests += 1;
        budget.total_requests += 1;
        let (answer, usage) = summary_answer(provider.as_ref(), request, events, cancel).await;
        if let Some((input, output, cache_read, cache_write)) = usage {
            budget.input_tokens += input;
            budget.output_tokens += output;
            budget.cache_read_tokens += cache_read;
            events.emit(SessionEvent::Usage {
                input_tokens: input,
                output_tokens: output,
                cache_read_tokens: cache_read,
                cache_write_tokens: cache_write,
                context_tokens: input + output,
                model: model_name.clone(),
                purpose: Some(UsagePurpose::Compaction),
            });
        }
        let text = answer?;
        let text = text.trim();
        if text.is_empty() {
            return Err(Failure::Failed("the model gave an empty answer".to_owned()));
        }
        let most = usize::try_from(limit * CHARS_PER_TOKEN).unwrap_or(usize::MAX);
        let summary = cut_text(text, most);
        let summary = match &self.secrets {
            Some(secrets) => secrets.hide(&summary),
            None => summary,
        };

        let keeps_message = self.turn_message.filter(|&k| k < cut);
        let background: Vec<(String, String)> = self
            .env
            .jobs
            .infos()
            .into_iter()
            .filter(|j| j.end.is_none())
            .map(|j| {
                let command = match &self.secrets {
                    Some(secrets) => secrets.hide(&j.command),
                    None => j.command,
                };
                (j.id, command)
            })
            .collect();
        let tasks = self.history.tasks();
        let head = head(&HeadParts {
            summary: &summary,
            messages: self.history.messages(),
            first_kept: cut,
            keeps_message,
            tasks: &tasks,
            background: &background,
            window,
        });
        let compaction = Compaction {
            first_kept: cut,
            head,
            keeps_message,
            at: crate::clock::now_secs(),
        };
        let left_out = compaction.left_out();
        self.history
            .set_compaction(compaction.clone())
            .map_err(Failure::Failed)?;
        self.journal(Record::Compacted(compaction));
        self.counted = None;
        let after = estimate(&system, &tools, &self.history.for_request(&settings));
        events.emit(SessionEvent::Compacted {
            reason,
            before_tokens: before,
            after_tokens: after,
            messages: count(left_out),
            summary,
        });
        Ok(before.saturating_sub(after))
    }
}

#[cfg(test)]
mod tests;
