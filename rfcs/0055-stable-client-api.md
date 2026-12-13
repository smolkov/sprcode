# Stable client API

- RFC: 0055
- Status: done (accepted with the review of 2026-12-13: transport,
  connection, questions any client can answer, slow clients, end of the
  `watch` snapshot)
- Spec: [`spec/protocol.md`](../spec/protocol.md);
  [`spec/sessions.md`](../spec/sessions.md), "Server", "Questions",
  "Persistence"; [`spec/command.md`](../spec/command.md);
  [`spec/security.md`](../spec/security.md), "Entry points and guards"

## Summary

Programs released apart from `sprcode` get a protocol they can rely on: a
*bridge version* whose messages only grow, feature names, error codes, a
watch over all sessions, stable session ids, event numbers to resume from,
safe retries of `send`, labels, and `sprcode server start`. The first such
program is the agent panel of the `ri3` window manager; RFC 0054 (MCP
tools) builds on this one.

## Motivation

- A client must send the exact protocol version, which is now 18 and
  changes every few RFCs. An outside program breaks on most updates.
- An unknown request ends the connection, and an unknown event fails the
  line in a Rust client.
- Errors are text: `no session named x` and `already answered by tui pts/3`
  can only be told apart by words that may change.
- Only an attached client gets events. A panel needs to know when *any*
  session waits for an answer.
- A session's id is given out anew at each server start, so a client that
  comes back may take another session for its own. It also gets the whole
  log again, and cannot tell whether a `send` it retries was queued.
- A program cannot find its own sessions among the user's.

## Scope

In: the items of the summary, a spec file for the protocol, and saved
messages as tests of the contract.

