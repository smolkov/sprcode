# Protocol

How clients and the server talk (see [`architecture.md`](architecture.md),
"Overview", for the roles). The code is in `src/protocol/`.

## Messages

Clients and the server exchange JSON messages over the Unix socket, one
message per line (at most 16 MiB). Every message is an object with a
`type`. The first message in each direction is `hello` with the protocol
version (now `26`, with `changes` in `tool_call`, RFC 0065; RFC 0066 made it `25` with `by_commands` in the `undo_plan` answer; RFC 0064 made it `24` with the `permissions` and `remove_saved_rule` requests and `save` in an `allow_always` answer; RFC 0062 made it `23` with the `compact` request, the `compacting` and `compacted` events, `purpose` of `usage` and `compacted` of the session info; RFC 0045 made it `22` with the `undo_plan` and `undo_apply` requests, the `undone` event and `not_undone` in permission questions; RFC 0038 made it `21` with the `instructions` event and request and the `instructions` field of `session_status`; RFC 0057 made it `20` with the `mcp_status`, `mcp_restart` and `mcp_stop` requests; RFC 0055 made it `19` with the bridge contract; RFC 0056 made it `18` with the `background` request; RFC 0036 made it `17` with the `agents` and `set_agent` requests and the `agent_changed` event; RFC 0046 made it `12` with the `todo_changed` event, `13` with the question details of `move_file` and `delete_file`, `14` with those of `fetch_url`, and `15` with `stop_command`; RFC 0047 made it `16` with the `images_made` event, the question details of `generate_image` and the `generate_image` request); a bridge sends its bridge version instead (see "Bridges"). On a mismatch the server sends `error` and closes the
connection, and the message tells the user to restart the server with
`sprcode server stop` (see [`sessions.md`](sessions.md), "Server").

Message kinds:

| Direction | Kind | Content |
|-----------|------|---------|
| client → server | `hello` | Protocol version (a bridge may leave it out and send `bridge` instead); client kind (`tui`, `chat`, `cli`, `bridge`) and name (e.g. `tui pts/3`, `sprcode chat`), which is shown as who answered; whether it answers questions; optionally `auth`, a string that the Unix socket ignores and a later transport checks. |
| client → server | `request` | An id and a command: `new`, `list`, `kill`, `rename`, `attach`, `detach`, `send` (message, with images in base64, RFC 0034, and optionally `client_id`, see below), `set_model`, `skills`, `set_skills`, `agents`, `set_agent`, `cancel`, `answer`, `export`, `import` (answered with the session and the session rules it left out, RFC 0035, and the names of the active skills and the number of queued messages it left out, RFC 0048; both optional on the wire, so the protocol version stays the same), `status`, `session_status`, `global_stats`, `models`, `lsp_status`, `lsp_restart`, `lsp_stop`, `mcp_status`, `mcp_restart`, `mcp_stop` (RFC 0057), `stop_command` (a session and the id of a background command, RFC 0046), `generate_image` (a session, a path and a prompt: `/image-gen`, RFC 0047), `instructions` (a session: the project instructions it sent, RFC 0038), `undo_plan` (a session and `turns`, by default 1) and `undo_apply` (a session and the `id` of the plan; RFC 0045, see below), `compact` (a session and an optional `hint`: `/compact`, RFC 0062, see below), `permissions` (a session: the rules in effect) and `remove_saved_rule` (a session, a `rule` and its `scope`; RFC 0064, see below), `watch` (see "Watching all sessions"), `stop`. Each gets exactly one `response`. Sessions are named by their current name; `attach`, `send`, `set_model`, `set_skills`, `set_agent`, `permissions` and `remove_saved_rule` resume a saved session. |
| server → client | `hello` | Protocol version, `bridges` (the bridge versions it speaks), `features` (see "Bridges"), `connection` (the number of this connection), the server's PID, and the OS user it runs as (`user`: `uid` and `name`, from `USER`, `LOGNAME` or the user database; optional, so an older server's `hello` still reads; RFC 0052). The TUI shows the name in the session row when the uid is not its own. |
| server → client | `response` | The request's id and its `result`: `ok` with a payload (`done`, a session, the session list, the status, a session's status, the global statistics, the models; a session is its id, name, workspace, model, state, created and last updated time, turns, queued messages, open question, token totals, agent, and for a session in a turn what it does now and when the turn started, RFC 0036) or `error` with a message for people, a `code` for programs (see "Errors"), and `usage` when the request itself was wrong or the configuration is invalid (the command then exits `2`). |
| server → client | `event` | Something that happened in an attached session, with the session's id (stable over restarts), its number `seq` in the session, and `replay` when it is part of the log sent on attach (see below and [`sessions.md`](sessions.md), "Ids and event numbers"). |
| server → client | `notice` | Server-wide: `config_reloaded`, `config_rejected` (with the errors), `session_created`, `stopping`; for a watcher also `session_state`, `question_opened`, `question_closed`, `session_ended` (see "Watching all sessions"). |
| server → client | `error` | The connection cannot go on: wrong version, a message that is not valid, a client too far behind; with a message and a `code` (see "Errors"). |

