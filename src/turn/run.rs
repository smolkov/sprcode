//! The loop of a turn: requests, streamed answers, the limit question.

use tokio_util::sync::CancellationToken;

use super::calls::{calls_of, wait};
use super::compact::{self, Counted, Failure};
use super::errors::{error_message, has_images, refused_images_hint, refuses_images};
use super::stream::{self, StreamEnd};
use super::{Asker, Runner};
use crate::events::{
    Answer, CallState, CompactReason, EndReason, EventSink, LIMIT_CHOICES, Limit, QuestionKind,
    Reply, SessionEvent,
};
use crate::provider::{ErrorKind, Message, Request, Role, StopReason};

/// The result for calls not run because the turn stopped at its limit.
const NOT_RUN_LIMIT: &str = "not run: the turn was stopped at its limit";
const CANCELLED: &str = "cancelled by the user";

/// Requests and tool calls: in the current budget, and in the whole turn.
#[derive(Debug, Default)]
pub(super) struct Budget {
    pub(super) requests: u32,
    pub(super) tool_calls: u32,
    pub(super) total_requests: u32,
    pub(super) total_tool_calls: u32,
    pub(super) input_tokens: u64,
    pub(super) output_tokens: u64,
    pub(super) cache_read_tokens: u64,
    /// An automatic compaction failed or freed too little in this turn: no
    /// other one by size (RFC 0062).
    pub(super) compact_blocked: bool,
    /// The request was sent again after `ContextTooLong` once.
    pub(super) too_long_retried: bool,
}

/// What stops a turn before its model answers without tool calls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Stop {
    Cancelled,
    Limit,
}

impl Stop {
    pub(super) fn reason(self) -> EndReason {
        match self {
            Stop::Cancelled => EndReason::Cancelled,
            Stop::Limit => EndReason::Limit,
        }
    }

    /// The result for calls not run because of this stop.
    pub(super) fn not_run(self, why: Option<&str>) -> (String, CallState) {
        if let (Stop::Cancelled, Some(why)) = (self, why) {
            return (format!("not run: {why}"), CallState::Cancelled);
        }
        let (text, state) = self.not_run_text();
        (text.to_owned(), state)
    }

    fn not_run_text(self) -> (&'static str, CallState) {
        match self {
            Stop::Cancelled => (CANCELLED, CallState::Cancelled),
            Stop::Limit => (NOT_RUN_LIMIT, CallState::Cancelled),
        }
    }
}

