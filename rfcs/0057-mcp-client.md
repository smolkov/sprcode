# MCP client

- RFC: 0057
- Status: done
- Spec: [`spec/architecture.md`](../spec/architecture.md), "Components",
  "Project tree"; [`spec/config.md`](../spec/config.md), "Project files";
  [`spec/command.md`](../spec/command.md);
  [`spec/tui-status.md`](../spec/tui-status.md);
  [`spec/security.md`](../spec/security.md), "Entry points and guards";
  [`spec/tools-lsp.md`](../spec/tools-lsp.md) (the server pool it follows)

## Summary

`sprcode` speaks the client side of the Model Context Protocol. The user
file names MCP servers (`[mcp.servers.NAME]`, a command speaking MCP over
standard input and output); `sprcode` starts them, does the handshake,
lists their tools, calls a tool and cancels a call, restarts a server that
exits and shows their state in `sprcode mcp` and the status box. What the
tools mean to a turn (names for the model, permissions, questions) is
[RFC 0054](0054-external-clients-and-tools.md), which builds on this one.

## Motivation

RFC 0054 brings tools of MCP servers to the model. Most of its work is
not about tools in a turn but about a child process and a protocol: a
transport, a handshake, a pool of processes with a lifetime, limits on
what a server may send, and a way to see why a server failed. That part
can be built and tested alone, against a fake server, before any tool
reaches the model; and RFC 0054 then stays about tools and permissions.

## Scope

In:

- `[mcp.servers.NAME]` in the user file: command, environment, timeout,
  start.
- The MCP `stdio` transport: newline-delimited JSON-RPC 2.0.
- The `initialize` handshake, `tools/list` with its pages,
  `notifications/tools/list_changed`, `tools/call` and
  `notifications/cancelled`.
- The limits on messages, tools, names, descriptions and schemas.
- The pool of server processes: start, stop, restart, `failed`.
- `sprcode mcp`, its requests and the MCP tab of the status box.
- The child process as an entry point in `spec/security.md`.

Out:

- Tools in a turn, their names for the model, results as the model sees
  them, permissions, agent files, questions and events: RFC 0054.
