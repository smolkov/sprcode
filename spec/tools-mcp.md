# Tools: MCP servers

`sprcode` speaks the client side of the Model Context Protocol (MCP), tools
only (RFC 0057). The user file names MCP servers; the sprcode server starts
them, does the handshake, lists their tools, calls a tool and cancels a
call, starts a server that exited again once, and shows their state in
`sprcode mcp` and the MCP tab of the status box. What the tools mean to a
turn (their names for the model, permissions, questions, results as the
model sees them) is RFC 0054; until it is built, no tool of an MCP server
reaches the model.

## Servers

`[mcp.servers.NAME]` in the user file names a server (see
[`config.md`](config.md), "MCP"): its command, extra environment
variables, the timeout of a call and when it starts. A project file, an
agent file, a skill or an imported session cannot add or change one.
`sprcode mcp add` and `remove` write the table from the command line (RFC
0061, see [`command.md`](command.md), "sprcode mcp"); they refuse inside
a command of a session.

- **One process per server and workspace**, shared by the sessions of that
  workspace, like the language servers. The processes belong to the sprcode
  server; `sprcode run` starts none.
- **Start:** `start = "first-use"` (the default) starts it when a turn of a
  session of the workspace starts; `start = "session"` when a session of
  the workspace starts or is resumed. Both start it without delaying the
  session or the turn.
- **Stop:** when no turn started and no call ran for 5 minutes; when a
  reload of the user file changes or removes its table (the other servers
  keep running); when the sprcode server stops; and by `sprcode mcp stop`.
  A stop sends `SIGTERM` to its process group and `SIGKILL` after 2 s.
- **Exits:** a process that exits, or sends a malformed message, is
  started again on its next use. A second exit within 60 s, or a start that
  fails twice within 60 s, leaves it `failed`, with the reason, until
  `sprcode mcp restart` or a changed table.
- **Environment:** the sprcode server's environment without the provider
  keys (as for `run_command`) and without variables that start with
  `SPRCODE_`, plus `env` of its table. The working directory is the
  workspace. It does not run in the sandbox: it is the user's own program,
  and usually needs the session bus or a socket the sandbox hides.

## Transport

- Newline-delimited JSON-RPC 2.0 over standard input and output (the MCP
  `stdio` transport), one message per line; empty lines are skipped.
- A message is at most 4 MiB. A longer one, or one that is not a JSON-RPC
  message, fails the server, not the session.
- Standard error goes to the log; its last 50 lines (each cut at 1 000
  characters, without escape sequences and control characters) are kept
  for `sprcode mcp`. The last one is added to the reason of a failure.
- A request from the server is answered with the JSON-RPC error `-32601`
  (method not found), but `ping`, which gets an empty result. Notifications
  other than `notifications/tools/list_changed` are logged and ignored.
- The JSON-RPC connection is the one of the language servers, with line
  framing instead of `Content-Length` headers.

## Handshake and tools

- **Handshake:** `initialize` with the protocol version `2025-06-18`, no
  client capabilities and `clientInfo`, then `notifications/initialized`.
  A server that answers with a version other than `2025-06-18`,
  `2025-03-26` or `2024-11-05` (tools, their listing and their calls are
  the same in all three), or does not offer `tools`, fails with that
  reason. The handshake and each `tools/list` wait at most 30 s.
- **List:** `tools/list`, followed through its pages (`nextCursor`), at most
  32 pages.
- **Limits:** at most 64 tools per server and 128 over all servers of a
  workspace, in the order of `[mcp]`; a name of 1 to 64 characters of
  `[A-Za-z0-9_-]`, once per server; an input schema that is a JSON object
  schema (`"type": "object"`) of at most 64 KiB. A tool that breaks one of
  these is left out, with the reason shown by `sprcode mcp`. A description
  is cut to 2 000 characters and loses escape sequences and control
  characters other than newline.
- **Changes:** `notifications/tools/list_changed` lists the tools again;
  the pool keeps the new list.

## Calls

- `tools/call` with the tool's name and the arguments as given. The client
  checks them against nothing: its caller (RFC 0054) checks them against
  the permission rules, and the MCP server against its schema.
- **Limits:** the server's `timeout` per call (1 to 600 s, default 30).
  When it passes, or the caller cancels, the server gets
  `notifications/cancelled` with the request's id, and the call ends as a
  timeout or as cancelled. At most 4 calls per server run at once; another
  waits.
- **Result:** the `text` parts in order, one line for each other part
  (`(image left out)`, `(audio left out)`; `(content left out)` for a type
  that is not a plain word), `structuredContent` as JSON, and `isError`. An
  answer without `content` is an error. Cleaning, cutting and hiding
  secrets are the caller's.
- A server that exits during a call ends the call with an error that says
  why; the exit counts as above.

## Status

`sprcode mcp` (see [`command.md`](command.md), "sprcode mcp") and the MCP
tab of the status box (see [`tui-status.md`](tui-status.md), "MCP tab")
show, from the `mcp_status` request (see [`protocol.md`](protocol.md)),
each server of the user file in file order with its processes, in the
order they were first started; a server without one has a row without a
workspace. Each row: name, workspace, state (`stopped`, `starting`,
`ready`, or `failed` with the reason; a process that exited and starts on
its next use also shows `failed` with the reason), the sessions that used
it, the tools offered, the tools left out with the reason, and the last
lines of standard error. `mcp_restart` and `mcp_stop` act on all
processes of a server.
