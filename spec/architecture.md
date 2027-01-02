# Architecture

How `sprcode` is divided into parts, what each part owns, and how the parts talk
to each other. This file describes structure and data flow. Behaviour is
described in the topic files it links to. If this file and a topic file
disagree, the topic file wins.

Statements marked **(assumption)** need a decision from the user.

## Overview

`sprcode` is one binary that runs in one of three roles:

| Role | Started by | Lives | Does |
|------|------------|-------|------|
| Client | `sprcode`, `sprcode attach`, `sprcode chat`, `sprcode ls`, … | As long as the command | Talks to the server; shows sessions and questions; sends user input and answers. |
| Server | The first client that needs one, or `sprcode server` | Until idle for 60 s | Owns all sessions, runs their agent loops and tools, saves them and resumes saved ones. |
| One-shot | `sprcode run`, `sprcode TASK...` | One task | Runs one temporary session in its own process, without a server. |

```
  clients (one process each)                      server (one per user)
 ┌──────────────────────────┐                  ┌──────────────────────────────────────┐
 │ TUI            sprcode chat │                  │ session registry                     │
 │ sprcode ls/send/kill/new    │   Unix socket    │   ┌─ session "sprcode" ───────────────┐ │
 │ web UI bridge (later)    │◀────────────────▶│   │ state, history, session rules  │ │
 └──────────────────────────┘  versioned JSON  │   │ agent loop                     │ │
                               commands ▶      │   │   ├─ context                   │ │
                               ◀ events        │   │   ├─ provider ─ adapter ───────┼─┼──▶ provider API
                                               │   │   ├─ permissions               │ │     (HTTPS / local)
                                               │   │   └─ tools ────────────────────┼─┼──▶ workspace files,
                                               │   └────────────────────────────────┘ │     sh -c
                                               │   ┌─ session "docs" ─┐  …            │
                                               │   └──────────────────┘               │
                                               │ lsp pool (shared by sessions) ───────┼──▶ language servers
                                               │ mcp pool (by server and workspace) ──┼──▶ MCP servers
                                               │ config (loaded, watched, reloaded)   │
                                               └──────────────────────────────────────┘

  one-shot: sprcode run = client output + one session + agent loop, in one process
```

## Components

