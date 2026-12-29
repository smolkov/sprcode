# Turn tools off in the configuration

- RFC: 0067
- Status: done
- Milestone: "Turn tools off" in [`todo.md`](../todo.md), "Next milestones"
- Spec: [`config.md`](../spec/config.md), "Tools", "Validation";
  [`tools.md`](../spec/tools.md);
  [`agent-loop.md`](../spec/agent-loop.md), "System prompt";
  [`agents.md`](../spec/agents.md), "OpenCode keys";
  [`config-permissions.md`](../spec/config-permissions.md), "Tool defaults"

## Summary

`[tools] disabled` in the user file names tools the model does not get.
Their definitions are not sent and the system prompt does not mention them,
so every request is smaller.

## Motivation

- Every request carries the definition of every offered tool: roughly
  9 000 to 10 000 characters, about 2 500 tokens (estimated from the
  source, not measured). The largest are `ask_user`, `lsp` and `edit_file`.
  A user who never uses some of them pays for them in each request; with a
  local model and a small window they also take room from the task.
- `deny` does not help: `run_command = "deny"` refuses the calls, but the
  model still gets the definition, and may spend a request on finding out.
  Of the permission keys only `ask_user` and `todo` leave the tool out.
- Today's other ways are per tool (`[lsp] enabled`, no `image_model`) or
  per agent (`tools: { NAME: false }`), not for every session.

## Scope

In: the key, the tools offered, the system prompt, calls to a disabled
tool, the agents.

Out:

- MCP tools: RFC 0054 decides how they are named and left out.
- Turning tools on and off from the TUI or for one session.
- Shorter definitions of the tools that stay.

## Design

Everything in this section is a **(proposal)**.

### The key

```toml
[tools]
# Tools the model does not get, in any session. Default: none.
disabled = ["fetch_url", "todo", "lsp"]
```

- The names are those of the table in `spec/tools.md`. No groups and no
  OpenCode names: the list says exactly what is missing.
- An unknown name is a load error with file and line. A name given twice
  counts once.
- User file only: a project file with `[tools]` stays a load error.
- A change applies to sessions started after it, as for the tool keys of
  `[permissions]`.

### Special cases

| Tool | Rule |
|------|------|
| `run_command` | Leaves out `command_output` too: there is nothing to read. |
| `command_output` | A load error on its own: `run_command` would start background commands nobody can read or stop. The message says to disable `run_command`. |
| `lsp` | As `[lsp] enabled = false`: no tool, no servers, no errors after an edit. |
| `generate_image` | The model does not get it; `/image-gen` still works, as the user runs it. |
| `report` | A load error: `sprcode run --report` cannot work without it, and it is offered nowhere else. |

Every other tool may be disabled, `read_file` too: a session that only
talks is a valid use.

### The request

- `Runner::tool_specs` drops the disabled tools where it drops those the
  agent leaves out. The list is fixed for the session, so the stable
  prefix (RFC 0028) is kept.
- The fixed prompt has two bullets that name tools: `read_file` before
  `edit_file`, and `ask_user`. The first is left out when either of its
  tools is disabled, the second when `ask_user` is. The `lsp` bullet
  loses "before search_files" when `search_files` is disabled.
- Definitions that point to another tool (`write_file` to `edit_file`,
  `delete_file` to `run_command`) keep their text: a call that follows
  one gets the error below.

### Calls to a disabled tool

The model may still call one, e.g. because the history of a resumed
session has such calls. The call does not run and asks nothing; its state
is `denied` and its result is
`fetch_url is not available: turned off in the configuration`.
The list of tools in the `unknown tool` error leaves out disabled tools.

### Agents

The tools a session offers are those neither the configuration nor the
agent leaves out. An agent file cannot turn a disabled tool back on;
`tools: { NAME: true }` stays ignored. When both leave a tool out, the
error names the configuration.

### Not a permission

- `deny` keeps its meaning and stays visible to the model: a tool denied by
  default may still have `allow` rules.
- Rules and tool keys for a disabled tool stay valid and do nothing, so a
  tool can be turned off and on without touching `[permissions]`.
- Disabling saves tokens; it is not a boundary. With `edit_file` off,
  `run_command` can still change files. `docs/security.md` keeps pointing
  to `[permissions]` and `[sandbox]`.

## Spec changes

- `spec/config.md`, "Files", "Tools", "Validation": the key and its errors.
- `spec/tools.md`: how a tool is turned off; the error; `unknown tool`.
- `spec/agent-loop.md`, "System prompt": the bullets that depend on tools.
- `spec/agents.md`, "OpenCode keys": disabled tools stay off.
- `spec/config-permissions.md`, "Tool defaults": `deny` against `disabled`.
- `spec/tools-lsp.md`, `spec/tools-images.md`: their special cases.

## Implementation plan

1. **The key**
   - Status: done
   - Files: `src/config/file.rs`, `src/config/mod.rs`,
     `src/config/example.toml`, `spec/config.md`
   - Result: `disabled` is read and checked.
   - Tests: a valid list, a name twice, an unknown name, `report` and
     `command_output` with file and line, `[tools]` in a project file.
2. **Tools and calls**
   - Status: done
   - Files: `src/turn/ask.rs`, `src/turn/calls.rs`, `src/turn/mod.rs`,
     `src/tools/mod.rs`, `spec/tools.md`, `spec/agents.md`,
     `spec/config-permissions.md`, `spec/tools-lsp.md`,
     `spec/tools-images.md`
   - Result: disabled tools are not offered and do not run.
   - Tests: the offered names for each special case; with an agent that
     leaves out others and one that names a disabled tool; the error of a
     call, with no question asked; `/image-gen` with `generate_image` off.
3. **The prompt**
   - Status: done
   - Files: `src/turn/prompt.rs`, `src/turn/system_prompt.md`,
     `spec/agent-loop.md`
   - Result: the prompt names no disabled tool.
   - Tests: the prompt for each bullet; without `disabled` it is the same
     text as before.
4. **Guide and measurement**
   - Status: done
   - Files: `docs/configuration.md`, `todo.md`, this RFC
   - Result: the guide shows the key and what it saves.
   - Tests: the characters of the definitions with no tool disabled and
     with `fetch_url`, `todo` and `lsp` disabled, written into this RFC.

## Measured

Characters of the tool definitions as JSON (name, description, schema), in
a session with `lsp` and `ask_user`, without an image model:

| `disabled` | Definitions |
|------------|-------------|
| none | 9 575 |
| `fetch_url`, `todo`, `lsp` | 6 975 (27 % less) |

The largest are `ask_user` (1 389), `lsp` (1 274) and `edit_file` (1 071).
Without `lsp` the system prompt also loses its bullet, about 200 characters.
Tokens were not counted: they depend on the model.

## Alternatives

- **`deny` leaves the tool out.** One key less, but it would break
  `deny` by default with `allow` rules for some calls.
- **A fourth value, `[permissions] fetch_url = "off"`.** Mixes what the
  model sees with what it may do, and the stricter-wins rule of project
  files would need a place for it.
- **A list of enabled tools.** Tools added by a later version would stay
  off without notice.
- **`[tools] fetch_url = false`.** Reads well, but tool names would share
  the table with settings such as `image_model`.

## Decisions

The two open questions of the draft, answered as proposed:

1. A project file may not disable tools: a repository could quietly make
   the agent worse.
2. `/status` does not list the disabled tools.
