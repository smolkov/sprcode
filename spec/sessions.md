# Sessions

`sprcode` can run several sessions at the same time. Sessions run in a
background process, the server, and keep running when no TUI shows them. A
TUI attaches to one session at a time; it can detach, switch to another
session, or start a new one. This works like `tmux` or `screen`, for agent
sessions.

Statements marked **(assumption)** need a decision from the user.

## Terms

| Term        | Meaning |
|-------------|---------|
| Server      | Background `sprcode` process of one user that owns all sessions and runs their agent loops and tools. |
| Client      | A process that talks to the server: a TUI, a terminal command such as `sprcode ls` or `sprcode chat`, or later a web UI (see [Questions](#questions)). |
| Session     | One conversation with the model in one workspace, with its history, settings and permission rules. It lives in the server, not in a client. |
| Attach      | Connect a client to a session: it receives the session's events (conversation, questions) and may send user input and answers. |
| Question    | A decision the session waits for: a permission question for a tool call, or a limit question. Sent to every attached client that can answer. |
| Detach      | Disconnect a TUI from its session; the session keeps running. |

## Server

- One server per user and machine. Clients reach it over a Unix domain
  socket at `$XDG_RUNTIME_DIR/sprcode/server.sock` (fallback
  `/tmp/sprcode-$UID/server.sock`). The socket directory has mode `0700`, so
  only the user can connect; a directory that belongs to another user or is
  a link is refused. A lock file `server.lock` next to the socket makes sure
  only one server runs.
- The server is started on demand: a client that finds no server starts one
  in the background and then connects. It first loads the configuration
  itself, so an invalid one is reported by the client (exit `2`) instead of
  a server that does not start. A started server leaves the terminal's
  session and ignores `SIGHUP`; `sprcode server` runs it in the foreground, for
  debugging, where `Ctrl-C`, `SIGTERM` and `SIGHUP` stop it.
- The server exits when it has had no clients and no session `working` or
  `waiting` for 60 s. Idle sessions do not keep it running: they are saved
  and resume later (see [Persistence](#persistence)).
- The server is a local, single-user process. It never listens on a network
  port.
- The server must not crash (see `AGENTS.md`, "Never crash"). An error in one
  session is reported in that session and never affects other sessions.
- Client and server exchange versioned messages. A client that does not match
  the server's protocol version gets a clear error that tells the user to
  restart the server (`sprcode server stop`).

## Session lifecycle

```
          new                 attach              detach / TUI exits
 (none) ───────▶ idle ◀──────────────────▶ attached ────────────────▶ idle / working
                  │  ▲                                                     │
       user msg   ▼  │ turn ends                                           │
                 working ──▶ waiting (question open) ───────────────────────┘
                  │
       kill      ▼
                ended
```

- **New:** a session is created with a workspace (the client's current
  directory unless given), a provider and model from the configuration
  (`default_model` unless given), and a name. The default name is the
  workspace directory name, with `-2`, `-3`, … added if it is taken.
  Names are unique per server. A name is one word: at most 64 characters,
  no spaces or control characters, not starting with `-`.
- **The last session of a workspace** is what `--continue` attaches to
  (`sprcode`, `sprcode chat`, `sprcode send`; RFC 0025): among the sessions whose
  workspace is the directory, resolved, the one with the latest `updated`
  (the last message, answer, model change or rename); on the same time,
  the one with the higher id, created later. Running, working, waiting and
  saved sessions count alike. Sessions of a parent directory or a
  subdirectory do not count. The client chooses from `list`.
- **Several sessions in one workspace** are allowed. They can change the
  same files, so `sprcode new` prints a note on standard error naming the other
  sessions in that workspace.
- **Working and waiting:** see [Background work](#background-work).
- **Kill:** ends the session and deletes its saved files and its
  [scratch directory](#scratch-directory). A running turn is
  cancelled first (same as cancelling in the TUI), then its background
  commands are stopped (see `spec/tools-run.md`, "Background commands");
  a server stop stops them too. Attached clients get
  `ended`; TUIs show "session ended" and offer the session list.
- **Failure:** if a session's task fails (a bug, a panic), the session
  sends `error` and `ended` with reason `failed` and becomes `saved` again;
  other sessions go on. Resuming it closes the turn that failed.
- Each session keeps its own history, provider and model, allow rules and
  limits. The provider and model can be changed at any time from the TUI
  (see `spec/tui-boxes.md`, "Model picker"). Allow
  rules granted in one session never apply to another.

## Scratch directory

Each session has a private directory for temporary files, outside the
workspace (RFC 0029): notes, test inputs, scripts to try something, the
full output of a long command.

- **Where:** `<runtime dir>/sessions/<key>/tmp/`, with the runtime
  directory of the [server](#server) (`$XDG_RUNTIME_DIR/sprcode`, else
  `/tmp/sprcode-$UID`). The key is the name of the session's saved
  directory, `mem-<server pid>-<id>` for a session that is not saved, and
  `run-<pid>` for `sprcode run`. The runtime directory is usually in
  memory and emptied at logout or reboot.
- **Mode:** every directory on the way has mode `0700`; one that belongs
  to another user or is a link is an error.
- **Made** at the start of each turn when it is missing: not before the
  first turn, and again, empty, when it was removed in between (a reboot,
  the user). A failure is a `notice`; the turn goes on without it.
- **Access:** an extra directory with `write` access, and a built-in
  `allow` rule for the `read` and `edit` groups in it, so the file tools do
  not ask (see `spec/config-permissions.md`, "Built-in rules"). Redirections of
  `run_command` into it, also as `$TMPDIR/…` and `$SPRCODE_TMP/…`, do
  not ask either; the command itself is checked as always. Commands get it
  as `TMPDIR` and `SPRCODE_TMP` (see `spec/tools-run.md`, "run_command"), and
  the system prompt names it.
- **Removed** with everything in it, without following links, when the
  session is killed, and when `sprcode run` ends unless `--keep-tmp` was
  given. A server stop keeps it, so a resumed session finds its files. At
  start the server removes the directories of sessions that are not saved
  any more, except those of `sprcode run` processes that still run.
- **Shown** as `tmp` in `list` (when it exists) and `sprcode ls --json`,
  as the `scratch` row of the status view with the size of its files, and
  in the run report under `scratch`.
- **Off** with `[session] scratch = false` in the user file: no directory,
  no variables, no prompt line, no rule.

## Background work

A session works in the background and waits for the user only when a
decision is needed.

- A session always runs in the server. Model requests, allowed tool calls,
  retries and errors go on the same way whether a TUI is attached or not,
  and whether the attached TUI shows this session or not.
- A session waits for the user only for a **decision**:

  | Decision | When | The session |
  |----------|------|-------------|
  | Permission question | A tool call is `ask` (see [`config-permissions.md`](config-permissions.md)). | Stops at that call until a client answers. Tool calls after it in the same answer wait too; calls before it have already run. |
  | Limit question | The turn reached its limit of model requests or tool calls. | Stops before the next model request or tool call until a client answers "continue" or "stop". **Continue** starts a new budget of the same size; **stop** ends the turn with the notice "limit reached". |

  What a question contains and how it is answered: [Questions](#questions).

  While a question is open, the session's state is `waiting`. A detached
  session waits; it never decides on its own. `sprcode ls` and the TUI session
  list show waiting sessions.
- A finished turn is not a question: when the model answers without tool
  calls (often with a question for the user in its text), the session
  becomes `idle` and waits for the next message.
- A session never waits for anything else: not for a TUI to attach, not for
  a TUI to show its output, not for errors to be confirmed. Everything that
  happened while no TUI was attached is shown on the next attach (see
  [`tui-sessions.md`](tui-sessions.md), "Switching sessions").
- While a session works, its TUI stays usable: the user can type and queue
  messages, switch sessions or detach.
- A one-shot `sprcode run` asks on the terminal when standard input is one.
  Otherwise no one can answer: a permission question counts as denied
  (allowed with `--yes`) and a limit question counts as "stop" (see
  [`command.md`](command.md)). **(assumption)**

## Several clients on one session

- A TUI is attached to at most one session at a time.
- More than one TUI may attach to the same session, e.g. from two terminals.
  All of them show the same conversation live. Each has its own scroll
  position and input. **(assumption)**
- A question (permission or limit) is sent to all attached clients that can
  answer; the first answer counts and the others close the question (see
  [Questions](#questions)).
- Messages typed in several TUIs are queued in the order the server receives
  them.

## Questions

A question is a message from the session to its clients. It carries
everything needed to decide without looking anywhere else, so every kind of
client can show it and answer it the same way: the TUI as a prompt bar, the
terminal client `sprcode chat` as lines of text (see
[`command.md`](command.md)), and a later web UI as a page. Clients only show
questions and send answers; the decision is checked and applied by the
server.

### Open questions and clients

- A session has at most one open question at a time, because tool calls run
  one after another.
- When a question opens, it is sent to every attached client that declared,
  when connecting, that it can answer. Clients that only watch (e.g. a
  second TUI in read-only mode, or `sprcode ls`) see that the session is
  `waiting` and why: they get the question with an empty `choices` list.
- A client that attaches while a question is open receives it at once, as
  part of the session's state.
- A question stays open until it is answered or the turn is cancelled. It
  never times out and is never answered by the server itself, except in
  `sprcode run` (see [Background work](#background-work)).
- The first valid answer counts. The server then sends `question closed`,
  with the answer and the client that gave it (e.g. `tui pts/3`,
  `sprcode chat`), to all clients; they remove the prompt and show the
  outcome in the conversation. A later answer to the same question is
  rejected with `already answered by tui pts/3`. Answers that arrive at the
  same time are checked one after another, in the order the server got
  them.
- Question ids (`q1`, `q2`, …) are numbered across all sessions of a
  server, so an id names one question. An answer still names its session.

### Content

Every question has:

| Field | Meaning |
|-------|---------|
| `id` | Unique on the server; an answer names it. |
| `session` | Session name and workspace (as shown, `~/ws/rust/sprcode`). |
| `kind` | `permission`, `limit` or `ask_user`. |
| `opened` | Time the question opened. |
| `turn` | Number of the turn, and how many model requests and tool calls it has used. |
| `summary` | One line for lists and notifications, e.g. `run_command: cargo test parse` or `edit_file: src/parse.rs (lines 12–14)`. |
| `choices` | The answers this question accepts (see below). |
| `plain` | The question as `sprcode chat` shows it, plain text without colours, at most 64 KiB (cut at a line, with a last line `… cut`); for a client that does not know the `kind` or its details (RFC 0055). Made when the question is sent to a client; the log does not keep it. |

A client that does not know a question's `kind` or details shows `summary`
and `plain` and may answer with any of its `choices` that needs no data:
`allow`, `deny`, `cancel`, `continue`, `stop`, `decline`. The others
(`allow_always`, `deny_message`, `reply`) need the details.

A permission question also has:

| Field | Meaning |
|-------|---------|
| `call` | Tool name, the call's id from the model, and its arguments exactly as the model sent them (JSON). |
| `details` | What the tool will do, prepared by the tool: resolved paths, the diff or new content, the command with its parts and working directory. Per tool in [`tools.md`](tools.md), "Questions". |
| `reason` | Why it asks: the deciding rule and its source (`config.toml:24`, `.sprcode/config.toml:3`) or `default for edit_file`, and the rule's `message` if it has one (see [`config-permissions.md`](config-permissions.md), "Checking order"). |
| `proposals` | Allow rules for "always", narrowest first (see [`tools.md`](tools.md), "Permissions"). |
| `text` | The model's text in the same answer before the tool call, if any, so the user sees what the model said it was about to do. |

Starting a language server (see [`tools-lsp.md`](tools-lsp.md), "lsp") is a
permission question too: `call` is the `lsp` call, `details` are of the
kind `lsp_start` (server, command, root, environment), the reason is
`starting a language server ([lsp] start = "ask")`, there are no proposals,
and its choices have no "always". Its `summary` is
`start language server rust-analyzer in ~/ws/sprcode`.

A limit question has the limit and the counts reached instead of `call`,
`details` and `proposals`.

A question from the model (`ask_user`, see [`tools-model.md`](tools-model.md),
"ask_user") has instead:

| Field | Meaning |
|-------|---------|
| `call` | `tool` (`ask_user`), the call's id and its arguments exactly as sent. |
| `questions` | The checked questions: `question`, `header`, `options` (`label`, `description`), `multiple`. |
| `context` | The model's `context`, if any. |
| `text` | The model's text before the call, if any. |

Its `summary` is `ask_user: ` and the headers joined, e.g.
`ask_user: Database, Features`.

Texts in a question are plain UTF-8; diffs are unified diffs; a client adds
colour and layout itself. Large parts (file content, long diffs) are sent in
full up to 1 MiB, with a mark when cut, so a client can show a short view
first and the whole on request. **(assumption)**

### Answers

| Choice | For | Effect |
|--------|-----|--------|
| `allow` | permission | Run this call once. |
| `allow_always` | permission | Run this call and add allow rules to the session. The answer names the rules: one of `proposals` (each is a set of rules), or rules the user typed for this tool (for `run_command` also `write_file`/`read_file` rules for its redirections). Together they must allow this call; otherwise the answer is rejected and the question stays open. With `save` (`workspace` or `everywhere`, RFC 0064) the rules are saved for later sessions instead (see [`config-permissions.md`](config-permissions.md), "Saved rules"); a rule too wide to save, a path rule for `everywhere`, or `saved = false` rejects the answer the same way. Left out: this session only. |
| `deny` | permission | Do not run the call; the model gets `denied by the user`. |
| `deny_message` | permission | As `deny`, with a text for the model: `denied by the user: <text>`. |
| `cancel` | all | Deny, and cancel the turn. |
| `continue` | limit | Start a new budget of the same size. |
| `stop` | limit | End the turn with "limit reached". |
| `reply` | ask_user | `answers`: for each question in order, `selected` (option indexes from 0) and an optional `text`. |
| `decline` | ask_user | No answer; the model is told so and the turn goes on. |

A `reply` is rejected, with the question staying open, if the number of
answers differs from the number of questions, an index is out of range or
repeated, a question without `multiple` has more than one index, an answer
has neither an index nor a non-empty text, or a text is longer than
4 000 characters.

```json
{"choice": "reply", "answers": [{"selected": [0], "text": null}]}
```

An answer names the question `id` and the choice, plus the rule or text the
choice needs. The server checks it against the open question; a wrong id,
choice or rule is rejected with a message, and the question stays open.

Before running an `edit_file` or `write_file` call that was allowed, the
server checks the file again; if it changed since the question opened, the
call fails (see [`tools-files.md`](tools-files.md), "edit_file").

### Clients

| Client | Shows a question as | Answers with |
|--------|---------------------|--------------|
| TUI | Expanded tool call and prompt bar (see [`tui-questions.md`](tui-questions.md), "Permission prompts"); a question from the model as a box ("Questions from the model"). | Keys `y`, `a`, `n`, `e`, `Esc`; in the box, the option keys. |
| Terminal: `sprcode chat` | In the conversation with the session, or alone with `--questions`: the fields as text, the diff or command, and a numbered list of choices (see [`command-chat.md`](command-chat.md)); a question from the model one question after another with numbered options. | A line on standard input, or options for scripts. |
| Terminal: `sprcode run` | The same text on standard error, when standard input is a terminal. | A line on standard input. |
| Web UI (later) | A page with the same fields. | The same answers. |

The web UI is not part of the first version (see [`readme.md`](readme.md),
"Non-goals"). The question and answer messages are designed so it needs
nothing else from the server; it would reach the server through a local
bridge that the user starts and authenticates, because the server itself
never listens on a network port. **(assumption)**

## Commands

Sessions are managed with `sprcode`, `sprcode new`, `sprcode attach`, `sprcode ls`,
`sprcode kill`, `sprcode send`, `sprcode chat` and `sprcode server`; syntax and options are in
[`command.md`](command.md). In the TUI, the session list and the `/sessions`,
`/new`, `/attach`, `/rename`, `/kill` commands do the same (see
[`tui.md`](tui.md)).

## Persistence

### Ids and event numbers

A session's `id` (RFC 0055) is its creation time in milliseconds, raised
until it is after every id given out, and is never given out again; it is
saved in `session.json` and stays over server restarts. A session saved by
an older `sprcode`, and a copied directory whose id another session has,
gets one when the server first lists it: its creation time in milliseconds,
raised until free, written back. An import is another session with an id
of its own. Events name the session by its id, as names can change.

Each event has `seq`, its number in the session, from 1 and rising; the
streamed pieces (`text_delta`, a command's output) have one too, though the
log does not keep them, so a resumed log has gaps. Lines of an older
`sprcode` are numbered in order, after the line before them. So that a
crash during a streamed answer cannot give a number twice, a session
reserves numbers 1000 at a time in `session.json` (`seq_reserved`) before
it uses them; a resume goes on after the reserved ones and after the last
saved line. If saving fails, this does not hold. The `text_delta` made up
before each saved `text_done` of a resumed log has no number.

`attach` with `since` sends only the events with a larger number, and
leaves out those without one; its response says `replay: "since"`. A
`since` beyond the last event (a number of a server before a crash, another
session) gets the whole log and `replay: "full"`, as an `attach` without
it does. The TUI and `sprcode chat` ask for the whole log: their reconnect
rebuilds everything from it.

Every session of the server is saved as it goes, so it survives a server
stop, a crash or a reboot. `sprcode run` sessions are not saved. The
[scratch directory](#scratch-directory) is not part of the saved session.
Saved text has its secrets hidden (see `spec/agent-loop.md`, "Secrets"),
also queued messages; the values stay in the server's memory only.

- **Where:** `$XDG_STATE_HOME/sprcode/sessions/<id>/` (fallback
  `~/.local/state/sprcode/sessions/`), directories with mode `0700`, files with
  mode `0600`. They hold the session's code, file contents and command
  output, as the conversation does; API keys are never written.
- **What:**

  | File | Content | Written |
  |------|---------|---------|
  | `session.json` | Format version, `sprcode` version, the session's `id`, name, workspace, `provider/model`, created and updated time, number of turns, queued messages, tokens used (`usage`), `seq_reserved`, the event numbers given out or reserved, and `labels` (RFC 0055, see [`protocol.md`](protocol.md), "Bridges"), `client_ids`, the last 64 `client_id`s of `send` (not exported; see [`protocol.md`](protocol.md), "Bridges"). | Replaced atomically (temporary file, then rename) on every change. |
  | `history.jsonl` | What the model sees: each message (text, tool calls, tool results), full tool outputs that were cut for the model, allow rules added by `always` answers (as text), and the record `compacted` of each shortening (RFC 0062). | Appended as the agent adds them. |
  | `images/` | The images of the messages (RFC 0034), one file `<sha256>.<ext>` per image, mode `0600`; `history.jsonl`, `events.jsonl` and the queue name them by hash. A file that went missing makes the image a note for the model. | Written before the line that names it, once per hash. |
  | `snapshots/`, `undo.json` | What undo needs, and an undo being applied (see [Undo](#undo)). | Before each file change of a turn. |
  | `events.jsonl` | What clients see: the event log. Streamed text is kept as whole blocks (`text_done`), a command's live output only as the call's final result; `ended` is not kept. Each line has `at`, the time it was logged in milliseconds since 1970, and `seq`, its number (see "Ids and event numbers"). An event this `sprcode` does not know fails the load: it may hold rules. | Appended as events happen. |

  Token totals are written after each model request. On resume they are summed
  from the log, which is the truth: this covers a session of an older `sprcode` (it
  lists zero until it is first resumed) and a crash between writing the event
  and writing `session.json`. The totals count cached input
  (`cache_read_tokens`) as a part of the input, shown as
  `in 412k (cached 371k)`; a `usage` event of an older `sprcode` has
  none, which counts as zero. A missing `usage` means zero, so the format stays
  `1`. A resume that changes the model logs `model_changed`.

  The session's active skills are rebuilt from the `skills_changed` events of
  `events.jsonl`, with the text saved in them (see [`skills.md`](skills.md),
  "Saving"); a log of an older `sprcode` has none. The format stays `1`.

  The session's agent is the one of the last `agent_changed` event, with
  the text and rules saved in it (see [`agents.md`](agents.md), "Saving");
  a log without one runs `build`. `session.json` has the agent's name, for
  the session list; it is left out for `build` and missing in a file of an
  older `sprcode`. The format stays `1`.

  The project instruction files the session last sent are those of the
  last `instructions` event, with names, sizes and hashes but no text (see
  [`context.md`](context.md), "The event"). A resumed session compares
  with them at its next turn, so unchanged files bring no new event; a log
  without one reads the files as new. The format stays `1`.

  A shortened conversation (RFC 0062, [`context.md`](context.md),
  "History size") adds one record to `history.jsonl` per shortening:

  ```json
  {"record":"compacted","first_kept":182,"head":"…","keeps_message":180,"at":1797182400}
  ```

  `first_kept` is the number of the first message sent after the head,
  counted from 0 among the messages of the file; `keeps_message`, when
  set, is the running turn's message, whose blocks end the head; `at` the
  time in seconds. The last such record counts; the records before it and
  every message stay, so `full_output`, export, statistics and the
  conversation work as before, and a resumed session sends the same head.
  A record whose numbers do not fit the history (a cut before a tool
  result or past the end, a kept message that is not the user's) is left
  out with the notice `a saved shortening is left out: …`. An older
  `sprcode` refuses the session. Undo cuts `history.jsonl` back; a
  shortening after that place goes with it. `session.json` keeps
  `compacted` (how often, how many messages are not sent, when), for the
  session list; on resume it is taken from the history. The format stays
  `1`.

  The configuration is not saved: it is read again on resume. One JSON
  value per line; a last line cut by a crash is left out when loading. A
  file of a newer format than the running `sprcode` reads is refused and left
  untouched.
- **Statistics:** the session counts every event as it publishes it, for
  `session_status` (see [`protocol.md`](protocol.md)).
  Images made by an image model are counted per model (`images`, RFC 0047). On
  resume, and for a saved session, which is not resumed for it, the log is
  counted again: it is the truth, and the counts are not saved. A line without
  `at` (an older `sprcode`) has an unknown time; the format stays `1`. Events that
  close a turn left open by a crash get the time of the last event, so the time
  the server was away does not count as work. `sprcode export` keeps the times.
- **Statistics over all sessions** (`global_stats`, the TUI's `/stats`): the
  server counts the log of every saved session, running ones included (each
  event is appended before it is sent). Deleted sessions and bundles that are
  not imported are not counted. A log that cannot be read is left out and
  counted as skipped.
  - **Per model:** a `usage` event carries the `provider/model` of its request
    (`model`; a log of an older `sprcode` has none). Without it, the tokens and
    requests go to the model in effect: the `from` of the first
    `model_changed`, or the model of `session.json` when the log never
    changes it; each `model_changed` sets it for the events after it. Before
    a first `model_changed` without `from`, the model is `unknown`. An
    `images_made` event (RFC 0047) counts its images and tokens for the image
    model it names, not as a request.
  - **Per day:** an event's day is its `at` in the client's time zone, which
    the request gives as an offset from UTC. A range is the last 7 or 30 days,
    today included, or all time. Events without `at` count only in all time,
    and not in a day. Time in `working` is split at the boundaries of days;
    a stretch the log leaves open runs until now for a running session and
    until its last event for a saved one.
  - **Cache:** the server keeps the count of each log, by quarter hour in UTC,
    with the size and modification time of `events.jsonl`, and counts it again
    when they change. Any range and offset is made from these counts.
- **Saved state:** a server that starts lists every saved session with the
  state `saved`, reading only `session.json`. A command that names it
  resumes it: `attach`, `send`, `set_model` (`sprcode chat NAME`, `sprcode send`,
  the TUI). `list`, `rename`, `kill` and `export` work without resuming.
  Names are unique across running and saved sessions.
- **Resume:** the history, the allow rules, the model, the number of turns
  and the queued messages come back, and the event log is replayed to
  clients as on any attach. Queued messages start one after another. The
  project file of the workspace is read again. A saved rule that no longer
  parses is left out, with a notice. If the model is no longer configured,
  resuming fails with a message; `set_model` (`sprcode chat NAME --model
  PROVIDER/MODEL`) resumes it with another one. If the workspace is no
  longer a directory, resuming fails and the session stays saved.
- **Server stop:** running sessions stop and stay saved. A running turn is
  cancelled with the reason `the server stopped`: calls not run get the
  result `not run: the server stopped`, and the notice says so. An open
  question is closed as cancelled. On resume the session is `idle`; the
  interrupted turn is not continued by itself.
- **Crash:** if the server ends without stopping its sessions (a crash, a
  power loss), resuming closes the turn that was open: every tool call
  without a result gets `not run or interrupted: the server stopped during
  this turn`, an open question is closed as cancelled, and a notice says
  that the turn was interrupted.
- **Saving fails** (disk full, no permission): the session goes on in
  memory. Its clients get one notice; saving is tried again with the next
  change. A session that could not be created on disk lives in memory only
  and says so.
- **Export and import:** `sprcode export NAME FILE` writes a running or saved
  session to one JSON file (mode `0600`), with its images in base64 and
  without its snapshots, so an imported session cannot undo its turns;
  `sprcode import FILE` adds it as a saved session, under its name made
  unique or a given one. Image names in the file must be `<sha256>.<ext>`
  and match their bytes. Session rules ("always" answers) in the file are
  left out, and `sprcode import` names each one: a file from someone
  else must not grant permissions (RFC 0035). Active skills
  (`skills_changed` events) and queued messages are left out and named the
  same way: a skill's text is trusted as the user's and its directory
  becomes readable, and a queued message would start a turn as soon as the
  session resumes (RFC 0048). The session's agent (`agent_changed`
  events) is kept, but without its `allow` rules and `allow` tool
  defaults, and it can only make permissions stricter (RFC 0036). Use them to
  archive a session or move it to another machine.

## Undo

The last turns can be undone (RFC 0045): the conversation, the files the
file tools changed and those that commands changed (RFC 0066) go back
together. `/undo [N]` in the TUI
([`tui-boxes.md`](tui-boxes.md), "Undo") and the requests `undo_plan` and
`undo_apply` ([`protocol.md`](protocol.md)) do it. It is for revising recent
work and replaces neither Git commits nor backups. There is no redo.

### Snapshots

Each turn of a saved session has a snapshot, begun before its message is
added to the history: the number of the turn, the number of records in
`history.jsonl`, the message (secrets hidden), the task list and the context
size before it, and then each change of `edit_file`, `write_file`,
`generate_image`, `move_file` and `delete_file`, in order. Changes in the
scratch directory are not recorded.

| Change | Saved before it happens |
|--------|-------------------------|
| A file written | The old bytes and mode, or that there was no file; the directories it creates |
| A move | Both paths, the directories it creates, and the file or link it replaces; not the moved content |
| A delete | Every entry: files with bytes and mode, links with their target, directories with their mode |

- It is on disk, synced, before the tool changes anything. A second write of
  the same file adds no copy, unless a move or delete came between.
- The hash of what was written is recorded, and when the turn ends, however
  it ends, the hash of each written file again. This tells what the turn's
  own commands did (`cargo fmt`) from later changes. Only regular files of at
  most 8 MiB are hashed, links not followed; anything else counts as changed.
- If saving fails, the tool still runs, the change counts as not saved, and
  the clients get one notice per session.
- `snapshots/` (mode `0700`) has one `<turn>.json` per snapshot, replaced
  atomically, and the contents as `blobs/<sha256>` (mode `0600`), shared by
  hash and checked against it when read.

| Limit | Value | Beyond it |
|-------|-------|-----------|
| Turns | The last 20 | The oldest snapshot goes |
| One file | 8 MiB | Not saved; in a deleted directory only that file |
| One session | 256 MiB | The oldest snapshots go; a change that does not fit alone is not saved |
| Age | 30 days since the newest snapshot | All snapshots of the session go; the conversation stays |

Contents that no snapshot names are removed when a turn ends; the age is
checked when the server starts and once a day. When a change will not be
saved, the permission question says so (see [`tools.md`](tools.md),
"Questions").

### What commands changed

Before and after each foreground `run_command` call of a saved session the
server records the state of the workspace (RFC 0066). What differs is the
change of the command, also when it failed, timed out or was cancelled. An
edit the user makes between two commands is not the command's; one made
while it runs is, as the server cannot tell them apart.

The states are in a Git repository of the server's own,
`$XDG_STATE_HOME/sprcode/workspaces/<hash of the path>/` (mode `0700`), one
per workspace, shared by its sessions. The user's `.git` is never written.
Each state is a tree of files, links and the executable bit, kept by the
reference `refs/sprcode/<session>/<turn>/<n>-before` or `-after`; `last` is
on the newest state of a session. The snapshot of the turn names the trees,
in order with the changes of the file tools; the entry is written before the
command starts.

- Recorded are the files `list_files` finds. **Not saved** are files that
  `read_file` may not read (`.env`, a `deny` rule), over 8 MiB, that cannot
  be opened, that are neither a regular file nor a link, and names Git does
  not take (`.GIT/x`). Left out are ignored files, `.git` (a repository in
  the workspace is plain files), empty directories, and all that is outside
  the workspace. Changes of background commands and MCP tools are not
  recorded.
- The first state of a session reads every file. It is made in the
  background when a turn starts. A command that comes earlier waits for it
  at most 2 s; then it runs and is not recorded.
- `git` 2.29 or later is needed. Without it, or when it fails, commands run
  as ever and the plan names them.
- `[session] undo_commands = false` turns it off ([`config.md`](config.md),
  "Session").

| Limit | Value | Beyond it |
|-------|-------|-----------|
| Files | 50 000 | No command of the session is recorded; one notice |
| One file | 8 MiB | Not saved |
| One state, after the first | 2 s | The command is not recorded; after three states in a row that failed, none of the session, with one notice |
| One workspace on disk | 1 GiB | The oldest turns lose the states of their commands; if that is not enough, as for too many files |
| Turns, age | As the snapshots | The states go with the snapshot |

The size is checked after the first state and when a turn ends. Contents
nothing names are removed when a session is deleted, when the server starts
and once a day; without a session, the repository goes too.

### The plan

`undo_plan` answers what going back would do and changes nothing. It works
only without a running turn (`a turn is running; cancel it first`), and for
the last turns that have a snapshot (`only the last 3 turns can be undone`).
A session that is not saved cannot undo. The plan lists:

- files to put back, to delete (created in those turns) and to move back;
- **changed later:** files that are neither as the tool left them nor as the
  turn left them, and places where something is now although the turn left
  nothing there; undoing loses that;
- what cannot be put back, and why, also a file not saved that is different
  after a command (`.env (changed by ./setup.sh)`);
- **by commands:** the files that only commands changed, by command, each
  with `delete` when undo removes it. A file that a file tool changed too is
  in the lists above; each path has one result;
- the commands whose effects stay: background commands, those that changed
  nothing in the workspace, and with the reason those that were not
  recorded;
- the background commands started in those turns that still run: they are
  stopped.

**Changed later** also covers a file that was changed between two recorded
changes of the turns, when one of them is a command.

Two things are only named, as putting them back could do harm:

- A command that moved `HEAD` and changed files (`git checkout`, `git pull`,
  also `cargo fmt && git commit -a`): its files stay. `git commit` alone
  changes no files. `HEAD` of a repository inside the workspace (a submodule)
  is not looked at: a checkout there is undone as plain files.
- A file that seems new but may be older than the command stays: it was not
  saved before, the command changed a `.gitignore` or `.ignore`, or the file
  was made before the command started (by its birth time, else its change
  time) and its content is not that of a file the command removed or changed
  (`mv ~/x.csv data/`).

### Applying

`undo_apply` names the plan. If the session got a message or a listed path
changed since, nothing is done and the answer is a new plan (`stale`). While
it applies, the session is `working`; messages wait and start afterwards.

1. `undo.json` is written with the whole plan.
2. The background commands of the plan are stopped.
3. The files are put back, newest change first, replaced atomically;
   directories the changes had created are removed when empty.
4. `history.jsonl` is cut to the snapshot's records, as a new file renamed
   over the old one.
5. `undone` is added to the log, and `todo_changed` when the list differs.
6. The snapshots of those turns go, then `undo.json`.

Each step can run again with the same result. A resume that finds
`undo.json` finishes it and makes every check again; with the `undone`
already in the log, it only removes it. If a step fails while the server
runs, `undo.json` is removed, so that it cannot cut later turns.

Each path is checked just before it is changed. It stays as it is, and the
others are still put back, when it is outside the workspace and the writable
extra directories; when a `deny` rule of now (configuration and built-in)
forbids the file tool that made the change; when its directory was replaced
by a link, or a link or a directory is in its place; when it is neither what
the plan showed nor already put back; or when the saved content was changed
or the file cannot be written. `ask` rules, rules for reading and the rules
of the session's agent do not count: the user asked, not the model. A notice
names what was not put back. A directory moved back takes what is in it now
along; rules are checked for its path, not for each entry.

For what a command changed, the rules of `write_file` count for a file put
back and those of `delete_file` for one deleted. The server reads each
content from the repository, checks it against its name and writes it
itself. A file that is there keeps its mode, except the executable bit; a
deleted one gets the mode it had. Directories a command made stay, maybe
empty, unless a file was in their place.

### What stays

| | After undo |
|---|---|
| "Always" rules given in those turns | Gone |
| Task list, context size | As before the first undone turn |
| Model, agent, skills, name | Stay |
| Tokens and statistics | Stay: they were spent |
| The log | Keeps the undone turns, followed by `undone`; clients hide them. Undo hides, it does not erase |
| Turn numbers | Go on rising; a number is not used again |

## Open questions

1. Should a detached session that waits for an answer notify the user
   (desktop notification, terminal bell in other attached TUIs)?
2. Is a limit on the number of sessions running at the same time wanted, to
   bound API cost?
