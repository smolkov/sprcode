# Subagents

- RFC: 0058
- Status: accepted
- Milestone: Subagents (`mode: subagent`) in [`todo.md`](../todo.md)
- Spec: [`spec/agents.md`](../spec/agents.md), "Format", "Built-in
  agents", "Permissions"; [`spec/tools.md`](../spec/tools.md);
  [`spec/agent-loop.md`](../spec/agent-loop.md), "Tool calls", "Limits",
  "Cancellation"; [`spec/sessions.md`](../spec/sessions.md), "Questions",
  "Persistence"; [`spec/protocol.md`](../spec/protocol.md);
  [`spec/tui-boxes.md`](../spec/tui-boxes.md), "Agents";
  [`spec/security.md`](../spec/security.md)

## Summary

A new tool, `agent`, lets the model of a session start a subagent: a
separate agent instance with its own conversation, which does one
bounded task (search a code base, review a change, find a cause) and
hands back its final answer as the tool result. A subagent runs as a
child session in the server, on an agent with `mode: subagent` or `all`
(RFC 0036), under the permissions of its parent and never wider. The
parent sees only the answer, not the files the child read, so its
context stays small.

## Motivation

RFC 0036 reads `mode: subagent` agents but cannot run them; agent files
written for OpenCode that rely on them do nothing. Long tasks fill the
context with search results and file contents the model needs only once;
a child that reads them and returns a summary keeps the parent's
requests small and cheap (RFC 0028). A review by a fresh conversation is
also not anchored on the parent's assumptions.

## Scope

In:

- The `agent` tool: arguments, result, permission, display.
- Child sessions: creation, prompt, model, limits, questions,
  cancellation, saving, resuming.
- Built-in subagents `general` and `explore`.
- Protocol: the child's link to its parent; TUI: the call's live line,
  the child in the Running tab, opening the child.

Out:

- Subagents that start subagents (depth is one: decision 3).
- Messages from the parent to a running child, or a child that stays for
  a second task.
- Children in another workspace or on another server.
- `.claude/agents/` files (RFC 0036, decision 2).

## Design

### The tool

```json
{"agent": "explore", "title": "Find the session save path",
 "task": "Find where sessions are written to disk and which events are kept. Answer with file:line references."}
```

| Argument | Required | Meaning |
|----------|----------|---------|
| `agent` | no | A subagent's name; default `general`. |
| `title` | yes | Shown to the user, at most 80 characters. |
| `task` | yes | The child's first and only user message, at most 32 000 characters. |

- Offered when at least one subagent can be chosen, never in a child
  session. Its description lists the subagents with their descriptions,
  sorted by name, fixed for the turn (stable prefix).
- Permission: default `allow`; rules `agent(NAME)` may `ask` or `deny`
  a subagent. `a` proposes `agent(NAME)`. Every tool call of the child is
  checked on its own (decision 5).
- The result is the child's last answer text, with a footer:
  `(explore: 14 tool calls, 52.3k tokens, 1m 12s)`. The usual result size
  limit applies (`tools.md`, "Result size"). A child that ends by limit,
  cancel or error gives an error result with its text so far and the
  reason (`subagent explore stopped at its limit`).
- An unknown name, or a primary-only agent, is an error listing the
  subagents.

### Which agents are subagents

- `mode: subagent` and `mode: all` agents. The Agents box lists
  `subagent` agents dim with `subagent: used by the agent tool`; they still
  cannot be chosen for a session.
- Built-in (decision 5): `general`, every tool of the parent without
  `agent`; `explore`, the tools of `plan` without `ask_user`, with
  instructions to search and answer with references. A user file named
  `general.md` or `explore.md` replaces them, as for `build` and `plan`.

### The child session

- Created in the server with the parent's workspace, extra directories,
  scratch directory and session rules at that moment; `parent` is the
  parent's id and the tool call's id. Name: `<parent>/<agent>-<n>`.
- System prompt: the base prompt, the project instructions of the
  workspace (`context.md`, RFC 0038), the subagent's block (`agents.md`,
  "Prompt", with "The agent tool started the subagent …" instead of "The
  user chose"), active skills of the parent. No history of the parent.
- Model: the subagent's `model`; for the built-in `explore` without one,
  `[agents] explore_model` (decision 4), a cheaper model of the user file
  such as `anthropic/haiku`; else the parent's current model. The key is
  read from the user file only; a model that is not there is a warning,
  and the parent's model is used.
- Permissions: the parent's config rules and session rules, then the
  subagent's own as for a session agent: widened only by an agent from the
  user's directories (`agents.md`, "Permissions"). An "always" answer in
  a child adds its rules to the parent session too (decision 2): they
  apply to the parent's later calls, to children started later, and to
  the running children of the same group from their next call. The
  question says so (`always: for the session`).
- One turn: it ends when the child answers without tool calls. The child
  then is `ended` with reason `done`, and stays readable.
- Limits: its own budget, `limits.max_requests` lowered by `steps`, and
  `[agents] subagent_max_tool_calls` (default 60; decision 5). A limit
  question of the child is asked in the parent (below).

### Questions, cancellation, usage

- The child's questions (permission, limit, `ask_user`) open in the
  parent session, so every client attached there sees and answers them;
  the question carries `subagent: {id, name, agent}` and the TUI shows
  `explore asks: run_command make`. In `sprcode run` the policy asker of
  the run answers them.
