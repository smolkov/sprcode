# The model turns skills on and off

- RFC: 0042
- Status: accepted (2026-12-19)
- Milestone: `todo.md`, "Next milestones", "The model turns on skills"
- Spec: [`skills.md`](../spec/skills.md);
  [`tools.md`](../spec/tools.md), "Permissions";
  [`agent-loop.md`](../spec/agent-loop.md), "Stable prefix";
  [`config.md`](../spec/config.md), "Skills";
  [`tui-conversation.md`](../spec/tui-conversation.md);
  [`security.md`](../spec/security.md)

## Summary

A new tool, `use_skill`, lets the model turn on a skill that fits the task,
and turn it off again when the task is done, or have it turned off by itself
at the end of the turn. Its description lists the
skills the model may choose. A skill turned on this way works as one from
`/skills NAME`: its text is in the system prompt and its directory is
readable. The conversation shows it:

```
● Skill(security-engineer)
  Loaded skill
```

It is off by default; `[skills] model` in the user file turns it on.

## Motivation

- Today a skill helps only when the user remembers it and turns it on before
  the task. The model reads the task and knows which skill fits.
- Skills are written for that: "Use when the user asks to …". Claude Code
  and OpenCode, which use the same format, let the model load them.
- A skill that is no longer needed costs tokens in every request, so the
  model should also be able to put it away.

RFC 0023 left this out for three reasons: every session pays for the list
(here: off by default, and bounded), a repository's skill could be pulled in
(here: it always asks), and the tool list changes (here: the list stays the
same while the skills on disk do).

## Scope

In: the tool, the setting, questions, limits, the prompt after a call, the
event field, the display in the TUI, `sprcode chat` and `sprcode run`.

Out: the model turning off a skill the user turned on; installing or writing
skills; `allowed-tools` and other frontmatter keys, which stay ignored.

## Design

### Setting

User file only, as all of `[skills]`:

```toml
[skills]
# Which skills the model may turn on itself: "none", "user" (your own)
# or "all" (also the workspace's, each with a question). Default: "none".
model = "user"
```

Whose a skill is follows its **real path**, not only the directory it was
found in: a skill whose `SKILL.md` lies in the workspace, or in an extra
directory with write access, is a workspace skill, also when a user
directory or `skills.dirs` leads there. Otherwise the model could write a
skill with `write_file` and then load it as the user's.

### The list

The tool's description holds the skills, in the order of `skills.md`:

```
Turn a skill on or off. On: its instructions join the system prompt from
your next request. Use it when a skill below fits the task, before you start
the work. With until = "turn_end" it goes off by itself when this turn ends:
for a single task. Off: when the task is done and the rest does not need it.

- release-check: Steps before tagging a release of a Rust crate. Use when …
- pdf: Read, merge and fill PDF files. …
```

- Built at the start of a turn, with the other tools. Active skills stay in
  it, so turning one on does not change the tools, which come first in a
  provider's cached prefix.
- Shadowed skills are left out. At most 50 skills and 8 KiB; a description
  is cut at 300 characters. The last line then says `… N more skills; ask
  the user to turn them on`.
- Control and hidden characters are removed from names and descriptions.
- Without a skill to offer, the tool is not offered.

### The tool

```json
{ "name": "release-check", "action": "on", "until": "turn_end" }
```

- `action`: `on` (the default) or `off`.
- `until`, only with `on`: `off` (the default), the skill stays on until it is
  turned off; or `turn_end`, it goes off by itself when the turn ends.

| Call | Result |
|------|--------|
| `on` | `release-check is on; its instructions are in the system prompt from your next request` |
| `on` with `turn_end` | The same, and `until this turn ends` |
| `on`, already turned on by the model | `release-check is already on`; a different `until` replaces the old one |
| `on`, already turned on by the user | `release-check is already on`; it stays on, whatever `until` says |
| `off`, turned on by the model | `release-check is off from the next turn` |
| `off`, turned on by the user | Error: `the user turned on release-check; only they can turn it off` |
| A name that is not in the list | Error: `unknown skill NAME; see the list in the tool's description` |
| A `SKILL.md` that no longer loads | Error with the warning of `skills.md` |

