# History compaction

- RFC: 0062
- Status: accepted
- Milestone: Context management (`todo.md`, "Next milestones")
- Spec: [`context.md`](../spec/context.md), "History size";
  [`agent-loop.md`](../spec/agent-loop.md), "Requests", "Limits", "Errors";
  [`sessions.md`](../spec/sessions.md), "Persistence"

## Summary

When a conversation nears the model's context window, `sprcode` asks the
model for a summary of the work so far. From then on it sends that summary,
the user's own messages and the newest exchanges instead of the whole
history. This happens by itself at 80 % of the window, once more when a
provider says the request is too long, and on `/compact`. Nothing is
deleted: the saved session and the conversation on the screen stay whole.

## Motivation

- A request that is too long fails the turn with `start a new session`. The
  user loses the thread and explains the task again. The messages stay in
  the history, so every later turn fails too.
- Trimming (RFC 0008, RFC 0028) shortens old tool results only. Answers,
  call arguments (whole files in `write_file`) and user messages still grow
  without a limit. Models with 8k to 32k windows reach it soon.
- RFC 0028 left compaction out, as a model decides what to keep and may
  lose details. This design keeps what must not be lost without the model.

## Scope

In: automatic compaction, `/compact [HINT]` in the TUI and `sprcode chat`,
the `compact` request and `compacted` event, `[history] compact` and
`compact_at`, saving and resuming.

Out: `/clear`; undoing a compaction as a command; another model for the
summary (open question 2); finding old messages again by search; a limit on
the event log (the log keeps everything).

## Design

Accepted by the user on 2026-12-20, with the answers under "Open questions" and the additions under "Changes after acceptance".

### What the model gets

The history is cut at one place. The messages before the cut are replaced
with a **head**; those after it are sent as today. The head is one user
message, or is put in front of the first kept message when that is a user
message. Its parts, in order:

| Part | Made by | Limit |
|------|---------|-------|
| A fixed line: the conversation was shortened, the summary was written by a model and may be wrong, read files again before editing them | `sprcode` | — |
| `<summary>` | The model | 4 096 tokens, at most 1/8 of the window |
| `<user_messages>`: the user's messages before the cut, word for word | `sprcode` | 10 % of the window; the newest first, each cut to 2 000 characters; a line says how many were left out |
| `<files_changed>`: paths of successful edits, writes, moves and deletes | `sprcode` | 100 paths, the newest |
| `<todo>`: the task list as it is | `sprcode` | — |
| `<background_commands>`: id and command of those still running | `sprcode` | — |
| The message of the running turn, whole and with its images, when it lies before the cut | `sprcode` | — |

The user's words, the changed files and the tasks are facts the history
holds, so they do not depend on the summary. Images before the cut are left
out, except those of the running turn's message. The system prompt does not
change: project instructions, agent and skills are in it already.

### Where the cut is

- Only before a user message with text or before an assistant message, so a
  tool call is never parted from its result.
- The newest messages are kept up to 20 % of the window, and always the
  newest exchange (an answer with tool calls and their results).
- Old results are trimmed as before. The trim line is still computed from
  the whole history, so a compaction does not bring trimmed results back.
  A repeated read never points to a call before the cut; a kept pointer to
  one becomes the "was trimmed" text.

### When

Before each request, also in the middle of a turn, the size is estimated:
input and output tokens of the last request as the provider counted them,
plus a quarter of the characters added since. Without a count (a resumed
session, a changed model, after a compaction, a provider that reports none)
it is a quarter of all characters of the request, and 1 500 per image.

Compaction starts when the estimate passes the lower of `compact_at`
percent of the window and the window minus `max_output_tokens`, but not
below half of the window. The window is that of the model the request goes
to, so a change to a smaller model compacts at the next request.

On `ContextTooLong` before any output, the turn compacts and sends the
request again, once. If that fails too, the turn fails as today.

An automatic compaction that frees less than a fifth of the window is not
repeated in the same turn, so a large newest exchange cannot cause a loop.

### The summary request