- `[mcp.servers.NAME.tools.TOOL]` (the `match` of a tool's rules): RFC
  0054.
- MCP over HTTP or SSE, MCP resources, prompts, sampling, roots and
  elicitation. Only tools.
- `sprcode` as an MCP server.

## Design

### MCP servers

```toml
[mcp.servers.ri3]
command = ["ri3-mcp"]           # argv; no shell
env     = { RI3_LOG = "warn" }  # added to a cleaned environment
timeout = 30                    # seconds per call, 1-600; default 30
start   = "first-use"           # "first-use" | "session" ; default first-use
```

- **Where:** `[mcp]` is read only from the user file. A project file, an
  agent file of the workspace, a skill or an imported session cannot add
  or change a server: that would run a program of the repository. `[mcp]`
  in a project file is a load error.
- **Names:** a server name is `[a-z0-9-]`, at most 32 characters; another
  name is a load error. RFC 0054 relies on it to map tool names one to
  one.
- **Lifetime:** one process per server and workspace, shared by the
  sessions of that workspace, like the LSP pool. **(proposal)** It is
  started when a session first needs its tools (`first-use`: when a turn
  starts) or when the session starts (`session`), and stopped when no
  session of the workspace has run for 5 minutes, on a config reload that
  changes it, and when the server stops. A server that exits is started
  again once; a second exit within 60 s leaves it `failed` until the
  user restarts it (`sprcode mcp restart NAME`), as for language servers.
- **Environment:** no provider keys and no `SPRCODE_*` variables, as for
  `run_command`; the working directory is the workspace. It does **not**
  run in the sandbox: it is the user's own program and usually needs the
  session bus or a socket the sandbox hides. **(proposal)**

### Transport

- Newline-delimited JSON-RPC 2.0 over standard input and output, the MCP
  `stdio` transport. Standard error goes to the server's log; the last 50
  lines are kept for `sprcode mcp`.
- A message is at most 4 MiB; a longer one, or one that is not JSON-RPC,
  fails the server, not the session.
- The JSON-RPC code of `src/lsp/transport.rs` is shared where it can be;
  the framing differs (lines, not `Content-Length`).
- Requests from the server to the client (sampling, roots, elicitation)
  get the JSON-RPC error `-32601` (method not found); notifications other
  than those named here are logged and ignored. **(proposal)**

### Handshake and tools

- **Handshake:** `initialize` with the MCP protocol version `2025-06-18`
  and the `tools` capability only, then `notifications/initialized`. A
  server that does not offer `tools`, or answers with a protocol version
  `sprcode` does not speak, is `failed` with that reason.
- **List:** `tools/list`, followed through its pages.
- **Tools offered:** at most 64 per server and 128 over all servers; a name
  of at most 64 characters from `[A-Za-z0-9_-]`; a description cut to
  2 000 characters and made free of control characters; an input schema of
  at most 64 KiB that is a JSON object schema. A tool that breaks one of
  these is left out with a warning in `sprcode mcp`, not offered.
- **Changes:** `notifications/tools/list_changed` reloads the list. The
  pool keeps the new list; when a turn takes it up is RFC 0054's
  decision.

### Calls

- `tools/call` with a tool's name and the arguments as given, unchanged.
  The client checks the arguments against nothing: who calls it (RFC
  0054) checks them against the permission rules first, and the MCP server
  against its schema.
- **Limits:** `timeout` per call; when it passes, or the caller cancels,
  `notifications/cancelled` is sent and the call ends as `timeout` or
  `cancelled`. At most 4 calls per server at once; a fifth waits.
- **Result:** a neutral type for the caller: the `text` parts in order,
  `structuredContent` as JSON, other parts as one line each, e.g.
  `(image left out)`, and `isError`. Cleaning, cutting and hiding secrets
  are the caller's (RFC 0054).
- A server that exits during a call ends the call as `error` with that
  reason; the restart rule above applies.

### `sprcode mcp` and the status box

- `sprcode mcp [--json]` lists the servers of the user file: state
  (`stopped`, `starting`, `ready`, `failed` with the reason), workspaces
  in use, tools offered and left out with the reason, the last lines of
  standard error.
- `sprcode mcp restart NAME` and `sprcode mcp stop NAME` act on all of its
  processes.
- The `mcp_status`, `mcp_restart` and `mcp_stop` requests back them, and
  the status box gets an MCP tab. **(proposal)**
- Text from the MCP server (names, descriptions, standard error, reasons)
  is cleaned of escape sequences before the TUI or the command shows it.

### Security

Answers to the checklist of [`security.md`](../spec/security.md):

1. **Input and attacker:** the handshake, the tool list, results and
   standard error come from a program the user configured. Its results
   can hold text from anywhere (window titles, web pages); what the model
   makes of them is RFC 0054's part.
2. **Writes:** the client writes nothing but the server's log in memory.
3. **Child processes:** the MCP server, from the user file only, as argv
   without a shell, without provider keys and `SPRCODE_*` variables,
   outside the sandbox.
4. **Terminal:** tool names are restricted, descriptions and standard
   error cleaned before `sprcode mcp` or the TUI shows them.
5. **Limits:** message 4 MiB, 64 tools per server, 128 in all, schema
   64 KiB, description 2 000 characters, timeout per call, 4 calls at
   once per server, 50 lines of standard error, one restart within 60 s.
6. **Turned on by a file:** only the user file can name an MCP server.

New row in "Entry points and guards": *MCP servers*. New accepted risk:
an MCP server runs as the user, outside the sandbox, with what its
command does.

## Dependencies

None. MCP over standard input and output is JSON-RPC, written with
`serde_json` and `tokio`, which the LSP client already uses. The `rmcp`
crate was looked at and not chosen: it brings HTTP transports and a macro
layer this RFC does not need.

## Spec changes

- `spec/readme.md`: index row for `tools-mcp.md`.
- `spec/architecture.md`, "Components" and "Project tree": `src/mcp/`.
- `spec/config.md`, new "MCP": `[mcp.servers.NAME]`; "Project files": no
  `[mcp]`.
- `spec/tools-mcp.md`, new: servers, lifetime, transport, handshake,
  calls, limits.
- `spec/protocol.md` (RFC 0055) or `spec/architecture.md`, "Protocol":
  the `mcp_*` requests.
- `spec/command.md`: `sprcode mcp`.
- `spec/tui-status.md`: the MCP tab.
- `spec/security.md`: the entry point, the accepted risk.
- `readme.md`: `[mcp]`, `sprcode mcp`.

## Implementation plan

1. **MCP transport and server pool**
   - Status: done
   - Files: `src/mcp/` (transport, pool, client), `src/config/`,
     `spec/config.md`, `spec/tools-mcp.md`, `spec/architecture.md`
   - Result: servers of the user file start, list their tools, take calls
     and cancellations, restart once, fail with a reason; `[mcp]` in a
     project file is a load error.
   - Tests: a fake MCP server written as a test binary (as for the LSP
     tests): handshake, a wrong protocol version, paging, a call, a
     timeout, a cancel, a fifth call waiting, a crash during a call, a
     too-long message, a bad tool name, `list_changed`, a request from
     the server answered with `-32601`.
2. **`sprcode mcp` and the status tab**
   - Status: done
   - Files: `src/cli/`, `src/protocol/`, `src/tui/`, `spec/command.md`,
     `spec/tui-status.md`, `spec/security.md`, `readme.md`
   - Result: list, restart, stop, from the command line and the status
     box; the entry point and the risk are written.
   - Tests: CLI output and `--json`; escape sequences in standard error
     cleaned; status tab frame (insta).

## Alternatives

- **The `rmcp` crate.** See [Dependencies](#dependencies).
- **One RFC with RFC 0054.** It was one; the protocol and the pool are
  half of its work and testable without a turn, so they are built first.
- **A shared JSON-RPC module for LSP and MCP first.** Worth it only where
  the two meet; the framing, the methods and the lifetime differ, so
  sharing is done while building, where it fits.

## Open questions

None. Answered when the RFC was accepted (2026-12-13):

1. One MCP process per server and workspace, shared by the sessions of
   that workspace, as proposed.
2. Never in the sandbox, as proposed; an accepted risk in
   `spec/security.md`.

The proposals of the design were accepted as written.

## Changes while building

- The client accepts the answer versions `2025-06-18`, `2025-03-26` and
  `2024-11-05`: tools, their listing and their calls are the same in all
  three, and many servers still answer with an older one.
- A `ping` request from the server is answered (an empty result) instead
  of `-32601`, since it is part of the base protocol.
- A server that exited is started again on its next use, as the language
  servers are, not at once. "Not used for 5 minutes" counts turn starts
  and calls.
- At most 32 pages of `tools/list` are followed.
- The tests use an MCP server in the process (as the LSP tests do) and an
  `sh` script as a real process, not a test binary.
- The status box's MCP tab is opened with `/mcp`; `Tab` now goes round
  three tabs.
