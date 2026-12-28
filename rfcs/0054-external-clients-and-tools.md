# MCP tools

- RFC: 0054
- Status: draft
- Builds on: RFC 0057 (the MCP client, `done`: [`spec/tools-mcp.md`](../spec/tools-mcp.md));
  RFC 0055 (the stable client API, `done`: [`spec/protocol.md`](../spec/protocol.md))
- Spec: [`spec/tools-mcp.md`](../spec/tools-mcp.md);
  [`spec/config-permissions.md`](../spec/config-permissions.md);
  [`spec/config.md`](../spec/config.md), "MCP";
  [`spec/tools.md`](../spec/tools.md), "Permissions", "Questions",
  "Result size"; [`spec/agents.md`](../spec/agents.md), "Built-in agents",
  "Permissions"; [`spec/agent-loop.md`](../spec/agent-loop.md), "Secrets";
  [`spec/protocol.md`](../spec/protocol.md);
  [`spec/security.md`](../spec/security.md)

## Summary

The tools of the MCP servers of the user file reach the model next to the
built-in ones. In rules, agent files, questions and the TUI a tool is
`SERVER.TOOL` (`ri3.command`); the model sees `SERVER__TOOL`. Every call
goes through the permission check, the questions, the limits, the secrets
and the event log like any tool call. The user file says which argument of
a tool its rules match and how (`words`, `path`, `value`), so
`ri3.command(workspace *)` is a rule. The check fails closed: a rule can
only allow what it saw.

With this, `ri3-agent` is a panel and a bridge client; `sprcode` runs the
loop, the providers, the permissions and the history, and `ri3-mcp`
exposes the desktop as typed tools.

## Motivation

`ri3` plans a desktop agent with its own loop, provider clients,
permission rules, approvals, history and audit log. `sprcode` has all of
these in a background server that outlives any client, and RFC 0055 gives
`ri3` a stable protocol to reach it. RFC 0057 runs MCP servers and lists
their tools, but none reaches the model: today the model can reach the
desktop only through `run_command` (`ri3 msg workspace 2`), where rules
match shell words, the model has no schema, and a typo becomes a shell
command.

It is useful without `ri3`: MCP servers bring issue trackers, databases and
documentation to coding sessions.

## Scope

In:

- MCP tools in a turn: which tools a turn offers, their names and
  definitions for each provider, calls, results, secrets, cancellation.
- MCP tools in the permission rules: tool keys, `match` and its kinds,
  failing closed, proposals of `a`, project and agent files.
- MCP tools in agent files and the built-in agents.
- Questions, events, statistics, the TUI and `sprcode chat`; protocol 21.
- The new risks in `spec/security.md`.

Out:

- The MCP client, the server pool, `sprcode mcp` and the MCP tab: RFC 0057.
- MCP tools in `sprcode run` and `sprcode commit`: they have no pool, and
  `run --yes` would allow every MCP tool. **(proposal)**