Out: a network transport, authentication beyond the socket's mode, a second
encoding, tools registered by a client and MCP (RFC 0054, RFC 0057), a
crate with the protocol types (see [Alternatives](#alternatives)), a
systemd unit.

## Design

### Bridge version and features

- A client of kind `bridge` sends `bridge: 1` in its `hello` and may leave
  `version` out. All other kinds send the exact `version`, as now.
- The server's `hello` gets `bridges`, the bridge versions it speaks, and
  `features`, a list of names (`watch`, `seq`, `client_id`, `labels`, later
  `mcp`). A client checks features, not the protocol number.
- Any other bridge version gets `error` with `code: "unsupported"` and the
  versions spoken; the connection closes.
- **The contract of bridge version 1:** every message, request, event,
  notice, payload and field of protocol 19, which this RFC makes, keeps its
  name, type and meaning. New ones, and new values of enumerations, may
  come in any release; a client ignores what it does not know. Anything
  else needs bridge version 2, and the server then speaks both for at least
  one release. **(proposal)**
- **The contract is about messages, not their framing.** Over the Unix
  socket a message is one line. A later transport (a WebSocket for a web
  client) carries one message per frame and needs no new bridge version.
  The client's `hello` may carry `auth`, a string; over the Unix socket it
  is ignored, a later transport checks it.
- The server's `hello` gets `connection`, a number that names this
  connection: the server's start time in milliseconds, plus one for each
  connection after the first, so it is not given out again after a
  restart. `question_closed` and `user_message` carry the `connection` the
  answer or message came from, next to the client's name; two `ri3-agent`
  panels are told apart by it.

### Skipping the unknown

| The server reads | It answers |
|------------------|------------|
| A `request` with a command it does not know | `response` with `unsupported` |
| A known command with wrong or missing fields | `response` with `usage` |
| A message with a `type` it does not know | Nothing; it is logged |
| A line that is no JSON object with a `type`, a `request` without an id, a line over 16 MiB | `error`, and the connection closes |

`error` gets `code` too: `unsupported` (bridge version), `version` (an
exact version that differs), `invalid` (the rows above, a second `hello`)
and `lagging` (below).

A client more than 4096 live messages behind is closed, as now
([`architecture.md`](../spec/architecture.md), "Concurrency"); it first
gets `error` with `code: "lagging"`. A client then connects again and
goes on with `attach since` and `watch`.

Requests of one connection are handled one after another, and their
responses come in the order they were sent; events and notices may come
between them. A request id is chosen by the client and only compared with
the response's.

On the reading side, `ServerMessage`, `SessionEvent`, `Notice` and
`Payload` get an `Unknown` value. A nested value that is not known makes
the whole item `Unknown`: permission types (`Tool`, `Action`, `Choice`,
`Answer`) stay strict. So does the saved log: an event it does not know
fails the load, as now, because it may hold rules. `sprcode`'s own clients
log an `Unknown`; for them it is a bug.

### Error codes

`ErrorReply` gets `code`; `message` is for people and may change.

| Code | When |
|------|------|
| `usage` | The request is wrong: a bad name, an unknown model, agent or skill |
| `config` | The configuration is not valid |
| `unsupported` | Unknown command or bridge version |
| `unknown_session`, `session_ended`, `name_taken` | As named |
| `unknown_question` | Not open, or closed without an answer |
| `already_answered` | Another client was first |
| `invalid_answer` | The question does not accept it; it stays open |
| `failed` | Everything else; also how a client reads an unknown code |

`usage: true` stays and still means exit `2`; a `config` error has it too.

### Questions any client can answer

A question of a kind, or with details, that a client does not know would
be `Unknown` to it, and the session would wait for an answer that cannot
come. So every question on the wire (`question`, `question_opened`, the
open question of the session info) carries `plain` (not `text`, which
permission and `ask_user` details already use): the question as
`sprcode chat` shows it, plain, without colours, at most 64 KiB (cut with
a last line `… cut`). It is made when the question is sent, not saved in
the log.

The contract: `id`, `session`, `summary`, `choices`, `kind` and `plain`
are always there. A client that does not know the `kind` or its details
shows `summary` and `plain` and may answer with any of the `choices` that
needs no data: `allow`, `deny`, `cancel`, `continue`, `stop`, `decline`.
The others (`allow_always`, `deny_message`, `reply`) need the details the
client knows.

### Session ids and event numbers

- A session's id is saved in `session.json` and never used again: its
  creation time in milliseconds, raised until free (so it is exact as a
  JSON number). Older sessions get one when the server first lists them;
  an import gets a new one.
- Each event has `seq`, from 1 and rising in its session, also the streamed
  pieces. `events.jsonl` keeps it, so a resumed session has gaps. Lines of
  an older `sprcode` are numbered in order.
- Streamed pieces are not saved, so after a crash their numbers could be
  given out twice. The session therefore reserves numbers, 1000 at a time,
  in `session.json` before it uses them; a resume goes on after the
  reserved ones. If saving fails, this does not hold.
- `attach` takes `since` and sends only events with a larger `seq`. The
  response says `replay`: `since`, or `full` when `since` is beyond the last
  event.
- A resumed log has one `text_delta` made up before each `text_done`. It
  carries no `seq` and is left out after `since`, or a client that had part
  of the text would show it twice; `text_done` has the whole text.
- The TUI goes on asking for the whole log: its reconnect works and
  rebuilds everything from it.

### Safe retries of `send`

`send` takes `client_id`, 1 to 64 printable ASCII characters. The session
keeps the last 64 in `session.json`, so a retry after a restart is safe
too. A `send` with one it knows is answered `done` with `duplicate: true`
and queues nothing. The `user_message` event carries the `client_id`.
Export leaves the kept ids out.

### Watching all sessions

- `watch` with `on: true` or `false` starts or stops server-wide notices:
  `session_state` (id, name, state, labels), `question_opened` (the
  question as in the `question` event), `question_closed` and
  `session_ended`. `session_created` exists already.
- Turning it on first sends a `session_state` for every session, saved ones
  too, and a `question_opened` for every open question. Each running
  session sends its own, so they stay in order with what follows. The
  response to `watch` comes once every session has sent its own: what
  came before it is the whole state.
- A notice may come twice around the response: `session_state` replaces
  what the client knows of the session, and a question is known by its
  id. After a connection is lost, `watch` starts again with the whole
  state; there is no number across sessions to go on from.
- A watcher answers without attaching, with today's `answer` request and
  checks. A client with `answers: false` gets questions without choices, as
  now.

### Labels

`new` takes `labels`: at most 8, each of `[a-z0-9._-]` and at most 32
characters. They are saved, carried in the session info, and kept by export
and import. `list` takes a `label`, and so does `sprcode ls --label ri3`.
The TUI shows every session, with its labels in the session list.

### Starting and finding the server

- `sprcode server start` starts the server in the background unless one
  runs, waits until it answers `hello`, and exits `0`; `1` with the reason,
  `2` for an invalid configuration. All starts wait 10 s instead of 5 s.
- `sprcode server socket` prints the path of the socket.
- A connected bridge keeps the server running, as every client does.

### Security

A bridge is a local client of the same user, as any client now; `auth`
is not checked over the Unix socket, whose mode is the guard. A transport
that checks it is its own RFC. `watch`
shows nothing that `list` and `attach` do not. Labels and `client_id` are
checked and bounded by the server. Answers are checked as now. New row in
"Entry points and guards": *Bridge clients*.

## Spec changes

- `spec/protocol.md`, new: "Protocol" of `architecture.md` moved here, with
  the contract; rows in `spec/readme.md` and `SUMMARY.md`.
- `spec/architecture.md`, "Protocol": a summary and a link.
- `spec/sessions.md`: "Server", "Questions", "Persistence".
- `spec/command.md`: `server start`, `server socket`, `ls --label`.
- `spec/tui-sessions.md`: labels in the session list.
- `spec/security.md`: the *Bridge clients* row.
- `readme.md`: "Writing a client", with a minimal bridge session.

## Implementation plan

Each step is one commit, with its spec changes.

1. **Skipping the unknown, error codes**
   - Status: done
   - Files: `src/protocol/`, `src/server/`, `src/session/questions.rs`,
     `src/client/`
   - Result: no valid JSON request ends the connection; every error and
     `error` has a code; a slow client gets `lagging` before it is closed.
   - Tests: each row of both tables; unknown events, notices, payloads and
     fields parse; an unknown event in a saved log still fails the load;
     `lagging` with a small queue limit.
2. **Bridge version, features, the contract's tests**
   - Status: done
   - Files: `src/protocol/`, `src/server/mod.rs`, `tests/protocol/v1/`,
     `spec/protocol.md`
   - Result: protocol 19; a `bridge: 1` client connects without `version`;
     `auth` is accepted and ignored; the server's `hello` has
     `connection`, and answers and messages carry it.
   - Tests: hello with and without `bridge`, and a wrong one; two
     connections get different numbers, and `question_closed` names the
     one that answered.
     `tests/protocol/v1/` has one saved line per kind; each must parse and
     keep its fields when written again. Steps 3 to 7 add lines; after the
     release a line is never edited.
3. **Questions with plain text**
   - Status: done
   - Files: `src/session/`, `src/events/question.rs`, `src/text/question.rs`
   - Result: every question on the wire carries `plain`; the log does not.
   - Tests: `plain` in `question`, in the attach replay and in the session
     info; not in `events.jsonl`; a long diff is cut at 64 KiB; a question
     with an unknown `kind` still reads its `id`, `choices` and `plain` as
     JSON.
4. **Session ids, event numbers, `attach since`**
   - Status: done
   - Files: `src/session/`, `src/server/`
   - Result: a client that comes back gets only what it missed.
   - Tests: the id after a restart, after a deletion, for an older session
     and an import; `since` in a running and a resumed session and beyond
     the end; no number twice after a crash in a streamed answer.
5. **`client_id`**
   - Status: done
   - Files: `src/protocol/`, `src/session/`
   - Result: a retried `send` is queued once.
   - Tests: the same id twice, also after a restart; the 65th forgets the
     first; the event carries it.
6. **`watch`**
   - Status: done
   - Files: `src/protocol/`, `src/server/`, `src/session/`
   - Result: one connection sees and answers the questions of all sessions.
   - Tests: the first notices, and the response after them; two sessions
     ask and a watcher answers one; a late answer is `already_answered`;
     `on: false` ends it.
7. **Labels**
   - Status: done
   - Files: `src/session/`, `src/server/`, `src/command/ls.rs`,
     `src/tui/sessions.rs`
   - Result: a program finds its sessions.
   - Tests: bad labels refused; kept by resume, export and import; the
     filter; the session list (insta).
8. **`server start`, `server socket`**
   - Status: done
   - Files: `src/command/server.rs`, `src/client/mod.rs`
   - Result: a program starts and finds the server with one command each.
   - Tests: start with none running, with one running, with a bad config.
9. **Docs and security**
   - Status: done
   - Files: `spec/security.md`, `readme.md`, `CHANGELOG.md`
   - Result: the entry point is written down; the readme shows a bridge.
   - Tests: `ci/test.sh`.

## Alternatives

- **A crate with the protocol types**: they use types of `tools`,
  `permissions`, `config`, `agents` and `skills`, which would move too, and
  each release would publish two crates in order. Its own RFC, once the
  contract has held for a release; until then a Rust client writes the
  types it needs.
- **Several exact protocol versions in the server**: every change needs a
  translation; a contract that only grows costs almost nothing.
- **JSON-RPC or gRPC**: a second protocol to keep in step with the first.
- **Polling `list`**: a request per second, and it still misses a question
  answered in between.

## Open questions

None.
