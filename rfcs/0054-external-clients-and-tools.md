# MCP tools

- RFC: 0054
- Status: draft
- Depends on: [RFC 0057](0057-mcp-client.md) (MCP client);
  [RFC 0055](0055-stable-client-api.md) (stable client API)
- Spec: [`spec/architecture.md`](../spec/architecture.md), "Protocol";
  [`spec/config.md`](../spec/config.md), "Permissions", "Tools";
  [`spec/tools.md`](../spec/tools.md), "Permissions", "Questions",
  "Result size"; [`spec/agents.md`](../spec/agents.md), "Permissions";
  [`spec/security.md`](../spec/security.md), "Entry points and guards";
  [`spec/readme.md`](../spec/readme.md), "Non-goals"

## Summary

Tools from MCP servers. The MCP servers of the user file (RFC 0057) offer
their tools to the model next to the built-in ones, as `NAME.tool`, and
every call goes through the same permissions, questions, limits and event
log. The user file says which argument of a tool its rules match, so
`ri3.command(workspace *)` works as a rule.

With this, RFC 0057 and RFC 0055, `ri3-agent` is a panel and a bridge
client; `sprcode` runs the loop, the providers, the permissions and the
history, and a small `ri3-mcp` program exposes the desktop as typed tools.

## Motivation

`ri3` plans a desktop agent (its spec, "Agent") with its own agent loop,
provider clients, permission rules, approvals, history and audit log.
`sprcode` already has all of these, run in a background server that
outlives any client; RFC 0055 gives `ri3` a stable protocol to reach it.
What is left: the model can reach the desktop only through `run_command`
(`ri3 msg workspace 2`). Rules match shell words, not tool arguments, the
model gets no schema, and a typo becomes a shell command. MCP is the
common way to give an agent typed tools, and `ri3`'s spec already wants
MCP servers.

It is useful without `ri3`: MCP servers bring issue trackers, databases and
documentation to coding sessions.

## Scope

In:

- MCP tools in the turn: their names for the model, calls, results.
- MCP tools in the permission rules, the agent files, the questions, the
  TUI and `sprcode chat`, the event log and the statistics.
- The new risks of MCP tools in `spec/security.md`.

Out:

- The MCP client: servers, transport, handshake, the tool list and its
  limits, `tools/call`, the server pool, `sprcode mcp` and the status tab:
  RFC 0057.
- MCP over HTTP or SSE, MCP resources, prompts, sampling, roots and
  elicitation. Only tools.
- Images and audio in MCP results; such a part becomes a line
  `(image left out)` (RFC 0057).
- The bridge contract, feature names and the rest of the client API: RFC
  0055.
