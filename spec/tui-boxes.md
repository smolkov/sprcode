# TUI: boxes

The model picker, the language server box, the skills box, the agent box and the permissions box. Part of the [TUI](tui.md) specification.

## Model picker

Each session has its own provider and model. The model picker chooses them.
It opens with `Ctrl-O`, `/model` without an argument, or when creating a
session; then its title is "Model for a new session", it starts on
`default_model`, and it has no `current` or history marks.

```
┌ Model for "project" ──────────────────────────────────────────────────────┐
│ Filter: _                                                                 │
│                                                                           │
│ anthropic                                                                 │
│ ▶ sonnet      claude-sonnet-5-5         200k   ✓ current, default         │
│   opus        claude-opus-5-5           200k                              │
│ local                                                                     │
│   qwen        qwen3-coder:30b            32k   ⚠ history 41k > 32k        │
│                                                                           │
│     already the default for new sessions                                  │
│                                                                           │
│                                                                           │
│ Enter select ─ Space default ─ Esc cancel                                 │
└───────────────────────────────────────────────────────────────────────────┘
```

- The picker lists exactly the providers and models of the configuration
  (`spec/config.md`), grouped by provider, in config order. There is no
  free-text model id: a model that is not configured cannot be chosen.
- Typing filters by provider name, model name and model id.
- Each row shows the model's config name, its `id` and context window. Marks:
  current model of the session, `default_model`, a provider whose API key is
  missing (`⚠ no key`; still selectable, the error comes on first use), and a
  model whose context window is smaller than the session's history
  (`⚠ history 41k > 32k`, from the last context size). Until
  `spec/context.md` exists such a model is only marked.
- The list comes from the server (the `models` request), since its
  configuration and environment are what the requests use. The TUI takes context
  windows from the same answer; it asks when the picker opens and when the
  configuration was reloaded.
- `Enter` selects and closes; on the current model it only closes. `Esc` closes.
  `Up` / `Down` select; other keys edit the filter, except `Space` (below). With
  no match the list says `no model` and `Enter` does nothing.
- **Default for new sessions** (RFC 0021). Under the list, `[ ] Also make it the
  default for new sessions`; `Space` ticks or unticks it (model names and ids
  have no spaces, so `Space` does not edit the filter; pasted text still does).
  With the tick, `Enter` also saves the selected model as `default_model` in
  the user file the server reads (see [`config.md`](config.md), "Writing the
  user file"); on the session's current model it only saves. `Esc` saves
  nothing. The tick starts unticked each time the picker opens.
  - On the row that already is the user file's default the line reads
    `already the default for new sessions` and `Space` does nothing.
  - With the tick, the line under it names the file:
    `saved as default_model in ~/.config/sprcode/config.toml`.
  - When the default does not come from the user file, that line warns,
    ticked or not: `⚠ SPRCODE_MODEL=local/qwen overrides the saved default`, or
    `⚠ .sprcode/config.toml of this workspace sets default_model = local/qwen`.
    The save still happens: other workspaces and later starts use it.
  - After the save the conversation shows
    `default model: anthropic/opus (saved in …)`, and the warning again if
    something else wins; a failed save shows
    `default model not saved: …` and keeps the selection.
  - The next start uses the saved model: `sprcode`, `sprcode new`, `/new` and the
    session list's `n`, `sprcode run` and `sprcode commit` without a model, also
    after a server restart. A running server reads the changed file before
    it creates a session or answers `models`, so a start right after the save
    gets it, not only after the next 2 s poll.
- The picker does not open while a question is open, and a question that opens
  closes it: keys belong to the prompt bar then.
- `/model <provider>/<model>` (or `/model <model>` when unambiguous) switches
  without the picker; an unknown name is an error that lists the configured
  models.
- If no model is configured, the picker shows the path of the user config file
  and a short example instead of a list.

Changing the model of a running session:

- The new provider and model apply from the next model request. A request that
  is already running finishes with the old model. **(assumption)**
- The conversation history is kept and converted to the new provider's
  format. If it does not fit the new context window, the oldest parts are
  shortened (see `spec/context.md`); the TUI asks for confirmation first.
- A notice in the conversation records each change, e.g.
  "model: anthropic/sonnet → local/qwen". Choosing the model the session already
  has adds no notice. A log of an older `sprcode` has no old model; its notice is
  "model: local/qwen".
- The change applies to this session only. Other sessions and
  `default_model` are not affected, unless the default tick is set (above) or
  `/model … --default` is used.

## Language servers

`/lsp` opens a box with the language servers of the sprcode server (see
[`config.md`](config.md), "LSP"), one row each:

```
┌ Language servers ─────────────────────────────────────────────────────────┐
│ ▶ rust-analyzer  .         ready  ─ sprcode, fix                             │
│   pyright        ../docs   failed: exited with status 1                   │
│                                                                           │
│ Last lines of rust-analyzer:                                              │
│ INFO waiting for flycheck                                                 │
│                                                                           │
│ r restart ─ k stop ─ Up Down choose ─ Esc close                           │
└───────────────────────────────────────────────────────────────────────────┘
```

- A row has the server's name, its root (relative to the session's
  workspace, else absolute), its state (`starting`, `indexing 42 %`,
  `ready`, `stopped`, `failed: <reason>`) and the sessions that used it, by
  name. A failed server is red.