An answer is the `answer` request: session, question id, choice, and the
rule or text the choice needs, and for `allow_always` an optional `save`
(RFC 0064; see [`sessions.md`](sessions.md), "Answers"). Its response comes when the session has decided: `ok` if the
answer counted, otherwise an error with the reason (`already answered by
tui pts/3`, a rule that does not allow the call); the question then stays
open.

The `attach` response carries the session's info, including its open
question, and `replay`: `since` when the log follows from the `since` the
request named, `full` otherwise; then come the log and the live events, in
this order. With `since`, only the events after that number come (see
[`sessions.md`](sessions.md), "Ids and event numbers").

Session events, in the order they happen:

| Event | Content |
|-------|---------|
| `state` | `idle`, `working` or `waiting`, and why. |
| `user_message` | A message as the session received it (also from other clients). |
| `text_delta`, `text_done` | Streamed model text. |
| `tool_call` | A tool call and its state: `pending`, `waiting`, `running`, `done`, `error`, `denied`, `cancelled`; with output as it arrives, and once its `details` (as a permission question shows them: the diff of an edit, the command and its directory). The last one of a command that changed files has `changes`, see below. |
| `question`, `question_closed` | A question with all its details, and its answer with the client that gave it (see [`sessions.md`](sessions.md), "Questions"). |
| `usage` | Tokens of a request, context size, and the request's `provider/model` (none in a log of an older `sprcode`). The session sums them; the session info has the totals as `usage`. `purpose: "compaction"` marks the summary request of a compaction (RFC 0062): its tokens count, but its size is not the context's. |
| `compacting` | The conversation is being shortened (RFC 0062): `reason`, `size`, `too_long` or `user`. |
| `compacted` | It was shortened: `reason`, `before_tokens` and `after_tokens` (estimates of the request before and after), `messages` (how many are no longer sent) and `summary`, the text the model wrote, secrets hidden (see [`context.md`](context.md), "History size"). The context size is `after_tokens` until the next `usage`. |
| `images_made` | An image model made images (RFC 0047): its `provider/model`, `images`, and the `input_tokens` and `output_tokens` it reported (left out when `0`). Not a `usage`: it is no request of the chat model and does not change the context (see [`tools-images.md`](tools-images.md)). |
| `error` | A provider or session error that ended a request or turn. |
| `retry` | A model request failed and is tried again: the attempt (from 1), `max_retries` and the reason. |
| `turn_end` | The turn ended: done, cancelled, limit reached or failed. |
| `agent_changed` | The session's agent changed: `from`, the agent before, and `agent`, as read from its file then: name, source, file, instructions, model, temperature, steps, tools left out, tool defaults and rules with their lines, colour (see [`agents.md`](agents.md), "Saving"). |
| `skills_changed` | The active skills changed: `added`, the skills turned on with their directory and text, and `removed`, the names turned off (see [`skills.md`](skills.md)). |
| `instructions` | The project instruction files changed since the last such event, or came at a first turn: `files` (each with `source`, `file`, `chars`, `cut`, `hidden`, `hash` and `change`) and `removed`; names and sizes, never the text (see [`context.md`](context.md), "The event"). |
| `todo_changed` | The model's task list, whole, as `items` with `text` and `state` (`pending`, `active`, `done`); it replaces the last one, and an empty list clears it (see [`tools-model.md`](tools-model.md), "todo"). |
| `undone` | The last `turns` turns were undone (RFC 0045): `first`, the number of the first one, its message as `text` and `images`, and `context_tokens`, the context size now. A client drops the entries of those turns that it still shows, from the message of the first one on, live and in a replay. The log keeps them. |
| `model_changed`, `renamed`, `ended` | Session settings and lifetime; `model_changed` has the new model and, as `from`, the old one (none in a log of an older `sprcode`); `ended` has a reason: `killed`, `failed`, `server stopped`. |