| Component | Owns | Uses | Spec |
|-----------|------|------|------|
| Config | The loaded user and project configuration; validation; reloading. | — | [`config.md`](config.md) |
| Provider | Shared request, message, event and error types; retries. | Config | [`providers.md`](providers.md) |
| Adapters | Encoding and decoding for one API type (`anthropic`, `openai-compatible`). | Provider types, HTTP | [`providers.md`](providers.md), "Adapters" |
| Tools | The tools: arguments, execution, results, question details. | Permissions (per-entry checks), file system, `sh`, LSP | [`tools.md`](tools.md) |
| LSP | Language server processes: the pool, one process per server and root, shared by sessions; JSON-RPC over standard input and output; files in sync; diagnostics. | Config | [`config.md`](config.md), "LSP"; [`tools-lsp.md`](tools-lsp.md), "lsp" |
| MCP | MCP server processes (RFC 0057): the pool, one process per server and workspace, shared by its sessions; JSON-RPC over lines on standard input and output; the handshake, tools, calls and cancellation. | Config, the LSP JSON-RPC connection | [`config.md`](config.md), "MCP"; [`tools-mcp.md`](tools-mcp.md) |
| Permissions | Rule matching, path resolution, command splitting, the decision and its reason. | Config | [`config-permissions.md`](config-permissions.md) |
| Context | Project instructions (`src/context/`); history size and truncation planned. | Config, permissions | [`context.md`](context.md) (partly) |
| Events | Session events and questions, as the loop emits them and sessions, the protocol and clients pass them on. | Tools (question details) | [`agent-loop.md`](agent-loop.md), "Events"; [`sessions.md`](sessions.md), "Questions" |
| Agent loop | One turn (`src/turn/`, `Runner`): requests, streaming, tool calls, limits, cancellation, questions. | Provider, tools, permissions, context, events | [`agent-loop.md`](agent-loop.md) |
| Session | State (`idle`, `working`, `waiting`), history, model, session rules, open question, event log, message queue. | Agent loop | [`sessions.md`](sessions.md) |
| Server | Socket, session registry, start on demand, idle exit, config reload; the LSP and MCP pools. | Session, protocol, LSP, MCP | [`sessions.md`](sessions.md), "Server" |
| Protocol | Client–server messages, framing, version handshake. | — | [Protocol](#protocol) |
| Client | Connecting, starting the server, request/response, event stream. | Protocol | [`sessions.md`](sessions.md) |
| TUI | View state: layout, scroll, expanded entries, input editor, prompts. | Client | [`tui.md`](tui.md) |
| Commands | Parsing the command line and running one command. | Client, config, commit | [`command.md`](command.md) |
| Commit | Collecting staged git changes and asking a model for a message. | Provider, config, permissions | [`commit.md`](commit.md) |

### Layers

Each component uses only components below it; nothing calls upwards.

```
 commands · TUI · sprcode chat             (clients: show and send)
 client · protocol                      (transport)
 server · session                       (state and lifetime)
 agent loop                             (one turn)
 provider · tools · permissions · context · events
 adapters · config
```

Consequences:

- **The agent loop knows no transport and no client.** It takes user
  messages, answers and cancellation as input and emits session events as
  output. The server and the one-shot mode drive the same loop.
- **Tools and permissions know no session.** They get the call, the
  workspace, the rules and a cancellation signal, and return a result or
  question details.
- **Adapters know no tools.** Tools reach them only as `ToolSpec` values
  and tool calls in the shared types (see [`providers.md`](providers.md)).

## Project tree

Where the components live in the repository. Entries marked *planned* do not
exist yet; they are added when the work on them starts. When files are added,
moved or removed, this tree is updated in the same change.

```
sprcode/
├── Cargo.toml, Cargo.lock      one crate, one binary `sprcode`
├── clippy.toml                 lint settings (never-crash rules)
├── readme.md                   front page: overview, quick start, links to docs/
├── docs/                       user guides by topic, development.md, the logo
├── AGENTS.md                   rules for the coding agent on this repository
├── todo.md                     progress per milestone
│
├── spec/                       the specification (this book)
│   ├── book.toml, SUMMARY.md   mdBook configuration and table of contents
│   ├── readme.md               introduction, terms, index, open questions
│   ├── architecture.md         this file
│   ├── command.md, tui.md, sessions.md, commit.md
│   ├── tui-*.md                the TUI's topics: sessions, conversation, questions, …
│   ├── config.md, providers.md, tools.md, tools-*.md, agent-loop.md
│   └── context.md              partly
│
├── src/
│   ├── main.rs                 entry point: parse, run, exit code
│   ├── lib.rs                  crate root; the modules below
│   ├── cli.rs                  command-line arguments (command.md)
│   ├── complete.rs             values for shell completion
│   ├── command/                one file per command, with its arguments and `run`
│   │   ├── mod.rs              `Command`: name, run
│   │   └── run.rs, new.rs, attach.rs, ls.rs, kill.rs, send.rs, export.rs, import.rs,
│   │       models.rs, skills.rs, mcp.rs, commit.rs, server.rs, completion.rs
│   │   └── chat/               sprcode chat: mod.rs (options, --list, script form),
│   │                           talk.rs (conversation), questions.rs (--questions)
│   ├── lsp/                    language servers (config.md, "LSP")
│   │   ├── mod.rs              `lsp::Error`
│   │   ├── transport.rs        JSON-RPC over Content-Length or line framing, cancellation
│   │   ├── server.rs           one process: start, initialize, progress, requests, stop
│   │   ├── docs.rs             open files, versions, positions in UTF-8 and UTF-16
│   │   ├── config.rs           built-in servers, `[lsp]` merged, project roots
│   │   ├── pool.rs             servers by name and root; idle stop, crashes
│   │   ├── fake.rs             a language server in the process, for tests
│   │   └── tests.rs
│   ├── mcp/                    MCP servers (tools-mcp.md, RFC 0057)
│   │   ├── mod.rs              `mcp::Error`, the limits, `one_line`
│   │   ├── server.rs           one process: start, handshake, tools, calls, stop
│   │   ├── pool.rs             servers by name and workspace; idle stop, exits
│   │   ├── fake.rs             an MCP server in the process, for tests
│   │   └── tests.rs
│   ├── git.rs                  the safe git runner; the git state of a workspace (RFC 0050)
│   ├── commit/                 commit messages (commit.md)
│   │   ├── mod.rs              prepare, request, clean, describe
│   │   ├── git.rs              git for a commit: root, state, staged files, subjects
│   │   ├── changes.rs          size budget and protected files
│   │   └── prompt.rs, prompt.md   agent file, system prompt, user message
│   ├── config/                 Config (config.md)
│   │   ├── mod.rs              files, precedence, validation
│   │   ├── file.rs             TOML files as written
│   │   ├── errors.rs           errors with file:line
│   │   ├── permissions.rs      loading and merging `[permissions]`
│   │   ├── secret.rs           API keys, never shown
│   │   ├── tui.rs              `[tui]` and `[themes]`
│   │   ├── lsp.rs              `[lsp]` and its checks
│   │   ├── mcp.rs              `[mcp]` and its checks
│   │   └── example.toml        example printed when no config exists
│   ├── provider/               Provider and adapters (providers.md)
│   │   ├── mod.rs              `Provider` trait
│   │   ├── types.rs            shared request, message, event types
│   │   ├── error.rs            `ProviderError`
│   │   ├── remote.rs           key, retries, streaming, cancellation
│   │   ├── http.rs             HTTP client, timeouts, status codes
│   │   ├── sse.rs              server-sent events parser
│   │   ├── anthropic.rs        adapter `anthropic`
│   │   ├── openai.rs           adapter `openai-compatible`
│   │   └── fake.rs             scripted provider for tests
│   ├── permissions/            Permissions (config-permissions.md)
│   │   ├── mod.rs              exports
│   │   ├── check.rs            checking order, decisions and reasons
│   │   ├── workspace.rs        workspace, extra dirs, resolving paths
│   │   ├── path_pattern.rs     path patterns
│   │   ├── host_pattern.rs     host patterns of fetch_url
│   │   ├── command_pattern.rs  command patterns, wrappers, pipelines
│   │   ├── shell.rs            splitting command lines into parts
│   │   └── session.rs          session rules, proposals for "always"
│   ├── tools/                  Tools (tools.md)
│   │   ├── mod.rs              specs, `prepare`, `PreparedCall::run`
│   │   ├── read_file.rs, list_files.rs, search_files.rs,
│   │   │   edit_file.rs, write_file.rs, run_command.rs,
│   │   │   move_file.rs, delete_file.rs
│   │   ├── tree.rs             walking and checking what move_file and delete_file touch
│   │   ├── jobs.rs             background commands of a session, command_output
│   │   ├── record.rs           tells the session what a file tool is about to change
│   │   ├── changes.rs          what a command changed, as the user sees it (RFC 0065)
│   │   ├── fetch_url.rs        the `fetch_url` tool: address checks, resolver, redirects
│   │   ├── html.rs             HTML as text for fetch_url, linear, on html5ever's tokenizer
│   │   ├── todo.rs             the `todo` tool: spec, check
│   │   ├── lsp.rs              the `lsp` tool, the start question, errors after edits
│   │   ├── report.rs           the `report` tool of `sprcode run --report`: spec, check
│   │   ├── question.rs         details of permission questions
│   │   ├── walk.rs             directory walking for list and search
│   │   ├── text.rs             binary files, safe writing, similar names
│   │   └── output.rs           results and their size limits
│   ├── report/                 reports of `sprcode run --report` (command.md, "Reports")
│   │   ├── mod.rs              facts from events, the report, Markdown and JSON
│   │   ├── work.md             the frame of the task
│   │   └── tests.rs
│   ├── context/                Context (context.md); history planned
│   │   └── instructions.rs     AGENTS.md: files, checks, cut, prompt section, event
│   ├── turn/                   Agent loop (agent-loop.md)
│   │   ├── mod.rs              `Runner`: construction, restore, `run_turn`
│   │   ├── handles.rs          `ModelHandle`, `SkillsHandle`, `CancelReason`, `InstructionsHandle`
│   │   ├── run.rs              requests, budget, the limit question
│   │   ├── calls.rs            tool calls, permission and LSP-start questions
│   │   ├── ask.rs              `ask_user`, `report`, the tools a request offers
│   │   ├── secrets.rs          secrets hidden and put back (RFC 0030)
│   │   ├── errors.rs           texts of provider errors, refused images
│   │   ├── stream.rs           collecting a streamed answer
│   │   ├── asker.rs            `Asker`, `PolicyAsker`
│   │   ├── input.rs            the user's message: text and images
│   │   ├── history.rs          messages and full tool outputs
│   │   ├── prompt.rs           system prompt
│   │   ├── system_prompt.md    system prompt text
│   │   └── tests/              turns against a scripted provider, by topic
│   ├── events/                 Events: what the loop emits and asks
│   │   ├── mod.rs              session events, `EventSink`
│   │   └── question.rs         questions, answers, choices
│   ├── clock.rs                today's date, seconds and milliseconds since 1970
│   ├── startup.rs              the environment, read once (RFC 0026)
│   ├── paths.rs                every directory and file, from it
│   ├── skills/                 Skills (skills.md)
│   │   ├── mod.rs              directories, priority, shadowing, active skills
│   │   ├── parse.rs            `SKILL.md`: frontmatter, body, checks
│   │   └── tests.rs            finding skills in temporary directories
│   ├── session/                Session (sessions.md)
│   │   ├── mod.rs              the actor: state, queue, event log, questions
│   │   ├── questions.rs        the open question, waiting answers, first one wins
│   │   ├── git.rs              the workspace's git state: triggers, gap, time limit (RFC 0050)
│   │   ├── store.rs            saved sessions: files, loading, repair, bundles
│   │   ├── snapshot.rs         what undo needs: snapshots of turns, their contents
│   │   ├── commands.rs         a state before and after each command (RFC 0066)
│   │   ├── changes.rs          the diffs between the two, for the user (RFC 0065)
│   │   ├── worktree.rs         the repository of the server's own that keeps them
│   │   ├── undo.rs             the plan to go back, putting files back (RFC 0045)
│   │   ├── undoing.rs          undo in the session task
│   │   └── outbox.rs           messages to one client, slow-client limit
│   ├── protocol/               messages, framing, handshake; tests.rs
│   ├── server/                 Server (sessions.md, "Server")
│   │   ├── mod.rs              socket, connections, idle exit, reload
│   │   ├── registry.rs         all sessions, running and saved, by id and name
│   │   ├── requests.rs         requests: create, resume, kill, export, import
│   │   ├── paths.rs            runtime directory and its mode
│   │   └── tests.rs            the server in-process with scripted providers
│   ├── client/                 connect, start the server, requests, events
│   │   └── connection.rs       Connection: reader and writer tasks, for the TUI
│   ├── tui/                    full-screen interface (tui.md)
│   │   ├── mod.rs              run: connect, attach, terminal, event loop
│   │   ├── terminal.rs         setup, restore, panic hook; Guard restores on Drop
│   │   ├── app.rs              App: all view state; update(Input) -> Vec<Effect>
│   │   ├── conversation.rs     entries from events, line cache per entry
│   │   ├── markdown.rs         Markdown as lines
│   │   ├── wrap.rs             styled text wrapped to terminal cells
│   │   ├── editor.rs           the input editor
│   │   ├── prompt.rs           the open question and the keys that answer it
│   │   ├── picker.rs           the model picker: models, filter, selected row
│   │   ├── skills.rs           the skills box: ticks, filter, selected row
│   │   ├── lsp.rs              the `/lsp` box: servers, selection
│   │   ├── background.rs       the `/background` box: commands, selection
│   │   ├── keys.rs             key to action, by focus
│   │   ├── style.rs            styles and symbols (Unicode or ASCII, NO_COLOR)
│   │   ├── view/               drawing only: conversation, prompt bar, input,
│   │   │                       status and session rows, popups, model picker
│   │   ├── snapshots/          expected frames (insta)
│   │   └── tests.rs            state tests and frames with TestBackend
│   ├── text/                   plain-text output for sprcode run and sprcode chat
│   │   ├── events.rs           tool lines, notices, the final answer
│   │   ├── ansi.rs             colours, used when the terminal has them
│   │   ├── conversation.rs     a conversation as streamed text (sprcode chat)
│   │   ├── question.rs         questions as text, colour, pager hint
│   │   ├── dialog.rs           answering a question line by line
│   │   ├── asker.rs            `LineAsker`: answers read as lines
│   │   └── tests.rs
│   ├── output.rs               writing command results to standard output
│   ├── log.rs                  logging to a file, the state directory
│   ├── runtime.rs              async runtimes of the commands
│   ├── sync.rs                 locking without panics
│   └── error.rs                crate error type, `Error::io`
│
└── tests/                      tests of the binary and live tests
    ├── cli.rs, completion.rs, models.rs
    ├── live.rs                 against real APIs, ignored by default
    ├── run.rs                  sprcode run against a local server
    ├── server.rs               the server and session commands as processes
    ├── configs.rs              the sample configurations load or fail as expected
    ├── configs/                sample configurations: valid/, invalid/ (with .err), project/
    └── fixtures/               recorded SSE streams per adapter
        ├── anthropic/
        └── openai/
```

Unit tests live next to their code (`#[cfg(test)]`, `config/tests.rs`,
`provider/tests_http.rs`); `tests/` holds tests that run the `sprcode` binary or
need the network. Build output goes to `target/`, the spec book to
`target/spec-book/`.

## State and ownership

| State | Owner | Others see |
|-------|-------|------------|
| Configuration | Server (one-shot: its process) | A snapshot, taken by each session when it is created and replaced on reload for new requests. |
| History, model, session rules, open question, limits | The session | Events; the full event log on attach. Saved to `$XDG_STATE_HOME/sprcode/sessions/` as it changes (see [`sessions.md`](sessions.md), "Persistence"). |
| Session list and names | Server registry | `sprcode ls`, the TUI session list. |
| Language server processes | The server's LSP pool (one-shot: its process) | `/lsp` (`lsp_status`). Which servers a session may use is the session's: the start question is asked per session. |
| MCP server processes | The server's MCP pool | `sprcode mcp` and the MCP tab (`mcp_status`). |
| Scroll position, expanded entries, unsent input, theme | Each TUI | Nobody. |
| API keys | Provider, in memory, after first use | Nobody; never logged or sent to clients. |

- A session is the only writer of its state. Clients send it commands; it
  decides, changes its state, and publishes events. Two clients therefore
  never disagree about a session; at most one of them is behind by the
  events still in flight.
- A client holds no session state that it cannot rebuild from the event
  log. Detaching or a crashed client loses nothing of the session.
- Sessions share nothing but the configuration and the server. Session rules
  never pass from one session to another (see [`sessions.md`](sessions.md)).

## Protocol

Clients and the server exchange JSON messages over the Unix socket, one per
line: `hello`, requests and their responses, session events, server-wide
notices and errors. Programs released apart from `sprcode` speak it as
bridges, with a contract that only grows. All of it is in
[`protocol.md`](protocol.md).

## A turn

```
 client             session              agent loop            provider        tools/permissions
   │ send(message)     │                      │                     │                  │
   │──────────────────▶│ state: working       │                     │                  │
   │◀── user_message ──│─── run turn ────────▶│── request ─────────▶│                  │
   │◀── text_delta ────│◀── events ───────────│◀── stream ──────────│                  │
   │                   │                      │── check call ──────────────────────────▶│
   │                   │                      │◀── ask + details ───────────────────────│
   │◀── question ──────│◀── question ─────────│  (waits)            │                  │
   │── answer ────────▶│── decision ─────────▶│── run tool ────────────────────────────▶│
   │◀── tool_call ─────│◀── events ───────────│◀── result ──────────────────────────────│
   │                   │                      │── request (with result) ─▶│             │
   │                   │        …  until an answer without tool calls  …   │             │
   │◀── turn_end ──────│◀── done ─────────────│                     │                  │
   │                   │ state: idle          │                     │                  │
```

- Calls that are allowed run without a question; denied calls get an error
  result without running. Either way, every tool call gets exactly one
  result before the next model request (see [`tools.md`](tools.md)).
- Cancellation goes down the same path: the session cancels the turn, the
  agent loop stops the stream or the running tool (`SIGTERM`, then
  `SIGKILL`), records `cancelled` results, and ends the turn.

## Concurrency

- Sessions run independently, each as its own task in the server. A slow
  model or a long command in one session never delays another.
- Within a session, everything happens in order: one turn at a time,
  messages queued while a turn runs, tool calls one after another, at most
  one open question.
- Within a turn, streaming from the provider, running a tool and listening
  for cancellation happen at the same time, so cancelling works at any
  point.
- Clients are independent of each other and of the sessions: a client that
  reads slowly gets its events late but never blocks the session. If more
  than 4096 live messages wait for it, the server sends it `error` with
  the code `lagging` and drops the connection, and the client reattaches
  and replays the log. Responses and the replayed log
  are not counted.

## Trust boundaries

What is trusted, from whom `sprcode` protects what, and the guard for each
entry point: [`security.md`](security.md). In short: the user file and the
clients are trusted; the project file, model output, tool output, language
servers, child processes, imported files and the provider's answers are
not.

## Errors

Errors are values that pass up the layers, each layer adding what it knows,
until one decides what the user sees. Nothing on the way panics or exits the
server (see [`AGENTS.md`](../AGENTS.md), "Never crash").

| Error in | Becomes |
|----------|---------|
| Tool (bad arguments, file not found, command failed) | An error result for the model; the turn goes on. |
| Provider (network, rate limit, overload) | Retried; then an `error` event, the turn ends, the session stays. |
| Session task (bug, panic) | An `error` event and `ended` for that session; other sessions go on. |
| Configuration reload | A `notice` to all clients; the previous configuration stays. |
| Client (lost connection) | The client exits or reconnects; the session goes on. |

## Extending

| To add | Change | Spec |
|--------|--------|------|
| An API type | One adapter; a new value of `api`. Nothing above the provider layer. | [`providers.md`](providers.md), "Adapters" |
| A tool | The tool, its schema, its permission check and question details, its default action. Rules and questions need no other change. | [`tools.md`](tools.md) |
| A client | Speak the protocol; render events and questions. The server and sessions need no change. | [Protocol](#protocol) |

## Open questions

1. Should the event log be bounded (e.g. by size), with older events only
   kept as history for the model, to limit server memory for long sessions?