- Below the rows: the last lines of the selected server's standard error.
- `r` restarts the selected server (it forgets its crashes), `k` stops it
  (it starts again when the model uses it); the box shows the new list, or
  the error. `Enter` or `F5` asks again. `Up` / `Down` select; `Esc`, `q`
  and `Ctrl-C` close.
- With no server yet: "No language server has run. One starts when the
  model uses lsp."

`lsp` calls in the conversation show the operation, symbol and place
(`lsp references parse src/parse.rs:3`) and, when done, a count
(`✓ 3 references`, `✓ 1 error, 2 warnings`, `✓ 12 symbols`); see
[`tools-lsp.md`](tools-lsp.md), "lsp".

## Background commands

`/background`, or a click on `▶ 2 background` in the status row, opens a box
with the background commands of the session (see
[`tools-run.md`](tools-run.md), "Background commands"; RFC 0056):

```
── Background commands ─ 2 running ───────────────────────────────────────────
▶ bg2  npm run dev    running 2m 05s  300 B
  bg3  cargo watch    running 40s     12 kB
  bg1  cargo build    exit code 0     2 kB

Command    npm run dev
Directory  ~/ws/project
Started    14:02 ─ running 2m 05s ─ pid 4711
Output     300 B ─ the model has read 120 B
  > vite dev
  Local: http://localhost:5173/

Up Down select ─ Enter full output ─ s stop ─ Esc close
──────────────────────────────────────────────────────────────────────────────
```

- A row has the command's id, the command on one line, cut at 40 cells, its
  state (`running 2m 05s`, `exit code 2`, `killed by signal 15`) and the
  size of its output. The running ones come first, in the order they were
  started, then the ended ones, the newest first. At most 6 rows show at
  once, around the selected one.
- Below: all about the selected command. Of one that ended, `Started`
  also says when, and after how long. Then the last lines of its output,
  up to 10, without escape sequences and with its secrets hidden. On a
  small screen there are fewer rows of output, then of the list.
- `Up` / `Down`, `Home` / `End` select; `Esc`, `q` and `Ctrl-C` close. The
  selection stays on its command when the order changes.