The `models` request answers with the models of the server's configuration, in
config order (`model`, `provider`, `name`, `id`, `context_window`, `default`,
`key` as in `sprcode models --json`, without running `api_key_cmd`), the path of
the user config file, and `default_from` (`user`, `project`, `env`): what sets
the default. It may name a `workspace`; then the default is the one new
sessions there get, with that workspace's project file. Both fields are
optional on the wire, so the protocol version stays the same.

Before a request uses the configuration, the server compares the user file's
stamp with the one it read and reloads it if it changed (with
`config_reloaded`), as the 2 s poll does; so a file saved just now counts at
once.

The session info that `list`, `attach` and `new` answer with has the git
state of a running session's workspace (RFC 0050) as `git`: `branch` (the
short commit when `detached`), `detached`, `ahead` and `behind` against
the upstream as last fetched (absent without one), and `operation` (`merge`,
`rebase`, `cherry-pick`, `revert`, `bisect`) when one is in progress; absent
for a saved session, outside a repository, when it cannot be read and with
`[tui] git = false`. It is optional on the wire, so the protocol version
stays the same, and no event carries it, so it never goes into the session
log. The server reads it with the safe runner of `sprcode commit`
([`commit.md`](commit.md), "Git"), in calls that do not look at the work
tree or the index, at most 2 s and 64 KiB of output each time, on a task of
its own: when the session starts or is resumed; after each final
`edit_file`, `write_file`, `move_file`, `delete_file`, `generate_image` and
`run_command` call (not a denied one); at the end of a turn; and every 10 s
while a client is attached. At most one read runs at a time, and one starts
at most every 2 s; a trigger meanwhile is remembered and runs once. After
three timeouts in a row the session stops reading until the next turn
ends. `[tui] git` is read from the workspace's configuration when the
session starts and when a turn ends. Why there is no state goes into the
server's log once, and again when it changes.

The session info also counts the background commands that run now
(`background_running`, absent at 0; RFC 0056).

A session whose conversation was shortened (RFC 0062) has `compacted` in
its info: `times`, `messages` (no longer sent) and `at`, the time of the
last shortening in seconds; absent when it was not, or after an undo before
it.

The `background` request names a session, maybe one of its background
commands (`id`), and whether all its output is wanted (`full`). It answers
with the commands (id, command, start, end and when it ended, bytes of
output), the server's clock, and for the command named its `details`:
directory, pid, the bytes the model has read, and the output: the last 100
lines of its last 64 KiB, or with `full` all that is kept, with `cut` when
some is left out. The output has no escape sequences and its secrets are
hidden (see [`agent-loop.md`](agent-loop.md), "Secrets"). Reading it does
not count as read by the model. A saved session answers with no commands,
an id that is not kept without `details`.

On `attach`, the session first sends its event log, then live events, so a
client that attaches late shows the same conversation as one that was there
from the start (see [`tui-sessions.md`](tui-sessions.md), "Switching sessions"). The log is
kept in memory, whole, while the session runs, and on disk without the
streamed pieces; a resumed session replays it from disk.