The tool takes a name, never a path. `on` reads `SKILL.md` again, once: the
text the user was asked about is the text that is used. When the user turns
on a skill the model has on, it becomes the user's and no longer goes off by
itself.

### When it applies

- **On: from the next request.** The task needs it now. The system prompt is
  built again with the session's skills as they are then, so a change of the
  user that was waiting for the next turn comes along. This is the one
  exception to "Stable prefix": the provider reads the conversation without
  its cache once. Several calls in one answer cost this once.
- **Off: from the next turn**, as a change by the user. Taking it out at
  once would cost the same again, for nothing the running turn needs.
- **`turn_end`: when the turn ends, however it ends** (done, cancelled,
  failed, a limit). A question to the user does not end it. A queued message
  starts a new turn, without the skill. The next turn's prompt is then a
  different one, so its first request is read without the cache; that is why
  it is not the default: a skill needed again in the next turn would be
  loaded, and for a workspace skill asked about, each time.

The section's first line becomes `These skills are on.` instead of `The user
turned on these skills.`, for every session, so the text does not depend on
who did it.

### Questions

`use_skill` is a tool name in `[permissions]`, default `allow`, with
patterns on the skill's name: `use_skill(release-*)`.

- A workspace skill asks, whatever `allow` rules say: any repository can give
  its skill a name the user has allowed. There is no "always". `--yes`
  answers it, as any `ask`; `deny` holds.
- The question names the skill, its directory and size, and says `comes from
  this repository; the model will follow it as your instructions`. The
  details show the whole text, hidden characters visible.
- `off` never asks.
- Project files and agent files of the repository may only make it stricter.
  An agent can leave the tool out, as any other. A subagent (RFC 0058) starts
  with its parent's skills and does not get the tool.

### Limits

At most 5 skills turned on by the model are active at once, with at most
64 KiB of text together; beyond that the call is an error that says so. As
"off" applies from the next turn, this also bounds the prompt to 5 rebuilds a
turn. Skills the user turned on do not count. No setting.

### Saving

`skills_changed` gets `by`: `user` (also when missing, as in older logs) or
`model`, and an added skill may carry `until: "turn_end"`. The end of the turn
writes a `skills_changed` that removes it. If the server stopped before that,
a resume removes it. Otherwise a resume replays the event as today, and an
import leaves it out as today.
Undo (RFC 0045) keeps the skills the user set; those the model turned on in
the undone turns go off.

### Display

In the TUI the call has two lines, in place of the one-line summary, and no
separate notice:

```
● Skill(security-engineer)
  Loaded skill