impl Runner {
    pub(super) async fn turn(
        &mut self,
        budget: &mut Budget,
        events: &EventSink,
        asker: &dyn Asker,
        cancel: &CancellationToken,
    ) -> EndReason {
        // Tools and system prompt are fixed for the turn, so its requests
        // share their start and the provider can cache it (RFC 0028).
        self.apply_changes();
        let temperature = self.agent.as_deref().and_then(|a| a.chosen.temperature);
        let system = self.system.clone();
        let tools = self.tool_specs();
        loop {
            if cancel.is_cancelled() {
                return EndReason::Cancelled;
            }
            if self.wants_compact(budget, &system, &tools)
                && let Err(stop) = self.compact_by_size(budget, events, cancel).await
            {
                return stop;
            }
            if budget.requests >= self.max_requests()
                && let Some(stop) = self.limit(budget, events, asker, cancel).await
            {
                return stop.reason();
            }
            budget.requests += 1;
            budget.total_requests += 1;

            let (provider, model, model_name) = self.model.get_named();
            let images = model.images && !self.refused_images.contains(&model_name);
            // For the window of this request's model.
            let settings = self.history_settings.for_window(model.context_window);
            let messages = self.history.for_request(&settings);
            let sent_images = images && has_images(&messages);
            let sent_estimate = compact::estimate(&system, &tools, &messages);
            let request = Request {
                model: model.id.clone(),
                system: system.clone(),
                messages,
                tools: tools.clone(),
                max_output_tokens: model.max_output_tokens,
                temperature: temperature.or(model.temperature),
                images,
            };
            let stream = provider.stream(request, cancel.child_token());
            let answer = stream::collect(stream, events, cancel).await;
            if let Some((input, output, cache_read, cache_write)) = answer.usage {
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
                    purpose: None,
                });
                let answered = Message {
                    role: Role::Assistant,
                    content: answer.blocks.clone(),
                };
                self.counted = Some(Counted::new(
                    input + output,
                    sent_estimate + compact::tokens_of(std::slice::from_ref(&answered)),
                    model_name.clone(),
                ));
            }
            match &answer.end {
                StreamEnd::Done => {}
                StreamEnd::Cancelled => {
                    self.push(Role::Assistant, answer.text_only());
                    return EndReason::Cancelled;
                }
                StreamEnd::Failed(e)
                    if e.kind == ErrorKind::ContextTooLong
                        && answer.blocks.is_empty()
                        && self.history_settings.compact
                        && !budget.too_long_retried =>
                {
                    // Shortened, then the request is sent again, once.
                    budget.too_long_retried = true;
                    match self
                        .compact(CompactReason::TooLong, None, budget, events, cancel)
                        .await
                    {
                        Ok(_) => continue,
                        Err(Failure::Cancelled) => return EndReason::Cancelled,
                        Err(failure) => {
                            if failure != Failure::Nothing {
                                events.notice(format!(
                                    "could not shorten the conversation: {}",
                                    failure.text()
                                ));
                            }
                            events.emit(SessionEvent::Error {
                                message: error_message(&model, &model_name, e),
                            });
                            return EndReason::Failed;
                        }
                    }
                }
                StreamEnd::Failed(e) => {
                    self.push(Role::Assistant, answer.text_only());
                    let mut message = error_message(&model, &model_name, e);
                    if sent_images && refuses_images(e) {
                        message.push_str(&refused_images_hint(&model_name));
                        self.refused_images.insert(model_name);
                    }
                    events.emit(SessionEvent::Error { message });
                    return EndReason::Failed;
                }
            }
            if answer.blocks.is_empty() {
                events.notice(if answer.cut_call {
                    "answer cut at max_output_tokens"
                } else {
                    "the model gave an empty answer"
                });
                return EndReason::Done;
            }
            let calls = calls_of(&answer);
            self.push(Role::Assistant, answer.blocks.clone());
            if calls.is_empty() {
                match answer.stop {
                    Some(StopReason::MaxTokens) => events.notice("answer cut at max_output_tokens"),
                    Some(StopReason::Other) => events.notice("the model stopped: other reason"),
                    _ => {}
                }
                return EndReason::Done;
            }
            if answer.cut_call {
                events.notice("answer cut at max_output_tokens; the last tool call is left out");
            }
            self.reported = false;
            let (results, stop) = self.run_calls(calls, budget, events, asker, cancel).await;
            self.push(Role::User, results);
            if let Some(stop) = stop {
                return stop.reason();
            }
            // The report is the end of the work: no request for an answer
            // nobody reads (`spec/command.md`, "Reports").
            if std::mem::take(&mut self.reported) {
                return EndReason::Done;
            }
        }
    }

    /// Whether the next request passes the threshold of automatic
    /// compaction (RFC 0062).
    fn wants_compact(
        &self,
        budget: &Budget,
        system: &str,
        tools: &[crate::provider::ToolSpec],
    ) -> bool {
        if !self.history_settings.compact || budget.compact_blocked {
            return false;
        }
        let (_, model, model_name) = self.model.get_named();
        let window = model.context_window;
        if window == 0 {
            return false;
        }
        let settings = self.history_settings.for_window(window);
        let messages = self.history.for_request(&settings);
        let size = self.estimate_now(system, tools, &messages, &model_name);
        size > compact::threshold(
            window,
            model.max_output_tokens,
            self.history_settings.compact_at,
        )
    }

    /// An automatic compaction by size: a failure is a notice and the turn
    /// goes on; one that frees less than a fifth of the window is not
    /// repeated in the turn. `Err` ends the turn.
    async fn compact_by_size(
        &mut self,
        budget: &mut Budget,
        events: &EventSink,
        cancel: &CancellationToken,
    ) -> Result<(), EndReason> {
        let (_, model) = self.model.get();
        match self
            .compact(CompactReason::Size, None, budget, events, cancel)
            .await
        {
            Ok(freed) => {
                if freed < model.context_window / 5 {
                    budget.compact_blocked = true;
                }
                Ok(())
            }
            Err(Failure::Cancelled) => Err(EndReason::Cancelled),
            Err(Failure::Nothing) => {
                budget.compact_blocked = true;
                Ok(())
            }
            Err(failure) => {
                budget.compact_blocked = true;
                events.notice(format!(
                    "could not shorten the conversation: {}",
                    failure.text()
                ));
                Ok(())
            }
        }
    }

    /// Asks the limit question; `None` means continue with a new budget.
    pub(super) async fn limit(
        &mut self,
        budget: &mut Budget,
        events: &EventSink,
        asker: &dyn Asker,
        cancel: &CancellationToken,
    ) -> Option<Stop> {
        let limit = Limit {
            max_requests: self.max_requests(),
            max_tool_calls: self.limits.max_tool_calls,
            requests: budget.requests,
            tool_calls: budget.tool_calls,
        };
        let question = self.question(
            budget,
            format!(
                "turn limit reached ({} requests, {} tool calls)",
                budget.requests, budget.tool_calls
            ),
            &LIMIT_CHOICES,
            QuestionKind::Limit(limit),
        );
        let reply = wait(&question, events, asker, cancel, |_| Ok(())).await;
        match reply {
            None => Some(Stop::Cancelled),
            Some((Reply::NoOne, ())) => Some(Stop::Limit),
            Some((Reply::Answer { answer, .. }, ())) => match answer {
                Answer::Continue => {
                    budget.requests = 0;
                    budget.tool_calls = 0;
                    None
                }
                Answer::Cancel => Some(Stop::Cancelled),
                _ => Some(Stop::Limit),
            },
        }
    }
}