- `Enter` opens all the kept output of the selected command (at most 1 MiB)
  in the [details view](tui-conversation.md#details-view), from its end,
  under the command and its directory. It shows the output as it was then.
- `s` stops the selected command if it runs, after a yes: the last row
  becomes `stop bg2 (npm run dev)? y yes ─ any other key no`, then says
  `bg2 stopped`, or the error, until the next key.
- The box asks again every second while a command runs, else at the next
  second after an event of the session. A refresh that fails keeps what is
  shown and says why in the last row; a first answer that fails closes the
  box.
- Reading the output here does not count as read by the model
  (`command_output`).
- A question that opens closes the box; so do a switch to another session
  and the end of the session.
- Without any: "No background commands. The model starts one with
  run_command."

## Undo

`/undo [N]` asks the server what going back one turn, or `N`, would do (see
[`sessions.md`](sessions.md#undo)) and shows it in a box at the bottom. It is
always shown, as there is no redo:

```
── Undo 1 turn: "Split the parser into modules" ──────────────────────────────
  put back      src/parse.rs, src/lib.rs
  delete        src/parse/mod.rs
  by commands   cargo fmt: src/main.rs, src/cli.rs
                ./gen.sh: src/table.rs, delete src/new.rs
! changed later src/lib.rs — what changed since the turn is lost
  stays         git commit -m "Split parser"
[Enter] undo  [Esc] back
```

- Rows without anything are left out. The others are `move back`, `not put
  back` with the reason, and `stops` for background commands. Without any:
  "No file changes; only the conversation goes back."
- `by commands` has the files that only commands changed (RFC 0066), one
  command after the other. A command is cut at 48 cells; its files are all
  named, those undo removes with `delete`.
- Hidden characters in paths, commands and the message are shown visibly.
- `Enter` undoes, `Esc`, `q` and `Ctrl-C` close the box. `Up` and `Down`
  scroll a plan that is longer than the box.
- If something changed since the plan, nothing is undone and the box shows
  the new plan, with a line that says so.
- Afterwards the message of the first undone turn is in the input, with its
  images. If something is in the input, that stays, and the message is in the
  message history (`Up`), with a notice.
- An error closes the box and is shown in the conversation. A question that
  opens closes it, and so do a switch to another session and its end.

## Skills

`/skills` opens a box with the skills found for the session's workspace and
its active ones (see [`skills.md`](skills.md)), from the `skills` request. It
opens with the answer; a request that fails shows the error in the
conversation.

```
┌ Skills for "project" ────────────────────────────────────────────────────────┐
│ Filter:                                                                      │
│                                                                              │
│ ~/ws/team-skills                                                             │
│ ▶ [x] release-check   Steps before tagging a release of a Rust crate. Use w… │
│   [ ] api-style       How our HTTP handlers are written and tested.          │
│ .claude/skills                                                               │
│   [ ] migrations      Writing and checking database migrations.              │
│ ~/.claude/skills                                                             │
│   [ ] pdf             Read, fill and merge PDF files.                        │
│       release-check   shadowed by ~/ws/team-skills/release-check             │
│ Steps before tagging a release of a Rust crate. Use when the user asks to p… │
│ 1 active ─ ⚠ 1 skipped: ~/.agents/skills/old/SKILL.md: no description        │
│ Space toggle ─ Enter apply ─ Esc cancel                                      │
└──────────────────────────────────────────────────────────────────────────────┘
```

| Key | Action |
|-----|--------|
| `Up` / `Down` | Select the previous / next skill; shadowed rows and headings are passed over. |
| `Space` | Tick or untick the selected skill. |
| `Enter` | Apply: the ticked skills become the session's active skills (`set_skills`), and the box closes. Without a change it only closes. |
| `Esc` | Close without changes. |
| other keys | Edit the filter: name and description, any case. |

- Rows are grouped by directory, in order of priority; a heading shows the
  directory relative to the workspace, as `~/…` in the server's home
  directory, or absolute. Directories without skills have no heading.
- The box opens with the session's active skills ticked. An active skill
  that is not found any more is listed first as
  `[x] name   not found any more`; unticking it is the only change it
  allows. An active skill whose file changed shows `changed on disk` before
  its description.
- A ticked row is in the accent colour; a shadowed one is dim and names the
  skill that wins.
- The description is cut to the box width with `…`. The line above the
  status line shows the selected skill's full description, cut only at the
  box width, when its row cuts it.
- The status line counts the ticked skills and the warnings (skipped files,
  missing configured directories), the first one in full.
- Without skills, the box lists the directories searched and an example of
  a `SKILL.md`.
- `Space` is free for the tick because skill names have no spaces; pasted
  text goes into the filter.
- A change shows the notice `skills: + release-check, − pdf` in the
  conversation of every attached client, from the `skills_changed` event.
- The box does not open while a question is open, and a question that opens
  closes it, as for the model picker. The end of the session closes it.
- In ASCII mode the ticks stay `[x]` / `[ ]`; the pointer and the
  separators follow `tui.symbols`.

`/skills NAME` turns that skill on if it is off and off if it is on, without
the box, with the same notice. An unknown name is an error from the server
that lists the found names.

The Session tab of the status box lists the active skills with their size
in tokens (estimated), and marks one that changed on disk or is not found
any more.

## Agents

`/agent` (alias `/agents`) opens a box with the agents found for the
session's workspace and the session's agent (see [`agents.md`](agents.md)),
from the `agents` request. It opens with the answer; a request that fails
shows the error in the conversation.

```
── Agent for "project" │ Running ───────────────────────────────────────────────
Filter:

~/.config/opencode/agents (user)
▶ analyst    Reconstructs and explains legacy C/C++ systems
built-in
  build      ✓ current · The default: reads, edits and runs commands behind your…
  plan       Reads and plans without changing files.
.opencode/agents (project)
  analyst    shadowed by ~/.config/opencode/agents/analyst.md
  dev        Implements production-grade C/C++ changes
  reviewer   subagent: not supported yet
analyst · user · model: anthropic/opus · tools: all · rules: deny edit_file
⚠ 1 warning: dev.md: allow rules of project agents are not used
Enter select ─ Tab running ─ Esc cancel
────────────────────────────────────────────────────────────────────────────────
```

| Key | Action |
|-----|--------|
| `Up` / `Down` | Select the previous / next agent; headings, shadowed agents and subagents are passed over. |
| `Enter` | Set the selected agent for the session (`set_agent`) and close the box. On the session's agent it only closes. |
| `Esc` | Close without a change. |
| other keys | Edit the filter: name and description, any case. |

- Rows are grouped by the directory the agents were found in, in order of
  priority, with its source; `built-in` heads the built-in agents. Paths
  are shown as in the skills box.
- The box opens with the session's agent selected. It is in the accent
  colour and marked `✓ current`, with `changed on disk` when its file
  changed since it was set. A session's agent that is not found any more
  is listed first, with `not found any more`; it cannot be selected.
- Shadowed agents are dim and name the one that wins; subagents are dim
  and say `subagent: not supported yet`. Hidden agents are listed.
- The line under the list shows the selected agent: name, source, model
  (the agent's, or `session's (anthropic/sonnet)`), the tools left out
  (`tools: all` or `tools: without edit_file, …`), its rules and tool
  defaults (`rules: none` without), `widens permissions` and `hidden`
  where they apply.
- The warning line counts the warnings (skipped files, keys left out) and
  shows the first one in full.
- Text from agent files is shown without control characters.
- The change shows the notice `agent: plan (was build)` in the
  conversation of every attached client, from the `agent_changed` event.
- The box does not open while a question is open, and a question that opens
  closes it, as for the skills box. The end of the session closes it.
- The box has two tabs, named in its title: Agents and Running. `Tab`,
  `Shift-Tab`, `Left` and `Right` switch them. `/agents running` opens the
  box on the Running tab.

`/agent NAME` sets that agent without the box, with the same notice. An
unknown name is an error from the server that lists the names found.

`Shift-Tab` with the focus on the input sets the next agent of the round:
the built-in agents first, then the found ones, in the order of the box,
without hidden agents, shadowed ones and subagents; after the last, the
first again. The round goes on from the agent being set when `Shift-Tab`
is pressed again before the change arrives. The first press asks the
server for the agents; later presses use the last answer, which every
change of the agent renews. With no other
agent, the footer says `no other agent`.

### Running tab

Every session loaded in the server (not the saved ones), with what it does
now:

```
── Agent for "project" │ Running ────────────────────────────────── 3 running ──
  NAME      AGENT      MODEL             STATE      NOW                     TURN    TOKENS
✓ project   analyst    anthropic/sonnet  working    read_file src/io.c      1m 12s  48.1k
▶ api-work  developer  anthropic/opus    ● waiting  asks: run_command make  4m 03s  112k
  docs      plan       local/qwen        idle       —                       —       9.8k

api-work · ~/ws/api · 14 turns · 2 queued · question open for 2m 10s
Enter attach ─ a agent… ─ Tab agents ─ Esc close
────────────────────────────────────────────────────────────────────────────────
```

| Key | Action |
|-----|--------|
| `Up` / `Down` | Select the previous / next session. |
| `Enter` | Attach to the selected session, as `Enter` in the session list does; on the attached session it only closes the box. |
| `a` | The Agents tab for the selected session, to change its agent without attaching to it. `Enter` there sets the agent of that session. |
| `Tab`, `Shift-Tab`, `Left`, `Right` | The Agents tab. |
| `Esc` | Close. |

- `NOW` is what the session does, as the server keeps it
  (`SessionInfo.running`): the running tool with its summary, `thinking`,
  `writing`, `retrying (2/3)`, or `asks: <summary>` for an open question;
  `—` when idle. It is cut to fit.
- `TURN` is how long the running turn has taken, `—` outside a turn or
  when its start is not known. `TOKENS` is the input and output tokens of
  the session so far.
- The box asks the server for the sessions every second while this tab is
  shown, and the selection stays on the same session. It opens on the
  attached session, marked `✓`; a waiting session is in the warning
  colour.
- The line under the list shows the selected session's name, workspace,
  turns, queued messages and how long its question has been open.
- On a narrow terminal `TOKENS`, then `TURN` are left out.
- There is no `COST` column: `sprcode` has no prices of models yet.

## Permissions

`/permissions` opens a box with the permission rules in effect for the
session (RFC 0064), from the `permissions` request (see
[`protocol.md`](protocol.md)). It opens with the answer; a request that
fails shows the error in the conversation.

```
── Permissions for "project" ───────────────────────────────────────────────────
Filter:

deny
▶ read(.env*) except .env.example   config.toml:12
  edit(.git, .git/**)               built-in
ask
  run_command(git push)             agent plan
allow
  edit_file(src/**)                 session
  run_command(cargo test)           saved (workspace)  2026-12-19
  fetch_url(docs.rs)                saved (everywhere)  2026-12-20
defaults
  read_file                         allow
  edit_file                         ask
in ~/.config/sprcode/config.toml
2 deny ─ 1 ask ─ 3 allow
↑↓ select ─ Delete remove saved rule ─ Esc close
```

| Key | Action |
|-----|--------|
| `Up` / `Down` | Select the previous / next rule. |
| `Delete` | On a saved rule: ask `Remove saved rule allow RULE for this workspace? y yes ─ other key no`; `y` removes it (`remove_saved_rule`) and the box shows the answer. On any other rule: say where it is changed (`not a saved rule; change it in ~/.config/sprcode/config.toml`, `a session rule; it ends with the session`, …). |
| `Esc` | Close. |
| other keys | Edit the filter: rule, source and action, any case. |

- The rules come in the order they win: `deny`, `ask`, `allow`, each
  under a heading and in the order of their sources (files and the agent,
  built-in, scratch directory, session, saved), then `defaults`, one row
  per tool with its action when no rule matches.
- Each row has the rule, with `except` and its patterns, and its source:
  file and line, `agent NAME`, `session`, `saved (workspace)` or
  `saved (everywhere)` with its date, `built-in`. Saved rules are in the
  accent colour, built-in rules and defaults dim. Rules are shown with
  hidden characters made visible (`⟨U+202E⟩`).
- The line under the list says where the selected rule is kept: its file,
  or `permissions.toml` for a saved rule; it holds the question and the
  answer of `Delete` instead while they are open.
- The status line counts the rules of each action, defaults left out, and
  says when saved rules are not used (`⚠ saved permission rules are not
  used: …`), when some are left out (`⚠ N saved left out: …`, the first in
  full), or when they are off (`saved rules off`).
- `Delete` removes, not a letter: the letters go to the filter. A saved
  rule removed elsewhere (`sprcode permissions remove`) is gone from the
  box at the next `/permissions`.
- The rules are those of the session's last turn: an agent changed since
  counts from its next turn, as for the calls.
- The box does not open while a question is open, and a question that
  opens closes it, as for the skills box. The end of the session closes it.