```

| State | Second line |
|-------|-------------|
| Turned on | `Loaded skill` |
| Turned on with `turn_end` | `Loaded skill for this turn`; its end adds no line |
| Turned off | `Unloaded skill` |
| Already on | `Already loaded` |
| Waiting for the answer | `From this repository: .claude/skills/security-engineer` |
| Denied, failed | `Denied`, or the error, in the error colour |

- The marker is that of model text (`●`, `*` in ASCII). The call is never
  grouped. `Enter` opens the details: directory, size, text.
- The `/skills` box and the status box mark such a skill with `model`, or
  `model, this turn`. The
  user can turn it off there.
- `sprcode chat` and `sprcode run` print `Skill(security-engineer): loaded`,
  cleaned for the terminal; the run report lists the skills used.

### Security

The checklist of `security.md`:

1. **Input and attacker:** the name, from the model, so also from injected
   text; names, descriptions and texts of the repository's skills.
2. **What it writes:** the session log. It widens: a text becomes an
   instruction and a directory readable. Guards: only found skills, the real
   path decides whose it is, workspace skills ask.
3. **Child processes:** none.
4. **Terminal:** names, paths and texts from files, cleaned or with hidden
   characters visible.
5. **Limits:** 50 skills and 8 KiB of list; 5 skills and 64 KiB active.
6. **Project and imported files:** may only deny; imports bring no skills.

With `all`, descriptions of the repository's skills are in the request before
any question, as the text of its `AGENTS.md` is. Accepted risk: the model may
turn on an own skill for a task the user did not mean it for. They opted in,
the conversation shows it, and `/skills` turns it off.

## Spec changes

- `skills.md`: "The model does not choose skills itself" goes; new section
  "Turned on by the model"; the first line of the prompt section.
- `tools.md`: `use_skill`, its permission row and display.
- `agent-loop.md`: "Stable prefix", the exception; when the tool is offered.
- `config.md`: `[skills] model`; `use_skill` in `[permissions]`.
- `protocol.md`, `sessions.md`: `by` and `until` in `skills_changed`.
- `tui-conversation.md`, `tui-boxes.md`, `command-chat.md`, `command.md`: the
  display.
- `security.md`: the entry point and the accepted risk.
- `readme.md`: the setting and the permission.

## Implementation plan

1. **Setting, permission and whose a skill is**
   - Status: todo
   - Files: `src/config/`, `src/permissions/`, `src/skills/mod.rs`
   - Result: `[skills] model` and `use_skill` rules load; each found skill is
     the user's or the workspace's by its real path.
   - Tests: bad values; a project file with `allow`; a user directory that is
     a link into the workspace, or lies in it; `skills.dirs` in a writable
     extra directory.
2. **The tool and the prompt**
   - Status: todo
   - Files: `src/tools/use_skill.rs` (new), `src/tools/mod.rs`, `src/turn/`,
     `src/session/mod.rs`, `src/events/mod.rs`
   - Result: the model turns skills on and off.
   - Tests: with the scripted provider: the next request has the text, the
     tools stay the same; off applies from the next turn; two calls, one
     rebuild; each row of the results table; `turn_end` with a turn that is
     done, cancelled and failed, with a queued message, after a restart in
     the turn, and with a skill the user turned on meanwhile; the list's
     limits and a list with nothing to offer; the sixth skill; 64 KiB; a
     workspace skill asks with an `allow` rule and is loaded with the text that was shown although
     the file changed; `deny`; a log without `by`; resume and import.
3. **Display**
   - Status: todo
   - Files: `src/tui/`, `src/text/`, `src/command/`
   - Result: the two lines, the marks, chat and run output.
   - Tests: frame snapshots of each state, in ASCII too; an escape sequence
     in a description.
4. **Docs and security review**
   - Status: todo
   - Files: the spec files above, `readme.md`, `CHANGELOG.md`, `todo.md`
   - Result: the specification says what is built; the change is checked with
     the `security-engineer` skill.
   - Tests: none.

## Alternatives

- **The text as the tool result**, as Claude Code does. It keeps the cache,
  but the skill cannot be turned off, trimming old results (RFC 0008) would
  drop it, and the prompt tells the model that results are data, not
  instructions.
- **Two tools, `load_skill` and `unload_skill`.** Clearer names, but the
  second tool is paid for in every request and rarely used.
- **Always off at the end of the turn.** No parameter, but work on one task
  often takes several turns, and each would load the skill again.
- **The list in the system prompt.** The same tokens; in the tool it goes
  away with the tool.
- **The model may turn off any skill.** Text from a web page or a file could
  then make it drop a skill the user relies on.
- **Ask for every skill.** Adds little for the user's own skills;
  `use_skill = "ask"` gives it to those who want it.

## Decided

By the user, on 2026-12-19:

1. `[skills] model` is `none` by default: a new release changes nothing.
2. The model turns off only skills it turned on itself.
3. A skill stays on after the turn unless the model says `turn_end`.