- Cancelling the parent's turn cancels the child; killing the parent
  kills it. Cancelling the child alone (`Esc` in it) ends the call with
  `cancelled by the user`.
- The child's `usage` events count in the child; the parent's totals add
  them as `children` usage, so cost is seen in one place.

### Parallel subagents

Decided (open question 1): subagents of one answer run in parallel.

- A run of consecutive `agent` calls in one answer is one group: its
  children start together, at most `[agents] max_parallel` at a time
  (default 4, range 1–16); the rest start as earlier ones end. Other
  tools still run one after another (`agent-loop.md`, "Tool calls"), and
  a call after the group waits until the whole group has ended.
- Each call is checked (budget, permission) before the group starts, in
  order; an `ask` on `agent(NAME)` is answered before any child starts.
- Results go back to the model in the order of the calls, whatever order
  the children end in.
- Questions of the children open in the parent one at a time, in the
  order they arrive; the next waits until the open one is answered, so a
  session still has at most one open question. A child waiting for its
  turn to ask is `waiting`; the others go on.
- Cancelling the parent's turn cancels every child of the group; a child
  cancelled alone ends only its own call.

### Saving and resuming

- The child is saved as a session with `parent`. `list` gains `parent`;
  `sprcode ls` and the session list show children indented under the
  parent, ended ones only with `--all`. Killing the parent deletes them.
- A parent resumed while a child was running closes that call with
  `interrupted: the server stopped while the subagent ran`; the child is
  ended `failed`. No child is restarted on its own.
- `export` of the parent carries its children; `import` imports them with
  the import rules of RFC 0035.

### Protocol and TUI

- Protocol version 21: `SessionInfo.parent`, `question.subagent`,
  `usage.children`, the `tool_call` details of `agent` (the child's id and
  name) and the reason `done` of `ended`.
- The call's line shows the title and, while it runs, what the child does
  now (`agent explore — Find the session save path · read_file
  src/session/save.rs · 7 calls`). `Enter` on the details opens the child
  in the TUI, read-only for input; `Esc` goes back to the parent.
- The Running tab lists children under their parent.

### Security

Answers to the checklist (`security.md`, "Checklist for a new feature"):
the task comes from the model, which may follow injected text; the child
can do nothing the parent may not, and its result is a tool result,
untrusted like any other. It writes only through its checked tools,
starts no process of its own, prints through the usual cleaned output,
and is bounded by its budget and depth one. A project agent cannot widen
permissions, and a project file cannot turn the tool on where the user
turned it off (`[agents] subagents = false`).

## Spec changes

- `agents.md`: "Format" (`mode`), "Built-in agents", new "Subagents".
- `tools.md`: the `agent` row; new `tools-agent.md` for the tool.
- `agent-loop.md`: "Tool calls" (parallel `agent` groups), "Limits",
  "Cancellation" for children.
- `sessions.md`: child sessions, questions from a child, "Persistence".
- `protocol.md`: version 21 and the fields above.
- `tui-boxes.md`, `tui-conversation.md`: subagent rows, the call's line.
- `config.md`: `[agents] subagents`, `subagent_max_tool_calls`,
  `max_parallel`, `explore_model`.
- `security.md`: the entry point row.

## Implementation plan

1. **Child sessions in the server**
   - Status: todo
   - Files: `src/session/`, `src/server/`, `src/protocol/`
   - Result: a session can start a child with a task and wait for its
     end; questions, cancellation, usage go to the parent; saved with
     `parent`.
   - Tests: a child with a scripted provider ends with its answer; a
     child question opens in the parent; cancel and kill reach the child;
     resume closes an interrupted call.
2. **The `agent` tool and built-in subagents**
   - Status: todo
   - Files: `src/tools/`, `src/agents/`, `src/turn/`
   - Result: the model starts subagents; permissions and limits as above.
   - Tests: arguments and errors; a project subagent cannot widen rules;
     the child gets no `agent` tool; `explore` runs on
     `explore_model`, and on the parent's model when it is unset or
     unknown; result footer and size limit;
     an "always" answer in a child allows the same call in the parent
     and in a running sibling; three calls with `max_parallel = 2` run as two, then one; results
     in call order; questions one at a time; cancel ends all.
3. **Clients**
   - Status: todo
   - Files: `src/tui/`, `src/command/`
   - Result: live line, opening the child, Running tab, `ls`.
   - Tests: TUI snapshots of the call and the tab; `ls` indentation.
4. **Docs**
   - Status: todo
   - Files: `readme.md`, `todo.md`, spec files above.

## Alternatives

- **A child inside the parent's turn, without a session.** Simpler, but
  the user could not see or open what the child does, and resuming would
  lose it. Rejected.
- **A child process per subagent.** Isolation the server does not need;
  all sessions already share it safely. Rejected.
- **The child shares the parent's history.** No saving of context, the
  main reason for subagents. Rejected.

## Decisions

1. Consecutive `agent` calls of one answer run in parallel, up to
   `[agents] max_parallel` (2026-12-14); see "Parallel subagents".
2. An "always" answer in a child also adds its rules to the parent
   session (2026-12-14); see "The child session".
3. Depth is one: a child gets no `agent` tool (2026-12-14).
4. `explore` runs on `[agents] explore_model` when it is set
   (2026-12-14); see "The child session".
5. Accepted as proposed (2026-12-14): `agent` is `allow` by default,
   with `agent(NAME)` rules; the built-in subagents `general` and
   `explore`; `subagent_max_tool_calls` defaults to 60.