- MCP over HTTP or SSE, resources, prompts, sampling, roots, elicitation.
- Images and audio in results; they stay a line `(image left out)`.
- Validating arguments against the tool's JSON schema; see
  [Alternatives](#alternatives).
- Tools registered by a client over the `sprcode` protocol; see
  [Alternatives](#alternatives).
- `ri3`'s own changes (its panel, `ri3-mcp`, a daily token limit).

## Design

### Names

- **In rules, agent files, questions, the TUI and statistics:**
  `SERVER.TOOL`, such as `ri3.command`. `SERVER.*` stands for every tool of
  a server in tool keys, rules and agent files.
- **For the model:** `SERVER__TOOL` (`ri3__command`). Server names have no
  `_` (RFC 0057), so the first `__` splits the name back without doubt, and
  no built-in tool name has `__`.
- **Provider limits:** tool names for Anthropic and OpenAI are
  `[A-Za-z0-9_-]`, at most 64 characters; Gemini wants a letter or `_`
  first. A server name must therefore start with a letter (a change to
  RFC 0057's rule: `[a-z][a-z0-9-]*`, a load error otherwise), and a tool
  whose model name is over 64 characters is left out with the reason
  `the name for the model is over 64 characters`, shown by `sprcode mcp`.
  **(proposal)**

### Tools of a turn

- **Taken once per turn.** When a turn starts, it takes the tools of the
  workspace's ready servers ([`tools-mcp.md`](../spec/tools-mcp.md),
  "Handshake and tools"), filtered by the agent and the tool keys (a tool
  whose key is `deny` is not offered, as for `ask_user`). The list stays
  for the whole turn, so every request of a turn has the same tools and
  the prompt cache holds. A `list_changed` during a turn is used from the
  next turn. **(proposal)**
- **Waiting for servers.** RFC 0057 starts the servers when a turn starts,
  without waiting. The turn waits for the servers of its workspace that
  are `starting`, at most 10 s together, before its first request. A
  server that is not ready then (still starting, `failed`) offers nothing
  this turn, and the session log gets a notice: `MCP server web is not
  ready (failed: no config); its tools are not offered this turn`.
  **(proposal)**
- **A budget for definitions.** RFC 0057 allows 128 tools with schemas of
  64 KiB each, which could put megabytes into every request. The MCP tool
  definitions of a request (name, description and schema as JSON) are at
  most 64 KiB together, filled in the order of `[mcp]` and of each
  server's list; the tools past it are left out with the reason `over the
  64 KiB of tool definitions per request`, shown by `sprcode mcp`.
  **(proposal)**
- **Definitions.** The description is the server's, cleaned and cut by
  RFC 0057, with `(MCP server SERVER)` in front, so the model knows where
  the tool comes from. The schema goes as the server gave it; the adapter
  of a provider that rejects some JSON Schema keywords removes them (the
  Gemini adapter: `$schema`, `$id`, `$defs`, `additionalProperties` and
  the others its API does not take), and a schema that still cannot be
  sent leaves the tool out for that model, with the reason.

### Calls

- A call is checked like any tool call ([Permissions](#permissions)),
  then sent through the MCP client with the arguments the model gave,
  unchanged.
- **A tool that is gone** (its server stopped, failed, or no longer lists
  it) ends as `error`: `ri3.command is not available: ri3 failed (…)`.
- **Limits:** the server's `timeout`, `notifications/cancelled` and the 4
  calls at once are RFC 0057's. A cancelled turn cancels its calls; a
  timeout ends the call as `error` (`no answer within 30 s`). MCP calls
  count toward `max_tool_calls`.
- **Result:** the `text` parts, joined with newlines, then the lines of
  other parts (`(image left out)`); `structuredContent` as JSON only when
  there is no text part. `isError: true` makes the call `error` with that
  text. Escape sequences and control characters other than newline and tab
  are removed, the result is cut as every result ([`tools.md`](../spec/tools.md),
  "Result size"), secrets are hidden (RFC 0030), and it goes to the model as
  tool output, which the system prompt calls data.
- **Secrets in arguments:** placeholders are never filled in. A call whose
  arguments hold a placeholder runs as written, and its result ends with
  `MCP tools do not fill in secrets`, as for `run_command`
  ([`agent-loop.md`](../spec/agent-loop.md), "Secrets").

### Permissions

Rules for MCP tools reuse the permission check of the built-in tools, with
one new kind of tool and three kinds of pattern. The check fails closed: a
rule only allows a call whose deciding argument it could read.

#### Tool keys and rules

- **Tool keys:** each MCP tool is a tool for the rules. Its default is
  `ask`. `[permissions]` may set `"ri3.list_apps" = "allow"` (quoted: the
  key holds a `.`), or `"ri3.*" = "ask"`; a tool key wins over `SERVER.*`.
  `deny` leaves the tool out of every request.
- **Rules:** the action tables and detailed rules take `SERVER.TOOL` and
  `SERVER.*` as keys and in `tools`: `[permissions.allow] "ri3.command" =
  ["workspace *", "focus *"]`. A detailed rule names MCP tools of one
  `match` kind only, with the patterns in `args`.
- **No groups:** MCP tools are in no group; `read`, `edit` and `web` rules
  do not apply to them.
- **Names at load time:** the tools of a server are known only once it
  runs, so a rule's tool part is checked only for its form
  (`[A-Za-z0-9_-]`, at most 64, or `*`). In the user file the server part
  must be a server of `[mcp]` (a load error otherwise, so a typo cannot
  disable a `deny`). In a project file or an agent file a server that the
  user file does not name is a warning, and the rule is kept. A rule that
  names a tool its server does not list is shown as a warning by `sprcode
  mcp` and the MCP tab: `deny ri3.comand: ri3 offers no tool comand`.
- **Representation:** `Rule.tools` becomes a list of tool references, a
  built-in `Tool` or an MCP tool (`server`, and a tool name or every tool),
  so the closed `Tool` enum stays for the built-in tools.

#### What a rule matches

`[mcp.servers.NAME.tools.TOOL]` in the user file says which argument the
rules of a tool match, and how:

```toml
[mcp.servers.ri3.tools.command]
match = { arg = "command", kind = "words", split = [";", ","] }
[mcp.servers.ri3.tools.read_file]
match = { arg = "path", kind = "path" }
[mcp.servers.ri3.tools.sound]
match = { arg = "action", kind = "value" }
```

| `kind` | A pattern matches | `a` proposes |
|--------|-------------------|--------------|
| `words` | the argument split at white space, as words; `*` is any words | for each part not yet allowed, all its words, then fewer, down to the first |
| `path` | the argument as a path, resolved as a file tool's path from the workspace (`~` the home directory), with `*` and `**`; not limited to the workspace | the path, then `DIR/**`, up one directory at a time |
| `value` | the whole argument as text; `*` is any text | the value, glob characters in brackets |

- **Without `match`,** only rules without pattern decide, and `a`
  proposes the bare tool (`ri3.notify`), the one case where `a` proposes a
  bare tool rule.
- **`split`** (for `words`) lists the words at which the argument is cut
  into parts; a separator also counts when it is glued to a word
  (`2;exec`). Each part is checked like a part of `run_command`: any part
  denied denies the call, any part that asks asks, and the call is allowed
  only when every part is.
- **Fail closed for `words`:** an argument that holds `;`, `,`, `|`, `&`,
  a backtick, `$(` or a line end that is not in `split` matches no `allow`
  pattern; `deny` and `ask` patterns still match. So `ri3.command(workspace
  *)` never allows `workspace 2; exec rm -rf ~`, whatever `ri3`'s grammar
  is. `value` patterns are matched against the whole text, separators
  included; a `value` rule of `*` allows every value.
- **The deciding argument is missing or not a string:** a `deny` or `ask`
  rule with a pattern counts as matching, an `allow` rule with a pattern as
  not matching. So `{"command": ["exec", "rm"]}` cannot slip past `deny
  ri3.command(exec *)`.
- **The other arguments:** a rule with a pattern sees only the `match`
  argument. An `allow` rule with a pattern therefore applies only when
  every other argument is a string, number, boolean or `null` and is named
  in the tool's `inputSchema.properties`; otherwise the call asks, and the
  question shows all arguments. **(proposal)**
- **Built-in rules:** the built-in path rules (secret files, `.git/`)
  apply to `path` arguments as to file tools, matched against the path as
  written and as resolved: `ri3.read_file(~/.ssh/id_ed25519)` is denied.
- **Source:** `[mcp.servers.NAME.tools]` is read only from the user file,
  as all of `[mcp]`.

#### Project files, agents and sessions

- Project files, agent files of the workspace and imported sessions may
  name MCP tools only in `ask` and `deny` rules and stricter tool keys, as
  for every tool (`config-permissions.md`, "Project files").
- "Always" in a question adds a session rule for an MCP tool as for any
  tool; it never reaches a file.

### Agents

- **OpenCode `tools`:** `tools: { "ri3.command": false }` and `"ri3.*":
  false` leave MCP tools out. OpenCode names MCP tools `SERVER_TOOL`; a
  key `SERVER_TOOL` or `SERVER_*` whose `SERVER` is a server of `[mcp]` is
  read as `SERVER.TOOL` or `SERVER.*`. **(proposal)**
- **An allow list:** `sprcode.tools`, a list of tool names and `SERVER.*`,
  offers only those tools (`ask_user` and `todo` stay unless left out). An
  `ri3` agent then offers `ri3.*` and leaves out the file tools and
  `run_command`:

  ```markdown
  ---
  description: Controls the desktop
  sprcode:
    tools: ["ri3.*", "ask_user", "todo"]
  ---
  ```

  A project agent may use it: it only leaves tools out.
- **Built-in agents:** `build` offers the MCP tools. `plan` ("reads and
  plans without changing files") does not, since an MCP tool may change
  anything.

### Questions, events and clients

- **Question details** of an MCP tool, kind `mcp`: the server, the tool,
  the arguments as JSON (at most 64 KiB shown, then cut), the `match`
  argument and kind when set, and for `words` its parts, each with its
  decision and the rule that decided, as for `run_command`. The other
  arguments that made a pattern rule not apply are named. A client that
  does not know the kind shows `plain` (RFC 0055).
- **Events:** `tool_call` carries the tool as `ri3.command`, and
  `mcp: {server, tool}` beside the arguments.
- **Protocol 21**, the feature `mcp_tools` in the server's `hello` (RFC
  0057 took 20 and the feature `mcp` for `mcp_*`).
- **TUI and `sprcode chat`:** the call line is `ri3.command  workspace 2`
  (the `match` argument, else the arguments as JSON on one line, cut); the
  expanded call and the question show the arguments as indented JSON.
  Text from the model and the MCP server is cleaned of escape sequences.
- **Statistics** count calls per tool, as `ri3.command`.

### Security

Answers to the checklist of [`security.md`](../spec/security.md). The
server process and the transport are RFC 0057's.

1. **Input and attacker:** results hold text from anywhere (window titles,
   web pages): tool output, data and not instructions. Descriptions reach
   the model as instructions and are trusted as the program is, as skills
   are; they are cleaned and cut (RFC 0057), and a changed description
   takes effect only at the next turn. Rules never depend on descriptions.
   The model's arguments are untrusted: a rule allows only what it read,
   and fails closed on separators, missing or non-string arguments, and
   unknown or structured other arguments.
2. **Writes:** `sprcode` writes nothing for an MCP tool; the MCP server
   does what its tool does, after the check. Nothing an MCP server or a
   client sends adds a rule.
3. **Child processes:** none beyond RFC 0057's servers. No MCP tools in
   `sprcode run`, so `--yes` cannot allow them.
4. **Terminal:** arguments, results and names are cleaned before the TUI
   or `sprcode chat` shows them.
5. **Limits:** result size as every tool; 64 KiB of MCP tool definitions
   per request; arguments shown up to 64 KiB; `max_tool_calls`; RFC 0057's
   limits.
6. **Turned on by a file:** only the user file names a server, sets
   `match`, or allows an MCP tool; other files can only make its tools
   stricter or leave them out.

New accepted risks:

- An allowed MCP tool does whatever its program does with its arguments,
  outside the sandbox.
- A scalar other argument named in the schema (`force: true`) can change
  what an allowed call does; the user writes a pattern rule knowing the
  tool, and `match` cannot express more.
- A server can change a tool's description between turns, so it can steer
  the model as a skill can.

### How ri3 uses it (example, not part of `sprcode`)

- `ri3-agent` connects as a bridge (RFC 0055), checks the feature
  `mcp_tools`, creates one session per conversation, labelled `ri3`, in
  `~/.local/state/ri3/agent/workspace` with agent `ri3`, and maps its
  panel: *Allow once* is `yes`, *Allow for this session* is `always` with
  the proposed rule, *Deny* is `no`. *Always allow* is written into
  `sprcode`'s user file by `ri3`'s settings window, never by the agent.
- `ri3`'s modes are three agent files (`ri3`, `ri3-ask-all`,
  `ri3-read-only`) with `sprcode.tools`, switched with `set_agent`.
- `ri3-mcp` offers `command`, `get_state`, `sound`, `display` and the
  others of `ri3`'s tool table, with `match` as in the example above,
  `split = [";", ","]` for its command grammar.

## Spec changes

- `spec/tools-mcp.md`: tools of a turn, names for the model, the
  definition budget, calls, results, secrets.
- `spec/config-permissions.md`: MCP tool keys, `SERVER.*`, rules, no
  groups, names at load time; "MCP": `[mcp.servers.NAME.tools.TOOL]`,
  `match`, server names start with a letter.
- `spec/tools.md`, "Permissions": the MCP row and its proposals;
  "Questions": the `mcp` details.
- `spec/agents.md`: `sprcode.tools`, OpenCode `SERVER_TOOL` names, `plan`
  without MCP tools.
- `spec/agent-loop.md`, "Secrets": MCP tools never get values.
- `spec/protocol.md`: protocol 21, the feature `mcp_tools`, the `mcp`
  details, `tool_call`'s `mcp`.
- `spec/tui-conversation.md`, `spec/tui-questions.md`,
  `spec/command-chat.md`: the call line, the question.
- `spec/security.md`: the entry point row of MCP servers extended; the
  accepted risks.
- `readme.md`: MCP tools in the rules, `match`, `sprcode.tools`.

## Implementation plan

The permission check comes first, so no MCP tool reaches the model before
it can be checked.

1. **Permissions for MCP tools**
   - Status: todo
   - Files: `src/config/permissions.rs`, `src/config/mcp.rs`,
     `src/permissions/`, `spec/config.md`, `spec/tools.md`
   - Result: tool references in rules; keys and `SERVER.*`; `match` with
     `words`, `split`, `path`, `value`; failing closed; the other
     arguments; built-in path rules; proposals of `a`; names checked at
     load time and warned about in `sprcode mcp`; project and agent rules
     only stricter; server names start with a letter.
   - Tests: rule tables for each kind; `workspace 2; exec x` not allowed
     by `workspace *`; a split part denied; an array argument against a
     `deny` pattern; an unknown other argument asks; `~/.ssh` denied; a
     project `allow` rejected; a user-file rule for an unknown server
     rejected.
2. **MCP tools in the turn**
   - Status: todo
   - Files: `src/turn/`, `src/tools/`, `src/provider/` (names, Gemini
     schemas), `src/mcp/`, `spec/tools-mcp.md`, `spec/agent-loop.md`
   - Result: the model sees and calls MCP tools; one list per turn; the
     wait at turn start and its notice; the definition budget; results,
     errors, gone tools, timeouts, cancellation; secrets not filled in.
   - Tests: a turn with a fake provider and the fake MCP server of RFC
     0057; a `list_changed` during a turn used at the next; a server that
     starts late; the budget leaves tools out; a result cut and secrets
     hidden; a timeout; a cancel during a call; a name over 64 characters.
3. **Agents**
   - Status: todo
   - Files: `src/agents/`, `spec/agents.md`
   - Result: `sprcode.tools`; OpenCode `SERVER_TOOL` keys; `plan` without
     MCP tools.
   - Tests: an allow list; a project agent that only leaves tools out;
     `plan`'s requests have no MCP tools.
4. **Questions, events and clients**
   - Status: todo
   - Files: `src/protocol/`, `src/events/`, `src/tui/`, `src/text/`,
     `src/session/`, the TUI, chat and protocol spec files,
     `tests/protocol/v1/`
   - Result: MCP calls and questions in the TUI and `sprcode chat`;
     statistics per MCP tool; protocol 21 and `mcp_tools`.
   - Tests: frames of a call and a question (insta); chat text; an answer
     of a bridge client counts; new contract lines read.
5. **Security review and docs**
   - Status: todo
   - Files: `spec/security.md`, `readme.md`, `CHANGELOG.md`
   - Result: a review with the `security-engineer` skill; the risks
     written; the readme shows MCP tools in the rules.
   - Tests: `ci/test.sh`.

## Alternatives

- **Validate arguments against the tool's JSON schema.** It would catch
  more than the other-arguments check, but needs a JSON Schema crate (an
  RFC of its own) for schemas the server writes, and the server must
  validate anyway. The rules check what they read; the server checks its
  schema.
- **No `match`: rules name only the tool.** Simple and safe, but `ri3`
  then asks for every command, or allows all of them.
- **A shell-like grammar for `words`.** `sprcode` cannot know each
  server's grammar; `split` and failing closed cover it without one.
- **Tools registered by the bridge over the `sprcode` protocol.** One
  process less for `ri3`, but only `sprcode` would speak it, the tools
  would vanish while the panel is closed, and every other tool provider
  would need it again.
- **`ri3` tools as shell commands through `run_command`.** Works today, but
  rules match shell words, the model has no schema, and the sandbox often
  hides what the commands need.
- **The tool list read before every request.** Fresher, but a change in
  the middle of a turn breaks the prompt cache and can take away a tool
  the model is about to call.

## Open questions

1. The other arguments of a pattern rule: only scalars named in the
   schema (proposed), any argument (an accepted risk), or a list per tool
   in `match` (`others = ["force"]`)?
2. How long a turn waits for starting servers: 10 s (proposed), the
   server's whole start time, or not at all?
3. The definition budget: 64 KiB of MCP tool definitions per request
   (proposed), or a number of tools?
4. Is reading OpenCode's `SERVER_TOOL` keys worth it, or should agent
   files use `SERVER.TOOL` only?
5. Server names must start with a letter (a change to RFC 0057's rule), or
   are such tools left out for Gemini only?