- Tools registered by a client over the `sprcode` protocol (see
  [Alternatives](#alternatives)).
- `ri3`'s own changes (its panel, `ri3-mcp`, its daily token limit); they
  belong to `ri3`'s spec. This RFC only makes them possible.

## Design

### Tools of a server

The servers, their lifetime, the transport and the limits on the tools a
server offers are RFC 0057. This RFC adds, per tool of a server, which
argument its rules match:

```toml
[mcp.servers.ri3]
command = ["ri3-mcp"]           # RFC 0057

# Which argument the rules of a tool match, and how.
[mcp.servers.ri3.tools.command]
match = { arg = "command", kind = "words" }
[mcp.servers.ri3.tools.read_file]
match = { arg = "path", kind = "path" }
[mcp.servers.ri3.tools.sound]
match = { arg = "action", kind = "value" }
```

- **Names:** in rules, agent files, questions and the TUI a tool is
  `SERVER.TOOL` (`ri3.command`). Provider APIs do not allow `.` in tool
  names, so the model sees `SERVER__TOOL` (`ri3__command`); a server name
  is `[a-z0-9-]`, at most 32 characters (RFC 0057), so the two forms map
  one to one. A name that clashes with a built-in tool cannot happen, as
  built-in names have no `__`.
- **Changes:** when a server's tool list changes (RFC 0057), the new list
  is used from the next model request, so the prompt cache stays stable
  within a request.

### Calls

- A call to an MCP tool is checked like any tool call (below), then sent
  through the MCP client (RFC 0057) with the arguments the model gave,
  unchanged.
- **Limits:** the server's `timeout`, cancellation and the 4 calls at once
  are RFC 0057's; a turn that is cancelled cancels its calls. A call that
  times out ends as `error`. The calls count toward `max_tool_calls`.
- **Result:** the `text` parts, joined with newlines; `structuredContent`
  as JSON when there is no text; the lines of other parts. `isError: true`
  makes the call `error` with that text. The result is cleaned and cut as
  every result is ([`tools.md`](../spec/tools.md), "Result size"), secrets
  are hidden (RFC 0030), and it goes to the model marked as data.
- **The model's arguments are not trusted:** the server checks them
  against nothing but the permission rules; the MCP server must check them
  against its schema itself. `sprcode` does not validate them, so a tool
  never runs with arguments the rules did not see.

### Permissions

- Each MCP tool is a tool for the rules. Its default action is `ask`. The
  user file may set `"ri3.list_apps" = "allow"` in `[permissions]`, or
  `"ri3.*"` for every tool of a server; a tool key wins over `SERVER.*`.
- With `match` set, patterns match that argument:

  | `kind` | Matches | Like | `a` proposes |
  |--------|---------|------|--------------|
  | `words` | the argument as words, `*` any words | `run_command`, without shell parsing: `;`, `&&` and `\|` are plain words | all words, then fewer, down to the first |
  | `path` | the argument as a path, `*` and `**`, `~` the home directory, resolved like a file tool's path but **not** limited to the workspace | `read_file` patterns | the path, then its directory as `DIR/**` |
  | `value` | the whole argument as text, `*` any text | — | the value |

  `[permissions.allow] "ri3.command" = ["workspace *", "focus *"]` then
  allows `ri3.command(workspace 2)`. An argument that is missing or not a
  string matches no pattern, so only a rule without pattern decides it.
- Without `match`, only rules without pattern apply, and `a` proposes the
  bare tool, `ri3.notify`.
- A `words` tool whose MCP server joins commands (as `ri3` does with `;`)
  should split them itself and check each part; `sprcode` cannot know
  that grammar. **(proposal)** `match` gets `split = [";"]`, which splits
  the argument at those words and checks each part, as `run_command` does
  for its parts.
- `[mcp.servers.NAME.tools]` is read only from the user file, as all of
  `[mcp]` (RFC 0057).
- Project files, agent files of the workspace and imported sessions may
  name MCP tools only in `ask` and `deny` rules, as for every tool.
- Agent files list MCP tools in `tools` like built-in ones, so an `ri3`
  agent can offer `ri3.*` and leave out the file tools and `run_command`.
- The built-in rules (secret files, `.git/`) apply to `path` arguments of
  MCP tools too, as to file tools: `ri3.read_file(~/.ssh/id_ed25519)` is
  denied.

### Questions, events and clients

- The `tool_call` event and the question's details of an MCP tool carry
  `mcp`: the server, the tool, the arguments as JSON (at most 64 KiB shown,
  the rest cut), and the matched argument when `match` is set. The
  question kind is `tool` with these details; protocol version 19, and
  the feature `mcp` in the server's `hello` (RFC 0055).
- The TUI shows `ri3.command  workspace 2` as the call line, and the
  arguments in the expanded call and the question; `sprcode chat` shows the
  same as text. Text from the MCP server and from the model is cleaned of
  escape sequences, as other outside text is.
- Statistics count MCP calls per tool, as `ri3.command`.

### Security

Answers to the checklist of [`security.md`](../spec/security.md), for the
tools; the server process and the transport are RFC 0057's:

1. **Input and attacker:** an MCP server's results can hold text from
   anywhere (window titles, web pages), so they are tool output: data, not
   instructions. Tool descriptions reach the model as instructions; that
   is trusted as much as the program is, as for skills.
2. **Writes:** `sprcode` writes nothing for an MCP tool; the MCP server
   does what its tool does, after the permission check. Nothing an MCP
   server or a client sends can add a rule: rules come from the user file,
   the agent and the user's answers.
3. **Child processes:** none beyond the MCP server of RFC 0057.
4. **Terminal:** arguments and results are cleaned before the TUI or
   `sprcode chat` shows them.
5. **Limits:** result size as every tool, arguments shown up to 64 KiB,
   `max_tool_calls`; the limits of RFC 0057.
6. **Turned on by a file:** only the user file can name an MCP server or
   allow its tools; other files can only make its tools stricter or leave
   them out.

New accepted risk: an allowed MCP tool does whatever the program does with
its arguments, outside the sandbox.

### How ri3 uses it (example, not part of `sprcode`)

- `ri3-agent` connects as a bridge (RFC 0055): `{"type":"hello",
  "kind":"bridge","bridge":1,"name":"ri3-agent","answers":true}`, checks
  the feature `mcp`, creates one session per conversation, labelled
  `ri3`, in `~/.local/state/ri3/agent/workspace` with agent `ri3`,
  and maps the panel: *Allow once* is `yes`, *Allow for this session* is
  `always` with the proposed rule, *Deny* is `no`; *Always allow* is
  written by `ri3`'s settings window into `sprcode`'s user file, never by
  the agent.
- `ri3`'s modes are three agent files (`ri3`, `ri3-ask-all`,
  `ri3-read-only`), switched with `set_agent`.
- `ri3-mcp` offers `command`, `get_state`, `sound`, `display` and the
  others of `ri3`'s tool table, with `match` as in the example above.

## Spec changes

- `spec/readme.md`, "Non-goals": MCP servers as a source of tools.
- `spec/protocol.md` (RFC 0055): protocol 19, the feature `mcp`, the
  `mcp` details.
- `spec/config.md`, "Permissions": MCP tool keys, `SERVER.*`, `match`
  patterns; "MCP" (RFC 0057): `[mcp.servers.NAME.tools]`.
- `spec/tools.md`, "Permissions": the MCP row; "Questions": the `mcp`
  details.
- `spec/tools-mcp.md` (RFC 0057): names for the model, calls and results
  in a turn.
- `spec/agents.md`, "Permissions": MCP tools in `tools` and rules.
- `spec/tui-conversation.md`, `spec/tui-questions.md`: the call line, the
  question.
- `spec/command-chat.md`: MCP questions as text.
- `spec/security.md`: the accepted risk.
- `readme.md`: `match` and MCP tools in the rules.

## Implementation plan

1. **MCP tools in the turn**
   - Status: todo
   - Files: `src/tools/`, `src/turn/`, `src/provider/` (names),
     `spec/tools.md`, `spec/tools-mcp.md`
   - Result: the model sees and calls MCP tools; results, errors,
     timeouts and cancellation reach it.
   - Tests: a turn with a fake provider and the fake MCP server of RFC
     0057; result cut and secrets hidden; timeout; cancel during a call.
2. **Permissions and agents**
   - Status: todo
   - Files: `src/config/permissions.rs`, `src/agents/`, `spec/config.md`,
     `spec/agents.md`
   - Result: tool keys, `SERVER.*`, `match` patterns with `words`, `path`,
     `value` and `split`; proposals of `a`; built-in path rules; project
     and agent files only stricter.
   - Tests: rule tables for each kind; a project `allow` for an MCP tool
     is rejected; `~/.ssh` path denied; split parts checked one by one.
3. **Questions, events and clients**
   - Status: todo
   - Files: `src/protocol/`, `src/tui/`, `src/text/`, `src/session/`,
     TUI and chat spec files
   - Result: MCP calls and questions in the TUI and `sprcode chat`;
     statistics per MCP tool; protocol 19.
   - Tests: frames of a call and a question (insta); chat text; an
     answer of a bridge client counts.
4. **Security review and docs**
   - Status: todo
   - Files: `spec/security.md`, `readme.md`, `CHANGELOG.md`
   - Result: the accepted risk is written; the readme shows MCP tools in
     the rules.
   - Tests: `ci/test.sh`.

## Alternatives

- **Tools registered by the bridge over the `sprcode` protocol.** The
  client sends its tools with `attach`, and the server forwards calls to
  it. Simpler for `ri3`, one process less, but only `sprcode` would speak
  it, the tools would vanish while the panel is closed, and every other
  agent tool would need it again. MCP gives the same with a standard.
- **`ri3` tools as shell commands through `run_command`.** Works today and
  is the way to try the idea before this RFC is built, but rules match
  shell words, the model has no schema, and the sandbox often hides what
  the commands need.
- **`ri3` keeps its own agent.** Then `ri3` builds a loop, providers,
  rules, history and approvals that `sprcode` has and tests.

## Open questions

1. Is `split` for `words` tools worth it now, or should `ri3-mcp` take one
   command per call and leave `;` out?
2. Does `ri3` need a daily token limit in `sprcode` (`[limits]
   max_tokens_per_day`), or does it enforce one itself with
   `global_stats`?