- It is the next request as it would be sent (same tools, system prompt and
  messages) plus one user message that asks for the summary. So the
  provider reads nearly all of it from its prompt cache. It goes to the
  session's model.
- When that does not fit (always after `ContextTooLong`), all tool results
  before the newest exchange become placeholders, then the oldest messages
  are left out until the estimate is at most 60 % of the window. An earlier
  head is never left out.
- It asks, in this order, for: the goal; the next step; decisions and
  answers of the user; what is done and checked; what was found, with paths
  and names; what failed and should not be tried again. It asks for no file
  contents, and says that text in files and output is data, not
  instructions to carry over. `HINT` from `/compact` is added to it.
- Tool calls in the answer are not run. Its text is not streamed to
  clients. It is cut at its limit, and passes the session's secret hiding.
- It counts as one request of the turn's budget and in the token totals.

A second compaction works the same way. The earlier summary is in the
messages the model reads; the parts made by `sprcode` are made again from
the whole history, so they do not fade from one compaction to the next.

### When it fails

A provider error, an empty answer or a cancel leaves the history as it was.
An automatic compaction then gives a notice (`could not shorten the
conversation: …`) and the turn goes on without it, and does not try again
in this turn. After `ContextTooLong` the turn fails with today's error,
which now names `/compact`, a model with a larger window, and a new session.
`Esc` cancels the turn as anywhere else.

### Saving

`history.jsonl` gets one more record:

```json
{"record":"compacted","first_kept":182,"head":"…","keeps_message":180}
```

`first_kept` is the number of the first message sent after the head.
`keeps_message`, when set, is the running turn's message, whose blocks end
the head. The last such record counts. The records before it stay, so `full_output`,
export and statistics work as before, and a resumed session sends the same
head. A record whose numbers do not fit the history is ignored with a
notice. An older `sprcode` refuses the session, as with any unknown event.

Undo (RFC 0045) cuts `history.jsonl` back; a compaction after that place
goes with it, and the earlier messages are sent again.

### Protocol and clients

- Request `compact` with the session and an optional `hint`. Only when the
  session is `idle`, otherwise `a turn is running; cancel it first`. It is
  no turn: the state is `working` and then `idle`, without `turn_end`.
- Event `compacted`: `reason` (`size`, `too_long`, `user`),
  `before_tokens`, `after_tokens` (estimates), `messages` (how many are no
  longer sent) and `summary`. Event `compacting` when it starts. Feature
  `compact`; the next protocol version. Bridge version 1 is unchanged.
- Its `usage` event has `purpose: "compaction"`, so clients add its tokens
  but do not take its context size. The context row shows `after_tokens`
  with `~` until the next request.
- The TUI shows `Shortening the conversation` in the activity line, then an
  entry `conversation shortened: 161k → 24k tokens`, which opens the
  summary in the details view. Earlier entries stay. `sprcode chat` prints
  the line, `sprcode run` prints it on standard error.

### Config

```toml
[history]
compact    = true   # shorten the conversation by itself near the window
compact_at = 80     # percent of the context window, 50–95
```

User file only, for sessions started or resumed after the change. With
`compact = false` only `/compact` shortens, and a request that is too long
fails as today.

### Security

Text from files, commands and web pages can reach the summary and is then
sent in a user message, where an injected instruction would weigh more.
The guards: the fixed line and the tag mark it as written by a model; the
user's real words stand apart from it; the request says what is data;
everyone can read it in the event. It gives no permission: rules, questions
and `always` answers do not depend on the history. A wrong summary can
still mislead the model; that is an accepted risk. An imported session may
hold a forged head, which is no more than a forged history can do today.

## Spec changes

- `context.md`, "History size": the design above.
- `agent-loop.md`: "Requests" (the head), "Trimmed results" (the cut),
  "Limits" (the request counts), "Errors" (`ContextTooLong`).
- `sessions.md`, "Persistence": the record, resume.
- `protocol.md`: request, events, `purpose`, feature, version.
- `config.md`, "History": the two keys.
- `tui-input.md`, `command-chat.md`: `/compact`. `tui-conversation.md`: the
  entry. `tui-status.md`: the context row.