The `session_status` request names a session, running or saved, and answers
with its full status: the session info; its statistics, counted from the log
(tokens, context size, turns by how they ended, requests, retries, errors, tool
calls per tool and final state, answers per kind and per client, model
changes, time in `working`, last activity, and the running turn's progress);
the attached clients; the background commands of a running session (id,
command, start, end, bytes of output; RFC 0046); the session directory as
shown and its size; the extra
directories of the workspace and whether they exist; the active skills
with their estimated tokens, and whether each changed on disk or is not found
any more; the model as configured
now (with API, base URL, `temperature`, `max_output_tokens`, `max_retries`), or
none when it is no longer configured; the limits in effect for the workspace;
the server's clock and its `status`; for a running session the git state's
extra parts (`git`: the upstream's short name, when it was last read, and
why there is none: `not a repository`, `git not found`, `timed out`,
`turned off`, or git's error). A saved session is counted from its
`events.jsonl` and stays saved (see [`sessions.md`](sessions.md),
"Statistics").

The `global_stats` request has a `range` (`7d`, `30d`, `all`) and the client's
`offset` from UTC in seconds, and answers with statistics over the logs of all
saved sessions (see [`sessions.md`](sessions.md), "Statistics over all
sessions"): the range as its first and last day (days since 1970 in the
client's time zone); the sessions active in the range, saved and running; the
totals (turns by how they ended, requests, retries, errors, tokens, time in
`working` and stretches without a time); per model its name, whether it is
configured now, sessions, requests, input and output tokens, most tokens first;
the input and output tokens of each day of the range, empty days included;
the tokens without a date; the logs skipped; and the server's clock. Weeks and
months for a chart are made by the client. It came with protocol 7.

The `lsp_status` request answers with the language servers of the pool
(see [`config.md`](config.md), "LSP"): each with its name, its root
(absolute), its state (`starting`, `indexing` with the last percentage,
`ready`, `stopped`, `failed` with the reason), the names of the sessions
that used it, and the last lines of its standard error. `lsp_restart`
(name and root) stops a server, forgets its crashes and starts it again;
`lsp_stop` stops it, and it starts again when the model uses it. Both
answer like `lsp_status`. A deleted session is removed from the servers'
lists. They came with protocol 8, as the `lsp_start` details of a
permission question (see [`tools.md`](tools.md), "Questions").

The `mcp_status` request answers with the MCP servers of the user file
(see [`tools-mcp.md`](tools-mcp.md), "Status"), in file order, one entry
per process: its name, its workspace (absolute; absent for a server
without a process), its state (`stopped`, `starting`, `ready`, `failed`
with the `reason`), the names of the sessions that used it, the names of
the tools offered, the tools left out (`left_out`, each with `name` and
`reason`), and the last lines of its standard error. Text from the MCP
server is free of escape sequences and control characters. `mcp_restart`
(a name) stops all processes of a server, forgets their exits and starts
them again, and answers like `mcp_status`, with `errors` for the processes
that did not start; `mcp_stop` (a name) stops them, and they start again
when a session needs them. A name not in `[mcp]` is a `usage` error, and so
is `mcp_restart` of a server that has no process. They came with protocol
20 and the feature `mcp`.

The `instructions` request names a session and answers with `text`, what
the model got as project instructions at the session's last turn (secrets
hidden; left out before a turn since the session was loaded, and for a
saved session), and `files`, the entries of the last `instructions` event.
`session_status` has `instructions`: `on` (`[context] instructions` of the
configuration now), `files`, and `left_out` (each with `source`, `file` and
`reason`; known after a turn); a saved session has the files of its log.
They came with protocol 21 and the feature `instructions` (RFC 0038; see
[`context.md`](context.md), "Status and the text").

The `skills` request names a workspace and, optionally, a session, and
answers with the skills the server finds there (see [`skills.md`](skills.md)):
each with its name, description, directory, source (`config`, `project`,
`user`) and the directory that shadows it; the directories searched; the
warnings; the session's active skills, each with its directory, estimated
tokens, `changed_on_disk` and `missing`; and the server's home directory, for
showing paths. `set_skills` names a session and the whole new list of active
names and answers like `skills`; an unknown name is a usage error that lists
the found names. `new` takes `skills` too: an unknown one refuses the session.
They came with protocol 9, with the `skills_changed` event.

The `agents` request names a workspace and, optionally, a session, and
answers with the agents found there (see [`agents.md`](agents.md)): each
with its name, description, mode, source, file, model, tools left out, tool
defaults and rules as text, and whether it is hidden, widens permissions,
replaces a built-in agent or is shadowed and by what; the directories
searched; the warnings; the session's agent with `changed_on_disk` and
`missing`; and the server's home directory. `set_agent` names a session and
an agent, reads its file, sets it, and answers like `agents`; an unknown
name is a usage error that lists the names found. `new` takes `agent` too:
an unknown one refuses the session; without it, `agents.default` is used.
A session's info has its `agent` (`build` when none was set). `import`
answers also with `dropped_agent_rules`, the `allow` rules and tool
defaults of the session's agent it left out. They came with protocol 17.

`changes` of a `tool_call` (RFC 0065) has `files`, each with `path` (relative
to the workspace), `kind` (`created`, `changed`, `deleted`, or `renamed` with
`from`), the numbers of lines `added` and `removed`, and where there are any
`diff` (the hunks of a unified diff, without `---` and `+++`) and `note` (why
there is no diff, or a changed mode); and `more`, the number of files left
out of the list. Without changes, or when they are not known, it is missing.
See [`tools-run.md`](tools-run.md#changes-of-a-command).

`undo_plan` answers with `undo_plan`: `id`, `turns`, `message`, and the lists
`put_back`, `delete`, `move_back`, `by_commands` (each with the `command` and
its own `put_back` and `delete`; RFC 0066), `changed_later`, `lost` (each with
`path` and `why`), `commands` and `stopped`; an empty list is left out. `undo_apply`
answers with `undone`: the `text` and the `images` (in base64) of the message
of the first undone turn, and `failed`, the paths not put back. If something
changed since the plan, it does nothing and answers with a new `undo_plan`
that has `stale: true`. See [`sessions.md`](sessions.md#undo).

`compact` (RFC 0062) answers with `done` once the session starts to
shorten its conversation; `compacting`, then `compacted` or a notice
follow. It is no turn: the state is `working`, then `idle`, without
`turn_end`, and `cancel` stops it. Refused with `failed` while a turn runs
(`a turn is running; cancel it first`) and when there is nothing to
shorten (`nothing to shorten yet`). See [`context.md`](context.md),
"History size".

`permissions` (RFC 0064) answers with `permissions`: the session's
`workspace`; `rules`, in the order they win (`deny`, `ask`, `allow`, each
in the order of their sources, then one row per tool for its default),
each with `action`, `rule` (`run_command(cargo test)`; a tool's name for a
default), `source` (`config.toml:31`, `agent plan`, `session`,
`saved (workspace)`, `saved (everywhere)`, `built-in`, `default`),
`file` (the file to change, for a rule of a file or an agent file),
`except`, and for a saved rule `saved` with its `scope` and the date
`added`; `saved_file` (none with `saved = false`), `saved_error` (why no
saved rule is used) and `left_out` (why single saved rules are left out).
`remove_saved_rule` removes the saved rule of the session's workspace
(`scope: "workspace"`) or the one for every workspace (`"everywhere"`) and
answers like `permissions`; a rule that is not saved there is a `usage`
error. There is no request that adds a saved rule: only an answer does.
See [`config-permissions.md`](config-permissions.md), "Saved rules".

The session list has the state `saved` besides `idle`, `working` and
`waiting`: a session on disk, not loaded. `status` reports the sessions,
how many run, and how many are busy (`working` or `waiting`).

All texts in messages are UTF-8 and carry no colour or layout; clients
render them.

## Bridges

Programs released apart from `sprcode` connect as bridges (RFC 0055): kind
`bridge` and `bridge: 1` in the `hello`, without the exact `version`. A
`bridge` they do not speak (or one that is not a number) gets `error` with
`code: "unsupported"` and the versions spoken, and the connection closes.
`sprcode`'s own clients send the exact `version`; a client of another kind
that sends `bridge` too is checked by its `version`.

**The contract of bridge version 1:** every message, request, event,
notice, payload and field of protocol 19 keeps its name, type and meaning.
New ones, and new values of enumerations, may come in any release; a
client ignores what it does not know (see "Skipping the unknown"). Anything
else needs bridge version 2, and the server then speaks both for at least
one release. `tests/protocol/v1/` holds a saved line of each kind; each
must still parse and keep its fields when written again, and a line is
never edited after its release.

The contract is about messages, not their framing. Over the Unix socket a
message is one line; a later transport (a WebSocket for a web client)
carries one message per frame and needs no new bridge version.

A client checks `features`, not the protocol number. They are named as the
server gains them: `seq` (event numbers, stable session ids, `attach
since`), `client_id` (safe retries of `send`), `watch` (see "Watching all
sessions"), `labels`, `mcp` (the `mcp_*` requests, RFC 0057),
`instructions` (the `instructions` request and event, RFC 0038),
`undo` (`undo_plan`, `undo_apply` and `undone`, RFC 0045), `compact`
(the `compact` request, the `compacting` and `compacted` events, RFC 0062),
`saved_rules` (`save` in an answer, `permissions` and `remove_saved_rule`,
RFC 0064), `undo_commands` (`by_commands` in `undo_plan`, RFC 0066; a client
that does not know it must not hide that undo changes more files than it
lists), `command_changes` (`changes` in `tool_call`, RFC 0065). A bridge that does not send `save` gets the behaviour of before.

`new` may carry `labels`: at most 8, each 1 to 32 characters of `a-z`,
`0-9`, `.`, `_` and `-` (another is a `usage` error). They are saved with
the session, kept by resume, export and import, shown in `SessionInfo`
(`labels`) and `session_state`, and never change. `list` with `label` lists
only the sessions that have it (`sprcode ls --label`). A program finds its
sessions by them; they give no rights.

A `send` may carry `client_id`, 1 to 64 printable ASCII characters (another
is a `usage` error). The session keeps the last 64 in `session.json`, so a
retry after a restart is safe too: a `send` with one it knows is answered
`done` with `duplicate: true` and queues nothing. The `user_message` event
carries the `client_id`. Export leaves the kept ids out.

Each connection has a number, `connection` in the server's `hello`: the
server's start time in milliseconds, plus one for each connection after
the first, so a restart does not give it out again. `user_message` and an
answered `question_closed` carry the `connection` the message or the
answer came from, next to the client's name, so two clients of the same
name are told apart.

## Watching all sessions

Only an attached client gets a session's events. A program that shows
every session, a panel, uses `watch` instead (RFC 0055):

- `watch` with `on: true` or `false` starts or stops server-wide notices:
  `session_state` (the session's id, name, state and labels), when a
  session starts, resumes, changes its state or is renamed;
  `question_opened` (the session's id and the question as in the
  `question` event, with `plain`); `question_closed` (the session's id,
  the question's id and how it closed, as in the `question_closed`
  event); `session_ended` (the session's id, name and the reason).
  `session_created` comes to every client already.
- Turning it on first sends a `session_state` for every session, saved
  ones too, and a `question_opened` for every open question. Each running
  session sends its own, so they stay in order with what follows. The
  response to `watch` comes once every session has sent its own: what came
  before it is the whole state.
- A notice may come twice around the response: `session_state` replaces
  what the client knows of the session, and a question is known by its
  id. After a connection is lost, `watch` starts again with the whole
  state; there is no number across sessions to go on from.
- A watcher answers without attaching, with the `answer` request and its
  checks. A client with `answers: false` gets questions without choices.
- `watch` shows nothing that `list` and `attach` do not.

## Skipping the unknown

A message, request, event, notice or payload the reader does not know is
passed over, not fatal (RFC 0055). The server, after `hello`:

| The server reads | It answers |
|------------------|------------|
| A `request` with a command it does not know | `response` with `unsupported` |
| A known command with wrong or missing fields, or without a command | `response` with `usage` |
| A message with a `type` it does not know | Nothing; it is logged |
| A second `hello` | `error` with `invalid`; the connection goes on |
| A line that is no JSON object with a `type`, a `request` without an id, a line over 16 MiB | `error` with `invalid`, and the connection closes |

Fields a reader does not know are ignored. A client reads a message, event,
notice or payload it does not know as unknown: one whose `type` or kind is
new, and one with a nested value it does not know (a new state, a new
choice), as a whole. `sprcode`'s own clients log an unknown value; for
them it is a bug. The saved log stays strict: an event it does not know
fails the load, because it may hold rules (see [`sessions.md`](sessions.md),
"Persistence").

Requests of one connection are handled one after another, and their
responses come in the order they were sent; events and notices may come
between them. A request id is chosen by the client and only compared with
the response's.

## Errors

An error reply has `message`, for people, which may change, and `code`,
for programs:

| Code | When |
|------|------|
| `usage` | The request is wrong: a bad name, an unknown model, agent or skill, a wrong field |
| `config` | The configuration is not valid |
| `unsupported` | An unknown command |
| `unknown_session` | No session has that name |
| `session_ended` | The session ended while the request ran |
| `name_taken` | Another session has that name |
| `unknown_question` | The question is not open, or closed without an answer |
| `already_answered` | Another client was first |
| `invalid_answer` | The question does not accept it; it stays open |
| `failed` | Everything else; also how a client reads a code it does not know, and an older server's error |

`usage` is `true` with the codes `usage` and `config`; the command then
exits `2`.

The `error` message that closes a connection has a `code` too:
`version` (an exact version that differs), `invalid` (see "Skipping the
unknown") and `lagging`: a client more than 4096 live messages behind
gets it as its last message and is closed (see
[`architecture.md`](architecture.md), "Concurrency"); it connects again
and goes on from where it was.