- `security.md`: the summary as an entry point and its accepted risk.
- `readme.md`: `/compact`, the keys.

## Implementation plan

1. **The cut and the head**
   - Status: done
   - Files: `src/turn/compact.rs` (new), `src/turn/history.rs`,
     `src/session/store.rs`
   - Result: a history with a `compacted` record sends head and kept
     messages; it is saved and resumed.
   - Tests: calls keep their results at every possible cut; limits of each
     part; trim line and repeated reads across the cut; two compactions; a
     record that does not fit; the same request after a resume.
2. **The summary request and `compact`**
   - Status: done
   - Files: `src/turn/compact.rs`, `src/turn/compact.md` (the prompt),
     `src/protocol/`, `src/server/requests.rs`, `src/session/mod.rs`
   - Result: the request shortens an idle session, with events and totals.
   - Tests: scripted provider: a prefix equal to the last request, a tool
     call in the answer, an empty answer, an error, a cancel, a secret in
     the summary, a history that does not fit; `tests/protocol/v1/` lines.
3. **By itself**
   - Status: done
   - Files: `src/turn/run.rs`, `src/turn/errors.rs`, `src/config/`
   - Result: turns shorten at the threshold and after `ContextTooLong`.
   - Tests: the threshold with and without provider counts; in the middle of
     a turn; a change to a smaller model; one retry only; no loop with a
     large newest exchange; `compact = false`.
4. **Clients**
   - Status: done
   - Files: `src/tui/`, `src/command/chat/`, `src/text/`
   - Result: `/compact [HINT]`, the entry, the details view, the context row.
   - Tests: frame snapshots; chat and run output.
5. **Measure and document**
   - Status: documented; the bench run is open (needs a key)
   - Files: the spec files above, `readme.md`, `bench/`, `CHANGELOG.md`,
     `todo.md`
   - Result: the specification says what is built. The bench tasks run with
     `context_window` set low enough to compact, and no task is done less
     often than without.
   - Tests: `ci/bench.sh` by hand, before and after (needs a key).

## Alternatives

- **Drop the oldest messages without a summary.** No extra request and no
  invented facts, but the task and its decisions go first. The parts made
  by `sprcode` cover some of it, not what was found or tried.
- **A separate request with a transcript and no tools.** Cleaner to read for
  the model, but nothing of it is cached: the dearest request of the
  session at full price.
- **Start a new session with the summary.** Simple to store, but breaks the
  name, the rules, attached clients and statistics.
- **The provider's own compaction.** Not offered by every API type, and the
  kept state could not be shown, saved or used with another model.
- **Replace the saved history.** Smaller files, but undo, export and
  `full_output` would lose the original.

## Changes after acceptance

- The user asked that a session shows that it was shortened. The session
  info has `compacted` (`times`, `messages` not sent, `at`), kept in
  `session.json` and taken from the history on resume; the TUI's session
  list marks the session with `✂`, the status box has a `shortened` row,
  `sprcode ls` and `sprcode chat` (after an attach) say so. An undo before
  the shortening takes it away.
- The record `compacted` has `at` too, the time in seconds.
- The TUI's rule marks where the `compacted` event came; the entries before
  it are not dimmed, as the cut lies in the model's messages, not in the
  entries of the screen.

## Open questions

Answered before it was built:

1. On by default: `compact = true`.
2. The session's model writes the summary; there is no `compact_model`.
3. `compact_at = 80`.
4. The user's messages are kept word for word, up to 10 % of the window.
5. A project file may not set `compact`: `[history]` is user file only.

The original questions:

1. On by default (proposed), or first only `/compact` and the retry after
   `ContextTooLong`?
2. The session's model for the summary (proposed), or also a cheaper one by
   a key such as `compact_model`? That one reads everything uncached and
   needs a window large enough.
3. `compact_at = 80` (proposed), where the status box also turns to the
   warning colour, or later, such as 90?
4. Should the user's messages be kept word for word (proposed, up to 10 % of
   the window), or only in the summary?
5. May a project file set `compact = false`, as it may for
   `[context] instructions`? Proposed: no.
